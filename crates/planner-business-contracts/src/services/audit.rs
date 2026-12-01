//! `IAuditService`: contract of the audit business unit (layered-architecture.md#business-units).
//!
//! functional-spec/audit-log.md: reading the logs. Entries are written by
//! the operations themselves (L5); the readable description is presentation (LA30).

use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::AuditEntryId;

use crate::caller::Caller;
use crate::dto::{AuditEntryView, PageInput, ResultPage};
use crate::error::BusinessError;

/// The audit unit (layered-architecture.md, Business units).
pub trait IAuditService: Send + Sync {
    /// A project's audit log; any role in the project or an administrator, through the
    /// WEBSITE or a token with `read` (FR-AUD-010, FR-AUD-012). `GET /projects/{p}/audit`.
    fn project_audit(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput<u32>,
    ) -> impl Future<
        Output = Result<
            ResultPage<AuditEntryView<ProjectAuditEntity>, AuditEntryId>,
            BusinessError,
        >,
    > + Send;

    /// The central audit log; administrator session only (FR-AUD-011, FR-AUD-012,
    /// FR-CLI-006). `GET /admin/audit`.
    fn platform_audit(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> impl Future<
        Output = Result<
            ResultPage<AuditEntryView<PlatformAuditEntity>, AuditEntryId>,
            BusinessError,
        >,
    > + Send;
}
