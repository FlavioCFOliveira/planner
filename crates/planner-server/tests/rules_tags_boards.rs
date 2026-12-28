//! Rule tests of tags, comments and Kanban boards through the real server (testing.md ›
//! Integration tests, Rules and Board pages; tags.md, comments.md, kanban-boards.md; web-api.md ›
//! Business-rule codes, Board column pages; data-integrity-and-concurrency.md › Tag deletion,
//! Board card maintenance).
//!
//! The tests call the `IServices` the production container builds, against MariaDB; the
//! interface cases go over HTTP with a token. Stored card positions are read with the testkit
//! fixtures (`board_cards`). Every test name cites the requirements it proves.

#![allow(
    clippy::too_many_lines,
    reason = "a rule test walks its acceptance scenarios end to end"
)]

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod rules_support;
mod support;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::MemberPatch;
use planner_business_contracts::dto::{
    BoardBase, BoardPatch, BoardReadInput, BoardView, CardMoveInput, CardPageInput,
    ColumnOrderInput, ColumnPatch, ColumnPlaceInput, CommentPatch, CommentView, FilterInput,
    NewBoardInput, NewColumnInput, NewCommentInput, NewSprintInput, NewTagInput, TagPatch,
    UserInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::enums::BoardColumnKind;
use planner_testkit::clock::now;
use rules_support::{
    Env, PROJECT, assert_code, assert_field, assert_problem, json, keys, named, within,
};
use serde_json::{Value, json};
use support::{Method, TokenFixture};

// ---- helpers -------------------------------------------------------------------------------

fn tag_input(name: &str, value: Option<&str>) -> NewTagInput {
    NewTagInput {
        name: Some(name.to_owned()),
        value: value.map(str::to_owned),
        ..NewTagInput::default()
    }
}

async fn create_tag(env: &Env, input: &NewTagInput) -> Result<u16, BusinessError> {
    env.services()
        .tags()
        .create_tag(&env.member.caller, PROJECT, input)
        .await
        .map(|tag| tag.id.get())
}

async fn tag(env: &Env, name: &str) -> u16 {
    create_tag(env, &tag_input(name, None))
        .await
        .unwrap_or_else(|e| panic!("create tag {name}: {e}"))
}

async fn apply(env: &Env, wi: u32, tag: u16) {
    env.services()
        .work_items()
        .apply_tag(&env.member.caller, PROJECT, wi, &tag.to_string())
        .await
        .unwrap_or_else(|e| panic!("apply tag {tag} to {wi}: {e}"));
}

async fn tags_of(env: &Env, wi: u32) -> Vec<u16> {
    let mut tags: Vec<u16> = env.get(wi).await.tags.iter().map(|t| t.id.get()).collect();
    tags.sort_unstable();
    tags
}

async fn create_board(
    env: &Env,
    caller: &Caller,
    name: &str,
    tags: &[u16],
) -> Result<u16, BusinessError> {
    env.services()
        .boards()
        .create_board(
            caller,
            PROJECT,
            &NewBoardInput {
                name: Some(name.to_owned()),
                tags: tags.iter().map(ToString::to_string).collect(),
            },
        )
        .await
        .map(|board| board.id.get())
}

async fn board(env: &Env, name: &str, tags: &[u16]) -> u16 {
    create_board(env, &env.owner.caller, name, tags)
        .await
        .unwrap_or_else(|e| panic!("create board {name}: {e}"))
}

async fn view(env: &Env, board: u16, filter: &FilterInput) -> BoardView {
    let input = BoardReadInput {
        filter: filter.clone(),
        recent: Vec::new(),
    };
    env.services()
        .boards()
        .get_board(&env.member.caller, PROJECT, board, &input)
        .await
        .unwrap_or_else(|e| panic!("get board {board}: {e}"))
}

/// The column kinds of `board`, in order.
async fn columns(env: &Env, board: u16) -> Vec<BoardColumnKind> {
    view(env, board, &FilterInput::default())
        .await
        .columns
        .iter()
        .map(|c| c.kind)
        .collect()
}

/// The configuration of `board` as it is, which a change states (FR-KBN-083).
async fn base(env: &Env, board: u16) -> Option<Option<BoardBase>> {
    Some(Some(view(env, board, &FilterInput::default()).await.base()))
}

/// The column id of `kind` on `board`.
async fn column(env: &Env, board: u16, kind: BoardColumnKind) -> u16 {
    view(env, board, &FilterInput::default())
        .await
        .columns
        .iter()
        .find(|c| c.kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} column"))
        .id
        .get()
}

/// The Work Item ids of every column of `board` (first page), by column kind.
async fn contents(env: &Env, board: u16, filter: &FilterInput) -> Vec<(BoardColumnKind, Vec<u32>)> {
    view(env, board, filter)
        .await
        .columns
        .iter()
        .map(|c| {
            (
                c.kind,
                c.cards
                    .items
                    .iter()
                    .map(|card| card.item.id.get())
                    .collect(),
            )
        })
        .collect()
}

async fn cards_in(env: &Env, board: u16, kind: BoardColumnKind) -> Vec<u32> {
    contents(env, board, &FilterInput::default())
        .await
        .into_iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, ids)| ids)
        .expect("column present")
}

async fn move_card(
    env: &Env,
    caller: &Caller,
    board: u16,
    wi: u32,
    from: u16,
    to: u16,
) -> Result<(), BusinessError> {
    env.services()
        .boards()
        .move_card(
            caller,
            PROJECT,
            board,
            &CardMoveInput {
                wiid: Some(wi.to_string()),
                from: Some(from.to_string()),
                to: Some(to.to_string()),
                ..Default::default()
            },
        )
        .await
        .map(|_| ())
}

async fn reorder(env: &Env, board: u16, column: u16, wiids: &[u32]) -> Result<(), BusinessError> {
    env.services()
        .boards()
        .reorder_column(
            &env.member.caller,
            PROJECT,
            board,
            column,
            &ColumnOrderInput {
                wiids: wiids.iter().map(ToString::to_string).collect(),
                ..ColumnOrderInput::default()
            },
        )
        .await
        .map(|moved| assert_eq!(moved, None, "no card goes to an end"))
}

async fn positions(env: &Env, column: u16) -> Vec<(u32, u32)> {
    let mut fixtures = env.server.fixtures().await;
    let positions = fixtures.card_positions(PROJECT, column).await;
    fixtures.close().await;
    positions
}

async fn comment(
    env: &Env,
    caller: &Caller,
    wi: u32,
    kind: &str,
    text: &str,
) -> Result<CommentView, BusinessError> {
    env.services()
        .comments()
        .create_comment(
            caller,
            PROJECT,
            wi,
            &NewCommentInput {
                kind: Some(kind.to_owned()),
                text: Some(text.to_owned()),
            },
        )
        .await
}

async fn edit_comment(
    env: &Env,
    caller: &Caller,
    id: u32,
    text: Option<&str>,
) -> Result<CommentView, BusinessError> {
    env.services()
        .comments()
        .update_comment(
            caller,
            PROJECT,
            id,
            &CommentPatch {
                text: text.map(|text| Some(text.to_owned())),
            },
        )
        .await
}

const OPEN: BoardColumnKind = BoardColumnKind::Open;
const CLOSED: BoardColumnKind = BoardColumnKind::Closed;

fn tag_column(tag: u16) -> BoardColumnKind {
    BoardColumnKind::Tag(planner_domain::ids::TagId::new(tag))
}

// ---- tags ----------------------------------------------------------------------------------

/// FR-TAG-001…004, FR-TAG-007, FR-TAG-008, BR-TAG-002 / `TAG_DUPLICATE`: a second
/// `prioridade::1-critica` or `frontend` is refused, on creation and on edit; the simple tag
/// `prioridade` coexists with the scoped ones. FR-TAG-012: `Frontend` and `front end` are
/// refused. FR-TAG-013, FR-TAG-015: `#F00` is refused, `#ff0000` accepted and returned as
/// `#FF0000` (W4). FR-TAG-014: a 51-character name is refused, 50 accepted.
#[tokio::test(flavor = "multi_thread")]
async fn fr_tag_001_to_004_007_008_012_to_015_tag_values_and_uniqueness() {
    let env = Env::start().await;
    let frontend = tag(&env, "frontend").await;
    let critical = create_tag(&env, &tag_input("prioridade", Some("1-critica")))
        .await
        .expect("scoped tag");
    create_tag(&env, &tag_input("prioridade", Some("2-alta")))
        .await
        .expect("a second scoped tag of the same name");
    let error = assert_code(
        create_tag(&env, &tag_input("prioridade", Some("1-critica"))).await,
        Code::TagDuplicate,
    );
    assert_eq!(error.requirement(), Some("FR-TAG-007"));
    assert_code(
        create_tag(&env, &tag_input("frontend", None)).await,
        Code::TagDuplicate,
    );
    let simple = create_tag(&env, &tag_input("prioridade", None))
        .await
        .expect("FR-TAG-008: simple and scoped share the name");
    let collide = TagPatch {
        value: Some(Some("1-critica".to_owned())),
        ..TagPatch::default()
    };
    assert_code(
        env.services()
            .tags()
            .update_tag(&env.member.caller, PROJECT, &simple.to_string(), &collide)
            .await,
        Code::TagDuplicate,
    );

    for name in ["Frontend", "front end"] {
        assert_field(
            create_tag(&env, &tag_input(name, None)).await,
            "name",
            FieldCode::Malformed,
        );
    }
    let mut bad_colour = tag_input("red", None);
    bad_colour.color = Some("#F00".to_owned());
    assert_field(
        create_tag(&env, &bad_colour).await,
        "color",
        FieldCode::Malformed,
    );
    let mut colour = tag_input("red", None);
    colour.color = Some("#ff0000".to_owned());
    let red = create_tag(&env, &colour).await.expect("lower-case colour");
    assert_field(
        create_tag(&env, &tag_input(&"a".repeat(51), None)).await,
        "name",
        FieldCode::TooLong,
    );
    create_tag(&env, &tag_input(&"a".repeat(50), None))
        .await
        .expect("50 characters");
    assert_field(
        create_tag(&env, &tag_input("x", Some(&"b".repeat(51)))).await,
        "value",
        FieldCode::TooLong,
    );

    // Output over the WEB API: colour in upper case, scoped value separate from the name.
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let (status, body) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/tags/{red}"),
                &token,
            )
            .send()
            .await
            .expect("GET tag"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["color"], "#FF0000", "FR-TAG-015, W4: {body}");
    let (_, body) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/tags/{critical}"),
                &token,
            )
            .send()
            .await
            .expect("GET tag"),
    )
    .await;
    assert_eq!(
        (body["name"].as_str(), body["value"].as_str()),
        (Some("prioridade"), Some("1-critica"))
    );
    let (_, body) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/tags/{frontend}"),
                &token,
            )
            .send()
            .await
            .expect("GET tag"),
    )
    .await;
    assert!(body["value"].is_null(), "a simple tag has no value: {body}");

    env.stop().await;
}

/// FR-TAG-009, FR-KBN-017: a tag applied to two Work Items and defining a board column is
/// renamed: both keep it, the column remains. FR-TAG-010, FR-KBN-017, FR-KBN-004, FR-AUD-014: on
/// deletion it leaves both Work Items and the column goes; the Work Item left with no column tag
/// returns to `open`, the one with another column tag stays in that column; the audit holds
/// `delete` `tag`, `modify` `workitem` per Work Item and `modify` `board` per board.
#[tokio::test(flavor = "multi_thread")]
async fn fr_tag_009_010_fr_kbn_017_rename_and_delete_a_column_tag() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let first = env.wi("task", None).await;
    let second = env.wi("task", None).await;
    apply(&env, first, doing).await;
    apply(&env, second, doing).await;
    apply(&env, second, review).await;
    let delivery = board(&env, "Delivery", &[doing, review]).await;
    let other = board(&env, "Other", &[doing]).await;

    let rename = TagPatch {
        name: Some(Some("in-progress".to_owned())),
        ..TagPatch::default()
    };
    env.services()
        .tags()
        .update_tag(&env.member.caller, PROJECT, &doing.to_string(), &rename)
        .await
        .expect("rename");
    assert_eq!(tags_of(&env, first).await, [doing]);
    assert_eq!(tags_of(&env, second).await, [doing, review]);
    assert_eq!(
        columns(&env, delivery).await,
        [OPEN, tag_column(doing), tag_column(review), CLOSED]
    );
    assert_eq!(
        cards_in(&env, delivery, tag_column(doing)).await,
        [first, second]
    );

    let since = env.audit().await.len();
    env.services()
        .tags()
        .delete_tag(&env.member.caller, PROJECT, &doing.to_string())
        .await
        .expect("delete");
    assert_eq!(tags_of(&env, first).await.len(), 0);
    assert_eq!(tags_of(&env, second).await, [review]);
    assert_eq!(
        columns(&env, delivery).await,
        [OPEN, tag_column(review), CLOSED]
    );
    assert_eq!(columns(&env, other).await, [OPEN, CLOSED]);
    assert!(
        cards_in(&env, delivery, OPEN).await.contains(&first),
        "back to open"
    );
    assert!(
        !cards_in(&env, delivery, OPEN).await.contains(&second),
        "still under review"
    );
    assert_eq!(cards_in(&env, delivery, tag_column(review)).await, [second]);
    let mut expected = vec![
        ("delete", "tag", u32::from(doing)),
        ("modify", "workitem", first),
        ("modify", "workitem", second),
        ("modify", "board", u32::from(delivery)),
        ("modify", "board", u32::from(other)),
    ];
    expected.sort_unstable();
    assert_eq!(keys(&env.audit_after(since).await), expected);

    env.stop().await;
}

/// FR-TAG-011, FR-ACC-005: a `viewer` cannot create, edit, delete or apply a tag (403
/// `FORBIDDEN`); a `member` can.
#[tokio::test(flavor = "multi_thread")]
async fn fr_tag_011_viewer_cannot_manage_tags() {
    let env = Env::start().await;
    let tags = env.services().tags();
    let viewer = &env.viewer.caller;
    let doing = tag(&env, "doing").await;
    let wi = env.wi("task", None).await;
    assert_code(
        tags.create_tag(viewer, PROJECT, &tag_input("qa", None))
            .await,
        Code::Forbidden,
    );
    assert_code(
        tags.update_tag(viewer, PROJECT, &doing.to_string(), &TagPatch::default())
            .await,
        Code::Forbidden,
    );
    assert_code(
        tags.delete_tag(viewer, PROJECT, &doing.to_string()).await,
        Code::Forbidden,
    );
    assert_code(
        env.services()
            .work_items()
            .apply_tag(viewer, PROJECT, wi, &doing.to_string())
            .await,
        Code::Forbidden,
    );
    tags.get_tag(viewer, PROJECT, &doing.to_string())
        .await
        .expect("the viewer reads");
    env.stop().await;
}

// ---- comments ------------------------------------------------------------------------------

/// FR-CMT-002, FR-CMT-004, FR-CMT-011: a member's comment gets an id, `createddt` (UTC, now)
/// and `author` = that member; FR-CMT-013, FR-IDN-021: the author shows as the display name.
/// FR-CMT-005: no `kind` or no `text` is refused. FR-CMT-003, BR-CMT-001: the fifteen kinds are
/// accepted, any other is refused. FR-CMT-006, FR-CMT-008: the author edits, `editeddt` is set;
/// an `owner`'s edit leaves `author` unchanged. A PATCH without `text` changes nothing and writes
/// no audit entry; create and edit are audited with `entity` `comment`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_cmt_002_to_006_008_011_013_br_cmt_001_comment_lifecycle() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    let since = env.audit().await.len();
    let before = now();
    let created = comment(&env, &env.member.caller, wi, "PROGRESS", "did it")
        .await
        .expect("create");
    let after = now();
    assert_eq!(created.comment.author().get(), env.member.id, "FR-CMT-011");
    assert_eq!(created.comment.wiid().get(), wi, "FR-CMT-002");
    assert!(
        within(created.comment.createddt(), before, after),
        "FR-CMT-004"
    );
    assert!(created.comment.editeddt().is_none());
    assert_eq!(
        created.author.display.as_deref(),
        Some("Mario Member"),
        "FR-CMT-013"
    );
    let id = created.comment.id.get();

    for (kind, text, field) in [(None, Some("x"), "kind"), (Some("NOTE"), None, "text")] {
        let input = NewCommentInput {
            kind: kind.map(str::to_owned),
            text: text.map(str::to_owned),
        };
        assert_field(
            env.services()
                .comments()
                .create_comment(&env.member.caller, PROJECT, wi, &input)
                .await,
            field,
            FieldCode::Required,
        );
    }
    let kinds = [
        "HYPOTHESIS",
        "TEST",
        "FINDING",
        "DECISION",
        "PROGRESS",
        "UPDATE",
        "NOTE",
        "QUESTION",
        "FOLLOW-UP",
        "BLOCKER",
        "HANDOFF",
        "ASSUMPTION",
        "RISK",
        "REVIEW",
        "DEBT",
    ];
    let mut previous = id;
    for kind in kinds {
        let view = comment(&env, &env.member.caller, wi, kind, "text")
            .await
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert!(
            view.comment.id.get() > previous,
            "FR-CMT-004: increasing ids"
        );
        previous = view.comment.id.get();
    }
    for kind in ["COMMENT", "note", "TODO"] {
        assert_code(
            comment(&env, &env.member.caller, wi, kind, "text").await,
            Code::ValidationFailed,
        );
    }

    let before = now();
    let edited = edit_comment(&env, &env.member.caller, id, Some("did it twice"))
        .await
        .expect("edit");
    let after = now();
    assert_eq!(edited.comment.text().as_str(), "did it twice");
    let editeddt = edited.comment.editeddt().expect("FR-CMT-008");
    assert!(within(editeddt, before, after));
    let by_owner = edit_comment(&env, &env.owner.caller, id, Some("owner wording"))
        .await
        .expect("owner edit");
    assert_eq!(
        by_owner.comment.author().get(),
        env.member.id,
        "author unchanged"
    );

    let before_noop = env.audit().await.len();
    let unchanged = edit_comment(&env, &env.member.caller, id, None)
        .await
        .expect("no-op");
    assert_eq!(unchanged.comment.text().as_str(), "owner wording");
    assert_eq!(
        env.audit_after(before_noop).await.len(),
        0,
        "no-op: no audit entry"
    );

    let entries = env.audit_after(since).await;
    assert_eq!(entries[0].key(), ("create", "comment", id));
    assert_eq!(
        entries
            .iter()
            .filter(|e| e.key() == ("modify", "comment", id))
            .count(),
        2
    );
    assert_eq!(entries.len(), 1 + kinds.len() + 2, "{entries:?}");

    env.stop().await;
}

/// FR-CMT-006, FR-CMT-007, FR-CMT-010: a `member` cannot edit or delete another user's comment;
/// an `owner` deletes it; an administrator edits and deletes any comment; once the author's role
/// is `viewer`, the author can neither edit nor delete. Deletion is audited `delete` `comment`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_cmt_006_007_010_who_edits_and_deletes_comments() {
    let env = Env::start().await;
    let comments = env.services().comments();
    let wi = env.wi("task", None).await;
    let other = env.actor(named("member-2", "Mia Member")).await;
    env.add_member(other.id, "member").await;

    let theirs = comment(&env, &other.caller, wi, "NOTE", "theirs")
        .await
        .expect("create")
        .comment
        .id
        .get();
    assert_code(
        edit_comment(&env, &env.member.caller, theirs, Some("mine now")).await,
        Code::Forbidden,
    );
    assert_code(
        comments
            .delete_comment(&env.member.caller, PROJECT, theirs)
            .await,
        Code::Forbidden,
    );
    let since = env.audit().await.len();
    comments
        .delete_comment(&env.owner.caller, PROJECT, theirs)
        .await
        .expect("owner deletes");
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("delete", "comment", theirs)]
    );

    let by_member = comment(&env, &env.member.caller, wi, "NOTE", "x")
        .await
        .expect("create")
        .comment
        .id
        .get();
    edit_comment(&env, &env.admin.caller, by_member, Some("admin"))
        .await
        .expect("admin edits");
    comments
        .delete_comment(&env.admin.caller, PROJECT, by_member)
        .await
        .expect("admin deletes");

    let kept = comment(&env, &other.caller, wi, "NOTE", "kept")
        .await
        .expect("create")
        .comment
        .id
        .get();
    env.services()
        .access()
        .update_member(
            &env.owner.caller,
            PROJECT,
            &UserInput::from(other.id),
            &MemberPatch {
                role: Some(Some("viewer".to_owned())),
            },
        )
        .await
        .expect("demote");
    assert_code(
        edit_comment(&env, &other.caller, kept, Some("again")).await,
        Code::Forbidden,
    );
    assert_code(
        comments.delete_comment(&other.caller, PROJECT, kept).await,
        Code::Forbidden,
    );

    env.stop().await;
}

/// BR-CMT-002: comment kinds are a classification only: a Work Item with an open `QUESTION` and
/// an unanswered `HYPOTHESIS` closes. BR-CMT-003, FR-IDN-013: after its author is deactivated a
/// comment keeps its `author`.
#[tokio::test(flavor = "multi_thread")]
async fn br_cmt_002_003_kinds_enforce_nothing_and_authorship_survives_deactivation() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    comment(&env, &env.member.caller, wi, "QUESTION", "why?")
        .await
        .expect("question");
    comment(&env, &env.member.caller, wi, "HYPOTHESIS", "maybe")
        .await
        .expect("hypothesis");
    env.close(wi)
        .await
        .expect("BR-CMT-002: nothing to answer first");

    let leaving = env.actor(named("member-3", "Leo Leaving")).await;
    env.add_member(leaving.id, "member").await;
    let open = env.wi("task", None).await;
    let id = comment(&env, &leaving.caller, open, "NOTE", "mine")
        .await
        .expect("create")
        .comment
        .id
        .get();
    env.services()
        .identity()
        .deactivate_user(&env.admin.caller, leaving.id)
        .await
        .expect("deactivate");
    let view = env
        .services()
        .comments()
        .get_comment(&env.member.caller, PROJECT, id)
        .await
        .expect("read");
    assert_eq!(view.comment.author().get(), leaving.id);
    assert_eq!(view.author.id.get(), leaving.id);
    assert_eq!(view.author.display.as_deref(), Some("Leo Leaving"));
    env.stop().await;
}

// ---- boards --------------------------------------------------------------------------------

/// FR-KBN-001, FR-KBN-002, FR-KBN-003: boards have `open` first, their tag columns, `closed`
/// last. FR-KBN-004, FR-KBN-005, FR-KBN-006: `open` holds open Work Items with none of the
/// board's column tags (an unrelated tag does not count), a tag column every open Work Item with
/// its tag (one with two column tags in both), `closed` the closed ones. FR-KBN-016, FR-ACC-008:
/// a `member` cannot create, change or delete a board; an administrator can. FR-KBN-022 /
/// `KBN_NAME_TAKEN`: `Delivery`, `delivery`, `Versao` against `Delivery` and `Versão`, on creation
/// and rename; a board without a name is refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_001_to_006_016_022_board_columns_contents_and_configuration_rights() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let unrelated = tag(&env, "frontend").await;
    let plain = env.wi("task", None).await;
    let labelled = env.wi("task", None).await;
    apply(&env, labelled, unrelated).await;
    let busy = env.wi("task", None).await;
    apply(&env, busy, doing).await;
    let both = env.wi("defect", None).await;
    apply(&env, both, doing).await;
    apply(&env, both, review).await;
    let done = env.wi("task", None).await;
    apply(&env, done, doing).await;
    env.close(done).await.expect("close");

    let delivery = board(&env, "Delivery", &[doing, review]).await;
    board(&env, "Versão", &[]).await;
    assert_eq!(
        contents(&env, delivery, &FilterInput::default()).await,
        [
            (OPEN, vec![plain, labelled]),
            (tag_column(doing), vec![busy, both]),
            (tag_column(review), vec![both]),
            (CLOSED, vec![done]),
        ]
    );

    let member = &env.member.caller;
    assert_code(
        create_board(&env, member, "Mine", &[]).await,
        Code::Forbidden,
    );
    let patch = BoardPatch {
        tags: Some(vec![doing.to_string()]),
        base: base(&env, delivery).await,
        ..BoardPatch::default()
    };
    let boards = env.services().boards();
    assert_code(
        boards.update_board(member, PROJECT, delivery, &patch).await,
        Code::Forbidden,
    );
    assert_code(
        boards.delete_board(member, PROJECT, delivery).await,
        Code::Forbidden,
    );
    let admins = create_board(&env, &env.admin.caller, "Admins", &[review])
        .await
        .expect("administrator");

    for name in ["Delivery", "delivery", "Versao"] {
        let error = assert_code(
            create_board(&env, &env.owner.caller, name, &[]).await,
            Code::KbnNameTaken,
        );
        assert_eq!(error.requirement(), Some("FR-KBN-022"));
        let rename = BoardPatch {
            name: Some(Some(name.to_owned())),
            base: base(&env, admins).await,
            ..BoardPatch::default()
        };
        assert_code(
            boards
                .update_board(&env.owner.caller, PROJECT, admins, &rename)
                .await,
            Code::KbnNameTaken,
        );
    }
    let nameless = NewBoardInput {
        name: None,
        tags: Vec::new(),
    };
    assert_field(
        boards
            .create_board(&env.owner.caller, PROJECT, &nameless)
            .await,
        "name",
        FieldCode::Required,
    );
    boards
        .delete_board(&env.owner.caller, PROJECT, admins)
        .await
        .expect("owner deletes");

    env.stop().await;
}

/// FR-KBN-020 / `KBN_DUPLICATE_COLUMN`: two columns of one tag are refused, on creation and on
/// change. FR-KBN-023: the owner reorders the tag columns (`open`, `review`, `doing`, `closed`).
/// FR-KBN-024 / `KBN_TOO_MANY_COLUMNS`: 50 tag columns are accepted, a 51st is refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_020_023_024_column_configuration() {
    let env = Env::start().await;
    let boards = env.services().boards();
    let owner = &env.owner.caller;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let error = assert_code(
        create_board(&env, owner, "Twice", &[doing, doing]).await,
        Code::KbnDuplicateColumn,
    );
    assert_eq!(error.requirement(), Some("FR-KBN-020"));
    let delivery = board(&env, "Delivery", &[doing, review]).await;
    let twice = BoardPatch {
        tags: Some(vec![
            doing.to_string(),
            review.to_string(),
            doing.to_string(),
        ]),
        base: base(&env, delivery).await,
        ..BoardPatch::default()
    };
    assert_code(
        boards.update_board(owner, PROJECT, delivery, &twice).await,
        Code::KbnDuplicateColumn,
    );

    let swapped = BoardPatch {
        tags: Some(vec![review.to_string(), doing.to_string()]),
        base: base(&env, delivery).await,
        ..BoardPatch::default()
    };
    boards
        .update_board(owner, PROJECT, delivery, &swapped)
        .await
        .expect("reorder columns");
    assert_eq!(
        columns(&env, delivery).await,
        [OPEN, tag_column(review), tag_column(doing), CLOSED]
    );

    let mut many = Vec::new();
    for i in 0..51 {
        many.push(tag(&env, &format!("t{i:02}")).await);
    }
    let error = assert_code(
        create_board(&env, owner, "Wide", &many).await,
        Code::KbnTooManyColumns,
    );
    assert_eq!(error.requirement(), Some("FR-KBN-024"));
    let wide = board(&env, "Wide", &many[..50]).await;
    assert_eq!(columns(&env, wide).await.len(), 52);
    let add = BoardPatch {
        tags: Some(many.clone().iter().map(ToString::to_string).collect()),
        base: base(&env, wide).await,
        ..BoardPatch::default()
    };
    assert_code(
        boards.update_board(owner, PROJECT, wide, &add).await,
        Code::KbnTooManyColumns,
    );

    env.stop().await;
}

/// FR-KBN-068, FR-KBN-083 / `KBN_BOARD_CHANGED`: the configuration form opened before `qa` was
/// added is refused and changes nothing; after a WIP limit or a card move it is applied; a
/// change without a base is refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_068_083_a_stale_configuration_is_refused() {
    let env = Env::start().await;
    let boards = env.services().boards();
    let owner = &env.owner.caller;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let qa = tag(&env, "qa").await;
    let b = board(&env, "Delivery", &[doing]).await;
    let wi = env.wi("task", None).await;
    let save = |name: &str, base: &[u16], tags: &[u16]| BoardPatch {
        name: Some(Some(name.to_owned())),
        tags: Some(tags.iter().map(ToString::to_string).collect()),
        base: Some(Some(BoardBase {
            name: Some("Delivery".to_owned()),
            tags: Some(base.iter().map(ToString::to_string).collect()),
        })),
    };
    boards
        .add_column(
            owner,
            PROJECT,
            b,
            &NewColumnInput {
                tag: Some(qa.to_string()),
            },
        )
        .await
        .expect("another tab");
    let since = env.audit().await.len();
    let error = assert_code(
        boards
            .update_board(owner, PROJECT, b, &save("Mine", &[doing], &[doing, review]))
            .await,
        Code::KbnBoardChanged,
    );
    assert_eq!(error.requirement(), Some("FR-KBN-068"));
    assert_eq!(
        columns(&env, b).await,
        [OPEN, tag_column(doing), tag_column(qa), CLOSED]
    );
    assert_eq!(
        view(&env, b, &FilterInput::default()).await.name.as_str(),
        "Delivery"
    );
    assert_eq!(
        env.audit_after(since).await,
        Vec::<rules_support::Entry>::new()
    );

    let doing_col = column(&env, b, tag_column(doing)).await;
    let limit = ColumnPatch {
        wip_limit: Some(Some("2".to_owned())),
    };
    boards
        .set_wip_limit(owner, PROJECT, b, doing_col, &limit)
        .await
        .expect("limit");
    let open_col = column(&env, b, OPEN).await;
    move_card(&env, &env.member.caller, b, wi, open_col, doing_col)
        .await
        .expect("card move");
    boards
        .update_board(
            owner,
            PROJECT,
            b,
            &save("Mine", &[doing, qa], &[review, doing]),
        )
        .await
        .expect("no change of the board");
    assert_eq!(
        columns(&env, b).await,
        [OPEN, tag_column(review), tag_column(doing), CLOSED]
    );
    let whole = BoardPatch {
        tags: Some(vec![qa.to_string()]),
        ..BoardPatch::default()
    };
    assert_field(
        boards.update_board(owner, PROJECT, b, &whole).await,
        "base",
        FieldCode::Required,
    );
    assert_eq!(
        columns(&env, b).await,
        [OPEN, tag_column(review), tag_column(doing), CLOSED]
    );

    env.stop().await;
}

/// FR-KBN-083, FR-KBN-084, FR-PLT-034, over HTTP, WEBSITE and WEB API on one board. A `PATCH` of
/// `/api/v1` passes back the `base` of the board list or of the board read; a change of the
/// WEBSITE since then refuses it, and the other way round, with the same code and requirement; a
/// column added, moved or removed through one interface keeps the changes made through the other;
/// each refusal is the same on both.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_083_084_both_interfaces_protect_the_changes_of_the_other() {
    let env = Env::start().await;
    let http = env.server.client();
    let token = env.token(env.owner.id).await;
    let session = &env.owner.session;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let qa = tag(&env, "qa").await;
    let b = board(&env, "Delivery", &[doing, review]).await;
    let web = format!("/projects/{PROJECT}/boards/{b}");
    let api = format!("/api/v1{web}");
    let get = async |path: &str| {
        let (status, body) = json(
            http.api(Method::GET, path, &token)
                .send()
                .await
                .expect("GET"),
        )
        .await;
        assert_eq!(status.as_u16(), 200, "{body}");
        body
    };
    let send = async |method: Method, path: String, body: Option<Value>| {
        let mut request = http.api(method, &path, &token);
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        json(request.send().await.expect("api")).await
    };
    let form = async |method: Method, path: String, fields: &[(&str, &str)]| {
        let response = http
            .web_form(method, &path, session, fields)
            .header("hx-request", "true")
            .send()
            .await
            .expect("web");
        let status = response.status().as_u16();
        (status, response.text().await.expect("body"))
    };
    let names = |board: &Value| -> Vec<String> {
        board["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .filter_map(|c| c["tag"]["name"].as_str().map(str::to_owned))
            .collect()
    };
    let id_of = |board: &Value, name: &str| {
        board["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .find(|c| c["tag"]["name"] == name)
            .unwrap_or_else(|| panic!("no column {name}: {board}"))["id"]
            .as_u64()
            .expect("id")
    };

    // The board as an agent reads it, alone and in the list.
    let read = get(&api).await;
    let given = json!({"name": "Delivery", "tags": [doing, review]});
    assert_eq!(read["base"], given);
    let list = get(&format!("/api/v1/projects/{PROJECT}/boards")).await;
    assert_eq!(list["items"][0]["base"], given);

    // Someone adds `qa` on the WEBSITE: the replacement of the agent is refused.
    let qa_text = qa.to_string();
    let (status, text) = form(Method::POST, format!("{web}/columns"), &[("tag", &qa_text)]).await;
    assert_eq!(status, 200, "{text}");
    let replace = |base: &Value| json!({"tags": [review], "base": base});
    let (status, problem) = send(Method::PATCH, api.clone(), Some(replace(&read["base"]))).await;
    assert_problem(status, &problem, 409, "KBN_BOARD_CHANGED");
    assert_eq!(problem["requirement"], "FR-KBN-068");
    // Without the configuration: the refusal names it.
    let (status, problem) = send(Method::PATCH, api.clone(), Some(json!({"tags": []}))).await;
    assert_problem(status, &problem, 400, "VALIDATION_FAILED");
    let required = json!([{"field": "base", "code": "REQUIRED", "requirement": "FR-KBN-083"}]);
    assert_eq!(problem["errors"], required);
    let (status, text) = form(Method::PATCH, web.clone(), &[("name", "Mine")]).await;
    assert_eq!(status, 400, "{text}");
    assert!(text.contains("FR-KBN-083"), "{text}");
    assert_eq!(names(&get(&api).await), ["doing", "review", "qa"]);

    // The columns that the agent read before `qa`: each change keeps it (FR-KBN-084).
    let (doing_col, review_col) = (id_of(&read, "doing"), id_of(&read, "review"));
    let place = json!({"anchor": doing_col, "place": "before"});
    let (status, moved) = send(
        Method::PUT,
        format!("{api}/columns/{review_col}/place"),
        Some(place),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{moved}");
    assert_eq!(names(&moved), ["review", "doing", "qa"]);
    assert_eq!(moved["base"]["tags"], json!([review, doing, qa]));
    let own = json!({"anchor": review_col, "place": "before"});
    let (_, moved) = send(
        Method::PUT,
        format!("{api}/columns/{review_col}/place"),
        Some(own),
    )
    .await;
    assert_eq!(
        names(&moved),
        ["doing", "qa", "review"],
        "beside itself: last"
    );
    let column = format!("columns/{doing_col}");
    let (status, removed) = send(Method::DELETE, format!("{api}/{column}"), None).await;
    assert_eq!(status.as_u16(), 200, "{removed}");
    assert_eq!(names(&removed), ["qa", "review"]);

    // Gone: the same refusal on both, for the removal and for the move.
    let (status, problem) = send(Method::DELETE, format!("{api}/{column}"), None).await;
    assert_problem(status, &problem, 404, "NOT_FOUND");
    assert_eq!(problem["requirement"], "FR-KBN-070");
    let (status, text) = form(Method::DELETE, format!("{web}/{column}"), &[]).await;
    assert_eq!(status, 404, "{text}");
    assert!(text.contains("FR-KBN-070"), "{text}");
    // By written form, and refused for a tag already there or that does not exist.
    let add = async |tag: Value| {
        send(
            Method::POST,
            format!("{api}/columns"),
            Some(json!({"tag": tag})),
        )
        .await
    };
    let (status, added) = add(json!("doing")).await;
    assert_eq!(status.as_u16(), 200, "{added}");
    assert_eq!(names(&added), ["qa", "review", "doing"]);
    let (status, problem) = add(json!(doing)).await;
    assert_problem(status, &problem, 409, "KBN_DUPLICATE_COLUMN");
    let (status, problem) = add(json!("nosuch")).await;
    assert_problem(status, &problem, 404, "NOT_FOUND");
    assert_eq!(problem["missing_tags"], json!(["nosuch"]));

    // The form of the WEBSITE was opened before the agent saves: it is refused in turn.
    let (status, saved) = send(Method::PATCH, api.clone(), Some(replace(&added["base"]))).await;
    assert_eq!(status.as_u16(), 200, "{saved}");
    assert_eq!(names(&saved), ["review"]);
    let (doing_text, review_text) = (doing.to_string(), review.to_string());
    let stale = [
        ("name", "Mine"),
        ("columns", "1"),
        ("tag", &*qa_text),
        ("base", "1"),
        ("base_name", "Delivery"),
        ("base_tag", &*qa_text),
        ("base_tag", &*review_text),
        ("base_tag", &*doing_text),
    ];
    let (status, text) = form(Method::PATCH, web.clone(), &stale).await;
    assert_eq!(status, 409, "{text}");
    assert!(text.contains("KBN_BOARD_CHANGED"), "{text}");

    // FR-KBN-016: a `member` changes no column through the WEB API either.
    let member = env.token(env.member.id).await;
    for (method, path, body) in [
        (Method::PATCH, api.clone(), replace(&saved["base"])),
        (
            Method::POST,
            format!("{api}/columns"),
            json!({"tag": "nosuch"}),
        ),
        (Method::DELETE, format!("{api}/{column}"), Value::Null),
    ] {
        let mut request = http.api(method, &path, &member);
        if !body.is_null() {
            request = request
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        let (status, problem) = json(request.send().await.expect("api")).await;
        assert_problem(status, &problem, 403, "FORBIDDEN");
    }
    assert_eq!(get(&api).await["base"], saved["base"]);

    env.stop().await;
}

/// FR-KBN-047…049, FR-KBN-070: a drag, `Create list` and `Remove list` keep the changes made to
/// the other columns, their ids, card order and WIP limits; a missing neighbour sends the column
/// last; a missing column is refused; the position gap a tag deletion leaves is closed. One
/// `modify` `board` entry per change, none for a refusal. FR-KBN-016: `owner` or administrator.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_047_048_049_070_one_column_at_a_time() {
    let env = Env::start().await;
    let boards = env.services().boards();
    let owner = &env.owner.caller;
    let gap = tag(&env, "gap").await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let qa = tag(&env, "qa").await;
    let b = board(&env, "Delivery", &[gap, doing, review]).await;
    let first = env.wi("task", None).await;
    let second = env.wi("task", None).await;
    apply(&env, first, doing).await;
    apply(&env, second, doing).await;
    let doing_col = column(&env, b, tag_column(doing)).await;
    let review_col = column(&env, b, tag_column(review)).await;
    reorder(&env, b, doing_col, &[second, first])
        .await
        .expect("card order");
    let limit = ColumnPatch {
        wip_limit: Some(Some("2".to_owned())),
    };
    boards
        .set_wip_limit(owner, PROJECT, b, doing_col, &limit)
        .await
        .expect("limit");
    env.services()
        .tags()
        .delete_tag(owner, PROJECT, &gap.to_string())
        .await
        .expect("delete tag");
    let add = |tag: u16| NewColumnInput {
        tag: Some(tag.to_string()),
    };
    let place = |anchor: u16, place: &str| ColumnPlaceInput {
        anchor: Some(anchor.to_string()),
        place: Some(place.to_owned()),
    };

    let since = env.audit().await.len();
    boards
        .add_column(owner, PROJECT, b, &add(qa))
        .await
        .expect("Create list");
    assert_eq!(
        columns(&env, b).await,
        [
            OPEN,
            tag_column(doing),
            tag_column(review),
            tag_column(qa),
            CLOSED
        ],
        "after the last tag column, whatever the gap"
    );
    // A page that does not show `qa` drags `review` before `doing`.
    boards
        .place_column(owner, PROJECT, b, review_col, &place(doing_col, "before"))
        .await
        .expect("drag");
    assert_eq!(
        columns(&env, b).await,
        [
            OPEN,
            tag_column(review),
            tag_column(doing),
            tag_column(qa),
            CLOSED
        ]
    );
    let shown = view(&env, b, &FilterInput::default()).await;
    let kept = shown
        .columns
        .iter()
        .find(|c| c.kind == tag_column(doing))
        .expect("doing");
    assert_eq!(kept.id.get(), doing_col);
    assert_eq!(
        kept.wip_limit.map(planner_domain::values::WipLimit::get),
        Some(2)
    );
    assert_eq!(cards_in(&env, b, tag_column(doing)).await, [second, first]);
    boards
        .remove_column(&env.admin.caller, PROJECT, b, doing_col)
        .await
        .expect("Remove list");
    assert_eq!(
        columns(&env, b).await,
        [OPEN, tag_column(review), tag_column(qa), CLOSED]
    );
    assert_eq!(cards_in(&env, b, OPEN).await, [first, second]);
    assert_eq!(tags_of(&env, first).await, [doing], "FR-KBN-049");
    // The neighbour is gone: last.
    boards
        .place_column(owner, PROJECT, b, review_col, &place(doing_col, "before"))
        .await
        .expect("last");
    let last = [OPEN, tag_column(qa), tag_column(review), CLOSED];
    assert_eq!(columns(&env, b).await, last);
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "board", u32::from(b)); 4]
    );

    let since = env.audit().await.len();
    for refused in [
        boards.remove_column(owner, PROJECT, b, doing_col).await,
        boards
            .place_column(owner, PROJECT, b, doing_col, &place(review_col, "after"))
            .await,
    ] {
        let error = assert_code(refused, Code::NotFound);
        assert_eq!(error.requirement(), Some("FR-KBN-070"));
        assert_eq!(error.detail(), "The column is no longer on the board.");
    }
    for fixed in [OPEN, CLOSED] {
        let fixed = column(&env, b, fixed).await;
        assert_field(
            boards.remove_column(owner, PROJECT, b, fixed).await,
            "column",
            FieldCode::NotSettable,
        );
    }
    assert_code(
        boards.add_column(owner, PROJECT, b, &add(qa)).await,
        Code::KbnDuplicateColumn,
    );
    assert_code(
        boards.add_column(owner, PROJECT, b, &add(gap)).await,
        Code::NotFound,
    );
    assert_field(
        boards
            .add_column(owner, PROJECT, b, &NewColumnInput::default())
            .await,
        "tags",
        FieldCode::Required,
    );
    for refused in [
        boards
            .add_column(&env.member.caller, PROJECT, b, &add(doing))
            .await,
        boards
            .remove_column(&env.member.caller, PROJECT, b, review_col)
            .await,
        boards
            .place_column(
                &env.member.caller,
                PROJECT,
                b,
                review_col,
                &place(review_col, "after"),
            )
            .await,
    ] {
        assert_code(refused, Code::Forbidden);
    }
    let mut many = Vec::new();
    for i in 0..50 {
        many.push(tag(&env, &format!("t{i:02}")).await);
    }
    let wide = board(&env, "Wide", &many).await;
    let error = assert_code(
        boards.add_column(owner, PROJECT, wide, &add(qa)).await,
        Code::KbnTooManyColumns,
    );
    assert_eq!(error.requirement(), Some("FR-KBN-024"));
    assert_eq!(columns(&env, b).await, last);
    assert!(
        env.audit_after(since)
            .await
            .iter()
            .all(|e| e.action == "create"),
        "no entry for a refusal"
    );

    env.stop().await;
}

/// UC-KBN-001, FR-KBN-007…012, BR-KBN-001, BR-KBN-002 (GitLab board moves): `doing` → `review`
/// swaps the tags; `open` → `doing` adds `doing`; `review` → `open` removes `review`; `doing` →
/// `closed` removes `doing` and closes (`closeddt` now); `closed` → `review` reopens and adds
/// `review`. FR-KBN-019: a move keeps every other tag, those of other columns included.
/// BR-KBN-003: a closed Work Item still tagged `review`, moved to `open`, appears under
/// `review`. FR-AUD-014: each move is one `modify` `workitem` entry; a move to the same column
/// changes nothing; a card not in `from` is `VALIDATION_FAILED`, `NOT_IN_COLUMN` on `from`
/// naming the card, and the Work Item keeps its tags and stays open (FR-KBN-031, W19).
#[tokio::test(flavor = "multi_thread")]
async fn uc_kbn_001_fr_kbn_007_to_012_019_br_kbn_001_003_moves() {
    let env = Env::start().await;
    let member = &env.member.caller;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let extra = tag(&env, "frontend").await;
    let b = board(&env, "Delivery", &[doing, review]).await;
    let open_col = column(&env, b, OPEN).await;
    let doing_col = column(&env, b, tag_column(doing)).await;
    let review_col = column(&env, b, tag_column(review)).await;
    let closed_col = column(&env, b, CLOSED).await;

    let wi = env.wi("task", None).await;
    apply(&env, wi, doing).await;
    apply(&env, wi, extra).await;
    let since = env.audit().await.len();
    move_card(&env, member, b, wi, doing_col, review_col)
        .await
        .expect("doing → review");
    assert_eq!(
        tags_of(&env, wi).await,
        [review, extra],
        "FR-KBN-008, FR-KBN-019"
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", wi)]
    );

    let fresh = env.wi("task", None).await;
    move_card(&env, member, b, fresh, open_col, doing_col)
        .await
        .expect("open → doing");
    assert_eq!(tags_of(&env, fresh).await, [doing], "FR-KBN-009");
    move_card(&env, member, b, wi, review_col, open_col)
        .await
        .expect("review → open");
    assert_eq!(tags_of(&env, wi).await, [extra], "FR-KBN-010");

    let before = now();
    move_card(&env, member, b, fresh, doing_col, closed_col)
        .await
        .expect("doing → closed");
    let after = now();
    let detail = env.get(fresh).await;
    assert_eq!(detail.tags.len(), 0, "FR-KBN-011");
    assert!(within(
        detail.item.closeddt().expect("closed").to_whole_seconds(),
        before,
        after
    ));
    move_card(&env, member, b, fresh, closed_col, review_col)
        .await
        .expect("closed → review");
    let detail = env.get(fresh).await;
    assert!(detail.item.closeddt().is_none(), "FR-KBN-012");
    assert_eq!(tags_of(&env, fresh).await, [review]);

    let twin = env.wi("task", None).await;
    apply(&env, twin, doing).await;
    apply(&env, twin, review).await;
    assert!(cards_in(&env, b, tag_column(doing)).await.contains(&twin));
    assert!(cards_in(&env, b, tag_column(review)).await.contains(&twin));
    move_card(&env, member, b, twin, doing_col, closed_col)
        .await
        .expect("doing → closed");
    assert_eq!(
        tags_of(&env, twin).await,
        [review],
        "FR-KBN-019: keeps review"
    );
    assert!(env.get(twin).await.item.closeddt().is_some());
    move_card(&env, member, b, twin, closed_col, open_col)
        .await
        .expect("closed → open");
    assert!(
        cards_in(&env, b, tag_column(review)).await.contains(&twin),
        "BR-KBN-003"
    );
    assert!(!cards_in(&env, b, OPEN).await.contains(&twin), "BR-KBN-003");

    let since = env.audit().await.len();
    move_card(&env, member, b, wi, open_col, open_col)
        .await
        .expect("same column");
    assert_eq!(
        env.audit_after(since).await.len(),
        0,
        "no-op move: no audit entry"
    );
    // FR-KBN-031 (W19): `wi` sits in `open`; a move from `review` to `closed` names it.
    let tags = tags_of(&env, wi).await;
    let since = env.audit().await.len();
    let error = assert_field(
        move_card(&env, member, b, wi, review_col, closed_col).await,
        "from",
        FieldCode::NotInColumn,
    );
    assert_eq!(error.errors().len(), 1, "{error}");
    assert_eq!(error.errors()[0].requirement, "FR-KBN-031");
    assert_eq!(error.errors()[0].work_items, Some(vec![wi]));
    assert_eq!(tags_of(&env, wi).await, tags, "keeps its tags");
    assert!(env.get(wi).await.item.closeddt().is_none(), "stays open");
    assert_eq!(env.audit_after(since).await.len(), 0, "nothing written");

    env.stop().await;
}

/// FR-KBN-013, UC-KBN-001 1a: an open User Story with an open Task moved to `closed` is refused
/// with `CLS_OPEN_CHILDREN` and nothing changes. FR-KBN-014, 1b: a closed Task under a closed
/// User Story moved to `open` is refused with `CLS_PARENT_CLOSED`. FR-ACC-005: a `viewer`
/// cannot move cards.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_013_014_refused_moves_change_nothing() {
    let env = Env::start().await;
    let member = &env.member.caller;
    let doing = tag(&env, "doing").await;
    let b = board(&env, "Delivery", &[doing]).await;
    let doing_col = column(&env, b, tag_column(doing)).await;
    let open_col = column(&env, b, OPEN).await;
    let closed_col = column(&env, b, CLOSED).await;

    let story = env.wi("userstory", None).await;
    let task = env.wi("task", Some(story)).await;
    apply(&env, story, doing).await;
    let since = env.audit().await.len();
    assert_code(
        move_card(&env, member, b, story, doing_col, closed_col).await,
        Code::ClsOpenChildren,
    );
    assert_eq!(tags_of(&env, story).await, [doing], "nothing changes");
    assert!(env.get(story).await.item.closeddt().is_none());
    assert_eq!(env.audit_after(since).await.len(), 0);

    env.close(task).await.expect("close task");
    env.close(story).await.expect("close story");
    let error = assert_code(
        move_card(&env, member, b, task, closed_col, open_col).await,
        Code::ClsParentClosed,
    );
    // FR-KBN-014: the move's refusal names the closed parent, as the reopen's (FR-CLS-002).
    assert_eq!(
        error.extension(),
        Some(&planner_business_contracts::error::ErrorExtension::Parent(
            story
        ))
    );
    assert!(env.get(task).await.item.closeddt().is_some());

    let other = env.wi("task", None).await;
    assert_code(
        move_card(&env, &env.viewer.caller, b, other, open_col, doing_col).await,
        Code::Forbidden,
    );
    env.stop().await;
}

/// FR-KBN-021: a card entering a column is placed at the bottom and writes no `board` entry.
/// FR-KBN-015: a `member` moving the bottom card to the top appends `modify` `board`.
/// FR-KBN-025: in A, B, C, D, E naming E, B gives A, E, C, D, B at positions 1…5; naming C, B, A
/// of A, B, C gives C, B, A; naming A, X (X elsewhere) is `NOT_IN_COLUMN`, A, A is `REPEATED`;
/// naming no card changes nothing, renumbers nothing and writes no entry.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_015_021_025_card_order() {
    let env = Env::start().await;
    let member = &env.member.caller;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let delivery = board(&env, "Delivery", &[doing, review]).await;
    let doing_col = column(&env, delivery, tag_column(doing)).await;
    let review_col = column(&env, delivery, tag_column(review)).await;
    let open_col = column(&env, delivery, OPEN).await;

    // FR-KBN-021: three cards, then a fourth moved in at the bottom, no `board` entry.
    let mut ids = Vec::new();
    for _ in 0..3 {
        let wi = env.wi("task", None).await;
        apply(&env, wi, doing).await;
        ids.push(wi);
    }
    let fourth = env.wi("task", None).await;
    let since = env.audit().await.len();
    move_card(&env, member, delivery, fourth, open_col, doing_col)
        .await
        .expect("move in");
    ids.push(fourth);
    assert_eq!(cards_in(&env, delivery, tag_column(doing)).await, ids);
    let entries = env.audit_after(since).await;
    assert!(
        entries.iter().all(|entry| entry.entity != "board"),
        "{entries:?}"
    );

    // FR-KBN-015: bottom card to the top, audited.
    let since = env.audit().await.len();
    let to_top = [ids[3], ids[0], ids[1], ids[2]];
    reorder(&env, delivery, doing_col, &to_top)
        .await
        .expect("reorder");
    assert_eq!(cards_in(&env, delivery, tag_column(doing)).await, to_top);
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "board", u32::from(delivery))]
    );

    // FR-KBN-025 on A…E.
    let mut abcde = Vec::new();
    for _ in 0..5 {
        let wi = env.wi("task", None).await;
        apply(&env, wi, review).await;
        abcde.push(wi);
    }
    let [card_a, card_b, card_c, card_d, card_e] =
        [abcde[0], abcde[1], abcde[2], abcde[3], abcde[4]];
    reorder(&env, delivery, review_col, &[card_e, card_b])
        .await
        .expect("subset reorder");
    assert_eq!(
        positions(&env, review_col).await,
        [
            (card_a, 1),
            (card_e, 2),
            (card_c, 3),
            (card_d, 4),
            (card_b, 5)
        ]
    );
    reorder(&env, delivery, review_col, &[card_d, card_c, card_a])
        .await
        .expect("reverse three");
    assert_eq!(
        cards_in(&env, delivery, tag_column(review)).await,
        [card_d, card_e, card_c, card_a, card_b]
    );

    let card_x = ids[0];
    let error = assert_field(
        reorder(&env, delivery, review_col, &[card_a, card_x]).await,
        "wiid",
        FieldCode::NotInColumn,
    );
    assert_eq!(error.errors()[0].requirement, "FR-KBN-025");
    assert_field(
        reorder(&env, delivery, review_col, &[card_a, card_a]).await,
        "wiid",
        FieldCode::Repeated,
    );

    let stored = positions(&env, review_col).await;
    let since = env.audit().await.len();
    reorder(&env, delivery, review_col, &[])
        .await
        .expect("empty order");
    assert_eq!(
        positions(&env, review_col).await,
        stored,
        "unchanged positions"
    );
    assert_eq!(env.audit_after(since).await.len(), 0, "no entry");
    // FR-AUD-017: nor does an order equal to the present one, of some cards or of all.
    let all: Vec<u32> = stored.iter().map(|(wiid, _)| *wiid).collect();
    for same in [&all[..], &all[1..3], &all[4..]] {
        reorder(&env, delivery, review_col, same)
            .await
            .expect("the order it has");
        assert_eq!(positions(&env, review_col).await, stored, "{same:?}");
        assert_eq!(env.audit_after(since).await.len(), 0, "{same:?}");
    }

    // A viewer cannot reorder.
    assert_code(
        env.services()
            .boards()
            .reorder_column(
                &env.viewer.caller,
                PROJECT,
                delivery,
                review_col,
                &ColumnOrderInput {
                    wiids: vec![card_a.to_string()],
                    ..ColumnOrderInput::default()
                },
            )
            .await,
        Code::Forbidden,
    );

    env.stop().await;
}

/// testing.md › Board pages, FR-KBN-015, FR-PLT-025, FR-PLT-026, FR-PLT-033, web-api.md › Board
/// column pages: pages by `offset` follow the card order `(position, work_item_id)`, not ids, and
/// `total` is the column's `count`; an offset counts the cards of the column as it is at the
/// request, and one at or beyond the end gives no card and the true total. FR-KBN-018,
/// FR-KBN-034: the Sprint filter applies to the board, to every page and to `total`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_015_018_board_offset_pages_and_filters() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let b = board(&env, "Delivery", &[doing]).await;
    let doing_col = column(&env, b, tag_column(doing)).await;
    let sprint = env
        .services()
        .sprints()
        .create_sprint(
            &env.member.caller,
            PROJECT,
            &NewSprintInput {
                name: Some("S1".to_owned()),
                goal: None,
                startdt: Some("2026-01-01".to_owned()),
                enddt: Some("2026-01-14".to_owned()),
            },
        )
        .await
        .expect("sprint")
        .sprint
        .id
        .get();
    let mut ids = Vec::new();
    for _ in 0..5 {
        let wi = env.wi("task", None).await;
        apply(&env, wi, doing).await;
        ids.push(wi);
    }
    // Order unlike the ids: 5, 3, 1, 4, 2 (1-based).
    let order = [ids[4], ids[2], ids[0], ids[3], ids[1]];
    reorder(&env, b, doing_col, &order).await.expect("reorder");

    let page = |offset: usize, sprint: Option<u16>| CardPageInput {
        filter: FilterInput {
            pairs: sprint
                .map(|s| ("sprint".to_owned(), s.to_string()))
                .into_iter()
                .collect(),
        },
        offset: Some(offset.to_string()),
        limit: Some("2".to_owned()),
    };
    let boards = env.services().boards();
    let caller = &env.member.caller;
    let mut seen = Vec::new();
    for (offset, len) in [(0, 2), (2, 2), (4, 1), (5, 0), (500, 0)] {
        let result = boards
            .column_cards(caller, PROJECT, b, doing_col, &page(offset, None))
            .await
            .expect("page")
            .page;
        assert_eq!((result.items.len(), result.total), (len, 5), "{offset}");
        assert_eq!((result.limit, result.offset), (2, offset as u64));
        seen.extend(result.items.iter().map(|card| card.item.id.get()));
    }
    assert_eq!(seen, order, "pages follow the card order");

    // The second card (ids[2]) leaves the column: the offset counts the four cards left.
    env.services()
        .work_items()
        .remove_tag(caller, PROJECT, order[1], &doing.to_string())
        .await
        .expect("leave the column");
    let second = boards
        .column_cards(caller, PROJECT, b, doing_col, &page(2, None))
        .await
        .expect("a page after a card left")
        .page;
    let ids_of = |cards: &[planner_business_contracts::dto::BoardCardView]| -> Vec<u32> {
        cards.iter().map(|card| card.item.id.get()).collect()
    };
    assert_eq!(ids_of(&second.items), order[3..]);
    assert_eq!(second.total, 4);

    // FR-KBN-018: only the Work Items of the Sprint.
    for wi in [ids[0], ids[3]] {
        env.patch(
            wi,
            &WorkItemPatch {
                sprint: Some(Some(sprint.to_string())),
                ..WorkItemPatch::default()
            },
        )
        .await
        .expect("assign");
    }
    let filter = FilterInput {
        pairs: vec![("sprint".to_owned(), sprint.to_string())],
    };
    let filtered = contents(&env, b, &filter).await;
    assert_eq!(filtered[1], (tag_column(doing), vec![ids[0], ids[3]]));
    let only = boards
        .column_cards(caller, PROJECT, b, doing_col, &page(1, Some(sprint)))
        .await
        .expect("filtered page")
        .page;
    assert_eq!(
        ids_of(&only.items),
        [ids[3]],
        "the offset skips a filtered card"
    );
    assert_eq!(only.total, 2);
    let shown = view(&env, b, &filter).await;
    let shown = shown
        .columns
        .iter()
        .find(|c| c.id.get() == doing_col)
        .expect("the column");
    assert_eq!((shown.count, shown.cards.total), (2, 2), "FR-KBN-035");

    env.stop().await;
}

/// FR-KBN-021, data-integrity-and-concurrency.md › Board card maintenance /
/// `KBN_POSITION_EXHAUSTED`: when the next position of a column would pass 4,294,967,295 the
/// operation that places a card there is refused and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_021_position_exhausted() {
    let env = Env::start().await;
    let b = board(&env, "Delivery", &[]).await;
    let open_col = column(&env, b, OPEN).await;
    let last = env.wi("task", None).await;
    let mut fixtures = env.server.fixtures().await;
    fixtures
        .set_card_position(PROJECT, open_col, last, u32::MAX)
        .await;
    fixtures.close().await;
    let error = assert_code(
        env.create(&env.member.caller, &rules_support::new_wi("task", None))
            .await,
        Code::KbnPositionExhausted,
    );
    assert_eq!(error.requirement(), Some("FR-KBN-021"));
    assert_eq!(cards_in(&env, b, OPEN).await, [last], "nothing written");
    env.stop().await;
}

/// The board interface over HTTP (web-api.md › Resource map, Board column pages, W8): a move
/// and a column order answer 204; a card not in `from` is 400 `VALIDATION_FAILED`, one entry
/// `NOT_IN_COLUMN` on `from` with `work_items` (FR-KBN-031, W19); a reorder naming a card of
/// another column is 400 `VALIDATION_FAILED` with `NOT_IN_COLUMN` and `work_items`, and a card
/// named twice `REPEATED` with `duplicates` (FR-KBN-025); `after` on the cards of a column is
/// 400 `VALIDATION_FAILED`, `UNKNOWN_FIELD` (FR-PLT-024); a `member` token configuring a board
/// is 403 (FR-KBN-016).
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_015_016_025_board_refusals_over_http() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let b = board(&env, "Delivery", &[doing]).await;
    let open_col = column(&env, b, OPEN).await;
    let doing_col = column(&env, b, tag_column(doing)).await;
    let a = env.wi("task", None).await;
    let x = env.wi("task", None).await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}/boards/{b}");

    let response = client
        .api(Method::POST, &format!("{base}/moves"), &token)
        .json(&json!({"wiid": a, "from": open_col, "to": doing_col}))
        .send()
        .await
        .expect("move");
    // W12, FR-KBN-028: 200 with the moved Work Item.
    assert_eq!(response.status().as_u16(), 200);
    let (status, body) = json(
        client
            .api(Method::POST, &format!("{base}/moves"), &token)
            .json(&json!({"wiid": a, "from": open_col, "to": doing_col}))
            .send()
            .await
            .expect("move"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "from", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-031", "work_items": [a]}]),
        "{body}"
    );

    let response = client
        .api(
            Method::PUT,
            &format!("{base}/columns/{doing_col}/order"),
            &token,
        )
        .json(&json!({"wiids": [a]}))
        .send()
        .await
        .expect("order");
    assert_eq!(response.status().as_u16(), 204);
    let (status, body) = json(
        client
            .api(
                Method::PUT,
                &format!("{base}/columns/{doing_col}/order"),
                &token,
            )
            .json(&json!({"wiids": [a, x]}))
            .send()
            .await
            .expect("order"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "wiid", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-025", "work_items": [x]}]),
        "{body}"
    );
    let (status, body) = json(
        client
            .api(
                Method::PUT,
                &format!("{base}/columns/{doing_col}/order"),
                &token,
            )
            .json(&json!({"wiids": [x, a, x, a]}))
            .send()
            .await
            .expect("order"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([
            {"field": "wiid", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-025", "work_items": [x]},
            {"field": "wiid", "code": "REPEATED", "requirement": "FR-KBN-025", "duplicates": [a]}
        ]),
        "{body}"
    );

    let (status, body) = json(
        client
            .api(
                Method::GET,
                &format!("{base}/columns/{open_col}/cards?after={a}"),
                &token,
            )
            .send()
            .await
            .expect("page"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "after", "code": "UNKNOWN_FIELD", "requirement": "FR-VIEW-036"}]),
        "{body}"
    );

    let (status, body) = json(
        client
            .api(Method::PATCH, &base, &token)
            .json(&json!({"name": "Renamed", "base": {"name": "x", "tags": []}}))
            .send()
            .await
            .expect("PATCH board"),
    )
    .await;
    assert_problem(status, &body, 403, "FORBIDDEN");

    env.stop().await;
}

// ---- positioned moves (FR-KBN-026) ---------------------------------------------------------

/// A card move naming `anchor` and `place` (FR-KBN-026; web-api.md › Board column pages).
async fn move_at(
    env: &Env,
    board: u16,
    wi: u32,
    from: u16,
    to: u16,
    anchor: Option<u32>,
    place: Option<&str>,
) -> Result<(), BusinessError> {
    env.services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            board,
            &CardMoveInput {
                wiid: Some(wi.to_string()),
                from: Some(from.to_string()),
                to: Some(to.to_string()),
                anchor: anchor.map(|id| id.to_string()),
                place: place.map(str::to_owned),
            },
        )
        .await
        .map(|_| ())
}

/// `ids` numbered `1…n` in order.
fn numbered(ids: &[u32]) -> Vec<(u32, u32)> {
    ids.iter()
        .zip(1..)
        .map(|(id, position)| (*id, position))
        .collect()
}

/// An open task tagged `tags`.
async fn tagged(env: &Env, tags: &[u16]) -> u32 {
    let wi = env.wi("task", None).await;
    for tag in tags {
        apply(env, wi, *tag).await;
    }
    wi
}

/// testing.md › Card placement (FR-KBN-026), UC-KBN-001 2, 2a, 2b: `before` the first card (top),
/// `after` and `before` a middle card, `after` the last card of the first page of a longer
/// column; no position appends at `MAX(position) + 1` without renumbering (FR-KBN-021); an
/// anchor that left the column, a nonexistent Work Item or the moved card itself sends the card
/// to the bottom, renumbered; each move writes one `modify` `workitem` and no `board` entry
/// (FR-AUD-014).
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_026_positioned_moves_place_the_card() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let delivery = board(&env, "Delivery", &[doing, review]).await;
    let doing_col = column(&env, delivery, tag_column(doing)).await;
    let review_col = column(&env, delivery, tag_column(review)).await;

    let [card_a, card_b, card_c] = [
        tagged(&env, &[review]).await,
        tagged(&env, &[review]).await,
        tagged(&env, &[review]).await,
    ];

    // Top: X before A gives X, A, B, C at 1…4, one `modify` `workitem`, no `board` entry.
    let card_x = tagged(&env, &[doing]).await;
    let since = env.audit().await.len();
    move_at(
        &env,
        delivery,
        card_x,
        doing_col,
        review_col,
        Some(card_a),
        Some("before"),
    )
    .await
    .expect("before the first card");
    assert_eq!(tags_of(&env, card_x).await, [review], "FR-KBN-008");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_x, card_a, card_b, card_c])
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", card_x)]
    );

    // Middle: Y after A, then Z before B.
    let card_y = tagged(&env, &[doing]).await;
    move_at(
        &env,
        delivery,
        card_y,
        doing_col,
        review_col,
        Some(card_a),
        Some("after"),
    )
    .await
    .expect("after a middle card");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_x, card_a, card_y, card_b, card_c])
    );
    let card_z = tagged(&env, &[doing]).await;
    let since = env.audit().await.len();
    move_at(
        &env,
        delivery,
        card_z,
        doing_col,
        review_col,
        Some(card_b),
        Some("before"),
    )
    .await
    .expect("before a middle card");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_x, card_a, card_y, card_z, card_b, card_c])
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", card_z)]
    );

    // B leaves review (its row is deleted, a gap stays): positions 1, 2, 3, 4, 6.
    move_card(
        &env,
        &env.member.caller,
        delivery,
        card_b,
        review_col,
        doing_col,
    )
    .await
    .expect("B out of review");
    assert_eq!(
        positions(&env, review_col).await,
        [
            (card_x, 1),
            (card_a, 2),
            (card_y, 3),
            (card_z, 4),
            (card_c, 6)
        ]
    );

    // No position: appended at MAX(position) + 1, nothing renumbered (FR-KBN-021).
    let card_w = tagged(&env, &[doing]).await;
    move_at(&env, delivery, card_w, doing_col, review_col, None, None)
        .await
        .expect("no position");
    assert_eq!(
        positions(&env, review_col).await,
        [
            (card_x, 1),
            (card_a, 2),
            (card_y, 3),
            (card_z, 4),
            (card_c, 6),
            (card_w, 7)
        ]
    );

    // 2a: the anchor B left the column: bottom, renumbered, no refusal.
    let f1 = tagged(&env, &[doing]).await;
    let since = env.audit().await.len();
    move_at(
        &env,
        delivery,
        f1,
        doing_col,
        review_col,
        Some(card_b),
        Some("before"),
    )
    .await
    .expect("anchor no longer in the column");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_x, card_a, card_y, card_z, card_c, card_w, f1])
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", f1)]
    );
    // A nonexistent Work Item, and the moved card itself: bottom.
    let f2 = tagged(&env, &[doing]).await;
    move_at(
        &env,
        delivery,
        f2,
        doing_col,
        review_col,
        Some(999_999),
        Some("after"),
    )
    .await
    .expect("nonexistent anchor");
    let f3 = tagged(&env, &[doing]).await;
    move_at(
        &env,
        delivery,
        f3,
        doing_col,
        review_col,
        Some(f3),
        Some("before"),
    )
    .await
    .expect("the moved card as anchor");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_x, card_a, card_y, card_z, card_c, card_w, f1, f2, f3])
    );
    assert_eq!(tags_of(&env, f3).await, [review]);

    // After the last card of the first page of a longer column: before the unloaded cards.
    let qa = tag(&env, "qa").await;
    let qa_board = board(&env, "QA", &[qa, doing]).await;
    let qa_col = column(&env, qa_board, tag_column(qa)).await;
    let q_doing_col = column(&env, qa_board, tag_column(doing)).await;
    let mut long = Vec::new();
    for _ in 0..52 {
        long.push(tagged(&env, &[qa]).await);
    }
    let page = view(&env, qa_board, &FilterInput::default())
        .await
        .columns
        .into_iter()
        .find(|col| col.kind == tag_column(qa))
        .expect("qa column");
    assert!(
        page.cards.total as usize > page.cards.items.len(),
        "the column is longer than a page"
    );
    let last_loaded = page.cards.items.last().expect("a card").item.id.get();
    let loaded = page.cards.items.len();
    let mover = tagged(&env, &[doing]).await;
    move_at(
        &env,
        qa_board,
        mover,
        q_doing_col,
        qa_col,
        Some(last_loaded),
        Some("after"),
    )
    .await
    .expect("after the last loaded card");
    long.insert(loaded, mover);
    assert_eq!(positions(&env, qa_col).await, numbered(&long));

    env.stop().await;
}

/// testing.md › Card placement (FR-KBN-026), UC-KBN-001 2b: a card already in the target column
/// (FR-KBN-005) is moved to the position when one is named and keeps its place otherwise;
/// `closed` → `open` of a Work Item that keeps another column's tag leaves `open` untouched
/// (BR-KBN-003); `from` = `to` with a position is a no-op; a move to `closed` refused by
/// FR-KBN-013 with a position changes no row or position; `anchor` and `place` are given
/// together (`REQUIRED`) and `place` is `before` or `after` (`MALFORMED`).
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_026_card_already_in_column_refusals_and_validation() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let delivery = board(&env, "Delivery", &[doing, review]).await;
    let open_col = column(&env, delivery, OPEN).await;
    let doing_col = column(&env, delivery, tag_column(doing)).await;
    let review_col = column(&env, delivery, tag_column(review)).await;
    let closed_col = column(&env, delivery, CLOSED).await;

    // A, X, B, C in review, X also in doing.
    let card_a = tagged(&env, &[review]).await;
    let card_x = tagged(&env, &[doing, review]).await;
    let card_b = tagged(&env, &[review]).await;
    let card_c = tagged(&env, &[review]).await;
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_a, card_x, card_b, card_c])
    );
    let since = env.audit().await.len();
    move_at(
        &env,
        delivery,
        card_x,
        doing_col,
        review_col,
        Some(card_c),
        Some("after"),
    )
    .await
    .expect("already in review, with a position");
    assert_eq!(tags_of(&env, card_x).await, [review], "X loses doing");
    assert_eq!(
        positions(&env, review_col).await,
        numbered(&[card_a, card_b, card_c, card_x])
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", card_x)]
    );

    // Without a position: Y keeps its place.
    let card_y = tagged(&env, &[doing, review]).await;
    let stored = positions(&env, review_col).await;
    assert_eq!(stored, numbered(&[card_a, card_b, card_c, card_x, card_y]));
    let card_t = tagged(&env, &[review]).await;
    // Y in the middle: reorder it before C, then move it from doing without a position.
    reorder(&env, delivery, review_col, &[card_y, card_c, card_x])
        .await
        .expect("reorder");
    let stored = positions(&env, review_col).await;
    assert_eq!(
        stored.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [card_a, card_b, card_y, card_c, card_x, card_t]
    );
    move_at(&env, delivery, card_y, doing_col, review_col, None, None)
        .await
        .expect("already in review, no position");
    assert_eq!(tags_of(&env, card_y).await, [review], "Y loses doing");
    assert_eq!(positions(&env, review_col).await, stored, "unchanged");

    // BR-KBN-003: closed → open of a Work Item that keeps review: the position has no effect.
    let o1 = env.wi("task", None).await;
    let o2 = env.wi("task", None).await;
    let open_before = positions(&env, open_col).await;
    assert!(open_before.iter().any(|(id, _)| *id == o1));
    let twin = tagged(&env, &[doing, review]).await;
    move_card(
        &env,
        &env.member.caller,
        delivery,
        twin,
        doing_col,
        closed_col,
    )
    .await
    .expect("to closed, keeps review");
    let review_before = positions(&env, review_col).await;
    move_at(
        &env,
        delivery,
        twin,
        closed_col,
        open_col,
        Some(o2),
        Some("before"),
    )
    .await
    .expect("reopen into review");
    assert!(env.get(twin).await.item.closeddt().is_none());
    assert_eq!(
        positions(&env, open_col).await,
        open_before,
        "open untouched"
    );
    // The reopened card enters review (BR-KBN-003) at its bottom, nothing renumbered
    // (FR-KBN-021: the position applies to the target column only).
    let mut review_after = review_before.clone();
    let bottom = review_before.last().map_or(1, |(_, position)| position + 1);
    review_after.push((twin, bottom));
    assert_eq!(positions(&env, review_col).await, review_after);

    // from = to with a position: a no-op, no entry.
    let stored = positions(&env, review_col).await;
    let since = env.audit().await.len();
    move_at(
        &env,
        delivery,
        card_x,
        review_col,
        review_col,
        Some(card_a),
        Some("before"),
    )
    .await
    .expect("same column");
    assert_eq!(positions(&env, review_col).await, stored);
    assert_eq!(env.audit_after(since).await.len(), 0);

    // FR-KBN-013: a refused move to closed with a position changes no row or position.
    let k1 = env.wi("task", None).await;
    let k2 = env.wi("task", None).await;
    env.close(k1).await.expect("close k1");
    env.close(k2).await.expect("close k2");
    let parent = env.wi("userstory", None).await;
    env.wi("task", Some(parent)).await;
    apply(&env, parent, doing).await;
    let (closed_before, doing_before, open_before) = (
        positions(&env, closed_col).await,
        positions(&env, doing_col).await,
        positions(&env, open_col).await,
    );
    let since = env.audit().await.len();
    assert_code(
        move_at(
            &env,
            delivery,
            parent,
            doing_col,
            closed_col,
            Some(k1),
            Some("before"),
        )
        .await,
        Code::ClsOpenChildren,
    );
    assert_eq!(positions(&env, closed_col).await, closed_before);
    assert_eq!(positions(&env, doing_col).await, doing_before);
    assert_eq!(positions(&env, open_col).await, open_before);
    assert_eq!(env.audit_after(since).await.len(), 0);

    // Validation, before any lock.
    let card_v = tagged(&env, &[doing]).await;
    let error = assert_field(
        move_at(
            &env,
            delivery,
            card_v,
            doing_col,
            review_col,
            Some(card_a),
            None,
        )
        .await,
        "place",
        FieldCode::Required,
    );
    assert_eq!(error.errors()[0].requirement, "FR-KBN-026");
    assert_field(
        move_at(
            &env,
            delivery,
            card_v,
            doing_col,
            review_col,
            None,
            Some("after"),
        )
        .await,
        "anchor",
        FieldCode::Required,
    );
    assert_field(
        move_at(
            &env,
            delivery,
            card_v,
            doing_col,
            review_col,
            Some(card_a),
            Some("Before"),
        )
        .await,
        "place",
        FieldCode::Malformed,
    );
    assert_eq!(
        tags_of(&env, card_v).await,
        [doing],
        "refused: nothing moved"
    );

    env.stop().await;
}

/// What the board read of `board` under `filter` says of the cards of `wi`: the columns with
/// their counts and WIP state, and for each that shows the card the one right before it.
async fn places_read(
    env: &Env,
    board: u16,
    wi: u32,
    filter: &FilterInput,
) -> Vec<(u16, u32, bool, Option<Option<u32>>)> {
    view(env, board, filter)
        .await
        .columns
        .iter()
        .map(|c| {
            let ids: Vec<u32> = c.cards.items.iter().map(|i| i.item.id.get()).collect();
            let at = ids.iter().position(|id| *id == wi);
            (
                c.id.get(),
                c.count,
                c.wip_exceeded,
                at.map(|i| i.checked_sub(1).map(|i| ids[i])),
            )
        })
        .collect()
}

/// FR-KBN-004…006, FR-KBN-007…012, FR-KBN-019, FR-KBN-034, FR-KBN-035, FR-KBN-037, BR-KBN-003:
/// after each kind of move, what the WEBSITE is told of the card and of the columns
/// (`card_places`) equals the board read again, with and without a filter; the card is the one
/// of the board read, its place included when the neighbour has the same position.
#[tokio::test(flavor = "multi_thread")]
async fn br_kbn_003_the_places_after_a_move_equal_the_board_read_again() {
    let env = Env::start().await;
    let (doing, review) = (tag(&env, "doing").await, tag(&env, "review").await);
    let [a, b] = ["a", "b"].map(|value| tag_input("status", Some(value)));
    let (a, b) = (
        create_tag(&env, &a).await.expect("status::a"),
        create_tag(&env, &b).await.expect("status::b"),
    );
    let main = board(&env, "Main", &[doing, review, a, b]).await;
    let col_of = async |kind| column(&env, main, kind).await;
    let (open, closed) = (col_of(OPEN).await, col_of(CLOSED).await);
    let in_doing = col_of(tag_column(doing)).await;
    let in_review = col_of(tag_column(review)).await;
    let (in_a, in_b) = (col_of(tag_column(a)).await, col_of(tag_column(b)).await);
    let mut others = Vec::new();
    for tags in [vec![], vec![doing], vec![review], vec![a], vec![b], vec![]] {
        for _ in 0..2 {
            others.push(tagged(&env, &tags).await);
        }
    }
    for wi in &others[10..] {
        env.close(*wi).await.expect("close");
    }
    env.services()
        .boards()
        .set_wip_limit(
            &env.owner.caller,
            PROJECT,
            main,
            in_review,
            &ColumnPatch {
                wip_limit: Some(Some("2".to_owned())),
            },
        )
        .await
        .expect("limit");
    let card = tagged(&env, &[doing, review, a]).await;
    let filters = [
        FilterInput::default(),
        FilterInput {
            pairs: vec![("tag".to_owned(), "doing".to_owned())],
        },
        FilterInput {
            pairs: vec![("not[tag]".to_owned(), "review".to_owned())],
        },
    ];
    for (from, to, anchor, shown) in [
        // One name: `status::a` gives way to `status::b`, the other columns stay.
        (in_a, in_b, None, vec![in_doing, in_review, in_b]),
        (in_b, closed, Some((others[11], "before")), vec![closed]),
        // Back to the two columns whose tags it kept, not to `open`.
        (closed, open, None, vec![in_doing, in_review]),
        (in_doing, open, None, vec![in_review]),
        (
            in_review,
            in_doing,
            Some((others[2], "after")),
            vec![in_doing],
        ),
        (
            in_doing,
            in_review,
            Some((others[4], "before")),
            vec![in_review],
        ),
        (in_review, open, Some((others[1], "after")), vec![open]),
        (open, in_a, None, vec![in_a]),
        (in_a, closed, None, vec![closed]),
        (closed, in_b, Some((others[8], "before")), vec![in_b]),
    ] {
        move_at(
            &env,
            main,
            card,
            from,
            to,
            anchor.map(|(wi, _)| wi),
            anchor.map(|(_, place)| place),
        )
        .await
        .expect("move");
        for filter in &filters {
            let places = env
                .services()
                .boards()
                .card_places(&env.member.caller, PROJECT, main, card, filter)
                .await
                .expect("places");
            let got: Vec<_> = places
                .columns
                .iter()
                .map(|c| {
                    (
                        c.id.get(),
                        c.count,
                        c.wip_exceeded,
                        c.place
                            .map(|p| p.after.map(planner_domain::ids::WorkItemId::get)),
                    )
                })
                .collect();
            let read = view(&env, main, filter).await;
            assert_eq!(
                got,
                places_read(&env, main, card, filter).await,
                "{from} to {to}, {filter:?}"
            );
            let of_board = read
                .columns
                .iter()
                .flat_map(|c| &c.cards.items)
                .find(|c| c.item.id.get() == card);
            assert_eq!(places.card.as_ref(), of_board, "{from} to {to}, {filter:?}");
            assert_eq!(places.filter, read.filter);
            if filter.pairs.is_empty() {
                let columns: Vec<u16> = got
                    .iter()
                    .filter(|(.., place)| place.is_some())
                    .map(|(id, ..)| *id)
                    .collect();
                assert_eq!(columns, shown, "{from} to {to}");
            }
        }
    }
    env.stop().await;
}

/// The two forms of a reorder together give one refusal on the WEBSITE and on the WEB API, and
/// change nothing (FR-KBN-025, FR-KBN-043; layered-architecture.md, one rule for both paths).
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_043_a_mixed_reorder_is_refused_alike_on_both_paths() {
    let env = Env::start().await;
    let main = board(&env, "Main", &[]).await;
    let open = column(&env, main, OPEN).await;
    let (first, second) = (tagged(&env, &[]).await, tagged(&env, &[]).await);
    let client = env.server.client();
    let path = format!("/projects/{PROJECT}/boards/{main}/columns/{open}/order");
    let token = env.token(env.member.id).await;
    let (status, body) = json(
        client
            .api(Method::PUT, &format!("/api/v1{path}"), &token)
            .json(&json!({"wiids": [second, first], "place": "start"}))
            .send()
            .await
            .expect("order"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([
            {"field": "wiids", "code": "MALFORMED", "requirement": "FR-KBN-043"},
            {"field": "wiid", "code": "REQUIRED", "requirement": "FR-KBN-043"}
        ]),
        "{body}"
    );
    let (second_text, first_text) = (second.to_string(), first.to_string());
    let response = client
        .web_form(
            Method::PUT,
            &path,
            &env.member.session,
            &[
                ("wiid", second_text.as_str()),
                ("wiid", first_text.as_str()),
                ("place", "start"),
            ],
        )
        .send()
        .await
        .expect("order");
    assert_eq!(response.status().as_u16(), 400);
    let page = response.text().await.expect("body");
    for (field, code) in [("wiids", "MALFORMED"), ("wiid", "REQUIRED")] {
        assert!(
            page.contains(&format!(r#"data-field="{field}" data-code="{code}""#)),
            "{page}"
        );
    }
    assert_eq!(cards_in(&env, main, OPEN).await, [first, second]);
    env.stop().await;
}

/// The sides and the ends that the clients show in their help (`planner_api_types::limits`) are
/// those that the operations accept; another one is refused (FR-KBN-026, FR-KBN-043).
#[tokio::test(flavor = "multi_thread")]
async fn the_places_shown_by_the_clients_are_those_accepted() {
    use planner_api_types::limits::{CARD_SIDES, COLUMN_ENDS};
    let env = Env::start().await;
    let main = board(&env, "Main", &[]).await;
    let open = column(&env, main, OPEN).await;
    let (first, second) = (tagged(&env, &[]).await, tagged(&env, &[]).await);
    let place = async |side: &str| {
        let moved = CardMoveInput {
            wiid: Some(first.to_string()),
            to: Some(open.to_string()),
            anchor: Some(second.to_string()),
            place: Some(side.to_owned()),
            ..CardMoveInput::default()
        };
        env.services()
            .boards()
            .move_card(&env.member.caller, PROJECT, main, &moved)
            .await
            .map(|_| ())
    };
    let end = async |end: &str| {
        let order = ColumnOrderInput {
            wiid: Some(first.to_string()),
            place: Some(end.to_owned()),
            ..ColumnOrderInput::default()
        };
        env.services()
            .boards()
            .reorder_column(&env.member.caller, PROJECT, main, open, &order)
            .await
    };
    for side in CARD_SIDES {
        place(side).await.unwrap_or_else(|e| panic!("{side}: {e}"));
    }
    for one in COLUMN_ENDS {
        end(one).await.unwrap_or_else(|e| panic!("{one}: {e}"));
    }
    assert_code(place(COLUMN_ENDS[0]).await, Code::ValidationFailed);
    assert_code(end(CARD_SIDES[0]).await, Code::ValidationFailed);
    env.stop().await;
}

/// A tag given by its written form is that tag, by its id or not, wherever the WEB API takes one:
/// applied, removed, on a new Work Item and in the columns of a board, and read, edited and deleted
/// by its own address (FR-TAG-021, FR-CLI-014). A form of no tag is 404 naming it as given, after
/// the permission check.
#[tokio::test(flavor = "multi_thread")]
async fn fr_tag_021_a_tag_is_named_by_id_or_by_written_form() {
    let env = Env::start().await;
    let scoped = create_tag(&env, &tag_input("prioridade", Some("1-critica")))
        .await
        .expect("create tag");
    let simple = tag(&env, "prioridade").await;
    let item = tagged(&env, &[]).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}");
    let owner = env.token(env.owner.id).await;
    let viewer = env.token(env.viewer.id).await;
    let send = async |method: Method, path: &str, token: &TokenFixture, body: Option<Value>| {
        let mut request = client.api(method, &format!("{base}{path}"), token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        json(request.send().await.expect("request")).await
    };
    let form = "prioridade%3A%3A1-critica";

    let (status, body) = send(
        Method::PUT,
        &format!("/workitems/{item}/tags/{form}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(
        (status.as_u16(), &body["tags"][0]["id"]),
        (200, &json!(scoped))
    );
    let (status, body) = send(
        Method::DELETE,
        &format!("/workitems/{item}/tags/{form}"),
        &owner,
        None,
    )
    .await;
    assert_eq!((status.as_u16(), &body["tags"]), (200, &json!([])));
    let (status, body) = send(
        Method::POST,
        "/workitems",
        &owner,
        Some(json!({"kind": "task", "title": "T", "desc": "d",
                    "tags": ["prioridade::1-critica", scoped]})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let created = format!("/workitems/{}", body["id"]);
    let (_, body) = send(Method::GET, &created, &viewer, None).await;
    assert_eq!(body["tags"][0]["id"], json!(scoped));
    assert_eq!(body["tags"].as_array().map(Vec::len), Some(1));
    let (status, body) = send(
        Method::POST,
        "/boards",
        &owner,
        Some(json!({"name": "Named", "tags": ["prioridade", scoped]})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let columns: Vec<&Value> = body["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .filter(|column| column["kind"] == "tag")
        .map(|column| &column["tag"]["id"])
        .collect();
    assert_eq!(columns, [&json!(simple), &json!(scoped)]);
    let (status, body) = send(Method::GET, &format!("/tags/{form}"), &viewer, None).await;
    assert_eq!((status.as_u16(), &body["id"]), (200, &json!(scoped)));

    // No such tag, by id or by written form; for who may not write, the permission first.
    for given in [
        "prioridade::9-x",
        "Prioridade",
        "65000",
        "4294967296",
        "a b",
    ] {
        let segment = given.replace(' ', "%20");
        for (method, path, body, requirement) in [
            (
                Method::PUT,
                format!("/workitems/{item}/tags/{segment}"),
                None,
                "FR-TAG-021",
            ),
            (
                Method::DELETE,
                format!("/tags/{segment}"),
                None,
                "FR-TAG-021",
            ),
            (
                Method::POST,
                "/boards".to_owned(),
                Some(json!({"name": "Other", "tags": [given]})),
                "FR-TAG-021",
            ),
            (
                Method::POST,
                "/workitems".to_owned(),
                Some(json!({"kind": "task", "title": "T", "desc": "d", "tags": [given]})),
                "FR-WI-039",
            ),
        ] {
            let what = format!("{method} {path} {given}");
            let (status, problem) = send(method.clone(), &path, &owner, body.clone()).await;
            assert_problem(status, &problem, 404, "NOT_FOUND");
            assert_eq!(problem["requirement"], requirement, "{what}");
            assert_eq!(problem["missing_tags"], json!([given]), "{what}");
            let (status, problem) = send(method, &path, &viewer, body).await;
            assert_problem(status, &problem, 403, "FORBIDDEN");
        }
    }
    env.stop().await;
}

/// A WIP limit has one outcome on the WEBSITE and on the WEB API, whatever text it is given as:
/// set, cleared, or refused by the business layer with the same code (FR-KBN-036;
/// layered-architecture.md, one rule for both paths).
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_036_a_wip_limit_is_judged_alike_on_both_paths() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let main = board(&env, "Main", &[doing]).await;
    let col = column(&env, main, tag_column(doing)).await;
    let client = env.server.client();
    let path = format!("/projects/{PROJECT}/boards/{main}/columns/{col}");
    let token = env.token(env.owner.id).await;
    let limit = async || {
        view(&env, main, &FilterInput::default())
            .await
            .columns
            .iter()
            .find(|c| c.id.get() == col)
            .and_then(|c| c.wip_limit)
            .map(planner_domain::values::WipLimit::get)
    };
    // (the text given, the refusal, or the limit stored)
    for (text, want) in [
        ("5", Ok(Some(5))),
        (" 6 ", Ok(Some(6))),
        ("abc", Err("MALFORMED")),
        ("1.5", Err("MALFORMED")),
        ("0", Err("OUT_OF_RANGE")),
        ("65536", Err("OUT_OF_RANGE")),
        ("-1", Err("OUT_OF_RANGE")),
        // FR-PLT-036: digits only, as in every field that takes a number.
        ("+5", Err("MALFORMED")),
        ("1e2", Err("MALFORMED")),
        ("5.0", Err("MALFORMED")),
        ("99999999999999999999", Err("MALFORMED")),
        ("", Ok(None)),
    ] {
        // The form; the JSON text; the JSON number, when it is one.
        let number = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .filter(serde_json::Value::is_number);
        let requests = [Some(None), Some(Some(json!(text))), number.map(Some)];
        for sent in requests.into_iter().flatten() {
            let website = sent.is_none();
            // From another limit, so that a refusal and a change can be told apart.
            env.services()
                .boards()
                .set_wip_limit(
                    &env.owner.caller,
                    PROJECT,
                    main,
                    col,
                    &ColumnPatch {
                        wip_limit: Some(Some("9".to_owned())),
                    },
                )
                .await
                .expect("limit 9");
            let what = format!("{text:?}, WEB API {sent:?}");
            let (status, refusal) = if website {
                let response = client
                    .web_form(
                        Method::PATCH,
                        &path,
                        &env.owner.session,
                        &[("wip_limit", text)],
                    )
                    .send()
                    .await
                    .expect("form");
                let status = response.status().as_u16();
                let page = response.text().await.expect("body");
                let code = page
                    .split_once(r#"data-field="wip_limit" data-code=""#)
                    .and_then(|(_, rest)| rest.split_once('"'))
                    .map(|(code, _)| code.to_owned());
                (status, code)
            } else {
                let (status, body) = json(
                    client
                        .api(Method::PATCH, &format!("/api/v1{path}"), &token)
                        .json(&json!({"wip_limit": sent}))
                        .send()
                        .await
                        .expect("body"),
                )
                .await;
                if status.as_u16() == 400 {
                    assert_eq!(body["code"], "VALIDATION_FAILED", "{what}: {body}");
                }
                let code = body["errors"][0]["code"].as_str().map(str::to_owned);
                (status.as_u16(), code)
            };
            let stored = limit().await;
            match want {
                Ok(set) => {
                    assert_eq!((status, refusal), (200, None), "{what}");
                    assert_eq!(stored, set, "{what}");
                }
                Err(code) => {
                    assert_eq!((status, refusal.as_deref()), (400, Some(code)), "{what}");
                    assert_eq!(stored, Some(9), "{what}");
                }
            }
        }
    }
    env.stop().await;
}
