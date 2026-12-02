//! Mapping of the service outputs to the `/api/v1` response bodies (web-api.md
//! Representation; LA13).
//!
//! Formatting only: functional field names, ids as numbers, enumerations as their literals,
//! a user as `{id, display}` (FR-IDN-021, FR-IDN-031); no rule is evaluated here.

use planner_api_types::dto::{self as api, User};
use planner_api_types::pagination::Page;
use planner_business_contracts::dto::{
    BoardCardView, BoardColumnView, BoardView, CommentView, ReleaseView, ResultPage, SprintView,
    UserRef, WorkItemDetail,
};
use planner_domain::entities::{Board, BoardColumn, Tag, WorkItem};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{
    BoardId, CommentId, ProjectId, ProjectRoleId, ReleaseId, SprintId, TagId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime};

/// An id that is the key of a keyset list: its value as the `next` cursor (web-api.md W3).
pub trait PageCursor: Copy {
    /// The id as a JSON number.
    fn cursor(self) -> u32;
}

macro_rules! page_cursor {
    ($($id:ty),+ $(,)?) => {
        $(impl PageCursor for $id {
            fn cursor(self) -> u32 {
                u32::from(self.get())
            }
        })+
    };
}

page_cursor!(
    ProjectId,
    ProjectRoleId,
    WorkItemId,
    CommentId,
    TagId,
    SprintId,
    ReleaseId,
    BoardId,
);

/// `{"items", "next"}` of a service page, each item mapped with `item` (web-api.md
/// Pagination).
#[must_use]
pub fn page<T, K: PageCursor, U>(page: ResultPage<T, K>, item: impl FnMut(T) -> U) -> Page<U> {
    Page {
        items: page.items.into_iter().map(item).collect(),
        next: page.next.map(PageCursor::cursor),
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

/// A Work Item's own members (work-items.md, Inputs / Outputs).
#[must_use]
pub fn work_item(item: &WorkItem) -> api::WorkItem {
    api::WorkItem {
        id: item.id.get(),
        kind: item.kind().as_db_str().to_owned(),
        title: item.title.as_str().to_owned(),
        desc: item.desc.as_str().to_owned(),
        parent: item.parent().map(|parent| parent.id.get()),
        planstart: item.planstart.map(date),
        planend: item.planend.map(date),
        starteddt: item.starteddt.map(datetime),
        closeddt: item.closeddt().map(datetime),
        sprint: item.sprint().map(SprintId::get),
        release: item.release().map(ReleaseId::get),
    }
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
        item: work_item(&detail.item),
        tags: detail.tags.iter().map(tag).collect(),
        blocked_by: detail.blocked_by.iter().map(|id| id.get()).collect(),
        blocks: detail.blocks.iter().map(|id| id.get()).collect(),
    }
}

/// A comment with its author (comments.md, Inputs / Outputs; FR-CMT-011).
#[must_use]
pub fn comment(view: CommentView) -> api::Comment {
    let comment = &view.comment;
    api::Comment {
        id: comment.id.get(),
        wiid: comment.wiid().get(),
        kind: comment.kind().as_db_str().to_owned(),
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
        state: sprint.state().as_db_str().to_owned(),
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

/// The tag id of a tag column; `None` for `open` and `closed`.
fn column_tag(kind: BoardColumnKind) -> Option<u16> {
    match kind {
        BoardColumnKind::Tag(tag) => Some(tag.get()),
        BoardColumnKind::Open | BoardColumnKind::Closed => None,
    }
}

/// A column of a board's configuration (FR-KBN-002, FR-KBN-003).
fn board_column(column: &BoardColumn) -> api::BoardColumn {
    api::BoardColumn {
        id: column.id.get(),
        kind: column.kind.as_db_str().to_owned(),
        tag: column_tag(column.kind),
    }
}

/// A board with its columns in board order (FR-KBN-001, FR-KBN-016, FR-KBN-023).
#[must_use]
pub fn board(board: &Board) -> api::Board {
    api::Board {
        id: board.id.get(),
        name: board.name.as_str().to_owned(),
        columns: board.columns().iter().map(board_column).collect(),
    }
}

/// A card: the Work Item and every tag it carries (FR-KBN-004…006, FR-KBN-019).
#[must_use]
pub fn card(card: &BoardCardView) -> api::Card {
    api::Card {
        item: work_item(&card.item),
        tags: card.tags.iter().map(tag).collect(),
    }
}

/// A column of the board read with its first page of cards (web-api.md Board column pages).
fn board_view_column(column: BoardColumnView) -> api::BoardViewColumn {
    api::BoardViewColumn {
        id: column.id.get(),
        kind: column.kind.as_db_str().to_owned(),
        tag: column.tag.as_ref().map(tag),
        cards: page(column.cards, |item| card(&item)),
    }
}

/// The board read (FR-KBN-004…006, FR-KBN-018); `can_move` is a WEBSITE flag, not returned.
#[must_use]
pub fn board_view(view: BoardView) -> api::BoardView {
    api::BoardView {
        id: view.id.get(),
        name: view.name.as_str().to_owned(),
        columns: view.columns.into_iter().map(board_view_column).collect(),
    }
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
