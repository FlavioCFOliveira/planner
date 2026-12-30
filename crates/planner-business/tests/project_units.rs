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

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    ActivityInput, ActivityItem, ActivityShow, AuditListView, BoardBase, BoardListView, BoardPatch,
    BoardReadInput, BulkEditFields, BulkEditInput, BulkEditParents, CardColumnView, CardMoveInput,
    CardPageInput, CardPlace, CardPlacesView, ColumnOrderInput, ColumnPatch, ColumnPlaceInput,
    CommentPatch, CreationOptions, EmptyPlanningList, FilterField, FilterInput, FilterOp,
    GanttFilterInput, KindCounts, LinkRole, ListOrder, MemberListView, MemberPatch, NewBoardInput,
    NewColumnInput, NewCommentInput, NewMemberInput, NewReleaseInput, NewSprintInput, NewTagInput,
    NewWorkItemInput, OpenIssues, OverviewSprint, PageInput, PlanningItem, PlanningItems,
    PlanningListInput, PlanningTarget, Progress, ProjectOverview, ReleaseInput, ReleaseListView,
    ReleasePatch, SprintListView, SprintPatch, SprintTime, TagListView, TagPatch, UnassignedWork,
    UserInput, WorkItemCandidates, WorkItemListInput, WorkItemPatch, WorkItemTotals,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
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
use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, ISchemaMigrator as _, MigrationChecksum, MigrationDescription,
    MigrationStepError, SchemaState, SchemaTarget, StepKind, StepUndone, VersionedSchema,
};
use planner_data::page::{Order, PageRequest};
use planner_data::photo_store::{IPhotoStore as _, PhotoFileName};
use planner_data::repositories::BoardCardFilter;
use planner_domain::entities::{AuditChange, NewAuditEntry, NewProject, NewUser, Session, Tag};
use planner_domain::enums::{
    AuditAction, BoardColumnKind, PlatformAuditEntity, ProjectAuditEntity, ProjectState,
    ReleaseState, Role, SprintState, TagType, WorkItemKind,
};
use planner_domain::ids::{BoardColumnId, ReleaseId, SprintId, UserId};
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::{DeviceId, IdpSubject, Name200, PhotoKey, ProjectName, SessionIdHash};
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
                    tags: tags.iter().map(ToString::to_string).collect(),
                },
            )
            .await
            .expect("create board")
    }

    async fn apply(&self, wi: u32, tag: u16) {
        self.w
            .work_items_unit()
            .apply_tag(&self.member_c(), self.name, wi, &tag.to_string())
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
                    filter: FilterInput::default(),
                    limit: Some("200".to_owned()),
                    offset: None,
                },
            )
            .await
            .expect("column cards")
            .page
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
                },
                &PageRequest {
                    offset: 0,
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
    let task = p
        .wi_with("task", "Child", |i| i.parent = Some(story.to_string()))
        .await;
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
            title: Some(Some("Story 2".into())),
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
            title: Some(Some("Story 2".into())),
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

/// FR-WI-016, FR-CLS-001, FR-PLT-010 (refusal content, 2026-12-08): the refusal carries the
/// data its requirement names (web-api.md Errors: `child_kind`, `allowed_parent_kinds`,
/// `open_children`, `blocking_issues`).
#[tokio::test]
async fn fr_wi_016_fr_cls_001_refusals_carry_the_data_they_name() {
    use planner_business_contracts::error::ErrorExtension;
    use planner_domain::enums::WorkItemKind;
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let epic = p.wi("epic", "Epic").await;
    let task = p.wi("task", "Task").await;
    let defect = p.wi("defect", "Defect").await;
    let parent_of = |id: u32| WorkItemPatch {
        parent: Some(Some(id.to_string())),
        ..Default::default()
    };
    let e = assert_code(
        wi.update_work_item(&p.member_c(), p.name, task, &parent_of(epic))
            .await,
        Code::WiParentNotAllowed,
    );
    assert_eq!(e.requirement(), Some("FR-WI-016"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::ParentNotAllowed {
            child_kind: Some(WorkItemKind::Task),
            allowed_parent_kinds: vec![
                WorkItemKind::UserStory,
                WorkItemKind::Defect,
                WorkItemKind::Refactoring,
                WorkItemKind::Spike,
            ],
        })
    );
    // BR-WI-016: a Defect allows no parent: the array is present and empty.
    let e = assert_code(
        wi.update_work_item(&p.member_c(), p.name, defect, &parent_of(epic))
            .await,
        Code::WiParentNotAllowed,
    );
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::ParentNotAllowed {
            child_kind: Some(WorkItemKind::Defect),
            allowed_parent_kinds: Vec::new(),
        })
    );

    // BR-CLS-001: open Tasks named, the closed one not.
    let story = p.wi("userstory", "Story").await;
    let first = p
        .wi_with("task", "T1", |i| i.parent = Some(story.to_string()))
        .await;
    let second = p
        .wi_with("task", "T2", |i| i.parent = Some(story.to_string()))
        .await;
    let closed = p
        .wi_with("task", "T3", |i| i.parent = Some(story.to_string()))
        .await;
    p.close(closed).await;
    let e = assert_code(
        wi.close_work_item(&p.member_c(), p.name, story).await,
        Code::ClsOpenChildren,
    );
    assert_eq!(e.requirement(), Some("BR-CLS-001"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::OpenChildren(vec![first, second]))
    );

    // BR-CLS-002: the open blocking Issues named, ascending, the closed one not.
    let blocked = p.wi("task", "Blocked").await;
    let issue_a = p.wi("issue", "A").await;
    let issue_b = p.wi("issue", "B").await;
    let issue_c = p.wi("issue", "C").await;
    p.block(issue_b, blocked).await;
    p.block(issue_a, blocked).await;
    p.block(issue_c, blocked).await;
    p.close(issue_c).await;
    let e = assert_code(
        wi.close_work_item(&p.member_c(), p.name, blocked).await,
        Code::ClsBlockedByOpenIssue,
    );
    assert_eq!(e.requirement(), Some("BR-CLS-002"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::BlockingIssues(vec![issue_a, issue_b]))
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
                kind: Some(Some("defect".into())),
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
                parent: Some(Some(epic.to_string())),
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
            parent: Some("999".to_owned()),
            ..wi_input("task")
        },
        NewWorkItemInput {
            sprint: Some("9".to_owned()),
            ..wi_input("task")
        },
        NewWorkItemInput {
            release: Some("9".to_owned()),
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
                sprint: Some(sprint.to_string()),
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
                release: Some(release.to_string()),
                ..wi_input("issue")
            },
        )
        .await,
        Code::RelKindNotAllowed,
        "FR-REL-007",
    );
    let done = p
        .wi_with("task", "Done", |i| i.sprint = Some(sprint.to_string()))
        .await;
    let shipped = p
        .wi_with("task", "Shipped", |i| i.release = Some(release.to_string()))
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
                sprint: Some(Some(sprint.to_string())),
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
                release: Some(Some(release.to_string())),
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
                sprint: Some(sprint.to_string()),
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

/// FR-SPR-011 before FR-SPR-020, FR-REL-007 before FR-REL-015: the creation, the edit, the bulk
/// edit and the bulk assignment name the kind of a Work Item that never joins, sent to a closed
/// Sprint or a released Release. In a creation the kind keeps its place after the parent when
/// the Sprint is not frozen.
#[tokio::test]
async fn fr_spr_011_fr_rel_007_every_operation_refuses_the_kind_before_the_freeze() {
    use planner_business_contracts::dto::{BulkAssignmentInput, BulkEditInput};
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let (sprints, releases) = (p.w.sprints_unit(), p.w.releases_unit());
    let closed = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let planned = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    let shipped = p.release("R1", None).await;
    let caller = p.member_c();
    sprints
        .activate_sprint(&caller, p.name, closed)
        .await
        .expect("activate");
    sprints
        .close_sprint(&caller, p.name, closed)
        .await
        .expect("close");
    let on = ReleaseInput {
        releaseddt: Some("2026-06-15".into()),
    };
    releases
        .release_release(&caller, p.name, shipped, &on)
        .await
        .expect("release");

    for (kind, sprint, release, code) in [
        ("epic", Some(closed), None, Code::SprKindNotAllowed),
        ("feature", Some(closed), None, Code::SprKindNotAllowed),
        ("issue", None, Some(shipped), Code::RelKindNotAllowed),
    ] {
        let id = p.wi(kind, "never joins").await;
        let input = NewWorkItemInput {
            sprint: sprint.map(|id| id.to_string()),
            release: release.map(|id| id.to_string()),
            ..wi_input(kind)
        };
        assert_code(wi.create_work_item(&caller, p.name, &input).await, code);
        let patch = WorkItemPatch {
            sprint: sprint.map(Some).map(|id| id.map(|id| id.to_string())),
            release: release.map(Some).map(|id| id.map(|id| id.to_string())),
            ..WorkItemPatch::default()
        };
        assert_code(wi.update_work_item(&caller, p.name, id, &patch).await, code);
        let bulk = BulkEditInput {
            wiids: vec![id.to_string()],
            sprint: sprint.map(Some).map(|id| id.map(|id| id.to_string())),
            release: release.map(Some).map(|id| id.map(|id| id.to_string())),
            ..BulkEditInput::default()
        };
        let edited = wi
            .bulk_update_work_items(&caller, p.name, &bulk)
            .await
            .expect("bulk edit");
        let refused: Vec<Code> = edited.refused.iter().map(|r| r.error.code()).collect();
        assert_eq!(refused, [code], "{kind}: bulk edit");
        let wiids = BulkAssignmentInput {
            wiids: Some(vec![id.to_string()]),
        };
        let assigned = if sprint.is_some() {
            sprints.assign(&caller, p.name, closed, &wiids).await
        } else {
            releases.assign(&caller, p.name, shipped, &wiids).await
        };
        let assigned = assigned.expect("bulk assignment");
        let refused: Vec<Code> = assigned.refused.iter().map(|r| r.error.code()).collect();
        assert_eq!(refused, [code], "{kind}: bulk assignment");
    }

    let parent = p.wi("epic", "closed").await;
    p.close(parent).await;
    for (sprint, code) in [
        (planned, Code::ClsParentClosed),
        (closed, Code::SprKindNotAllowed),
    ] {
        let input = NewWorkItemInput {
            parent: Some(parent.to_string()),
            sprint: Some(sprint.to_string()),
            ..wi_input("feature")
        };
        assert_code(wi.create_work_item(&caller, p.name, &input).await, code);
    }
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
    // FR-ACC-024 (W18): each refusal names the role, or none, and the least role.
    assert_role_refusal(
        wi.create_work_item(&p.viewer_c(), p.name, &wi_input("task"))
            .await,
        Some(Role::Viewer),
        Role::Member,
    );
    // A token has its user's role (FR-AUTH-008): a viewer's token cannot write.
    let read = p.token_c(p.viewer).await;
    assert_role_refusal(
        wi.create_work_item(&read, p.name, &wi_input("task")).await,
        Some(Role::Viewer),
        Role::Member,
    );
    assert_role_refusal(
        wi.create_work_item(&p.outsider_c(), p.name, &wi_input("task"))
            .await,
        None,
        Role::Member,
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

/// The drawer's read names the parent, the Sprint and the Release, counts the open Issues that
/// block the Work Item and the closed ones among its children, and carries its detail.
#[tokio::test]
async fn fr_kbn_073_074_work_item_panel_with_every_value() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let sprint = p.sprint("S2", "2026-06-01", "2026-06-14").await;
    let release = p.release("R1", None).await;
    let tag = p.tag("area", None).await;
    let feature = p.wi("feature", "Checkout").await;
    let story = p
        .wi_with("userstory", "Pay by card", |i| {
            i.parent = Some(feature.to_string());
            i.sprint = Some(sprint.to_string());
            i.release = Some(release.to_string());
            i.assignee = Some(UserInput::from(p.member.get()));
            i.tags = vec![u32::from(tag).to_string()];
        })
        .await;
    let mut tasks = Vec::new();
    for title in ["T1", "T2", "T3"] {
        tasks.push(
            p.wi_with("task", title, |i| i.parent = Some(story.to_string()))
                .await,
        );
    }
    p.close(tasks[0]).await;
    let mut issues = Vec::new();
    for title in ["I1", "I2", "I3"] {
        let issue = p.wi("issue", title).await;
        p.block(issue, story).await;
        issues.push(issue);
    }
    p.close(issues[2]).await;

    let panel = wi
        .work_item_panel(&p.member_c(), p.name, story)
        .await
        .expect("panel");
    let parent = panel.parent.as_ref().expect("parent");
    assert_eq!(
        (parent.id.get(), parent.title.as_str()),
        (feature, "Checkout")
    );
    let shown = panel.sprint.as_ref().expect("sprint");
    assert_eq!((shown.id.get(), shown.name.as_str()), (sprint, "S2"));
    let shown = panel.release.as_ref().expect("release");
    assert_eq!((shown.id.get(), shown.name.as_str()), (release, "R1"));
    assert_eq!(panel.open_blockers, 2, "the closed Issue does not count");
    assert_eq!(
        panel.children,
        Some(Progress {
            closed: 1,
            total: 3,
            percent: 33
        })
    );
    assert!(panel.assignee_assignable);
    assert_eq!(
        panel.detail.assignee.as_ref().map(|user| user.id),
        Some(p.member)
    );
    assert_eq!(panel.detail.tags.len(), 1);
    // The detail is the one of the item page, with the closed blocker still linked.
    assert_eq!(panel.detail.blocked_by.len(), 3);
    assert_eq!(
        panel.detail,
        wi.get_work_item(&p.member_c(), p.name, story)
            .await
            .expect("detail")
    );
}

/// A Work Item that refers to nothing has no parent, Sprint, Release, blocker or progress, even
/// when others in the project do.
#[tokio::test]
async fn fr_kbn_074_work_item_panel_without_values() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    p.wi_with("task", "Child", |i| i.parent = Some(story.to_string()))
        .await;
    let issue = p.wi("issue", "Issue").await;
    p.block(issue, story).await;
    let task = p.wi("task", "Alone").await;
    let panel =
        p.w.work_items_unit()
            .work_item_panel(&p.member_c(), p.name, task)
            .await
            .expect("panel");
    assert_eq!(panel.detail.item.id.get(), task);
    assert_eq!(panel.parent, None);
    assert_eq!(panel.sprint, None);
    assert_eq!(panel.release, None);
    assert_eq!(panel.open_blockers, 0);
    assert_eq!(panel.children, None);
    assert_eq!(panel.detail.assignee, None);
    assert!(!panel.assignee_assignable);
    assert_empty(&panel.detail.tags);
}

/// A viewer reads the panel, with no write flag; a user without a role is refused; an id that
/// names no Work Item is `NOT_FOUND`.
#[tokio::test]
async fn fr_kbn_073_work_item_panel_rights_and_unknown_item() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let issue = p.wi("issue", "Issue").await;
    let panel = wi
        .work_item_panel(&p.viewer_c(), p.name, issue)
        .await
        .expect("viewer");
    assert!(!panel.detail.can_close && !panel.detail.can_reopen && !panel.detail.can_block);
    assert_role_refusal(
        wi.work_item_panel(&p.outsider_c(), p.name, issue).await,
        None,
        Role::Viewer,
    );
    // 16 777 216 is beyond the id range of `work_items`.
    for unknown in [999, 16_777_216] {
        assert_code(
            wi.work_item_panel(&p.member_c(), p.name, unknown).await,
            Code::NotFound,
        );
    }
}

/// The input of the list under `filter`, `limit` rows from `offset`.
/// FR-WI-030, FR-WI-033, FR-WI-034: an assignee who became a `viewer`, lost the role or was
/// deactivated stays the assignee and may no longer be assigned.
#[tokio::test]
async fn fr_wi_034_the_panel_says_whether_the_assignee_may_still_be_assigned() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let access = p.w.access();
    let (viewer, former, gone) = (
        p.w.user("Viewer", false).await,
        p.w.user("Former", false).await,
        p.w.user("Gone", false).await,
    );
    let mut items = Vec::new();
    for user in [viewer, former, gone] {
        p.w.role(p.id, user, Role::Member).await;
        items.push(
            p.wi_with("task", "T", |i| {
                i.assignee = Some(UserInput::from(user.get()));
            })
            .await,
        );
    }
    let assignable = async |id| {
        let panel = wi
            .work_item_panel(&p.viewer_c(), p.name, id)
            .await
            .expect("panel");
        assert!(panel.detail.assignee.is_some());
        panel.assignee_assignable
    };
    for id in &items {
        assert!(assignable(*id).await);
    }
    access
        .update_member(
            &p.owner_c(),
            p.name,
            &UserInput::from(viewer.get()),
            &planner_business_contracts::dto::MemberPatch {
                role: Some(Some("viewer".to_owned())),
            },
        )
        .await
        .expect("viewer");
    access
        .remove_member(&p.owner_c(), p.name, &UserInput::from(former.get()))
        .await
        .expect("removed");
    p.w.deactivate(gone).await;
    for id in &items {
        assert!(!assignable(*id).await, "#{id}");
    }
}

/// FR-VIEW-076, FR-VIEW-077, BR-WI-014, FR-CLS-002: which Work Items admit children, who may add
/// one, and which may block others.
#[tokio::test]
async fn fr_view_076_077_what_the_page_of_each_kind_admits() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    for kind in WorkItemKind::ALL {
        let id = p.wi(kind.as_str(), "W").await;
        let page = async |caller| {
            let page = wi.work_item_page(&caller, p.name, id).await.expect("page");
            (page.admits_children, page.can_add_child, page.may_block)
        };
        let admits = !matches!(kind, WorkItemKind::Task | WorkItemKind::Issue);
        let issue = kind == WorkItemKind::Issue;
        assert_eq!(
            page(p.member_c()).await,
            (admits, admits, issue),
            "{kind:?}"
        );
        assert_eq!(page(p.viewer_c()).await, (admits, false, issue), "{kind:?}");
        p.close(id).await;
        assert_eq!(page(p.member_c()).await, (admits, false, issue), "{kind:?}");
    }
}

/// FR-VIEW-063, FR-VIEW-076: the create dialog offers every kind, or those the parent admits, which
/// the creation then accepts; a parent that admits none, or does not exist, is refused, and so is a
/// caller who may not create.
#[tokio::test]
async fn fr_view_063_076_the_options_of_the_create_dialog() {
    let p = Proj::new().await;
    let (views, wi) = (p.w.views(), p.w.work_items_unit());
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let release = p.release("R1", None).await;
    let options = views
        .creation_options(&p.member_c(), p.name, None)
        .await
        .expect("options");
    let assignable = views
        .assignee_options(&p.member_c(), p.name)
        .await
        .expect("members")
        .members;
    let all = views
        .filter_options(&p.member_c(), p.name)
        .await
        .expect("every Sprint and Release");
    assert_eq!(
        (all.sprints[0].id.get(), all.releases[0].id.get()),
        (sprint, release)
    );
    assert_eq!(
        options,
        CreationOptions {
            project: ProjectName::new(p.name).expect("name"),
            parent: None,
            kinds: WorkItemKind::ALL.to_vec(),
            sprints: all.sprints,
            releases: all.releases,
            assignees: assignable,
        }
    );
    for kind in WorkItemKind::ALL {
        let parent = p.wi(kind.as_str(), "Parent").await;
        let result = views
            .creation_options(&p.member_c(), p.name, Some(&parent.to_string()))
            .await;
        if matches!(kind, WorkItemKind::Task | WorkItemKind::Issue) {
            // FR-WI-016: no child is chosen yet, so the refusal names the kinds that admit one.
            let error = assert_code(result, Code::WiParentNotAllowed);
            assert_eq!(error.requirement(), Some("FR-WI-016"));
            assert_eq!(
                error.extension(),
                Some(
                    &planner_business_contracts::error::ErrorExtension::ParentNotAllowed {
                        child_kind: None,
                        allowed_parent_kinds: vec![
                            WorkItemKind::Epic,
                            WorkItemKind::Feature,
                            WorkItemKind::UserStory,
                            WorkItemKind::Defect,
                            WorkItemKind::Refactoring,
                            WorkItemKind::Spike,
                        ],
                    }
                )
            );
            continue;
        }
        let offered = result.expect("options");
        assert_eq!(
            offered.parent.map(planner_domain::ids::WorkItemId::get),
            Some(parent)
        );
        for child in WorkItemKind::ALL {
            let input = NewWorkItemInput {
                parent: Some(parent.to_string()),
                ..wi_input(child.as_str())
            };
            let created = wi.create_work_item(&p.member_c(), p.name, &input).await;
            assert_eq!(
                created.is_ok(),
                offered.kinds.contains(&child),
                "{child:?} under {kind:?}"
            );
        }
    }
    for unknown in [999, 16_777_216] {
        assert_code(
            views
                .creation_options(&p.member_c(), p.name, Some(&unknown.to_string()))
                .await,
            Code::NotFound,
        );
    }
    // FR-PLT-036: a parent that is no number, before the permission check.
    let error = assert_code(
        views
            .creation_options(&p.viewer_c(), p.name, Some("x"))
            .await,
        Code::ValidationFailed,
    );
    assert_eq!(error.errors()[0].field, "parent");
    assert_role_refusal(
        views.creation_options(&p.viewer_c(), p.name, None).await,
        Some(Role::Viewer),
        Role::Member,
    );
}

/// The literals of `kinds`, as an application passes them.
fn literals(kinds: &[WorkItemKind]) -> Vec<String> {
    kinds.iter().map(|k| k.as_str().to_owned()).collect()
}

/// FR-VIEW-096, FR-SPR-011, FR-REL-007, BR-WI-014: for every set of one or two kinds, a field is
/// admitted exactly when the bulk edit accepts it on a Work Item of each kind.
#[tokio::test]
async fn fr_view_096_a_field_is_admitted_when_the_bulk_edit_accepts_it() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let caller = p.member_c();
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let release = p.release("R1", None).await;
    let mut items = Vec::new();
    let mut parents = Vec::new();
    for kind in WorkItemKind::ALL {
        items.push(p.wi(kind.as_str(), "Item").await);
        parents.push(p.wi(kind.as_str(), "Parent").await);
    }
    for (i, a) in WorkItemKind::ALL.into_iter().enumerate() {
        for (j, b) in WorkItemKind::ALL.into_iter().enumerate().skip(i) {
            let mut wiids = vec![items[i], items[j]];
            wiids.dedup();
            let accepted = async |input: BulkEditInput| {
                let input = BulkEditInput {
                    wiids: wiids.iter().map(ToString::to_string).collect(),
                    ..input
                };
                wi.bulk_update_work_items(&caller, p.name, &input)
                    .await
                    .expect("bulk edit")
                    .refused
                    .is_empty()
            };
            let fields = wi
                .bulk_edit_fields(&caller, p.name, &literals(&[a, b]))
                .await
                .expect("fields");
            let input = BulkEditInput {
                sprint: Some(Some(sprint.to_string())),
                ..BulkEditInput::default()
            };
            assert_eq!(fields.sprint, accepted(input).await, "{a:?} {b:?}");
            let input = BulkEditInput {
                release: Some(Some(release.to_string())),
                ..BulkEditInput::default()
            };
            assert_eq!(fields.release, accepted(input).await, "{a:?} {b:?}");
            let mut allowed = Vec::new();
            for (kind, parent) in WorkItemKind::ALL.into_iter().zip(&parents) {
                let input = BulkEditInput {
                    parent: Some(Some(parent.to_string())),
                    ..BulkEditInput::default()
                };
                if accepted(input).await {
                    allowed.push(kind);
                }
            }
            let expected = match &fields.parent {
                BulkEditParents::Kinds(kinds) => kinds.clone(),
                BulkEditParents::Never | BulkEditParents::NoneInCommon => Vec::new(),
            };
            assert_eq!(allowed, expected, "{a:?} {b:?}");
        }
    }
    // Why there is no parent: a kind that never has one, or no kind in common.
    let why = async |kinds: &[WorkItemKind]| {
        wi.bulk_edit_fields(&caller, p.name, &literals(kinds))
            .await
            .expect("fields")
    };
    assert_eq!(
        why(&[WorkItemKind::Epic, WorkItemKind::Issue]).await,
        BulkEditFields {
            sprint: false,
            release: false,
            parent: BulkEditParents::Never
        }
    );
    assert_eq!(
        why(&[WorkItemKind::Feature, WorkItemKind::UserStory])
            .await
            .parent,
        BulkEditParents::NoneInCommon
    );
}

/// The ids found, and whether more match; `None` without a text.
fn found(result: Result<Option<WorkItemCandidates>, BusinessError>) -> Option<(Vec<u32>, bool)> {
    result.expect("candidates").map(|found| {
        (
            found.items.iter().map(|item| item.id.get()).collect(),
            found.more,
        )
    })
}

/// FR-VIEW-095, FR-VIEW-041: the parents found are open and of a kind allowed for every kind given,
/// by title or `#<id>`; the first 20.
#[tokio::test]
async fn fr_view_095_the_candidates_for_a_parent() {
    use WorkItemKind::{Epic, Feature, Task, UserStory};

    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let story = p.wi("userstory", "Pay by card").await;
    let defect = p.wi("defect", "Pay twice").await;
    let closed = p.wi("userstory", "Pay later").await;
    p.close(closed).await;
    let feature = p.wi("feature", "Pay").await;
    p.wi("task", "Pay the invoice").await;
    let search = async |kinds: &[WorkItemKind], q: &str| {
        found(
            wi.parent_candidates(&p.member_c(), p.name, &literals(kinds), q)
                .await,
        )
    };
    let some = |ids: &[u32]| Some((ids.to_vec(), false));
    assert_eq!(search(&[Task, Task], " PAY ").await, some(&[story, defect]));
    assert_eq!(search(&[UserStory], "pay").await, some(&[feature]));
    assert_eq!(
        search(&[Task], &format!("#{defect}")).await,
        some(&[defect])
    );
    for q in [
        format!("#{closed}"),
        "#99999999999".to_owned(),
        "none".to_owned(),
    ] {
        assert_eq!(search(&[Task], &q).await, some(&[]), "{q}");
    }
    for kinds in [vec![Epic], vec![Feature, UserStory]] {
        assert_eq!(search(&kinds, "pay").await, some(&[]), "{kinds:?}");
    }
    for q in ["", "  "] {
        assert_eq!(search(&[Task], q).await, None);
    }
    for _ in 0..18 {
        p.wi("spike", "Pay").await;
    }
    let (ids, more) = search(&[Task], "pay").await.expect("a text");
    assert_eq!((ids.len(), more), (20, false), "exactly 20 is whole");
    p.wi("spike", "Pay").await;
    let (ids, more) = search(&[Task], "pay").await.expect("a text");
    assert_eq!((ids.len(), more), (20, true));
}

/// FR-VIEW-096: the kinds are judged by the business layer: none, or a text that is no kind, is
/// refused; both reads have the level of the bulk edit.
#[tokio::test]
async fn fr_view_096_the_refusals_of_the_kinds() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let member = p.member_c();
    let text = |list: &[&str]| -> Vec<String> { list.iter().map(|k| (*k).to_owned()).collect() };
    for (kinds, code) in [
        (text(&[]), FieldCode::Required),
        (text(&["task", ""]), FieldCode::Required),
        (text(&["Task"]), FieldCode::Malformed),
    ] {
        assert_field(
            wi.bulk_edit_fields(&member, p.name, &kinds).await,
            "kind",
            code,
        );
        assert_field(
            wi.parent_candidates(&member, p.name, &kinds, "a").await,
            "kind",
            code,
        );
    }
    let task = text(&["task"]);
    assert_role_refusal(
        wi.bulk_edit_fields(&p.viewer_c(), p.name, &task).await,
        Some(Role::Viewer),
        Role::Member,
    );
    assert_role_refusal(
        wi.parent_candidates(&p.viewer_c(), p.name, &task, "a")
            .await,
        Some(Role::Viewer),
        Role::Member,
    );
}

/// FR-VIEW-078, FR-WI-009: what a new blocking link may name in each direction: neither the Work
/// Item itself nor one already linked in that direction, and only Issues for what blocks it.
#[tokio::test]
async fn fr_view_078_the_candidates_for_a_blocking_link() {
    use LinkRole::{BlockedBy, Blocks};

    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let (own, other, linked) = (
        p.wi("issue", "Server").await,
        p.wi("issue", "Server down").await,
        p.wi("issue", "Server slow").await,
    );
    let task = p.wi("task", "Move the server").await;
    p.block(linked, own).await;
    let search = async |id, role, q: &str| {
        found(wi.link_candidates(&p.member_c(), p.name, id, role, q).await)
    };
    let some = |ids: &[u32]| Some((ids.to_vec(), false));
    assert_eq!(search(own, BlockedBy, " server").await, some(&[other]));
    // The link in the other direction does not leave it out: the write refuses the cycle.
    assert_eq!(
        search(own, Blocks, "server").await,
        some(&[other, linked, task])
    );
    p.block(own, task).await;
    assert_eq!(search(own, Blocks, "server").await, some(&[other, linked]));
    assert_eq!(
        search(task, BlockedBy, "server").await,
        some(&[other, linked])
    );
    assert_eq!(
        search(task, BlockedBy, &format!("#{other}")).await,
        some(&[other])
    );
    for q in [format!("#{own}"), format!("#{task}")] {
        assert_eq!(search(task, BlockedBy, &q).await, some(&[]), "{q}");
    }
    assert_eq!(search(own, BlockedBy, " ").await, None);
    // The Work Items left out never hide the others, however many they are.
    for _ in 0..25 {
        let issue = p.wi("issue", "Server").await;
        p.block(issue, own).await;
    }
    let last = p.wi("issue", "Server").await;
    assert_eq!(search(own, BlockedBy, "server").await, some(&[other, last]));
    assert_code(
        wi.link_candidates(&p.member_c(), p.name, task, Blocks, "server")
            .await,
        Code::WiBlockerNotIssue,
    );
    assert_code(
        wi.link_candidates(&p.member_c(), p.name, 999, BlockedBy, "server")
            .await,
        Code::NotFound,
    );
    assert_role_refusal(
        wi.link_candidates(&p.viewer_c(), p.name, own, BlockedBy, "server")
            .await,
        Some(Role::Viewer),
        Role::Member,
    );
}

/// TOQ-050, FR-WI-026, FR-AUD-017: a start edited by a control that shows whole seconds keeps its
/// milliseconds when it was left as shown, with no entry in the audit log.
#[tokio::test]
async fn toq_050_a_start_left_as_shown_keeps_its_milliseconds() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let stored = "2026-06-07T09:00:00.250Z";
    let id = p
        .wi_with("task", "T", |i| i.starteddt = Some(stored.to_owned()))
        .await;
    let edit = async |given: Option<&str>, base: Option<&str>| {
        let patch = WorkItemPatch {
            starteddt: given.map(|text| Some(text.to_owned())),
            starteddt_stored: base.map(str::to_owned),
            ..WorkItemPatch::default()
        };
        wi.update_work_item(&p.member_c(), p.name, id, &patch)
            .await
            .map(|detail| {
                detail
                    .item
                    .starteddt
                    .map(planner_domain::time::UtcDateTimeMs::format)
            })
    };
    let since = p.log().await.len();
    for given in ["2026-06-07T09:00:00", " 2026-06-07T09:00:00Z "] {
        assert_eq!(
            edit(Some(given), Some(stored)).await.expect("edit"),
            Some(stored.to_owned()),
            "{given}"
        );
    }
    assert_eq!(
        edit(None, Some(stored)).await.expect("no start given"),
        Some(stored.to_owned())
    );
    assert_eq!(p.log().await.len(), since, "nothing changed");
    for (given, base, want) in [
        (
            "2026-06-07T09:00:01",
            Some(stored),
            Some("2026-06-07T09:00:01.000Z"),
        ),
        (
            "2026-06-07T09:00:00.100",
            Some(stored),
            Some("2026-06-07T09:00:00.100Z"),
        ),
        (
            "2026-06-07T09:00:00",
            Some(""),
            Some("2026-06-07T09:00:00.000Z"),
        ),
        (
            "2026-06-07T09:00:00",
            None,
            Some("2026-06-07T09:00:00.000Z"),
        ),
        ("", Some(stored), None),
    ] {
        assert_eq!(
            edit(Some(given), base).await.expect("edit").as_deref(),
            want,
            "{given} from {base:?}"
        );
    }
    for base in ["junk", "2026-06-07T09:00:00Z", "2026-06-07T09:00:00.25Z"] {
        assert_field(
            edit(Some("2026-06-07T09:00:00"), Some(base)).await,
            "starteddt_stored",
            FieldCode::Malformed,
        );
    }
}

fn rows_input(filter: &[(&str, &str)], limit: &str, offset: &str) -> WorkItemListInput {
    WorkItemListInput {
        filter: FilterInput {
            pairs: filter
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        },
        page: PageInput {
            limit: Some(limit.to_owned()),
            offset: Some(offset.to_owned()),
            page: None,
            order: None,
        },
    }
}

/// The ids, `total`, `open` and `closed` of the rows of `input`, read by the viewer.
async fn rows_of(p: &Proj, input: &WorkItemListInput) -> (Vec<u32>, u32, u32, u32) {
    let view =
        p.w.work_items_unit()
            .list_work_item_rows(&p.viewer_c(), p.name, input)
            .await
            .expect("rows");
    let ids = view.page.items.iter().map(|r| r.item.id.get()).collect();
    (ids, view.page.total, view.open, view.closed)
}

/// FR-VIEW-052, FR-VIEW-055, FR-VIEW-062: the total of the state selector, and why a page has no
/// row: a project without Work Items, also under the open ones alone; every one closed; or no match.
#[tokio::test]
async fn fr_view_062_why_the_list_is_empty() {
    use planner_business_contracts::dto::EmptyList::{Filter, Open, Project};
    let p = Proj::new().await;
    let read = async |filter: &[(&str, &str)]| {
        let view =
            p.w.work_items_unit()
                .list_work_item_rows(&p.viewer_c(), p.name, &rows_input(filter, "50", "0"))
                .await
                .expect("rows");
        (view.all, view.empty)
    };
    let (open, closed) = (("state", "open"), ("state", "closed"));
    assert_eq!(read(&[]).await, (0, Some(Project)));
    assert_eq!(read(&[open]).await, (0, Some(Project)));
    assert_eq!(read(&[closed]).await, (0, Some(Filter)));
    assert_eq!(read(&[open, ("search", "x")]).await, (0, Some(Filter)));
    assert_eq!(read(&[open, ("kind", "task")]).await, (0, Some(Filter)));
    let task = p.wi("task", "Task").await;
    assert_eq!(read(&[]).await, (1, None));
    assert_eq!(read(&[closed]).await, (1, Some(Filter)));
    p.close(task).await;
    assert_eq!(read(&[]).await, (1, None));
    assert_eq!(read(&[open]).await, (1, Some(Open)));
    assert_eq!(read(&[open, ("search", "task")]).await, (1, Some(Filter)));
    assert_eq!(read(&[("search", "nothing")]).await, (0, Some(Filter)));
}

/// A row carries the assignee and whether they have a photo, every tag, the Sprint by name,
/// `overdue` and the open blockers only; the row read alone is the row of the list.
#[tokio::test]
async fn fr_view_049_work_item_row_contents() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let mut owner = p.w.get_user(p.owner).await;
    owner.photo = Some(PhotoKey::new([1; 16]));
    planner_data::capabilities::IUpdateRepository::update(&p.w.users, None, &CentralScope, &owner)
        .await
        .expect("photo");
    let sprint = p.sprint("S2", "2026-06-01", "2026-06-14").await;
    let area = p.tag("area", Some("ui")).await;
    let label = p.tag("label", None).await;
    // The clock is at 2026-06-15: a planned end the day before is overdue.
    let full = p
        .wi_with("task", "Full", |i| {
            i.sprint = Some(sprint.to_string());
            i.assignee = Some(UserInput::from(p.owner.get()));
            i.planend = Some("2026-06-14".to_owned());
            i.tags = vec![u32::from(area).to_string(), u32::from(label).to_string()];
        })
        .await;
    let closed = p
        .wi_with("task", "Closed", |i| {
            i.assignee = Some(UserInput::from(p.member.get()));
            i.planend = Some("2026-06-14".to_owned());
        })
        .await;
    p.close(closed).await;
    let today = p
        .wi_with("task", "Today", |i| {
            i.planend = Some("2026-06-15".to_owned());
        })
        .await;
    let mut issues = Vec::new();
    for title in ["I1", "I2", "I3"] {
        let issue = p.wi("issue", title).await;
        p.block(issue, full).await;
        issues.push(issue);
    }
    p.close(issues[2]).await;

    let view = wi
        .list_work_item_rows(&p.viewer_c(), p.name, &WorkItemListInput::default())
        .await
        .expect("rows");
    let row = |id: u32| {
        view.page
            .items
            .iter()
            .find(|r| r.item.id.get() == id)
            .expect("row")
    };
    let shown = row(full);
    assert_eq!(shown.item.title.as_str(), "Full");
    assert_eq!(shown.assignee.as_ref().map(|u| u.id), Some(p.owner));
    assert!(shown.assignee_has_photo);
    let mut tags: Vec<u16> = shown.tags.iter().map(|t| t.id.get()).collect();
    tags.sort_unstable();
    assert_eq!(tags, [area, label]);
    let named = shown.sprint.as_ref().expect("sprint");
    assert_eq!((named.id.get(), named.name.as_str()), (sprint, "S2"));
    assert!(shown.overdue, "the day after planend, open");
    assert_eq!(shown.open_blockers, 2, "the closed Issue does not count");

    let shown = row(closed);
    assert_eq!(shown.assignee.as_ref().map(|u| u.id), Some(p.member));
    assert!(!shown.assignee_has_photo, "an assignee without a photo");
    assert!(!shown.overdue, "closed");

    let shown = row(today);
    assert_eq!(shown.assignee, None);
    assert!(!shown.assignee_has_photo);
    assert_empty(&shown.tags);
    assert_eq!(shown.sprint, None);
    assert!(!shown.overdue, "planend today");
    assert_eq!(shown.open_blockers, 0);

    for listed in &view.page.items {
        let alone = wi
            .work_item_row(&p.viewer_c(), p.name, listed.item.id.get())
            .await
            .expect("row");
        assert_eq!(&alone, listed);
    }
}

/// `open` and `closed` are those of the filter without its `state` token, whatever state is
/// applied; the page and the filter as applied keep the token.
#[tokio::test]
async fn fr_view_049_state_counts_ignore_the_state_token() {
    let p = Proj::new().await;
    let mut tasks = Vec::new();
    for title in ["T1", "T2", "T3"] {
        tasks.push(p.wi("task", title).await);
    }
    let spike = p.wi("spike", "S").await;
    let epic = p.wi("epic", "E").await;
    p.close(tasks[0]).await;
    p.close(spike).await;

    // No token: 3 open, 2 closed.
    assert_eq!(
        rows_of(&p, &rows_input(&[], "50", "0")).await,
        (vec![tasks[0], tasks[1], tasks[2], spike, epic], 5, 3, 2)
    );
    assert_eq!(
        rows_of(&p, &rows_input(&[("state", "open")], "50", "0")).await,
        (vec![tasks[1], tasks[2], epic], 3, 3, 2)
    );
    assert_eq!(
        rows_of(&p, &rows_input(&[("state", "closed")], "50", "0")).await,
        (vec![tasks[0], spike], 2, 3, 2)
    );
    // With another token, the counts are under that token.
    assert_eq!(
        rows_of(&p, &rows_input(&[("kind", "task")], "50", "0")).await,
        (tasks.clone(), 3, 2, 1)
    );
    for (state, ids) in [
        ("open", vec![tasks[1], tasks[2]]),
        ("closed", vec![tasks[0]]),
    ] {
        let total = u32::try_from(ids.len()).expect("total");
        assert_eq!(
            rows_of(
                &p,
                &rows_input(&[("kind", "task"), ("state", state)], "50", "0")
            )
            .await,
            (ids, total, 2, 1),
            "{state}"
        );
    }
    // A state with no Work Item: an empty page, the other state still counted.
    assert_eq!(
        rows_of(
            &p,
            &rows_input(&[("kind", "epic"), ("state", "closed")], "50", "0")
        )
        .await,
        (Vec::new(), 0, 1, 0)
    );
    let view =
        p.w.work_items_unit()
            .list_work_item_rows(
                &p.viewer_c(),
                p.name,
                &rows_input(&[("kind", "task"), ("state", "open")], "50", "0"),
            )
            .await
            .expect("rows");
    let fields: Vec<&str> = view
        .filter
        .tokens
        .iter()
        .map(|t| t.field.as_str())
        .collect();
    assert_eq!(fields, ["kind", "state"]);
}

/// The page is that of the list, in its order; a page beyond the end is empty and keeps its
/// total and the counts (FR-PLT-033).
#[tokio::test]
async fn fr_view_049_rows_pages_order_and_beyond_the_end() {
    let p = Proj::new().await;
    let mut ids = Vec::new();
    for title in ["T1", "T2", "T3"] {
        ids.push(p.wi("task", title).await);
    }
    p.close(ids[2]).await;
    assert_eq!(
        rows_of(&p, &rows_input(&[], "2", "2")).await,
        (vec![ids[2]], 3, 2, 1)
    );
    assert_eq!(
        rows_of(&p, &rows_input(&[], "2", "4")).await,
        (Vec::new(), 3, 2, 1)
    );
    assert_eq!(
        rows_of(&p, &rows_input(&[("state", "open")], "2", "4")).await,
        (Vec::new(), 2, 2, 1)
    );
    let mut newest = rows_input(&[], "2", "0");
    newest.page.order = Some("desc".to_owned());
    assert_eq!(rows_of(&p, &newest).await, (vec![ids[2], ids[1]], 3, 2, 1));
}

/// The refusals are those of the list and of the item: a user without a role, before the
/// filter is looked at; an invalid page or filter; an id that names no Work Item.
#[tokio::test]
async fn fr_view_049_rows_refusals() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let task = p.wi("task", "T").await;
    assert_role_refusal(
        wi.list_work_item_rows(
            &p.outsider_c(),
            p.name,
            &rows_input(&[("colour", "x")], "50", "0"),
        )
        .await,
        None,
        Role::Viewer,
    );
    assert_role_refusal(
        wi.work_item_row(&p.outsider_c(), p.name, task).await,
        None,
        Role::Viewer,
    );
    for refused in [
        rows_input(&[("colour", "x")], "50", "0"),
        rows_input(&[("state", "done")], "50", "0"),
        rows_input(&[], "0", "0"),
    ] {
        let rows = wi
            .list_work_item_rows(&p.member_c(), p.name, &refused)
            .await
            .expect_err("refused");
        let list = wi
            .list_work_items(&p.member_c(), p.name, &refused)
            .await
            .expect_err("refused");
        assert_eq!(rows.code(), list.code());
        assert_eq!(rows.errors(), list.errors());
    }
    assert_rule(
        wi.list_work_item_rows(
            &p.member_c(),
            p.name,
            &rows_input(&[("sprint", "99")], "50", "0"),
        )
        .await,
        Code::NotFound,
        "FR-VIEW-045",
    );
    // 16 777 216 is beyond the id range of `work_items`.
    for unknown in [999, 16_777_216] {
        assert_code(
            wi.work_item_row(&p.member_c(), p.name, unknown).await,
            Code::NotFound,
        );
    }
}

// =============================================================================================
// The Sprint list and the Release list
// =============================================================================================

/// A request of the Sprint or the Release list: the pairs of the filter, and a page of 50.
fn planning_input(filter: &[(&str, &str)]) -> PlanningListInput {
    let WorkItemListInput { filter, page } = rows_input(filter, "50", "0");
    PlanningListInput { filter, page }
}

/// The Sprint list, read by the viewer.
async fn sprint_list(p: &Proj, input: &PlanningListInput) -> SprintListView {
    p.w.sprints_unit()
        .list_sprints(&p.viewer_c(), p.name, input)
        .await
        .expect("Sprints")
}

/// The Release list, read by the viewer.
async fn release_list(p: &Proj, input: &PlanningListInput) -> ReleaseListView {
    p.w.releases_unit()
        .list_releases(&p.viewer_c(), p.name, input)
        .await
        .expect("Releases")
}

/// The ids of the page, its total and the counts `planned`, `active`, `closed` and `all`.
fn sprint_figures(view: &SprintListView) -> (Vec<u16>, u32, [u32; 4]) {
    (
        view.page.items.iter().map(|v| v.sprint.id.get()).collect(),
        view.page.total,
        [view.planned, view.active, view.closed, view.all],
    )
}

/// The ids of the page, its total and the counts `unreleased`, `released` and `all`.
fn release_figures(view: &ReleaseListView) -> (Vec<u16>, u32, [u32; 3]) {
    (
        view.page.items.iter().map(|v| v.release.id.get()).collect(),
        view.page.total,
        [view.unreleased, view.released, view.all],
    )
}

/// The closed `Alpha 1`, the active `Alpha 2`, the planned `Beta 1`, `Versão 1` and `50%_done`.
async fn five_sprints(p: &Proj) -> [u16; 5] {
    let mut ids = [0; 5];
    for (id, name) in ids
        .iter_mut()
        .zip(["Alpha 1", "Alpha 2", "Beta 1", "Versão 1", "50%_done"])
    {
        *id = p.sprint(name, "2026-06-01", "2026-06-14").await;
    }
    let (unit, caller) = (p.w.sprints_unit(), p.member_c());
    for (id, close) in [(ids[0], true), (ids[1], false)] {
        unit.activate_sprint(&caller, p.name, id)
            .await
            .expect("activate");
        if close {
            unit.close_sprint(&caller, p.name, id).await.expect("close");
        }
    }
    ids
}

/// The released `1.0.0`, and the unreleased `1.1.0`, `2.0.0` and `Versão`.
async fn four_releases(p: &Proj) -> [u16; 4] {
    let mut ids = [0; 4];
    for (id, name) in ids.iter_mut().zip(["1.0.0", "1.1.0", "2.0.0", "Versão"]) {
        *id = p.release(name, None).await;
    }
    let on = ReleaseInput {
        releaseddt: Some("2026-06-15".into()),
    };
    p.w.releases_unit()
        .release_release(&p.member_c(), p.name, ids[0], &on)
        .await
        .expect("release");
    ids
}

/// BR-SPR-004, FR-SPR-038: the state and the free text, alone and together, the total of the
/// filtered list, and the counts under the filter without its state.
#[tokio::test]
async fn br_spr_004_the_sprint_list_is_filtered_and_counted() {
    let p = Proj::new().await;
    let [alpha1, alpha2, beta, versao, done] = five_sprints(&p).await;
    let by_id = format!("#{beta}");
    let padded = format!(" #000{beta} ");
    let every = vec![alpha1, alpha2, beta, versao, done];
    for (filter, ids, counts) in [
        (&[][..], every.clone(), [3, 1, 1, 5]),
        (
            &[("state", "planned")],
            vec![beta, versao, done],
            [3, 1, 1, 5],
        ),
        (&[("state", "active")], vec![alpha2], [3, 1, 1, 5]),
        (&[("state", "closed")], vec![alpha1], [3, 1, 1, 5]),
        // The same value given twice counts once, as in the Work Item list.
        (
            &[("state", "active"), ("state", "active")],
            vec![alpha2],
            [3, 1, 1, 5],
        ),
        (&[("search", " ALPHA ")], vec![alpha1, alpha2], [0, 1, 1, 2]),
        (
            &[("search", "alpha"), ("state", "active")],
            vec![alpha2],
            [0, 1, 1, 2],
        ),
        (
            &[("state", "planned"), ("search", "alpha")],
            vec![],
            [0, 1, 1, 2],
        ),
        (&[("search", "vERSÃO")], vec![versao], [1, 0, 0, 1]),
        (&[("search", "versao")], vec![], [0, 0, 0, 0]),
        (&[("search", "%")], vec![done], [1, 0, 0, 1]),
        (&[("search", "_")], vec![done], [1, 0, 0, 1]),
        (&[("search", by_id.as_str())], vec![beta], [1, 0, 0, 1]),
        (&[("search", padded.as_str())], vec![beta], [1, 0, 0, 1]),
        (&[("search", "#99")], vec![], [0, 0, 0, 0]),
        // Beyond the id range, and beyond 64 bits.
        (&[("search", "#65536")], vec![], [0, 0, 0, 0]),
        (
            &[("search", "#99999999999999999999999")],
            vec![],
            [0, 0, 0, 0],
        ),
        // Not only digits: text.
        (&[("search", "#1a")], vec![], [0, 0, 0, 0]),
        (&[("search", " \t ")], every.clone(), [3, 1, 1, 5]),
        (&[("search", "")], every.clone(), [3, 1, 1, 5]),
    ] {
        let view = sprint_list(&p, &planning_input(filter)).await;
        let total = u32::try_from(ids.len()).expect("small");
        assert_eq!(sprint_figures(&view), (ids, total, counts), "{filter:?}");
        assert_eq!(
            view.empty,
            (total == 0).then_some(EmptyPlanningList::Filter),
            "{filter:?}"
        );
    }
    let applied = sprint_list(
        &p,
        &planning_input(&[("search", " ALPHA "), ("state", "closed")]),
    )
    .await;
    assert_eq!(applied.state, Some(SprintState::Closed));
    assert_eq!(applied.search.as_deref(), Some("ALPHA"));
    let none = sprint_list(&p, &planning_input(&[("search", "  ")])).await;
    assert_eq!((none.state, none.search), (None, None));
}

/// BR-REL-003, FR-REL-031: as the Sprint list, the state being derived from `releaseddt`.
#[tokio::test]
async fn br_rel_003_the_release_list_is_filtered_and_counted() {
    let p = Proj::new().await;
    let [one, one_one, two, versao] = four_releases(&p).await;
    let by_id = format!("#{two}");
    for (filter, ids, counts) in [
        (&[][..], vec![one, one_one, two, versao], [3, 1, 4]),
        (
            &[("state", "unreleased")],
            vec![one_one, two, versao],
            [3, 1, 4],
        ),
        (&[("state", "released")], vec![one], [3, 1, 4]),
        (&[("search", "1.")], vec![one, one_one], [1, 1, 2]),
        (
            &[("search", "1."), ("state", "unreleased")],
            vec![one_one],
            [1, 1, 2],
        ),
        (&[("search", "VERSÃO")], vec![versao], [1, 0, 1]),
        (&[("search", "versao")], vec![], [0, 0, 0]),
        (&[("search", by_id.as_str())], vec![two], [1, 0, 1]),
        (&[("search", "#65536")], vec![], [0, 0, 0]),
        (
            &[("search", " ")],
            vec![one, one_one, two, versao],
            [3, 1, 4],
        ),
    ] {
        let view = release_list(&p, &planning_input(filter)).await;
        let total = u32::try_from(ids.len()).expect("small");
        assert_eq!(release_figures(&view), (ids, total, counts), "{filter:?}");
        assert_eq!(
            view.empty,
            (total == 0).then_some(EmptyPlanningList::Filter),
            "{filter:?}"
        );
    }
    let applied = release_list(
        &p,
        &planning_input(&[("state", "released"), ("search", " 1. ")]),
    )
    .await;
    assert_eq!(applied.state, Some(ReleaseState::Released));
    assert_eq!(applied.search.as_deref(), Some("1."));
}

/// FR-SPR-038, FR-REL-031: the pages of the filtered list in both orders; a page beyond the end is
/// empty and keeps its total and the counts.
#[tokio::test]
async fn fr_spr_038_the_pages_of_a_filtered_list() {
    let p = Proj::new().await;
    let [_, _, beta, versao, done] = five_sprints(&p).await;
    let [_, one_one, two, last] = four_releases(&p).await;
    for (order, offset, sprints, releases) in [
        (None, "0", vec![beta, versao], vec![one_one, two]),
        (Some("asc"), "2", vec![done], vec![last]),
        (Some("desc"), "0", vec![done, versao], vec![last, two]),
        (Some("desc"), "2", vec![beta], vec![one_one]),
        (Some("asc"), "4", vec![], vec![]),
    ] {
        let asked = |state: &str| {
            let mut input = planning_input(&[("state", state)]);
            input.page.limit = Some("2".to_owned());
            input.page.offset = Some(offset.to_owned());
            input.page.order = order.map(str::to_owned);
            input
        };
        let empty = sprints.is_empty().then_some(EmptyPlanningList::Filter);
        let view = sprint_list(&p, &asked("planned")).await;
        assert_eq!(sprint_figures(&view), (sprints, 3, [3, 1, 1, 5]));
        assert_eq!(view.empty, empty);
        assert_eq!(view.page.limit, 2);
        assert_eq!(view.page.order.map(ListOrder::as_param), order);
        let view = release_list(&p, &asked("unreleased")).await;
        assert_eq!(release_figures(&view), (releases, 3, [3, 1, 4]));
        assert_eq!(view.empty, empty);
    }
}

/// Why a list is empty: the project has none and no filter is given, or anything else.
#[tokio::test]
async fn fr_spr_038_why_a_planning_list_is_empty() {
    use planner_business_contracts::dto::EmptyPlanningList::{Filter, Project};
    let p = Proj::new().await;
    for (filter, empty) in [
        (&[][..], Project),
        (&[("search", "  ")], Project),
        (&[("search", "x")], Filter),
    ] {
        let input = planning_input(filter);
        assert_eq!(sprint_list(&p, &input).await.empty, Some(empty));
        assert_eq!(release_list(&p, &input).await.empty, Some(empty));
    }
    let planned = sprint_list(&p, &planning_input(&[("state", "planned")])).await;
    assert_eq!(planned.empty, Some(Filter));
    let unreleased = release_list(&p, &planning_input(&[("state", "unreleased")])).await;
    assert_eq!(unreleased.empty, Some(Filter));

    p.sprint("S", "2026-06-01", "2026-06-14").await;
    p.release("R", None).await;
    let mut input = planning_input(&[]);
    assert_eq!(sprint_list(&p, &input).await.empty, None);
    assert_eq!(release_list(&p, &input).await.empty, None);
    // Beyond the end of a list that has items.
    input.page.offset = Some("50".to_owned());
    assert_eq!(sprint_list(&p, &input).await.empty, Some(Filter));
    assert_eq!(release_list(&p, &input).await.empty, Some(Filter));
}

/// FR-SPR-039, FR-REL-031: a wrong, an empty or a second state, a second free text, another field
/// and another operator are refused, each entry naming its key; the detail of a wrong state gives
/// the values accepted.
#[tokio::test]
async fn fr_spr_039_the_refusals_of_the_planning_filter() {
    let p = Proj::new().await;
    let (sprints, releases) = (p.w.sprints_unit(), p.w.releases_unit());
    let caller = p.viewer_c();
    // The refusals of a request to both lists, as the field, the code and the value of each entry.
    let refused = async |filter: &[(&str, &str)]| {
        let input = planning_input(filter);
        let errors = [
            (
                sprints
                    .list_sprints(&caller, p.name, &input)
                    .await
                    .expect_err("refused"),
                "FR-SPR-039",
            ),
            (
                releases
                    .list_releases(&caller, p.name, &input)
                    .await
                    .expect_err("refused"),
                "FR-REL-031",
            ),
        ];
        errors.map(|(error, requirement)| {
            assert_eq!(error.code(), Code::ValidationFailed, "{filter:?}");
            let entries: Vec<_> = error
                .errors()
                .iter()
                .map(|e| {
                    assert_eq!(e.requirement, requirement, "{filter:?}");
                    (e.field.to_string(), e.code, e.value.clone())
                })
                .collect();
            (entries, error.detail().to_owned())
        })
    };
    let entry = |field: &str, code: FieldCode, value: Option<&str>| {
        (field.to_owned(), code, value.map(str::to_owned))
    };
    let malformed = |value| entry("state", FieldCode::Malformed, Some(value));

    // No list has these; ` active ` is not trimmed.
    for state in ["Active", "Released", "open", "", " active ", "None"] {
        let [(sprint, of_sprint), (release, of_release)] = refused(&[("state", state)]).await;
        assert_eq!(sprint, [malformed(state)]);
        assert_eq!(release, [malformed(state)]);
        assert!(of_sprint.contains("planned, active, closed"), "{of_sprint}");
        assert!(of_release.contains("unreleased, released"), "{of_release}");
    }
    // The states of one list are not those of the other.
    assert_eq!(
        refused(&[("state", "released"), ("state", "planned")])
            .await
            .map(|(entries, _)| entries),
        [[malformed("released")], [malformed("planned")]]
    );
    for (filter, expected) in [
        (
            &[("search", "a"), ("search", "b")][..],
            vec![entry("search", FieldCode::SingleValue, None)],
        ),
        (
            &[("kind", "task"), ("colour", "x"), ("state", "open")],
            vec![
                entry("kind", FieldCode::UnknownField, None),
                entry("colour", FieldCode::UnknownField, None),
            ],
        ),
        (
            &[("no_assignee", "true")],
            vec![entry("no_assignee", FieldCode::UnknownField, None)],
        ),
        (
            &[("not[state]", "active"), ("or[state]", "closed")],
            vec![
                entry("not[state]", FieldCode::OperatorNotAllowed, None),
                entry("or[state]", FieldCode::OperatorNotAllowed, None),
            ],
        ),
        (
            &[("not[search]", "a")],
            vec![entry("not[search]", FieldCode::UnknownField, None)],
        ),
    ] {
        for (entries, _) in refused(filter).await {
            assert_eq!(entries, expected, "{filter:?}");
        }
    }
    let two =
        |a, b| planning_input(&[("state", a), ("state", b), ("search", "x"), ("search", "y")]);
    let single = |error: BusinessError| -> Vec<(String, FieldCode)> {
        let entries = error.errors().iter();
        entries.map(|e| (e.field.to_string(), e.code)).collect()
    };
    let expected = [
        ("state".to_owned(), FieldCode::SingleValue),
        ("search".to_owned(), FieldCode::SingleValue),
    ];
    let error = sprints
        .list_sprints(&caller, p.name, &two("planned", "closed"))
        .await
        .expect_err("refused");
    assert_eq!(single(error), expected);
    let error = releases
        .list_releases(&caller, p.name, &two("released", "unreleased"))
        .await
        .expect_err("refused");
    assert_eq!(single(error), expected);
}

/// FR-SPR-038, FR-REL-031: whoever may consult the project reads the lists, and only a writer has
/// the flags; the role is judged before the filter, and the page before both.
#[tokio::test]
async fn fr_spr_038_who_reads_the_planning_lists() {
    let p = Proj::new().await;
    p.sprint("S", "2026-06-01", "2026-06-14").await;
    p.release("R", None).await;
    let (sprints, releases) = (p.w.sprints_unit(), p.w.releases_unit());
    let all = planning_input(&[]);
    for (caller, writes) in [
        (p.owner_c(), true),
        (p.member_c(), true),
        (p.viewer_c(), false),
    ] {
        let view = sprints
            .list_sprints(&caller, p.name, &all)
            .await
            .expect("Sprints");
        let item = &view.page.items[0];
        assert_eq!(
            [
                item.can_edit,
                item.can_activate,
                item.can_close,
                item.can_delete
            ],
            [writes, writes, false, writes]
        );
        let view = releases
            .list_releases(&caller, p.name, &all)
            .await
            .expect("Releases");
        let item = &view.page.items[0];
        assert_eq!(
            [item.can_edit, item.can_release, item.can_delete],
            [writes; 3]
        );
    }
    let wrong = planning_input(&[("state", "x")]);
    let outsider = p.outsider_c();
    assert_role_refusal(
        sprints.list_sprints(&outsider, p.name, &wrong).await,
        None,
        Role::Viewer,
    );
    assert_role_refusal(
        releases.list_releases(&outsider, p.name, &wrong).await,
        None,
        Role::Viewer,
    );
    assert_code(
        sprints.list_sprints(&outsider, "nowhere", &all).await,
        Code::NotFound,
    );
    assert_code(
        releases.list_releases(&outsider, "nowhere", &all).await,
        Code::NotFound,
    );
    let mut page = wrong;
    page.page.limit = Some("0".to_owned());
    assert_field(
        sprints.list_sprints(&outsider, p.name, &page).await,
        "limit",
        FieldCode::OutOfRange,
    );
    assert_field(
        releases.list_releases(&outsider, p.name, &page).await,
        "limit",
        FieldCode::OutOfRange,
    );
}

impl Proj {
    /// Gives `user` a photo.
    async fn photo(&self, user: planner_domain::ids::UserId) {
        let mut row = self.w.get_user(user).await;
        row.photo = Some(PhotoKey::new([1; 16]));
        planner_data::capabilities::IUpdateRepository::update(
            &self.w.users,
            None,
            &CentralScope,
            &row,
        )
        .await
        .expect("photo");
    }

    /// A comment of the member on `wi`; its id.
    async fn comment(&self, wi: u32, text: &str) -> u32 {
        self.w
            .comments_unit()
            .create_comment(
                &self.member_c(),
                self.name,
                wi,
                &NewCommentInput {
                    kind: Some("NOTE".into()),
                    text: Some(text.to_owned()),
                },
            )
            .await
            .expect("comment")
            .comment
            .id
            .get()
    }

    async fn patch(&self, wi: u32, patch: WorkItemPatch) {
        self.w
            .work_items_unit()
            .update_work_item(&self.member_c(), self.name, wi, &patch)
            .await
            .expect("update");
    }

    /// The activity of `wi` as the member reads it.
    async fn activity(
        &self,
        wi: u32,
        input: &ActivityInput,
    ) -> planner_business_contracts::dto::WorkItemActivityView {
        self.w
            .work_items_unit()
            .work_item_activity(&self.member_c(), self.name, wi, input)
            .await
            .inspect(|view| assert_eq!(view.all, view.comments + view.changes, "FR-VIEW-081"))
            .expect("activity")
    }
}

fn activity_input(show: ActivityShow, limit: &str, offset: &str, order: &str) -> ActivityInput {
    ActivityInput {
        show,
        page: PageInput {
            limit: Some(limit.to_owned()),
            offset: Some(offset.to_owned()),
            page: None,
            order: Some(order.to_owned()),
        },
    }
}

/// Each item as `c<comment id>`, `create` or the names of the changed fields.
fn labels(view: &planner_business_contracts::dto::WorkItemActivityView) -> Vec<String> {
    view.page
        .items
        .iter()
        .map(|item| match item {
            ActivityItem::Comment(c) => format!("c{}", c.comment.id.get()),
            ActivityItem::Change(c) => c.entry.changes().map_or_else(
                || c.entry.action().as_str().to_owned(),
                |changes| {
                    let fields: Vec<&str> = changes
                        .iter()
                        .map(planner_domain::entities::AuditChange::field)
                        .collect();
                    fields.join("+")
                },
            ),
        })
        .collect()
}

/// The comments and the entries of the Work Item, merged by second, an entry before a comment of
/// the same second; `show` selects, the counts do not change; pages and their end.
#[tokio::test]
async fn fr_cmt_002_fr_aud_010_work_item_activity_order_show_and_pages() {
    let p = Proj::new().await;
    let task = p.wi("task", "Task").await;
    // The same second as the creation: after it.
    let c1 = p.comment(task, "first").await;
    p.w.clock.advance(Duration::from_secs(1));
    let c2 = p.comment(task, "second").await;
    p.w.clock.advance(Duration::from_millis(400));
    p.patch(
        task,
        WorkItemPatch {
            title: Some(Some("Task 2".into())),
            ..Default::default()
        },
    )
    .await;
    // The edit of a comment is not an entry of the Work Item; nor is another item's activity.
    p.w.comments_unit()
        .update_comment(
            &p.member_c(),
            p.name,
            c1,
            &CommentPatch {
                text: Some(Some("edited".into())),
            },
        )
        .await
        .expect("edit");
    let other = p.wi("task", "Other").await;
    p.comment(other, "other").await;

    let (c1, c2) = (format!("c{c1}"), format!("c{c2}"));
    let all = ["create", &c1, "title", &c2];
    let view = p.activity(task, &ActivityInput::default()).await;
    assert_eq!(labels(&view), all, "everything, oldest first by default");
    assert_eq!((view.page.limit, view.page.offset), (100, 0));
    assert_eq!((view.page.total, view.comments, view.changes), (4, 2, 2));
    for (show, expected) in [
        (ActivityShow::All, all.to_vec()),
        (ActivityShow::Comments, vec![c1.as_str(), c2.as_str()]),
        (ActivityShow::History, vec!["create", "title"]),
    ] {
        let total = u32::try_from(expected.len()).expect("total");
        let asc = p
            .activity(task, &activity_input(show, "50", "0", "asc"))
            .await;
        assert_eq!(labels(&asc), expected, "{show:?}");
        // FR-VIEW-082: without an order, each choice is oldest first, from page 1.
        let default = ActivityInput {
            show,
            page: PageInput::default(),
        };
        let default = p.activity(task, &default).await;
        assert_eq!(default.page.items, asc.page.items, "{show:?}");
        assert_eq!((default.page.offset, default.page.order), (0, None));
        let mut desc = p
            .activity(task, &activity_input(show, "50", "0", "desc"))
            .await;
        assert_eq!(desc.names, asc.names, "names do not follow the order");
        desc.page.items.reverse();
        assert_eq!(desc.page.items, asc.page.items, "{show:?}");
        let second = p
            .activity(task, &activity_input(show, "1", "1", "asc"))
            .await;
        assert_eq!(labels(&second), expected[1..2]);
        let beyond = p
            .activity(task, &activity_input(show, "2", "9", "asc"))
            .await;
        assert_empty(&beyond.page.items);
        for view in [&asc, &desc, &second, &beyond] {
            assert_eq!(
                (view.page.total, view.comments, view.changes),
                (total, 2, 2)
            );
        }
        assert_eq!(
            beyond.names,
            planner_business_contracts::dto::ActivityNames::default()
        );
    }
}

/// The names of what the entries of the page refer to, before and after each change, with the
/// photo flags; a tag, Sprint, Release, Work Item or board deleted since is absent, its id still
/// in the entry (FR-AUD-018, FR-AUD-021, FR-IDN-006).
#[tokio::test]
async fn fr_aud_018_work_item_activity_names_what_still_exists() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    p.photo(p.owner).await;
    let (kept_sprint, gone_sprint) = (
        p.sprint("Kept", "2026-06-01", "2026-06-14").await,
        p.sprint("Gone", "2026-07-01", "2026-07-14").await,
    );
    let (kept_release, gone_release) = (p.release("R1", None).await, p.release("R2", None).await);
    let (kept_tag, gone_tag) = (p.tag("area", Some("ui")).await, p.tag("old", None).await);
    let (kept_parent, gone_parent) = (
        p.wi("userstory", "Parent").await,
        p.wi("userstory", "Gone").await,
    );
    let issue = p.wi("issue", "Blocker").await;
    let task = p.wi("task", "Task").await;
    // Exists, but nothing refers to it.
    p.wi("task", "Unrelated").await;
    p.sprint("Unrelated", "2026-08-01", "2026-08-14").await;

    for (sprint, release, parent, assignee) in [
        (gone_sprint, gone_release, gone_parent, p.owner),
        (kept_sprint, kept_release, kept_parent, p.member),
    ] {
        p.patch(
            task,
            WorkItemPatch {
                sprint: Some(Some(sprint.to_string())),
                release: Some(Some(release.to_string())),
                parent: Some(Some(parent.to_string())),
                assignee: Some(Some(UserInput::from(assignee.get()))),
                ..Default::default()
            },
        )
        .await;
    }
    p.apply(task, gone_tag).await;
    p.apply(task, kept_tag).await;
    p.block(issue, task).await;
    // A card moved from the tag column to `open` records the columns (FR-AUD-021).
    let board = p.board("Main", vec![kept_tag]).await;
    let source = col(
        &board,
        BoardColumnKind::Tag(planner_domain::ids::TagId::new(kept_tag)),
    );
    let target = col(&board, BoardColumnKind::Open);
    p.w.boards_unit()
        .move_card(
            &p.member_c(),
            p.name,
            board.id.get(),
            &CardMoveInput {
                wiid: Some(task.to_string()),
                from: Some(source.get().to_string()),
                to: Some(target.get().to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("move");
    p.w.sprints_unit()
        .delete_sprint(&p.member_c(), p.name, gone_sprint)
        .await
        .expect("delete sprint");
    p.w.releases_unit()
        .delete_release(&p.member_c(), p.name, gone_release)
        .await
        .expect("delete release");
    p.w.tags_unit()
        .delete_tag(&p.member_c(), p.name, &gone_tag.to_string())
        .await
        .expect("delete tag");
    wi.delete_work_item(&p.member_c(), p.name, gone_parent)
        .await
        .expect("delete parent");

    let input = activity_input(ActivityShow::History, "50", "0", "asc");
    let view = p.activity(task, &input).await;
    let names = &view.names;
    let users: Vec<_> = names.users.iter().map(|u| u.id).collect();
    assert_eq!(users, [p.owner, p.member], "actors and assignees, once");
    assert_eq!(names.with_photo, [p.owner]);
    let sprints: Vec<_> = names
        .sprints
        .iter()
        .map(|s| (s.id.get(), s.name.as_str()))
        .collect();
    assert_eq!(sprints, [(kept_sprint, "Kept")]);
    let releases: Vec<_> = names
        .releases
        .iter()
        .map(|r| (r.id.get(), r.name.as_str()))
        .collect();
    assert_eq!(releases, [(kept_release, "R1")]);
    let tags: Vec<_> = names.tags.iter().map(|t| t.id.get()).collect();
    assert_eq!(tags, [kept_tag]);
    let items: Vec<_> = names
        .work_items
        .iter()
        .map(|w| (w.id.get(), w.title.as_str()))
        .collect();
    assert_eq!(items, [(kept_parent, "Parent"), (issue, "Blocker")]);
    let boards: Vec<_> = names
        .boards
        .iter()
        .map(|b| (b.id, b.name.as_str()))
        .collect();
    assert_eq!(boards, [(board.id, "Main")]);
    let mut columns: Vec<_> = names
        .columns
        .iter()
        .map(|c| (c.id, c.kind, c.tag.as_ref().map(|t| t.id.get())))
        .collect();
    columns.sort_by_key(|c| c.0);
    let mut expected = vec![
        (
            source,
            BoardColumnKind::Tag(planner_domain::ids::TagId::new(kept_tag)),
            Some(kept_tag),
        ),
        (target, BoardColumnKind::Open, None),
    ];
    expected.sort_by_key(|c| c.0);
    assert_eq!(columns, expected);
    // The entry still names the deleted Sprint by its id.
    let changes: Vec<_> = view
        .page
        .items
        .iter()
        .filter_map(|item| match item {
            ActivityItem::Change(c) => c.entry.changes(),
            ActivityItem::Comment(_) => None,
        })
        .flatten()
        .collect();
    assert!(
        changes.contains(&&planner_domain::entities::AuditChange::values(
            "sprint",
            planner_domain::entities::AuditValue::Id(u32::from(gone_sprint)),
            planner_domain::entities::AuditValue::Id(u32::from(kept_sprint)),
        ))
    );

    // A page of comments names their authors only.
    p.comment(task, "note").await;
    let view = p
        .activity(
            task,
            &activity_input(ActivityShow::Comments, "50", "0", "asc"),
        )
        .await;
    let users: Vec<_> = view.names.users.iter().map(|u| u.id).collect();
    assert_eq!(users, [p.member]);
    assert_empty(&view.names.with_photo);
    assert_empty(&view.names.sprints);
    assert_empty(&view.names.columns);
}

/// A comment of the activity carries the rights of the reader; the refusals are those of the
/// item and of the page.
#[tokio::test]
async fn fr_cmt_010_work_item_activity_rights_and_refusals() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let task = p.wi("task", "Task").await;
    p.comment(task, "note").await;
    let comments = activity_input(ActivityShow::Comments, "50", "0", "asc");
    for (caller, allowed) in [
        (p.member_c(), true),
        (p.owner_c(), true),
        (p.viewer_c(), false),
    ] {
        let view = wi
            .work_item_activity(&caller, p.name, task, &comments)
            .await
            .expect("activity");
        let [ActivityItem::Comment(comment)] = view.page.items.as_slice() else {
            panic!("one comment");
        };
        assert_eq!((comment.can_edit, comment.can_delete), (allowed, allowed));
        assert_eq!(comment.author.id, p.member);
    }
    let input = ActivityInput::default();
    assert_role_refusal(
        wi.work_item_activity(&p.outsider_c(), p.name, task, &input)
            .await,
        None,
        Role::Viewer,
    );
    // 16 777 216 is beyond the id range of `work_items`.
    for unknown in [999, 16_777_216] {
        assert_code(
            wi.work_item_activity(&p.member_c(), p.name, unknown, &input)
                .await,
            Code::NotFound,
        );
    }
    assert_code(
        wi.work_item_activity(
            &p.member_c(),
            p.name,
            task,
            &activity_input(ActivityShow::All, "0", "0", "asc"),
        )
        .await,
        Code::ValidationFailed,
    );
}

/// The page of a Work Item: the drawer's part, the photo and `overdue` of its row, the linked
/// Work Items with title and state, and the first and newest entries of its log.
#[tokio::test]
async fn fr_wi_009_fr_aud_010_work_item_page() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    p.photo(p.owner).await;
    let issue = p
        .wi_with("issue", "Issue", |i| {
            i.assignee = Some(UserInput::from(p.owner.get()));
            i.planend = Some("2026-06-14".to_owned());
        })
        .await;
    let read = async |id| {
        wi.work_item_page(&p.viewer_c(), p.name, id)
            .await
            .expect("page")
    };
    let page = read(issue).await;
    assert!(page.assignee_has_photo);
    assert!(page.overdue, "the day after planend, open");
    assert_empty(&page.blocked_by);
    assert_empty(&page.blocks);
    let created = page.created.clone().expect("created");
    assert_eq!(created.entry.action(), AuditAction::Create);
    assert_eq!(created.user.id, p.member);
    assert_eq!(page.updated, page.created, "nothing changed since");

    let (first, second) = (p.wi("issue", "First").await, p.wi("issue", "Second").await);
    let task = p.wi("task", "Blocked").await;
    p.block(second, issue).await;
    p.block(first, issue).await;
    p.block(issue, task).await;
    p.close(first).await;
    p.w.clock.advance(Duration::from_secs(60));
    wi.update_work_item(
        &p.owner_c(),
        p.name,
        issue,
        &WorkItemPatch {
            planend: Some(Some("2026-06-15".to_owned())),
            assignee: Some(None),
            ..Default::default()
        },
    )
    .await
    .expect("update");
    // A comment does not change the Work Item.
    p.w.clock.advance(Duration::from_secs(60));
    p.comment(issue, "note").await;

    let page = read(issue).await;
    assert_eq!(
        page.panel,
        wi.work_item_panel(&p.viewer_c(), p.name, issue)
            .await
            .expect("panel")
    );
    assert!(!page.assignee_has_photo, "no assignee");
    assert!(!page.overdue, "planend today");
    let shown = |rows: &[planner_business_contracts::dto::WorkItemRowView]| -> Vec<_> {
        rows.iter()
            .map(|r| {
                let closed = r.item.closeddt().is_some();
                (r.item.id.get(), r.item.title.as_str().to_owned(), closed)
            })
            .collect()
    };
    assert_eq!(
        shown(&page.blocked_by),
        [
            (first, "First".to_owned(), true),
            (second, "Second".to_owned(), false)
        ]
    );
    assert_eq!(shown(&page.blocks), [(task, "Blocked".to_owned(), false)]);
    assert_eq!(page.created, Some(created));
    let updated = page.updated.expect("updated");
    assert_eq!(updated.entry.action(), AuditAction::Modify);
    assert_eq!(updated.user.id, p.owner);
    assert_eq!(updated.entry.createddt(), at_ms("2026-06-15T10:01:00"));

    assert_role_refusal(
        wi.work_item_page(&p.outsider_c(), p.name, issue).await,
        None,
        Role::Viewer,
    );
    for unknown in [999, 16_777_216] {
        assert_code(
            wi.work_item_page(&p.member_c(), p.name, unknown).await,
            Code::NotFound,
        );
    }
}

#[tokio::test]
async fn fr_tag_006_tag_apply_remove_and_list_filters() {
    let p = Proj::new().await;
    let tag = p.tag("area", Some("ui")).await;
    let task = p.wi("task", "Task").await;
    let wi = p.w.work_items_unit();
    let d = wi
        .apply_tag(&p.member_c(), p.name, task, &tag.to_string())
        .await
        .expect("apply");
    assert_eq!((d.detail.tags.len(), d.replaced.len()), (1, 0));
    assert_rule(
        wi.apply_tag(&p.member_c(), p.name, task, &tag.to_string())
            .await,
        Code::TagAlreadyApplied,
        "FR-TAG-006",
    );
    // FR-TAG-016: another tag of the name takes its place, and back, one entry each.
    let simple = p.tag("area", None).await;
    for (applied, replaced) in [(simple, tag), (tag, simple)] {
        let d = wi
            .apply_tag(&p.member_c(), p.name, task, &applied.to_string())
            .await
            .expect("replace");
        let ids = |tags: &[planner_domain::entities::Tag]| -> Vec<u16> {
            tags.iter().map(|t| t.id.get()).collect()
        };
        assert_eq!(ids(&d.detail.tags), [applied]);
        assert_eq!(ids(&d.replaced), [replaced]);
    }
    let d = wi
        .remove_tag(&p.member_c(), p.name, task, &tag.to_string())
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
    let in_sprint = p
        .wi_with("task", "In", |i| i.sprint = Some(sprint.to_string()))
        .await;
    let page = wi
        .list_work_items(
            &p.viewer_c(),
            p.name,
            &WorkItemListInput {
                filter: FilterInput {
                    pairs: vec![("sprint".to_owned(), sprint.to_string())],
                },
                page: PageInput::default(),
            },
        )
        .await
        .expect("list");
    assert_eq!(
        page.page
            .items
            .iter()
            .map(|i| i.item.id.get())
            .collect::<Vec<_>>(),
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
        text: Some(Some("edited".into())),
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
            &UserInput::from(p.member.get()),
            &planner_business_contracts::dto::MemberPatch {
                role: Some(Some("viewer".into())),
            },
        )
        .await
        .expect("demote");
    assert_code(
        unit.delete_comment(&p.member_c(), p.name, id).await,
        Code::Forbidden,
    );
    let on = unit
        .delete_comment(&p.admin_c(), p.name, id)
        .await
        .expect("admin deletes");
    // The page lists the comments of that Work Item, which only the comment names.
    assert_eq!(on.get(), task);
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
        &tag.to_string(),
        &TagPatch {
            name: Some(Some("area".into())),
            ..Default::default()
        },
    )
    .await
    .expect("same");
    assert_eq!(p.log().await.len(), start);
    unit.update_tag(
        &p.member_c(),
        p.name,
        &tag.to_string(),
        &TagPatch {
            color: Some(Some("#ff0000".into())),
            ..Default::default()
        },
    )
    .await
    .expect("edit");
    unit.delete_tag(&p.member_c(), p.name, &tag.to_string())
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
    assert_eq!(conf.board.columns.len(), 2);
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
    let task = p
        .wi_with("task", "Open", |i| i.sprint = Some(s1.to_string()))
        .await;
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
                name: Some(Some("S1b".into())),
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
    p.wi_with("task", "In S2", |i| i.sprint = Some(s2.to_string()))
        .await;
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
                enddt: Some(Some("2026-06-20".into())),
                ..Default::default()
            },
        )
        .await
        .expect("patch end");
    assert_eq!(
        v.sprint.startdt(),
        planner_domain::time::UtcDate::parse("2026-06-01").expect("d")
    );
    assert_field(
        unit.update_sprint(
            &p.member_c(),
            p.name,
            s,
            &SprintPatch {
                enddt: Some(Some("2026-05-01".into())),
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
                releaseddt: Some("2026-06-01".to_owned()),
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
    let task = p
        .wi_with("task", "Open", |i| i.release = Some(r.to_string()))
        .await;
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
                name: Some(Some("R9".into())),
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
    p.wi_with("task", "In R2", |i| i.release = Some(r2.to_string()))
        .await;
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
        tags: tags.iter().map(ToString::to_string).collect(),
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
    // A tag that does not exist (FR-TAG-021).
    assert_code(
        unit.create_board(&p.owner_c(), p.name, &input("B5", vec![77]))
            .await,
        Code::NotFound,
    );
    let v = unit
        .get_board(&p.viewer_c(), p.name, 1, &BoardReadInput::default())
        .await
        .expect("viewer reads");
    assert!(!v.can_move);
    let v = unit
        .get_board(&p.member_c(), p.name, 1, &BoardReadInput::default())
        .await
        .expect("member reads");
    assert!(v.can_move);
}

/// The tag ids of the tag columns of `board`, in order.
fn column_tags(board: &planner_business_contracts::dto::BoardSummary) -> Vec<u16> {
    board
        .columns
        .iter()
        .filter_map(|c| c.kind.tag_id().map(planner_domain::ids::TagId::get))
        .collect()
}

/// FR-KBN-068: a change that states another name, other tags or another order than the board has
/// is `KBN_BOARD_CHANGED` and changes nothing; a WIP limit is no change of the board; a tag may be
/// stated by its written form (FR-TAG-021), and one that the project does not have is on no board.
#[tokio::test]
async fn fr_kbn_068_a_stale_configuration_is_refused() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let (a, b, c) = (
        p.tag("a", None).await,
        p.tag("b", None).await,
        p.tag("c", None).await,
    );
    let board = p.board("Main", vec![a, b]).await;
    let id = board.id.get();
    let patch = |name: &str, tags: Vec<u16>| BoardPatch {
        name: Some(Some("Saved".into())),
        tags: Some(vec![c.to_string()]),
        base: Some(Some(BoardBase {
            name: Some(name.to_owned()),
            tags: Some(tags.iter().map(ToString::to_string).collect()),
        })),
    };
    let stated = |tags: &[&str]| BoardPatch {
        base: Some(Some(BoardBase {
            name: Some("Main".to_owned()),
            tags: Some(tags.iter().map(|tag| (*tag).to_owned()).collect()),
        })),
        ..patch("Main", vec![])
    };
    let start = p.log().await.len();
    for stale in [
        patch("main", vec![a, b]),
        patch("Main", vec![b, a]),
        patch("Main", vec![a]),
        patch("Main", vec![a, b, c]),
        patch("Main", vec![]),
        patch("", vec![]),
        patch("Main", vec![a, 999]),
        stated(&["a", "gone"]),
        stated(&["b", "a"]),
        stated(&["a", ""]),
    ] {
        assert_rule(
            unit.update_board(&p.owner_c(), p.name, id, &stale).await,
            Code::KbnBoardChanged,
            "FR-KBN-068",
        );
    }
    let now = unit
        .board_configuration(&p.owner_c(), p.name, id)
        .await
        .expect("read")
        .board;
    assert_eq!(now, board);
    assert_eq!(p.log().await.len(), start);
    // The right is checked first.
    assert_code(
        unit.update_board(&p.member_c(), p.name, id, &patch("x", vec![]))
            .await,
        Code::Forbidden,
    );
    let column = col(
        &board,
        BoardColumnKind::Tag(planner_domain::ids::TagId::new(a)),
    );
    unit.set_wip_limit(
        &p.owner_c(),
        p.name,
        id,
        column.get(),
        &ColumnPatch {
            wip_limit: Some(Some("3".to_owned())),
        },
    )
    .await
    .expect("limit");
    let saved = unit
        .update_board(&p.owner_c(), p.name, id, &stated(&["a", &b.to_string()]))
        .await
        .expect("current");
    assert_eq!(
        (saved.name.as_str(), column_tags(&saved)),
        ("Saved", vec![c])
    );
}

/// FR-KBN-083, FR-PLT-034: a change of the name or of the tag columns that does not state the
/// configuration it started from, or states half of it, is refused naming what is missing, for a
/// WEBSITE session and for a token alike; nothing changes. What a board returned gives is accepted
/// back unchanged. A request that changes neither needs none.
#[tokio::test]
async fn fr_kbn_083_a_change_states_the_configuration_it_started_from() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let a = p.tag("a", None).await;
    let board = p.board("Main", vec![a]).await;
    let id = board.id.get();
    let name = || Some(Some("Other".to_owned()));
    let without = |base| BoardPatch {
        name: name(),
        tags: Some(vec![]),
        base,
    };
    let half = |name: Option<&str>, tags| {
        Some(Some(BoardBase {
            name: name.map(str::to_owned),
            tags,
        }))
    };
    let start = p.log().await.len();
    for caller in [p.owner_c(), p.token_c(p.owner).await] {
        for (patch, missing) in [
            (without(None), vec!["base"]),
            // FR-PLT-038: `null`, also when nothing else changes.
            (without(Some(None)), vec!["base"]),
            (
                BoardPatch {
                    base: Some(None),
                    ..BoardPatch::default()
                },
                vec!["base"],
            ),
            (
                BoardPatch {
                    name: name(),
                    ..BoardPatch::default()
                },
                vec!["base"],
            ),
            (
                BoardPatch {
                    tags: Some(vec![]),
                    ..BoardPatch::default()
                },
                vec!["base"],
            ),
            (
                without(half(None, Some(vec![a.to_string()]))),
                vec!["base.name"],
            ),
            (without(half(Some("Main"), None)), vec!["base.tags"]),
            (without(half(None, None)), vec!["base.name", "base.tags"]),
        ] {
            let error = assert_code(
                unit.update_board(&caller, p.name, id, &patch).await,
                Code::ValidationFailed,
            );
            let got: Vec<_> = error
                .errors()
                .iter()
                .map(|e| (&*e.field, e.code, e.requirement))
                .collect();
            let want: Vec<_> = missing
                .iter()
                .map(|field| (*field, FieldCode::Required, "FR-KBN-083"))
                .collect();
            assert_eq!(got, want);
        }
        let same = unit
            .update_board(&caller, p.name, id, &BoardPatch::default())
            .await
            .expect("nothing to change");
        assert_eq!(same, board);
    }
    assert_eq!(p.log().await.len(), start);

    let view = unit
        .get_board(&p.member_c(), p.name, id, &BoardReadInput::default())
        .await
        .expect("board read");
    assert_eq!(view.base(), board.base());
    let list = unit
        .list_boards(&p.member_c(), p.name, &PlanningListInput::default())
        .await
        .expect("board list");
    assert_eq!(list.page.items[0].base(), board.base());
    let saved = unit
        .update_board(&p.owner_c(), p.name, id, &without(Some(Some(board.base()))))
        .await
        .expect("the base as given");
    assert_eq!(saved.name.as_str(), "Other");
    assert_eq!(
        saved.base(),
        BoardBase {
            name: name().flatten(),
            tags: Some(vec![]),
        }
    );
}

/// FR-KBN-068: a browser rewrites the line breaks of the name it submits, which is no change;
/// a board without tag columns has an empty list.
#[tokio::test]
async fn fr_kbn_068_line_breaks_of_the_name_are_no_change() {
    let p = Proj::new().await;
    let board = p.board("Two\nlines", vec![]).await;
    let patch = BoardPatch {
        name: Some(Some("One".into())),
        tags: Some(vec![]),
        base: Some(Some(BoardBase {
            name: Some("Two\r\nlines".into()),
            tags: Some(vec![]),
        })),
    };
    let saved =
        p.w.boards_unit()
            .update_board(&p.owner_c(), p.name, board.id.get(), &patch)
            .await
            .expect("unchanged");
    assert_eq!(saved.name.as_str(), "One");
}

/// FR-KBN-070, FR-KBN-084, FR-KBN-047…049: each change touches its own column only and returns the
/// board; one `modify` `board` entry each, none when nothing changes; the refusals and the rights.
#[tokio::test]
async fn fr_kbn_070_one_column_changes_at_a_time() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let owner = p.owner_c();
    let (a, b, c) = (
        p.tag("a", None).await,
        p.tag("b", None).await,
        p.tag("c", None).await,
    );
    let board = p.board("Main", vec![a, b]).await;
    let id = board.id.get();
    let read = async || {
        unit.board_configuration(&owner, p.name, id)
            .await
            .expect("read board")
            .board
    };
    let of = |board: &planner_business_contracts::dto::BoardSummary, tag: u16| {
        col(
            board,
            BoardColumnKind::Tag(planner_domain::ids::TagId::new(tag)),
        )
        .get()
    };
    let (col_a, col_b) = (of(&board, a), of(&board, b));
    let add = |tag| NewColumnInput { tag };
    let place = |anchor: u16, place: &str| ColumnPlaceInput {
        anchor: Some(anchor.to_string()),
        place: Some(place.to_owned()),
    };
    let start = p.log().await.len();

    let added = unit
        .add_column(&owner, p.name, id, &add(Some(c.to_string())))
        .await
        .expect("add");
    let now = read().await;
    assert_eq!(added, now);
    assert_eq!(column_tags(&now), vec![a, b, c]);
    assert_eq!((of(&now, a), of(&now, b)), (col_a, col_b));
    unit.place_column(&owner, p.name, id, of(&now, c), &place(col_a, "before"))
        .await
        .expect("before");
    assert_eq!(column_tags(&read().await), vec![c, a, b]);
    // A neighbour that is gone: last.
    unit.place_column(&owner, p.name, id, col_a, &place(9_999, "before"))
        .await
        .expect("last");
    assert_eq!(column_tags(&read().await), vec![c, b, a]);
    let removed = unit
        .remove_column(&owner, p.name, id, col_b)
        .await
        .expect("remove");
    assert_eq!(column_tags(&removed), vec![c, a]);
    assert_eq!(removed, read().await);
    // Beside itself: last (FR-KBN-084).
    let moved = unit
        .place_column(
            &owner,
            p.name,
            id,
            of(&removed, c),
            &place(of(&removed, c), "before"),
        )
        .await
        .expect("beside itself");
    assert_eq!(column_tags(&moved), vec![a, c]);
    unit.place_column(&owner, p.name, id, col_a, &place(9_999, "after"))
        .await
        .expect("last again");
    assert_eq!(column_tags(&read().await), vec![c, a]);
    let entry = (
        AuditAction::Modify,
        ProjectAuditEntity::Board,
        u32::from(id),
    );
    assert_eq!(
        Proj::entries_since(&p.log().await, start),
        vec![entry; 6],
        "one entry per change"
    );

    // From here on nothing changes and nothing is recorded.
    let before = read().await;
    let recorded = p.log().await.len();
    unit.place_column(&owner, p.name, id, col_a, &place(col_a, "before"))
        .await
        .expect("beside itself, already last");
    unit.place_column(&owner, p.name, id, col_a, &place(of(&before, c), "after"))
        .await
        .expect("already there");
    for gone in [
        unit.remove_column(&owner, p.name, id, col_b).await,
        unit.place_column(&owner, p.name, id, col_b, &place(col_a, "after"))
            .await,
    ] {
        let error = assert_code(gone, Code::NotFound);
        assert_eq!(error.requirement(), Some("FR-KBN-070"));
        assert_eq!(error.detail(), "The column is no longer on the board.");
    }
    for kind in [BoardColumnKind::Open, BoardColumnKind::Closed] {
        let fixed = col(&before, kind).get();
        for refused in [
            unit.remove_column(&owner, p.name, id, fixed).await,
            unit.place_column(&owner, p.name, id, fixed, &place(col_a, "after"))
                .await,
        ] {
            let error = assert_code(refused, Code::ValidationFailed);
            assert_eq!(error.errors()[0].requirement, "FR-KBN-002");
        }
    }
    assert_rule(
        unit.add_column(&owner, p.name, id, &add(Some(a.to_string())))
            .await,
        Code::KbnDuplicateColumn,
        "FR-KBN-020",
    );
    assert_code(
        unit.add_column(&owner, p.name, id, &add(Some("999".to_owned())))
            .await,
        Code::NotFound,
    );
    let missing = assert_code(
        unit.add_column(&owner, p.name, id, &add(None)).await,
        Code::ValidationFailed,
    );
    assert_eq!(
        (&*missing.errors()[0].field, missing.errors()[0].requirement),
        ("tags", "FR-KBN-048")
    );
    for (input, fields) in [
        (ColumnPlaceInput::default(), vec!["anchor", "place"]),
        (place(col_a, "beside"), vec!["place"]),
    ] {
        let error = assert_code(
            unit.place_column(&owner, p.name, id, col_a, &input).await,
            Code::ValidationFailed,
        );
        let got: Vec<&str> = error.errors().iter().map(|e| &*e.field).collect();
        assert_eq!(got, fields);
    }
    let member = p.member_c();
    for refused in [
        unit.add_column(&member, p.name, id, &add(Some(b.to_string())))
            .await,
        unit.remove_column(&member, p.name, id, col_a).await,
        unit.place_column(&member, p.name, id, col_a, &place(col_a, "after"))
            .await,
    ] {
        assert_role_refusal(refused, Some(Role::Member), Role::Owner);
    }
    assert_code(
        unit.add_column(&owner, p.name, 99, &add(Some(b.to_string())))
            .await,
        Code::NotFound,
    );
    assert_eq!(read().await, before);
    assert_eq!(p.log().await.len(), recorded);
}

/// FR-KBN-042: a Work Item is created from every column but `closed`, by who may write; the
/// column is the item of the board list, and the board page offers the control where the form
/// is given.
#[tokio::test]
async fn fr_kbn_042_every_column_but_closed_takes_new_work_items() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let tag = p.tag("a", None).await;
    let board = p.board("Main", vec![tag]).await;
    let id = board.id.get();
    for column in &board.columns {
        let read = unit
            .creation_column(&p.member_c(), p.name, id, column.id.get())
            .await;
        if column.kind == BoardColumnKind::Closed {
            assert_code(read, Code::NotFound);
        } else {
            let read = read.expect("takes Work Items");
            assert_eq!(&read.column, column);
            assert_eq!(
                read.kinds,
                WorkItemKind::ALL,
                "without a parent, every kind"
            );
        }
    }
    let open = col(&board, BoardColumnKind::Open).get();
    for (board, column) in [(id, 999), (99, open)] {
        assert_code(
            unit.creation_column(&p.member_c(), p.name, board, column)
                .await,
            Code::NotFound,
        );
    }
    assert_role_refusal(
        unit.creation_column(&p.viewer_c(), p.name, id, open).await,
        Some(Role::Viewer),
        Role::Member,
    );
    // The actions of a column are those of a tag column, for who configures the board (FR-KBN-036,
    // FR-KBN-047, FR-KBN-049).
    for (caller, want, configures) in [
        (p.owner_c(), [true, true, false], [false, true, false]),
        (p.member_c(), [true, true, false], [false; 3]),
        (p.viewer_c(), [false, false, false], [false; 3]),
    ] {
        let view = unit
            .get_board(&caller, p.name, id, &BoardReadInput::default())
            .await
            .expect("board");
        let got: Vec<bool> = view.columns.iter().map(|c| c.can_create).collect();
        assert_eq!(got, want);
        let got: Vec<bool> = view.columns.iter().map(|c| c.can_configure).collect();
        assert_eq!(got, configures);
    }
}

/// FR-KBN-020, FR-KBN-066: the configuration offers every tag of the project that defines no
/// column of the board, a new board every tag; both are the owner's (FR-KBN-016).
#[tokio::test]
async fn fr_kbn_066_the_board_forms_offer_the_tags_without_a_column() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let none = unit
        .new_board_tags(&p.owner_c(), p.name)
        .await
        .expect("no tag yet");
    assert!(none.tags.is_empty() && !none.any_offered);
    let (a, b) = (p.tag("a", None).await, p.tag("b", None).await);
    let some = p.board("Some", vec![b]).await;
    let all = p.board("All", vec![b, a]).await;
    let offered = |tags: &planner_business_contracts::dto::BoardTagOptions| {
        let tags: Vec<(u16, bool)> = tags
            .tags
            .iter()
            .map(|option| (option.tag.id.get(), option.offered))
            .collect();
        tags
    };
    let new = unit
        .new_board_tags(&p.owner_c(), p.name)
        .await
        .expect("new board");
    assert_eq!(offered(&new), [(a, true), (b, true)]);
    assert!(new.any_offered);
    for (board, want, any) in [
        (&some, [(a, true), (b, false)], true),
        (&all, [(a, false), (b, false)], false),
    ] {
        let form = unit
            .board_configuration(&p.owner_c(), p.name, board.id.get())
            .await
            .expect("configuration");
        assert_eq!(&form.board, board);
        assert_eq!(offered(&form.tags), want);
        assert_eq!(form.tags.any_offered, any);
    }
    assert_role_refusal(
        unit.new_board_tags(&p.member_c(), p.name).await,
        Some(Role::Member),
        Role::Owner,
    );
}

/// FR-KBN-076, FR-VIEW-047, FR-VIEW-095: the search of the lists of tags compares as the `tag`
/// suggestions of the filter bar do, on the whole written form and without the spaces around the
/// text; it is not cut at 20 tags, keeps the order of the list and needs `read`.
#[tokio::test]
async fn fr_kbn_076_the_search_of_the_tags_is_that_of_the_suggestions() {
    use planner_business_contracts::dto::{FilterValue, FilterView};
    let p = Proj::new().await;
    let front = p.tag("frontend", None).await;
    let critical = p.tag("prioridade", Some("1-critica")).await;
    let high = p.tag("prioridade", Some("2-alta")).await;
    let views = p.w.views();
    let search = async |q: Option<&str>| -> Vec<u16> {
        let found = views
            .search_tags(&p.viewer_c(), p.name, q)
            .await
            .expect("search");
        found.tags.iter().map(|tag| tag.id.get()).collect()
    };
    let suggested = async |q: Option<&str>| -> (Vec<u16>, bool) {
        let found = views
            .filter_suggestions(
                &p.viewer_c(),
                p.name,
                FilterView::List,
                Some("tag"),
                Some("eq"),
                q,
            )
            .await
            .expect("suggestions");
        let ids = found.values.iter().filter_map(|value| match value {
            FilterValue::Tag(tag) => Some(tag.id.get()),
            _ => None,
        });
        (ids.collect(), found.more)
    };
    // FR-PLT-034: an empty field or operator is refused, not taken for an absent one, and the
    // answer names the two as they were read.
    for (field, op, refused) in [(Some(""), None, "field"), (Some("tag"), Some(""), "op")] {
        let error = assert_code(
            views
                .filter_suggestions(&p.viewer_c(), p.name, FilterView::List, field, op, None)
                .await,
            Code::ValidationFailed,
        );
        assert_eq!(error.errors()[0].field, refused);
    }
    for (field, op, read) in [
        (None, None, (None, None)),
        (Some("tag"), None, (Some(FilterField::Tag), None)),
        (
            Some("tag"),
            Some("not"),
            (Some(FilterField::Tag), Some(FilterOp::IsNot)),
        ),
    ] {
        let found = views
            .filter_suggestions(&p.viewer_c(), p.name, FilterView::List, field, op, None)
            .await
            .expect("suggestions");
        assert_eq!((found.field, found.op), read);
    }
    let sorted = |mut ids: Vec<u16>| {
        ids.sort_unstable();
        ids
    };
    let all = vec![front, critical, high];
    for (q, want) in [
        (None, all.clone()),
        (Some(""), all.clone()),
        (Some("  "), all.clone()),
        (Some("front"), vec![front]),
        (Some("FRONT"), vec![front]),
        (Some(" front "), vec![front]),
        (Some("\tEnd\n"), vec![front]),
        (Some("prio"), vec![critical, high]),
        (Some("CRIT"), vec![critical]),
        (Some("dade::2"), vec![high]),
        (Some("::"), vec![critical, high]),
        (Some("backend"), Vec::new()),
        (Some("front end"), Vec::new()),
    ] {
        assert_eq!(search(q).await, want, "{q:?}");
        assert_eq!(sorted(suggested(q).await.0), want, "{q:?}");
    }
    let mut many = Vec::new();
    for n in 0..21 {
        many.push(p.tag(&format!("many-{n}"), None).await);
    }
    assert_eq!(search(Some("Many")).await, many);
    let (first, more) = suggested(Some("Many")).await;
    assert_eq!((first.len(), more), (20, true));
    assert_role_refusal(
        views.search_tags(&p.outsider_c(), p.name, None).await,
        None,
        Role::Viewer,
    );
}

/// The two forms of a reorder together are one refusal, whatever the client sent
/// (FR-KBN-025, FR-KBN-043; web-api.md Board column pages).
#[tokio::test]
async fn fr_kbn_043_the_two_forms_of_a_reorder_are_exclusive() {
    let p = Proj::new().await;
    let board = p.board("Main", vec![]).await;
    let open = col(&board, BoardColumnKind::Open);
    let (a, b) = (p.wi("task", "A").await, p.wi("task", "B").await);
    for (wiids, wiid, place, fields) in [
        (vec![b, a], Some(a), Some("end"), vec!["wiids"]),
        (vec![b, a], None, Some("start"), vec!["wiids", "wiid"]),
        (vec![b], Some(b), None, vec!["wiids", "place"]),
    ] {
        let input = ColumnOrderInput {
            wiids: wiids.iter().map(ToString::to_string).collect(),
            wiid: wiid.map(|id| id.to_string()),
            place: place.map(str::to_owned),
        };
        let error = assert_code(
            p.w.boards_unit()
                .reorder_column(&p.member_c(), p.name, board.id.get(), open.get(), &input)
                .await,
            Code::ValidationFailed,
        );
        let got: Vec<&str> = error.errors().iter().map(|e| &*e.field).collect();
        assert_eq!(got, fields, "{input:?}");
        assert_eq!(p.column(board.id.get(), open).await, [a, b]);
    }
    // The answer names the card moved to an end, as read; the other form names none.
    for (input, moved, order) in [
        (
            ColumnOrderInput {
                wiid: Some(format!(" {a} ")),
                place: Some("end".to_owned()),
                ..ColumnOrderInput::default()
            },
            Some(a),
            [b, a],
        ),
        (
            ColumnOrderInput {
                wiids: vec![a.to_string(), b.to_string()],
                ..ColumnOrderInput::default()
            },
            None,
            [a, b],
        ),
    ] {
        let named =
            p.w.boards_unit()
                .reorder_column(&p.member_c(), p.name, board.id.get(), open.get(), &input)
                .await
                .expect("reordered");
        assert_eq!(named.map(planner_domain::ids::WorkItemId::get), moved);
        assert_eq!(p.column(board.id.get(), open).await, order);
    }
}

/// What a board read says of the cards of `wiid`: the output that `card_places` must give under
/// the same filter.
fn places_in(
    view: &planner_business_contracts::dto::BoardView,
    wiid: u32,
) -> planner_business_contracts::dto::CardPlacesView {
    let at = |column: &planner_business_contracts::dto::BoardColumnView| {
        column
            .cards
            .items
            .iter()
            .position(|c| c.item.id.get() == wiid)
    };
    CardPlacesView {
        columns: view
            .columns
            .iter()
            .map(|c| CardColumnView {
                id: c.id,
                kind: c.kind,
                count: c.count,
                wip_limit: c.wip_limit,
                wip_exceeded: c.wip_exceeded,
                place: at(c).map(|i| CardPlace {
                    after: i.checked_sub(1).map(|i| c.cards.items[i].item.id),
                }),
            })
            .collect(),
        card: view
            .columns
            .iter()
            .find_map(|c| at(c).map(|i| c.cards.items[i].clone())),
        filter: view.filter.clone(),
        can_move: view.can_move,
    }
}

/// FR-KBN-004…006, FR-KBN-019, FR-KBN-034, FR-KBN-035, FR-KBN-037, BR-KBN-003: after each move,
/// `card_places` says of the card and of the columns what the board read says, without a filter
/// and with one that the move makes the card leave.
#[tokio::test]
async fn br_kbn_003_the_places_of_a_card_are_those_of_the_board_read() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let (doing, review) = (p.tag("doing", None).await, p.tag("review", None).await);
    let board = p.board("Main", vec![doing, review]).await;
    let id = board.id.get();
    let ids: Vec<u16> = board.columns.iter().map(|c| c.id.get()).collect();
    let [open, in_doing, in_review, closed] = ids[..] else {
        panic!("four columns");
    };
    for title in ["o1", "o2"] {
        p.wi("task", title).await;
    }
    let (r1, r2) = (p.wi("task", "r1").await, p.wi("task", "r2").await);
    for wi in [r1, r2] {
        p.apply(wi, review).await;
    }
    let card = p.wi("task", "card").await;
    p.apply(card, doing).await;
    p.apply(card, review).await;
    unit.set_wip_limit(
        &p.owner_c(),
        p.name,
        id,
        in_review,
        &ColumnPatch {
            wip_limit: Some(Some("2".to_owned())),
        },
    )
    .await
    .expect("limit");
    let filters = [
        vec![],
        vec![("tag".to_owned(), "doing".to_owned())],
        vec![("search".to_owned(), "r".to_owned())],
    ];
    // (from, to, neighbour), then the columns that show the card without a filter.
    for (from, to, anchor, shown) in [
        (in_doing, closed, None, vec![closed]),
        (closed, open, None, vec![in_review]),
        (in_review, in_doing, None, vec![in_doing]),
        (in_doing, in_review, Some((r1, "after")), vec![in_review]),
        (in_review, open, Some((1, "before")), vec![open]),
        (open, in_doing, None, vec![in_doing]),
    ] {
        unit.move_card(
            &p.member_c(),
            p.name,
            id,
            &CardMoveInput {
                wiid: Some(card.to_string()),
                from: Some(from.to_string()),
                to: Some(to.to_string()),
                anchor: (anchor.map(|(wiid, _)| wiid)).map(|id| id.to_string()),
                place: anchor.map(|(_, place)| place.to_owned()),
            },
        )
        .await
        .expect("move");
        for pairs in &filters {
            let filter = FilterInput {
                pairs: pairs.clone(),
            };
            let read = BoardReadInput {
                filter: filter.clone(),
                ..BoardReadInput::default()
            };
            let view = unit
                .get_board(&p.member_c(), p.name, id, &read)
                .await
                .expect("board");
            let places = unit
                .card_places(&p.member_c(), p.name, id, card, &filter)
                .await
                .expect("places");
            assert_eq!(places, places_in(&view, card), "{from} to {to}, {pairs:?}");
            if pairs.is_empty() {
                let got: Vec<u16> = places
                    .columns
                    .iter()
                    .filter(|c| c.place.is_some())
                    .map(|c| c.id.get())
                    .collect();
                assert_eq!(got, shown, "{from} to {to}");
            }
        }
    }
    let none = FilterInput::default();
    let viewer = unit
        .card_places(&p.viewer_c(), p.name, id, card, &none)
        .await
        .expect("a viewer reads");
    assert!(!viewer.can_move);
    for (board, wiid) in [(99, card), (id, 999), (id, 0)] {
        assert_code(
            unit.card_places(&p.member_c(), p.name, board, wiid, &none)
                .await,
            Code::NotFound,
        );
    }
    assert_role_refusal(
        unit.card_places(&p.outsider_c(), p.name, id, card, &none)
            .await,
        None,
        Role::Viewer,
    );
}

/// Card pages by offset in card order, `total` the column's count, with and without a filter
/// (FR-PLT-033, FR-KBN-034, FR-KBN-035).
#[tokio::test]
async fn fr_plt_033_card_pages_by_offset_and_their_total() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    let board = p.board("Main", vec![]).await;
    let open = col(&board, BoardColumnKind::Open);
    let mut wiids = Vec::new();
    for title in ["x1", "y1", "x2", "y2", "x3"] {
        wiids.push(p.wi("task", title).await);
    }
    let search = FilterInput {
        pairs: vec![("search".to_owned(), "x".to_owned())],
    };
    let filtered = vec![wiids[0], wiids[2], wiids[4]];
    for (filter, all) in [(FilterInput::default(), wiids), (search, filtered)] {
        let total = u32::try_from(all.len()).expect("few cards");
        for offset in [0, 2, 4, 5, 500] {
            let page = unit
                .column_cards(
                    &p.viewer_c(),
                    p.name,
                    board.id.get(),
                    open.get(),
                    &CardPageInput {
                        filter: filter.clone(),
                        limit: Some("2".to_owned()),
                        offset: Some(offset.to_string()),
                    },
                )
                .await
                .expect("cards")
                .page;
            let expected: Vec<u32> = all.iter().copied().skip(offset).take(2).collect();
            let got: Vec<u32> = page.items.iter().map(|c| c.item.id.get()).collect();
            assert_eq!(got, expected, "offset {offset}");
            assert_eq!((page.total, page.limit), (total, 2), "offset {offset}");
        }
        // Without a limit, the default of a column, as the board read below.
        let input = CardPageInput {
            filter: filter.clone(),
            ..CardPageInput::default()
        };
        let page = unit
            .column_cards(&p.viewer_c(), p.name, board.id.get(), open.get(), &input)
            .await
            .expect("cards")
            .page;
        assert_eq!((page.limit, page.offset), (50, 0));
        let read = unit
            .get_board(
                &p.viewer_c(),
                p.name,
                board.id.get(),
                &BoardReadInput {
                    filter,
                    ..BoardReadInput::default()
                },
            )
            .await
            .expect("board");
        for column in &read.columns {
            assert_eq!(column.cards.total, column.count);
            assert_eq!((column.cards.limit, column.cards.offset), (50, 0));
        }
        assert_eq!(read.columns[0].count, total);
    }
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
                    name: Some(Some("Main 2".into())),
                    tags: Some(vec![t2.to_string(), t1.to_string()]),
                    base: Some(Some(board.base())),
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
        wiid: Some(a.to_string()),
        from: Some(from.get().to_string()),
        to: Some(to.get().to_string()),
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
    // Refusals: the card is not in `from` (FR-KBN-031, W19: VALIDATION_FAILED, `NOT_IN_COLUMN`
    // on `from` naming the card); a column not on the board; the closing rules.
    let e = assert_field(
        unit.move_card(&p.member_c(), p.name, bid, &mv(doing, closed))
            .await,
        "from",
        FieldCode::NotInColumn,
    );
    assert_eq!(e.errors().len(), 1);
    assert_eq!(e.errors()[0].requirement, "FR-KBN-031");
    assert_eq!(e.errors()[0].work_items, Some(vec![a]));
    // A column that is not on the board is told from a missing Work Item and a missing board by
    // the requirement (web-api.md Card move).
    let gone = BoardColumnId::new(999);
    for input in [mv(open, gone), mv(gone, open)] {
        let refused = unit.move_card(&p.member_c(), p.name, bid, &input).await;
        let error = assert_code(refused, Code::NotFound);
        assert_eq!(error.requirement(), Some("UC-KBN-001"));
    }
    let input = CardMoveInput {
        wiid: Some("999999".to_owned()),
        ..mv(open, closed)
    };
    let refused = unit.move_card(&p.member_c(), p.name, bid, &input).await;
    assert_eq!(assert_code(refused, Code::NotFound).requirement(), None);
    let refused = unit
        .move_card(&p.member_c(), p.name, 999, &mv(open, closed))
        .await;
    assert_eq!(assert_code(refused, Code::NotFound).requirement(), None);
    let order = ColumnOrderInput {
        wiids: vec![a.to_string()],
        ..ColumnOrderInput::default()
    };
    let refused = unit
        .reorder_column(&p.member_c(), p.name, bid, gone.get(), &order)
        .await;
    assert_eq!(
        assert_code(refused, Code::NotFound).requirement(),
        Some("FR-KBN-025")
    );
    let story = p.wi("userstory", "S").await;
    let child = p
        .wi_with("task", "child", |i| i.parent = Some(story.to_string()))
        .await;
    let refused = assert_code(
        unit.move_card(
            &p.member_c(),
            p.name,
            bid,
            &CardMoveInput {
                wiid: Some(story.to_string()),
                from: Some(open.get().to_string()),
                to: Some(closed.get().to_string()),
                ..Default::default()
            },
        )
        .await,
        Code::ClsOpenChildren,
    );
    // FR-CLS-001 on a card move (FR-KBN-013): the same extension member.
    assert_eq!(refused.requirement(), Some("BR-CLS-001"));
    assert_eq!(
        refused.extension(),
        Some(&planner_business_contracts::error::ErrorExtension::OpenChildren(vec![child]))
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
                to: Some("1".to_owned()),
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
            wiids: vec![wd.to_string(), wb.to_string()],
            ..ColumnOrderInput::default()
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
    // FR-AUD-017: the order it has, of some cards or of all, writes nothing.
    for same in [vec![wc], vec![wa, wb], vec![wa, wd, wc, wb]] {
        unit.reorder_column(
            &p.member_c(),
            p.name,
            bid,
            open.get(),
            &ColumnOrderInput {
                wiids: same.iter().map(ToString::to_string).collect(),
                ..ColumnOrderInput::default()
            },
        )
        .await
        .expect("the order it has");
        assert_eq!(p.log().await.len(), log.len(), "{same:?}");
    }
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
                wiids: vec![wa.to_string(), closed_card.to_string()],
                ..ColumnOrderInput::default()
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
                wiids: vec![wa.to_string(), wc.to_string(), wa.to_string()],
                ..ColumnOrderInput::default()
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
        &ColumnOrderInput {
            wiids: vec![],
            ..ColumnOrderInput::default()
        },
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
            &ColumnOrderInput {
                wiids: vec![wa.to_string()],
                ..ColumnOrderInput::default()
            },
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
                &BoardReadInput::default(),
            )
            .await,
        Code::NotFound,
    );
}

// =============================================================================================
// Views: Gantt view model (business-outputs.md; FR-VIEW-003…018)
// =============================================================================================

fn d(text: &str) -> planner_domain::time::UtcDate {
    planner_domain::time::UtcDate::parse(text).expect("date")
}

#[tokio::test]
async fn fr_view_018_axis_none_when_nothing_is_drawn() {
    let p = Proj::new().await;
    p.wi("task", "No dates").await;
    p.release("Undated", None).await;
    let g =
        p.w.views()
            .gantt(&p.viewer_c(), p.name, &GanttFilterInput::default())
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
            .gantt(&p.viewer_c(), p.name, &GanttFilterInput::default())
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
            i.sprint = Some(s1.to_string());
            i.planstart = Some("2026-06-02".into());
        })
        .await;
    p.wi_with("task", "In S2", |i| {
        i.sprint = Some(s2.to_string());
        i.planstart = Some("2026-06-16".into());
    })
    .await;
    let gantt =
        p.w.views()
            .gantt(
                &p.viewer_c(),
                p.name,
                &GanttFilterInput {
                    sprint: Some(s1.to_string()),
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
    assert_role_refusal(
        p.w.views()
            .gantt(&p.outsider_c(), p.name, &GanttFilterInput::default())
            .await,
        None,
        Role::Viewer,
    );
}

// =============================================================================================
// Views: the blocks of the Overview page (business-outputs.md, Project overview;
// FR-VIEW-106…121)
// =============================================================================================

/// "My work" as `(ids, total, overdue, unassigned)`.
type Work = (Vec<u32>, u32, u32, Option<UnassignedWork>);

/// "My work" shown with no Work Item.
const fn no_work(unassigned: Option<UnassignedWork>) -> Work {
    (Vec::new(), 0, 0, unassigned)
}

impl Proj {
    async fn overview(&self, caller: &Caller) -> ProjectOverview {
        self.w
            .views()
            .project_overview(caller, self.name)
            .await
            .expect("project overview")
    }

    async fn child(&self, kind: &str, title: &str, parent: u32) -> u32 {
        self.wi_with(kind, title, |i| i.parent = Some(parent.to_string()))
            .await
    }

    /// The average velocity as `(tenths, sprints)`.
    async fn velocity(&self) -> Option<(u32, u32)> {
        let totals = self.overview(&self.viewer_c()).await.totals;
        totals.velocity.map(|v| (v.tenths, v.sprints))
    }

    /// A closed Sprint of the dates `start` and `end` with `done` closed Tasks.
    async fn closed_sprint(&self, name: &str, (start, end): (&str, &str), done: u32) {
        let sprint = self.sprint(name, start, end).await;
        for _ in 0..done {
            let task = self
                .wi_with("task", "Done", |i| i.sprint = Some(sprint.to_string()))
                .await;
            self.close(task).await;
        }
        self.activate(sprint).await;
        self.w
            .sprints_unit()
            .close_sprint(&self.member_c(), self.name, sprint)
            .await
            .expect("close the Sprint");
    }

    /// "My work" of `caller`; `None` when the block is not shown.
    async fn my_work(&self, caller: &Caller) -> Option<Work> {
        self.overview(caller).await.my_work.map(|work| {
            (
                work.rows.iter().map(|row| row.item.id.get()).collect(),
                work.total,
                work.overdue,
                work.unassigned,
            )
        })
    }

    /// A Work Item of `kind` assigned to `user`.
    async fn assigned(
        &self,
        kind: &str,
        user: UserId,
        planend: Option<&str>,
        sprint: Option<u16>,
    ) -> u32 {
        self.wi_with(kind, "Assigned", |i| {
            i.assignee = Some(UserInput::from(user.get()));
            i.planend = planend.map(str::to_owned);
            i.sprint = sprint.map(|s| s.to_string());
        })
        .await
    }

    async fn activate(&self, sprint: u16) {
        self.w
            .sprints_unit()
            .activate_sprint(&self.member_c(), self.name, sprint)
            .await
            .expect("activate");
    }

    async fn join(&self, user: UserId, role: &str) {
        self.w
            .access()
            .add_member(
                &self.owner_c(),
                self.name,
                &NewMemberInput {
                    user: Some(UserInput::from(user.get())),
                    role: Some(role.to_owned()),
                },
            )
            .await
            .expect("add member");
    }

    async fn leave(&self, user: UserId) {
        self.w
            .access()
            .remove_member(&self.owner_c(), self.name, &UserInput::from(user.get()))
            .await
            .expect("remove member");
    }
}

/// The kinds, the counts and the lengths of the slices of `counts`, whose total the counts add up
/// to; each slice starts where the one before it ends, and the last one ends the circle.
fn slices(counts: &KindCounts) -> Vec<(&'static str, u32, u32)> {
    let mut end = 0;
    for k in &counts.kinds {
        assert_eq!(k.start, end, "{counts:?}");
        end += k.length;
    }
    assert_eq!(end, 1000, "{counts:?}");
    let sum: u32 = counts.kinds.iter().map(|k| k.count).sum();
    assert_eq!(counts.total, sum);
    counts
        .kinds
        .iter()
        .map(|k| (k.kind.as_str(), k.count, k.length))
        .collect()
}

/// FR-VIEW-116…119, FR-VIEW-121: the totals count every kind, an Epic and a Feature too, but the
/// backlog only the open Work Items in no Sprint of the kinds that may join one; "ongoing" is the
/// presence of an assignee and "blocked" that of an open Issue, whatever the other says. They are
/// the same for every role, and each is the total of the list it links to.
#[tokio::test]
async fn fr_view_116_the_totals_of_the_work_items() {
    let p = Proj::new().await;
    let sprint = p.sprint("S1", "2026-06-08", "2026-06-21").await;
    p.wi("epic", "Epic").await;
    let feature = p.assigned("feature", p.member, None, None).await;
    let story = p.wi("userstory", "Story").await;
    p.close(story).await;
    let ongoing = p.assigned("task", p.owner, None, None).await;
    let unstarted = p.wi("task", "Unstarted").await;
    p.wi_with("task", "In the Sprint", |i| {
        i.sprint = Some(sprint.to_string());
    })
    .await;
    let defect = p.wi("defect", "Defect").await;
    let issues = [p.wi("issue", "One").await, p.wi("issue", "Two").await];
    // Blocked by two open Issues, one Work Item; blocked by a closed Issue only, none.
    for (issue, blocked) in [
        (issues[0], feature),
        (issues[0], ongoing),
        (issues[1], ongoing),
        (issues[1], unstarted),
    ] {
        p.block(issue, blocked).await;
    }
    let solved = p.wi("issue", "Solved").await;
    p.block(solved, defect).await;
    p.close(solved).await;

    let totals = p.overview(&p.viewer_c()).await.totals;
    assert_eq!(
        slices(&totals.open),
        [
            ("epic", 1, 141),
            ("feature", 1, 141),
            ("task", 3, 338),
            ("defect", 1, 141),
            ("issue", 2, 239),
        ]
    );
    assert_eq!((totals.ongoing, totals.blocked), (2, 3));
    assert_eq!(
        slices(&totals.completed),
        [("userstory", 1, 500), ("issue", 1, 500)]
    );
    assert_eq!(
        totals.progress,
        Some(Progress {
            closed: 2,
            total: 10,
            percent: 20
        })
    );
    assert_eq!(
        slices(&totals.backlog),
        [("task", 2, 392), ("defect", 1, 217), ("issue", 2, 391)]
    );
    let kinds: Vec<&str> = totals.backlog_kinds.iter().map(|k| k.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "userstory",
            "task",
            "defect",
            "refactoring",
            "spike",
            "issue"
        ]
    );
    for caller in [p.member_c(), p.owner_c(), p.admin_c()] {
        assert_eq!(p.overview(&caller).await.totals, totals);
    }

    let mut backlog = vec![("sprint", "None"), ("state", "open")];
    backlog.extend(kinds.iter().map(|kind| ("or[kind]", *kind)));
    for (filter, total) in [
        (vec![("state", "open")], totals.open.total),
        (vec![("state", "closed")], totals.completed.total),
        (backlog, totals.backlog.total),
    ] {
        let list = rows_of(&p, &rows_input(&filter, "50", "0")).await;
        assert_eq!(list.1, total, "{filter:?}");
    }
}

/// FR-VIEW-117…120: a project without a Work Item; FR-VIEW-118: the percentage is rounded down.
#[tokio::test]
async fn fr_view_118_no_work_item_and_the_progress() {
    let p = Proj::new().await;
    let totals = p.overview(&p.viewer_c()).await.totals;
    assert_eq!(totals.backlog_kinds.len(), 6);
    assert_eq!(
        totals,
        WorkItemTotals {
            backlog_kinds: totals.backlog_kinds.clone(),
            ..WorkItemTotals::default()
        }
    );
    p.wi("epic", "Open").await;
    for expected in [(0, 1, 0), (1, 2, 50), (2, 3, 66)] {
        let progress = p.overview(&p.viewer_c()).await.totals.progress;
        let progress = progress.expect("there are Work Items");
        assert_eq!(
            (progress.closed, progress.total, progress.percent),
            expected
        );
        let done = p.wi("task", "Done").await;
        p.close(done).await;
    }
}

/// FR-VIEW-120: the mean, over the last 5 closed Sprints, of the closed Work Items per day of
/// each, not the ratio of the sums; one without a Work Item counts as 0, and both dates of a
/// Sprint count.
#[tokio::test]
async fn fr_view_120_the_average_velocity() {
    let p = Proj::new().await;
    // Closed Work Items of no Sprint, of a `planned` one and of an `active` one do not count.
    let planned = p.sprint("Planned", "2026-07-01", "2026-07-01").await;
    let active = p.sprint("Active", "2026-07-02", "2026-07-02").await;
    for sprint in [None, Some(planned), Some(active)] {
        let id = p
            .wi_with("task", "Done", |i| i.sprint = sprint.map(|s| s.to_string()))
            .await;
        p.close(id).await;
    }
    p.activate(active).await;
    assert_eq!(p.velocity().await, None);
    p.w.sprints_unit()
        .close_sprint(&p.member_c(), p.name, active)
        .await
        .expect("close the Sprint");
    assert_eq!(p.velocity().await, Some((10, 1)), "1 in a single day");

    let p = Proj::new().await;
    let day = |day: &'static str| (day, day);
    for (n, (dates, done, expected)) in [
        (("2026-06-01", "2026-06-14"), 7, (5, 1)), // 0.5
        (day("2026-06-20"), 3, (18, 2)),           // (0.5 + 3) / 2 = 1.75
        (day("2026-06-21"), 0, (12, 3)),           // 3.5 / 3 = 1.166…
        (day("2026-06-22"), 1, (11, 4)),           // 4.5 / 4 = 1.125
        (day("2026-06-23"), 2, (13, 5)),           // 6.5 / 5 = 1.3
        (day("2026-06-24"), 0, (12, 5)),           // without the first: 6 / 5 = 1.2
    ]
    .into_iter()
    .enumerate()
    {
        p.closed_sprint(&format!("S{n}"), dates, done).await;
        assert_eq!(p.velocity().await, Some(expected), "{} Sprints", n + 1);
    }
}

/// FR-VIEW-120: one decimal, half up.
#[tokio::test]
async fn fr_view_120_the_velocity_is_rounded_half_up() {
    for (end, expected) in [
        ("2026-06-20", 1), // 1 in 20 days: 0.05
        ("2026-06-21", 0), // 1 in 21 days: 0.047…
        ("2026-06-03", 3), // 1 in 3 days: 0.333…
    ] {
        let p = Proj::new().await;
        p.closed_sprint("S1", ("2026-06-01", end), 1).await;
        assert_eq!(p.velocity().await, Some((expected, 1)), "until {end}");
    }
}

/// FR-VIEW-120: the last closed Sprints are those of the greatest `enddt`, whatever their `id`,
/// and with an equal `enddt` those of the greatest `id`.
#[tokio::test]
async fn fr_view_120_the_last_closed_sprints() {
    let p = Proj::new().await;
    let same = ("2026-06-10", "2026-06-10");
    p.closed_sprint("Lowest id", same, 6).await;
    for n in 0..4 {
        p.closed_sprint(&format!("S{n}"), same, 1).await;
    }
    assert_eq!(p.velocity().await, Some((20, 5)));
    p.closed_sprint("S4", same, 1).await;
    assert_eq!(p.velocity().await, Some((10, 5)));
    let earlier = ("2026-06-09", "2026-06-09");
    p.closed_sprint("Highest id", earlier, 9).await;
    assert_eq!(p.velocity().await, Some((10, 5)));
}

/// FR-VIEW-107: the open Work Items of every kind assigned to the caller; none closed, unassigned
/// or of another user.
#[tokio::test]
async fn fr_view_107_my_work_holds_every_kind_assigned_to_the_caller() {
    let p = Proj::new().await;
    let mut mine = Vec::new();
    for kind in WorkItemKind::ALL {
        mine.push(p.assigned(kind.as_str(), p.member, None, None).await);
    }
    let closed = p.assigned("task", p.member, None, None).await;
    p.close(closed).await;
    let other = p.assigned("task", p.owner, None, None).await;
    p.wi("task", "Unassigned").await;
    assert_eq!(p.my_work(&p.member_c()).await, Some((mine, 8, 0, None)));
    assert_eq!(
        p.my_work(&p.owner_c()).await,
        Some((vec![other], 1, 0, None))
    );
}

/// FR-VIEW-108: overdue, then the `active` Sprint, then the rest; in each group by `planend`,
/// those without one last, then `id`. An overdue Work Item of the `active` Sprint is in the first
/// group only; a `planend` of today is not overdue; a `planned` Sprint gives no precedence; and a
/// blocked Work Item keeps its place.
#[tokio::test]
async fn fr_view_108_my_work_order() {
    let p = Proj::new().await;
    // The clock is at 2026-06-15.
    let current = p.sprint("Current", "2026-06-08", "2026-06-21").await;
    let next = p.sprint("Next", "2026-06-22", "2026-07-05").await;
    p.activate(current).await;
    let mut ids = Vec::new();
    for (planend, sprint) in [
        (None, None),                        // 0: the rest, without a date
        (Some("2026-06-16"), None),          // 1: the rest
        (Some("2026-06-16"), Some(next)),    // 2: the rest, tie with 1
        (None, Some(current)),               // 3: the Sprint, without a date
        (Some("2026-06-20"), Some(current)), // 4: the Sprint
        (Some("2026-06-20"), Some(current)), // 5: the Sprint, tie with 4
        (Some("2026-06-15"), Some(current)), // 6: the Sprint, today
        (Some("2026-06-14"), None),          // 7: overdue since yesterday
        (Some("2026-06-01"), Some(current)), // 8: overdue, of the Sprint
        (Some("2026-06-14"), Some(current)), // 9: overdue, tie with 7
    ] {
        ids.push(p.assigned("task", p.member, planend, sprint).await);
    }
    let expected: Vec<u32> = [8, 7, 9, 6, 4, 5, 3, 1, 2, 0].map(|i| ids[i]).to_vec();
    assert_eq!(
        p.my_work(&p.member_c()).await,
        Some((expected.clone(), 10, 3, None))
    );
    // Blocked: the last of its group, then the first of the list.
    let issue = p.wi("issue", "Issue").await;
    p.block(issue, ids[0]).await;
    p.block(issue, ids[8]).await;
    let work = p.overview(&p.member_c()).await.my_work.expect("shown");
    let shown: Vec<u32> = work.rows.iter().map(|row| row.item.id.get()).collect();
    assert_eq!(shown, expected);
    let blockers: Vec<u32> = work.rows.iter().map(|row| row.open_blockers).collect();
    assert_eq!(blockers, [1, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    let overdue: Vec<bool> = work.rows.iter().map(|row| row.overdue).collect();
    assert_eq!(
        overdue,
        [
            true, true, true, false, false, false, false, false, false, false
        ]
    );
}

/// FR-VIEW-108: without an `active` Sprint, a Work Item without a Sprint is not taken as one of
/// the current Sprint, nor one of a `planned` Sprint.
#[tokio::test]
async fn fr_view_108_my_work_order_without_an_active_sprint() {
    let p = Proj::new().await;
    let planned = p.sprint("Planned", "2026-06-22", "2026-07-05").await;
    let late = p
        .assigned("task", p.member, Some("2026-07-02"), Some(planned))
        .await;
    let early = p.assigned("task", p.member, Some("2026-07-01"), None).await;
    assert_eq!(
        p.my_work(&p.member_c()).await,
        Some((vec![early, late], 2, 0, None))
    );
}

/// FR-VIEW-109: the first 10, with the total and the number overdue counted over all of them; a
/// row has the fields of the Work Item list.
#[tokio::test]
async fn fr_view_109_my_work_shows_ten_and_counts_all() {
    let p = Proj::new().await;
    let sprint = p.sprint("S1", "2026-06-08", "2026-06-21").await;
    let tag = p.tag("area", Some("ui")).await;
    let mut overdue = Vec::new();
    for _ in 0..12 {
        overdue.push(
            p.assigned("task", p.member, Some("2026-06-14"), Some(sprint))
                .await,
        );
    }
    p.assigned("task", p.member, None, None).await;
    p.apply(overdue[0], tag).await;
    let work = p.overview(&p.member_c()).await.my_work.expect("shown");
    let shown: Vec<u32> = work.rows.iter().map(|row| row.item.id.get()).collect();
    assert_eq!(shown, overdue[..10]);
    assert_eq!((work.total, work.overdue, work.unassigned), (13, 12, None));
    for row in &work.rows {
        let listed =
            p.w.work_items_unit()
                .work_item_row(&p.member_c(), p.name, row.item.id.get())
                .await
                .expect("row");
        assert_eq!(row, &listed);
    }
    let first = &work.rows[0];
    assert!(first.overdue);
    assert_eq!(first.sprint.as_ref().map(|s| s.id.get()), Some(sprint));
    assert_eq!(
        first.tags.iter().map(|t| t.id.get()).collect::<Vec<_>>(),
        [tag]
    );
}

/// FR-VIEW-110: an empty "My work" offers the open unassigned Work Items of the `active` Sprint,
/// else those of the project, else nothing; one with Work Items offers none.
#[tokio::test]
async fn fr_view_110_an_empty_my_work_offers_unassigned_work() {
    let p = Proj::new().await;
    let owner = p.owner_c();
    assert_eq!(p.my_work(&owner).await, Some(no_work(None)));
    // Closed or assigned to somebody: nothing to offer.
    let closed = p.wi("task", "Closed").await;
    p.close(closed).await;
    p.assigned("task", p.member, None, None).await;
    assert_eq!(p.my_work(&owner).await, Some(no_work(None)));
    let sprint = p.sprint("S1", "2026-06-08", "2026-06-21").await;
    let in_sprint = p
        .wi_with("task", "In the Sprint", |i| {
            i.sprint = Some(sprint.to_string());
        })
        .await;
    assert_eq!(
        p.my_work(&owner).await,
        Some(no_work(Some(UnassignedWork::Project))),
        "the Sprint is not active yet"
    );
    p.activate(sprint).await;
    assert_eq!(
        p.my_work(&owner).await,
        Some(no_work(Some(UnassignedWork::CurrentSprint)))
    );
    // The Sprint keeps an assigned and a closed one; the project has an Issue without assignee.
    p.assigned("task", p.member, None, Some(sprint)).await;
    p.close(in_sprint).await;
    assert_eq!(p.my_work(&owner).await, Some(no_work(None)));
    p.wi("issue", "Issue").await;
    assert_eq!(
        p.my_work(&owner).await,
        Some(no_work(Some(UnassignedWork::Project)))
    );
    let mine = p.assigned("task", p.owner, None, None).await;
    assert_eq!(p.my_work(&owner).await, Some((vec![mine], 1, 0, None)));
}

/// FR-VIEW-110, FR-WI-030, BR-ACC-003: with nothing assigned, "My work" is shown to an `owner` and
/// a `member` and not to a `viewer`; an administrator has it by the role in the project and not by
/// the permission. The other blocks are the same for everybody.
#[tokio::test]
async fn fr_view_110_my_work_without_items_follows_the_role() {
    let p = Proj::new().await;
    p.wi("issue", "Unassigned").await;
    let shown = Some(no_work(Some(UnassignedWork::Project)));
    assert_eq!(p.my_work(&p.owner_c()).await, shown);
    assert_eq!(p.my_work(&p.member_c()).await, shown);
    assert_eq!(p.my_work(&p.viewer_c()).await, None);

    let admin = p.admin_c();
    assert_eq!(p.my_work(&admin).await, None, "no role");
    for (role, expected) in [
        ("viewer", None),
        ("member", shown.clone()),
        ("owner", shown),
    ] {
        p.join(p.admin, role).await;
        assert_eq!(p.my_work(&admin).await, expected, "{role}");
        p.leave(p.admin).await;
    }
    let (of_admin, of_viewer) = (p.overview(&admin).await, p.overview(&p.viewer_c()).await);
    assert_eq!(of_admin, of_viewer, "every other block");
    assert_eq!(of_admin.issues.total, 1);
}

/// FR-VIEW-110, FR-WI-033: whoever still has open Work Items sees them, whatever the role held
/// now: a former `member` who is a `viewer`, and an administrator as `owner`, as `member`, as
/// `viewer` and without a role.
#[tokio::test]
async fn fr_view_110_my_work_with_items_is_shown_whatever_the_role() {
    let p = Proj::new().await;
    let old = p.assigned("task", p.member, Some("2026-06-01"), None).await;
    p.leave(p.member).await;
    p.join(p.member, "viewer").await;
    assert_eq!(
        p.my_work(&p.member_c()).await,
        Some((vec![old], 1, 1, None))
    );

    p.join(p.admin, "member").await;
    let new = NewWorkItemInput {
        assignee: Some(UserInput::from(p.admin.get())),
        title: Some("Of the administrator".to_owned()),
        desc: Some("Text".to_owned()),
        ..wi_input("task")
    };
    let id =
        p.w.work_items_unit()
            .create_work_item(&p.owner_c(), p.name, &new)
            .await
            .expect("create")
            .item
            .id
            .get();
    let expected = Some((vec![id], 1, 0, None));
    assert_eq!(p.my_work(&p.admin_c()).await, expected, "member");
    for role in ["owner", "viewer"] {
        p.leave(p.admin).await;
        assert_eq!(p.my_work(&p.admin_c()).await, expected, "no role");
        p.join(p.admin, role).await;
        assert_eq!(p.my_work(&p.admin_c()).await, expected, "{role}");
    }
}

/// FR-VIEW-111, FR-SPR-030, FR-SPR-034: the `active` Sprint with the counts of its groups and its
/// progress, as its page gives them; no progress without a Work Item.
#[tokio::test]
async fn fr_view_111_the_active_sprint_with_its_counts() {
    let p = Proj::new().await;
    let sprint = p.sprint("S1", "2026-06-08", "2026-06-21").await;
    let other = p.sprint("S2", "2026-06-01", "2026-06-07").await;
    p.activate(sprint).await;
    let active = async || match p.overview(&p.viewer_c()).await.sprint {
        OverviewSprint::Active(active) => active,
        other => panic!("not active: {other:?}"),
    };
    let empty = active().await;
    assert_eq!(
        (
            empty.sprint.id.get(),
            empty.sprint.name().as_str(),
            empty.sprint.startdt(),
            empty.sprint.enddt()
        ),
        (sprint, "S1", d("2026-06-08"), d("2026-06-21"))
    );
    assert_eq!(
        (
            empty.progress,
            empty.unstarted,
            empty.ongoing,
            empty.completed
        ),
        (None, 0, 0, 0)
    );
    for (assignee, close, count) in [
        (None, false, 3),
        (Some(p.member), false, 2),
        (None, true, 1),
        (Some(p.owner), true, 1),
    ] {
        for _ in 0..count {
            let id = p
                .wi_with("task", "T", |i| {
                    i.sprint = Some(sprint.to_string());
                    i.assignee = assignee.map(|u| UserInput::from(u.get()));
                })
                .await;
            if close {
                p.close(id).await;
            }
        }
    }
    p.wi_with("task", "Of another", |i| {
        i.sprint = Some(other.to_string());
    })
    .await;
    p.wi("task", "Of none").await;
    let shown = active().await;
    assert_eq!((shown.unstarted, shown.ongoing, shown.completed), (3, 2, 2));
    let page =
        p.w.views()
            .planning_items(
                &p.viewer_c(),
                p.name,
                PlanningTarget::Sprint(SprintId::new(sprint)),
            )
            .await
            .expect("planning items");
    assert_eq!(shown.progress, page.progress);
    assert_eq!(
        shown.progress,
        Some(Progress {
            closed: 2,
            total: 7,
            percent: 28
        })
    );
}

/// FR-VIEW-112: the days between the current UTC date and `enddt`, whatever the time of day.
#[tokio::test]
async fn fr_view_112_the_time_left_of_the_active_sprint() {
    let p = Proj::new().await;
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-30").await;
    p.activate(sprint).await;
    for (now, expected) in [
        ("2026-06-15T10:00:00", SprintTime::Left(15)),
        ("2026-06-28T12:00:00", SprintTime::Left(2)),
        ("2026-06-29T00:00:00", SprintTime::Left(1)),
        ("2026-06-29T23:59:59", SprintTime::Left(1)),
        ("2026-06-30T00:00:00", SprintTime::EndsToday),
        ("2026-06-30T23:59:59", SprintTime::EndsToday),
        ("2026-07-01T00:00:00", SprintTime::EndedAgo(1)),
        ("2026-07-02T00:00:00", SprintTime::EndedAgo(2)),
        ("2026-07-31T12:00:00", SprintTime::EndedAgo(31)),
    ] {
        p.w.clock.set(at(now));
        let OverviewSprint::Active(active) = p.overview(&p.viewer_c()).await.sprint else {
            panic!("not active at {now}");
        };
        assert_eq!(active.time, expected, "{now}");
    }
}

/// FR-VIEW-113: without an `active` Sprint, the `planned` one of the lowest `startdt`, then of the
/// lowest `id`, also when that date has passed; none without a `planned` one.
#[tokio::test]
async fn fr_view_113_the_next_planned_sprint() {
    let p = Proj::new().await;
    let next = async || match p.overview(&p.viewer_c()).await.sprint {
        OverviewSprint::Next(sprint) => Some(sprint.id.get()),
        OverviewSprint::None => None,
        OverviewSprint::Active(active) => panic!("active: {active:?}"),
    };
    assert_eq!(next().await, None);
    let done = p.sprint("Done", "2026-01-01", "2026-01-14").await;
    p.activate(done).await;
    p.w.sprints_unit()
        .close_sprint(&p.member_c(), p.name, done)
        .await
        .expect("close");
    assert_eq!(next().await, None, "only a closed one");
    let late = p.sprint("Late", "2026-08-01", "2026-08-14").await;
    assert_eq!(next().await, Some(late));
    let first = p.sprint("First", "2026-07-01", "2026-07-21").await;
    p.sprint("Tie", "2026-07-01", "2026-07-07").await;
    assert_eq!(next().await, Some(first), "the tie goes to the lowest id");
    let past = p.sprint("Past", "2026-06-01", "2026-06-07").await;
    assert_eq!(next().await, Some(past));
    p.activate(late).await;
    assert!(
        matches!(
            p.overview(&p.viewer_c()).await.sprint,
            OverviewSprint::Active(active) if active.sprint.id.get() == late
        ),
        "the active one comes before every planned one"
    );
}

/// FR-VIEW-114: the first 5 open Issues by ascending `id`, with the assignee if any, and the total
/// of all of them; no other kind and none closed.
#[tokio::test]
async fn fr_view_114_the_open_issues() {
    let p = Proj::new().await;
    p.wi("task", "Task").await;
    let closed = p.wi("issue", "Closed").await;
    p.close(closed).await;
    let read = async || p.overview(&p.viewer_c()).await.issues;
    assert_eq!(read().await, OpenIssues::default());
    let member = p.member.get();
    let mut expected = Vec::new();
    for n in 0..5 {
        let assignee = (n % 2 == 1).then_some(member);
        let id = p
            .wi_with("issue", "Issue", |i| {
                i.assignee = assignee.map(UserInput::from);
            })
            .await;
        expected.push((id, "issue", "Issue", assignee));
    }
    let five = read().await;
    assert_eq!(planning_rows(&five.items), expected);
    assert_eq!(five.total, 5);
    p.wi("issue", "Sixth").await;
    p.wi("issue", "Seventh").await;
    let seven = read().await;
    assert_eq!(planning_rows(&seven.items), expected);
    assert_eq!(seven.total, 7);
}

/// FR-VIEW-019, FR-VIEW-020: every reader is served; a caller without a role is refused, and an
/// unknown project is `NOT_FOUND`.
#[tokio::test]
async fn fr_view_020_project_overview_access() {
    let p = Proj::new().await;
    for caller in [p.viewer_c(), p.member_c(), p.owner_c(), p.admin_c()] {
        let overview = p.overview(&caller).await;
        assert_eq!(overview.sprint, OverviewSprint::None);
        assert_eq!(overview.issues, OpenIssues::default());
    }
    assert_role_refusal(
        p.w.views().project_overview(&p.outsider_c(), p.name).await,
        None,
        Role::Viewer,
    );
    for unknown in ["absent", "Not a name"] {
        assert_code(
            p.w.views().project_overview(&p.admin_c(), unknown).await,
            Code::NotFound,
        );
    }
}

// =============================================================================================
// Views: planning items (business-outputs.md; FR-SPR-030…037, FR-REL-027…030)
// =============================================================================================

/// The rows of a group as `(id, kind, title, assignee)`.
fn planning_rows(items: &[PlanningItem]) -> Vec<(u32, &'static str, &str, Option<u32>)> {
    items
        .iter()
        .map(|i| {
            (
                i.id.get(),
                i.kind.as_str(),
                i.title.as_str(),
                i.assignee.as_ref().map(|a| a.id.get()),
            )
        })
        .collect()
}

/// FR-SPR-030, FR-SPR-032, FR-REL-027, FR-WI-033: the groups of a Sprint and of a Release follow
/// the state and the presence of an assignee, never `starteddt`; every kind the target takes
/// counts, all but `epic` and `feature` in a Sprint (FR-SPR-011) and all but `issue` in a
/// Release (FR-REL-007); ascending id; a deactivated assignee is still one; the Work Items of no
/// target or of another are absent.
#[tokio::test]
async fn fr_spr_030_032_fr_rel_027_planning_items_by_group() {
    let p = Proj::new().await;
    let s = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let other = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    let r = p.release("R1", None).await;
    let member = p.member.get();
    let both = |i: &mut NewWorkItemInput| {
        i.sprint = Some(s.to_string());
        i.release = Some(r.to_string());
    };
    let epic = p
        .wi_with("epic", "Epic", |i| i.release = Some(r.to_string()))
        .await;
    let feature = p
        .wi_with("feature", "Feature", |i| {
            i.release = Some(r.to_string());
            i.assignee = Some(UserInput::from(member));
        })
        .await;
    let started = p
        .wi_with("task", "Started", |i| {
            both(i);
            i.starteddt = Some("2026-01-01T09:00:00Z".to_owned());
        })
        .await;
    let ongoing = p
        .wi_with("defect", "Ongoing", |i| {
            both(i);
            i.assignee = Some(UserInput::from(member));
        })
        .await;
    let done = p.wi_with("refactoring", "Done", both).await;
    let done_assigned = p
        .wi_with("spike", "Done, assigned", |i| {
            both(i);
            i.assignee = Some(UserInput::from(member));
        })
        .await;
    let issue = p
        .wi_with("issue", "Issue", |i| i.sprint = Some(s.to_string()))
        .await;
    let last = p.wi_with("userstory", "Last", both).await;
    p.wi("task", "In none").await;
    p.wi_with("task", "In another", |i| i.sprint = Some(other.to_string()))
        .await;
    // Closed in the other order: the order stays by id.
    p.close(done_assigned).await;
    p.close(done).await;
    p.w.deactivate(p.member).await;
    let completed = [
        (done, "refactoring", "Done", None),
        (done_assigned, "spike", "Done, assigned", Some(member)),
    ];
    for (target, unstarted, in_progress) in [
        (
            PlanningTarget::Sprint(SprintId::new(s)),
            vec![
                (started, "task", "Started", None),
                (issue, "issue", "Issue", None),
                (last, "userstory", "Last", None),
            ],
            vec![(ongoing, "defect", "Ongoing", Some(member))],
        ),
        (
            PlanningTarget::Release(ReleaseId::new(r)),
            vec![
                (epic, "epic", "Epic", None),
                (started, "task", "Started", None),
                (last, "userstory", "Last", None),
            ],
            vec![
                (feature, "feature", "Feature", Some(member)),
                (ongoing, "defect", "Ongoing", Some(member)),
            ],
        ),
    ] {
        let items =
            p.w.views()
                .planning_items(&p.viewer_c(), p.name, target)
                .await
                .expect("planning items");
        assert_eq!(planning_rows(&items.unstarted), unstarted, "{target:?}");
        assert_eq!(planning_rows(&items.ongoing), in_progress, "{target:?}");
        assert_eq!(planning_rows(&items.completed), completed, "{target:?}");
        // FR-SPR-034: 2 of 6 in the Sprint, 2 of 7 in the Release.
        let total = u32::try_from(2 + unstarted.len() + in_progress.len()).expect("total");
        assert_eq!(
            items.progress,
            Some(Progress {
                closed: 2,
                total,
                percent: if total == 6 { 33 } else { 28 }
            }),
            "{target:?}"
        );
        assert_eq!(items.open, total - 2, "{target:?}");
    }
}

/// FR-SPR-034 (sprints.md, acceptance criteria): an open User Story of the Sprint with two closed
/// Tasks that are not assigned to it counts as one Work Item, none closed.
#[tokio::test]
async fn fr_spr_034_planning_items_leave_out_unassigned_children() {
    let p = Proj::new().await;
    let s = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let story = p
        .wi_with("userstory", "Story", |i| i.sprint = Some(s.to_string()))
        .await;
    for title in ["T1", "T2"] {
        let task = p.child("task", title, story).await;
        p.close(task).await;
    }
    let items =
        p.w.views()
            .planning_items(
                &p.viewer_c(),
                p.name,
                PlanningTarget::Sprint(SprintId::new(s)),
            )
            .await
            .expect("planning items");
    assert_eq!(
        planning_rows(&items.unstarted),
        [(story, "userstory", "Story", None)]
    );
    assert_eq!((items.ongoing.len(), items.completed.len()), (0, 0));
    assert_eq!(
        items.progress,
        Some(Progress {
            closed: 0,
            total: 1,
            percent: 0
        })
    );
}

/// FR-SPR-031, FR-SPR-036, FR-REL-029: a target without a Work Item gives three empty groups; an
/// unknown one is `NOT_FOUND`; every reader is served and a caller without a role refused.
#[tokio::test]
async fn fr_spr_036_fr_rel_029_planning_items_empty_unknown_and_access() {
    let p = Proj::new().await;
    let sprint = PlanningTarget::Sprint(SprintId::new(
        p.sprint("S1", "2026-06-01", "2026-06-14").await,
    ));
    let release = PlanningTarget::Release(ReleaseId::new(p.release("R1", None).await));
    for target in [sprint, release] {
        for caller in [p.viewer_c(), p.member_c(), p.owner_c(), p.admin_c()] {
            assert_eq!(
                p.w.views()
                    .planning_items(&caller, p.name, target)
                    .await
                    .expect("served"),
                PlanningItems::default()
            );
        }
        assert_role_refusal(
            p.w.views()
                .planning_items(&p.outsider_c(), p.name, target)
                .await,
            None,
            Role::Viewer,
        );
    }
    for target in [
        PlanningTarget::Sprint(SprintId::new(999)),
        PlanningTarget::Release(ReleaseId::new(999)),
    ] {
        assert_code(
            p.w.views()
                .planning_items(&p.viewer_c(), p.name, target)
                .await,
            Code::NotFound,
        );
    }
}

// =============================================================================================
// Audit (audit.md; FR-AUD-010…012)
// =============================================================================================

/// The request of an audit log without a filter.
fn audit_input(
    order: Option<&str>,
    limit: Option<&str>,
    offset: Option<&str>,
) -> PlanningListInput {
    let mut input = PlanningListInput::default();
    input.page.order = order.map(str::to_owned);
    input.page.limit = limit.map(str::to_owned);
    input.page.offset = offset.map(str::to_owned);
    input
}

#[tokio::test]
async fn fr_aud_010_project_log_both_orders_with_actor() {
    let p = Proj::new().await;
    let a = p.wi("task", "A").await;
    let b = p.wi("task", "B").await;
    let unit = p.w.audit();
    let asc = unit
        .project_audit(&p.viewer_c(), p.name, &audit_input(Some("asc"), None, None))
        .await
        .expect("asc")
        .page;
    let ids: Vec<_> = asc.items.iter().map(|v| v.entry.entityid()).collect();
    assert_eq!(ids, vec![a, b]);
    assert_eq!(asc.items[0].user.id, p.member);
    assert_eq!(asc.items[0].user.display.as_deref(), Some("member"));
    let desc = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &audit_input(Some("desc"), None, None),
        )
        .await
        .expect("desc")
        .page;
    let ids: Vec<_> = desc.items.iter().map(|v| v.entry.entityid()).collect();
    assert_eq!(ids, vec![b, a]);
    // Paging: the total whatever the interval.
    let first = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &audit_input(Some("asc"), Some("1"), None),
        )
        .await
        .expect("page 1")
        .page;
    assert_eq!(first.items.len(), 1);
    assert_eq!((first.total, first.limit, first.offset), (2, 1, 0));
    let second = unit
        .project_audit(
            &p.viewer_c(),
            p.name,
            &audit_input(Some("asc"), Some("1"), Some("1")),
        )
        .await
        .expect("page 2")
        .page;
    assert_eq!(second.items[0].entry.entityid(), b);
    assert_eq!((second.total, second.offset), (2, 1));
    // A read token reads the project log (FR-AUD-012).
    let token = p.token_c(p.viewer).await;
    unit.project_audit(&token, p.name, &PlanningListInput::default())
        .await
        .expect("token reads");
    assert_role_refusal(
        unit.project_audit(&p.outsider_c(), p.name, &PlanningListInput::default())
            .await,
        None,
        Role::Viewer,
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
        .platform_audit(&p.admin_c(), &PlanningListInput::default())
        .await
        .expect("admin")
        .page;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].user.id, p.admin);
    assert_code(
        unit.platform_audit(&p.owner_c(), &PlanningListInput::default())
            .await,
        Code::Forbidden,
    );
    let token = p.token_c(p.admin).await;
    assert_code(
        unit.platform_audit(&token, &PlanningListInput::default())
            .await,
        Code::Forbidden,
    );
    // An offset beyond the end is an empty page with the true total (FR-PLT-025).
    let beyond = unit
        .platform_audit(&p.admin_c(), &audit_input(None, None, Some("16777216")))
        .await
        .expect("beyond the end")
        .page;
    assert_eq!((beyond.items.len(), beyond.total), (0, 1));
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
async fn d22_first_failure_stops_and_the_whole_summary_is_recorded() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    stray_project(&w, "gamma", ProjectState::Provisioning).await;
    let (capture, _guard) = capture();
    // Longer than the column: the data layer cuts it (its own tests).
    let message = "é".repeat(40_000);
    w.migrator.fail_next_step(MigrationStepError {
        database: SchemaTarget::Central,
        migration: 1,
        step: 0,
        step_kind: None,
        undone: None,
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
    assert_eq!(last_error, format!("step 0; {message}"));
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
        undone: Some(StepUndone::StatementReversed),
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
    assert!(
        failed.text.contains("transaction=statement_reversed"),
        "{}",
        failed.text
    );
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
async fn shutdown_closes_the_data_source() {
    let w = World::new();
    let m = w.maintenance(Duration::from_hours(48));
    assert!(!w.source.is_closed());
    m.shutdown().await;
    assert!(w.source.is_closed());
}

#[tokio::test]
async fn readiness_reports_a_failing_ping() {
    let w = World::with_catalogues(catalogue_of(1), catalogue_of(1));
    let m = w.maintenance(Duration::from_hours(48));
    m.startup().await.expect("startup");
    w.source.fail_next(DataError::PoolExhausted);
    assert_code(m.readiness().await, Code::PoolExhausted);
}

// =============================================================================================
// Refusal data of 2026-12-09 (FR-PLT-010; web-api.md Errors; testing.md Refusal data)
// =============================================================================================

/// FR-SPR-008, FR-SPR-009, FR-REL-005: the refusal names the active Sprint, or every open
/// Work Item assigned, ascending, and no closed one; nothing changes.
#[tokio::test]
async fn fr_spr_008_009_fr_rel_005_refusals_name_the_sprint_and_the_open_items() {
    use planner_business_contracts::error::ErrorExtension;
    use planner_domain::enums::SprintState;
    let p = Proj::new().await;
    let sprints = p.w.sprints_unit();
    let s1 = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let s2 = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    sprints
        .activate_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("activate S1");
    // FR-SPR-008: Sprint S2 refused, naming S1; S2 stays planned.
    let e = assert_code(
        sprints.activate_sprint(&p.member_c(), p.name, s2).await,
        Code::SprAlreadyActive,
    );
    assert_eq!(e.requirement(), Some("FR-SPR-008"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::ActiveSprint(u32::from(s1)))
    );
    let v = sprints
        .get_sprint(&p.member_c(), p.name, s2)
        .await
        .expect("S2");
    assert_eq!(v.sprint.state(), SprintState::Planned);
    // The active Sprint itself is an invalid transition, not a second active Sprint.
    assert_code(
        sprints.activate_sprint(&p.member_c(), p.name, s1).await,
        Code::SprInvalidTransition,
    );

    // FR-SPR-009: open #4 and #5 named, closed #6 not; S1 stays active.
    let t4 = p
        .wi_with("task", "T4", |i| i.sprint = Some(s1.to_string()))
        .await;
    let t5 = p
        .wi_with("task", "T5", |i| i.sprint = Some(s1.to_string()))
        .await;
    let t6 = p
        .wi_with("task", "T6", |i| i.sprint = Some(s1.to_string()))
        .await;
    p.close(t6).await;
    let e = assert_code(
        sprints.close_sprint(&p.member_c(), p.name, s1).await,
        Code::SprOpenItems,
    );
    assert_eq!(e.requirement(), Some("FR-SPR-009"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::OpenItems(vec![t4, t5]))
    );
    let v = sprints
        .get_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("S1");
    assert_eq!(v.sprint.state(), SprintState::Active);

    // FR-REL-005: open #2 and #3 named, closed #4 not; the Release stays unreleased.
    let releases = p.w.releases_unit();
    let r = p.release("1.0.0", None).await;
    let story = p
        .wi_with("userstory", "US", |i| i.release = Some(r.to_string()))
        .await;
    let task = p
        .wi_with("task", "T", |i| i.release = Some(r.to_string()))
        .await;
    let done = p
        .wi_with("task", "Done", |i| i.release = Some(r.to_string()))
        .await;
    p.close(done).await;
    let e = assert_code(
        releases
            .release_release(
                &p.member_c(),
                p.name,
                r,
                &ReleaseInput {
                    releaseddt: Some("2026-06-15".to_owned()),
                },
            )
            .await,
        Code::RelOpenItems,
    );
    assert_eq!(e.requirement(), Some("FR-REL-005"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::OpenItems(vec![story, task]))
    );
    let v = releases
        .get_release(&p.member_c(), p.name, r)
        .await
        .expect("release");
    assert!(v.release.releaseddt().is_none());
}

/// FR-CLS-002, FR-CLS-003, FR-CLS-006 and their card moves (FR-KBN-014): a refused reopen names
/// the closed parent, every closed Work Item the Issue blocks and no open one, or the closed
/// Sprint and the released Release (both members present, `None` for the one that does not
/// apply); the Work Item stays closed.
#[tokio::test]
async fn fr_cls_002_003_006_fr_kbn_014_reopen_refusals_carry_the_data_they_name() {
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();

    // FR-CLS-002: closed #11 under closed #10.
    let story = p.wi("userstory", "US").await;
    let task = p
        .wi_with("task", "T", |i| i.parent = Some(story.to_string()))
        .await;
    p.close(task).await;
    p.close(story).await;
    let e = assert_code(
        wi.reopen_work_item(&p.member_c(), p.name, task).await,
        Code::ClsParentClosed,
    );
    assert_eq!(e.requirement(), Some("FR-CLS-002"));
    assert_eq!(e.extension(), Some(&ErrorExtension::Parent(story)));
    // The create under a closed parent names it too (web-api.md Errors: on its problem always).
    let e = assert_code(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                kind: Some("task".into()),
                title: Some("Late".into()),
                desc: Some("About Late".into()),
                parent: Some(story.to_string()),
                ..Default::default()
            },
        )
        .await,
        Code::ClsParentClosed,
    );
    assert_eq!(e.extension(), Some(&ErrorExtension::Parent(story)));
    // FR-KBN-014: the card move out of `closed` names the same parent.
    let board = p.board("Main", vec![]).await;
    let refused = assert_code(
        p.w.boards_unit()
            .move_card(
                &p.member_c(),
                p.name,
                board.id.get(),
                &CardMoveInput {
                    wiid: Some(task.to_string()),
                    from: Some(col(&board, BoardColumnKind::Closed).get().to_string()),
                    to: Some(col(&board, BoardColumnKind::Open).get().to_string()),
                    ..Default::default()
                },
            )
            .await,
        Code::ClsParentClosed,
    );
    assert_eq!(refused.extension(), Some(&ErrorExtension::Parent(story)));

    // FR-CLS-003: closed Issue #20 blocks closed #21, #22 and open #23.
    let issue = p.wi("issue", "I").await;
    let t21 = p.wi("task", "T21").await;
    let t22 = p.wi("task", "T22").await;
    let t23 = p.wi("task", "T23").await;
    for blocked in [t22, t23, t21] {
        p.block(issue, blocked).await;
    }
    p.close(issue).await;
    p.close(t21).await;
    p.close(t22).await;
    let e = assert_code(
        wi.reopen_work_item(&p.member_c(), p.name, issue).await,
        Code::ClsBlocksClosedItem,
    );
    assert_eq!(e.requirement(), Some("FR-CLS-003"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::ClosedItems(vec![t21, t22]))
    );

    // FR-CLS-006: #30 in closed Sprint 2 and unreleased Release 5; #31 in closed Sprint 2 and
    // released Release 4.
    let sprint = p.sprint("S", "2026-06-01", "2026-06-14").await;
    let unreleased = p.release("1.0", None).await;
    let released = p.release("0.9", None).await;
    let t30 = p
        .wi_with("task", "T30", |i| {
            i.sprint = Some(sprint.to_string());
            i.release = Some(unreleased.to_string());
        })
        .await;
    let t31 = p
        .wi_with("task", "T31", |i| {
            i.sprint = Some(sprint.to_string());
            i.release = Some(released.to_string());
        })
        .await;
    p.close(t30).await;
    p.close(t31).await;
    let sprints = p.w.sprints_unit();
    sprints
        .activate_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("activate");
    sprints
        .close_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("close sprint");
    p.w.releases_unit()
        .release_release(
            &p.member_c(),
            p.name,
            released,
            &ReleaseInput {
                releaseddt: Some("2026-06-15".to_owned()),
            },
        )
        .await
        .expect("release");
    let e = assert_code(
        wi.reopen_work_item(&p.member_c(), p.name, t30).await,
        Code::ClsReopenFrozen,
    );
    assert_eq!(e.requirement(), Some("FR-CLS-006"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: Some(u32::from(sprint)),
            released_release: None,
        })
    );
    let e = assert_code(
        wi.reopen_work_item(&p.member_c(), p.name, t31).await,
        Code::ClsReopenFrozen,
    );
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: Some(u32::from(sprint)),
            released_release: Some(u32::from(released)),
        })
    );
    for id in [task, issue, t30, t31] {
        let d = wi
            .get_work_item(&p.member_c(), p.name, id)
            .await
            .expect("get");
        assert!(d.item.closeddt().is_some(), "#{id} stays closed");
    }
}

/// FR-KBN-025 (web-api.md Card order): `NOT_IN_COLUMN` names every named `wiid` not in the
/// column, `REPEATED` every card of the column named more than once, each ascending and without
/// repeats; a `wiid` outside the column is listed in `work_items` only; the order is kept.
#[tokio::test]
async fn fr_kbn_025_reorder_refusals_name_the_cards() {
    let p = Proj::new().await;
    let board = p.board("Main", vec![]).await;
    let bid = board.id.get();
    let open = col(&board, BoardColumnKind::Open);
    let w1 = p.wi("task", "1").await;
    let w2 = p.wi("task", "2").await;
    let w3 = p.wi("task", "3").await;
    let w7 = p.wi("task", "7").await;
    let w8 = p.wi("task", "8").await;
    p.close(w7).await;
    p.close(w8).await;
    let unit = p.w.boards_unit();
    let order = p.column(bid, open).await;
    let (unit, p) = (&unit, &p);
    let reorder = |wiids: Vec<u32>| async move {
        unit.reorder_column(
            &p.member_c(),
            p.name,
            bid,
            open.get(),
            &ColumnOrderInput {
                wiids: wiids.iter().map(ToString::to_string).collect(),
                ..ColumnOrderInput::default()
            },
        )
        .await
    };
    let e = assert_code(reorder(vec![w2, w8, w7]).await, Code::ValidationFailed);
    assert_eq!(e.errors().len(), 1);
    assert_eq!(
        (e.errors()[0].field.as_ref(), e.errors()[0].code),
        ("wiid", FieldCode::NotInColumn)
    );
    assert_eq!(e.errors()[0].requirement, "FR-KBN-025");
    assert_eq!(e.errors()[0].work_items, Some(vec![w7, w8]));
    assert_eq!(e.errors()[0].duplicates, None);
    let e = assert_code(reorder(vec![w3, w1, w3]).await, Code::ValidationFailed);
    assert_eq!(e.errors().len(), 1);
    assert_eq!(e.errors()[0].code, FieldCode::Repeated);
    assert_eq!(e.errors()[0].duplicates, Some(vec![w3]));
    assert_eq!(e.errors()[0].work_items, None);
    // Both at once, an outside id named twice (and one beyond the id range) in `work_items`
    // only.
    let e = assert_code(
        reorder(vec![w7, w2, w7, w2, 20_000_000]).await,
        Code::ValidationFailed,
    );
    assert_eq!(e.errors().len(), 2);
    assert_eq!(e.errors()[0].work_items, Some(vec![w7, 20_000_000]));
    assert_eq!(e.errors()[1].duplicates, Some(vec![w2]));
    assert_eq!(p.column(bid, open).await, order);
}

/// FR-ACC-024 (W18, web-api.md Role refusals): each refusal names the caller's role, or none,
/// and the least role for the operation on the object; a session administrator is never
/// refused; a project that does not exist is `NOT_FOUND`; a deactivated acting user's `FORBIDDEN`
/// carries neither requirement nor members.
#[tokio::test]
async fn fr_acc_024_role_refusals_name_the_role_and_the_least_role() {
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let comments = p.w.comments_unit();
    let item = p.wi("task", "T").await;
    let note = |text: &str| NewCommentInput {
        kind: Some("NOTE".into()),
        text: Some(text.into()),
    };
    let own = comments
        .create_comment(&p.member_c(), p.name, item, &note("mine"))
        .await
        .expect("member comment")
        .comment
        .id
        .get();
    let others = comments
        .create_comment(&p.owner_c(), p.name, item, &note("owner's"))
        .await
        .expect("owner comment")
        .comment
        .id
        .get();
    let edit = CommentPatch {
        text: Some(Some("edited".into())),
    };
    // A `member` editing another user's comment: `owner`.
    assert_role_refusal(
        comments
            .update_comment(&p.member_c(), p.name, others, &edit)
            .await,
        Some(Role::Member),
        Role::Owner,
    );
    assert_role_refusal(
        comments.delete_comment(&p.member_c(), p.name, others).await,
        Some(Role::Member),
        Role::Owner,
    );
    // A caller without a role: `member` for a comment of its own, `owner` otherwise, and for a
    // comment that does not exist (nothing about the project's objects).
    assert_role_refusal(
        comments
            .update_comment(&p.outsider_c(), p.name, others, &edit)
            .await,
        None,
        Role::Owner,
    );
    assert_role_refusal(
        comments
            .update_comment(&p.outsider_c(), p.name, 9_999, &edit)
            .await,
        None,
        Role::Owner,
    );
    assert_role_refusal(
        comments
            .edit_comment_form(&p.outsider_c(), p.name, 9_999)
            .await,
        None,
        Role::Owner,
    );
    assert_role_refusal(
        comments.get_comment(&p.outsider_c(), p.name, own).await,
        None,
        Role::Viewer,
    );
    // A `member` changing a board: `owner`.
    let board = p.board("Main", vec![]).await;
    assert_role_refusal(
        p.w.boards_unit()
            .update_board(
                &p.member_c(),
                p.name,
                board.id.get(),
                &BoardPatch {
                    name: Some(Some("Renamed".into())),
                    base: Some(Some(board.base())),
                    ..BoardPatch::default()
                },
            )
            .await,
        Some(Role::Member),
        Role::Owner,
    );
    // A token administrator without a role (FR-AUTH-046, OQ-117): `member` to create, `viewer`
    // to read; on the WEBSITE the administrator is never refused (BR-ACC-003).
    let token = p.token_c(p.admin).await;
    assert_role_refusal(
        wi.create_work_item(&token, p.name, &wi_input("task")).await,
        None,
        Role::Member,
    );
    assert_role_refusal(
        wi.get_work_item(&token, p.name, item).await,
        None,
        Role::Viewer,
    );
    wi.get_work_item(&p.admin_c(), p.name, item)
        .await
        .expect("session administrator");
    // A project that does not exist: NOT_FOUND, never a role refusal.
    let e = assert_code(
        wi.get_work_item(&token, "nosuch", item).await,
        Code::NotFound,
    );
    assert_eq!(e.extension(), None);
    // The author demoted to `viewer` edits its own comment: `member`.
    p.w.access()
        .update_member(
            &p.owner_c(),
            p.name,
            &UserInput::from(p.member.get()),
            &planner_business_contracts::dto::MemberPatch {
                role: Some(Some("viewer".into())),
            },
        )
        .await
        .expect("demote");
    assert_role_refusal(
        comments
            .update_comment(&p.member_c(), p.name, own, &edit)
            .await,
        Some(Role::Viewer),
        Role::Member,
    );
    assert_role_refusal(
        comments.edit_comment_form(&p.member_c(), p.name, own).await,
        Some(Role::Viewer),
        Role::Member,
    );
    // A deactivated acting user: FORBIDDEN without requirement or members.
    p.w.deactivate(p.viewer).await;
    let e = assert_code(
        wi.get_work_item(&p.viewer_c(), p.name, item).await,
        Code::Forbidden,
    );
    assert_eq!((e.requirement(), e.extension()), (None, None));
}

/// FR-PLT-010 refusal data of 2026-12-09 (testing.md Refusal data): FR-CLS-005 names the closed
/// parent; FR-WI-024 names the closed Sprint and the released Release, both present;
/// FR-SPR-020 / FR-REL-015 name the frozen source of a removal or move (also from a closed
/// Sprint to a closed one) and `None` for an assignment to a frozen target, as does each
/// Work Item refused in a bulk assignment; FR-SPR-021 / FR-REL-016 name every assigned Work Item, open and closed.
/// Nothing changes in any refusal.
#[tokio::test]
async fn fr_plt_010_refusals_of_2026_12_09_carry_the_data_they_name() {
    use planner_business_contracts::dto::BulkAssignmentInput;
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let wi = p.w.work_items_unit();
    let sprints = p.w.sprints_unit();
    let releases = p.w.releases_unit();
    let release_now = |id: u16| {
        let releases = &releases;
        let p = &p;
        async move {
            releases
                .release_release(
                    &p.member_c(),
                    p.name,
                    id,
                    &ReleaseInput {
                        releaseddt: Some("2026-06-15".to_owned()),
                    },
                )
                .await
                .expect("release");
        }
    };
    let close_sprint = |id: u16| {
        let sprints = &sprints;
        let p = &p;
        async move {
            sprints
                .activate_sprint(&p.member_c(), p.name, id)
                .await
                .expect("activate");
            sprints
                .close_sprint(&p.member_c(), p.name, id)
                .await
                .expect("close sprint");
        }
    };

    // FR-CLS-005: open #12, closed #10 given as its parent.
    let story = p.wi("userstory", "US").await;
    p.close(story).await;
    let task = p.wi("task", "T12").await;
    let e = assert_code(
        wi.update_work_item(
            &p.member_c(),
            p.name,
            task,
            &WorkItemPatch {
                parent: Some(Some(story.to_string())),
                ..WorkItemPatch::default()
            },
        )
        .await,
        Code::ClsNewParentClosed,
    );
    assert_eq!(e.requirement(), Some("FR-CLS-005"));
    assert_eq!(e.extension(), Some(&ErrorExtension::Parent(story)));

    // Sprints: s3 closed holding #t3 (closed) and #t3b; s4 planned; s5 closed and empty.
    let s3 = p.sprint("S3", "2026-06-01", "2026-06-14").await;
    let s4 = p.sprint("S4", "2026-06-15", "2026-06-28").await;
    let s5 = p.sprint("S5", "2026-07-01", "2026-07-14").await;
    let t3 = p
        .wi_with("task", "T3", |i| i.sprint = Some(s3.to_string()))
        .await;
    let t3b = p
        .wi_with("task", "T3b", |i| i.sprint = Some(s3.to_string()))
        .await;
    p.close(t3).await;
    p.close(t3b).await;
    close_sprint(s3).await;
    close_sprint(s5).await;
    let outsider = p.wi("task", "out").await;
    let frozen = |e: &planner_business_contracts::error::BusinessError, source: Option<u16>| {
        assert_eq!(e.requirement(), Some("FR-SPR-020"));
        assert_eq!(
            e.extension(),
            Some(&ErrorExtension::ClosedSprint(source.map(u32::from)))
        );
    };
    for (id, to, source) in [
        (t3, None, Some(s3)),
        (t3, Some(s4), Some(s3)),
        (t3, Some(s5), Some(s3)),
        (outsider, Some(s3), None),
    ] {
        let change = WorkItemPatch {
            sprint: Some(to.map(|id| id.to_string())),
            ..WorkItemPatch::default()
        };
        let e = assert_code(
            wi.update_work_item(&p.member_c(), p.name, id, &change)
                .await,
            Code::SprAssignmentFrozen,
        );
        frozen(&e, source);
    }
    let e = assert_code(
        wi.create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                kind: Some("task".into()),
                title: Some("Late".into()),
                desc: Some("Late".into()),
                sprint: Some(s3.to_string()),
                ..Default::default()
            },
        )
        .await,
        Code::SprAssignmentFrozen,
    );
    frozen(&e, None);
    // Bulk: the same refusal of each Work Item.
    let of_each = |result: planner_business_contracts::dto::BulkEditResult| {
        assert!(result.changed.is_empty() && result.unchanged.is_empty());
        let each: Vec<_> = result
            .refused
            .into_iter()
            .map(|r| (r.item.wiid, r.error))
            .collect();
        each
    };
    let named = BulkAssignmentInput {
        wiids: Some(vec![t3.to_string()]),
    };
    let refused = of_each(
        sprints
            .assign(&p.member_c(), p.name, s4, &named)
            .await
            .expect("each on its own"),
    );
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].0, t3);
    frozen(&refused[0].1, Some(s3));
    let named = BulkAssignmentInput {
        wiids: Some(vec![outsider.to_string(), t3.to_string()]),
    };
    let refused = of_each(
        sprints
            .assign(&p.member_c(), p.name, s5, &named)
            .await
            .expect("each on its own"),
    );
    assert_eq!(refused.len(), 2);
    assert_eq!(refused[0].0, outsider);
    frozen(&refused[0].1, None);
    assert_eq!(refused[1].0, t3);
    frozen(&refused[1].1, Some(s3));
    let named = BulkAssignmentInput {
        wiids: Some(vec![t3.to_string()]),
    };
    let refused = of_each(
        sprints
            .unassign(&p.member_c(), p.name, s3, &named)
            .await
            .expect("each on its own"),
    );
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].0, t3);
    frozen(&refused[0].1, Some(s3));

    // Releases: r3 released holding #r3t; r4 unreleased.
    let r3 = p.release("3.0", None).await;
    let r4 = p.release("4.0", None).await;
    let r3t = p
        .wi_with("task", "R3T", |i| i.release = Some(r3.to_string()))
        .await;
    p.close(r3t).await;
    release_now(r3).await;
    for (id, to, source) in [
        (r3t, None, Some(r3)),
        (r3t, Some(r4), Some(r3)),
        (outsider, Some(r3), None),
    ] {
        let change = WorkItemPatch {
            release: Some(to.map(|id| id.to_string())),
            ..WorkItemPatch::default()
        };
        let e = assert_code(
            wi.update_work_item(&p.member_c(), p.name, id, &change)
                .await,
            Code::RelAssignmentFrozen,
        );
        assert_eq!(e.requirement(), Some("FR-REL-015"));
        assert_eq!(
            e.extension(),
            Some(&ErrorExtension::ReleasedRelease(source.map(u32::from)))
        );
    }
    let named = BulkAssignmentInput {
        wiids: Some(vec![r3t.to_string()]),
    };
    let refused = of_each(
        releases
            .unassign(&p.member_c(), p.name, r3, &named)
            .await
            .expect("each on its own"),
    );
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].1.requirement(), Some("FR-REL-015"));
    assert_eq!(
        refused[0].1.extension(),
        Some(&ErrorExtension::ReleasedRelease(Some(u32::from(r3))))
    );

    // FR-WI-024: #t30 in closed s3 and unreleased r4; #t31 in closed s3 and released r3.
    let s6 = p.sprint("S6", "2026-08-01", "2026-08-14").await;
    let r5 = p.release("5.0", None).await;
    let r6 = p.release("6.0", None).await;
    let t30 = p
        .wi_with("task", "T30", |i| {
            i.sprint = Some(s6.to_string());
            i.release = Some(r5.to_string());
        })
        .await;
    let t31 = p
        .wi_with("task", "T31", |i| {
            i.sprint = Some(s6.to_string());
            i.release = Some(r6.to_string());
        })
        .await;
    let t32 = p
        .wi_with("task", "T32", |i| i.release = Some(r6.to_string()))
        .await;
    for id in [t30, t31, t32] {
        p.close(id).await;
    }
    close_sprint(s6).await;
    release_now(r6).await;
    for (id, closed_sprint, released_release) in [
        (t30, Some(s6), None),
        (t31, Some(s6), Some(r6)),
        (t32, None, Some(r6)),
    ] {
        let e = assert_code(
            wi.delete_work_item(&p.member_c(), p.name, id).await,
            Code::WiDeleteFrozen,
        );
        assert_eq!(e.requirement(), Some("FR-WI-024"));
        assert_eq!(
            e.extension(),
            Some(&ErrorExtension::Frozen {
                closed_sprint: closed_sprint.map(u32::from),
                released_release: released_release.map(u32::from),
            }),
            "#{id}"
        );
        wi.get_work_item(&p.member_c(), p.name, id)
            .await
            .expect("not deleted");
    }

    // FR-SPR-021 / FR-REL-016: open #4 and closed #5 assigned; both named, ascending.
    let s7 = p.sprint("S7", "2026-09-01", "2026-09-14").await;
    let r7 = p.release("7.0", None).await;
    let open = p
        .wi_with("task", "Open", |i| {
            i.sprint = Some(s7.to_string());
            i.release = Some(r7.to_string());
        })
        .await;
    let closed = p
        .wi_with("task", "Closed", |i| {
            i.sprint = Some(s7.to_string());
            i.release = Some(r7.to_string());
        })
        .await;
    p.close(closed).await;
    let e = assert_code(
        sprints.delete_sprint(&p.member_c(), p.name, s7).await,
        Code::SprHasItems,
    );
    assert_eq!(e.requirement(), Some("FR-SPR-021"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::AssignedItems(vec![open, closed]))
    );
    let e = assert_code(
        releases.delete_release(&p.member_c(), p.name, r7).await,
        Code::RelHasItems,
    );
    assert_eq!(e.requirement(), Some("FR-REL-016"));
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::AssignedItems(vec![open, closed]))
    );
    sprints
        .get_sprint(&p.member_c(), p.name, s7)
        .await
        .expect("sprint kept");
    releases
        .get_release(&p.member_c(), p.name, r7)
        .await
        .expect("release kept");
}

/// web-api.md Constraint refusal details (testing.md Refusal data): `SPR_ALREADY_ACTIVE`,
/// `SPR_HAS_ITEMS`, `REL_HAS_ITEMS` and `ACC_ALREADY_MEMBER` raised through their constraints,
/// by the repository write without the service check: each carries its own `detail`, no
/// extension member, and is logged at ERROR as a defect.
#[tokio::test]
async fn constraint_safety_nets_carry_no_member_and_are_logged_at_error() {
    use planner_business::internal::constraints::{Table, central, project};
    use planner_business::internal::tx_runner::{constraint_detail, map_data_error};
    use planner_data::capabilities::{IDeleteRepository, IUpdateRepository};
    use planner_domain::entities::NewProjectRole;
    use planner_domain::ids::{ReleaseId, SprintId};
    let p = Proj::new().await;
    let scope = ProjectName::new(p.name).expect("name");
    let s1 = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let s2 = p.sprint("S2", "2026-06-15", "2026-06-28").await;
    let r1 = p.release("1.0", None).await;
    p.wi_with("task", "T", |i| {
        i.sprint = Some(s1.to_string());
        i.release = Some(r1.to_string());
    })
    .await;
    p.w.sprints_unit()
        .activate_sprint(&p.member_c(), p.name, s1)
        .await
        .expect("activate");
    let mut second = IReadRepository::get(&p.w.sprints, None, &scope, &SprintId::new(s2))
        .await
        .expect("read")
        .expect("sprint");
    second.activate().expect("planned to active");
    let writes = [
        (
            IUpdateRepository::update(&p.w.sprints, None, &scope, &second)
                .await
                .map(|_| ()),
            Table::Project(project::Table::Sprints),
            Code::SprAlreadyActive,
        ),
        (
            IDeleteRepository::delete(&p.w.sprints, None, &scope, &SprintId::new(s1))
                .await
                .map(|_| ()),
            Table::Project(project::Table::Sprints),
            Code::SprHasItems,
        ),
        (
            IDeleteRepository::delete(&p.w.releases, None, &scope, &ReleaseId::new(r1))
                .await
                .map(|_| ()),
            Table::Project(project::Table::Releases),
            Code::RelHasItems,
        ),
        (
            ICreateRepository::create(
                &p.w.roles,
                None,
                &CentralScope,
                &NewProjectRole::new(p.id, p.viewer, Role::Member),
            )
            .await
            .map(|_| ()),
            Table::Central(central::Table::ProjectRoles),
            Code::AccAlreadyMember,
        ),
    ];
    for (write, table, code) in writes {
        let error = write.expect_err("the constraint refuses the write");
        let (capture, guard) = capture();
        let e = map_data_error(error, Some(table));
        drop(guard);
        assert_eq!(e.code(), code);
        assert_eq!(Some(e.detail()), constraint_detail(code), "{code}");
        assert_eq!(e.extension(), None, "{code}: no extension member");
        let errors = capture.errors();
        assert_eq!(errors.len(), 1, "{code}: {errors:?}");
        assert!(errors[0].text.contains(code.as_str()), "{:?}", errors[0]);
    }
}

// =============================================================================================
// Work Item assignee (work-items.md Assignee; FR-WI-027…038, FR-VIEW-039…045, FR-KBN-034,
// FR-ACC-026; rmp #217, #221)
// =============================================================================================

mod assignee {
    use planner_business_contracts::dto::{
        BoardReadInput, FilterInput, MemberPatch, NewWorkItemInput, UserInput, UserRef,
        WorkItemListInput, WorkItemPatch,
    };

    /// The assignee token of a filter (web-api.md W21): one user id, or no assignee.
    #[derive(Debug, Clone, Copy)]
    enum AssigneeInput {
        User(u32),
        Unassigned,
    }

    /// The filter holding the one token `assignee` `=` `assignee`.
    fn assignee_filter(assignee: AssigneeInput) -> FilterInput {
        let value = match assignee {
            AssigneeInput::User(id) => id.to_string(),
            AssigneeInput::Unassigned => "None".to_owned(),
        };
        FilterInput {
            pairs: vec![("assignee".to_owned(), value)],
        }
    }
    use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
    use planner_business_contracts::services::access::IAccessService as _;
    use planner_business_contracts::services::boards::IBoardService as _;
    use planner_business_contracts::services::views::IViewService as _;
    use planner_business_contracts::services::work_items::IWorkItemService as _;
    use planner_data::capabilities::{CentralScope, ICreateRepository};
    use planner_domain::entities::{AuditChange, AuditValue, NewUser};
    use planner_domain::enums::{AuditAction, ProjectAuditEntity, Role};
    use planner_domain::ids::UserId;
    use planner_domain::values::IdpSubject;

    use crate::support::{Proj, assert_code, assert_role_refusal};

    impl Proj {
        /// The assignee `PATCH` of `wi` as `caller`: `Some` assigns, `None` unassigns.
        async fn set_assignee(
            &self,
            caller: &planner_business_contracts::caller::Caller,
            wi: u32,
            user: Option<UserId>,
        ) -> Result<planner_business_contracts::dto::WorkItemDetail, BusinessError> {
            self.w
                .work_items_unit()
                .update_work_item(
                    caller,
                    self.name,
                    wi,
                    &WorkItemPatch {
                        assignee: Some(user.map(UserId::get).map(UserInput::from)),
                        ..WorkItemPatch::default()
                    },
                )
                .await
        }

        /// The assignee id of `wi`, read by the member.
        async fn assignee_of(&self, wi: u32) -> Option<UserId> {
            self.w
                .work_items_unit()
                .get_work_item(&self.member_c(), self.name, wi)
                .await
                .expect("get work item")
                .assignee
                .map(|a| a.id)
        }

        /// `(action, changes)` of the project log entries from `from` on.
        async fn changes_since(&self, from: usize) -> Vec<(AuditAction, Option<Vec<AuditChange>>)> {
            self.log().await[from..]
                .iter()
                .map(|e| (e.action(), e.changes().map(<[_]>::to_vec)))
                .collect()
        }

        /// The Work Item ids of the list under `assignee`, read by the viewer.
        async fn listed(&self, assignee: AssigneeInput) -> Result<Vec<u32>, BusinessError> {
            self.w
                .work_items_unit()
                .list_work_items(
                    &self.viewer_c(),
                    self.name,
                    &WorkItemListInput {
                        filter: assignee_filter(assignee),
                        ..WorkItemListInput::default()
                    },
                )
                .await
                .map(|view| view.page.items.iter().map(|v| v.item.id.get()).collect())
        }
    }

    /// The `assignee` change from `before` to `after` (FR-WI-036, FR-AUD-018).
    fn change(before: Option<UserId>, after: Option<UserId>) -> Vec<AuditChange> {
        let value = |v: Option<UserId>| v.map_or(AuditValue::Absent, |u| AuditValue::Id(u.get()));
        vec![AuditChange::values("assignee", value(before), value(after))]
    }

    /// Asserts `WI_ASSIGNEE_INELIGIBLE`, FR-WI-030, with `user_id` `user`.
    #[track_caller]
    fn assert_ineligible<T: std::fmt::Debug>(result: Result<T, BusinessError>, user: u32) {
        let error = assert_code(result, Code::WiAssigneeIneligible);
        assert_eq!(error.requirement(), Some("FR-WI-030"), "{error}");
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::UserId(user)),
            "{error}"
        );
    }

    /// Asserts `NOT_FOUND` with `requirement` and `user_id` `user`.
    #[track_caller]
    fn assert_no_user<T: std::fmt::Debug>(
        result: Result<T, BusinessError>,
        user: u32,
        requirement: &str,
    ) {
        let error = assert_code(result, Code::NotFound);
        assert_eq!(error.requirement(), Some(requirement), "{error}");
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::UserId(user)),
            "{error}"
        );
    }

    /// Asserts `NOT_FOUND`, FR-VIEW-045, naming the filter value `user` of `assignee`.
    fn assert_no_filter_user<T: std::fmt::Debug>(result: Result<T, BusinessError>, user: u32) {
        let error = assert_code(result, Code::NotFound);
        assert_eq!(error.requirement(), Some("FR-VIEW-045"), "{error}");
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::FilterValue {
                field: "assignee",
                value: user.to_string(),
            }),
            "{error}"
        );
    }

    /// A user profile with no name at all (shown as `User #<id>`, FR-IDN-031).
    async fn nameless(p: &Proj, subject: &str) -> UserId {
        let new = NewUser::from_idp(
            IdpSubject::new(subject).expect("subject"),
            None,
            None,
            false,
        );
        p.w.users
            .create(None, &CentralScope, &new)
            .await
            .expect("create user")
    }

    /// FR-WI-027, FR-WI-028, FR-WI-034, FR-WI-036: assign, reassign and unassign each append
    /// one `modify` entry listing `assignee` only; re-assigning the current eligible assignee
    /// and unassigning a Work Item without assignee are accepted with no entry.
    #[tokio::test]
    async fn fr_wi_028_034_036_assign_reassign_unassign_and_no_ops() {
        let p = Proj::new().await;
        let wi = p.wi("task", "Assigned").await;
        let from = p.log().await.len();
        let member = Some(p.member);
        let owner = Some(p.owner);
        let detail = p
            .set_assignee(&p.member_c(), wi, member)
            .await
            .expect("assign");
        assert_eq!(
            detail.assignee,
            Some(UserRef {
                id: p.member,
                display: Some("member".to_owned()),
            })
        );
        p.set_assignee(&p.member_c(), wi, owner)
            .await
            .expect("reassign");
        p.set_assignee(&p.member_c(), wi, None)
            .await
            .expect("unassign");
        assert_eq!(
            p.changes_since(from).await,
            [
                (AuditAction::Modify, Some(change(None, member))),
                (AuditAction::Modify, Some(change(member, owner))),
                (AuditAction::Modify, Some(change(owner, None))),
            ]
        );
        let from = p.log().await.len();
        p.set_assignee(&p.member_c(), wi, None)
            .await
            .expect("unassign without assignee");
        p.set_assignee(&p.member_c(), wi, member)
            .await
            .expect("assign");
        let assigned = p.log().await.len();
        let detail = p
            .set_assignee(&p.owner_c(), wi, member)
            .await
            .expect("the current assignee again");
        assert_eq!(detail.assignee.map(|a| a.id), member);
        assert_eq!(
            assigned,
            from + 1,
            "only the real assignment wrote an entry"
        );
        assert_eq!(p.log().await.len(), assigned, "no entry for the no-op");
    }

    /// FR-WI-029…032, FR-WI-038, FR-ACC-026: a `viewer` is refused for lack of permission
    /// whatever the user designated; a `member` assigning a `viewer`, a non-member, an
    /// administrator without a role or a deactivated user is refused `WI_ASSIGNEE_INELIGIBLE`,
    /// and an id of no user `NOT_FOUND` (FR-WI-031); creation follows the same rules, with one
    /// `create` entry and no `changes` when accepted, nothing created when refused.
    #[tokio::test]
    async fn fr_wi_029_to_032_038_refusals_precedence_and_creation() {
        let p = Proj::new().await;
        let gone = p.w.user("gone", false).await;
        p.w.role(p.id, gone, Role::Member).await;
        p.w.deactivate(gone).await;
        let wi = p.wi("task", "Free").await;
        let from = p.log().await.len();
        for user in [p.member, p.viewer, p.outsider, p.admin, gone] {
            assert_role_refusal(
                p.set_assignee(&p.viewer_c(), wi, Some(user)).await,
                Some(Role::Viewer),
                Role::Member,
            );
        }
        assert_role_refusal(
            p.set_assignee(&p.viewer_c(), wi, None).await,
            Some(Role::Viewer),
            Role::Member,
        );
        for user in [p.viewer, p.outsider, p.admin, gone] {
            assert_ineligible(
                p.set_assignee(&p.member_c(), wi, Some(user)).await,
                user.get(),
            );
        }
        let ids = p.w.work_items_unit();
        for user in [35, 0, 16_777_216] {
            assert_no_user(
                ids.update_work_item(
                    &p.member_c(),
                    p.name,
                    wi,
                    &WorkItemPatch {
                        assignee: Some(Some(UserInput::from(user))),
                        ..WorkItemPatch::default()
                    },
                )
                .await,
                user,
                "FR-WI-031",
            );
        }
        assert_eq!(p.assignee_of(wi).await, None);
        assert_eq!(p.log().await.len(), from, "no entry for a refusal");

        // FR-WI-038: creation with an assignee.
        let input = |user: u32| NewWorkItemInput {
            kind: Some("task".to_owned()),
            title: Some("T".to_owned()),
            desc: Some("D".to_owned()),
            assignee: Some(UserInput::from(user)),
            ..NewWorkItemInput::default()
        };
        let before =
            p.w.work_items_unit()
                .list_work_items(&p.member_c(), p.name, &WorkItemListInput::default())
                .await
                .expect("list")
                .page
                .items
                .len();
        assert_ineligible(
            ids.create_work_item(&p.member_c(), p.name, &input(p.viewer.get()))
                .await,
            p.viewer.get(),
        );
        assert_no_user(
            ids.create_work_item(&p.member_c(), p.name, &input(35))
                .await,
            35,
            "FR-WI-031",
        );
        assert_role_refusal(
            ids.create_work_item(&p.viewer_c(), p.name, &input(35))
                .await,
            Some(Role::Viewer),
            Role::Member,
        );
        let after = ids
            .list_work_items(&p.member_c(), p.name, &WorkItemListInput::default())
            .await
            .expect("list")
            .page
            .items
            .len();
        assert_eq!(after, before, "nothing created");
        assert_eq!(p.log().await.len(), from, "no entry");
        let created = ids
            .create_work_item(&p.member_c(), p.name, &input(p.owner.get()))
            .await
            .expect("create with an assignee");
        assert_eq!(created.assignee.map(|a| a.id), Some(p.owner));
        let entries = p.log().await;
        assert_eq!(entries.len(), from + 1, "one entry");
        let entry = entries.last().expect("entry");
        assert_eq!(
            (
                entry.action(),
                entry.entity(),
                entry.entityid(),
                entry.changes()
            ),
            (
                AuditAction::Create,
                ProjectAuditEntity::WorkItem,
                created.item.id.get(),
                None
            )
        );
    }

    /// FR-WI-033, FR-WI-034: the assignee stays when its role changes to `viewer` or it is
    /// removed from the project; re-assigning it is then refused, unassigning allowed.
    #[tokio::test]
    async fn fr_wi_033_034_assignee_kept_after_role_loss() {
        let p = Proj::new().await;
        let ana = p.w.user("ana", false).await;
        let bea = p.w.user("bea", false).await;
        p.w.role(p.id, ana, Role::Member).await;
        p.w.role(p.id, bea, Role::Member).await;
        let first = p
            .wi_with("task", "A", |i| {
                i.assignee = Some(UserInput::from(ana.get()));
            })
            .await;
        let second = p
            .wi_with("task", "B", |i| {
                i.assignee = Some(UserInput::from(bea.get()));
            })
            .await;
        let access = p.w.access();
        access
            .update_member(
                &p.owner_c(),
                p.name,
                &UserInput::from(ana.get()),
                &MemberPatch {
                    role: Some(Some("viewer".to_owned())),
                },
            )
            .await
            .expect("demote");
        access
            .remove_member(&p.owner_c(), p.name, &UserInput::from(bea.get()))
            .await
            .expect("remove");
        assert_eq!(p.assignee_of(first).await, Some(ana));
        assert_eq!(p.assignee_of(second).await, Some(bea));
        for (wi, user) in [(first, ana), (second, bea)] {
            assert_ineligible(
                p.set_assignee(&p.member_c(), wi, Some(user)).await,
                user.get(),
            );
            assert_eq!(p.assignee_of(wi).await, Some(user));
            p.set_assignee(&p.member_c(), wi, None)
                .await
                .expect("unassign");
            assert_eq!(p.assignee_of(wi).await, None);
        }
    }

    /// FR-VIEW-039, FR-VIEW-040, FR-VIEW-045, FR-KBN-034, FR-WI-030: the assignee filter of the
    /// list and the board (a former member included, an id of no user refused FR-VIEW-045 with
    /// `filter_value`; FR-VIEW-034 and FR-KBN-032 deprecated 2026-12-10); the filter options list
    /// every assignee, former members included, and the assignee options only the `owner` and
    /// `member` holders, both by name to display ignoring case, a nameless user as
    /// `User #<id>`.
    #[tokio::test]
    async fn fr_view_040_045_fr_kbn_034_assignee_filters_and_options() {
        let p = Proj::new().await;
        let zed = p.w.user("Zed", false).await;
        let ana = p.w.user("ana", false).await;
        let anon = nameless(&p, "sub-anon").await;
        for user in [zed, ana, anon] {
            p.w.role(p.id, user, Role::Member).await;
        }
        let z = p
            .wi_with("task", "Z", |i| {
                i.assignee = Some(UserInput::from(zed.get()));
            })
            .await;
        let a = p
            .wi_with("task", "A", |i| {
                i.assignee = Some(UserInput::from(ana.get()));
            })
            .await;
        let n = p
            .wi_with("task", "N", |i| {
                i.assignee = Some(UserInput::from(anon.get()));
            })
            .await;
        let free = p.wi("task", "Free").await;
        p.w.access()
            .remove_member(&p.owner_c(), p.name, &UserInput::from(zed.get()))
            .await
            .expect("remove");

        assert_eq!(
            p.listed(AssigneeInput::User(zed.get())).await.expect("zed"),
            [z]
        );
        assert_eq!(
            p.listed(AssigneeInput::User(ana.get())).await.expect("ana"),
            [a]
        );
        assert_eq!(
            p.listed(AssigneeInput::Unassigned).await.expect("none"),
            [free]
        );
        assert_no_filter_user(p.listed(AssigneeInput::User(35)).await, 35);
        // A user without any Work Item is no refusal: an empty list.
        assert!(
            p.listed(AssigneeInput::User(p.owner.get()))
                .await
                .expect("owner")
                .is_empty(),
            "a user without Work Items lists nothing"
        );

        let board = p.board("B", Vec::new()).await;
        let read =
            p.w.boards_unit()
                .get_board(
                    &p.viewer_c(),
                    p.name,
                    board.id.get(),
                    &BoardReadInput {
                        filter: assignee_filter(AssigneeInput::User(anon.get())),
                        ..BoardReadInput::default()
                    },
                )
                .await
                .expect("board");
        let cards: Vec<(u32, Option<UserRef>)> = read
            .columns
            .iter()
            .flat_map(|c| &c.cards.items)
            .map(|c| (c.item.id.get(), c.assignee.clone()))
            .collect();
        assert_eq!(
            cards,
            [(
                n,
                Some(UserRef {
                    id: anon,
                    display: None
                })
            )]
        );
        assert_no_filter_user(
            p.w.boards_unit()
                .get_board(
                    &p.viewer_c(),
                    p.name,
                    board.id.get(),
                    &BoardReadInput {
                        filter: assignee_filter(AssigneeInput::User(35)),
                        ..BoardReadInput::default()
                    },
                )
                .await,
            35,
        );

        // Filter options: ana, User #<anon>, Zed (former member) — lower-case order.
        let options =
            p.w.views()
                .filter_options(&p.viewer_c(), p.name)
                .await
                .expect("filter options");
        let mut want = [
            (ana, "ana".to_owned()),
            (anon, format!("user #{}", anon.get())),
            (zed, "zed".to_owned()),
        ];
        want.sort_by(|x, y| x.1.cmp(&y.1));
        assert_eq!(
            options.assignees.iter().map(|u| u.id).collect::<Vec<_>>(),
            want.iter().map(|w| w.0).collect::<Vec<_>>()
        );
        // Assignee options: the owner and member holders only (no viewer, no former member).
        let assignable =
            p.w.views()
                .assignee_options(&p.viewer_c(), p.name)
                .await
                .expect("assignee options");
        let mut want = [
            (p.owner, "owner".to_owned()),
            (p.member, "member".to_owned()),
            (ana, "ana".to_owned()),
            (anon, format!("user #{}", anon.get())),
        ];
        want.sort_by(|x, y| x.1.cmp(&y.1));
        assert_eq!(
            assignable.members.iter().map(|u| u.id).collect::<Vec<_>>(),
            want.iter().map(|w| w.0).collect::<Vec<_>>()
        );
    }
}

/// FR-VIEW-104, FR-CLI-018, FR-TAG-021: in a bulk edit the assignee is a user id or an e-mail address
/// and a tag its id or its written form, resolved after the permission check; one that names nothing
/// refuses the whole operation, named as given. An empty id is no change, an empty text is no user.
#[tokio::test]
async fn fr_view_104_a_bulk_edit_takes_the_designations_of_the_web_api() {
    use planner_business_contracts::dto::{BulkEditInput, NewTagInput, UserInput};
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let unit = p.w.work_items_unit();
    let task = p.wi("task", "T").await;
    let tag =
        p.w.tags_unit()
            .create_tag(
                &p.member_c(),
                p.name,
                &NewTagInput {
                    name: Some("prioridade".to_owned()),
                    value: Some("2-alta".to_owned()),
                    ..NewTagInput::default()
                },
            )
            .await
            .expect("tag")
            .id
            .get();
    let edit = async |caller: &planner_business_contracts::caller::Caller, input: BulkEditInput| {
        let input = BulkEditInput {
            wiids: vec![task.to_string()],
            ..input
        };
        unit.bulk_update_work_items(caller, p.name, &input).await
    };
    // The same tag by both designations is one tag.
    let both = BulkEditInput {
        add_tags: vec![tag.to_string(), "prioridade::2-alta".to_owned()],
        ..BulkEditInput::default()
    };
    let result = edit(&p.member_c(), both.clone()).await.expect("tagged");
    assert_eq!(result.changed.len(), 1);
    let result = edit(&p.member_c(), both).await.expect("again");
    assert_eq!((result.changed.len(), result.unchanged.len()), (0, 1));

    for (field, input) in [
        (
            "add_tags",
            BulkEditInput {
                add_tags: vec!["nope".to_owned(), tag.to_string(), "999".to_owned()],
                ..BulkEditInput::default()
            },
        ),
        (
            "remove_tags",
            BulkEditInput {
                remove_tags: vec!["nope".to_owned(), "999".to_owned(), "nope".to_owned()],
                ..BulkEditInput::default()
            },
        ),
    ] {
        let error = assert_code(edit(&p.member_c(), input.clone()).await, Code::NotFound);
        assert_eq!(error.requirement(), Some("FR-TAG-021"));
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::MissingReference {
                field,
                given: vec!["nope".to_owned(), "999".to_owned()],
            })
        );
        assert_role_refusal(
            edit(&p.viewer_c(), input).await,
            Some(Role::Viewer),
            Role::Member,
        );
    }

    let to = |user: &str| BulkEditInput {
        assignee: Some(Some(UserInput::IdOrEmail(user.to_owned()))),
        ..BulkEditInput::default()
    };
    let result = edit(&p.member_c(), to(&p.member.get().to_string())).await;
    assert_eq!(result.expect("by id").changed.len(), 1);
    let error = assert_code(
        edit(&p.member_c(), to("nobody@example.com")).await,
        Code::NotFound,
    );
    assert_eq!(error.requirement(), Some("FR-CLI-019"));
    assert_role_refusal(
        edit(&p.viewer_c(), to("nobody@example.com")).await,
        Some(Role::Viewer),
        Role::Member,
    );
    let error = assert_code(edit(&p.member_c(), to(" ")).await, Code::ValidationFailed);
    let fields: Vec<_> = error.errors().iter().map(|e| e.field.as_ref()).collect();
    assert_eq!(fields, ["assignee"]);
    let error = assert_code(
        edit(
            &p.member_c(),
            BulkEditInput {
                assignee: Some(Some(UserInput::Id(String::new()))),
                ..BulkEditInput::default()
            },
        )
        .await,
        Code::ValidationFailed,
    );
    let fields: Vec<_> = error.errors().iter().map(|e| e.field.as_ref()).collect();
    assert_eq!(fields, ["changes"]);
}

/// FR-VIEW-041, FR-VIEW-047: the `parent` suggestions for a text are the Work Items that the same
/// text selects as the free text of the filter; only `#` and digits is an id.
#[tokio::test]
async fn fr_view_041_the_parent_suggestions_are_those_of_the_free_text() {
    use planner_business_contracts::dto::{FilterValue, FilterView};
    let p = Proj::new().await;
    let mut all = Vec::new();
    for title in [
        "First",
        "Fix #abc",
        "Fix #+2",
        "Fix #",
        "Fix #2 again",
        "Sixth",
    ] {
        all.push(p.wi("userstory", title).await);
    }
    let last = *all.last().expect("the Work Items");
    let listed = async |q: &str| -> Vec<u32> {
        let input = WorkItemListInput {
            filter: FilterInput {
                pairs: vec![("search".to_owned(), q.to_owned())],
            },
            ..WorkItemListInput::default()
        };
        let unit = p.w.work_items_unit();
        let found = unit.list_work_items(&p.viewer_c(), p.name, &input).await;
        let views = found.expect("list").page.items;
        views.iter().map(|view| view.item.id.get()).collect()
    };
    let suggested = async |q: &str| -> Vec<u32> {
        let views = p.w.views();
        let found = views
            .filter_suggestions(
                &p.viewer_c(),
                p.name,
                FilterView::List,
                Some("parent"),
                Some("eq"),
                Some(q),
            )
            .await
            .expect("suggestions");
        let ids = found.values.iter().filter_map(|value| match value {
            FilterValue::WorkItem(id) => Some(id.get()),
            _ => None,
        });
        ids.collect()
    };
    for (q, want) in [
        (format!("#{last}"), vec![last]),
        (format!(" #{last} "), vec![last]),
        ("#abc".to_owned(), vec![all[1]]),
        ("#+2".to_owned(), vec![all[2]]),
        ("#".to_owned(), all[1..5].to_vec()),
        ("#2 ag".to_owned(), vec![all[4]]),
        ("#0".to_owned(), Vec::new()),
        ("#99999999999".to_owned(), Vec::new()),
        ("fix".to_owned(), all[1..5].to_vec()),
    ] {
        assert_eq!(listed(&q).await, want, "the list, {q:?}");
        assert_eq!(suggested(&q).await, want, "the suggestions, {q:?}");
    }
}

// =============================================================================================
// The tag list and the member list
// =============================================================================================

/// The tag list, read by the viewer.
async fn tag_list(p: &Proj, input: &PlanningListInput) -> TagListView {
    p.w.tags_unit()
        .list_tags(&p.viewer_c(), p.name, input)
        .await
        .expect("tags")
}

/// The ids of the page, its total and the counts `simple`, `scoped` and `all`.
fn tag_figures(view: &TagListView) -> (Vec<u16>, u32, [u32; 3]) {
    (
        view.page.items.iter().map(|tag| tag.id.get()).collect(),
        view.page.total,
        [view.simple, view.scoped, view.all],
    )
}

/// The tags `frontend`, `prioridade::1-critica`, `prioridade::2_alta` and `prioridade`.
async fn four_tags(p: &Proj) -> [u16; 4] {
    [
        p.tag("frontend", None).await,
        p.tag("prioridade", Some("1-critica")).await,
        p.tag("prioridade", Some("2_alta")).await,
        p.tag("prioridade", None).await,
    ]
}

/// BR-TAG-004, FR-TAG-022: the type and the free text over the written form, alone and together,
/// the total of the filtered list, and the counts under the filter without its type.
#[tokio::test]
async fn br_tag_004_the_tag_list_is_filtered_and_counted() {
    let p = Proj::new().await;
    let [front, one, two, plain] = four_tags(&p).await;
    let every = vec![front, plain, one, two];
    let by_id = format!("#{plain}");
    let padded = format!(" #000{plain} ");
    for (filter, ids, counts) in [
        (&[][..], every.clone(), [2, 2, 4]),
        (&[("type", "simple")], vec![front, plain], [2, 2, 4]),
        (&[("type", "scoped")], vec![one, two], [2, 2, 4]),
        // The same value given twice counts once.
        (
            &[("type", "scoped"), ("type", "scoped")],
            vec![one, two],
            [2, 2, 4],
        ),
        (
            &[("search", " PRIORIDADE ")],
            vec![plain, one, two],
            [1, 2, 3],
        ),
        (
            &[("search", " PRIORIDADE "), ("type", "scoped")],
            vec![one, two],
            [1, 2, 3],
        ),
        // Across the separator, and the separator alone.
        (&[("search", "prioridade::1")], vec![one], [0, 1, 1]),
        (&[("search", "e::2")], vec![two], [0, 1, 1]),
        (&[("search", "::")], vec![one, two], [0, 2, 2]),
        (&[("search", "Alta")], vec![two], [0, 1, 1]),
        (
            &[("search", "frontend"), ("type", "scoped")],
            vec![],
            [1, 0, 1],
        ),
        (&[("search", "_")], vec![two], [0, 1, 1]),
        (&[("search", "%")], vec![], [0, 0, 0]),
        (&[("search", "crítica")], vec![], [0, 0, 0]),
        (&[("search", by_id.as_str())], vec![plain], [1, 0, 1]),
        (&[("search", padded.as_str())], vec![plain], [1, 0, 1]),
        (&[("search", "#999")], vec![], [0, 0, 0]),
        (&[("search", "#65536")], vec![], [0, 0, 0]),
        (&[("search", "#99999999999999999999999")], vec![], [0, 0, 0]),
        (&[("search", " \t ")], every, [2, 2, 4]),
    ] {
        let view = tag_list(&p, &planning_input(filter)).await;
        let total = u32::try_from(ids.len()).expect("small");
        assert_eq!(tag_figures(&view), (ids, total, counts), "{filter:?}");
        assert_eq!(
            view.empty,
            (total == 0).then_some(EmptyPlanningList::Filter),
            "{filter:?}"
        );
    }
    let applied = tag_list(
        &p,
        &planning_input(&[("type", "scoped"), ("search", " PRIO ")]),
    )
    .await;
    assert_eq!(applied.tag_type, Some(TagType::Scoped));
    assert_eq!(applied.search.as_deref(), Some("PRIO"));
}

/// A user with the `name`, the `displayname` and the `email` given.
async fn person(
    p: &Proj,
    sub: &str,
    name: Option<&str>,
    display: Option<&str>,
    email: Option<&str>,
) -> u32 {
    let new = NewUser::from_idp(IdpSubject::new(sub).expect("subject"), name, email, false);
    let id =
        p.w.users
            .create(None, &CentralScope, &new)
            .await
            .expect("create user");
    if let Some(display) = display {
        let mut user = p.w.get_user(id).await;
        user.displayname = Some(Name200::new(display).expect("name"));
        p.w.users
            .update(None, &CentralScope, &user)
            .await
            .expect("update user");
    }
    id.get()
}

/// The project `team`, whose members are, in the order added: the owner `José Ribeiro`; the member
/// `ana`, whose `name` is `Maria Costa`; and a viewer without a name. The ids are in another order.
async fn team(p: &Proj) -> [u32; 3] {
    let ana = person(
        p,
        "a",
        Some("Maria Costa"),
        Some("ana"),
        Some("ana@example.com"),
    )
    .await;
    let jose = person(p, "j", Some("José Ribeiro"), None, None).await;
    let nameless = person(p, "n", None, None, Some("x_1@example.com")).await;
    let project = p.w.project("team").await;
    for (id, role) in [
        (jose, Role::Owner),
        (ana, Role::Member),
        (nameless, Role::Viewer),
    ] {
        p.w.role(project, UserId::new(id).expect("id"), role).await;
    }
    [jose, ana, nameless]
}

/// The member list of `team`, read by the administrator.
async fn member_list(p: &Proj, input: &PlanningListInput) -> MemberListView {
    p.w.access()
        .list_members(&p.admin_c(), "team", input)
        .await
        .expect("members")
}

/// The user ids of the page, its total and the counts `owner`, `member`, `viewer` and `all`.
fn member_figures(view: &MemberListView) -> (Vec<u32>, u32, [u32; 4]) {
    (
        view.page.items.iter().map(|m| m.user.id.get()).collect(),
        view.page.total,
        [view.owner, view.member, view.viewer, view.all],
    )
}

/// BR-ACC-004, FR-ACC-028: the role and the free text, over the name to display and the `email`
/// without letter case and accents, alone and together, and the counts under the filter without its
/// role. The order is that of the names to display.
#[tokio::test]
async fn br_acc_004_the_member_list_is_filtered_and_counted() {
    let p = Proj::new().await;
    let [jose, ana, nameless] = team(&p).await;
    let every = vec![ana, jose, nameless];
    let by_id = format!("#{nameless}");
    let shown = format!("User #{nameless}");
    let outsider = format!("#{}", p.outsider.get());
    for (filter, ids, counts) in [
        (&[][..], every.clone(), [1, 1, 1, 3]),
        (&[("role", "owner")], vec![jose], [1, 1, 1, 3]),
        (&[("role", "member")], vec![ana], [1, 1, 1, 3]),
        (&[("role", "viewer")], vec![nameless], [1, 1, 1, 3]),
        (&[("search", " JOSE ")], vec![jose], [1, 0, 0, 1]),
        (&[("search", "josé")], vec![jose], [1, 0, 0, 1]),
        (&[("search", "Ána")], vec![ana], [0, 1, 0, 1]),
        (&[("search", "example")], vec![ana, nameless], [0, 1, 1, 2]),
        (
            &[("search", "example"), ("role", "member")],
            vec![ana],
            [0, 1, 1, 2],
        ),
        (
            &[("search", "example"), ("role", "owner")],
            vec![],
            [0, 1, 1, 2],
        ),
        // The `name` behind a `displayname` is not shown, so not searched.
        (&[("search", "costa")], vec![], [0, 0, 0, 0]),
        (&[("search", "_")], vec![nameless], [0, 0, 1, 1]),
        (&[("search", "%")], vec![], [0, 0, 0, 0]),
        (&[("search", by_id.as_str())], vec![nameless], [0, 0, 1, 1]),
        (&[("search", shown.as_str())], vec![], [0, 0, 0, 0]),
        // A user of the platform who is not a member, and ids beyond the range.
        (&[("search", outsider.as_str())], vec![], [0, 0, 0, 0]),
        (&[("search", "#16777216")], vec![], [0, 0, 0, 0]),
        (&[("search", "#99999999999999999999")], vec![], [0, 0, 0, 0]),
        // No minimum length.
        (&[("search", "x")], vec![ana, nameless], [0, 1, 1, 2]),
        (&[("search", " ")], every, [1, 1, 1, 3]),
    ] {
        let view = member_list(&p, &planning_input(filter)).await;
        let total = u32::try_from(ids.len()).expect("small");
        assert_eq!(member_figures(&view), (ids, total, counts), "{filter:?}");
        assert_eq!(
            view.empty,
            (total == 0).then_some(EmptyPlanningList::Filter),
            "{filter:?}"
        );
    }
    let applied = member_list(
        &p,
        &planning_input(&[("role", "member"), ("search", " Ana ")]),
    )
    .await;
    assert_eq!(applied.role, Some(Role::Member));
    assert_eq!(applied.search.as_deref(), Some("Ana"));
}

/// FR-TAG-022, FR-ACC-028: the pages of the filtered lists in both orders, a page beyond the end
/// included; a change of role keeps the place of a member.
#[tokio::test]
async fn fr_acc_028_the_pages_of_the_tag_and_member_lists() {
    let p = Proj::new().await;
    let [_, one, two, plain] = four_tags(&p).await;
    let [jose, ana, nameless] = team(&p).await;
    let patch = MemberPatch {
        role: Some(Some("owner".into())),
    };
    p.w.access()
        .update_member(&p.admin_c(), "team", &UserInput::from(ana), &patch)
        .await
        .expect("a second owner");
    for (order, offset, tags, members) in [
        (None, "0", vec![plain, one], vec![ana, jose]),
        (Some("asc"), "2", vec![two], vec![nameless]),
        (Some("desc"), "0", vec![two, one], vec![nameless, jose]),
        (Some("desc"), "2", vec![plain], vec![ana]),
        (Some("asc"), "4", vec![], vec![]),
    ] {
        let asked = |filter: &[(&str, &str)]| {
            let mut input = planning_input(filter);
            input.page.limit = Some("2".to_owned());
            input.page.offset = Some(offset.to_owned());
            input.page.order = order.map(str::to_owned);
            input
        };
        let empty = tags.is_empty().then_some(EmptyPlanningList::Filter);
        let view = tag_list(&p, &asked(&[("search", "prioridade")])).await;
        assert_eq!(tag_figures(&view), (tags, 3, [1, 2, 3]));
        assert_eq!(view.empty, empty);
        let view = member_list(&p, &asked(&[])).await;
        assert_eq!(member_figures(&view), (members, 3, [2, 0, 1, 3]));
        assert_eq!(view.empty, empty);
        assert_eq!(view.page.limit, 2);
        assert_eq!(view.page.order.map(ListOrder::as_param), order);
    }
}

/// FR-ACC-028: by the name to display, letter case and accents ignored, equal names by user id; a
/// member without a name as `User #<id>`; `desc` is the exact reverse, and a new name moves the
/// member.
#[tokio::test]
async fn fr_acc_028_the_members_are_ordered_by_name() {
    let p = Proj::new().await;
    let project = p.w.project("team").await;
    let mut ids = Vec::new();
    for (sub, name, display) in [
        ("m1", Some("Álvaro"), None),
        ("m2", None, None),
        ("m3", Some("ana"), None),
        ("m4", Some("bruno"), None),
        ("m5", Some("Zita"), Some("Ana")),
        ("m6", Some("Vera"), None),
    ] {
        let id = person(&p, sub, name, display, None).await;
        ids.push(id);
    }
    // Added in the reverse order.
    for id in ids.iter().rev() {
        let id = UserId::new(*id).expect("id");
        p.w.role(project, id, Role::Viewer).await;
    }
    let of = |at: &[usize]| -> Vec<u32> { at.iter().map(|i| ids[*i]).collect() };
    let listed = async |order: &str| {
        let mut input = planning_input(&[]);
        input.page.order = Some(order.to_owned());
        member_figures(&member_list(&p, &input).await).0
    };
    assert_eq!(listed("asc").await, of(&[0, 2, 4, 3, 1, 5]));
    assert_eq!(listed("desc").await, of(&[5, 1, 3, 4, 2, 0]));
    let mut user = p.w.get_user(UserId::new(ids[0]).expect("id")).await;
    user.displayname = Some(Name200::new("Zé").expect("name"));
    p.w.users
        .update(None, &CentralScope, &user)
        .await
        .expect("a new name");
    assert_eq!(listed("asc").await, of(&[2, 4, 3, 1, 5, 0]));
}

/// FR-TAG-022: by `name`, then by `value`, each by code point: the written form does not order.
#[tokio::test]
async fn fr_tag_022_the_tags_are_ordered_by_name_and_value() {
    let p = Proj::new().await;
    for (name, value) in [
        ("ab", None),
        ("qa-x", None),
        ("qa", Some("b")),
        ("a", Some("z")),
        ("qa", Some("a")),
        ("qa", None),
    ] {
        p.tag(name, value).await;
    }
    let mut want = ["a::z", "ab", "qa", "qa::a", "qa::b", "qa-x"];
    for order in [None, Some("desc")] {
        let mut input = planning_input(&[]);
        input.page.order = order.map(str::to_owned);
        let view = tag_list(&p, &input).await;
        let written = view.page.items.iter().map(Tag::written);
        assert_eq!(written.collect::<Vec<_>>(), want, "{order:?}");
        want.reverse();
    }
}

/// Why the tag and the member lists are empty, as the other planning lists.
#[tokio::test]
async fn fr_tag_022_why_the_tag_and_member_lists_are_empty() {
    use planner_business_contracts::dto::EmptyPlanningList::{Filter, Project};
    let p = Proj::new().await;
    p.w.project("team").await;
    for (filter, empty) in [(&[][..], Project), (&[("search", "x")], Filter)] {
        let input = planning_input(filter);
        assert_eq!(tag_list(&p, &input).await.empty, Some(empty));
        assert_eq!(member_list(&p, &input).await.empty, Some(empty));
    }
    let simple = tag_list(&p, &planning_input(&[("type", "simple")])).await;
    assert_eq!(simple.empty, Some(Filter));
    p.tag("a", None).await;
    assert_eq!(tag_list(&p, &planning_input(&[])).await.empty, None);
}

/// FR-TAG-022, FR-ACC-028: the refusals of the two filters name the key and the value given, and
/// state the values accepted; the field of one list is unknown to the other.
#[tokio::test]
async fn fr_tag_022_the_refusals_of_the_tag_and_member_filters() {
    let p = Proj::new().await;
    let (tags, access) = (p.w.tags_unit(), p.w.access());
    let caller = p.viewer_c();
    let refused = async |filter: &[(&str, &str)]| {
        let input = planning_input(filter);
        let of_tags = tags.list_tags(&caller, p.name, &input).await;
        let of_members = access.list_members(&caller, p.name, &input).await;
        [
            (of_tags.expect_err("refused"), "FR-TAG-022"),
            (of_members.expect_err("refused"), "FR-ACC-028"),
        ]
        .map(|(error, requirement)| {
            assert_eq!(error.code(), Code::ValidationFailed, "{filter:?}");
            let entries: Vec<_> = error
                .errors()
                .iter()
                .map(|e| {
                    assert_eq!(e.requirement, requirement, "{filter:?}");
                    (e.field.to_string(), e.code, e.value.clone())
                })
                .collect();
            (entries, error.detail().to_owned())
        })
    };
    let entry = |field: &str, code: FieldCode, value: Option<&str>| {
        (field.to_owned(), code, value.map(str::to_owned))
    };
    for (field, own, values, wrong) in [
        ("type", 0, "simple, scoped", ["Scoped", "other", ""]),
        ("role", 1, "owner, member, viewer", ["Owner", "admin", ""]),
    ] {
        for value in wrong {
            let answers = refused(&[(field, value)]).await;
            let (entries, detail) = &answers[own];
            assert_eq!(
                *entries,
                [entry(field, FieldCode::Malformed, Some(value))],
                "{field} {value:?}"
            );
            assert!(detail.contains(values), "{detail}");
            let (entries, _) = &answers[1 - own];
            assert_eq!(*entries, [entry(field, FieldCode::UnknownField, None)]);
        }
        let (not, or) = (format!("not[{field}]"), format!("or[{field}]"));
        let input = [(not.as_str(), "x"), (or.as_str(), "y")];
        let (entries, _) = &refused(&input).await[own];
        assert_eq!(
            *entries,
            [
                entry(&not, FieldCode::OperatorNotAllowed, None),
                entry(&or, FieldCode::OperatorNotAllowed, None),
            ]
        );
    }
    let single = |field| entry(field, FieldCode::SingleValue, None);
    let [of_tags, _] = refused(&[
        ("type", "simple"),
        ("type", "scoped"),
        ("search", "a"),
        ("search", "b"),
    ])
    .await;
    assert_eq!(of_tags.0, [single("type"), single("search")]);
    let [_, of_members] = refused(&[("role", "owner"), ("role", "viewer")]).await;
    assert_eq!(of_members.0, [single("role")]);
    for key in ["state", "not[search]", "kind"] {
        for (entries, _) in refused(&[(key, "x")]).await {
            assert_eq!(entries, [entry(key, FieldCode::UnknownField, None)]);
        }
    }
}

/// FR-TAG-022, FR-ACC-028: every role reads the lists; the page is judged before the role, and the
/// role before the filter.
#[tokio::test]
async fn fr_tag_022_who_reads_the_tag_and_member_lists() {
    let p = Proj::new().await;
    let (tags, access) = (p.w.tags_unit(), p.w.access());
    let all = planning_input(&[]);
    for caller in [p.owner_c(), p.member_c(), p.viewer_c(), p.admin_c()] {
        let view = tags.list_tags(&caller, p.name, &all).await.expect("tags");
        assert_eq!(view.page.total, 0);
        let view = access
            .list_members(&caller, p.name, &all)
            .await
            .expect("members");
        assert_eq!(view.page.total, 3);
    }
    let outsider = p.outsider_c();
    let mut wrong = planning_input(&[("colour", "x")]);
    assert_role_refusal(
        tags.list_tags(&outsider, p.name, &wrong).await,
        None,
        Role::Viewer,
    );
    assert_role_refusal(
        access.list_members(&outsider, p.name, &wrong).await,
        None,
        Role::Viewer,
    );
    assert_code(
        tags.list_tags(&outsider, "nowhere", &all).await,
        Code::NotFound,
    );
    assert_code(
        access.list_members(&outsider, "nowhere", &all).await,
        Code::NotFound,
    );
    wrong.page.limit = Some("0".to_owned());
    assert_field(
        tags.list_tags(&outsider, p.name, &wrong).await,
        "limit",
        FieldCode::OutOfRange,
    );
    assert_field(
        access.list_members(&outsider, p.name, &wrong).await,
        "limit",
        FieldCode::OutOfRange,
    );
}

/// FR-ACC-030, FR-IDN-006: whether a member has a photo, in the list and in the answer of every
/// operation that returns a member.
#[tokio::test]
async fn fr_acc_030_a_member_tells_whether_it_has_a_photo() {
    let p = Proj::new().await;
    let access = p.w.access();
    let owner = p.owner_c();
    let mut row = p.w.get_user(p.outsider).await;
    row.photo = Some(PhotoKey::new([7; 16]));
    p.w.users
        .update(None, &CentralScope, &row)
        .await
        .expect("photo");
    let input = NewMemberInput {
        user: Some(UserInput::from(p.outsider.get())),
        role: Some("viewer".into()),
    };
    let added = access
        .add_member(&owner, p.name, &input)
        .await
        .expect("added");
    let patch = MemberPatch {
        role: Some(Some("member".into())),
    };
    let user = UserInput::from(p.outsider.get());
    let changed = access
        .update_member(&owner, p.name, &user, &patch)
        .await
        .expect("changed");
    let read = access
        .get_member(&owner, p.name, &user)
        .await
        .expect("read");
    assert!(added.has_photo && changed.has_photo);
    assert_eq!(read, changed);
    let list = access
        .list_members(&owner, p.name, &planning_input(&[]))
        .await
        .expect("members");
    // The list is ordered by name (FR-ACC-028), which is not what this test is about.
    let mut photos: Vec<_> = list
        .page
        .items
        .iter()
        .map(|m| (m.user.id, m.has_photo))
        .collect();
    let mut want = [
        (p.owner, false),
        (p.member, false),
        (p.viewer, false),
        (p.outsider, true),
    ];
    photos.sort_unstable();
    want.sort_unstable();
    assert_eq!(photos, want);
}

/// FR-ACC-033: one member is read by whoever may manage the membership; the project, the caller and
/// the user are refused as by the change of role.
#[tokio::test]
async fn fr_acc_033_one_member_is_read_with_the_refusals_of_its_change() {
    let p = Proj::new().await;
    let access = p.w.access();
    let member = UserInput::from(p.member.get());
    let entries = p.w.central_log().await.len();
    for caller in [p.owner_c(), p.admin_c()] {
        let read = access
            .get_member(&caller, p.name, &member)
            .await
            .expect("member");
        assert_eq!((read.user.id, read.role), (p.member, Role::Member));
        assert_eq!(read.user.display.as_deref(), Some("member"));
    }
    let patch = MemberPatch {
        role: Some(Some("viewer".into())),
    };
    let id = |id: u32| UserInput::from(id);
    let text = |text: &str| UserInput::IdOrEmail(text.to_owned());
    for (caller, project, user, code) in [
        (p.owner_c(), "nowhere", member.clone(), Code::NotFound),
        (p.owner_c(), "No Name", member.clone(), Code::NotFound),
        (p.member_c(), p.name, member.clone(), Code::Forbidden),
        (p.viewer_c(), p.name, id(0), Code::Forbidden),
        (p.outsider_c(), p.name, text("x@y"), Code::Forbidden),
        (p.owner_c(), p.name, id(p.outsider.get()), Code::NotFound),
        (p.owner_c(), p.name, id(999_999), Code::NotFound),
        (p.owner_c(), p.name, id(u32::MAX), Code::NotFound),
        (p.owner_c(), p.name, text("x@y"), Code::NotFound),
    ] {
        let read = access.get_member(&caller, project, &user).await;
        let changed = access.update_member(&caller, project, &user, &patch).await;
        assert_eq!(read, changed, "{project} {user:?}");
        assert_code(read, code);
    }
    assert_eq!(p.w.central_log().await.len(), entries, "nothing is written");
}

// =============================================================================================
// The lists of boards and of audit entries (BR-KBN-008, BR-AUD-003)
// =============================================================================================

/// The board list, read by the viewer.
async fn board_list(p: &Proj, input: &PlanningListInput) -> BoardListView {
    p.w.boards_unit()
        .list_boards(&p.viewer_c(), p.name, input)
        .await
        .expect("boards")
}

/// The ids of the page and its total.
fn board_figures(view: &BoardListView) -> (Vec<u16>, u32) {
    (
        view.page.items.iter().map(|b| b.id.get()).collect(),
        view.page.total,
    )
}

/// BR-KBN-008, FR-KBN-085: by name ignoring letter case, both ways, filtered by the text in the
/// name or by `#<id>`, in pages; each board with its columns and their tags.
#[tokio::test]
async fn br_kbn_008_the_board_list_is_filtered_and_ordered_by_name() {
    use EmptyPlanningList::{Filter, Project};
    let p = Proj::new().await;
    let none = board_list(&p, &planning_input(&[])).await;
    assert_eq!(
        (board_figures(&none), none.empty),
        ((vec![], 0), Some(Project))
    );
    let none = board_list(&p, &planning_input(&[("search", "x")])).await;
    assert_eq!(none.empty, Some(Filter));

    let (doing, review) = (p.tag("doing", None).await, p.tag("review", None).await);
    let team = p.board("team 50%", vec![review, doing]).await;
    let ops = p.board("Ops", vec![]).await;
    let delivery = p.board("delivery", vec![doing]).await;
    let second = p.board("Équipa 2", vec![]).await;
    let [team_id, ops_id, delivery_id, second_id] =
        [&team, &ops, &delivery, &second].map(|board| board.id.get());
    let by_id = format!("#{ops_id}");
    // Lower case by code point: `é` follows every ASCII letter.
    let every = vec![delivery_id, ops_id, team_id, second_id];
    for (search, found) in [
        ("", every.clone()),
        (" ", every.clone()),
        (" OPS ", vec![ops_id]),
        ("E", vec![delivery_id, team_id]),
        ("équipa", vec![second_id]),
        // As the board switcher: the accents count.
        ("equipa", vec![]),
        ("%", vec![team_id]),
        ("_", vec![]),
        (by_id.as_str(), vec![ops_id]),
        ("#0", vec![]),
        ("#99999999999999999999", vec![]),
        // The tags of the columns are not searched.
        ("doing", vec![]),
    ] {
        let view = board_list(&p, &planning_input(&[("search", search)])).await;
        let total = u32::try_from(found.len()).expect("small");
        assert_eq!(board_figures(&view), (found, total), "{search:?}");
        assert_eq!(view.empty, (total == 0).then_some(Filter), "{search:?}");
        let applied = Some(search.trim()).filter(|text| !text.is_empty());
        assert_eq!(view.search.as_deref(), applied);
    }

    for (order, offset, found) in [
        (None, "0", &every[..3]),
        (Some("asc"), "3", &every[3..]),
        (Some("desc"), "0", &[second_id, team_id, ops_id]),
        (Some("desc"), "3", &[delivery_id]),
        (Some("asc"), "4", &[]),
    ] {
        let mut input = planning_input(&[]);
        input.page.limit = Some("3".to_owned());
        input.page.offset = Some(offset.to_owned());
        input.page.order = order.map(str::to_owned);
        let view = board_list(&p, &input).await;
        assert_eq!(board_figures(&view), (found.to_vec(), 4), "{order:?}");
        assert_eq!(view.page.order.map(ListOrder::as_param), order);
        assert_eq!(view.empty, found.is_empty().then_some(Filter));
    }
    // The boards are given whole, each tag column with its tag, as when they were created.
    let view = board_list(&p, &planning_input(&[])).await;
    assert_eq!(view.page.items, [delivery, ops, team, second]);
}

/// FR-KBN-085: the refusals of the filter of the boards, the permission before them.
#[tokio::test]
async fn fr_kbn_085_the_refusals_of_the_board_list() {
    let p = Proj::new().await;
    let unit = p.w.boards_unit();
    for (filter, entries) in [
        (
            &[("search", "a"), ("search", "b")][..],
            vec![("search", FieldCode::SingleValue)],
        ),
        (
            &[("tag", "bug"), ("not[search]", "x")],
            vec![
                ("tag", FieldCode::UnknownField),
                ("not[search]", FieldCode::UnknownField),
            ],
        ),
    ] {
        let input = planning_input(filter);
        let error = unit
            .list_boards(&p.viewer_c(), p.name, &input)
            .await
            .expect_err("refused");
        assert_eq!(error.code(), Code::ValidationFailed);
        let got: Vec<_> = error
            .errors()
            .iter()
            .map(|e| {
                assert_eq!(e.requirement, "FR-KBN-085");
                (&*e.field, e.code)
            })
            .collect();
        assert_eq!(got, entries);
        assert_role_refusal(
            unit.list_boards(&p.outsider_c(), p.name, &input).await,
            None,
            Role::Viewer,
        );
    }
}

/// An entry of a log: its author, its action, its object and its instant.
fn entry_of<E: Copy>(
    user: UserId,
    action: AuditAction,
    entity: E,
    entityid: u32,
    createddt: &str,
) -> NewAuditEntry<E> {
    let changes = (action == AuditAction::Modify).then(|| vec![AuditChange::name_only("title")]);
    let device = DeviceId::new("GUI").expect("device");
    NewAuditEntry::new(
        UtcDateTimeMs::parse(&format!("{createddt}Z")).expect("an instant"),
        user,
        device,
        action,
        entity,
        entityid,
        changes,
    )
    .expect("entry")
}

/// The example of audit-log.md: `ana` creates Work Item #44, `José Ribeiro` modifies it, `ana`
/// creates Sprint #44 and `José Ribeiro` deletes comment #5, each on its own day around two midnights.
/// `José Ribeiro` is then deactivated, and holds no role in the project.
async fn four_entries(p: &Proj) {
    let ana = person(p, "ana", Some("ana"), None, Some("title@example.com")).await;
    let jose = person(p, "jose", None, Some("José Ribeiro"), None).await;
    let [ana, jose] = [ana, jose].map(|id| UserId::new(id).expect("id"));
    let name = ProjectName::new(p.name).expect("name");
    for (user, action, entity, id, createddt) in [
        (
            ana,
            AuditAction::Create,
            ProjectAuditEntity::WorkItem,
            44,
            "2026-12-28T23:59:59.999",
        ),
        (
            jose,
            AuditAction::Modify,
            ProjectAuditEntity::WorkItem,
            44,
            "2026-12-29T00:00:00.000",
        ),
        (
            ana,
            AuditAction::Create,
            ProjectAuditEntity::Sprint,
            44,
            "2026-12-30T23:59:59.999",
        ),
        (
            jose,
            AuditAction::Delete,
            ProjectAuditEntity::Comment,
            5,
            "2026-12-31T00:00:00.000",
        ),
    ] {
        let new = entry_of(user, action, entity, id, createddt);
        p.w.project_audit
            .create(None, &name, &new)
            .await
            .expect("entry");
    }
    p.w.deactivate(jose).await;
}

/// The ids of the page and the counts `create`, `modify`, `delete` and `all`.
fn audit_figures<E>(view: &AuditListView<E>) -> (Vec<u32>, [u32; 4])
where
    E: Copy,
{
    (
        view.page.items.iter().map(|v| v.entry.id.get()).collect(),
        [view.create, view.modify, view.delete, view.all],
    )
}

/// BR-AUD-003, FR-AUD-023: the action, the dates and the free text, alone and together, with the
/// counts under the dates and the text and without the action.
#[tokio::test]
async fn br_aud_003_the_project_audit_log_is_filtered_and_counted() {
    let p = Proj::new().await;
    four_entries(&p).await;
    let unit = p.w.audit();
    // The oldest first for a token.
    let caller = p.token_c(p.viewer).await;
    for (filter, ids, counts) in [
        (&[][..], vec![1, 2, 3, 4], [2, 1, 1, 4]),
        (&[("action", "modify")], vec![2], [2, 1, 1, 4]),
        (&[("search", "#44")], vec![1, 2, 3], [2, 1, 0, 3]),
        // A deactivated user without a role, letter case and accents ignored.
        (&[("search", "JOSE")], vec![2, 4], [0, 1, 1, 2]),
        (
            &[("search", " ana "), ("action", "create")],
            vec![1, 3],
            [2, 0, 0, 2],
        ),
        (
            &[("search", "ana"), ("action", "delete")],
            vec![],
            [2, 0, 0, 2],
        ),
        (&[("search", "#99")], vec![], [0, 0, 0, 0]),
        (&[("search", "#99999999999999999999")], vec![], [0, 0, 0, 0]),
        (&[("search", "xyz")], vec![], [0, 0, 0, 0]),
        // A changed field and an email are not searched.
        (&[("search", "title")], vec![], [0, 0, 0, 0]),
        (&[("search", " ")], vec![1, 2, 3, 4], [2, 1, 1, 4]),
        // Both days included in full.
        (
            &[("from", "2026-12-29"), ("to", "2026-12-30")],
            vec![2, 3],
            [1, 1, 0, 2],
        ),
        (&[("from", "2026-12-29")], vec![2, 3, 4], [1, 1, 1, 3]),
        (&[("to", "2026-12-28")], vec![1], [1, 0, 0, 1]),
        (
            &[("from", "2026-12-30"), ("to", "2026-12-30")],
            vec![3],
            [1, 0, 0, 1],
        ),
        (
            &[
                ("from", "2026-12-29"),
                ("to", "2026-12-31"),
                ("action", "delete"),
                ("search", "jos"),
            ],
            vec![4],
            [0, 1, 1, 2],
        ),
        (
            &[("from", "1000-01-01"), ("to", "9999-12-31")],
            vec![1, 2, 3, 4],
            [2, 1, 1, 4],
        ),
        (&[("from", "9999-12-31")], vec![], [0, 0, 0, 0]),
    ] {
        let view = unit
            .project_audit(&caller, p.name, &planning_input(filter))
            .await
            .expect("audit");
        let total = u32::try_from(ids.len()).expect("small");
        assert_eq!(audit_figures(&view), (ids, counts), "{filter:?}");
        assert_eq!(view.page.total, total, "{filter:?}");
        assert_eq!(
            view.empty,
            (total == 0).then_some(EmptyPlanningList::Filter),
            "{filter:?}"
        );
    }
    let applied = unit
        .project_audit(
            &caller,
            p.name,
            &planning_input(&[
                ("to", "2026-12-31"),
                ("search", " ana "),
                ("from", "2026-12-01"),
                ("action", "create"),
            ]),
        )
        .await
        .expect("audit");
    assert_eq!(applied.action, Some(AuditAction::Create));
    assert_eq!(applied.search.as_deref(), Some("ana"));
    let dates =
        [applied.from, applied.to].map(|date| date.map(planner_domain::time::UtcDate::format));
    assert_eq!(
        dates,
        [Some("2026-12-01".to_owned()), Some("2026-12-31".to_owned())]
    );
}

/// FR-AUD-023, FR-PLT-035: without an order, the newest first for a session, the WEBSITE, and the
/// oldest first for a token, the WEB API and the CLI, filtered or not and in pages; an order given is
/// kept for both. The view tells the order applied and the one given.
#[tokio::test]
async fn fr_aud_023_the_default_order_follows_the_interface() {
    let p = Proj::new().await;
    four_entries(&p).await;
    let unit = p.w.audit();
    let (session, token) = (p.viewer_c(), p.token_c(p.viewer).await);
    for (caller, given, applied, ids, filtered) in [
        (&session, None, ListOrder::Desc, [4, 3], [3, 2]),
        (&session, Some("asc"), ListOrder::Asc, [1, 2], [1, 2]),
        (&session, Some("desc"), ListOrder::Desc, [4, 3], [3, 2]),
        (&token, None, ListOrder::Asc, [1, 2], [1, 2]),
        (&token, Some("asc"), ListOrder::Asc, [1, 2], [1, 2]),
        (&token, Some("desc"), ListOrder::Desc, [4, 3], [3, 2]),
    ] {
        for (filter, ids) in [(&[][..], ids), (&[("search", "#44")], filtered)] {
            let mut input = planning_input(filter);
            input.page.limit = Some("2".to_owned());
            input.page.order = given.map(str::to_owned);
            let view = unit
                .project_audit(caller, p.name, &input)
                .await
                .expect("audit");
            assert_eq!(audit_figures(&view).0, ids, "{given:?}");
            assert_eq!(view.order, applied, "{given:?}");
            assert_eq!(view.page.order.map(ListOrder::as_param), given);
        }
    }
    p.w.access()
        .grant_admin(&p.admin_c(), p.member.get())
        .await
        .expect("grant");
    p.w.access()
        .grant_admin(&p.admin_c(), p.viewer.get())
        .await
        .expect("grant");
    let central = unit
        .platform_audit(&p.admin_c(), &PlanningListInput::default())
        .await
        .expect("central");
    assert_eq!(central.order, ListOrder::Desc);
    let ids = audit_figures(&central).0;
    assert!(ids[0] > ids[1], "{ids:?}");
}

/// BR-AUD-003: the central log under the same filter as that of a project, for an administrator.
#[tokio::test]
async fn br_aud_003_the_central_audit_log_is_filtered_and_counted() {
    let p = Proj::new().await;
    for (user, action, entity, id, createddt) in [
        (
            p.admin,
            AuditAction::Create,
            PlatformAuditEntity::Project,
            5,
            "2026-12-28T23:59:59.999",
        ),
        (
            p.owner,
            AuditAction::Create,
            PlatformAuditEntity::Token,
            5,
            "2026-12-29T00:00:00.000",
        ),
        (
            p.admin,
            AuditAction::Delete,
            PlatformAuditEntity::Role,
            7,
            "2026-12-30T10:00:00.000",
        ),
    ] {
        let new = entry_of(user, action, entity, id, createddt);
        p.w.central_audit
            .create(None, &CentralScope, &new)
            .await
            .expect("entry");
    }
    let unit = p.w.audit();
    for (filter, ids, counts) in [
        (&[][..], vec![3, 2, 1], [2, 0, 1, 3]),
        (&[("search", "#5")], vec![2, 1], [2, 0, 0, 2]),
        (&[("search", "Admin")], vec![3, 1], [1, 0, 1, 2]),
        (
            &[("search", "admin"), ("action", "delete")],
            vec![3],
            [1, 0, 1, 2],
        ),
        (&[("from", "2026-12-29")], vec![3, 2], [1, 0, 1, 2]),
        (
            &[("to", "2026-12-28"), ("action", "delete")],
            vec![],
            [1, 0, 0, 1],
        ),
    ] {
        let view = unit
            .platform_audit(&p.admin_c(), &planning_input(filter))
            .await
            .expect("audit");
        assert_eq!(audit_figures(&view), (ids, counts), "{filter:?}");
    }
    let wrong = planning_input(&[("action", "Create")]);
    for caller in [p.owner_c(), p.token_c(p.admin).await] {
        assert_code(unit.platform_audit(&caller, &wrong).await, Code::Forbidden);
    }
    assert_field(
        unit.platform_audit(&p.admin_c(), &wrong).await,
        "action",
        FieldCode::Malformed,
    );
}

/// FR-AUD-024, FR-PLT-037: each refusal of the filter names the field and the value, and states what
/// is accepted; the same for a session and for a token; the permission comes first.
#[tokio::test]
async fn fr_aud_024_the_refusals_of_the_audit_filter() {
    let p = Proj::new().await;
    let unit = p.w.audit();
    let callers = [p.viewer_c(), p.token_c(p.viewer).await];
    let malformed = |field, value| (field, FieldCode::Malformed, "FR-AUD-024", Some(value));
    let plain = |field, code| (field, code, "FR-AUD-024", None);
    for (filter, entries, stated) in [
        (
            &[("action", "Create")][..],
            vec![malformed("action", "Create")],
            "action is one of create, modify, delete",
        ),
        (
            &[("action", "")],
            vec![malformed("action", "")],
            "create, modify, delete",
        ),
        (
            &[("from", "2026-02-30")],
            vec![malformed("from", "2026-02-30")],
            "from is a date YYYY-MM-DD",
        ),
        (
            &[("to", "30/12/2026"), ("from", "")],
            vec![malformed("from", ""), malformed("to", "30/12/2026")],
            "to is a date YYYY-MM-DD",
        ),
        (
            &[("from", "0999-12-31")],
            vec![(
                "from",
                FieldCode::OutOfRange,
                "FR-PLT-037",
                Some("0999-12-31"),
            )],
            "from is a date",
        ),
        (
            &[("from", "2026-12-30"), ("to", "2026-12-29")],
            vec![
                (
                    "from",
                    FieldCode::EndBeforeStart,
                    "FR-AUD-024",
                    Some("2026-12-30"),
                ),
                (
                    "to",
                    FieldCode::EndBeforeStart,
                    "FR-AUD-024",
                    Some("2026-12-29"),
                ),
            ],
            "from is not later than to",
        ),
        (
            &[("from", "2026-12-29"), ("from", "2026-12-30")],
            vec![plain("from", FieldCode::SingleValue)],
            "",
        ),
        (
            &[("search", "a"), ("search", "b")],
            vec![plain("search", FieldCode::SingleValue)],
            "",
        ),
        (
            &[("not[from]", "2026-12-29")],
            vec![plain("not[from]", FieldCode::OperatorNotAllowed)],
            "",
        ),
        (
            &[("entity", "workitem")],
            vec![plain("entity", FieldCode::UnknownField)],
            "",
        ),
    ] {
        let input = planning_input(filter);
        for caller in &callers {
            let error = unit
                .project_audit(caller, p.name, &input)
                .await
                .expect_err("refused");
            assert_eq!(error.code(), Code::ValidationFailed, "{filter:?}");
            let got: Vec<_> = error
                .errors()
                .iter()
                .map(|e| (&*e.field, e.code, e.requirement, e.value.as_deref()))
                .collect();
            assert_eq!(got, entries, "{filter:?}");
            assert!(error.detail().contains(stated), "{}", error.detail());
        }
        assert_role_refusal(
            unit.project_audit(&p.outsider_c(), p.name, &input).await,
            None,
            Role::Viewer,
        );
    }
}

/// FR-AUD-025: why an audit log shows no entry: it has none, or none under the filter, the dates
/// alone included.
#[tokio::test]
async fn fr_aud_025_why_an_audit_log_is_empty() {
    use EmptyPlanningList::{Filter, Project};
    let p = Proj::new().await;
    let unit = p.w.audit();
    for (filter, empty) in [
        (&[][..], Project),
        (&[("action", "create")], Filter),
        (&[("from", "2026-01-01")], Filter),
        (&[("to", "2026-01-01")], Filter),
        (&[("search", "x")], Filter),
    ] {
        let view = unit
            .project_audit(&p.viewer_c(), p.name, &planning_input(filter))
            .await
            .expect("audit");
        assert_eq!(view.empty, Some(empty), "{filter:?}");
    }
    p.wi("task", "A").await;
    let mut beyond = planning_input(&[]);
    beyond.page.offset = Some("5".to_owned());
    let view = unit
        .project_audit(&p.viewer_c(), p.name, &beyond)
        .await
        .expect("audit");
    assert_eq!((view.page.total, view.empty), (1, Some(Filter)));
}
