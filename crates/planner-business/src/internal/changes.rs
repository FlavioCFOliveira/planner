//! Change capture: the per-entity `changes_of(before, after)` functions (domain-model.md Change
//! capture; layered-architecture.md, Internal components; FR-AUD-017…021).
//!
//! Each function compares two copies of an entity field by field, in the field order of
//! web-api.md Audit entries, and returns a [`AuditChange`] for each field that differs:
//! `Values` for a field with values, `NameOnly` for a long-text field (FR-AUD-019), nothing for
//! an unchanged one (FR-AUD-017). Association sets are compared as sets. An empty result means
//! no `modify` entry is written for the object (TOQ-052).
//!
//! The `before` copy is the one the operation read under its locks (L8); `after` is the same
//! object with the operation's own change applied.

use std::collections::BTreeSet;

use planner_domain::entities::{
    AuditChange, AuditField, AuditValue, Board, Comment, ProjectSettings, Release, Sprint, Tag,
    USER_STATES, User, WORK_ITEM_FIELDS, WorkItem,
};
use planner_domain::enums::Role;
use planner_domain::ids::{BoardColumnId, BoardId, TagId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{Color, LongText, Name200, TagValue, WipLimit};

/// Appends a `Values` change of `field` when `before` and `after` differ.
fn value<T: PartialEq>(
    out: &mut Vec<AuditChange>,
    field: &'static str,
    before: T,
    after: T,
    to_value: impl Fn(T) -> AuditValue,
) {
    if before != after {
        out.push(AuditChange::values(
            field,
            to_value(before),
            to_value(after),
        ));
    }
}

/// Appends a `NameOnly` change of the long-text `field` when the texts differ (FR-AUD-019).
fn long_text(
    out: &mut Vec<AuditChange>,
    field: &'static str,
    before: Option<&LongText>,
    after: Option<&LongText>,
) {
    if before != after {
        out.push(AuditChange::name_only(field));
    }
}

fn text(value: Option<&str>) -> AuditValue {
    value.map_or(AuditValue::Absent, |t| AuditValue::Text(t.to_owned()))
}

fn date(value: Option<UtcDate>) -> AuditValue {
    value.map_or(AuditValue::Absent, AuditValue::Date)
}

fn datetime(value: Option<UtcDateTime>) -> AuditValue {
    value.map_or(AuditValue::Absent, AuditValue::DateTime)
}

fn datetime_ms(value: Option<UtcDateTimeMs>) -> AuditValue {
    value.map_or(AuditValue::Absent, AuditValue::DateTimeMs)
}

fn id(value: Option<u32>) -> AuditValue {
    value.map_or(AuditValue::Absent, AuditValue::Id)
}

fn color(value: Option<Color>) -> AuditValue {
    value.map_or(AuditValue::Absent, AuditValue::Color)
}

/// The ids of `set`, ascending.
fn ids<T: Copy, I: IntoIterator<Item = T>>(set: I, raw: impl Fn(T) -> u32) -> AuditValue {
    let mut ids: Vec<u32> = set.into_iter().map(raw).collect();
    ids.sort_unstable();
    AuditValue::Ids(ids)
}

/// Sorts `changes` in the order of `fields` (web-api.md Audit entries).
#[must_use]
pub fn in_field_order(fields: &[AuditField], mut changes: Vec<AuditChange>) -> Vec<AuditChange> {
    changes.sort_by_key(|c| {
        fields
            .iter()
            .position(|f| f.name == c.field())
            .unwrap_or(usize::MAX)
    });
    changes
}

/// The changes of a Work Item `modify` entry (web-api.md Audit entries, `workitem`): its own
/// fields from two copies, and its association sets and board column when the operation
/// changed them. Built field group by field group, returned in field order.
#[derive(Debug, Default)]
#[must_use]
pub struct WorkItemChanges {
    changes: Vec<AuditChange>,
}

impl WorkItemChanges {
    /// No change yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The Work Item's own fields: `title`, `desc` (name only), `parent`, `planstart`,
    /// `planend`, `starteddt`, `closeddt`, `sprint`, `release`, `assignee` (user id; FR-WI-036).
    /// `kind` never changes (FR-WI-010).
    pub fn fields(mut self, before: &WorkItem, after: &WorkItem) -> Self {
        let out = &mut self.changes;
        value(
            out,
            "title",
            before.title.as_str(),
            after.title.as_str(),
            |t| AuditValue::Text(t.to_owned()),
        );
        long_text(out, "desc", Some(&before.desc), Some(&after.desc));
        value(
            out,
            "parent",
            before.parent().map(|p| p.id.get()),
            after.parent().map(|p| p.id.get()),
            id,
        );
        value(out, "planstart", before.planstart, after.planstart, date);
        value(out, "planend", before.planend, after.planend, date);
        value(
            out,
            "starteddt",
            before.starteddt,
            after.starteddt,
            datetime_ms,
        );
        value(
            out,
            "closeddt",
            before.closeddt(),
            after.closeddt(),
            datetime_ms,
        );
        value(
            out,
            "sprint",
            before.sprint().map(|s| u32::from(s.get())),
            after.sprint().map(|s| u32::from(s.get())),
            id,
        );
        value(
            out,
            "release",
            before.release().map(|r| u32::from(r.get())),
            after.release().map(|r| u32::from(r.get())),
            id,
        );
        value(
            out,
            "assignee",
            before.assignee().map(UserId::get),
            after.assignee().map(UserId::get),
            id,
        );
        self
    }

    /// The tag set, as the previous and the new set of its tags (FR-AUD-018).
    pub fn tags(mut self, before: &BTreeSet<TagId>, after: &BTreeSet<TagId>) -> Self {
        if before != after {
            let raw = |t: &TagId| u32::from(t.get());
            self.changes.push(AuditChange::values(
                "tags",
                ids(before, raw),
                ids(after, raw),
            ));
        }
        self
    }

    /// The Issues that block the Work Item.
    pub fn blocked_by(
        mut self,
        before: &BTreeSet<WorkItemId>,
        after: &BTreeSet<WorkItemId>,
    ) -> Self {
        if before != after {
            let raw = |w: &WorkItemId| w.get();
            self.changes.push(AuditChange::values(
                "blocked_by",
                ids(before, raw),
                ids(after, raw),
            ));
        }
        self
    }

    /// The Work Items the Issue blocks.
    pub fn blocks(mut self, before: &BTreeSet<WorkItemId>, after: &BTreeSet<WorkItemId>) -> Self {
        if before != after {
            let raw = |w: &WorkItemId| w.get();
            self.changes.push(AuditChange::values(
                "blocks",
                ids(before, raw),
                ids(after, raw),
            ));
        }
        self
    }

    /// The board column of a moved card: the board, the source and the target column
    /// (FR-AUD-021).
    pub fn board_column(mut self, board: BoardId, from: BoardColumnId, to: BoardColumnId) -> Self {
        self.changes
            .push(AuditChange::board_column(board, from, to));
        self
    }

    /// The changes, in field order; empty when nothing changed.
    #[must_use]
    pub fn finish(self) -> Vec<AuditChange> {
        in_field_order(WORK_ITEM_FIELDS, self.changes)
    }
}

/// The changes of a Work Item's own fields only.
#[must_use]
pub fn work_item(before: &WorkItem, after: &WorkItem) -> Vec<AuditChange> {
    WorkItemChanges::new().fields(before, after).finish()
}

/// `parent` of a Work Item from `before` to `after` (a child of a deleted Work Item,
/// FR-AUD-014).
#[must_use]
pub fn parent(before: Option<WorkItemId>, after: Option<WorkItemId>) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(
        &mut out,
        "parent",
        before.map(WorkItemId::get),
        after.map(WorkItemId::get),
        id,
    );
    out
}

/// The changes of a comment: `text` (name only), `editeddt`.
#[must_use]
pub fn comment(before: &Comment, after: &Comment) -> Vec<AuditChange> {
    let mut out = Vec::new();
    long_text(&mut out, "text", Some(before.text()), Some(after.text()));
    value(
        &mut out,
        "editeddt",
        before.editeddt(),
        after.editeddt(),
        datetime,
    );
    out
}

/// The changes of a tag: `name`, `value`, `color`, `desc` (name only).
#[must_use]
pub fn tag(before: &Tag, after: &Tag) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(
        &mut out,
        "name",
        before.name.as_str(),
        after.name.as_str(),
        |t| AuditValue::Text(t.to_owned()),
    );
    value(
        &mut out,
        "value",
        before.value.as_ref().map(TagValue::as_str),
        after.value.as_ref().map(TagValue::as_str),
        text,
    );
    value(&mut out, "color", before.color, after.color, color);
    long_text(&mut out, "desc", before.desc.as_ref(), after.desc.as_ref());
    out
}

/// The ordered tag ids of the tag columns of `board` (`open` and `closed` implicit).
fn tag_columns(board: &Board) -> Vec<u32> {
    board
        .columns()
        .iter()
        .filter_map(|c| c.kind.tag_id())
        .map(|t| u32::from(t.get()))
        .collect()
}

/// The changes of a board's configuration: `name`, `columns` (the ordered tag ids).
#[must_use]
pub fn board(before: &Board, after: &Board) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(
        &mut out,
        "name",
        before.name.as_str(),
        after.name.as_str(),
        |t| AuditValue::Text(t.to_owned()),
    );
    value(
        &mut out,
        "columns",
        tag_columns(before),
        tag_columns(after),
        AuditValue::Ids,
    );
    out
}

/// The changes of a Sprint: `name`, `goal` (name only), `startdt`, `enddt`, `state`.
#[must_use]
pub fn sprint(before: &Sprint, after: &Sprint) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(
        &mut out,
        "name",
        before.name().as_str(),
        after.name().as_str(),
        |t| AuditValue::Text(t.to_owned()),
    );
    long_text(&mut out, "goal", before.goal(), after.goal());
    value(
        &mut out,
        "startdt",
        before.startdt(),
        after.startdt(),
        AuditValue::Date,
    );
    value(
        &mut out,
        "enddt",
        before.enddt(),
        after.enddt(),
        AuditValue::Date,
    );
    value(&mut out, "state", before.state(), after.state(), |s| {
        AuditValue::Literal(s.as_str())
    });
    out
}

/// The changes of a Release: `name`, `desc` (name only), `plandt`, `releaseddt`.
#[must_use]
pub fn release(before: &Release, after: &Release) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(
        &mut out,
        "name",
        before.name().as_str(),
        after.name().as_str(),
        |t| AuditValue::Text(t.to_owned()),
    );
    long_text(&mut out, "desc", before.desc(), after.desc());
    value(&mut out, "plandt", before.plandt(), after.plandt(), date);
    value(
        &mut out,
        "releaseddt",
        before.releaseddt(),
        after.releaseddt(),
        date,
    );
    out
}

/// The changes of the project settings: `desc` (name only; FR-AUD-015).
#[must_use]
pub fn project_settings(before: &ProjectSettings, after: &ProjectSettings) -> Vec<AuditChange> {
    let mut out = Vec::new();
    long_text(&mut out, "desc", before.desc.as_ref(), after.desc.as_ref());
    out
}

/// The `state` literal of a user (FR-IDN-010, FR-IDN-015).
fn user_state(deactivated: bool) -> AuditValue {
    AuditValue::Literal(USER_STATES[usize::from(deactivated)])
}

/// The changes of a user profile: `name`, `email`, `displayname`, `photo` (name only),
/// `admin`, `state`.
#[must_use]
pub fn user(before: &User, after: &User) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(&mut out, "name", before.name(), after.name(), text);
    value(&mut out, "email", before.email(), after.email(), text);
    value(
        &mut out,
        "displayname",
        before.displayname.as_ref().map(Name200::as_str),
        after.displayname.as_ref().map(Name200::as_str),
        text,
    );
    if before.photo != after.photo {
        out.push(AuditChange::name_only("photo"));
    }
    value(
        &mut out,
        "admin",
        before.is_admin(),
        after.is_admin(),
        AuditValue::Bool,
    );
    value(
        &mut out,
        "state",
        before.is_deactivated(),
        after.is_deactivated(),
        user_state,
    );
    out
}

/// The changes of a project role: `role`.
#[must_use]
pub fn role(before: Role, after: Role) -> Vec<AuditChange> {
    let mut out = Vec::new();
    value(&mut out, "role", before, after, |r| {
        AuditValue::Literal(r.as_str())
    });
    out
}

/// The change of a token revocation: `revoked` `false` → `true` (web-api.md Audit entries).
#[must_use]
pub fn token_revoked() -> Vec<AuditChange> {
    vec![AuditChange::values(
        "revoked",
        AuditValue::Bool(false),
        AuditValue::Bool(true),
    )]
}

/// The card order of the reordered `column` (FR-AUD-019, FR-KBN-015).
#[must_use]
pub fn card_order(column: BoardColumnId) -> Vec<AuditChange> {
    vec![AuditChange::card_order(column)]
}

/// The WIP limit of the tag column defined by `tag`, from `before` to `after`, an absent value
/// standing for no limit (FR-KBN-039).
#[must_use]
pub fn wip_limit(
    tag: TagId,
    before: Option<WipLimit>,
    after: Option<WipLimit>,
) -> Vec<AuditChange> {
    vec![AuditChange::wip_limit(tag, before, after)]
}

#[cfg(test)]
mod tests {
    //! Each `changes_of` compares every field of its entity, and no other: one variant per
    //! field changes exactly that field; an identical copy changes nothing (domain-model.md
    //! Change capture).

    use planner_domain::entities::{ChangeDetail, ParentRef};
    use planner_domain::enums::{CommentKind, SprintState, WorkItemKind};
    use planner_domain::ids::{CommentId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
    use planner_domain::values::{IdpSubject, PhotoKey, TagName, Title};
    use time::{Date, Month, PrimitiveDateTime, Time};

    use super::*;

    fn day(d: u8) -> UtcDate {
        UtcDate::new(Date::from_calendar_date(2026, Month::December, d).expect("date"))
    }

    fn ms(milli: u16) -> UtcDateTimeMs {
        UtcDateTimeMs::from_millis(PrimitiveDateTime::new(
            day(7).get(),
            Time::from_hms_milli(9, 0, 0, milli).expect("time"),
        ))
        .expect("ms")
    }

    fn text(t: &str) -> LongText {
        LongText::new(t).expect("text")
    }

    fn fields(changes: &[AuditChange]) -> Vec<&'static str> {
        changes.iter().map(AuditChange::field).collect()
    }

    fn wid(id: u32) -> WorkItemId {
        WorkItemId::new(id).expect("id")
    }

    fn sample(
        f: impl FnOnce(
            &mut (
                Title,
                LongText,
                Option<ParentRef>,
                Option<UtcDate>,
                Option<UtcDate>,
            ),
        ),
    ) -> WorkItem {
        let mut parts = (
            Title::new("T").expect("title"),
            text("d"),
            None,
            Some(day(1)),
            None,
        );
        f(&mut parts);
        WorkItem::restore(
            wid(5),
            WorkItemKind::Task,
            parts.0,
            parts.1,
            parts.2,
            parts.3,
            parts.4,
            Some(ms(250)),
            None,
            Some(SprintId::new(1)),
            None,
            None,
        )
    }

    #[test]
    fn work_item_compares_each_own_field() {
        let base = sample(|_| {});
        assert!(work_item_fields_equal(&base));
        let cases: Vec<(WorkItem, &str)> = vec![
            (sample(|p| p.0 = Title::new("U").expect("title")), "title"),
            (sample(|p| p.1 = text("e")), "desc"),
            (
                sample(|p| {
                    p.2 = Some(ParentRef {
                        id: wid(9),
                        kind: WorkItemKind::UserStory,
                    });
                }),
                "parent",
            ),
            (sample(|p| p.3 = None), "planstart"),
            (sample(|p| p.4 = Some(day(3))), "planend"),
        ];
        for (changed, field) in cases {
            assert_eq!(fields(&super::work_item(&base, &changed)), [field]);
        }
        let mut other = base.clone();
        other.starteddt = Some(ms(251));
        assert_eq!(
            fields(&super::work_item(&base, &other)),
            ["starteddt"],
            "milliseconds"
        );
        let mut closed = base.clone();
        closed.close(ms(999)).expect("close");
        assert_eq!(fields(&super::work_item(&base, &closed)), ["closeddt"]);
        let mut moved = base.clone();
        moved.set_sprint(None).expect("sprint");
        moved.set_release(Some(ReleaseId::new(2))).expect("release");
        assert_eq!(
            fields(&super::work_item(&base, &moved)),
            ["sprint", "release"]
        );
        // The long-text field holds no value (FR-AUD-019).
        let desc = super::work_item(&base, &sample(|p| p.1 = text("e")));
        assert_eq!(desc[0].detail(), &ChangeDetail::NameOnly);
    }

    fn work_item_fields_equal(item: &WorkItem) -> bool {
        super::work_item(item, &item.clone()).is_empty()
    }

    #[test]
    fn work_item_sets_and_board_column_follow_the_field_order() {
        let a: BTreeSet<TagId> = [TagId::new(2)].into();
        let b: BTreeSet<TagId> = [TagId::new(1), TagId::new(2)].into();
        let changes = WorkItemChanges::new()
            .board_column(
                BoardId::new(1),
                BoardColumnId::new(3),
                BoardColumnId::new(4),
            )
            .tags(&a, &b)
            .blocks(&BTreeSet::new(), &[wid(7)].into())
            .blocked_by(&[wid(8)].into(), &[wid(8)].into())
            .finish();
        assert_eq!(fields(&changes), ["tags", "blocks", "board_column"]);
        assert_eq!(
            changes[0].detail(),
            &ChangeDetail::Values {
                before: AuditValue::Ids(vec![2]),
                after: AuditValue::Ids(vec![1, 2]),
            }
        );
    }

    #[test]
    fn sprint_release_tag_compare_each_field() {
        let sprint = |name: &str, goal: Option<&str>, start: u8, end: u8, state| {
            Sprint::restore(
                SprintId::new(1),
                Name200::new(name).expect("name"),
                goal.map(text),
                day(start),
                day(end),
                state,
            )
        };
        let base = sprint("S", Some("g"), 1, 2, SprintState::Planned);
        assert_eq!(super::sprint(&base, &base.clone()), []);
        for (other, field) in [
            (sprint("T", Some("g"), 1, 2, SprintState::Planned), "name"),
            (sprint("S", None, 1, 2, SprintState::Planned), "goal"),
            (
                sprint("S", Some("g"), 3, 2, SprintState::Planned),
                "startdt",
            ),
            (sprint("S", Some("g"), 1, 3, SprintState::Planned), "enddt"),
            (sprint("S", Some("g"), 1, 2, SprintState::Active), "state"),
        ] {
            assert_eq!(fields(&super::sprint(&base, &other)), [field]);
        }

        let release = |name: &str, desc: Option<&str>, plan: Option<u8>, rel: Option<u8>| {
            Release::restore(
                ReleaseId::new(1),
                Name200::new(name).expect("name"),
                desc.map(text),
                plan.map(day),
                rel.map(day),
            )
        };
        let base = release("R", None, Some(1), None);
        assert_eq!(super::release(&base, &base.clone()), []);
        for (other, field) in [
            (release("Q", None, Some(1), None), "name"),
            (release("R", Some("x"), Some(1), None), "desc"),
            (release("R", None, None, None), "plandt"),
            (release("R", None, Some(1), Some(2)), "releaseddt"),
        ] {
            assert_eq!(fields(&super::release(&base, &other)), [field]);
        }

        let tag = |name: &str, value: Option<&str>, color: Option<&str>, desc: Option<&str>| Tag {
            id: TagId::new(1),
            name: TagName::new(name).expect("name"),
            value: value.map(|v| TagValue::new(v).expect("value")),
            color: color.map(|c| Color::new(c).expect("colour")),
            desc: desc.map(text),
        };
        let base = tag("a", None, None, None);
        assert_eq!(super::tag(&base, &base.clone()), []);
        for (other, field) in [
            (tag("b", None, None, None), "name"),
            (tag("a", Some("v"), None, None), "value"),
            (tag("a", None, Some("#010203"), None), "color"),
            (tag("a", None, None, Some("d")), "desc"),
        ] {
            assert_eq!(fields(&super::tag(&base, &other)), [field]);
        }
    }

    #[test]
    fn board_comment_project_compare_each_field() {
        let board = |name: &str, tags: &[u16]| {
            Board::restore(
                BoardId::new(1),
                Name200::new(name).expect("name"),
                BoardColumnId::new(1),
                tags.iter().enumerate().map(|(i, t)| {
                    (
                        BoardColumnId::new(10 + *t),
                        TagId::new(*t),
                        u8::try_from(i).expect("position"),
                        None,
                    )
                }),
                BoardColumnId::new(2),
            )
            .expect("board")
        };
        let base = board("B", &[1, 2]);
        assert_eq!(super::board(&base, &base.clone()), []);
        assert_eq!(fields(&super::board(&base, &board("C", &[1, 2]))), ["name"]);
        let reordered = super::board(&base, &board("B", &[2, 1]));
        assert_eq!(fields(&reordered), ["columns"], "an ordered list");
        assert_eq!(
            reordered[0].detail(),
            &ChangeDetail::Values {
                before: AuditValue::Ids(vec![1, 2]),
                after: AuditValue::Ids(vec![2, 1]),
            }
        );

        let at = ms(0).to_whole_seconds();
        let comment = |t: &str, edited: Option<UtcDateTime>| {
            Comment::restore(
                CommentId::new(1),
                wid(1),
                CommentKind::Note,
                text(t),
                UserId::new(1).expect("user"),
                at,
                edited,
            )
        };
        let base = comment("x", None);
        assert_eq!(super::comment(&base, &base.clone()), []);
        assert_eq!(
            fields(&super::comment(&base, &comment("y", None))),
            ["text"]
        );
        assert_eq!(
            fields(&super::comment(&base, &comment("x", Some(at)))),
            ["editeddt"]
        );

        let settings = |desc: Option<&str>| ProjectSettings {
            desc: desc.map(text),
        };
        assert_eq!(project_settings(&settings(None), &settings(None)), []);
        assert_eq!(
            fields(&project_settings(&settings(None), &settings(Some("d")))),
            ["desc"]
        );
    }

    #[test]
    fn user_role_and_token_compare_each_field() {
        let user = |name: Option<&str>,
                    email: Option<&str>,
                    display: Option<&str>,
                    photo: bool,
                    admin: bool,
                    off: bool| {
            User::restore(
                UserId::new(1).expect("id"),
                IdpSubject::new("sub").expect("sub"),
                name.map(str::to_owned),
                email.map(str::to_owned),
                display.map(|d| Name200::new(d).expect("display")),
                photo.then(|| PhotoKey::new([1; 16])),
                admin,
                off,
            )
        };
        let base = user(Some("n"), None, None, false, false, false);
        assert_eq!(super::user(&base, &base.clone()), []);
        for (other, field) in [
            (user(Some("m"), None, None, false, false, false), "name"),
            (
                user(Some("n"), Some("e@x.org"), None, false, false, false),
                "email",
            ),
            (
                user(Some("n"), None, Some("D"), false, false, false),
                "displayname",
            ),
            (user(Some("n"), None, None, true, false, false), "photo"),
            (user(Some("n"), None, None, false, true, false), "admin"),
            (user(Some("n"), None, None, false, false, true), "state"),
        ] {
            assert_eq!(fields(&super::user(&base, &other)), [field]);
        }
        let state = super::user(&base, &user(Some("n"), None, None, false, false, true));
        assert_eq!(
            state[0].detail(),
            &ChangeDetail::Values {
                before: AuditValue::Literal("active"),
                after: AuditValue::Literal("deactivated"),
            }
        );
        assert_eq!(role(Role::Owner, Role::Owner), []);
        assert_eq!(fields(&role(Role::Owner, Role::Member)), ["role"]);
        assert_eq!(fields(&token_revoked()), ["revoked"]);
    }
}
