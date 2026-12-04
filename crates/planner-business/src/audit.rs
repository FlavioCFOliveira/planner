//! The `Audit` unit: reading a project's audit log and the central audit log
//! (layered-architecture.md, Business units; audit-log.md; business-outputs.md, Audit entries).
//!
//! Entries are written by the operations themselves through the audit writer (L5); this unit
//! only reads them, in keyset pages in either order (web-api.md W3). Each entry carries its
//! actor as a [`UserRef`]; the readable description is presentation (LA30).

use std::collections::BTreeMap;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{AuditEntryView, PageInput, ResultPage, UserRef};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::audit::IAuditService;
use planner_data::backend::IDataBackend;
use planner_data::repositories::{CentralAuditLogFilter, ProjectAuditLogFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::AuditEntry;
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::{AuditEntryId, MEDIUMINT_UNSIGNED_MAX, UserId};

use crate::internal::actor;
use crate::internal::clock::IClock;
use crate::internal::input::page_request;
use crate::internal::outputs::user_ref;
use crate::internal::permission::Need;
use crate::internal::plumbing::{central, project};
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
        let users = self.deps.central.users();
        let mut actors: BTreeMap<UserId, UserRef> = BTreeMap::new();
        let mut views = Vec::with_capacity(entries.len());
        for entry in entries {
            let id = entry.user();
            let user = if let Some(user) = actors.get(&id) {
                user.clone()
            } else {
                let user = central::users::get::<B, R::Users>(users, None, &id)
                    .await
                    .map_err(from_op)?
                    .ok_or_else(|| internal("an audit entry names a user without a profile"))?;
                let user = user_ref(&user);
                actors.insert(id, user.clone());
                user
            };
            views.push(AuditEntryView { entry, user });
        }
        Ok(views)
    }
}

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
        page: &PageInput<u32>,
    ) -> Result<ResultPage<AuditEntryView<ProjectAuditEntity>, AuditEntryId>, BusinessError> {
        let request = page_request(page, |after| Some(AuditEntryId::new(after)))?;
        // Any role in the project or an administrator, through the WEBSITE or a token with
        // `read` (FR-AUD-010, FR-AUD-012).
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let page = project::audit_log::list::<B, P::AuditLog>(
            self.deps.project.audit_log(),
            None,
            grant.project.name(),
            &ProjectAuditLogFilter {},
            &request,
        )
        .await
        .map_err(from_op)?;
        Ok(ResultPage {
            items: self.views(page.items).await?,
            next: page.next,
        })
    }

    async fn platform_audit(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> Result<ResultPage<AuditEntryView<PlatformAuditEntity>, AuditEntryId>, BusinessError> {
        // Administrator session only; a token caller is refused (FR-AUD-011, FR-AUD-012,
        // FR-AUTH-019, FR-AUTH-024).
        actor::admin_session::<B, R::Users>(self.deps.central.users(), caller).await?;
        // The central log's ids are `MEDIUMINT UNSIGNED`: a cursor beyond that range names no
        // entry, refused like any other cursor out of range (W3).
        let request = page_request(page, |after| {
            (after <= MEDIUMINT_UNSIGNED_MAX).then(|| AuditEntryId::new(after))
        })?;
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
            next: page.next,
        })
    }
}
