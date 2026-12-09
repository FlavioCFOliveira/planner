//! Fake of `IServices`.

use planner_business_contracts::services::registry::IServices;

use super::{
    FakeAccessService, FakeAuditService, FakeAuthenticationService, FakeBoardService,
    FakeCommentService, FakeIdentityService, FakeMaintenanceService, FakeProjectService,
    FakeReleaseService, FakeSprintService, FakeTagService, FakeViewService, FakeWorkItemService,
};

/// The fake [`IServices`]: one fake of each business unit (module [`crate::services`]).
///
/// The presentation layer holds it as `Arc<FakeServices>`; the test keeps a clone of the `Arc`
/// to script results and read calls through the accessors of [`IServices`].
#[derive(Debug, Default)]
pub struct FakeServices {
    projects: FakeProjectService,
    access: FakeAccessService,
    identity: FakeIdentityService,
    authentication: FakeAuthenticationService,
    work_items: FakeWorkItemService,
    comments: FakeCommentService,
    tags: FakeTagService,
    sprints: FakeSprintService,
    releases: FakeReleaseService,
    boards: FakeBoardService,
    views: FakeViewService,
    audit: FakeAuditService,
    maintenance: FakeMaintenanceService,
}

impl FakeServices {
    /// Fakes with no scripted result and no recorded call.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl IServices for FakeServices {
    type Projects = FakeProjectService;
    type Access = FakeAccessService;
    type Identity = FakeIdentityService;
    type Authentication = FakeAuthenticationService;
    type WorkItems = FakeWorkItemService;
    type Comments = FakeCommentService;
    type Tags = FakeTagService;
    type Sprints = FakeSprintService;
    type Releases = FakeReleaseService;
    type Boards = FakeBoardService;
    type Views = FakeViewService;
    type Audit = FakeAuditService;
    type Maintenance = FakeMaintenanceService;

    fn projects(&self) -> &Self::Projects {
        &self.projects
    }

    fn access(&self) -> &Self::Access {
        &self.access
    }

    fn identity(&self) -> &Self::Identity {
        &self.identity
    }

    fn authentication(&self) -> &Self::Authentication {
        &self.authentication
    }

    fn work_items(&self) -> &Self::WorkItems {
        &self.work_items
    }

    fn comments(&self) -> &Self::Comments {
        &self.comments
    }

    fn tags(&self) -> &Self::Tags {
        &self.tags
    }

    fn sprints(&self) -> &Self::Sprints {
        &self.sprints
    }

    fn releases(&self) -> &Self::Releases {
        &self.releases
    }

    fn boards(&self) -> &Self::Boards {
        &self.boards
    }

    fn views(&self) -> &Self::Views {
        &self.views
    }

    fn audit(&self) -> &Self::Audit {
        &self.audit
    }

    fn maintenance(&self) -> &Self::Maintenance {
        &self.maintenance
    }
}
