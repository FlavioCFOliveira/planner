//! `Services`: the implementation of the [`IServices`] registry (LA15, LA20).
//!
//! The registry is generic over the 13 unit types, one type parameter per unit, so every
//! accessor dispatches statically to the concrete `<Unit>Service` (LA3). It constructs nothing:
//! the dependency-injection container of `planner-server` builds every unit and hands them to
//! [`Services::new`] (LA20).

use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;

/// The units passed to [`Services::new`], one field per business unit.
///
/// A named-field struct keeps the 13 arguments of the constructor from being swapped silently
/// when two units happen to share a type in a test.
#[derive(Debug)]
pub struct Units<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma> {
    /// The projects unit.
    pub projects: Pr,
    /// The access unit.
    pub access: Ac,
    /// The identity unit.
    pub identity: Id,
    /// The authentication unit.
    pub authentication: Au,
    /// The work items unit.
    pub work_items: Wi,
    /// The comments unit.
    pub comments: Co,
    /// The tags unit.
    pub tags: Ta,
    /// The sprints unit.
    pub sprints: Sp,
    /// The releases unit.
    pub releases: Re,
    /// The boards unit.
    pub boards: Bo,
    /// The views unit.
    pub views: Vi,
    /// The audit unit.
    pub audit: Aud,
    /// The maintenance unit.
    pub maintenance: Ma,
}

/// The registry of the 13 business units, generic over each unit's type (LA3, LA15).
#[derive(Debug)]
pub struct Services<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma> {
    #[expect(
        clippy::type_complexity,
        reason = "one type parameter per business unit is the registry's design (LA3)"
    )]
    units: Units<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma>,
}

impl<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma>
    Services<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma>
{
    /// Builds the registry from the units the container already built (LA20).
    #[must_use]
    #[expect(
        clippy::type_complexity,
        reason = "one type parameter per business unit is the registry's design (LA3)"
    )]
    pub fn new(units: Units<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma>) -> Self {
        Self { units }
    }
}

impl<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma> IServices
    for Services<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma>
where
    Pr: IProjectService + 'static,
    Ac: IAccessService + 'static,
    Id: IIdentityService + 'static,
    Au: IAuthenticationService + 'static,
    Wi: IWorkItemService + 'static,
    Co: ICommentService + 'static,
    Ta: ITagService + 'static,
    Sp: ISprintService + 'static,
    Re: IReleaseService + 'static,
    Bo: IBoardService + 'static,
    Vi: IViewService + 'static,
    Aud: IAuditService + 'static,
    Ma: IMaintenanceService + 'static,
{
    type Projects = Pr;
    type Access = Ac;
    type Identity = Id;
    type Authentication = Au;
    type WorkItems = Wi;
    type Comments = Co;
    type Tags = Ta;
    type Sprints = Sp;
    type Releases = Re;
    type Boards = Bo;
    type Views = Vi;
    type Audit = Aud;
    type Maintenance = Ma;

    fn projects(&self) -> &Pr {
        &self.units.projects
    }
    fn access(&self) -> &Ac {
        &self.units.access
    }
    fn identity(&self) -> &Id {
        &self.units.identity
    }
    fn authentication(&self) -> &Au {
        &self.units.authentication
    }
    fn work_items(&self) -> &Wi {
        &self.units.work_items
    }
    fn comments(&self) -> &Co {
        &self.units.comments
    }
    fn tags(&self) -> &Ta {
        &self.units.tags
    }
    fn sprints(&self) -> &Sp {
        &self.units.sprints
    }
    fn releases(&self) -> &Re {
        &self.units.releases
    }
    fn boards(&self) -> &Bo {
        &self.units.boards
    }
    fn views(&self) -> &Vi {
        &self.units.views
    }
    fn audit(&self) -> &Aud {
        &self.units.audit
    }
    fn maintenance(&self) -> &Ma {
        &self.units.maintenance
    }
}
