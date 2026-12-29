//! The activity of a Work Item on its item page: its comments and the history of its changes in
//! one paged list (FR-VIEW-079 to FR-VIEW-088, FR-CMT-016, FR-AUD-022).
//!
//! The words of the history are presentation: [`history_lines`] builds them from the structured
//! fields of an audit entry and the names the business layer read with it. A line is a list of
//! [`Part`]s, which the macro `history_part` of `macros.html` writes, so that every name reaches
//! the page as escaped text. The descriptions of the project audit log stay those of
//! [`super::audit`] (FR-AUD-008).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    ActivityItem, ActivityNames, ActivityShow, AuditEntryView, CommentView, ProjectContext,
    UserRef, WorkItemActivityView,
};
use planner_domain::entities::{
    AuditChange, AuditEntry, AuditValue, ChangeDetail, FIELD_BOARD_COLUMN, Tag,
};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity};
use planner_domain::ids::{BoardColumnId, BoardId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{DeviceId, ProjectName};

use super::comments::CommentsAt;
use super::filters::{self, UserName, user_name};
use super::pagination::{ListOrder, PageAddress, PageBlock, Swap};
use super::work_items::{ChildrenAt, ItemUrl};

/// The parameter of what the activity shows (FR-VIEW-083).
pub const ACTIVITY: &str = "activity";

/// The parameter of the order of the activity (FR-VIEW-083).
pub const ACTIVITY_ORDER: &str = "activity_order";

/// The parameter of the page of the activity (FR-VIEW-083, FR-PLT-030).
pub const ACTIVITY_PAGE: &str = "activity_page";

/// The parameter of the page size of the activity (FR-VIEW-083, FR-PLT-040).
pub const ACTIVITY_LIMIT: &str = "activity_limit";

/// The value of [`ACTIVITY`] for `show`; `None` for the default, which no address carries.
#[must_use]
pub const fn show_param(show: ActivityShow) -> Option<&'static str> {
    match show {
        ActivityShow::All => None,
        ActivityShow::Comments => Some("comments"),
        ActivityShow::History => Some("history"),
    }
}

/// The part of the activity an address asks for (FR-VIEW-083).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityAt {
    /// What is shown.
    pub show: ActivityShow,
    /// The order that the address gives, as the business layer read it; `None` when it gives none,
    /// and the activity is then in its own order, oldest first (FR-VIEW-082).
    pub order: Option<ListOrder>,
    /// The page size, when the address carries one.
    pub limit: Option<u16>,
    /// The page, 1-based.
    pub page: u32,
}

impl ActivityAt {
    /// All the activity, in its own order, at its first page: what an address without parameters
    /// shows.
    pub const FIRST: Self = Self {
        show: ActivityShow::All,
        order: None,
        limit: None,
        page: 1,
    };

    /// True when the newest items come first (`activity_order=desc`).
    #[must_use]
    pub const fn newest_first(self) -> bool {
        matches!(self.order, Some(ListOrder::Desc))
    }

    /// Everything but the page kept, at the page `page`.
    #[must_use]
    pub const fn at_page(self, page: u32) -> Self {
        Self { page, ..self }
    }
}

/// A piece of a line of history (FR-VIEW-085, FR-VIEW-086).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'a> {
    /// Words, with the spaces around the value they stand beside.
    Text(&'static str),
    /// An emphasised value.
    Value(&'a str),
    /// An emphasised date.
    Date(UtcDate),
    /// An emphasised date-time.
    DateTime(UtcDateTimeMs),
    /// A user, by the name to display.
    User(&'a UserRef),
    /// A user of no profile, by id.
    UnknownUser(UserName<'a>),
    /// A Work Item that exists, as a link.
    WorkItem {
        /// Its id.
        id: u32,
        /// Its present title.
        title: &'a str,
    },
    /// A Work Item that no longer exists: `#72 (deleted)`.
    DeletedWorkItem(u32),
    /// A Sprint that exists, as a link.
    Sprint {
        /// Its id.
        id: u16,
        /// Its present name.
        name: &'a str,
    },
    /// A Release that exists, as a link.
    Release {
        /// Its id.
        id: u16,
        /// Its present name.
        name: &'a str,
    },
    /// A tag, as its pill.
    Tag(&'a Tag),
    /// Any other object that no longer exists: `a deleted tag (#5)`.
    Deleted {
        /// `tag`, `Sprint`, `Release`, `list` or `board`.
        what: &'static str,
        /// Its id.
        id: u32,
    },
}

/// One change of an entry: its icon and its words, which follow the name of the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine<'a> {
    /// The Tabler icon of the kind of change; the words say it too.
    pub icon: &'static str,
    /// The words.
    pub parts: Vec<Part<'a>>,
}

impl HistoryLine<'_> {
    fn words(icon: &'static str, text: &'static str) -> Self {
        Self {
            icon,
            parts: vec![Part::Text(text)],
        }
    }
}

/// The lines of the history for `entry`: one per changed field, the state first, then the board
/// column, then the others in the order of the entry (FR-VIEW-085).
#[must_use]
pub fn history_lines<'a>(
    entry: &'a AuditEntry<ProjectAuditEntity>,
    names: &'a ActivityNames,
) -> Vec<HistoryLine<'a>> {
    match entry.action() {
        AuditAction::Create => return vec![HistoryLine::words("plus", "created this Work Item")],
        AuditAction::Delete => return vec![HistoryLine::words("x", "deleted this Work Item")],
        AuditAction::Modify => {}
    }
    let mut changes: Vec<&AuditChange> = entry.changes().unwrap_or_default().iter().collect();
    if changes.is_empty() {
        return vec![HistoryLine::words(
            "history",
            "changed this Work Item (details not recorded)",
        )];
    }
    changes.sort_by_key(|change| match change.field() {
        "closeddt" => 0,
        FIELD_BOARD_COLUMN => 1,
        _ => 2,
    });
    changes
        .into_iter()
        .map(|change| history_line(change, names))
        .collect()
}

/// The line of one changed field; a field this page does not know is named as the log names it.
fn history_line<'a>(change: &'a AuditChange, names: &'a ActivityNames) -> HistoryLine<'a> {
    let field = change.field();
    let known = match change.detail() {
        ChangeDetail::NameOnly if field == "desc" => {
            Some(("pencil", vec![Part::Text("changed the description")]))
        }
        ChangeDetail::BoardColumn {
            board,
            before,
            after,
        } => Some((
            "layout-kanban",
            moved_column(*board, *before, *after, names),
        )),
        ChangeDetail::Values { before, after } => value_line(field, before, after, names),
        _ => None,
    };
    let (icon, parts) =
        known.unwrap_or_else(|| ("history", vec![Part::Text("changed "), Part::Value(field)]));
    HistoryLine { icon, parts }
}

/// The icon and the words of a field recorded with its values.
fn value_line<'a>(
    field: &'static str,
    before: &'a AuditValue,
    after: &'a AuditValue,
    names: &'a ActivityNames,
) -> Option<(&'static str, Vec<Part<'a>>)> {
    let line = match field {
        "title" => (
            "pencil",
            joined(
                "changed the title from ",
                &scalar(before)?,
                " to ",
                &scalar(after)?,
            ),
        ),
        "closeddt" if *after == AuditValue::Absent => {
            ("refresh", vec![Part::Text("reopened this Work Item")])
        }
        "closeddt" => ("check", vec![Part::Text("closed this Work Item")]),
        "planstart" | "planend" | "starteddt" => ("calendar", date_line(field, before, after)?),
        "parent" => ("subtask", parent_line(before, after, names)?),
        "sprint" => ("run", membership(before, after, |id| sprint(id, names))?),
        "release" => (
            "package",
            membership(before, after, |id| release(id, names))?,
        ),
        "assignee" => ("user", assignee_line(before, after, names)?),
        "tags" => ("tags", tags_line(before, after, names)?),
        "blocked_by" => (
            "lock",
            links_line(
                ["marked this as blocked by ", "removed the block by "],
                before,
                after,
                names,
            )?,
        ),
        "blocks" => (
            "lock",
            links_line(
                ["marked this as blocking ", "removed the block on "],
                before,
                after,
                names,
            )?,
        ),
        _ => return None,
    };
    Some(line)
}

/// The line of a planned date or of the start.
fn date_line<'a>(
    field: &str,
    before: &'a AuditValue,
    after: &'a AuditValue,
) -> Option<Vec<Part<'a>>> {
    let [set, changed, cleared] = match field {
        "planstart" => [
            "set the planned start to ",
            "changed the planned start from ",
            "removed the planned start ",
        ],
        "planend" => [
            "set the planned end to ",
            "changed the planned end from ",
            "removed the planned end ",
        ],
        _ => [
            "set the start to ",
            "changed the start from ",
            "removed the start ",
        ],
    };
    match (scalar(before), scalar(after)) {
        (None, Some(new)) => Some(phrase(set, &new)),
        (Some(old), Some(new)) => Some(joined(changed, &old, " to ", &new)),
        (Some(old), None) => Some(phrase(cleared, &old)),
        (None, None) => None,
    }
}

fn parent_line<'a>(
    before: &AuditValue,
    after: &AuditValue,
    names: &'a ActivityNames,
) -> Option<Vec<Part<'a>>> {
    let item = |id| [work_item(id, names)];
    match (id(before).map(item), id(after).map(item)) {
        (None, Some(new)) => {
            let mut parts = phrase("added ", &new);
            parts.push(Part::Text(" as parent"));
            Some(parts)
        }
        (Some(old), Some(new)) => Some(joined("changed the parent from ", &old, " to ", &new)),
        (Some(old), None) => Some(phrase("removed the parent ", &old)),
        (None, None) => None,
    }
}

fn assignee_line<'a>(
    before: &AuditValue,
    after: &AuditValue,
    names: &'a ActivityNames,
) -> Option<Vec<Part<'a>>> {
    let person = |id| [user(id, names)];
    match (id(before).map(person), id(after).map(person)) {
        (None, Some(new)) => Some(phrase("assigned this to ", &new)),
        (Some(old), Some(new)) => Some(joined("assigned this to ", &new, " and unassigned ", &old)),
        (Some(old), None) => Some(phrase("unassigned ", &old)),
        (None, None) => None,
    }
}

/// The tags added, then the tags removed.
fn tags_line<'a>(
    before: &AuditValue,
    after: &AuditValue,
    names: &'a ActivityNames,
) -> Option<Vec<Part<'a>>> {
    let (added, removed) = difference(before, after)?;
    Some(both(&added, &removed, ["added ", "removed "], |ids| {
        tag_set(ids, names)
    }))
}

/// The Work Items linked, then those unlinked, each group after its `words`.
fn links_line<'a>(
    words: [&'static str; 2],
    before: &AuditValue,
    after: &AuditValue,
    names: &'a ActivityNames,
) -> Option<Vec<Part<'a>>> {
    let (added, removed) = difference(before, after)?;
    Some(both(&added, &removed, words, |ids| {
        let mut parts = Vec::with_capacity(ids.len() * 2);
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                parts.push(Part::Text(", "));
            }
            parts.push(work_item(*id, names));
        }
        parts
    }))
}

/// `words` then `value`.
fn phrase<'a>(words: &'static str, value: &[Part<'a>]) -> Vec<Part<'a>> {
    let mut parts = vec![Part::Text(words)];
    parts.extend_from_slice(value);
    parts
}

/// `words`, `first`, `between`, `second`.
fn joined<'a>(
    words: &'static str,
    first: &[Part<'a>],
    between: &'static str,
    second: &[Part<'a>],
) -> Vec<Part<'a>> {
    let mut parts = phrase(words, first);
    parts.extend(phrase(between, second));
    parts
}

/// The line of a Sprint or a Release set, changed or cleared; `named` writes one with its noun.
fn membership<'a>(
    before: &AuditValue,
    after: &AuditValue,
    named: impl Fn(u32) -> Vec<Part<'a>>,
) -> Option<Vec<Part<'a>>> {
    match (id(before).map(&named), id(after).map(&named)) {
        (None, Some(new)) => Some(phrase("added this to ", &new)),
        (Some(old), Some(new)) => Some(joined("moved this from ", &old, " to ", &new)),
        (Some(old), None) => Some(phrase("removed this from ", &old)),
        (None, None) => None,
    }
}

/// What was added, then what was removed, each after its `words` and joined by `and`; an empty
/// set says nothing. `list` writes a set.
fn both<'a>(
    added: &[u32],
    removed: &[u32],
    [add, remove]: [&'static str; 2],
    list: impl Fn(&[u32]) -> Vec<Part<'a>>,
) -> Vec<Part<'a>> {
    let mut parts = Vec::new();
    if !added.is_empty() {
        parts.extend(phrase(add, &list(added)));
    }
    if !removed.is_empty() {
        if !parts.is_empty() {
            parts.push(Part::Text(" and "));
        }
        parts.extend(phrase(remove, &list(removed)));
    }
    parts
}

/// The move of a card between two columns of a board (FR-AUD-021).
fn moved_column(
    board: BoardId,
    before: BoardColumnId,
    after: BoardColumnId,
    names: &ActivityNames,
) -> Vec<Part<'_>> {
    let column = |id: BoardColumnId| {
        let known = names.columns.iter().find(|c| c.id == id);
        let part = known.and_then(|c| match (c.kind, &c.tag) {
            (BoardColumnKind::Open, _) => Some(Part::Value("Open")),
            (BoardColumnKind::Closed, _) => Some(Part::Value("Closed")),
            (BoardColumnKind::Tag(_), Some(tag)) => Some(Part::Tag(tag)),
            (BoardColumnKind::Tag(_), None) => None,
        });
        [part.unwrap_or(Part::Deleted {
            what: "list",
            id: u32::from(id.get()),
        })]
    };
    let mut parts = joined("moved this from ", &column(before), " to ", &column(after));
    if let Some(known) = names.boards.iter().find(|b| b.id == board) {
        parts.extend([
            Part::Text(" on the board "),
            Part::Value(known.name.as_str()),
        ]);
    } else {
        parts.extend([
            Part::Text(" on "),
            Part::Deleted {
                what: "board",
                id: u32::from(board.get()),
            },
        ]);
    }
    parts
}

/// The value of a field that is shown as recorded; `None` for an absent one.
fn scalar(value: &AuditValue) -> Option<[Part<'_>; 1]> {
    match value {
        AuditValue::Text(text) => Some([Part::Value(text)]),
        AuditValue::Date(date) => Some([Part::Date(*date)]),
        AuditValue::DateTimeMs(at) => Some([Part::DateTime(*at)]),
        _ => None,
    }
}

/// The id a field refers to; `None` for an absent one.
const fn id(value: &AuditValue) -> Option<u32> {
    match value {
        AuditValue::Id(id) => Some(*id),
        _ => None,
    }
}

/// The ids in `after` and not in `before`, and the reverse; `None` when a side is no set.
fn difference(before: &AuditValue, after: &AuditValue) -> Option<(Vec<u32>, Vec<u32>)> {
    let (AuditValue::Ids(before), AuditValue::Ids(after)) = (before, after) else {
        return None;
    };
    let only = |a: &[u32], b: &[u32]| -> Vec<u32> {
        a.iter().copied().filter(|id| !b.contains(id)).collect()
    };
    let (added, removed) = (only(after, before), only(before, after));
    (!added.is_empty() || !removed.is_empty()).then_some((added, removed))
}

fn work_item(id: u32, names: &ActivityNames) -> Part<'_> {
    names
        .work_items
        .iter()
        .find(|item| item.id.get() == id)
        .map_or(Part::DeletedWorkItem(id), |item| Part::WorkItem {
            id,
            title: item.title.as_str(),
        })
}

fn user(id: u32, names: &ActivityNames) -> Part<'_> {
    names
        .users
        .iter()
        .find(|user| user.id.get() == id)
        .map_or(Part::UnknownUser(user_name(None, id)), Part::User)
}

fn sprint(id: u32, names: &ActivityNames) -> Vec<Part<'_>> {
    let known = names.sprints.iter().find(|s| u32::from(s.id.get()) == id);
    known.map_or_else(
        || vec![Part::Deleted { what: "Sprint", id }],
        |s| {
            vec![
                Part::Text("the Sprint "),
                Part::Sprint {
                    id: s.id.get(),
                    name: s.name.as_str(),
                },
            ]
        },
    )
}

fn release(id: u32, names: &ActivityNames) -> Vec<Part<'_>> {
    let known = names.releases.iter().find(|r| u32::from(r.id.get()) == id);
    known.map_or_else(
        || {
            vec![Part::Deleted {
                what: "Release",
                id,
            }]
        },
        |r| {
            vec![
                Part::Text("the Release "),
                Part::Release {
                    id: r.id.get(),
                    name: r.name.as_str(),
                },
            ]
        },
    )
}

/// `the tag [a]`, `the tags [a] [b]`, then each deleted one: `a deleted tag (#5)`.
fn tag_set<'a>(ids: &[u32], names: &'a ActivityNames) -> Vec<Part<'a>> {
    let (mut known, mut deleted) = (Vec::new(), Vec::new());
    for id in ids {
        match names.tags.iter().find(|t| u32::from(t.id.get()) == *id) {
            Some(tag) => known.push(Part::Tag(tag)),
            None => deleted.push(Part::Deleted {
                what: "tag",
                id: *id,
            }),
        }
    }
    let mut parts = Vec::new();
    if !known.is_empty() {
        parts.push(Part::Text(if known.len() == 1 {
            "the tag "
        } else {
            "the tags "
        }));
    }
    for (i, tag) in known.into_iter().enumerate() {
        if i > 0 {
            parts.push(Part::Text(" "));
        }
        parts.push(tag);
    }
    for tag in deleted {
        if !parts.is_empty() {
            parts.push(Part::Text(", "));
        }
        parts.push(tag);
    }
    parts
}

/// One item of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityRow<'a> {
    /// A comment.
    Comment {
        /// The comment with its author and flags.
        view: &'a CommentView,
        /// The author has a photo (FR-IDN-006).
        photo: bool,
    },
    /// An audit entry of the Work Item.
    Change {
        /// The entry with the user who made the change.
        view: &'a AuditEntryView<ProjectAuditEntity>,
        /// Its lines, at least one.
        lines: Vec<HistoryLine<'a>>,
    },
}

/// One link of the filter of the activity (FR-VIEW-081).
#[derive(Debug, Clone, Copy)]
pub struct ShowLink<'a> {
    /// `All activity`, `Comments` or `History`.
    pub label: &'static str,
    /// The items it shows.
    pub count: u64,
    /// The activity shown is this one.
    pub current: bool,
    /// The activity under it, at its first page, in the same order.
    pub href: ItemUrl<'a>,
}

/// The activity of a Work Item as its item page shows it.
#[derive(Debug, Clone)]
pub struct Activity<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    children: ChildrenAt,
    /// What is shown.
    pub at: ActivityAt,
    /// The items of the page.
    pub rows: Vec<ActivityRow<'a>>,
    total: u32,
    limit: u16,
    comments: u32,
    changes: u32,
    all: u32,
}

impl<'a> Activity<'a> {
    /// The page `at` of the activity `view` of the Work Item `wiid`, beside the part
    /// `children` of its children.
    #[must_use]
    pub fn new(
        project: &'a ProjectName,
        wiid: WorkItemId,
        view: &'a WorkItemActivityView,
        children: ChildrenAt,
        at: ActivityAt,
    ) -> Self {
        let rows = view
            .page
            .items
            .iter()
            .map(|item| match item {
                ActivityItem::Comment(comment) => ActivityRow::Comment {
                    view: comment,
                    photo: view.names.with_photo.contains(&comment.author.id),
                },
                ActivityItem::Change(change) => ActivityRow::Change {
                    view: change,
                    lines: history_lines(&change.entry, &view.names),
                },
            })
            .collect();
        Self {
            project,
            wiid,
            children,
            at,
            rows,
            total: view.page.total,
            limit: view.page.limit,
            comments: view.comments,
            changes: view.changes,
            all: view.all,
        }
    }

    /// The address of the item page with the activity `activity`.
    fn url(&self, activity: ActivityAt) -> ItemUrl<'a> {
        ItemUrl {
            project: self.project.as_str(),
            wiid: self.wiid.get(),
            children: self.children,
            activity,
        }
    }

    /// `All activity`, `Comments` and `History`, each at its first page (FR-VIEW-081).
    #[must_use]
    pub fn shows(&self) -> [ShowLink<'a>; 3] {
        let (comments, changes) = (u64::from(self.comments), u64::from(self.changes));
        [
            ("All activity", u64::from(self.all), ActivityShow::All),
            ("Comments", comments, ActivityShow::Comments),
            ("History", changes, ActivityShow::History),
        ]
        .map(|(label, count, show)| ShowLink {
            label,
            count,
            current: self.at.show == show,
            href: self.url(ActivityAt {
                show,
                page: 1,
                ..self.at
            }),
        })
    }

    /// All the activity, in the order shown: `Show all activity to comment` (FR-VIEW-084).
    #[must_use]
    pub fn all(&self) -> ItemUrl<'a> {
        self.url(ActivityAt {
            show: ActivityShow::All,
            page: 1,
            ..self.at
        })
    }

    /// The order that is not shown.
    const fn other_order(&self) -> ListOrder {
        if self.at.newest_first() {
            ListOrder::Asc
        } else {
            ListOrder::Desc
        }
    }

    /// The first page in the other order, showing the same (FR-VIEW-082).
    #[must_use]
    pub fn reordered(&self) -> ItemUrl<'a> {
        self.url(ActivityAt {
            order: Some(self.other_order()),
            page: 1,
            ..self.at
        })
    }

    /// True when only the history is shown, which has no comment form (FR-VIEW-084).
    #[must_use]
    pub const fn is_history(&self) -> bool {
        matches!(self.at.show, ActivityShow::History)
    }

    /// What stands in the place of the list when it is empty (FR-VIEW-088).
    #[must_use]
    pub const fn empty(&self) -> Option<&'static str> {
        if self.total > 0 {
            return None;
        }
        Some(match self.at.show {
            ActivityShow::All => "No activity yet",
            ActivityShow::Comments => "No comments yet",
            ActivityShow::History => "No changes recorded",
        })
    }

    /// The place of the comments of the list.
    #[must_use]
    pub const fn comments_at(&self) -> CommentsAt {
        CommentsAt::Page {
            children: self.children,
            activity: self.at,
        }
    }

    /// The address of the page shown, which the date-times complete with the id of their item
    /// (FR-VIEW-087).
    #[must_use]
    pub fn here(&self) -> ItemUrl<'a> {
        self.url(self.at)
    }

    /// The pagination block, whose links show the page in place (FR-PLT-030).
    #[must_use]
    pub fn block(&self) -> PageBlock<ActivityAddress<'a>> {
        let item = self.url(self.at);
        PageBlock {
            label: "Activity pagination",
            total: self.total,
            page: self.at.page,
            limit: self.limit,
            address: ActivityAddress { item, anchor: true },
            swap: Some(Swap {
                address: ActivityAddress {
                    item,
                    anchor: false,
                },
                target: "activity",
                from_page: true,
            }),
        }
    }
}

/// The addresses of the pages of the activity: the item page, the rest of its address kept, at
/// `#activity` for the link itself.
#[derive(Debug, Clone, Copy)]
pub struct ActivityAddress<'a> {
    item: ItemUrl<'a>,
    anchor: bool,
}

impl PageAddress for ActivityAddress<'_> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl {
            activity: self.item.activity.at_page(page),
            ..self.item
        };
        write!(f, "{item}")?;
        if self.anchor {
            f.write_str("#activity")?;
        }
        Ok(())
    }

    fn with_limit(mut self, limit: u16) -> Self {
        self.item.activity.limit = Some(limit);
        self
    }
}

/// True for a change that the WEBSITE did not make (FR-VIEW-085, FR-AUD-005).
#[must_use]
pub const fn via_cli(entry: &AuditEntry<ProjectAuditEntity>) -> bool {
    matches!(entry.deviceid(), DeviceId::Device(_))
}

/// `fragments/wi_activity.html`: the section `#activity` of the item page, the answer to a
/// comment created or deleted there (FR-VIEW-075, FR-VIEW-084).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_activity.html")]
pub struct ActivitySection<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item.
    pub wiid: WorkItemId,
    /// The activity.
    pub activity: Activity<'a>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(ActivitySection<'_>);
