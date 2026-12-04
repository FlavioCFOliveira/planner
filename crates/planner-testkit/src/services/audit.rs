//! Fake of `IAuditService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{AuditEntryView, PageInput, ResultPage};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::audit::IAuditService;
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::AuditEntryId;

use super::fake_service;

fake_service! {
    /// The fake [`IAuditService`] (module [`crate::services`]).
    FakeAuditService: IAuditService {
        fn project_audit(
            caller: &Caller => Caller,
            project: &str => String,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<AuditEntryView<ProjectAuditEntity>, AuditEntryId>;
        fn platform_audit(
            caller: &Caller => Caller,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<AuditEntryView<PlatformAuditEntity>, AuditEntryId>;
    }
}
