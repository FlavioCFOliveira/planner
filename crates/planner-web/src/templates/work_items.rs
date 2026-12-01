//! The Work Item list and its row fragments (FR-VIEW-001, FR-VIEW-002, FR-VIEW-006; web-api.md
//! W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). The row markup
//! is the `wi_row` macro of `macros.html`, shared by the list page, the following-page fragment
//! and the one-row fragment.

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    CallerContext, ProjectContext, ReleaseView, ResultPage, SprintView,
};
use planner_domain::entities::WorkItem;
use planner_domain::ids::{ReleaseId, SprintId, WorkItemId};
use planner_domain::values::ProjectName;

use super::filters;

/// The active filters of the Work Item list: `sprint`, `release`, `parent`
/// (FR-VIEW-002, FR-VIEW-006; web-api.md WEBSITE routes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkItemFilters {
    /// The Sprint filter.
    pub sprint: Option<SprintId>,
    /// The Release filter.
    pub release: Option<ReleaseId>,
    /// The parent filter (children of one Work Item, FR-WI-015).
    pub parent: Option<WorkItemId>,
}

impl WorkItemFilters {
    /// The list URL `/projects/{p}/workitems` with these filters, for the pager (W7 Pages).
    #[must_use]
    pub const fn url(self, project: &ProjectName) -> WorkItemListUrl<'_> {
        WorkItemListUrl {
            project,
            filters: self,
        }
    }
}

/// `/projects/{p}/workitems?sprint=…&release=…&parent=…`, written with only the set filters.
#[derive(Debug, Clone, Copy)]
pub struct WorkItemListUrl<'a> {
    project: &'a ProjectName,
    filters: WorkItemFilters,
}

impl fmt::Display for WorkItemListUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/projects/{}/workitems", self.project.as_str())?;
        let mut separator = '?';
        if let Some(sprint) = self.filters.sprint {
            write!(f, "{separator}sprint={}", sprint.get())?;
            separator = '&';
        }
        if let Some(release) = self.filters.release {
            write!(f, "{separator}release={}", release.get())?;
            separator = '&';
        }
        if let Some(parent) = self.filters.parent {
            write!(f, "{separator}parent={}", parent.get())?;
        }
        Ok(())
    }
}

/// `wi_list.html`: the Work Item list of `/projects/{p}/workitems`, its filter form and, when
/// `can_write`, "New Work Item" loading `…/workitems/new` (FR-VIEW-002, FR-VIEW-006).
#[derive(Debug, Template)]
#[template(path = "wi_list.html")]
pub struct WorkItemList<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of Work Items under `filters`.
    pub page: &'a ResultPage<WorkItem, WorkItemId>,
    /// The project's Sprints: the options of the Sprint filter.
    pub sprints: &'a [SprintView],
    /// The project's Releases: the options of the Release filter.
    pub releases: &'a [ReleaseView],
    /// The active filters.
    pub filters: WorkItemFilters,
}

/// `fragments/wi_rows.html`: the rows of a following page, with the pager row carrying the
/// active filters (web-api.md W7 Pages).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_rows.html")]
pub struct WorkItemRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of Work Items under `filters`.
    pub page: &'a ResultPage<WorkItem, WorkItemId>,
    /// The active filters.
    pub filters: WorkItemFilters,
}

/// `fragments/wi_row.html`: one row, the response to `POST /projects/{p}/workitems`.
#[derive(Debug, Template)]
#[template(path = "fragments/wi_row.html")]
pub struct WorkItemRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The created Work Item.
    pub item: &'a WorkItem,
}

crate::render_size!(WorkItemList<'_>, WorkItemRows<'_>, WorkItemRow<'_>);
