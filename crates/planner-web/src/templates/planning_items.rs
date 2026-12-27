//! The Work Items of a Sprint or a Release on its item page, in three groups, with their
//! progress (FR-SPR-030…036, FR-REL-027…029).
//!
//! One view model, [`PlanningSection`], and one fragment, `fragments/planning_items.html`, serve
//! both pages. The groups are shown whole, with no pagination block (FR-SPR-033): the counts and
//! the progress are the lengths of the groups the business layer returns from one read.
//! Addresses are written through [`fmt::Display`], so a render allocates nothing for them
//! (LA28, testing.md T9).

use std::fmt;

use planner_business_contracts::dto::{
    FilterField, PlanningItem, PlanningItems, PlanningTarget, WorkItemState,
};
use planner_domain::values::ProjectName;

/// One group as the fragment shows it (FR-SPR-030, FR-SPR-031).
#[derive(Debug, Clone, Copy)]
pub struct Group<'a> {
    /// The `id` of its section.
    pub id: &'static str,
    /// The name of the group.
    pub name: &'static str,
    /// The condition its Work Items satisfy.
    pub condition: &'static str,
    /// Every Work Item of the group, by ascending `id`.
    pub items: &'a [PlanningItem],
}

/// The canonical address of the Work Item list filtered to the open or to the closed Work Items
/// of a Sprint or a Release (FR-SPR-035, FR-REL-028; web-api.md Work Item filter, Canonical
/// form).
#[derive(Debug, Clone, Copy)]
pub struct StateUrl<'a> {
    project: &'a ProjectName,
    target: PlanningTarget,
    state: WorkItemState,
}

impl fmt::Display for StateUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (field, id) = match self.target {
            PlanningTarget::Sprint(id) => (FilterField::Sprint, id.get()),
            PlanningTarget::Release(id) => (FilterField::Release, id.get()),
        };
        write!(
            f,
            "/projects/{}/workitems?{}={id}&{}={}",
            self.project.as_str(),
            field.as_str(),
            FilterField::State.as_str(),
            self.state.as_str()
        )
    }
}

/// The section of an item page below the Sprint or the Release: the progress, the links to the
/// Work Item list and the three groups. Read-only, and the same for every user who can consult
/// the project (FR-SPR-036, FR-REL-029).
#[derive(Debug, Clone, Copy)]
pub struct PlanningSection<'a> {
    /// The project's name.
    pub project: &'a ProjectName,
    /// The Sprint or the Release.
    pub target: PlanningTarget,
    /// Its Work Items.
    pub items: &'a PlanningItems,
}

impl<'a> PlanningSection<'a> {
    /// The number of open Work Items.
    #[must_use]
    pub const fn open(&self) -> usize {
        self.items.unstarted.len() + self.items.ongoing.len()
    }

    /// The number of closed Work Items.
    #[must_use]
    pub const fn closed(&self) -> usize {
        self.items.completed.len()
    }

    /// The number of Work Items.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.open() + self.closed()
    }

    /// The progress, ⌊100 × closed / total⌋, so 100 only when every Work Item is closed; `None`
    /// without a Work Item (FR-SPR-034).
    #[must_use]
    pub const fn percent(&self) -> Option<usize> {
        // No overflow: a project holds at most 2^24 - 1 Work Items (D2).
        (self.closed() * 100).checked_div(self.total())
    }

    /// The Work Item list filtered to the open Work Items (FR-SPR-035).
    #[must_use]
    pub const fn open_url(&self) -> StateUrl<'a> {
        self.state_url(WorkItemState::Open)
    }

    /// The Work Item list filtered to the closed Work Items (FR-SPR-035).
    #[must_use]
    pub const fn closed_url(&self) -> StateUrl<'a> {
        self.state_url(WorkItemState::Closed)
    }

    const fn state_url(&self, state: WorkItemState) -> StateUrl<'a> {
        StateUrl {
            project: self.project,
            target: self.target,
            state,
        }
    }

    /// The groups, in their order (FR-SPR-030).
    #[must_use]
    pub fn groups(&self) -> [Group<'a>; 3] {
        [
            Group {
                id: "unstarted",
                name: "Unstarted",
                condition: "open and unassigned",
                items: &self.items.unstarted,
            },
            Group {
                id: "ongoing",
                name: "Ongoing",
                condition: "open and assigned",
                items: &self.items.ongoing,
            },
            Group {
                id: "completed",
                name: "Completed",
                condition: "closed",
                items: &self.items.completed,
            },
        ]
    }
}
