//! Fake of `IAuditService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{AuditListView, PlanningListInput};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::audit::IAuditService;
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};

use super::fake_service;

fake_service! {
    /// The fake [`IAuditService`] (module [`crate::services`]).
    FakeAuditService: IAuditService {
        fn project_audit(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> AuditListView<ProjectAuditEntity>;
        fn platform_audit(
            caller: &Caller => Caller,
            input: &PlanningListInput => PlanningListInput,
        ) -> AuditListView<PlatformAuditEntity>;
    }
}
