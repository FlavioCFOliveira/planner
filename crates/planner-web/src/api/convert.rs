//! Mapping of the service outputs to the `/api/v1` response bodies (web-api.md
//! Representation; LA13).
//!
//! Formatting only: functional field names, ids as numbers, enumerations as their literals,
//! a user as `{id, display}` (FR-IDN-021, FR-IDN-031); and of the numbers, the users and the tags
//! of a request body to the text the business layer reads (LA10). No rule is evaluated here.

use planner_api_types::dto::{self as api, MemberUser, Number, User};
use planner_api_types::pagination::Page;
use planner_business_contracts::dto::{
    AuditEntryView, BoardBase, BoardCardView, BoardColumnSummary, BoardColumnView, BoardSummary,
    BoardView, BulkAssignmentResult, CommentView, GanttSpan, GanttView, ReleaseView, ResultPage,
    SprintView, TagApplication, UserInput, UserRef, WorkItemDetail, WorkItemView,
};
use planner_domain::entities::{AuditChange, AuditValue, ChangeDetail, Tag, WorkItem};
use planner_domain::enums::ProjectAuditEntity;
use planner_domain::ids::{ReleaseId, SprintId};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::WipLimit;

/// The text of a number, as given.
#[must_use]
pub fn number(Number(text): Number) -> String {
    text
}

/// The text of each number or tag of a list, as given.
#[must_use]
pub fn numbers(numbers: Vec<Number>) -> Vec<String> {
    numbers.into_iter().map(number).collect()
}

/// The user of a request body, as given (FR-CLI-018).
#[must_use]
pub fn user_input(user: MemberUser) -> UserInput {
    match user {
        MemberUser::Id(Number(id)) => UserInput::Id(id),
        MemberUser::Text(text) => UserInput::IdOrEmail(text),
    }
}

/// `{"items", "total", "limit", "offset"}` of a service page, each item mapped with `item`
/// (web-api.md Pagination; FR-PLT-025).
#[must_use]
pub fn page<T, U>(page: ResultPage<T>, item: impl FnMut(T) -> U) -> Page<U> {
    Page {
        items: page.items.into_iter().map(item).collect(),
        total: page.total,
        limit: page.limit,
        offset: page.offset,
    }
}

/// A user wherever one appears: `id` and `display`, `null` without a name (FR-IDN-021,
/// FR-IDN-031).
#[must_use]
pub fn user(user: UserRef) -> User {
    User {
        id: user.id.get(),
        display: user.display,
    }
}

/// A date as `YYYY-MM-DD` (W4).
#[must_use]
pub fn date(date: UtcDate) -> String {
    let date = date.get();
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// A date-time as `YYYY-MM-DDTHH:MM:SSZ`, whole seconds (W4; web-api.md Representation).
#[must_use]
pub fn datetime(datetime: UtcDateTime) -> String {
    let datetime = datetime.get();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second()
    )
}

/// A date-time of FR-PLT-009 as `YYYY-MM-DDTHH:MM:SS.sssZ`, always three fractional digits
/// (W15).
#[must_use]
pub fn datetime_ms(datetime: UtcDateTimeMs) -> String {
    datetime.format()
}

/// A Work Item's own members with its assignee (work-items.md, Inputs / Outputs; FR-WI-037,
/// W20).
#[must_use]
pub fn work_item(item: &WorkItem, assignee: Option<&UserRef>) -> api::WorkItem {
    api::WorkItem {
        id: item.id.get(),
        kind: item.kind().as_str().to_owned(),
        title: item.title.as_str().to_owned(),
        desc: item.desc.as_str().to_owned(),
        parent: item.parent().map(|parent| parent.id.get()),
        planstart: item.planstart.map(date),
        planend: item.planend.map(date),
        starteddt: item.starteddt.map(datetime_ms),
        closeddt: item.closeddt().map(datetime_ms),
        sprint: item.sprint().map(SprintId::get),
        release: item.release().map(ReleaseId::get),
        assignee: assignee.cloned().map(user),
    }
}

/// A list item or creation result: the Work Item with its assignee (FR-WI-037).
#[must_use]
pub fn work_item_view(view: &WorkItemView) -> api::WorkItem {
    work_item(&view.item, view.assignee.as_ref())
}

/// A tag, its colour `#RRGGBB` upper case (FR-TAG-015).
#[must_use]
pub fn tag(tag: &Tag) -> api::Tag {
    api::Tag {
        id: tag.id.get(),
        name: tag.name.as_str().to_owned(),
        value: tag.value.as_ref().map(|value| value.as_str().to_owned()),
        color: tag.color.map(|color| color.to_string()),
        desc: tag.desc.as_ref().map(|desc| desc.as_str().to_owned()),
    }
}

/// A Work Item with its tags and blocking links; the WEBSITE flags (`can_*`) are not part of
/// the API body.
#[must_use]
pub fn work_item_detail(detail: &WorkItemDetail) -> api::WorkItemDetail {
    api::WorkItemDetail {
        item: work_item(&detail.item, detail.assignee.as_ref()),
        tags: detail.tags.iter().map(tag).collect(),
        blocked_by: detail.blocked_by.iter().map(|id| id.get()).collect(),
        blocks: detail.blocks.iter().map(|id| id.get()).collect(),
    }
}

/// The outcome of the application of a tag, with the tags it replaced (FR-TAG-016).
#[must_use]
pub fn tag_application(application: &TagApplication) -> api::TagApplication {
    api::TagApplication {
        detail: work_item_detail(&application.detail),
        replaced_tags: application.replaced.iter().map(tag).collect(),
    }
}

/// A comment with its author (comments.md, Inputs / Outputs; FR-CMT-011).
#[must_use]
pub fn comment(view: CommentView) -> api::Comment {
    let comment = &view.comment;
    api::Comment {
        id: comment.id.get(),
        wiid: comment.wiid().get(),
        kind: comment.kind().as_str().to_owned(),
        text: comment.text().as_str().to_owned(),
        author: user(view.author),
        createddt: datetime(comment.createddt()),
        editeddt: comment.editeddt().map(datetime),
    }
}

/// A Sprint with its state (sprints.md, Inputs / Outputs); the WEBSITE flags are not part of
/// the API body.
#[must_use]
pub fn sprint(view: &SprintView) -> api::Sprint {
    let sprint = &view.sprint;
    api::Sprint {
        id: sprint.id.get(),
        name: sprint.name().as_str().to_owned(),
        goal: sprint.goal().map(|goal| goal.as_str().to_owned()),
        startdt: date(sprint.startdt()),
        enddt: date(sprint.enddt()),
        state: sprint.state().as_str().to_owned(),
    }
}

/// A Release (releases.md, Inputs / Outputs); the WEBSITE flags are not part of the API body.
#[must_use]
pub fn release(view: &ReleaseView) -> api::Release {
    let release = &view.release;
    api::Release {
        id: release.id.get(),
        name: release.name().as_str().to_owned(),
        desc: release.desc().map(|desc| desc.as_str().to_owned()),
        plandt: release.plandt().map(date),
        releaseddt: release.releaseddt().map(date),
    }
}

/// A column of a board's configuration, with the whole tag of a tag column (FR-KBN-027, W13).
#[must_use]
pub fn board_column(column: &BoardColumnSummary) -> api::BoardColumn {
    api::BoardColumn {
        id: column.id.get(),
        kind: column.kind.as_str().to_owned(),
        tag: column.tag.as_ref().map(tag),
        wip_limit: column.wip_limit.map(WipLimit::get),
        wip_exceeded: column.wip_exceeded,
    }
}

/// The configuration that a change of a board starts from (FR-KBN-083).
fn board_base(base: BoardBase) -> api::BoardBase {
    api::BoardBase {
        name: base.name,
        tags: base
            .tags
            .map(|tags| tags.into_iter().map(api::Number).collect()),
    }
}

/// A board with its columns in board order (FR-KBN-001, FR-KBN-016, FR-KBN-023, FR-KBN-027).
#[must_use]
pub fn board(board: &BoardSummary) -> api::Board {
    api::Board {
        id: board.id.get(),
        name: board.name.as_str().to_owned(),
        columns: board.columns.iter().map(board_column).collect(),
        base: board_base(board.base()),
    }
}

/// The outcome of an applied bulk assignment (web-api.md Bulk assignment).
#[must_use]
pub fn bulk_result(result: &BulkAssignmentResult) -> api::BulkAssignmentResponse {
    api::BulkAssignmentResponse {
        changed: result.changed.iter().map(|w| w.get()).collect(),
        unchanged: result.unchanged.iter().map(|w| w.get()).collect(),
    }
}

/// A card: the Work Item with its assignee and every tag it carries (FR-KBN-004…006,
/// FR-KBN-019, FR-KBN-033).
#[must_use]
pub fn card(card: &BoardCardView) -> api::Card {
    api::Card {
        item: work_item(&card.item, card.assignee.as_ref()),
        tags: card.tags.iter().map(tag).collect(),
    }
}

/// A column of the board read with its first page of cards (web-api.md Board column pages).
fn board_view_column(column: BoardColumnView) -> api::BoardViewColumn {
    api::BoardViewColumn {
        id: column.id.get(),
        kind: column.kind.as_str().to_owned(),
        tag: column.tag.as_ref().map(tag),
        count: column.count,
        wip_limit: column.wip_limit.map(WipLimit::get),
        wip_exceeded: column.wip_exceeded,
        cards: page(column.cards, |item| card(&item)),
    }
}

/// The board read (FR-KBN-004…006, FR-KBN-034, FR-KBN-035, FR-KBN-037); `can_move`, the applied
/// filter and the switcher are WEBSITE outputs, not returned.
#[must_use]
pub fn board_view(view: BoardView) -> api::BoardView {
    api::BoardView {
        base: board_base(view.base()),
        id: view.id.get(),
        name: view.name.as_str().to_owned(),
        columns: view.columns.into_iter().map(board_view_column).collect(),
    }
}

/// A Gantt bar (FR-VIEW-014).
fn gantt_span(span: &GanttSpan) -> api::GanttSpan {
    api::GanttSpan {
        from: span.from,
        to: span.to,
        inverted: span.inverted,
    }
}

/// The Gantt view model as computed by the Views unit: day offsets from the axis start, not
/// paged (business-outputs.md, Gantt view model; FR-VIEW-003…010).
#[must_use]
pub fn gantt(view: &GanttView) -> api::GanttResponse {
    api::GanttResponse {
        axis: view.axis.as_ref().map(|axis| api::GanttAxis {
            start: date(axis.start),
            days: axis.days,
            month_labels: axis
                .month_labels
                .iter()
                .map(|label| api::GanttLabel {
                    day: label.day,
                    date: date(label.date),
                })
                .collect(),
        }),
        rows: view
            .rows
            .iter()
            .map(|row| api::GanttRow {
                wiid: row.wiid.get(),
                title: row.title.as_str().to_owned(),
                plan: row.plan.as_ref().map(gantt_span),
                plan_marker: row.plan_marker,
                history: row.history.as_ref().map(|history| api::GanttHistory {
                    span: gantt_span(&history.span),
                    open: history.open,
                }),
                close_marker: row.close_marker,
            })
            .collect(),
        sprints: view
            .sprints
            .iter()
            .map(|sprint| api::GanttSprint {
                id: sprint.id.get(),
                name: sprint.name.as_str().to_owned(),
                span: gantt_span(&sprint.span),
            })
            .collect(),
        releases: view
            .releases
            .iter()
            .map(|release| api::GanttRelease {
                id: release.id.get(),
                name: release.name.as_str().to_owned(),
                planned: release.planned,
                released: release.released,
            })
            .collect(),
    }
}

/// A project audit entry: the structured fields only, no readable description (FR-AUD-010;
/// LA30).
#[must_use]
pub fn audit_entry(view: AuditEntryView<ProjectAuditEntity>) -> api::AuditEntry {
    let entry = &view.entry;
    api::AuditEntry {
        id: entry.id.get(),
        createddt: datetime_ms(entry.createddt()),
        user: user(view.user),
        deviceid: entry.deviceid().as_str().to_owned(),
        action: entry.action().as_str().to_owned(),
        entity: entry.entity().as_str().to_owned(),
        entityid: entry.entityid(),
        changes: entry
            .changes()
            .map(|changes| changes.iter().map(audit_change).collect()),
    }
}

/// One change object of an audit entry (web-api.md Audit entries, W14).
#[must_use]
pub fn audit_change(change: &AuditChange) -> api::AuditChange {
    let field = change.field().to_owned();
    match change.detail() {
        ChangeDetail::Values { before, after } => api::AuditChange::Values {
            field,
            before: audit_value(before),
            after: audit_value(after),
        },
        ChangeDetail::NameOnly => api::AuditChange::NameOnly { field },
        ChangeDetail::CardOrder { column } => api::AuditChange::CardOrder {
            field,
            column: column.get(),
        },
        ChangeDetail::BoardColumn {
            board,
            before,
            after,
        } => api::AuditChange::BoardColumn {
            field,
            board: board.get(),
            before: before.get(),
            after: after.get(),
        },
        ChangeDetail::WipLimit { tag, before, after } => api::AuditChange::WipLimit {
            field,
            tag: tag.get(),
            before: before.map(WipLimit::get),
            after: after.map(WipLimit::get),
        },
    }
}

/// A value of a changed field in its own API form; `None` (`null`) for an absent value.
fn audit_value(value: &AuditValue) -> Option<api::AuditValue> {
    Some(match value {
        AuditValue::Absent => return None,
        AuditValue::Bool(b) => api::AuditValue::Bool(*b),
        AuditValue::Id(id) => api::AuditValue::Id(*id),
        AuditValue::Ids(ids) => api::AuditValue::Ids(ids.clone()),
        AuditValue::Text(text) => api::AuditValue::Text(text.clone()),
        AuditValue::Literal(literal) => api::AuditValue::Text((*literal).to_owned()),
        AuditValue::Date(d) => api::AuditValue::Text(date(*d)),
        AuditValue::DateTime(at) => api::AuditValue::Text(datetime(*at)),
        AuditValue::DateTimeMs(at) => api::AuditValue::Text(datetime_ms(*at)),
        AuditValue::Color(c) => api::AuditValue::Text(c.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_date_times_are_written_in_the_w4_formats() {
        let day = time_date(2026, 3, 4);
        assert_eq!(date(day), "2026-03-04");
        let at = UtcDateTime::from_whole_seconds(day.get().with_hms(5, 6, 7).unwrap()).unwrap();
        assert_eq!(datetime(at), "2026-03-04T05:06:07Z");
    }

    fn time_date(year: i32, month: u8, day: u8) -> UtcDate {
        UtcDate::new(
            time::Date::from_calendar_date(year, time::Month::try_from(month).unwrap(), day)
                .unwrap(),
        )
    }
}
