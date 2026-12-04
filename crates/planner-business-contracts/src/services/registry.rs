//! `IServices`: the registry of every `I<Unit>Service` (LA15).
//!
//! The presentation layer is generic over `S: IServices` and reaches each unit through its
//! accessor, with static dispatch (LA3, LA15). The registry is built by the dependency-injection
//! container of `planner-server` (LA20); its implementation is `Services`, generic over the 13
//! unit types, in `planner-business`.

use super::access::IAccessService;
use super::audit::IAuditService;
use super::authentication::IAuthenticationService;
use super::boards::IBoardService;
use super::comments::ICommentService;
use super::identity::IIdentityService;
use super::maintenance::IMaintenanceService;
use super::projects::IProjectService;
use super::releases::IReleaseService;
use super::sprints::ISprintService;
use super::tags::ITagService;
use super::views::IViewService;
use super::work_items::IWorkItemService;

/// The registry of the services of the 13 business units, one associated type and one
/// accessor per unit (layered-architecture.md, Contracts; LA15).
pub trait IServices: Send + Sync + 'static {
    /// The projects unit.
    type Projects: IProjectService;
    /// The access unit.
    type Access: IAccessService;
    /// The identity unit.
    type Identity: IIdentityService;
    /// The authentication unit.
    type Authentication: IAuthenticationService;
    /// The work items unit.
    type WorkItems: IWorkItemService;
    /// The comments unit.
    type Comments: ICommentService;
    /// The tags unit.
    type Tags: ITagService;
    /// The sprints unit.
    type Sprints: ISprintService;
    /// The releases unit.
    type Releases: IReleaseService;
    /// The boards unit.
    type Boards: IBoardService;
    /// The views unit.
    type Views: IViewService;
    /// The audit unit.
    type Audit: IAuditService;
    /// The maintenance unit.
    type Maintenance: IMaintenanceService;

    /// The projects unit.
    fn projects(&self) -> &Self::Projects;
    /// The access unit.
    fn access(&self) -> &Self::Access;
    /// The identity unit.
    fn identity(&self) -> &Self::Identity;
    /// The authentication unit.
    fn authentication(&self) -> &Self::Authentication;
    /// The work items unit.
    fn work_items(&self) -> &Self::WorkItems;
    /// The comments unit.
    fn comments(&self) -> &Self::Comments;
    /// The tags unit.
    fn tags(&self) -> &Self::Tags;
    /// The sprints unit.
    fn sprints(&self) -> &Self::Sprints;
    /// The releases unit.
    fn releases(&self) -> &Self::Releases;
    /// The boards unit.
    fn boards(&self) -> &Self::Boards;
    /// The views unit.
    fn views(&self) -> &Self::Views;
    /// The audit unit.
    fn audit(&self) -> &Self::Audit;
    /// The maintenance unit.
    fn maintenance(&self) -> &Self::Maintenance;
}
