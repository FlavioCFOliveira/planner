//! The project audit log of `/projects/{p}/audit` and the central audit log of `/admin/audit`
//! (FR-AUD-008, FR-AUD-010…012, FR-AUD-023…031; web-api.md Pagination, W7).
//!
//! Both pages are one template over `AuditListView<E>`, with `E` the
//! project or the platform entity. The readable description of an entry is display text built
//! here from its structured fields (LA30): [`AuditDescription`] writes
//! `<created|modified|deleted> <label> #<entityid>` straight into the template's output
//! (FR-AUD-008, example `created work item #123`). The links keep the filter, the page size and
//! the order that the address states; an address without an order has none in its links, and the
//! business layer gives the same one to each (web-api.md List pages).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{AuditListView, EmptyPlanningList, ProjectContext};
use planner_domain::entities::{AuditEntry, AuditValue, ChangeDetail};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::values::Color;

use super::filter_bar::{BarField, FieldBar, FieldListUrl, StateLink};
use super::filters::{self, DateTimeText};
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use crate::filter::{ListField, ListQuery};

/// The entity kind of an audit entry, with the label of its readable description (LA30).
pub trait AuditEntityLabel: Copy {
    /// The label: `work item`, `comment`, `tag`, `board`, `sprint`, `release`, `project`,
    /// `user`, `role` or `token` (FR-AUD-008).
    fn label(self) -> &'static str;
}

impl AuditEntityLabel for ProjectAuditEntity {
    fn label(self) -> &'static str {
        match self {
            Self::WorkItem => "work item",
            Self::Comment => "comment",
            Self::Tag => "tag",
            Self::Board => "board",
            Self::Sprint => "sprint",
            Self::Release => "release",
            Self::Project => "project",
        }
    }
}

impl AuditEntityLabel for PlatformAuditEntity {
    fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
            Self::Role => "role",
            Self::Token => "token",
        }
    }
}

/// What an entry with the action `action` says that was done (FR-AUD-008), also the label of the action
/// in the selector (FR-AUD-025).
const fn action_verb(action: AuditAction) -> &'static str {
    match action {
        AuditAction::Create => "created",
        AuditAction::Modify => "modified",
        AuditAction::Delete => "deleted",
    }
}

/// The readable description of an audit entry: `<created|modified|deleted> <label>
/// #<entityid>`, for example `created work item #123` (FR-AUD-008, LA30).
#[derive(Debug, Clone, Copy)]
pub struct AuditDescription<'a, E>(pub &'a AuditEntry<E>);

impl<E: AuditEntityLabel> fmt::Display for AuditDescription<'_, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", action_verb(self.0.action()), object(self.0))
    }
}

/// The object of an audit entry: `<label> #<entityid>`, for example `work item #123`.
#[derive(Debug, Clone, Copy)]
pub struct AuditObject<'a, E>(&'a AuditEntry<E>);

impl<E: AuditEntityLabel> fmt::Display for AuditObject<'_, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} #{}", self.0.entity().label(), self.0.entityid())
    }
}

/// The object of `entry`, which the control that shows all its changes names (FR-AUD-026).
#[must_use]
pub const fn object<E>(entry: &AuditEntry<E>) -> AuditObject<'_, E> {
    AuditObject(entry)
}

/// The readable description of `entry` (FR-AUD-008, LA30).
#[must_use]
pub const fn describe<E>(entry: &AuditEntry<E>) -> AuditDescription<'_, E> {
    AuditDescription(entry)
}

/// A value of a changed field as the WEBSITE displays it elsewhere (architecture.md Date-times
/// and audit changes): a text, or a colour shown as a swatch and its `#RRGGBB`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeValue {
    /// Display text.
    Text(String),
    /// A colour.
    Color(Color),
}

impl ChangeValue {
    /// The colour of the swatch, for a colour.
    #[must_use]
    pub const fn color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            Self::Text(_) => None,
        }
    }

    /// The text: the value, or a colour's `#RRGGBB`.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Color(c) => c.to_string(),
        }
    }
}

/// One rendered change of an entry: `label before → after tail` (LA30; architecture.md
/// Date-times and audit changes). No rule is evaluated here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeLine {
    /// The field name, or `card order of column #<id>`, or `column` for a board column.
    pub label: String,
    /// The previous and the new value; `None` for a long-text field and a card order.
    pub values: Option<(ChangeValue, ChangeValue)>,
    /// ` changed` after a long-text field, ` on board #<id>` after a board column.
    pub tail: String,
}

/// The text of a value of a changed field (architecture.md Date-times and audit changes).
fn change_value(value: &AuditValue) -> ChangeValue {
    let text = match value {
        AuditValue::Absent => "none".to_owned(),
        AuditValue::Bool(b) => b.to_string(),
        AuditValue::Id(id) => format!("#{id}"),
        AuditValue::Ids(ids) if ids.is_empty() => "none".to_owned(),
        AuditValue::Ids(ids) => ids
            .iter()
            .map(|id| format!("#{id}"))
            .collect::<Vec<_>>()
            .join(", "),
        AuditValue::Text(text) => text.clone(),
        AuditValue::Literal(literal) => (*literal).to_owned(),
        AuditValue::Date(date) => date.format(),
        AuditValue::DateTime(at) => DateTimeText::from(*at).to_string(),
        // Milliseconds truncated to the second, never rounded (FR-PLT-008).
        AuditValue::DateTimeMs(at) => DateTimeText::from(at.to_whole_seconds()).to_string(),
        AuditValue::Color(color) => return ChangeValue::Color(*color),
    };
    ChangeValue::Text(text)
}

/// The rendered changes of `entry`, one line per change, in the entry's order; empty for a
/// `create` or `delete` entry and for a `modify` entry written before the migration.
#[must_use]
pub fn change_lines<E: Copy>(entry: &AuditEntry<E>) -> Vec<ChangeLine> {
    entry
        .changes()
        .unwrap_or_default()
        .iter()
        .map(|change| match change.detail() {
            ChangeDetail::Values { before, after } => ChangeLine {
                label: change.field().to_owned(),
                values: Some((change_value(before), change_value(after))),
                tail: String::new(),
            },
            ChangeDetail::NameOnly => ChangeLine {
                label: change.field().to_owned(),
                values: None,
                tail: " changed".to_owned(),
            },
            ChangeDetail::CardOrder { column } => ChangeLine {
                label: format!("card order of column #{}", column.get()),
                values: None,
                tail: String::new(),
            },
            ChangeDetail::BoardColumn {
                board,
                before,
                after,
            } => ChangeLine {
                label: "column".to_owned(),
                values: Some((
                    ChangeValue::Text(format!("#{}", before.get())),
                    ChangeValue::Text(format!("#{}", after.get())),
                )),
                tail: format!(" on board #{}", board.get()),
            },
            ChangeDetail::WipLimit { tag, before, after } => {
                let limit = |l: &Option<planner_domain::values::WipLimit>| {
                    ChangeValue::Text(l.map_or_else(|| "none".to_owned(), |l| l.get().to_string()))
                };
                ChangeLine {
                    label: format!("WIP limit of the column of tag #{}", tag.get()),
                    values: Some((limit(before), limit(after))),
                    tail: String::new(),
                }
            }
        })
        .collect()
}

/// The path of an audit page: `/projects/{p}/audit` or `/admin/audit` (W7).
#[derive(Debug, Clone, Copy)]
pub struct AuditUrl<'a>(Option<&'a ProjectContext>);

impl fmt::Display for AuditUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(project) => write!(f, "/projects/{}/audit", project.name.as_str()),
            None => f.write_str("/admin/audit"),
        }
    }
}

/// The fields that the filter bar of an audit log suggests (BR-AUD-003).
const FIELDS: &[BarField] = &[
    BarField::literals(ListField::Action, AuditAction::LITERALS),
    BarField::day(ListField::From),
    BarField::day(ListField::To),
];

/// The canonical query of the filter applied to an audit log (FR-AUD-024).
#[must_use]
pub fn audit_query<E>(list: &AuditListView<E>) -> ListQuery<'_> {
    ListQuery {
        from: list.from,
        to: list.to,
        ..ListQuery::of(
            ListField::Action,
            list.action.map(AuditAction::as_str),
            list.search.as_deref(),
        )
    }
}

/// The icon of `action` and its class, before the description that says it.
#[must_use]
pub const fn action_icon(action: AuditAction) -> (&'static str, &'static str) {
    match action {
        AuditAction::Create => ("plus", "text-green"),
        AuditAction::Modify => ("pencil", ""),
        AuditAction::Delete => ("x", "text-red"),
    }
}

/// `audit.html`: an audit log page, as the Sprint list ([`super::planning::SprintsPage`]): the readable
/// description of each entry (LA30), its date-time (LA31), the user (LA32), the device and the
/// changes. `project` is `Some` for `/projects/{p}/audit`, with the project navigation (FR-AUD-010),
/// and `None` for `/admin/audit`, with that of the administrator pages (FR-AUD-011, FR-AUD-023…031).
#[derive(Debug, Template)]
#[template(path = "audit.html")]
pub struct AuditPage<'a, E: AuditEntityLabel> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project of a project log; `None` for the central log.
    pub project: Option<&'a ProjectContext>,
    /// The page of entries, the filter as applied, the counts of the action selector and the order
    /// that the business layer gave.
    pub list: &'a AuditListView<E>,
    /// The page shown and what the address states: its order, if any, and its size.
    pub at: ListAt,
}

impl<E: AuditEntityLabel> AuditPage<'_, E> {
    /// The heading, also the name of the list (FR-AUD-025).
    #[must_use]
    pub const fn heading(&self) -> &'static str {
        if self.project.is_some() {
            "Audit log"
        } else {
            "Central audit log"
        }
    }

    /// The filter bar, whose links keep the order and the page size of the address (FR-AUD-024,
    /// FR-AUD-027, FR-AUD-031).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_, AuditUrl<'_>> {
        FieldBar::new(
            AuditUrl(self.project),
            FIELDS,
            audit_query(self.list),
            self.at,
        )
        .asking()
    }

    /// The action selector: `Created`, `Modified`, `Deleted` and `All` (FR-AUD-024).
    #[must_use]
    pub fn states(&self) -> [StateLink<FieldListUrl<'_, AuditUrl<'_>>>; 4] {
        let bar = self.bar();
        let of = |action: AuditAction, count| {
            bar.link_as(action_verb(action), Some(action.as_str()), count)
        };
        [
            of(AuditAction::Create, self.list.create),
            of(AuditAction::Modify, self.list.modify),
            of(AuditAction::Delete, self.list.delete),
            bar.link(None, self.list.all),
        ]
    }

    /// The place shown, with the order that the business layer gave: an address without an order has
    /// one too (FR-AUD-025).
    #[must_use]
    pub const fn shown(&self) -> ListAt {
        ListAt {
            order: Some(self.list.order),
            ..self.at
        }
    }

    /// The log in the other order (FR-AUD-025).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_, AuditUrl<'_>> {
        self.bar().in_order(self.shown().other_order())
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-AUD-030).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the log, whose links keep the filter and the order (FR-PLT-027).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_, AuditUrl<'_>>> {
        self.bar().block(&self.list.page)
    }
}

/// The project audit log page (FR-AUD-010).
pub type ProjectAuditPage<'a> = AuditPage<'a, ProjectAuditEntity>;

/// The central audit log page (FR-AUD-011).
pub type PlatformAuditPage<'a> = AuditPage<'a, PlatformAuditEntity>;

crate::render_size!(ProjectAuditPage<'_>, PlatformAuditPage<'_>,);

#[cfg(test)]
mod tests {
    use planner_domain::entities::AuditEntry;
    use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectAuditEntity};
    use planner_domain::ids::{AuditEntryId, UserId};
    use planner_domain::values::DeviceId;
    use time::{Date, Month, PrimitiveDateTime, Time};

    use super::{change_lines, describe};
    use planner_domain::entities::{AuditChange, AuditValue};
    use planner_domain::ids::{BoardColumnId, BoardId};
    use planner_domain::time::UtcDateTimeMs;

    const ACTIONS: [(AuditAction, &str); 3] = [
        (AuditAction::Create, "created"),
        (AuditAction::Modify, "modified"),
        (AuditAction::Delete, "deleted"),
    ];

    fn entry<E: Copy>(action: AuditAction, entity: E, entityid: u32) -> AuditEntry<E> {
        with_changes(action, entity, entityid, None)
    }

    fn with_changes<E: Copy>(
        action: AuditAction,
        entity: E,
        entityid: u32,
        changes: Option<Vec<AuditChange>>,
    ) -> AuditEntry<E> {
        let date = Date::from_calendar_date(2026, Month::November, 30).expect("date");
        let at = UtcDateTimeMs::from_millis(PrimitiveDateTime::new(date, Time::MIDNIGHT))
            .expect("milliseconds");
        AuditEntry::restore(
            AuditEntryId::new(1),
            at,
            UserId::new(1).expect("user id"),
            DeviceId::Gui,
            action,
            entity,
            entityid,
            changes,
        )
    }

    #[test]
    fn fr_aud_017_each_change_kind_is_rendered_as_the_website_displays_values() {
        let at = |ms| {
            let date = Date::from_calendar_date(2026, Month::December, 7).expect("date");
            UtcDateTimeMs::from_millis(PrimitiveDateTime::new(
                date,
                Time::from_hms_milli(10, 15, 30, ms).expect("time"),
            ))
            .expect("milliseconds")
        };
        let entry = with_changes(
            AuditAction::Modify,
            ProjectAuditEntity::WorkItem,
            3,
            Some(vec![
                AuditChange::values(
                    "title",
                    AuditValue::Text("A".into()),
                    AuditValue::Text("B".into()),
                ),
                AuditChange::name_only("desc"),
                AuditChange::values(
                    "closeddt",
                    AuditValue::Absent,
                    AuditValue::DateTimeMs(at(999)),
                ),
                AuditChange::values("tags", AuditValue::Ids(vec![1, 4]), AuditValue::Ids(vec![])),
                AuditChange::board_column(
                    BoardId::new(2),
                    BoardColumnId::new(5),
                    BoardColumnId::new(6),
                ),
                AuditChange::card_order(BoardColumnId::new(9)),
            ]),
        );
        let lines: Vec<String> = change_lines(&entry)
            .into_iter()
            .map(|line| match line.values {
                Some((before, after)) => {
                    format!(
                        "{} {} → {}{}",
                        line.label,
                        before.text(),
                        after.text(),
                        line.tail
                    )
                }
                None => format!("{}{}", line.label, line.tail),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "title A → B",
                "desc changed",
                // Truncated to the second, never rounded (FR-PLT-008).
                "closeddt none → 2026-12-07 10:15:30 UTC",
                "tags #1, #4 → none",
                "column #5 → #6 on board #2",
                "card order of column #9",
            ]
        );
        assert_eq!(change_lines(&entry_without_changes()), []);
    }

    fn entry_without_changes() -> AuditEntry<ProjectAuditEntity> {
        entry(AuditAction::Modify, ProjectAuditEntity::Tag, 1)
    }

    #[test]
    fn fr_aud_008_example() {
        let entry = entry(AuditAction::Create, ProjectAuditEntity::WorkItem, 123);
        assert_eq!(describe(&entry).to_string(), "created work item #123");
    }

    #[test]
    fn every_action_with_every_project_entity() {
        let entities = [
            (ProjectAuditEntity::WorkItem, "work item"),
            (ProjectAuditEntity::Comment, "comment"),
            (ProjectAuditEntity::Tag, "tag"),
            (ProjectAuditEntity::Board, "board"),
            (ProjectAuditEntity::Sprint, "sprint"),
            (ProjectAuditEntity::Release, "release"),
            (ProjectAuditEntity::Project, "project"),
        ];
        for (action, verb) in ACTIONS {
            for (entity, label) in entities {
                let entry = entry(action, entity, 16_777_215);
                assert_eq!(
                    describe(&entry).to_string(),
                    format!("{verb} {label} #16777215")
                );
            }
        }
    }

    #[test]
    fn every_action_with_every_platform_entity() {
        let entities = [
            (PlatformAuditEntity::Project, "project"),
            (PlatformAuditEntity::User, "user"),
            (PlatformAuditEntity::Role, "role"),
            (PlatformAuditEntity::Token, "token"),
        ];
        for (action, verb) in ACTIONS {
            for (entity, label) in entities {
                let entry = entry(action, entity, 0);
                assert_eq!(describe(&entry).to_string(), format!("{verb} {label} #0"));
            }
        }
    }
}
