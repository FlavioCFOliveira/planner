//! The `Audit` unit: reading a project's audit log and the central audit log
//! (layered-architecture.md, Business units; audit-log.md; business-outputs.md, Audit entries).
//!
//! Entries are written by the operations themselves through the audit writer (L5); this unit
//! only reads them, in pages in either order (web-api.md W3). Each entry carries its
//! actor as a [`UserRef`]; the readable description is presentation (LA30).

use std::collections::BTreeSet;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{AuditEntryView, PageInput, ResultPage};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::audit::IAuditService;
use planner_data::backend::IDataBackend;
use planner_data::repositories::{AuditPage, CentralAuditLogFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{AuditEntry, Project};
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::UserId;

use crate::internal::actor;
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::input::page_request;
use crate::internal::outputs::user_ref;
use crate::internal::permission::Need;
use crate::internal::plumbing::central;
use crate::internal::refusal::{from_op, internal};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::unit::ProjectDeps;

/// The `Audit` unit (LA2 naming: `IAuditService` / `AuditService`), over the data source `D`,
/// the clock `C`, the central repositories `R` (permission check, actors, central log) and the
/// project repositories `P` (project log) (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct AuditService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> AuditService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

impl<B, D, C, R, P> AuditService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The entries of a page, each with its actor as a [`UserRef`] (FR-IDN-026, FR-IDN-031).
    /// Users are never deleted, so an actor without a profile is a defect.
    async fn views<E: Copy>(
        &self,
        entries: Vec<AuditEntry<E>>,
    ) -> Result<Vec<AuditEntryView<E>>, BusinessError> {
        let named: BTreeSet<UserId> = entries.iter().map(AuditEntry::user).collect();
        let named: Vec<UserId> = named.into_iter().collect();
        let actors = calls::users_by_ids::<B, R::Users>(self.deps.central.users(), None, &named)
            .await
            .map_err(from_op)?;
        entries
            .into_iter()
            .map(|entry| {
                let user = actors
                    .get(&entry.user())
                    .map(user_ref)
                    .ok_or_else(|| internal("an audit entry names a user without a profile"))?;
                Ok(AuditEntryView { entry, user })
            })
            .collect()
    }

    /// Stores the count of the entries that the log of `project` has now, so that the next totals
    /// count only those written later (data-integrity-and-concurrency.md, Total of the audit log).
    /// X on the project row, which every write holds S until its commit, says that none is in
    /// progress: every entry up to the last one is there and none can come before it any more. The
    /// lock is asked for once and only if it is free, so this never waits for a write nor holds one
    /// back behind it; otherwise nothing is done, and the next page tries again. It is given back
    /// before the entries are counted.
    async fn store_count(&self, project: &Project) -> Result<(), BusinessError> {
        let (central, repositories) = (&*self.deps.central, &*self.deps.project);
        let last = self
            .deps
            .write_runner()
            .run(|mut tx| async move {
                let result = async {
                    let alone = calls::lock_project_if_free::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        project.id,
                    )
                    .await?;
                    if !alone {
                        return Ok(None);
                    }
                    calls::last_audit_id::<B, P::AuditLog>(
                        repositories.audit_log(),
                        &mut tx,
                        project.name(),
                    )
                    .await
                }
                .await;
                (tx, result)
            })
            .await?;
        let Some(last) = last else {
            return Ok(());
        };
        calls::store_audit_count::<B, P::AuditLog>(repositories.audit_log(), project.name(), last)
            .await
            .map(|_| ())
            .map_err(from_op)
    }
}

/// The entries that a total may count one by one before the page that read it stores a new count. A
/// few milliseconds of reading; the lock of `AuditService::store_count` is then taken once in so many
/// entries.
const COUNTED_AT_MOST: u32 = 5_000;

impl<B, D, C, R, P> IAuditService for AuditService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn project_audit(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput,
    ) -> Result<ResultPage<AuditEntryView<ProjectAuditEntity>>, BusinessError> {
        let request = page_request(page)?;
        // Any role in the project or an administrator, through the WEBSITE or a token with
        // `read` (FR-AUD-010, FR-AUD-012).
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let AuditPage { page, counted } = calls::audit_page::<B, P::AuditLog>(
            self.deps.project.audit_log(),
            grant.project.name(),
            &request,
        )
        .await
        .map_err(from_op)?;
        if counted >= COUNTED_AT_MOST
            && let Err(error) = self.store_count(&grant.project).await
        {
            // The page is right without it; the next one tries again.
            tracing::warn!(
                code = error.code().as_str(),
                detail = error.detail(),
                "the count of the audit log could not be stored"
            );
        }
        Ok(ResultPage {
            items: self.views(page.items).await?,
            total: page.total,
            limit: request.limit,
            offset: request.offset,
            order: request.given,
        })
    }

    async fn platform_audit(
        &self,
        caller: &Caller,
        page: &PageInput,
    ) -> Result<ResultPage<AuditEntryView<PlatformAuditEntity>>, BusinessError> {
        // Administrator session only; a token caller is refused (FR-AUD-011, FR-AUD-012,
        // FR-AUTH-024, FR-AUTH-047).
        actor::admin_session::<B, R::Users>(self.deps.central.users(), caller).await?;
        let request = page_request(page)?;
        let page = central::audit_log::list::<B, R::AuditLog>(
            self.deps.central.audit_log(),
            None,
            &CentralAuditLogFilter {},
            &request,
        )
        .await
        .map_err(from_op)?;
        Ok(ResultPage {
            items: self.views(page.items).await?,
            total: page.total,
            limit: request.limit,
            offset: request.offset,
            order: request.given,
        })
    }
}
