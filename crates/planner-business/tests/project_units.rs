//! Tests of the project units (`WorkItems`, `Comments`, `Tags`, `Sprints`, `Releases`, `Boards`),
//! the `Views` unit (Gantt view model), the Audit unit and the Maintenance unit (task #178), over the
//! planner-testkit fakes and the controlled clock (LA16, LA24; testing.md › Layer tests:
//! Business; business-outputs.md Gantt view model, Rights and state flags; operations.md
//! Migration log).

#![allow(
    clippy::too_many_lines,
    reason = "scenario tests walk one rule set of a unit end to end"
)]

mod support;

use std::time::Duration;

use planner_business_contracts::dto::{
    BoardPatch, CardMoveInput, CardPageInput, ColumnOrderInput, CommentPatch, FilterInput,
    NewBoardInput, NewCommentInput, NewReleaseInput, NewSprintInput, NewTagInput, NewWorkItemInput,
    PageInput, ReleaseInput, ReleasePatch, SprintPatch, TagPatch, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::error::{Code, FieldCode};
use planner_business_contracts::services::access::IAccessService as _;
use planner_business_contracts::services::audit::IAuditService as _;
use planner_business_contracts::services::boards::IBoardService as _;
use planner_business_contracts::services::comments::ICommentService as _;
use planner_business_contracts::services::maintenance::IMaintenanceService as _;
use planner_business_contracts::services::releases::IReleaseService as _;
use planner_business_contracts::services::sprints::ISprintService as _;
use planner_business_contracts::services::tags::ITagService as _;
use planner_business_contracts::services::views::IViewService as _;
use planner_business_contracts::services::work_items::IWorkItemService as _;
use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, ISchemaMigrator as _, MigrationChecksum, MigrationDescription,
    MigrationStepError, SchemaState, SchemaTarget, StepKind, VersionedSchema,
};
use planner_data::page::{Order, PageRequest};
use planner_data::photo_store::{IPhotoStore as _, PhotoFileName};
use planner_data::repositories::BoardCardFilter;
use planner_domain::entities::{NewProject, Session};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity, ProjectState};
use planner_domain::ids::BoardColumnId;
use planner_domain::values::{PhotoKey, ProjectName, SessionIdHash};
use support::*;

// =============================================================================================
// Helpers
// =============================================================================================

impl Proj {
    async fn board(
        &self,
        name: &str,
        tags: Vec<u16>,
    ) -> planner_business_contracts::dto::BoardSummary {
        self.w
            .boards_unit()
            .create_board(
                &self.owner_c(),
                self.name,
                &NewBoardInput {
                    name: Some(name.to_owned()),
                    tags,
                },
            )
            .await
            .expect("create board")
    }

    async fn apply(&self, wi: u32, tag: u16) {
        self.w
            .work_items_unit()
            .apply_tag(&self.member_c(), self.name, wi, tag)
            .await
            .expect("apply tag");
    }

    /// The Work Item ids of the column, in card order.
    async fn column(&self, board: u16, column: BoardColumnId) -> Vec<u32> {
        self.w
            .boards_unit()
            .column_cards(
                &self.member_c(),
                self.name,
                board,
                column.get(),
                &CardPageInput {
                    sprint: None,
                    release: None,
                    after: None,
                    limit: Some(200),
                },
            )
            .await
            .expect("column cards")
            .items
            .iter()
            .map(|c| c.item.id.get())
            .collect()
    }

    async fn positions(&self, column: BoardColumnId) -> Vec<(u32, u32)> {
        let page = self
            .w
            .cards
            .list(
                None,
                &ProjectName::new(self.name).expect("name"),
                &BoardCardFilter {
                    column: Some(column),
                    wiid: None,
                    sprint: None,
                    release: None,
                },
                &PageRequest {
                    after: None,
                    limit: 200,
                    order: Order::Asc,
                },
            )
            .await
            .expect("cards");
        let mut cards: Vec<(u32, u32)> = page
            .items
            .iter()
            .map(|c| (c.wiid().get(), c.position()))
            .collect();
        cards.sort_by_key(|&(_, position)| position);
        cards
    }

    fn entries_since(
        log: &[planner_domain::entities::AuditEntry<ProjectAuditEntity>],
        from: usize,
    ) -> Vec<(AuditAction, ProjectAuditEntity, u32)> {
        log[from..]
            .iter()
            .map(|e| (e.action(), e.entity(), e.entityid()))
            .collect()
    }
}

fn columns(
    board: &planner_business_contracts::dto::BoardSummary,
) -> Vec<(BoardColumnId, BoardColumnKind)> {
    board.columns.iter().map(|c| (c.id, c.kind)).collect()
}

fn col(
    board: &planner_business_contracts::dto::BoardSummary,
    kind: BoardColumnKind,
) -> BoardColumnId {
    board
        .columns
        .iter()
        .find(|c| c.kind == kind)
        .expect("column")
        .id
}

// =============================================================================================
// WorkItems (work-items.md; FR-WI-*, FR-AUD-014)
// =============================================================================================

#[tokio::test]
async fn fr_aud_014_work_item_create_update_delete_entries() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    let task = p.wi_with("task", "Child", |i| i.parent = Some(story)).await;
    let issue = p.wi("issue", "Issue").await;
    p.block(issue, story).await;
    let wi = p.w.work_items_unit();
    let comment =
        p.w.comments_unit()
            .create_comment(
                &p.member_c(),
                p.name,
                story,
                &NewCommentInput {
                    kind: Some("NOTE".into()),
                    text: Some("hello".into()),
                },
            )
            .await
            .expect("comment");
    let start = p.log().await.len();
    wi.update_work_item(
        &p.member_c(),
        p.name,
        story,
        &WorkItemPatch {
            title: Some("Story 2".into()),
            ..Default::default()
        },
    )
    .await
    .expect("update");
    // An update that changes nothing records nothing.
    wi.update_work_item(
        &p.member_c(),
        p.name,
        story,
        &WorkItemPatch {
            title: Some("Story 2".into()),
            ..Default::default()
        },
    )
    .await
    .expect("same");
    wi.delete_work_item(&p.member_c(), p.name, story)
        .await
        .expect("delete");
    let log = p.log().await;
    let got = Proj::entries_since(&log, start);
    assert_eq!(
        got[0],
        (AuditAction::Modify, ProjectAuditEntity::WorkItem, story)
    );
    let mut rest = got[1..].to_vec();
    rest.sort_by_key(|e| (e.0 as u8, e.1 as u8, e.2));
    let mut expected = vec![
        (AuditAction::Delete, ProjectAuditEntity::WorkItem, story),
        (
            AuditAction::Delete,
            ProjectAuditEntity::Comment,
            comment.comment.id.get(),
        ),
        (AuditAction::Modify, ProjectAuditEntity::WorkItem, task),
        (AuditAction::Modify, ProjectAuditEntity::WorkItem, issue),
    ];
    expected.sort_by_key(|e| (e.0 as u8, e.1 as u8, e.2));
    assert_eq!(rest, expected);
    // The child lost its parent; the deleted item is gone.
    let child = wi
        .get_work_item(&p.member_c(), p.name, task)
        .await
        .expect("child");
    assert_eq!(child.item.parent(), None);
    assert_code(
        wi.get_work_item(&p.member_c(), p.name, story).await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_wi_work_item_refusal_codes() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let epic = p.wi("epic", "Epic").await;
    let task = p.wi("task", "Task").await;
    let issue = p.wi("issue", "Issue").await;
    // FR-WI-010
    assert_rule(
        wi.update_work_item(
            &p.member_c(),
            p.name,
            task,
            &WorkItemPatch {
                kind: Some("defect".into()),
                ..Default::default()
            },
        )
        .await,
        Code::WiKindImmutable,
        "FR-WI-010",
    );
    // FR-WI-016: a Task cannot have an Epic as parent.
    assert_rule(
        wi.update_work_item(
            &p.member_c(),
            p.name,
            task,
            &WorkItemPatch {
                parent: Some(Some(epic)),
                ..Default::default()
            },
        )
        .await,
        Code::WiParentNotAllowed,
        "FR-WI-016",
    );
    // FR-WI-009
    assert_rule(
        wi.add_blocking(&p.member_c(), p.name, task, epic).await,
        Code::WiBlockerNotIssue,
        "FR-WI-009",
    );
    assert_rule(
        wi.add_blocking(&p.member_c(), p.name, issue, issue).await,
        Code::WiSelfBlock,
        "FR-WI-009",
    );
    // FR-WI-017
    p.block(issue, task).await;
    assert_rule(
        wi.add_blocking(&p.member_c(), p.name, issue, task).await,
        Code::WiLinkExists,
        "FR-WI-017",
    );
    // FR-WI-023: a cycle between two Issues.
    let issue2 = p.wi("issue", "Issue 2").await;
    p.block(issue, issue2).await;
    assert_rule(
        wi.add_blocking(&p.member_c(), p.name, issue2, issue).await,
        Code::WiBlockingCycle,
        "FR-WI-023",
    );
    // Removing an absent link is NOT_FOUND.
    assert_code(
        wi.remove_blocking(&p.member_c(), p.name, issue2, task)
            .await,
        Code::NotFound,
    );
    wi.remove_blocking(&p.member_c(), p.name, issue, task)
        .await
        .expect("remove");
    // Validation in one VALIDATION_FAILED.
    let e = assert_field(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                kind: Some("story".into()),
                title: Some(" ".into()),
                desc: Some("d".into()),
                planstart: Some("2026/01/01".into()),
                ..Default::default()
            },
        )
        .await,
        "kind",
        FieldCode::Malformed,
    );
    assert_eq!(e.errors().len(), 3);
    // A missing parent, Sprint or Release is REFERENCE_NOT_FOUND.
    for input in [
        NewWorkItemInput {
            parent: Some(999),
            ..wi_input("task")
        },
        NewWorkItemInput {
            sprint: Some(9),
            ..wi_input("task")
        },
        NewWorkItemInput {
            release: Some(9),
            ..wi_input("task")
        },
    ] {
        assert_code(
            wi.create_work_item(&p.member_c(), p.name, &input).await,
            Code::ReferenceNotFound,
        );
    }
    assert_code(
        wi.get_work_item(&p.member_c(), p.name, 999).await,
        Code::NotFound,
    );
    assert_code(
        wi.get_work_item(&p.member_c(), p.name, 16_777_216).await,
        Code::NotFound,
    );
}

fn wi_input(kind: &str) -> NewWorkItemInput {
    NewWorkItemInput {
        kind: Some(kind.to_owned()),
        title: Some("T".into()),
        desc: Some("D".into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn fr_spr_011_020_fr_rel_007_015_fr_wi_024_assignment_rules() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let release = p.release("R1", None).await;
    assert_rule(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                sprint: Some(sprint),
                ..wi_input("epic")
            },
        )
        .await,
        Code::SprKindNotAllowed,
        "FR-SPR-011",
    );
    assert_rule(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                release: Some(release),
                ..wi_input("issue")
            },
        )
        .await,
        Code::RelKindNotAllowed,
        "FR-REL-007",
    );
    let done = p.wi_with("task", "Done", |i| i.sprint = Some(sprint)).await;
    let shipped = p
        .wi_with("task", "Shipped", |i| i.release = Some(release))
        .await;
    p.close(done).await;
    p.close(shipped).await;
    let sprints = p.w.sprints_unit();
    sprints
        .activate_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("activate");
    sprints
        .close_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("close");
    p.w.releases_unit()
        .release_release(
            &p.member_c(),
            p.name,
            release,
            &ReleaseInput {
                releaseddt: Some("2026-06-15".into()),
            },
        )
        .await
        .expect("release");
    let task = p.wi("task", "Other").await;
    assert_rule(
        wi.update_work_item(
            &p.member_c(),
            p.name,
            task,
            &WorkItemPatch {
                sprint: Some(Some(sprint)),
                ..Default::default()
            },
        )
        .await,
        Code::SprAssignmentFrozen,
        "FR-SPR-020",
    );
    assert_rule(
        wi.update_work_item(
            &p.member_c(),
            p.name,
            task,
            &WorkItemPatch {
                release: Some(Some(release)),
                ..Default::default()
            },
        )
        .await,
        Code::RelAssignmentFrozen,
        "FR-REL-015",
    );
    assert_rule(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                sprint: Some(sprint),
                ..wi_input("task")
            },
        )
        .await,
        Code::SprAssignmentFrozen,
        "FR-SPR-020",
    );
    assert_rule(
        wi.delete_work_item(&p.member_c(), p.name, done).await,
        Code::WiDeleteFrozen,
        "FR-WI-024",
    );
    assert_rule(
        wi.delete_work_item(&p.member_c(), p.name, shipped).await,
        Code::WiDeleteFrozen,
        "FR-WI-024",
    );
}

#[tokio::test]
async fn business_outputs_work_item_flags_and_rights() {
    let p = Proj::new().await;
    let issue = p.wi("issue", "Issue").await;
    let wi = p.w.work_items_unit();
    let d = wi
        .get_work_item(&p.member_c(), p.name, issue)
        .await
        .expect("member");
    assert!(d.can_close && !d.can_reopen && d.can_block);
    let d = wi
        .get_work_item(&p.viewer_c(), p.name, issue)
        .await
        .expect("viewer");
    assert!(!d.can_close && !d.can_reopen && !d.can_block);
    p.close(issue).await;
    let d = wi
        .get_work_item(&p.member_c(), p.name, issue)
        .await
        .expect("member");
    assert!(!d.can_close && d.can_reopen);
    // Writes need `read+write` and a writing role.
    assert_code(
        wi.create_work_item(&p.viewer_c(), p.name, &wi_input("task"))
            .await,
        Code::Forbidden,
    );
    // A token has its user's role (FR-AUTH-008): a viewer's token cannot write.
    let read = p.token_c(p.viewer).await;
    assert_code(
        wi.create_work_item(&read, p.name, &wi_input("task")).await,
        Code::Forbidden,
    );
    assert_code(
        wi.create_work_item(&p.outsider_c(), p.name, &wi_input("task"))
            .await,
        Code::NotFound,
    );
    let rw = p.token_c(p.member).await;
    wi.create_work_item(&rw, p.name, &wi_input("task"))
        .await
        .expect("member token");
    // The token's entry carries its device (FR-AUD-005).
    let log = p.log().await;
    assert_eq!(
        log.last().expect("entry").deviceid(),
        &planner_domain::values::DeviceId::Device(device("dev-1"))
    );
}

#[tokio::test]
async fn fr_tag_006_tag_apply_remove_and_list_filters() {
    let p = Proj::new().await;
    let tag = p.tag("area", Some("ui")).await;
    let task = p.wi("task", "Task").await;
    let wi = p.w.work_items_unit();
    let d = wi
        .apply_tag(&p.member_c(), p.name, task, tag)
        .await
        .expect("apply");
    assert_eq!(d.tags.len(), 1);
    assert_rule(
        wi.apply_tag(&p.member_c(), p.name, task, tag).await,
        Code::TagAlreadyApplied,
        "FR-TAG-006",
    );
    let d = wi
        .remove_tag(&p.member_c(), p.name, task, tag)
        .await
        .expect("remove");
    assert_empty(&d.tags);
    let log = p.log().await;
    let last2 = Proj::entries_since(&log, log.len() - 2);
    assert_eq!(
        last2,
        vec![
            (AuditAction::Modify, ProjectAuditEntity::WorkItem, task),
            (AuditAction::Modify, ProjectAuditEntity::WorkItem, task)
        ]
    );
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-30").await;
    let in_sprint = p.wi_with("task", "In", |i| i.sprint = Some(sprint)).await;
    let page = wi
        .list_work_items(
            &p.viewer_c(),
            p.name,
            &WorkItemListInput {
                sprint: Some(sprint),
                release: None,
                parent: None,
                page: PageInput::default(),
                ..WorkItemListInput::default()
            },
        )
        .await
        .expect("list");
    assert_eq!(
        page.items.iter().map(|i| i.id.get()).collect::<Vec<_>>(),
        vec![in_sprint]
    );
}

// =============================================================================================
// Comments (comments.md; FR-CMT-*, BR-CMT-001)
// =============================================================================================

#[tokio::test]
async fn fr_cmt_comment_lifecycle_rights_flags_and_entries() {
    let p = Proj::new().await;
    let task = p.wi("task", "Task").await;
    let unit = p.w.comments_unit();
    p.w.clock.set(at("2026-06-15T11:00:00"));
    let c = unit
        .create_comment(
            &p.member_c(),
            p.name,
            task,
            &NewCommentInput {
                kind: Some(" FOLLOW-UP ".into()),
                text: Some("text".into()),
            },
        )
        .await
        .expect("create");
    assert_eq!(c.comment.createddt(), at("2026-06-15T11:00:00"));
    assert!(c.can_edit && c.can_delete);
    let id = c.comment.id.get();
    // Flags per caller.
    let other = unit
        .get_comment(&p.viewer_c(), p.name, id)
        .await
        .expect("viewer");
    assert!(!other.can_edit && !other.can_delete);
    let owner = unit
        .get_comment(&p.owner_c(), p.name, id)
        .await
        .expect("owner");
    assert!(owner.can_edit);
    // Another member cannot edit; the owner can (FR-CMT-006).
    let second = p.w.user("second", false).await;
    p.w.role(p.id, second, planner_domain::enums::Role::Member)
        .await;
    let patch = CommentPatch {
        text: Some("edited".into()),
    };
    assert_code(
        unit.update_comment(&session(second), p.name, id, &patch)
            .await,
        Code::Forbidden,
    );
    p.w.clock.set(at("2026-06-15T12:00:00"));
    let edited = unit
        .update_comment(&p.owner_c(), p.name, id, &patch)
        .await
        .expect("owner edits");
    assert_eq!(edited.comment.editeddt(), Some(at("2026-06-15T12:00:00")));
    // A PATCH without text records nothing.
    let before = p.log().await.len();
    unit.update_comment(&p.member_c(), p.name, id, &CommentPatch { text: None })
        .await
        .expect("no-op");
    assert_eq!(p.log().await.len(), before);
    // FR-CMT-010: an author demoted to viewer loses the author rights.
    p.w.access()
        .update_member(
            &p.owner_c(),
            p.name,
            p.member.get(),
            &planner_business_contracts::dto::MemberPatch {
                role: Some("viewer".into()),
            },
        )
        .await
        .expect("demote");
    assert_code(
        unit.delete_comment(&p.member_c(), p.name, id).await,
        Code::Forbidden,
    );
    unit.delete_comment(&p.admin_c(), p.name, id)
        .await
        .expect("admin deletes");
    let log = p.log().await;
    let got: Vec<_> = log
        .iter()
        .filter(|e| e.entity() == ProjectAuditEntity::Comment)
        .map(|e| (e.action(), e.user()))
        .collect();
    assert_eq!(
        got,
        vec![
            (AuditAction::Create, p.member),
            (AuditAction::Modify, p.owner),
            (AuditAction::Delete, p.admin)
        ]
    );
    // The edit entry shares the instant of editeddt (L5).
    let modify = log
        .iter()
        .find(|e| e.entity() == ProjectAuditEntity::Comment && e.action() == AuditAction::Modify)
        .expect("modify");
    assert_eq!(modify.createddt(), at_ms("2026-06-15T12:00:00"));
}

#[tokio::test]
async fn br_cmt_001_comment_kind_validation() {
    let p = Proj::new().await;
    let task = p.wi("task", "Task").await;
    let unit = p.w.comments_unit();
    let e = assert_field(
        unit.create_comment(
            &p.member_c(),
            p.name,
            task,
            &NewCommentInput {
                kind: Some("note".into()),
                text: Some("t".into()),
            },
        )
        .await,
        "kind",
        FieldCode::Malformed,
    );
    assert_eq!(e.errors()[0].requirement, "BR-CMT-001");
    assert_code(
        unit.create_comment(
            &p.viewer_c(),
            p.name,
            task,
            &NewCommentInput {
                kind: Some("NOTE".into()),
                text: Some("t".into()),
            },
        )
        .await,
        Code::Forbidden,
    );
    assert_code(
        unit.create_comment(
            &p.member_c(),
            p.name,
            999,
            &NewCommentInput {
                kind: Some("NOTE".into()),
                text: Some("t".into()),
            },
        )
        .await,
        Code::NotFound,
    );
}

// =============================================================================================
// Tags (tags.md; FR-TAG-*)
// =============================================================================================

#[tokio::test]
async fn fr_tag_007_012_013_tag_refusals() {
    let p = Proj::new().await;
    let unit = p.w.tags_unit();
    p.tag("area", Some("ui")).await;
    p.tag("area", None).await;
    assert_rule(
        unit.create_tag(
            &p.member_c(),
            p.name,
            &NewTagInput {
                name: Some("area".into()),
                desc: None,
                color: None,
                value: Some("ui".into()),
            },
        )
        .await,
        Code::TagDuplicate,
        "FR-TAG-007",
    );
    let e = assert_field(
        unit.create_tag(
            &p.member_c(),
            p.name,
            &NewTagInput {
                name: Some("bad name!".into()),
                desc: None,
                color: Some("red".into()),
                value: None,
            },
        )
        .await,
        "name",
        FieldCode::Malformed,
    );
    let reqs: Vec<_> = e
        .errors()
        .iter()
        .map(|f| (&*f.field, f.requirement))
        .collect();
    assert!(reqs.contains(&("name", "FR-TAG-012")) && reqs.contains(&("color", "FR-TAG-013")));
    assert_code(
        unit.create_tag(
            &p.viewer_c(),
            p.name,
            &NewTagInput {
                name: Some("x".into()),
                desc: None,
                color: None,
                value: None,
            },
        )
        .await,
        Code::Forbidden,
    );
}

#[tokio::test]
async fn fr_aud_014_tag_edit_and_delete_entries_with_card_maintenance() {
    let p = Proj::new().await;
    let tag = p.tag("area", Some("ui")).await;
    let board = p.board("Board", vec![tag]).await;
    let task = p.wi("task", "Task").await;
    p.apply(task, tag).await;
    let tag_col = col(
        &board,
        BoardColumnKind::Tag(planner_domain::ids::TagId::new(tag)),
    );
    let open = col(&board, BoardColumnKind::Open);
    assert_eq!(p.column(board.id.get(), tag_col).await, vec![task]);
    assert_empty(&p.column(board.id.get(), open).await);
    let unit = p.w.tags_unit();
    let start = p.log().await.len();
    // An edit that changes nothing records nothing.
    unit.update_tag(
        &p.member_c(),
        p.name,
        tag,
        &TagPatch {
            name: Some("area".into()),
            ..Default::default()
        },
    )
    .await
    .expect("same");
    assert_eq!(p.log().await.len(), start);
    unit.update_tag(
        &p.member_c(),
        p.name,
        tag,
        &TagPatch {
            color: Some(Some("#ff0000".into())),
            ..Default::default()
        },
    )
    .await
    .expect("edit");
    unit.delete_tag(&p.member_c(), p.name, tag)
        .await
        .expect("delete");
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![
            (AuditAction::Modify, ProjectAuditEntity::Tag, u32::from(tag)),
            (AuditAction::Delete, ProjectAuditEntity::Tag, u32::from(tag)),
            (AuditAction::Modify, ProjectAuditEntity::WorkItem, task),
            (
                AuditAction::Modify,
                ProjectAuditEntity::Board,
                u32::from(board.id.get())
            ),
        ]
    );
    // The column is gone and the Work Item re-entered `open` (FR-KBN-005).
    let conf =
        p.w.boards_unit()
            .board_configuration(&p.owner_c(), p.name, board.id.get())
            .await
            .expect("conf");
    assert_eq!(conf.columns.len(), 2);
    assert_eq!(p.column(board.id.get(), open).await, vec![task]);
}

// =============================================================================================
// Sprints (sprints.md; FR-SPR-*)
// =============================================================================================

#[tokio::test]
async fn fr_spr_sprint_refusal_codes_and_flags() {
    let p = Proj::new().await;
    let unit = p.w.sprints_unit();
    let s1 = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let s2 = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    let new = |name: &str, start: &str, end: &str| NewSprintInput {
        name: Some(name.to_owned()),
        goal: None,
        startdt: Some(start.to_owned()),
        enddt: Some(end.to_owned()),
    };
    assert_rule(
        unit.create_sprint(
            &p.member_c(),
            p.name,
            &new("s1", "2026-07-01", "2026-07-02"),
        )
        .await,
        Code::SprNameTaken,
        "FR-SPR-016",
    );
    assert_field(
        unit.create_sprint(
            &p.member_c(),
            p.name,
            &new("S3", "2026-07-02", "2026-07-01"),
        )
        .await,
        "enddt",
        FieldCode::EndBeforeStart,
    );
    let v = unit
        .get_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("get");
    assert!(v.can_edit && v.can_activate && !v.can_close && v.can_delete);
    let v = unit
        .get_sprint(&p.viewer_c(), p.name, s1)
        .await
        .expect("viewer");
    assert!(!v.can_edit && !v.can_activate && !v.can_close && !v.can_delete);
    assert_rule(
        unit.close_sprint(&p.member_c(), p.name, s1).await,
        Code::SprInvalidTransition,
        "FR-SPR-007",
    );
    let v = unit
        .activate_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("activate");
    assert!(!v.can_activate && v.can_close);
    assert_rule(
        unit.activate_sprint(&p.member_c(), p.name, s2).await,
        Code::SprAlreadyActive,
        "FR-SPR-008",
    );
    let task = p.wi_with("task", "Open", |i| i.sprint = Some(s1)).await;
    assert_rule(
        unit.close_sprint(&p.member_c(), p.name, s1).await,
        Code::SprOpenItems,
        "FR-SPR-009",
    );
    p.close(task).await;
    let v = unit
        .close_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("close");
    assert!(!v.can_edit && !v.can_delete && !v.can_close);
    assert_rule(
        unit.update_sprint(
            &p.member_c(),
            p.name,
            s1,
            &SprintPatch {
                name: Some("S1b".into()),
                ..Default::default()
            },
        )
        .await,
        Code::SprFrozen,
        "FR-SPR-022",
    );
    assert_rule(
        unit.delete_sprint(&p.member_c(), p.name, s1).await,
        Code::SprDeleteClosed,
        "FR-SPR-023",
    );
    p.wi_with("task", "In S2", |i| i.sprint = Some(s2)).await;
    assert_rule(
        unit.delete_sprint(&p.member_c(), p.name, s2).await,
        Code::SprHasItems,
        "FR-SPR-021",
    );
    assert_code(
        unit.get_sprint(&p.member_c(), p.name, 99).await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_spr_014_sprint_entries_and_partial_date_patch() {
    let p = Proj::new().await;
    let unit = p.w.sprints_unit();
    let start = p.log().await.len();
    let s = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let v = unit
        .update_sprint(
            &p.member_c(),
            p.name,
            s,
            &SprintPatch {
                enddt: Some("2026-06-20".into()),
                ..Default::default()
            },
        )
        .await
        .expect("patch end");
    assert_eq!(
        v.sprint.startdt(),
        planner_business::internal::input::parse_date("2026-06-01").expect("d")
    );
    assert_field(
        unit.update_sprint(
            &p.member_c(),
            p.name,
            s,
            &SprintPatch {
                enddt: Some("2026-05-01".into()),
                ..Default::default()
            },
        )
        .await,
        "enddt",
        FieldCode::EndBeforeStart,
    );
    unit.delete_sprint(&p.member_c(), p.name, s)
        .await
        .expect("delete");
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![
            (
                AuditAction::Create,
                ProjectAuditEntity::Sprint,
                u32::from(s)
            ),
            (
                AuditAction::Modify,
                ProjectAuditEntity::Sprint,
                u32::from(s)
            ),
            (
                AuditAction::Delete,
                ProjectAuditEntity::Sprint,
                u32::from(s)
            ),
        ]
    );
}

// =============================================================================================
// Releases (releases.md; FR-REL-*)
// =============================================================================================

#[tokio::test]
async fn fr_rel_release_refusal_codes_and_flags() {
    let p = Proj::new().await;
    let unit = p.w.releases_unit();
    let r = p.release("R1", Some("2026-07-01")).await;
    let new = |name: &str| NewReleaseInput {
        name: Some(name.to_owned()),
        desc: None,
        plandt: None,
        releaseddt: None,
    };
    assert_rule(
        unit.create_release(&p.member_c(), p.name, &new("r1")).await,
        Code::RelNameTaken,
        "FR-REL-012",
    );
    assert_field(
        unit.create_release(
            &p.member_c(),
            p.name,
            &NewReleaseInput {
                releaseddt: Some(String::new()),
                ..new("R2")
            },
        )
        .await,
        "releaseddt",
        FieldCode::NotSettable,
    );
    assert_field(
        unit.update_release(
            &p.member_c(),
            p.name,
            r,
            &ReleasePatch {
                releaseddt: Some(Some("2026-06-01".into())),
                ..Default::default()
            },
        )
        .await,
        "releaseddt",
        FieldCode::NotSettable,
    );
    let v = unit
        .get_release(&p.member_c(), p.name, r)
        .await
        .expect("get");
    assert!(v.can_edit && v.can_release && v.can_delete);
    let v = unit
        .get_release(&p.viewer_c(), p.name, r)
        .await
        .expect("viewer");
    assert!(!v.can_edit && !v.can_release && !v.can_delete);
    let release = |date: &str| ReleaseInput {
        releaseddt: Some(date.to_owned()),
    };
    assert_rule(
        unit.release_release(&p.member_c(), p.name, r, &release("2026-06-16"))
            .await,
        Code::RelDateInFuture,
        "FR-REL-018",
    );
    let task = p.wi_with("task", "Open", |i| i.release = Some(r)).await;
    assert_rule(
        unit.release_release(&p.member_c(), p.name, r, &release("2026-06-15"))
            .await,
        Code::RelOpenItems,
        "FR-REL-005",
    );
    p.close(task).await;
    let v = unit
        .release_release(&p.member_c(), p.name, r, &release("2026-06-15"))
        .await
        .expect("release today");
    assert!(!v.can_edit && !v.can_release && !v.can_delete);
    assert_rule(
        unit.release_release(&p.member_c(), p.name, r, &release("2026-06-14"))
            .await,
        Code::RelFrozen,
        "FR-REL-019",
    );
    let patch = |releaseddt: Option<&str>| ReleasePatch {
        releaseddt: Some(releaseddt.map(str::to_owned)),
        ..Default::default()
    };
    assert_rule(
        unit.update_release(&p.member_c(), p.name, r, &patch(None))
            .await,
        Code::RelUnrelease,
        "FR-REL-014",
    );
    assert_rule(
        unit.update_release(&p.member_c(), p.name, r, &patch(Some("2026-06-10")))
            .await,
        Code::RelFrozen,
        "FR-REL-019",
    );
    unit.update_release(&p.member_c(), p.name, r, &patch(Some("2026-06-15")))
        .await
        .expect("same date changes nothing");
    assert_rule(
        unit.update_release(
            &p.member_c(),
            p.name,
            r,
            &ReleasePatch {
                name: Some("R9".into()),
                ..Default::default()
            },
        )
        .await,
        Code::RelFrozen,
        "FR-REL-019",
    );
    assert_rule(
        unit.delete_release(&p.member_c(), p.name, r).await,
        Code::RelDeleteReleased,
        "FR-REL-020",
    );
    let r2 = p.release("R2", None).await;
    p.wi_with("task", "In R2", |i| i.release = Some(r2)).await;
    assert_rule(
        unit.delete_release(&p.member_c(), p.name, r2).await,
        Code::RelHasItems,
        "FR-REL-016",
    );
}

#[tokio::test]
async fn fr_aud_014_release_entries() {
    let p = Proj::new().await;
    let unit = p.w.releases_unit();
    let start = p.log().await.len();
    let r = p.release("R1", None).await;
    unit.release_release(
        &p.member_c(),
        p.name,
        r,
        &ReleaseInput {
            releaseddt: Some("2026-06-01".into()),
        },
    )
    .await
    .expect("release");
    let r2 = p.release("R2", None).await;
    unit.delete_release(&p.member_c(), p.name, r2)
        .await
        .expect("delete");
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![
            (
                AuditAction::Create,
                ProjectAuditEntity::Release,
                u32::from(r)
            ),
            (
                AuditAction::Modify,
                ProjectAuditEntity::Release,
                u32::from(r)
            ),
            (
                AuditAction::Create,
                ProjectAuditEntity::Release,
                u32::from(r2)
            ),
            (
                AuditAction::Delete,
                ProjectAuditEntity::Release,
                u32::from(r2)
            ),
        ]
    );
}

// =============================================================================================
// Boards (kanban.md; FR-KBN-*)
// =============================================================================================

#[tokio::test]
async fn fr_kbn_board_configuration_refusals_and_rights() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let t1 = p.tag("a", None).await;
    p.board("Main", vec![t1]).await;
    let input = |name: &str, tags: Vec<u16>| NewBoardInput {
        name: Some(name.to_owned()),
        tags,
    };
    assert_rule(
        unit.create_board(&p.owner_c(), p.name, &input("main", vec![]))
            .await,
        Code::KbnNameTaken,
        "FR-KBN-022",
    );
    assert_rule(
        unit.create_board(&p.owner_c(), p.name, &input("B2", vec![t1, t1]))
            .await,
        Code::KbnDuplicateColumn,
        "FR-KBN-020",
    );
    assert_rule(
        unit.create_board(&p.owner_c(), p.name, &input("B3", (1..=51).collect()))
            .await,
        Code::KbnTooManyColumns,
        "FR-KBN-024",
    );
    // Configuration is the owner's (FR-KBN-016).
    assert_code(
        unit.create_board(&p.member_c(), p.name, &input("B4", vec![]))
            .await,
        Code::Forbidden,
    );
    assert_code(
        unit.board_configuration(&p.member_c(), p.name, 1).await,
        Code::Forbidden,
    );
    assert_code(
        unit.delete_board(&p.member_c(), p.name, 1).await,
        Code::Forbidden,
    );
    // A tag that does not exist is refused by its foreign key.
    assert_code(
        unit.create_board(&p.owner_c(), p.name, &input("B5", vec![77]))
            .await,
        Code::ReferenceNotFound,
    );
    let v = unit
        .get_board(&p.viewer_c(), p.name, 1, &FilterInput::default())
        .await
        .expect("viewer reads");
    assert!(!v.can_move);
    let v = unit
        .get_board(&p.member_c(), p.name, 1, &FilterInput::default())
        .await
        .expect("member reads");
    assert!(v.can_move);
}

#[tokio::test]
async fn fr_kbn_021_entering_cards_at_the_bottom_and_board_entries() {
    let p = Proj::new().await;
    let t1 = p.tag("a", None).await;
    let start = p.log().await.len();
    let board = p.board("Main", vec![t1]).await;
    let open = col(&board, BoardColumnKind::Open);
    let a = p.wi("task", "A").await;
    let b = p.wi("task", "B").await;
    let c = p.wi("task", "C").await;
    assert_eq!(p.positions(open).await, vec![(a, 1), (b, 2), (c, 3)]);
    // Automatic placement records no entry (FR-KBN-021): only the creates.
    let log = p.log().await;
    let got = Proj::entries_since(&log, start);
    assert_eq!(
        got[0],
        (
            AuditAction::Create,
            ProjectAuditEntity::Board,
            u32::from(board.id.get())
        )
    );
    assert!(
        got[1..]
            .iter()
            .all(|e| e.1 == ProjectAuditEntity::WorkItem && e.0 == AuditAction::Create)
    );
    // A board created later is filled with the existing Work Items (FR-KBN-004…006).
    let late = p.board("Late", vec![]).await;
    assert_eq!(
        p.column(late.id.get(), col(&late, BoardColumnKind::Open))
            .await,
        vec![a, b, c]
    );
    // Board update: a renamed board with a new column, one `modify board`.
    let t2 = p.tag("b", None).await;
    let before = p.log().await.len();
    let updated =
        p.w.boards_unit()
            .update_board(
                &p.owner_c(),
                p.name,
                board.id.get(),
                &BoardPatch {
                    name: Some("Main 2".into()),
                    tags: Some(vec![t2, t1]),
                },
            )
            .await
            .expect("update");
    let kinds: Vec<_> = columns(&updated).into_iter().map(|(_, k)| k).collect();
    assert_eq!(
        kinds,
        vec![
            BoardColumnKind::Open,
            BoardColumnKind::Tag(planner_domain::ids::TagId::new(t2)),
            BoardColumnKind::Tag(planner_domain::ids::TagId::new(t1)),
            BoardColumnKind::Closed
        ]
    );
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, before),
        vec![(
            AuditAction::Modify,
            ProjectAuditEntity::Board,
            u32::from(board.id.get())
        )]
    );
}

#[tokio::test]
async fn uc_kbn_001_card_move_changes_tags_closes_and_reopens() {
    let p = Proj::new().await;
    let t1 = p.tag("doing", None).await;
    let board = p.board("Main", vec![t1]).await;
    let bid = board.id.get();
    let open = col(&board, BoardColumnKind::Open);
    let doing = col(
        &board,
        BoardColumnKind::Tag(planner_domain::ids::TagId::new(t1)),
    );
    let closed = col(&board, BoardColumnKind::Closed);
    let a = p.wi("task", "A").await;
    let unit = p.w.boards_unit();
    let mv = |from: BoardColumnId, to: BoardColumnId| CardMoveInput {
        wiid: Some(a),
        from: Some(from.get()),
        to: Some(to.get()),
        ..Default::default()
    };
    let start = p.log().await.len();
    unit.move_card(&p.member_c(), p.name, bid, &mv(open, doing))
        .await
        .expect("to doing");
    let wi = p.w.work_items_unit();
    let d = wi
        .get_work_item(&p.member_c(), p.name, a)
        .await
        .expect("get");
    assert_eq!(
        d.tags.iter().map(|t| t.id.get()).collect::<Vec<_>>(),
        vec![t1],
        "FR-KBN-009"
    );
    assert_eq!(p.column(bid, doing).await, vec![a]);
    unit.move_card(&p.member_c(), p.name, bid, &mv(doing, closed))
        .await
        .expect("to closed");
    let d = wi
        .get_work_item(&p.member_c(), p.name, a)
        .await
        .expect("get");
    assert!(d.item.closeddt().is_some(), "FR-KBN-013");
    assert!(d.tags.is_empty(), "FR-KBN-010: the source tag is removed");
    unit.move_card(&p.member_c(), p.name, bid, &mv(closed, open))
        .await
        .expect("reopen");
    let d = wi
        .get_work_item(&p.member_c(), p.name, a)
        .await
        .expect("get");
    assert!(d.item.closeddt().is_none(), "FR-KBN-014");
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![(AuditAction::Modify, ProjectAuditEntity::WorkItem, a); 3]
    );
    // Refusals: the card is not in `from`; a column not on the board; the closing rules.
    assert_code(
        unit.move_card(&p.member_c(), p.name, bid, &mv(doing, closed))
            .await,
        Code::NotFound,
    );
    assert_code(
        unit.move_card(
            &p.member_c(),
            p.name,
            bid,
            &mv(open, BoardColumnId::new(999)),
        )
        .await,
        Code::NotFound,
    );
    let story = p.wi("userstory", "S").await;
    p.wi_with("task", "child", |i| i.parent = Some(story)).await;
    assert_rule(
        unit.move_card(
            &p.member_c(),
            p.name,
            bid,
            &CardMoveInput {
                wiid: Some(story),
                from: Some(open.get()),
                to: Some(closed.get()),
                ..Default::default()
            },
        )
        .await,
        Code::ClsOpenChildren,
        "BR-CLS-001",
    );
    assert_code(
        unit.move_card(&p.viewer_c(), p.name, bid, &mv(open, doing))
            .await,
        Code::Forbidden,
    );
    assert_field(
        unit.move_card(
            &p.member_c(),
            p.name,
            bid,
            &CardMoveInput {
                wiid: None,
                from: None,
                to: Some(1),
                ..Default::default()
            },
        )
        .await,
        "wiid",
        FieldCode::Required,
    );
}

#[tokio::test]
async fn fr_kbn_025_partial_reorder_swaps_the_positions_of_the_subset() {
    let p = Proj::new().await;
    let board = p.board("Main", vec![]).await;
    let bid = board.id.get();
    let open = col(&board, BoardColumnKind::Open);
    let wa = p.wi("task", "A").await;
    let wb = p.wi("task", "B").await;
    let wc = p.wi("task", "C").await;
    let wd = p.wi("task", "D").await;
    let unit = p.w.boards_unit();
    let start = p.log().await.len();
    // Naming D then B: those two swap their places; A and C keep theirs.
    unit.reorder_column(
        &p.member_c(),
        p.name,
        bid,
        open.get(),
        &ColumnOrderInput {
            wiids: vec![wd, wb],
        },
    )
    .await
    .expect("reorder");
    assert_eq!(p.column(bid, open).await, vec![wa, wd, wc, wb]);
    assert_eq!(
        p.positions(open).await,
        vec![(wa, 1), (wd, 2), (wc, 3), (wb, 4)],
        "renumbered 1..n"
    );
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![(
            AuditAction::Modify,
            ProjectAuditEntity::Board,
            u32::from(bid)
        )]
    );
    // A card outside the column: NOT_IN_COLUMN; wa card named twice: REPEATED.
    let closed_card = p.wi("task", "E").await;
    p.close(closed_card).await;
    let e = assert_field(
        unit.reorder_column(
            &p.member_c(),
            p.name,
            bid,
            open.get(),
            &ColumnOrderInput {
                wiids: vec![wa, closed_card],
            },
        )
        .await,
        "wiid",
        FieldCode::NotInColumn,
    );
    assert_eq!(e.errors()[0].requirement, "FR-KBN-025");
    assert_field(
        unit.reorder_column(
            &p.member_c(),
            p.name,
            bid,
            open.get(),
            &ColumnOrderInput {
                wiids: vec![wa, wc, wa],
            },
        )
        .await,
        "wiid",
        FieldCode::Repeated,
    );
    // An empty list changes nothing.
    let before = p.log().await.len();
    unit.reorder_column(
        &p.member_c(),
        p.name,
        bid,
        open.get(),
        &ColumnOrderInput { wiids: vec![] },
    )
    .await
    .expect("empty");
    assert_eq!(p.log().await.len(), before);
    assert_code(
        unit.reorder_column(
            &p.viewer_c(),
            p.name,
            bid,
            open.get(),
            &ColumnOrderInput { wiids: vec![wa] },
        )
        .await,
        Code::Forbidden,
    );
}

#[tokio::test]
async fn fr_kbn_016_board_delete_entry() {
    let p = Proj::new().await;
    let board = p.board("Main", vec![]).await;
    let start = p.log().await.len();
    p.w.boards_unit()
        .delete_board(&p.owner_c(), p.name, board.id.get())
        .await
        .expect("delete");
    let log = p.log().await;
    assert_eq!(
        Proj::entries_since(&log, start),
        vec![(
            AuditAction::Delete,
            ProjectAuditEntity::Board,
            u32::from(board.id.get())
        )]
    );
    assert_code(
        p.w.boards_unit()
            .get_board(
                &p.member_c(),
                p.name,
                board.id.get(),
                &FilterInput::default(),
            )
            .await,
        Code::NotFound,
    );
}

// =============================================================================================
// Views: Gantt view model (business-outputs.md; FR-VIEW-003…018)
// =============================================================================================

fn d(text: &str) -> planner_domain::time::UtcDate {
    planner_business::internal::input::parse_date(text).expect("date")
}

#[tokio::test]
async fn fr_view_018_axis_none_when_nothing_is_drawn() {
    let p = Proj::new().await;
    p.wi("task", "No dates").await;
    p.release("Undated", None).await;
    let g =
        p.w.views()
            .gantt(&p.viewer_c(), p.name, &FilterInput::default())
            .await
            .expect("gantt");
    assert!(g.axis.is_none());
    assert!(g.rows.is_empty() && g.sprints.is_empty() && g.releases.is_empty());
}

#[tokio::test]
async fn fr_view_gantt_rows_bars_markers_history_and_month_labels() {
    let p = Proj::new().await;
    // today = 2026-06-15 (T0)
    let plan = p
        .wi_with("task", "Plan", |i| {
            i.planstart = Some("2026-05-20".into());
            i.planend = Some("2026-05-25".into());
        })
        .await;
    let inverted = p
        .wi_with("task", "Inverted", |i| {
            i.planstart = Some("2026-06-10".into());
            i.planend = Some("2026-06-01".into());
        })
        .await;
    let marker = p
        .wi_with("task", "Marker", |i| i.planend = Some("2026-07-10".into()))
        .await;
    let open_hist = p
        .wi_with("task", "Open", |i| {
            i.starteddt = Some("2026-06-05T08:00:00".into());
        })
        .await;
    let closed_hist = p
        .wi_with("task", "Closed", |i| {
            i.starteddt = Some("2026-06-02T23:59:59".into());
        })
        .await;
    let close_only = p.wi("task", "Close only").await;
    let nothing = p.wi("task", "Nothing").await;
    p.w.clock.set(at("2026-06-12T09:00:00"));
    p.close(closed_hist).await;
    p.close(close_only).await;
    p.w.clock.set(at("2026-06-15T10:00:00"));

    let gantt =
        p.w.views()
            .gantt(&p.viewer_c(), p.name, &FilterInput::default())
            .await
            .expect("gantt");
    let axis = gantt.axis.expect("axis");
    // Extent: 2026-05-20 (plan start) … 2026-07-10 (marker).
    assert_eq!(axis.start, d("2026-05-20"));
    assert_eq!(axis.days, 52);
    let labels: Vec<_> = axis.month_labels.iter().map(|l| (l.day, l.date)).collect();
    assert_eq!(labels, vec![(12, d("2026-06-01")), (42, d("2026-07-01"))]);
    let row = |id: u32| gantt.rows.iter().find(|row_v| row_v.wiid.get() == id);
    assert!(
        row(nothing).is_none(),
        "FR-VIEW-015: a row without bar or marker is left out"
    );
    let row_v = row(plan).expect("plan");
    let span = row_v.plan.clone().expect("plan bar");
    assert_eq!((span.from, span.to, span.inverted), (0, 5, false));
    assert_eq!(
        (
            row_v.plan_marker,
            row_v.history.is_none(),
            row_v.close_marker
        ),
        (None, true, None)
    );
    let span = row(inverted).expect("inverted").plan.clone().expect("bar");
    assert_eq!((span.from, span.to, span.inverted), (12, 21, true));
    let row_v = row(marker).expect("marker");
    assert_eq!((row_v.plan.is_none(), row_v.plan_marker), (true, Some(51)));
    let hist = row(open_hist)
        .expect("open")
        .history
        .clone()
        .expect("history");
    assert_eq!(
        (hist.span.from, hist.span.to, hist.open),
        (16, 26, true),
        "open history ends today"
    );
    let hist = row(closed_hist)
        .expect("closed")
        .history
        .clone()
        .expect("history");
    assert_eq!((hist.span.from, hist.span.to, hist.open), (13, 23, false));
    assert_eq!(row(closed_hist).expect("closed").close_marker, None);
    let row_v = row(close_only).expect("close only");
    assert_eq!(
        (row_v.history.is_none(), row_v.close_marker),
        (true, Some(23))
    );
    // Rows in ascending id.
    let ids: Vec<_> = gantt.rows.iter().map(|row_v| row_v.wiid.get()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}

#[tokio::test]
async fn fr_view_006_017_sprints_and_releases_drawn_whatever_the_filters() {
    let p = Proj::new().await;
    let s1 = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let s2 = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    let r1 = p.release("R1", Some("2026-07-01")).await;
    p.release("Undated", None).await;
    let r3 = p.release("R3", None).await;
    p.w.releases_unit()
        .release_release(
            &p.member_c(),
            p.name,
            r3,
            &ReleaseInput {
                releaseddt: Some("2026-06-10".into()),
            },
        )
        .await
        .expect("release");
    let a = p
        .wi_with("task", "In S1", |i| {
            i.sprint = Some(s1);
            i.planstart = Some("2026-06-02".into());
        })
        .await;
    p.wi_with("task", "In S2", |i| {
        i.sprint = Some(s2);
        i.planstart = Some("2026-06-16".into());
    })
    .await;
    let gantt =
        p.w.views()
            .gantt(
                &p.viewer_c(),
                p.name,
                &FilterInput {
                    sprint: Some(s1),
                    release: None,
                },
            )
            .await
            .expect("gantt");
    assert_eq!(
        gantt
            .rows
            .iter()
            .map(|row_v| row_v.wiid.get())
            .collect::<Vec<_>>(),
        vec![a]
    );
    assert_eq!(gantt.sprints.len(), 2, "every Sprint whatever the filters");
    let s2v = gantt
        .sprints
        .iter()
        .find(|span| span.id.get() == s2)
        .expect("s2");
    assert_eq!((s2v.span.from, s2v.span.to), (14, 27));
    // Releases with a date only; planned and released positions.
    assert_eq!(gantt.releases.len(), 2);
    let r1v = gantt
        .releases
        .iter()
        .find(|row_v| row_v.id.get() == r1)
        .expect("r1");
    assert_eq!((r1v.planned, r1v.released), (Some(30), None));
    let r3v = gantt
        .releases
        .iter()
        .find(|row_v| row_v.id.get() == r3)
        .expect("r3");
    assert_eq!((r3v.planned, r3v.released), (None, Some(9)));
    assert_code(
        p.w.views()
            .gantt(&p.outsider_c(), p.name, &FilterInput::default())
            .await,
        Code::NotFound,
    );
}

// =============================================================================================
// Views: Work Item tree (business-outputs.md; FR-VIEW-019…027, BR-VIEW-001, BR-VIEW-002)
// =============================================================================================

/// A node as `(id, depth, progress as (closed, total))`.
type TreeRow = (u32, u8, Option<(u32, u32)>);

fn tree_rows(nodes: &[planner_business_contracts::dto::WorkItemTreeNode]) -> Vec<TreeRow> {
    nodes
        .iter()
        .map(|n| {
            (
                n.id.get(),
                n.depth,
                n.progress.map(|pr| (pr.closed, pr.total)),
            )
        })
        .collect()
}

impl Proj {
    async fn tree(&self) -> planner_business_contracts::dto::WorkItemTree {
        self.w
            .views()
            .work_item_tree(&self.viewer_c(), self.name)
            .await
            .expect("work item tree")
    }

    async fn child(&self, kind: &str, title: &str, parent: u32) -> u32 {
        self.wi_with(kind, title, |i| i.parent = Some(parent)).await
    }
}

#[tokio::test]
async fn fr_view_021_023_025_epic_subtree_counts_hidden_closed_tasks() {
    let p = Proj::new().await;
    let epic = p.wi("epic", "Epic").await;
    let feature = p.child("feature", "Feature", epic).await;
    let story = p.child("userstory", "Story", feature).await;
    let t4 = p.child("task", "T4", story).await;
    let t5 = p.child("task", "T5", story).await;
    let t6 = p.child("task", "T6", story).await;
    p.close(t4).await;
    let tree = p.tree().await;
    assert_eq!(
        tree_rows(&tree.roots),
        vec![
            (epic, 0, Some((1, 3))),
            (feature, 1, Some((1, 3))),
            (story, 2, Some((1, 3))),
            (t5, 3, None),
            (t6, 3, None),
        ],
        "FR-VIEW-021: closed #4 hidden but counted; BR-VIEW-002: no progress on a Task"
    );
    assert_eq!(tree.no_parent, Vec::new(), "FR-VIEW-022: no group");
    let first = &tree.roots[0];
    assert_eq!(
        (first.kind, first.title.as_str()),
        (planner_domain::enums::WorkItemKind::Epic, "Epic")
    );
}

#[tokio::test]
async fn fr_view_025_defect_and_spike_progress() {
    let p = Proj::new().await;
    let defect = p.wi("defect", "Defect").await;
    let t11 = p.child("task", "T11", defect).await;
    let t12 = p.child("task", "T12", defect).await;
    p.close(t12).await;
    let spike = p.wi("spike", "Spike").await;
    let tree = p.tree().await;
    assert_eq!(
        tree_rows(&tree.roots),
        vec![(defect, 0, Some((1, 2))), (t11, 1, None), (spike, 0, None)]
    );
}

#[tokio::test]
async fn fr_view_022_root_order_epics_then_defects_refactorings_spikes_by_id() {
    let p = Proj::new().await;
    let spike = p.wi("spike", "Spike").await;
    let defect = p.wi("defect", "Defect").await;
    let epic_a = p.wi("epic", "Epic A").await;
    let refactoring = p.wi("refactoring", "Refactoring").await;
    let epic_b = p.wi("epic", "Epic B").await;
    let defect_b = p.wi("defect", "Defect B").await;
    let ids: Vec<u32> = p.tree().await.roots.iter().map(|n| n.id.get()).collect();
    assert_eq!(
        ids,
        vec![epic_a, epic_b, spike, defect, refactoring, defect_b]
    );
}

#[tokio::test]
async fn fr_view_022_no_parent_group_after_the_roots() {
    let p = Proj::new().await;
    let feature = p.wi("feature", "Feature").await;
    let story = p.child("userstory", "Story", feature).await;
    let lone_story = p.wi("userstory", "Lone story").await;
    let lone_task = p.wi("task", "Lone task").await;
    let epic = p.wi("epic", "Epic").await;
    let tree = p.tree().await;
    assert_eq!(tree_rows(&tree.roots), vec![(epic, 0, None)]);
    assert_eq!(
        tree_rows(&tree.no_parent),
        vec![
            (feature, 0, None),
            (story, 1, None),
            (lone_story, 0, None),
            (lone_task, 0, None),
        ]
    );
}

#[tokio::test]
async fn fr_view_025_026_story_with_only_closed_tasks_has_no_child_node() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    let t41 = p.child("task", "T41", story).await;
    let t42 = p.child("task", "T42", story).await;
    p.close(t41).await;
    p.close(t42).await;
    let tree = p.tree().await;
    assert_eq!(tree_rows(&tree.no_parent), vec![(story, 0, Some((2, 2)))]);
}

#[tokio::test]
async fn fr_view_021_closed_and_issue_items_are_never_nodes() {
    let p = Proj::new().await;
    let epic = p.wi("epic", "Closed epic").await;
    let feature = p.child("feature", "Closed feature", epic).await;
    p.close(feature).await;
    p.close(epic).await;
    let story = p.wi("userstory", "Story").await;
    let task = p.child("task", "Task", story).await;
    let issue = p.wi("issue", "Issue").await;
    p.block(issue, task).await;
    let tree = p.tree().await;
    assert_eq!(tree.roots, Vec::new());
    assert_eq!(
        tree_rows(&tree.no_parent),
        vec![(story, 0, Some((0, 1))), (task, 1, None)]
    );
}

#[tokio::test]
async fn fr_view_023_025_child_below_parent_by_id_and_tasks_under_closed_stories() {
    let p = Proj::new().await;
    // A child whose id is lower than its parent's.
    let story_low = p.wi("userstory", "Low story").await;
    let epic = p.wi("epic", "Epic").await;
    let feature = p.child("feature", "Feature", epic).await;
    p.w.work_items_unit()
        .update_work_item(
            &p.member_c(),
            p.name,
            story_low,
            &WorkItemPatch {
                parent: Some(Some(feature)),
                ..Default::default()
            },
        )
        .await
        .expect("reparent");
    // A closed User Story whose Tasks are closed still counts for its open ancestors.
    let story_closed = p.child("userstory", "Closed story", feature).await;
    let done = p.child("task", "Done", story_closed).await;
    p.close(done).await;
    p.close(story_closed).await;
    let open_task = p.child("task", "Open", story_low).await;
    let story_high = p.child("userstory", "High story", feature).await;
    let tree = p.tree().await;
    assert_eq!(
        tree_rows(&tree.roots),
        vec![
            (epic, 0, Some((1, 2))),
            (feature, 1, Some((1, 2))),
            (story_low, 2, Some((0, 1))),
            (open_task, 3, None),
            (story_high, 2, None),
        ]
    );
    assert_eq!(tree.no_parent, Vec::new());
}

#[tokio::test]
async fn fr_view_027_empty_tree_and_fr_view_020_access() {
    let p = Proj::new().await;
    let empty = p.tree().await;
    assert_eq!((empty.roots.len(), empty.no_parent.len()), (0, 0));
    let epic = p.wi("epic", "Closed epic").await;
    p.close(epic).await;
    p.wi("issue", "Issue").await;
    let tree = p.tree().await;
    assert_eq!(
        (tree.roots.len(), tree.no_parent.len()),
        (0, 0),
        "FR-VIEW-027: only an Issue and a closed Epic"
    );
    let spike = p.wi("spike", "Spike").await;
    for caller in [p.member_c(), p.owner_c(), p.admin_c()] {
        let tree =
            p.w.views()
                .work_item_tree(&caller, p.name)
                .await
                .expect("served");
        assert_eq!(tree_rows(&tree.roots), vec![(spike, 0, None)]);
    }
    assert_code(
        p.w.views().work_item_tree(&p.outsider_c(), p.name).await,
        Code::NotFound,
    );
}

// =============================================================================================
// Audit (audit.md; FR-AUD-010…012)
// =============================================================================================

#[tokio::test]
async fn fr_aud_010_project_log_both_orders_with_actor() {
    let p = Proj::new().await;
    let a = p.wi("task", "A").await;
    let b = p.wi("task", "B").await;
    let unit = p.w.audit();
    let asc = unit
        .project_audit(&p.viewer_c(), p.name, &PageInput::default())
        .await
        .expect("asc");
    let ids: Vec<_> = asc.items.iter().map(|v| v.entry.entityid()).collect();
    assert_eq!(ids, vec![a, b]);
    assert_eq!(asc.items[0].user.id, p.member);
    assert_eq!(asc.items[0].user.display.as_deref(), Some("member"));
    let desc = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &PageInput {
                order: Some("desc".into()),
                ..Default::default()
            },
        )
        .await
        .expect("desc");
    let ids: Vec<_> = desc.items.iter().map(|v| v.entry.entityid()).collect();
    assert_eq!(ids, vec![b, a]);
    // Paging with a cursor.
    let first = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &PageInput {
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("page 1");
    assert_eq!(first.items.len(), 1);
    let next = first.next.expect("next").get();
    let second = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &PageInput {
                after: Some(next),
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("page 2");
    assert_eq!(second.items[0].entry.entityid(), b);
    // A read token reads the project log (FR-AUD-012).
    let token = p.token_c(p.viewer).await;
    unit.project_audit(&token, p.name, &PageInput::default())
        .await
        .expect("token reads");
    assert_code(
        unit.project_audit(&p.outsider_c(), p.name, &PageInput::default())
            .await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_aud_011_012_central_log_admin_session_only() {
    let p = Proj::new().await;
    p.w.access()
        .grant_admin(&p.admin_c(), p.member.get())
        .await
        .expect("grant");
    let unit = p.w.audit();
    let page = unit
        .platform_audit(&p.admin_c(), &PageInput::default())
        .await
        .expect("admin");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].user.id, p.admin);
    assert_code(
        unit.platform_audit(&p.owner_c(), &PageInput::default())
            .await,
        Code::Forbidden,
    );
    let token = p.token_c(p.admin).await;
    assert_code(
        unit.platform_audit(&token, &PageInput::default()).await,
        Code::Forbidden,
    );
    // A cursor beyond the central id range (MEDIUMINT UNSIGNED) is out of range (W3).
    assert_field(
        unit.platform_audit(
            &p.admin_c(),
            &PageInput {
                after: Some(16_777_216),
                ..Default::default()
            },
        )
        .await,
        "after",
        FieldCode::OutOfRange,
    );
}

// =============================================================================================
// Maintenance (architecture.md Startup sequence, Periodic tasks; operations.md Migration log)
// =============================================================================================

fn catalogue_of(n: u16) -> CatalogueDescription {
    CatalogueDescription {
        expected_version: n,
        migrations: (1..=n)
            .map(|number| MigrationDescription {
                number,
                name: "m",
                app_version: "0.1.0",
                steps: 2,
                checksum: MigrationChecksum([u8::try_from(number).expect("small"); 32]),
            })
            .collect(),
    }
}

fn messages(capture: &Capture) -> Vec<String> {
    capture
        .events()
        .iter()
        .filter_map(|e| {
            let m = e.text.split("message=").nth(1)?;
            Some(m.split_whitespace().next().unwrap_or_default().to_owned() + " " + &e.text)
        })
        .collect()
}

/// Seeds a project row in `state` without a database (an interrupted sequence).
async fn stray_project(w: &World, name: &str, state: ProjectState) {
    let pname = ProjectName::new(name).expect("name");
    let id = w
        .projects
        .create(None, &CentralScope, &NewProject::new(pname.clone()))
        .await
        .expect("create");
    w.provisioner
        .create(&pname, w.clock.now())
        .await
        .expect("provision");
    if state == ProjectState::Deleting {
        let mut p = w.get_project(id).await;
        p.activate().expect("activate");
        p.start_deletion().expect("deleting");
        planner_data::capabilities::IUpdateRepository::update(&w.projects, None, &CentralScope, &p)
            .await
            .expect("update");
    }
}

use planner_data::provisioner::IProjectProvisioner as _;

#[tokio::test]
async fn startup_step_order_guard_central_recovery_projects_check_close_then_periodic() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(2));
    let (capture, _guard) = capture();
    // Central database empty: bootstrap then migration 1. Two active projects, one behind.
    let m = w.maintenance(Duration::from_hours(48));
    // The central schema must exist before projects can be read: run the central part by
    // seeding the projects after a first bootstrap through the fake.
    w.data
        .set_schema_state(&SchemaTarget::Central, SchemaState::Empty);
    let alpha = w.project("alpha").await;
    let beta = w.project("beta").await;
    let behind = SchemaState::Versioned(VersionedSchema {
        version: 1,
        step: 0,
        applieddt: at(T0),
        history: Vec::new(),
    });
    w.data.set_schema_state(
        &SchemaTarget::Project(ProjectName::new("beta").expect("name")),
        behind,
    );
    stray_project(&w, "gamma", ProjectState::Provisioning).await;
    stray_project(&w, "delta", ProjectState::Deleting).await;
    assert!(!m.readiness().await.expect("readiness"));
    m.startup().await.expect("startup");
    assert!(m.readiness().await.expect("readiness"));
    assert!(
        w.migrator.is_closed(),
        "step 6 closes the migration connection"
    );

    let order: Vec<String> = messages(&capture)
        .into_iter()
        .filter_map(|m| {
            let name = m.split(' ').next()?.to_owned();
            let db = m
                .split("database=")
                .nth(1)
                .map(|s| s.split_whitespace().next().unwrap_or_default().to_owned());
            match name.as_str() {
                "migration_plan" | "migration_applied" => Some(format!("{name}:{}", db?)),
                "recovering" | "project" | "schema_check_complete" | "session" | "photo" => {
                    Some(name)
                }
                _ => None,
            }
        })
        .collect();
    assert_eq!(
        order,
        vec![
            "migration_plan:planner",
            "migration_applied:planner",
            "recovering",
            "project",
            "recovering",
            "project",
            "migration_plan:planner_alpha",
            "migration_plan:planner_beta",
            "migration_applied:planner_beta",
            "schema_check_complete",
            "session",
            "photo",
        ]
    );
    // Recovery removed the stray projects and their databases, without audit entries.
    let mut names = Vec::new();
    for id in 1..=4 {
        if let Some(p) = w
            .projects
            .get(
                None,
                &CentralScope,
                &planner_domain::ids::ProjectId::new(id),
            )
            .await
            .expect("get")
        {
            names.push(p.name().as_str().to_owned());
        }
    }
    assert_eq!(names, vec!["alpha", "beta"]);
    assert_eq!(
        w.migrator
            .catalogue(planner_data::migrator::CatalogueKind::Project)
            .expected_version,
        2
    );
    assert_empty(&w.central_log().await);
    let _ = (alpha, beta);
}

#[tokio::test]
async fn startup_refused_when_the_instance_lock_is_held_elsewhere() {
    let w = World::new();
    w.guard.set_held_elsewhere(true);
    let m = w.maintenance(Duration::from_hours(48));
    assert_code(m.startup().await, Code::Internal);
    // The first failure stops: no migration ran.
    assert_eq!(
        w.migrator
            .inspect(&SchemaTarget::Central)
            .await
            .expect("inspect"),
        SchemaState::Empty
    );
    assert!(!m.readiness().await.expect("readiness"));
}

#[tokio::test]
async fn d22_first_failure_stops_and_summary_truncated_to_65535_bytes_on_a_utf8_boundary() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    stray_project(&w, "gamma", ProjectState::Provisioning).await;
    let (capture, _guard) = capture();
    // "step 0; " is 8 bytes; 40,000 two-byte characters put byte 65,535 inside a character.
    let message = "é".repeat(40_000);
    w.migrator.fail_next_step(MigrationStepError {
        database: SchemaTarget::Central,
        migration: 1,
        step: 0,
        step_kind: None,
        statement: "CREATE TABLE t (x INT)".into(),
        db_error_code: None,
        sqlstate: None,
        message: message.clone(),
    });
    let m = w.maintenance(Duration::from_hours(48));
    assert_code(m.startup().await, Code::Internal);
    let SchemaState::Versioned(schema) = w
        .migrator
        .inspect(&SchemaTarget::Central)
        .await
        .expect("inspect")
    else {
        panic!("central is versioned after the bootstrap");
    };
    let row = schema
        .history
        .iter()
        .find(|r| r.version == 1)
        .expect("history row");
    let last_error = row.last_error.as_deref().expect("recorded");
    assert!(last_error.len() <= 65_535);
    assert_eq!(
        last_error.len(),
        65_534,
        "floored to the character boundary"
    );
    assert!(format!("step 0; {message}").starts_with(last_error));
    // The recovery (step 4) did not run.
    assert_eq!(
        w.projects
            .get(None, &CentralScope, &planner_domain::ids::ProjectId::new(1))
            .await
            .expect("get")
            .map(|p| p.state()),
        Some(ProjectState::Provisioning)
    );
    // `migration_failed` omits the absent step kind and its transaction field.
    let failed = capture
        .events()
        .into_iter()
        .find(|e| e.text.contains("message=migration_failed"))
        .expect("migration_failed");
    assert!(!failed.text.contains("step_kind="), "{}", failed.text);
    assert!(!failed.text.contains("transaction="), "{}", failed.text);
    assert!(failed.text.contains("statement=CREATE TABLE t (x INT)"));
}

#[tokio::test]
async fn operations_migration_failed_names_the_step_kind_when_known() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    let (capture, _guard) = capture();
    w.migrator.fail_next_step(MigrationStepError {
        database: SchemaTarget::Central,
        migration: 1,
        step: 1,
        step_kind: Some(StepKind::Ddl),
        statement: "ALTER".into(),
        db_error_code: Some(1050),
        sqlstate: Some("42S01".into()),
        message: "exists".into(),
    });
    assert_code(
        w.maintenance(Duration::from_hours(48)).startup().await,
        Code::Internal,
    );
    let failed = capture
        .events()
        .into_iter()
        .find(|e| e.text.contains("message=migration_failed"))
        .expect("migration_failed");
    assert!(failed.text.contains("step_kind="), "{}", failed.text);
    assert!(failed.text.contains("transaction="), "{}", failed.text);
}

#[tokio::test]
async fn se2_session_purge_limits() {
    let w = World::new();
    let user = w.user("u", false).await;
    let now = at(T0);
    let mk = |n: u8, created: &str, seen: &str| {
        Session::restore(
            SessionIdHash::new([n; 32]),
            user,
            [0; 32],
            at(created),
            at(seen),
        )
    };
    for s in [
        // idle: last seen exactly 8 h ago (limit reached) and 8 h 1 s ago
        mk(1, "2026-06-15T00:00:00", "2026-06-15T02:00:00"),
        mk(2, "2026-06-15T00:00:00", "2026-06-15T01:59:59"),
        // within both limits
        mk(3, "2026-06-15T00:00:00", "2026-06-15T09:00:00"),
        // absolute: created 7 d 1 s ago, recently seen
        mk(4, "2026-06-08T09:59:59", "2026-06-15T09:30:00"),
        // created exactly 7 d ago
        mk(5, "2026-06-08T10:00:00", "2026-06-15T09:30:00"),
    ] {
        w.sessions
            .create(None, &CentralScope, &s)
            .await
            .expect("seed");
    }
    assert_eq!(w.clock.now(), now);
    w.maintenance(Duration::from_hours(48))
        .purge_sessions()
        .await
        .expect("purge");
    let mut kept = Vec::new();
    for n in 1..=5_u8 {
        if w.sessions
            .get(None, &CentralScope, &SessionIdHash::new([n; 32]))
            .await
            .expect("get")
            .is_some()
        {
            kept.push(n);
        }
    }
    // Strictly older than the limits is purged; the boundary itself is kept by the purge
    // (authentication refuses it at the limit, se2 tests).
    assert_eq!(kept, vec![1, 3, 5]);
}

#[tokio::test]
async fn architecture_photo_sweep_deletes_only_unreferenced_files_older_than_the_delay() {
    let w = World::new();
    let user = w.user("u", false).await;
    let referenced = PhotoKey::new([1; 16]);
    let mut row = w.get_user(user).await;
    row.photo = Some(referenced);
    planner_data::capabilities::IUpdateRepository::update(&w.users, None, &CentralScope, &row)
        .await
        .expect("update");
    let old = at("2026-06-13T09:59:59"); // 48 h 1 s before T0
    let recent = at("2026-06-13T10:00:01");
    let files = [
        (PhotoFileName::Photo(referenced), old),
        (PhotoFileName::Photo(PhotoKey::new([2; 16])), old),
        (PhotoFileName::Photo(PhotoKey::new([3; 16])), recent),
        (PhotoFileName::Temporary(PhotoKey::new([4; 16])), old),
        (PhotoFileName::Temporary(referenced), old),
    ];
    for (name, modified) in &files {
        w.photos.insert(name, b"x", *modified);
    }
    w.maintenance(Duration::from_hours(48))
        .sweep_photos()
        .await
        .expect("sweep");
    let left: Vec<PhotoFileName> = w
        .photos
        .list()
        .await
        .expect("list")
        .iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(
        left,
        vec![
            PhotoFileName::Photo(referenced),
            PhotoFileName::Photo(PhotoKey::new([3; 16])),
            PhotoFileName::Temporary(referenced),
        ]
    );
}

#[tokio::test]
async fn a10_instance_guard_loss_is_reported() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    let m = w.maintenance(Duration::from_hours(48));
    m.startup().await.expect("startup");
    assert!(w.guard.lose(DataError::Other("connection lost".into())));
    assert_code(m.instance_guard_lost().await, Code::Internal);
}

#[tokio::test]
async fn readiness_reports_a_failing_ping() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    let m = w.maintenance(Duration::from_hours(48));
    m.startup().await.expect("startup");
    w.source.fail_next(DataError::PoolExhausted);
    assert_code(m.readiness().await, Code::PoolExhausted);
}
