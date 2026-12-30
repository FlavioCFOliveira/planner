//! `WorkItemQuery`: the Work Item filter after the business layer has resolved it
//! (layered-architecture.md, Work Item query; web-api.md W21).
//!
//! Ids only, no text but the search pattern, no special value left unresolved: `Me` and
//! `Current` never reach this type. One hand-written builder of the MariaDB data layer renders
//! it into the conditions of `IWorkItemRepository::list_view`, `IBoardCardRepository::page`,
//! `IBoardCardRepository::page_up_to` and `IBoardCardRepository::count_by_column`. It is not a generated `Filter` (R2, CG8): its
//! lists and repeated `EXISTS` vary in length.

use planner_domain::enums::{AuditAction, ReleaseState, WorkItemKind};
use planner_domain::ids::{ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::time::UtcDate;

/// The conditions of a filtered Work Item list or card page, joined with `AND`, and the free
/// text (FR-VIEW-043). An empty query selects every Work Item. Each list holds 1 to 50 values
/// and a query at most 20 conditions plus the search (FR-VIEW-044); a list that is empty is
/// refused by the data layer (LA19).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemQuery {
    /// The conditions, each satisfied (FR-VIEW-043).
    pub conditions: Vec<Condition>,
    /// The free text (FR-VIEW-041).
    pub search: Option<Search>,
}

impl WorkItemQuery {
    /// True when the query selects every Work Item: no condition and no search.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.conditions.is_empty() && self.search.is_none()
    }
}

/// One condition of a [`WorkItemQuery`] (FR-VIEW-037, FR-VIEW-039).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    /// `assignee` `=` a user.
    AssigneeIs(UserId),
    /// `assignee` `!=` users: no assignee, or another one.
    AssigneeNotIn(Vec<UserId>),
    /// `assignee` `||` users.
    AssigneeIn(Vec<UserId>),
    /// `assignee` `=` `None`.
    AssigneeNone,
    /// `assignee` `=` `Any`.
    AssigneeAny,
    /// One tag of `tag` `=`: several give "every tag" (FR-VIEW-037).
    TagHas(TagId),
    /// `tag` `!=` tags: none of them.
    TagNoneOf(Vec<TagId>),
    /// `tag` `||` tags: at least one of them.
    TagAnyOf(Vec<TagId>),
    /// `tag` `=` `None`: no tag at all.
    TagNone,
    /// `tag` `=` `Any`: at least one tag.
    TagAny,
    /// `sprint` `=` a Sprint.
    SprintIs(SprintId),
    /// `sprint` `!=` a Sprint: no Sprint, or another one.
    SprintNot(SprintId),
    /// `sprint` `=` `None`.
    SprintNone,
    /// `sprint` `=` `Any`.
    SprintAny,
    /// `release` `=` a Release.
    ReleaseIs(ReleaseId),
    /// `release` `!=` a Release: no Release, or another one.
    ReleaseNot(ReleaseId),
    /// `release` `=` `None`.
    ReleaseNone,
    /// `release` `=` `Any`.
    ReleaseAny,
    /// `release` `=` `Released` or `Unreleased`: the Work Item's Release is in that state.
    ReleaseStateIs(ReleaseState),
    /// `release` `!=` `Released` or `Unreleased`: no Release, or a Release not in that state.
    ReleaseStateNot(ReleaseState),
    /// `kind` `=` or `||` kinds.
    KindIn(Vec<WorkItemKind>),
    /// `kind` `!=` kinds.
    KindNotIn(Vec<WorkItemKind>),
    /// `parent` `=` a Work Item.
    ParentIs(WorkItemId),
    /// `parent` `!=` a Work Item: no parent, or another one.
    ParentNot(WorkItemId),
    /// `parent` `=` `None`.
    ParentNone,
    /// `parent` `=` `Any`.
    ParentAny,
    /// Another Work Item than this one (FR-VIEW-078).
    IdNot(WorkItemId),
    /// Not already linked as blocking this Work Item (FR-VIEW-078).
    NotBlocking(WorkItemId),
    /// Not already linked as blocked by this Work Item (FR-VIEW-078).
    NotBlockedBy(WorkItemId),
    /// `state` `=` `open`: `closeddt` NULL (FR-VIEW-042).
    Open,
    /// `state` `=` `closed`: `closeddt` set (FR-VIEW-042).
    Closed,
    /// Satisfied by no Work Item: `sprint` `=` `Current` with no active Sprint, or a `#<id>`
    /// search beyond the id range (FR-VIEW-039, FR-VIEW-041).
    Never,
}

/// The free text of a query (FR-VIEW-041).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
    /// The title contains the text, ignoring letter case only: the text as the business layer
    /// trimmed it; the data layer builds its escaped `LIKE` pattern.
    Title(String),
    /// `#<digits>`: only the Work Item of this id.
    Id(WorkItemId),
}

/// The free text of a Sprint, Release, tag, member, user or project list, `I` being the id that
/// `#<digits>` names: FR-VIEW-041 over the `name` (BR-SPR-004, BR-REL-003) or the written form of a
/// tag (BR-TAG-004), or the search of BR-ACC-004 over the name to display and the `email` of a member
/// or of a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameSearch<I> {
    /// The text searched contains this one, ignoring letter case only, but for a member or a user,
    /// whose accents are ignored too (BR-ACC-004): the text as the business layer trimmed it; the data
    /// layer builds its escaped `LIKE` pattern.
    Name(String),
    /// `#<digits>`: only the row of this id.
    Id(I),
    /// `#<digits>` beyond the id range: no row.
    Nothing,
}

/// The entries of an audit log that a list wants, its conditions combined by AND; the default has
/// none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditQuery {
    /// Only entries of this action.
    pub action: Option<AuditAction>,
    /// Only the entries that the free text finds.
    pub search: Option<AuditSearch>,
    /// Only entries of this UTC date or later.
    pub from: Option<UtcDate>,
    /// Only entries of this UTC date, to its last millisecond, or earlier.
    pub to: Option<UtcDate>,
}

/// The entries that the free text of an audit log finds, as the business layer decided its meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditSearch {
    /// Entries about the object of this id, whatever its type.
    Object(u32),
    /// Entries of these users; none for an empty list.
    Users(Vec<UserId>),
    /// No entry.
    Nothing,
}
