//! `IAuditService`: contract of the audit business unit (layered-architecture.md#business-units).
//!
//! functional-spec/audit-log.md: reading the logs. Entries are written by
//! the operations themselves (L5); the readable description is presentation (LA30).

use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};

use crate::caller::Caller;
use crate::dto::{AuditListView, PlanningListInput};
use crate::error::BusinessError;

/// The audit unit (layered-architecture.md, Business units).
pub trait IAuditService: Send + Sync {
    /// A project's audit log; any role in the project or an administrator, through the
    /// WEBSITE or a token with `read` (FR-AUD-010, FR-AUD-012), under the filter `action` and
    /// `search` of `input` (FR-AUD-023, FR-AUD-024, BR-AUD-003). `GET /projects/{p}/audit`.
    fn project_audit(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<AuditListView<ProjectAuditEntity>, BusinessError>> + Send;

    /// The central audit log; administrator session only (FR-AUD-011, FR-AUD-012,
    /// FR-CLI-006), under the same filter (FR-AUD-023). `GET /admin/audit`.
    fn platform_audit(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<AuditListView<PlatformAuditEntity>, BusinessError>> + Send;
}
