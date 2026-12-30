//! The dependencies and steps shared by the project units (`WorkItems`, `Comments`, `Tags`,
//! `Sprints`, `Releases`, `Boards`; layered-architecture.md, Business units).
//!
//! A project unit is generic over the data source `D`, the clock `C`, the central repositories
//! `R` (permission check) and the project repositories `P`, each one dependency shared by the
//! container (LA3, LA20). [`ProjectDeps`] holds them; the free functions are the steps every
//! project write repeats: the locked permission check (data-integrity-and-concurrency.md,
//! Permission check in writes) and the project audit entries (L5).

use std::marker::PhantomData;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::ResultPage;
use planner_business_contracts::error::BusinessError;
use planner_data::backend::IDataBackend;
use planner_data::page::{Order, Page};
use planner_data::source::IDataSource;
use planner_domain::ids::UserId;
use planner_domain::values::ProjectName;

use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::designators::{NamedUser, user_of_email};
use crate::internal::input::{PageAsked, project_path};
use crate::internal::permission::{LockModes, Need, PermissionGrant};
use crate::internal::refusal::{from_check, from_op};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::{OpError, TxRunner};

/// The dependencies of a project unit, each shared by the container (LA20).
#[derive(Debug)]
pub struct ProjectDeps<B, D, C, R, P> {
    /// The data source of the transactions.
    pub source: Arc<D>,
    /// The business clock.
    pub clock: Arc<C>,
    /// The central repositories (permission check).
    pub central: Arc<R>,
    /// The project repositories.
    pub project: Arc<P>,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R, P> ProjectDeps<B, D, C, R, P> {
    /// The dependencies.
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            source,
            clock,
            central,
            project,
            backend: PhantomData,
        }
    }
}

impl<B, D, C, R, P> ProjectDeps<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The plain permission check of a read of `project` needing `need` (L1 applies to writes
    /// only); an invalid project name is the absent project, `NOT_FOUND`.
    pub async fn check_read(
        &self,
        caller: &Caller,
        project: &str,
        need: Need,
    ) -> Result<PermissionGrant, BusinessError> {
        let name = project_path(project)?;
        self.central
            .permission(&*self.clock)
            .check_read::<B>(caller, &name, need)
            .await
            .map_err(from_check)
    }

    /// The user id of `user`, named for an assignment in `project` (web-api.md Work Item assignee,
    /// steps 2 and 3): an `email` is looked up after the permission check of the write, by plain
    /// reads, so that a caller without the permission gets the refusal that an `id` gives
    /// (FR-CLI-018, FR-WI-032).
    pub async fn assignee_id(
        &self,
        caller: &Caller,
        project: &str,
        user: NamedUser,
    ) -> Result<u32, BusinessError> {
        match user {
            NamedUser::Id(id) => Ok(id),
            NamedUser::Email(email) => {
                self.check_read(caller, project, Need::Write).await?;
                let active = calls::active_emails::<B, R::Users>(self.central.users(), None)
                    .await
                    .map_err(from_op)?;
                user_of_email(&active, &email).map(UserId::get)
            }
        }
    }

    /// The transaction runner over the data source.
    #[must_use]
    pub fn runner(&self) -> TxRunner<'_, B, D> {
        TxRunner::new(&*self.source)
    }

    /// The runner of the transactions that write Work Items, their tags, links and comments, and the
    /// boards: they read the latest committed rows (data-integrity-and-concurrency.md L10).
    #[must_use]
    pub fn write_runner(&self) -> TxRunner<'_, B, D> {
        TxRunner::read_committed(&*self.source)
    }
}

/// The locked permission check of a write to `project` needing `need`, S on every row
/// (data-integrity-and-concurrency.md, Permission check in writes).
pub fn check_write<'a, B, R, C>(
    tx: &'a mut B::Tx<'_>,
    central: &'a R,
    clock: &'a C,
    caller: &'a Caller,
    project: &'a ProjectName,
    need: Need,
) -> impl Future<Output = Result<PermissionGrant, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    C: IClock,
{
    check_write_with::<B, R, C>(
        tx,
        (central, clock),
        caller,
        project,
        need,
        LockModes::SHARED,
    )
}

/// As [`check_write`], for an operation that must run alone in the project: X on the `projects`
/// row, which waits for the writes in progress and holds back the next ones until the commit
/// ([`LockModes::ALONE_IN_PROJECT`]).
pub fn check_write_alone<'a, B, R, C>(
    tx: &'a mut B::Tx<'_>,
    central: &'a R,
    clock: &'a C,
    caller: &'a Caller,
    project: &'a ProjectName,
    need: Need,
) -> impl Future<Output = Result<PermissionGrant, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    C: IClock,
{
    check_write_with::<B, R, C>(
        tx,
        (central, clock),
        caller,
        project,
        need,
        LockModes::ALONE_IN_PROJECT,
    )
}

/// The locked permission check of a write with the lock `modes` of its rows.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
fn check_write_with<'a, B, R, C>(
    tx: &'a mut B::Tx<'_>,
    (central, clock): (&'a R, &'a C),
    caller: &'a Caller,
    project: &'a ProjectName,
    need: Need,
    modes: LockModes,
) -> impl Future<Output = Result<PermissionGrant, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    C: IClock,
{
    async move {
        Ok(central
            .permission(clock)
            .check_write::<B>(tx, caller, project, need, modes)
            .await?)
    }
}

/// The plain permission check of a read of `project` needing `need`, run in `tx` so that every
/// statement of the read uses one connection (business-outputs.md Board read).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn check_read_in<'a, B, R, C>(
    tx: &'a mut B::Tx<'_>,
    central: &'a R,
    clock: &'a C,
    caller: &'a Caller,
    project: &'a ProjectName,
    need: Need,
) -> impl Future<Output = Result<PermissionGrant, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    C: IClock,
{
    async move {
        Ok(central
            .permission(clock)
            .check_read_in::<B>(tx, caller, project, need)
            .await?)
    }
}

/// Stamps the entries of `audit` with one `createddt` from `clock` and writes them into the
/// log of `project` (L5).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn write_audit<'a, B, P, C>(
    tx: &'a mut B::Tx<'_>,
    repositories: &'a P,
    clock: &'a C,
    project: &'a ProjectName,
    audit: AuditWriter,
) -> impl Future<Output = Result<(), OpError>> + Send + 'a
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
    C: IClock,
{
    async move {
        audit
            .finish(clock)?
            .write_project::<B, P::AuditLog>(tx, repositories.audit_log(), project)
            .await
    }
}

/// The page `request` of `items`, a whole list already in ascending order: the interval
/// `[offset, offset + limit)` of the list, reversed with `desc`, and its total (web-api.md
/// Project listing).
#[must_use]
pub fn listing_page<T>(mut items: Vec<T>, request: &PageAsked) -> ResultPage<T> {
    if request.order == Order::Desc {
        items.reverse();
    }
    let page = Page {
        total: u32::try_from(items.len()).unwrap_or(u32::MAX),
        items: items
            .into_iter()
            .skip(usize::try_from(request.offset).unwrap_or(usize::MAX))
            .take(usize::from(request.limit))
            .collect(),
    };
    result_page(page, request, |item| item)
}

/// The output page of a data-layer page read with `request`, its items mapped by `map`.
pub fn result_page<T, U>(
    page: Page<T>,
    request: &PageAsked,
    map: impl FnMut(T) -> U,
) -> ResultPage<U> {
    ResultPage {
        items: page.items.into_iter().map(map).collect(),
        total: page.total,
        limit: request.limit,
        offset: request.offset,
        order: request.given,
    }
}
