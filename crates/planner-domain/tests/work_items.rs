//! Unit tests of `WorkItem`, `Comment`, `Tag`, the link types and `EntityError` (testing.md T1;
//! domain-model.md `WorkItem`, `Comment`, `Tag`, Link tables, DM2–DM7).

use planner_domain::entities::{
    Blocking, BlockingKey, BoardCard, BoardCardKey, Comment, EntityError, NewComment, NewTag,
    NewWorkItem, ParentRef, ProjectSettings, Tag, WorkItem, WorkItemTag, WorkItemTagKey,
};
use planner_domain::enums::{CommentKind, TagType, WorkItemKind};
use planner_domain::ids::{
    BoardColumnId, CommentId, ReleaseId, SprintId, TagId, UserId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{Color, LongText, TagName, TagValue, Title};
use time::{Date, Month, PrimitiveDateTime, Time};

const KINDS: [WorkItemKind; 8] = [
    WorkItemKind::Epic,
    WorkItemKind::Feature,
    WorkItemKind::UserStory,
    WorkItemKind::Task,
    WorkItemKind::Defect,
    WorkItemKind::Refactoring,
    WorkItemKind::Spike,
    WorkItemKind::Issue,
];

/// The table of BR-WI-014 (parent, child), independent of the implementation.
const BR_WI_014: [(WorkItemKind, WorkItemKind); 6] = [
    (WorkItemKind::Epic, WorkItemKind::Feature),
    (WorkItemKind::Feature, WorkItemKind::UserStory),
    (WorkItemKind::UserStory, WorkItemKind::Task),
    (WorkItemKind::Defect, WorkItemKind::Task),
    (WorkItemKind::Refactoring, WorkItemKind::Task),
    (WorkItemKind::Spike, WorkItemKind::Task),
];

fn wi(id: u32) -> WorkItemId {
    WorkItemId::new(id).unwrap()
}

fn date(day: u8) -> UtcDate {
    UtcDate::new(Date::from_calendar_date(2026, Month::November, day).unwrap())
}

/// A whole-second instant at `hour`:00:00 (comments keep whole seconds, FR-PLT-009).
fn dts(hour: u8) -> UtcDateTime {
    dt(hour).to_whole_seconds()
}

/// A millisecond instant at `hour`:00:00.250 (FR-WI-026).
fn dt(hour: u8) -> UtcDateTimeMs {
    let date = Date::from_calendar_date(2026, Month::November, 30).unwrap();
    UtcDateTimeMs::from_millis(PrimitiveDateTime::new(
        date,
        Time::from_hms_milli(hour, 0, 0, 250).unwrap(),
    ))
    .unwrap()
}

fn parent(id: u32, kind: WorkItemKind) -> ParentRef {
    ParentRef { id: wi(id), kind }
}

fn new_item(
    kind: WorkItemKind,
    parent: Option<ParentRef>,
    sprint: Option<SprintId>,
    release: Option<ReleaseId>,
) -> Result<NewWorkItem, EntityError> {
    NewWorkItem::new(
        kind,
        Title::new("Title").unwrap(),
        LongText::new("Description").unwrap(),
        parent,
        None,
        None,
        None,
        sprint,
        release,
        None,
    )
}

/// A stored open Work Item of `kind`, with no parent, Sprint or Release.
fn stored(kind: WorkItemKind) -> WorkItem {
    WorkItem::restore(
        wi(1),
        kind,
        Title::new("Title").unwrap(),
        LongText::new("Description").unwrap(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
}

// ------------------------------------------------------------------------------------------
// NewWorkItem
// ------------------------------------------------------------------------------------------

#[test]
fn fr_wi_003_fr_wi_006_new_work_item_keeps_its_fields_and_is_open() {
    let item = NewWorkItem::new(
        WorkItemKind::Task,
        Title::new("  Write tests ").unwrap(),
        LongText::new("All of them").unwrap(),
        Some(parent(7, WorkItemKind::UserStory)),
        Some(date(1)),
        Some(date(20)),
        Some(dt(9)),
        Some(SprintId::new(3)),
        Some(ReleaseId::new(4)),
        None,
    )
    .unwrap();
    assert_eq!(item.kind(), WorkItemKind::Task);
    assert_eq!(item.title().as_str(), "Write tests");
    assert_eq!(item.desc().as_str(), "All of them");
    assert_eq!(item.parent(), Some(parent(7, WorkItemKind::UserStory)));
    assert_eq!(
        (item.planstart(), item.planend()),
        (Some(date(1)), Some(date(20)))
    );
    assert_eq!(item.starteddt(), Some(dt(9)));
    assert_eq!(item.closeddt(), None);
    assert_eq!(item.sprint(), Some(SprintId::new(3)));
    assert_eq!(item.release(), Some(ReleaseId::new(4)));
}

#[test]
fn fr_wi_014_new_work_item_does_not_validate_date_order() {
    let item = NewWorkItem::new(
        WorkItemKind::Spike,
        Title::new("t").unwrap(),
        LongText::new("d").unwrap(),
        None,
        Some(date(20)),
        Some(date(1)),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert!(item.planstart() > item.planend());
}

#[test]
fn br_wi_014_fr_wi_016_new_work_item_parent_follows_the_table_for_all_64_pairs() {
    for child in KINDS {
        for parent_kind in KINDS {
            let result = new_item(child, Some(parent(9, parent_kind)), None, None);
            if BR_WI_014.contains(&(parent_kind, child)) {
                assert_eq!(result.unwrap().parent(), Some(parent(9, parent_kind)));
            } else {
                let err = result.unwrap_err();
                assert_eq!(
                    err,
                    EntityError::WorkItemParentNotAllowed {
                        kind: child,
                        parent: parent_kind
                    }
                );
                assert_eq!(err.requirement(), Some("FR-WI-016"));
            }
        }
    }
}

#[test]
fn br_wi_016_every_kind_may_be_created_without_a_parent() {
    for kind in KINDS {
        assert_eq!(
            new_item(kind, None, None, None).unwrap().parent(),
            None,
            "{kind:?}"
        );
    }
}

#[test]
fn br_wi_009_to_br_wi_012_the_decomposition_pairs_are_accepted() {
    // BR-WI-009 Epic > Feature, BR-WI-010 Feature > User Story, BR-WI-011 User Story > Task,
    // BR-WI-012 Defect, Refactoring, Spike > Task.
    for (parent_kind, child) in BR_WI_014 {
        assert!(new_item(child, Some(parent(2, parent_kind)), None, None).is_ok());
    }
}

#[test]
fn br_wi_013_an_issue_is_never_a_parent_or_a_child() {
    for other in KINDS {
        assert!(new_item(WorkItemKind::Issue, Some(parent(2, other)), None, None).is_err());
        assert!(new_item(other, Some(parent(2, WorkItemKind::Issue)), None, None).is_err());
    }
}

#[test]
fn fr_spr_011_new_work_item_refuses_a_sprint_for_epic_and_feature() {
    let sprint = Some(SprintId::new(1));
    for kind in KINDS {
        let result = new_item(kind, None, sprint, None);
        if matches!(kind, WorkItemKind::Epic | WorkItemKind::Feature) {
            let err = result.unwrap_err();
            assert_eq!(err, EntityError::WorkItemSprintNotAllowed(kind));
            assert_eq!(err.requirement(), Some("FR-SPR-011"));
        } else {
            assert_eq!(result.unwrap().sprint(), sprint, "{kind:?}");
        }
    }
}

#[test]
fn fr_rel_007_new_work_item_refuses_a_release_for_an_issue() {
    let release = Some(ReleaseId::new(1));
    for kind in KINDS {
        let result = new_item(kind, None, None, release);
        if kind == WorkItemKind::Issue {
            let err = result.unwrap_err();
            assert_eq!(err, EntityError::WorkItemReleaseNotAllowed(kind));
            assert_eq!(err.requirement(), Some("FR-REL-007"));
        } else {
            assert_eq!(result.unwrap().release(), release, "{kind:?}");
        }
    }
}

// ------------------------------------------------------------------------------------------
// WorkItem
// ------------------------------------------------------------------------------------------

#[test]
fn la8_work_item_restore_keeps_every_field() {
    let item = WorkItem::restore(
        wi(5),
        WorkItemKind::Task,
        Title::new("t").unwrap(),
        LongText::new("d").unwrap(),
        Some(parent(4, WorkItemKind::Defect)),
        Some(date(2)),
        Some(date(3)),
        Some(dt(8)),
        Some(dt(10)),
        Some(SprintId::new(6)),
        Some(ReleaseId::new(7)),
        None,
    );
    assert_eq!(item.id, wi(5));
    assert_eq!(item.kind(), WorkItemKind::Task);
    assert_eq!((item.title.as_str(), item.desc.as_str()), ("t", "d"));
    assert_eq!(item.parent(), Some(parent(4, WorkItemKind::Defect)));
    assert_eq!(
        (item.planstart, item.planend, item.starteddt),
        (Some(date(2)), Some(date(3)), Some(dt(8)))
    );
    assert_eq!(item.closeddt(), Some(dt(10)));
    assert_eq!(
        (item.sprint(), item.release()),
        (Some(SprintId::new(6)), Some(ReleaseId::new(7)))
    );
}

#[test]
fn fr_wi_022_set_parent_sets_changes_and_clears() {
    let mut item = stored(WorkItemKind::Task);
    item.set_parent(Some(parent(2, WorkItemKind::UserStory)))
        .unwrap();
    assert_eq!(item.parent(), Some(parent(2, WorkItemKind::UserStory)));
    item.set_parent(Some(parent(3, WorkItemKind::Spike)))
        .unwrap();
    assert_eq!(item.parent(), Some(parent(3, WorkItemKind::Spike)));
    item.set_parent(None).unwrap();
    assert_eq!(item.parent(), None);
}

#[test]
fn fr_wi_016_set_parent_follows_the_table_for_all_64_pairs_and_changes_nothing_on_refusal() {
    for child in KINDS {
        for parent_kind in KINDS {
            let mut item = stored(child);
            let result = item.set_parent(Some(parent(9, parent_kind)));
            if BR_WI_014.contains(&(parent_kind, child)) {
                assert_eq!(result, Ok(()));
                assert_eq!(item.parent(), Some(parent(9, parent_kind)));
            } else {
                assert_eq!(
                    result,
                    Err(EntityError::WorkItemParentNotAllowed {
                        kind: child,
                        parent: parent_kind
                    })
                );
                assert_eq!(item, stored(child), "unchanged after refusal");
            }
        }
    }
}

#[test]
fn fr_wi_016_refused_set_parent_keeps_the_previous_parent() {
    let mut item = stored(WorkItemKind::Task);
    item.set_parent(Some(parent(2, WorkItemKind::UserStory)))
        .unwrap();
    assert!(
        item.set_parent(Some(parent(3, WorkItemKind::Epic)))
            .is_err()
    );
    assert_eq!(item.parent(), Some(parent(2, WorkItemKind::UserStory)));
}

#[test]
fn fr_spr_010_fr_spr_011_fr_spr_012_set_sprint_assigns_moves_removes_and_refuses() {
    for kind in KINDS {
        let mut item = stored(kind);
        let result = item.set_sprint(Some(SprintId::new(1)));
        if matches!(kind, WorkItemKind::Epic | WorkItemKind::Feature) {
            assert_eq!(result, Err(EntityError::WorkItemSprintNotAllowed(kind)));
            assert_eq!(item.sprint(), None);
            // Removing a Sprint is never refused.
            assert_eq!(item.set_sprint(None), Ok(()));
        } else {
            assert_eq!(result, Ok(()));
            item.set_sprint(Some(SprintId::new(2))).unwrap();
            assert_eq!(item.sprint(), Some(SprintId::new(2)));
            item.set_sprint(None).unwrap();
            assert_eq!(item.sprint(), None);
        }
    }
}

#[test]
fn fr_rel_006_fr_rel_007_set_release_assigns_moves_removes_and_refuses() {
    for kind in KINDS {
        let mut item = stored(kind);
        let result = item.set_release(Some(ReleaseId::new(1)));
        if kind == WorkItemKind::Issue {
            assert_eq!(result, Err(EntityError::WorkItemReleaseNotAllowed(kind)));
            assert_eq!(item.release(), None);
            assert_eq!(item.set_release(None), Ok(()));
        } else {
            assert_eq!(result, Ok(()));
            item.set_release(Some(ReleaseId::new(2))).unwrap();
            assert_eq!(item.release(), Some(ReleaseId::new(2)));
            item.set_release(None).unwrap();
            assert_eq!(item.release(), None);
        }
    }
}

#[test]
fn fr_wi_007_close_sets_closeddt() {
    let mut item = stored(WorkItemKind::Task);
    item.close(dt(10)).unwrap();
    assert_eq!(item.closeddt(), Some(dt(10)));
}

#[test]
fn fr_cls_007_close_of_a_closed_work_item_is_refused_and_closeddt_unchanged() {
    let mut item = stored(WorkItemKind::Task);
    item.close(dt(10)).unwrap();
    let err = item.close(dt(11)).unwrap_err();
    assert_eq!(err, EntityError::WorkItemAlreadyClosed);
    assert_eq!(err.requirement(), Some("FR-CLS-007"));
    assert_eq!(item.closeddt(), Some(dt(10)));
}

#[test]
fn fr_wi_008_reopen_clears_closeddt_and_allows_a_new_close() {
    let mut item = stored(WorkItemKind::Issue);
    item.close(dt(10)).unwrap();
    item.reopen().unwrap();
    assert_eq!(item.closeddt(), None);
    item.close(dt(12)).unwrap();
    assert_eq!(item.closeddt(), Some(dt(12)));
}

#[test]
fn fr_cls_008_reopen_of_an_open_work_item_is_refused() {
    let mut item = stored(WorkItemKind::Task);
    let err = item.reopen().unwrap_err();
    assert_eq!(err, EntityError::WorkItemNotClosed);
    assert_eq!(err.requirement(), Some("FR-CLS-008"));
    assert_eq!(item, stored(WorkItemKind::Task));
}

#[test]
fn fr_wi_010_kind_survives_every_method() {
    let mut item = stored(WorkItemKind::Task);
    item.set_parent(Some(parent(2, WorkItemKind::UserStory)))
        .unwrap();
    item.set_sprint(Some(SprintId::new(1))).unwrap();
    item.set_release(Some(ReleaseId::new(1))).unwrap();
    item.close(dt(1)).unwrap();
    item.reopen().unwrap();
    assert_eq!(item.kind(), WorkItemKind::Task);
}

// ------------------------------------------------------------------------------------------
// Comment
// ------------------------------------------------------------------------------------------

#[test]
fn fr_cmt_004_fr_cmt_011_new_comment_keeps_author_and_has_no_editeddt() {
    let author = UserId::new(42).unwrap();
    let comment = NewComment::new(
        wi(3),
        CommentKind::FollowUp,
        LongText::new("next").unwrap(),
        author,
        dts(9),
    );
    assert_eq!(comment.wiid(), wi(3));
    assert_eq!(comment.kind(), CommentKind::FollowUp);
    assert_eq!(comment.text().as_str(), "next");
    assert_eq!(comment.author(), author);
    assert_eq!(comment.createddt(), dts(9));
    assert_eq!(comment.editeddt(), None);
}

#[test]
fn fr_cmt_008_edit_replaces_text_and_sets_editeddt_each_time() {
    let author = UserId::new(1).unwrap();
    let mut comment = Comment::restore(
        CommentId::new(u32::MAX),
        wi(3),
        CommentKind::Note,
        LongText::new("first").unwrap(),
        author,
        dts(8),
        None,
    );
    assert_eq!(comment.id, CommentId::new(u32::MAX));
    assert_eq!(comment.editeddt(), None);
    comment.edit(LongText::new("second").unwrap(), dts(9));
    assert_eq!(
        (comment.text().as_str(), comment.editeddt()),
        ("second", Some(dts(9)))
    );
    comment.edit(LongText::new("third").unwrap(), dts(10));
    assert_eq!(
        (comment.text().as_str(), comment.editeddt()),
        ("third", Some(dts(10)))
    );
    // DM6, FR-CMT-011, FR-CMT-002: kind, author, Work Item and creation stay fixed.
    assert_eq!(comment.kind(), CommentKind::Note);
    assert_eq!(comment.author(), author);
    assert_eq!(comment.wiid(), wi(3));
    assert_eq!(comment.createddt(), dts(8));
}

// ------------------------------------------------------------------------------------------
// Tag, ProjectSettings
// ------------------------------------------------------------------------------------------

#[test]
fn fr_tag_002_new_tag_keeps_its_fields() {
    let tag = NewTag::new(
        TagName::new("status").unwrap(),
        Some(TagValue::new("doing").unwrap()),
        Some(Color::new("#00ff00").unwrap()),
        Some(LongText::new("Work in progress").unwrap()),
    );
    assert_eq!(tag.name().as_str(), "status");
    assert_eq!(tag.value().map(TagValue::as_str), Some("doing"));
    assert_eq!(
        tag.color().map(|c| c.to_string()),
        Some("#00FF00".to_owned())
    );
    assert_eq!(tag.desc().map(LongText::as_str), Some("Work in progress"));

    let simple = NewTag::new(TagName::new("urgent").unwrap(), None, None, None);
    assert_eq!(
        (simple.value(), simple.color(), simple.desc()),
        (None, None, None)
    );
}

#[test]
fn fr_tag_009_tag_fields_are_editable() {
    let mut tag = Tag {
        id: TagId::new(1),
        name: TagName::new("a").unwrap(),
        value: None,
        color: None,
        desc: None,
    };
    tag.name = TagName::new("b").unwrap();
    tag.value = Some(TagValue::new("v").unwrap());
    tag.color = Some(Color::from_rgb(1).unwrap());
    tag.desc = Some(LongText::new("d").unwrap());
    assert_eq!(tag.written(), "b::v", "BR-TAG-002");
    assert_eq!(tag.tag_type(), TagType::Scoped, "BR-TAG-004");
    assert!(tag.tag_type().has_value());
    tag.value = None;
    assert_eq!(tag.written(), "b", "BR-TAG-002");
    assert_eq!(tag.tag_type(), TagType::Simple, "BR-TAG-004");
    assert!(!tag.tag_type().has_value());
    tag.value = Some(TagValue::new("v").unwrap());
    assert_eq!(tag.name.as_str(), "b");
    assert_eq!(tag.value.as_ref().map(TagValue::as_str), Some("v"));
}

#[test]
fn fr_prj_010_project_settings_description_is_optional() {
    let settings = ProjectSettings { desc: None };
    assert_eq!(settings.desc, None);
}

// ------------------------------------------------------------------------------------------
// Link tables
// ------------------------------------------------------------------------------------------

#[test]
fn fr_wi_009_an_issue_blocks_any_kind_including_another_issue() {
    let blocking = Blocking::new((wi(1), WorkItemKind::Issue), wi(2)).unwrap();
    assert_eq!((blocking.blocker(), blocking.blocked()), (wi(1), wi(2)));
    assert_eq!(
        blocking.key(),
        BlockingKey {
            blocker: wi(1),
            blocked: wi(2)
        }
    );
    assert_eq!(Blocking::restore(wi(1), wi(2)), blocking);
}

#[test]
fn fr_wi_009_only_an_issue_blocks() {
    for kind in KINDS.into_iter().filter(|k| *k != WorkItemKind::Issue) {
        let err = Blocking::new((wi(1), kind), wi(2)).unwrap_err();
        assert_eq!(err, EntityError::BlockerNotIssue(kind));
        assert_eq!(err.requirement(), Some("FR-WI-009"));
    }
}

#[test]
fn fr_wi_009_a_work_item_does_not_block_itself() {
    let err = Blocking::new((wi(5), WorkItemKind::Issue), wi(5)).unwrap_err();
    assert_eq!(err, EntityError::SelfBlock);
    assert_eq!(err.requirement(), Some("FR-WI-009"));
}

#[test]
fn fr_tag_005_work_item_tag_keeps_its_key() {
    let link = WorkItemTag::new(wi(3), TagId::new(4));
    assert_eq!((link.wiid(), link.tag()), (wi(3), TagId::new(4)));
    assert_eq!(
        link.key(),
        WorkItemTagKey {
            wiid: wi(3),
            tag: TagId::new(4)
        }
    );
    assert_eq!(WorkItemTag::restore(wi(3), TagId::new(4)), link);
}

#[test]
fn fr_kbn_015_fr_kbn_021_board_card_position_changes_but_not_its_key() {
    let mut card = BoardCard::new(BoardColumnId::new(2), wi(3), 1);
    assert_eq!(
        (card.column(), card.wiid(), card.position()),
        (BoardColumnId::new(2), wi(3), 1)
    );
    card.set_position(u32::MAX);
    assert_eq!(card.position(), u32::MAX);
    assert_eq!(
        card.key(),
        BoardCardKey {
            column: BoardColumnId::new(2),
            wiid: wi(3)
        }
    );
    assert_eq!(
        BoardCard::restore(BoardColumnId::new(2), wi(3), u32::MAX),
        card
    );
}
