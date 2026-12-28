//! Rule tests of one tag of each `name` on a Work Item through the real server, against MariaDB
//! (testing.md Integration tests, One tag of each name; tags.md FR-TAG-005, FR-TAG-016…020,
//! BR-TAG-003; kanban-boards.md FR-KBN-019; project-views.md FR-VIEW-100…102; work-items.md
//! FR-WI-039; cli.md FR-CLI-024; data-integrity-and-concurrency.md, One tag of each name).
//!
//! The tests call the `IServices` the production container builds. Tags stored before the rule
//! are inserted in the database directly, since no operation gives a Work Item two of one name.
//! The races are in `concurrency.rs`.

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

use planner_business_contracts::dto::{
    BoardReadInput, BulkEditInput, BulkEditResult, CardMoveInput, NewBoardInput, NewTagInput,
    NewWorkItemInput, PageInput, TagPatch, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::{AuditChange, AuditValue, Tag};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::TagId;
use planner_testkit::fixtures::RootSql;
use rules_support::{Env, PROJECT, assert_code, assert_problem, json, new_wi};
use serde_json::json;
use support::Method;

// ---- helpers -------------------------------------------------------------------------------

/// Creates the tag written `written`, `name` or `name::value`.
async fn tag(env: &Env, written: &str) -> u16 {
    let (name, value) = match written.split_once("::") {
        Some((name, value)) => (name, Some(value.to_owned())),
        None => (written, None),
    };
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                value,
                ..NewTagInput::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("create tag {written}: {e}"))
        .id
        .get()
}

fn written(tag: &Tag) -> String {
    match &tag.value {
        Some(value) => format!("{}::{}", tag.name.as_str(), value.as_str()),
        None => tag.name.as_str().to_owned(),
    }
}

fn all_written(tags: &[Tag]) -> Vec<String> {
    let mut all: Vec<String> = tags.iter().map(written).collect();
    all.sort_unstable();
    all
}

/// The written forms of the tags of `wi`, sorted.
async fn tags_of(env: &Env, wi: u32) -> Vec<String> {
    all_written(&env.get(wi).await.tags)
}

/// Applies `tag` to `wi`: the tags of the outcome and those replaced, by their written forms.
async fn apply(env: &Env, wi: u32, tag: u16) -> (Vec<String>, Vec<String>) {
    let outcome = env
        .services()
        .work_items()
        .apply_tag(&env.member.caller, PROJECT, wi, &tag.to_string())
        .await
        .unwrap_or_else(|e| panic!("apply tag {tag} to {wi}: {e}"));
    (
        all_written(&outcome.detail.tags),
        all_written(&outcome.replaced),
    )
}

/// Gives `wi` the tags `tags` as they could be stored before the rule.
async fn store(env: &Env, wi: u32, tags: &[u16]) {
    let mut root = RootSql::connect(env.server.db()).await;
    for tag in tags {
        root.execute(&format!(
            "INSERT INTO `planner_{PROJECT}`.`work_item_tags` (`work_item_id`, `tag_id`) \
             VALUES ({wi}, {tag})"
        ))
        .await;
    }
    root.close().await;
}

/// `(entity id, changes)` of each entry after the first `since`, each a `modify` of a Work Item.
async fn modified(env: &Env, since: usize) -> Vec<(u32, Vec<AuditChange>)> {
    let page = PageInput {
        limit: Some("200".to_owned()),
        offset: Some(since.to_string()),
        ..PageInput::default()
    };
    env.services()
        .audit()
        .project_audit(&env.admin.caller, PROJECT, &page)
        .await
        .expect("project audit")
        .items
        .iter()
        .map(|view| {
            assert_eq!(
                (view.entry.action().as_str(), view.entry.entity().as_str()),
                ("modify", "workitem")
            );
            (
                view.entry.entityid(),
                view.entry.changes().expect("changes").to_vec(),
            )
        })
        .collect()
}

/// The change of the tags from `before` to `after`.
fn retagged(before: &[u16], after: &[u16]) -> AuditChange {
    let ids = |tags: &[u16]| {
        let mut ids: Vec<u32> = tags.iter().map(|t| u32::from(*t)).collect();
        ids.sort_unstable();
        AuditValue::Ids(ids)
    };
    AuditChange::values("tags", ids(before), ids(after))
}

async fn log_len(env: &Env) -> usize {
    env.audit().await.len()
}

async fn rename(env: &Env, tag: u16, patch: TagPatch) -> Result<Tag, BusinessError> {
    env.services()
        .tags()
        .update_tag(&env.member.caller, PROJECT, &tag.to_string(), &patch)
        .await
}

fn to_name(name: &str) -> TagPatch {
    TagPatch {
        name: Some(Some(name.to_owned())),
        ..TagPatch::default()
    }
}

async fn bulk(env: &Env, input: &BulkEditInput) -> Result<BulkEditResult, BusinessError> {
    env.services()
        .work_items()
        .bulk_update_work_items(&env.member.caller, PROJECT, input)
        .await
}

fn retag(wiids: &[u32], add: &[u16], remove: &[u16]) -> BulkEditInput {
    BulkEditInput {
        wiids: wiids.iter().map(ToString::to_string).collect(),
        add_tags: add.iter().map(ToString::to_string).collect(),
        remove_tags: remove.iter().map(ToString::to_string).collect(),
        ..BulkEditInput::default()
    }
}

/// A bulk edit that every Work Item accepts.
async fn bulk_ok(env: &Env, input: &BulkEditInput) {
    let result = bulk(env, input).await.expect("bulk edit");
    assert!(result.refused.is_empty(), "{result:?}");
    assert_eq!(result.accepted(), input.wiids.len(), "{result:?}");
}

async fn board(env: &Env, name: &str, tags: &[u16]) -> u16 {
    env.services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some(name.to_owned()),
                tags: tags.iter().map(ToString::to_string).collect(),
            },
        )
        .await
        .expect("board")
        .id
        .get()
}

/// `(column kind, column id, cards)` of each column of `board`.
async fn columns(env: &Env, board: u16) -> Vec<(BoardColumnKind, u16, Vec<u32>)> {
    env.services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board")
        .columns
        .iter()
        .map(|c| {
            let cards = c.cards.items.iter().map(|i| i.item.id.get()).collect();
            (c.kind, c.id.get(), cards)
        })
        .collect()
}

/// The kinds of the columns of `board` that hold `wi`.
async fn holding(env: &Env, board: u16, wi: u32) -> Vec<BoardColumnKind> {
    columns(env, board)
        .await
        .into_iter()
        .filter(|(_, _, cards)| cards.contains(&wi))
        .map(|(kind, _, _)| kind)
        .collect()
}

/// Moves the card of `wi`: the written forms of its tags after the move.
async fn move_card(
    env: &Env,
    board: u16,
    wi: u32,
    from: BoardColumnKind,
    to: BoardColumnKind,
) -> Vec<String> {
    let columns = columns(env, board).await;
    let id = |kind| {
        columns
            .iter()
            .find(|(k, _, _)| *k == kind)
            .map(|(_, id, _)| *id)
    };
    let detail = env
        .services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            board,
            &CardMoveInput {
                wiid: Some(wi.to_string()),
                from: id(from).map(|id| id.to_string()),
                to: id(to).map(|id| id.to_string()),
                ..CardMoveInput::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("move #{wi}: {e}"));
    all_written(&detail.tags)
}

const OPEN: BoardColumnKind = BoardColumnKind::Open;
const CLOSED: BoardColumnKind = BoardColumnKind::Closed;

const fn on(tag: u16) -> BoardColumnKind {
    BoardColumnKind::Tag(TagId::new(tag))
}

// ---- application ---------------------------------------------------------------------------

/// FR-TAG-005, FR-TAG-016, FR-AUD-018, FR-CLI-024: a tag applied replaces the one of its name,
/// scoped by scoped, scoped by simple and simple by scoped, on an open and on a closed Work Item;
/// the outcome gives the tags after and those replaced; one entry has the sets before and after;
/// the cards follow. FR-TAG-006: a tag it already has is refused and changes nothing.
#[tokio::test]
async fn fr_tag_016_an_application_replaces_the_tag_of_the_same_name() {
    let env = Env::start().await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let simple = tag(&env, "prioridade").await;
    // Names that only start alike are other names.
    let longer = tag(&env, "prioridade-x::1-critica").await;
    let frontend = tag(&env, "frontend").await;
    let b = board(&env, "Priority", &[critical, high]).await;
    let (open, closed) = (env.wi("task", None).await, env.wi("task", None).await);
    env.close(closed).await.expect("close");
    for wi in [open, closed] {
        for other in [frontend, longer, critical] {
            assert_eq!(apply(&env, wi, other).await.1, Vec::<String>::new());
        }
        let since = log_len(&env).await;
        assert_eq!(
            apply(&env, wi, high).await,
            (
                vec![
                    "frontend".to_owned(),
                    "prioridade-x::1-critica".to_owned(),
                    "prioridade::2-alta".to_owned()
                ],
                vec!["prioridade::1-critica".to_owned()]
            )
        );
        assert_eq!(apply(&env, wi, simple).await.1, ["prioridade::2-alta"]);
        assert_eq!(apply(&env, wi, critical).await.1, ["prioridade"]);
        let rest = [frontend, longer];
        let with = |t: u16| [rest[0], rest[1], t];
        assert_eq!(
            modified(&env, since).await,
            [
                (wi, vec![retagged(&with(critical), &with(high))]),
                (wi, vec![retagged(&with(high), &with(simple))]),
                (wi, vec![retagged(&with(simple), &with(critical))]),
            ]
        );
        let since = log_len(&env).await;
        let error = assert_code(
            env.services()
                .work_items()
                .apply_tag(&env.member.caller, PROJECT, wi, &critical.to_string())
                .await,
            Code::TagAlreadyApplied,
        );
        assert_eq!(error.requirement(), Some("FR-TAG-006"));
        assert_eq!(modified(&env, since).await, []);
    }
    assert_eq!(holding(&env, b, open).await, [on(critical)]);
    apply(&env, open, high).await;
    assert_eq!(holding(&env, b, open).await, [on(high)]);
    apply(&env, open, simple).await;
    assert_eq!(
        holding(&env, b, open).await,
        [OPEN],
        "no column has its tags"
    );
    assert_eq!(holding(&env, b, closed).await, [CLOSED]);
    env.stop().await;
}

/// FR-CLI-024, FR-TAG-017, FR-TAG-018 on the WEB API: the application answers the Work Item with
/// `replaced_tags`; the two refusals are 409 `TAG_NAME_CONFLICT` with their data.
#[tokio::test]
async fn fr_cli_024_the_web_api_gives_the_tags_replaced_and_the_conflicts() {
    let env = Env::start().await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let urgency = tag(&env, "urgencia").await;
    let wi = env.wi("task", None).await;
    apply(&env, wi, critical).await;
    apply(&env, wi, urgency).await;
    let token = env.token(env.member.id).await;
    let api = format!("/api/v1/projects/{PROJECT}");

    let response = env
        .server
        .client()
        .api(
            Method::PUT,
            &format!("{api}/workitems/{wi}/tags/{high}"),
            &token,
        )
        .send()
        .await
        .expect("apply");
    let (status, body) = json(response).await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["id"], json!(wi));
    let ids = |tags: &serde_json::Value| -> Vec<u64> {
        tags.as_array()
            .expect("tags")
            .iter()
            .filter_map(|t| t["id"].as_u64())
            .collect()
    };
    assert_eq!(ids(&body["tags"]), [u64::from(high), u64::from(urgency)]);
    assert_eq!(
        body["replaced_tags"],
        json!([{"id": critical, "name": "prioridade", "value": "1-critica", "color": null, "desc": null}])
    );

    let response = env
        .server
        .client()
        .api(Method::POST, &format!("{api}/workitems"), &token)
        .json(&json!({"kind": "task", "title": "t", "desc": "d", "tags": [high, critical]}))
        .send()
        .await
        .expect("create");
    let (status, body) = json(response).await;
    assert_problem(status, &body, 409, "TAG_NAME_CONFLICT");
    assert_eq!(body["requirement"], "FR-TAG-017");
    assert_eq!(
        body["conflicting_tags"],
        json!(["prioridade::1-critica", "prioridade::2-alta"])
    );

    let response = env
        .server
        .client()
        .api(Method::PATCH, &format!("{api}/tags/{urgency}"), &token)
        .json(&json!({"name": "prioridade"}))
        .send()
        .await
        .expect("rename");
    let (status, body) = json(response).await;
    assert_problem(status, &body, 409, "TAG_NAME_CONFLICT");
    assert_eq!(body["requirement"], "FR-TAG-018");
    assert_eq!(body["conflicting_items"], json!([wi]));
    env.stop().await;
}

// ---- creation ------------------------------------------------------------------------------

/// FR-TAG-017, FR-WI-039: two different tags of one name refuse the creation, name both, create
/// nothing and leave no entry; one tag given twice is applied once.
#[tokio::test]
async fn fr_tag_017_a_creation_with_two_tags_of_one_name_is_refused() {
    let env = Env::start().await;
    let simple = tag(&env, "prioridade").await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let frontend = tag(&env, "frontend").await;
    let first = env.wi("task", None).await;
    let since = log_len(&env).await;
    let create = async |tags: &[u16]| {
        let input = NewWorkItemInput {
            tags: tags.iter().map(ToString::to_string).collect(),
            ..new_wi("task", None)
        };
        env.create(&env.member.caller, &input).await
    };
    for (tags, named) in [
        (
            [critical, frontend, simple],
            ["prioridade", "prioridade::1-critica"],
        ),
        (
            [high, critical, frontend],
            ["prioridade::1-critica", "prioridade::2-alta"],
        ),
    ] {
        let error = assert_code(create(&tags).await, Code::TagNameConflict);
        assert_eq!(error.requirement(), Some("FR-TAG-017"));
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::ConflictingTags(
                named.map(str::to_owned).to_vec()
            ))
        );
        for name in named {
            assert!(error.detail().contains(name), "{error}");
        }
    }
    assert_eq!(log_len(&env).await, since);
    let created = create(&[critical, frontend, critical])
        .await
        .expect("create");
    assert!(created > first);
    assert_eq!(
        tags_of(&env, created).await,
        ["frontend", "prioridade::1-critica"]
    );
    env.stop().await;
}

// ---- bulk edit -----------------------------------------------------------------------------

/// FR-VIEW-101, FR-TAG-016: each tag added ends as the only one of its name on every Work Item,
/// with one entry each; a tag in both lists replaces none. FR-VIEW-102, FR-TAG-017: two tags to
/// apply of one name refuse the whole operation, unless one of them is also to remove.
#[tokio::test]
async fn fr_view_101_102_a_bulk_edit_replaces_and_refuses() {
    let env = Env::start().await;
    let simple = tag(&env, "prioridade").await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let low = tag(&env, "prioridade::3-baixa").await;
    let t20 = env.wi("task", None).await;
    let t27 = env.wi("task", None).await;
    let t28 = env.wi("task", None).await;
    apply(&env, t20, critical).await;
    apply(&env, t27, simple).await;
    let b = board(&env, "Priority", &[critical, high]).await;

    let since = log_len(&env).await;
    let error = assert_code(
        bulk(&env, &retag(&[t20, t27], &[high, low], &[])).await,
        Code::TagNameConflict,
    );
    assert_eq!(error.requirement(), Some("FR-TAG-017"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::ConflictingTags(vec![
            "prioridade::2-alta".to_owned(),
            "prioridade::3-baixa".to_owned()
        ]))
    );
    // In both lists: it ends removed and replaces nothing.
    bulk_ok(&env, &retag(&[t20], &[high], &[high])).await;
    assert_eq!(log_len(&env).await, since);
    assert_eq!(tags_of(&env, t20).await, ["prioridade::1-critica"]);

    bulk_ok(&env, &retag(&[t20, t27, t28], &[high], &[])).await;
    assert_eq!(
        modified(&env, since).await,
        [
            (t20, vec![retagged(&[critical], &[high])]),
            (t27, vec![retagged(&[simple], &[high])]),
            (t28, vec![retagged(&[], &[high])]),
        ]
    );
    for wi in [t20, t27, t28] {
        assert_eq!(tags_of(&env, wi).await, ["prioridade::2-alta"]);
        assert_eq!(holding(&env, b, wi).await, [on(high)]);
    }
    // Again: accepted, nothing changes.
    let since = log_len(&env).await;
    bulk_ok(&env, &retag(&[t20, t27, t28], &[high], &[])).await;
    assert_eq!(log_len(&env).await, since);
    // One of the two is also to remove: only the other counts.
    bulk_ok(&env, &retag(&[t20], &[critical, low], &[low])).await;
    assert_eq!(tags_of(&env, t20).await, ["prioridade::1-critica"]);
    env.stop().await;
}

// ---- card move -----------------------------------------------------------------------------

/// FR-KBN-019, FR-TAG-016, FR-AUD-021: a move to a tag column removes the other tags of the name
/// of its tag, whatever the source column and whether or not they are columns; the other names
/// stay; one entry, with the tags and the column.
#[tokio::test]
async fn fr_kbn_019_a_move_removes_the_other_tags_of_the_name_of_the_column() {
    let env = Env::start().await;
    let doing = tag(&env, "status::doing").await;
    let review = tag(&env, "status::review").await;
    let blocked = tag(&env, "status::blocked").await;
    let simple = tag(&env, "status").await;
    let frontend = tag(&env, "frontend").await;
    let b = board(&env, "Flow", &[doing, review]).await;
    let other = board(&env, "Simple", &[simple]).await;

    let wi = env.wi("task", None).await;
    apply(&env, wi, blocked).await;
    apply(&env, wi, frontend).await;
    let since = log_len(&env).await;
    assert_eq!(
        move_card(&env, b, wi, OPEN, on(review)).await,
        ["frontend", "status::review"]
    );
    let entries = modified(&env, since).await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    let fields: Vec<_> = entries[0].1.iter().map(AuditChange::field).collect();
    assert_eq!(fields, ["tags", "board_column"]);
    assert_eq!(
        entries[0].1[0],
        retagged(&[blocked, frontend], &[review, frontend])
    );
    assert_eq!(holding(&env, b, wi).await, [on(review)]);

    // Scoped to simple on the other board, which takes it out of its column on the first.
    assert_eq!(
        move_card(&env, other, wi, OPEN, on(simple)).await,
        ["frontend", "status"]
    );
    assert_eq!(holding(&env, b, wi).await, [OPEN]);

    // Out of `closed`, simple to scoped.
    env.close(wi).await.expect("close");
    assert_eq!(
        move_card(&env, b, wi, CLOSED, on(doing)).await,
        ["frontend", "status::doing"]
    );
    assert!(env.get(wi).await.item.closeddt().is_none());
    assert_eq!(holding(&env, other, wi).await, [OPEN]);
    // To `open`: only the tag of the source column.
    assert_eq!(move_card(&env, b, wi, on(doing), OPEN).await, ["frontend"]);
    env.stop().await;
}

// ---- edit of a tag -------------------------------------------------------------------------

/// FR-TAG-018, FR-TAG-009: a new `name` that gives a Work Item, open or closed, a second tag of
/// that name is refused, names every such Work Item in ascending order and changes nothing; it is
/// accepted when no Work Item has both, and so is any change of the `value` alone. FR-TAG-007
/// still applies.
#[tokio::test]
async fn fr_tag_018_a_rename_that_brings_two_tags_of_one_name_together_is_refused() {
    let env = Env::start().await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let urgent = tag(&env, "urgencia::alta").await;
    let mut both = Vec::new();
    for prio in [critical, high, critical] {
        let wi = env.wi("task", None).await;
        apply(&env, wi, urgent).await;
        apply(&env, wi, prio).await;
        both.push(wi);
    }
    // One with each tag alone, which no rename touches.
    let (alone, prio_only) = (env.wi("task", None).await, env.wi("task", None).await);
    apply(&env, alone, urgent).await;
    apply(&env, prio_only, critical).await;
    env.close(both[0]).await.expect("close");

    let since = log_len(&env).await;
    // Refused with another field changed too, and from either side.
    let patch = TagPatch {
        value: Some(Some("nova".to_owned())),
        ..to_name("prioridade")
    };
    for (id, patch, items) in [
        (urgent, to_name("prioridade"), both.clone()),
        (urgent, patch, both.clone()),
        (critical, to_name("urgencia"), vec![both[0], both[2]]),
    ] {
        let error = assert_code(rename(&env, id, patch).await, Code::TagNameConflict);
        assert_eq!(error.requirement(), Some("FR-TAG-018"));
        for wi in &items {
            assert!(error.detail().contains(&format!("#{wi}")), "{error}");
        }
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::ConflictingItems(items))
        );
    }
    assert_eq!(log_len(&env).await, since);
    assert_eq!(
        tags_of(&env, both[0]).await,
        ["prioridade::1-critica", "urgencia::alta"]
    );
    // FR-TAG-007 comes first when the whole tag exists already.
    let exists = TagPatch {
        value: Some(Some("2-alta".to_owned())),
        ..to_name("prioridade")
    };
    assert_code(rename(&env, urgent, exists).await, Code::TagDuplicate);

    // The value alone: changed, and cleared.
    let value = |value: Option<&str>| TagPatch {
        value: Some(value.map(str::to_owned)),
        ..TagPatch::default()
    };
    rename(&env, critical, value(Some("1-maxima")))
        .await
        .expect("a new value");
    rename(&env, critical, value(None)).await.expect("no value");
    assert_eq!(
        tags_of(&env, both[0]).await,
        ["prioridade", "urgencia::alta"]
    );
    // The same name given again is no change of it.
    rename(&env, critical, to_name("prioridade"))
        .await
        .expect("the same name");

    // A name of no other tag, and a name whose tags share no Work Item with it.
    rename(&env, urgent, to_name("pressa"))
        .await
        .expect("a free name");
    let area = tag(&env, "area::web").await;
    apply(&env, alone, area).await;
    let spare = tag(&env, "zona::norte").await;
    apply(&env, prio_only, spare).await;
    rename(&env, spare, to_name("area"))
        .await
        .expect("no Work Item has both");
    assert_eq!(
        tags_of(&env, prio_only).await,
        ["area::norte", "prioridade"]
    );
    env.stop().await;
}

// ---- tags stored before the rule -------------------------------------------------------------

/// FR-TAG-020: two tags of one name stored before the rule stay through every other change, and
/// refuse none; applying one that it has is still refused; applying a third, removing the excess
/// or renaming keeps to the rule.
#[tokio::test]
async fn fr_tag_020_tags_stored_before_the_rule_stay_until_one_is_applied() {
    let env = Env::start().await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let low = tag(&env, "prioridade::3-baixa").await;
    let frontend = tag(&env, "frontend").await;
    let wi = env.wi("task", None).await;
    let removed = env.wi("task", None).await;
    for id in [wi, removed] {
        store(&env, id, &[critical, high]).await;
    }
    let two = ["prioridade::1-critica", "prioridade::2-alta"];

    env.patch(
        wi,
        &WorkItemPatch {
            title: Some(Some("Other".to_owned())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("title");
    env.close(wi).await.expect("close");
    env.reopen(wi).await.expect("reopen");
    let (after, replaced) = apply(&env, wi, frontend).await;
    assert_eq!((after.len(), replaced), (3, Vec::new()));
    let items = env.services().work_items();
    items
        .remove_tag(&env.member.caller, PROJECT, wi, &frontend.to_string())
        .await
        .expect("remove");
    bulk_ok(
        &env,
        &BulkEditInput {
            assignee: Some(Some(planner_business_contracts::dto::UserInput::from(
                env.member.id,
            ))),
            ..retag(&[wi], &[frontend], &[])
        },
    )
    .await;
    bulk_ok(&env, &retag(&[wi], &[], &[frontend])).await;
    assert_eq!(tags_of(&env, wi).await, two);
    assert_code(
        items
            .apply_tag(&env.member.caller, PROJECT, wi, &high.to_string())
            .await,
        Code::TagAlreadyApplied,
    );
    assert_eq!(tags_of(&env, wi).await, two);
    // A change of the value of one of them is no change of the name.
    rename(
        &env,
        critical,
        TagPatch {
            value: Some(Some("1-maxima".to_owned())),
            ..TagPatch::default()
        },
    )
    .await
    .expect("the value of one of two");

    let since = log_len(&env).await;
    assert_eq!(
        apply(&env, wi, low).await,
        (
            vec!["prioridade::3-baixa".to_owned()],
            vec![
                "prioridade::1-maxima".to_owned(),
                "prioridade::2-alta".to_owned()
            ]
        )
    );
    assert_eq!(
        modified(&env, since).await,
        [(wi, vec![retagged(&[critical, high], &[low])])]
    );
    items
        .remove_tag(&env.member.caller, PROJECT, removed, &critical.to_string())
        .await
        .expect("remove the excess");
    assert_eq!(tags_of(&env, removed).await, ["prioridade::2-alta"]);
    env.stop().await;
}

/// FR-VIEW-100, FR-VIEW-101, FR-TAG-020: a bulk edit that adds a tag the Work Item already has
/// beside another of its name leaves it alone, with one entry; one that has it alone does not
/// change.
#[tokio::test]
async fn fr_view_101_a_bulk_edit_resolves_the_tags_stored_before_the_rule() {
    let env = Env::start().await;
    let critical = tag(&env, "prioridade::1-critica").await;
    let high = tag(&env, "prioridade::2-alta").await;
    let (t20, t27) = (env.wi("task", None).await, env.wi("task", None).await);
    store(&env, t20, &[critical, high]).await;
    apply(&env, t27, high).await;
    let since = log_len(&env).await;
    bulk_ok(&env, &retag(&[t20, t27], &[high], &[])).await;
    for wi in [t20, t27] {
        assert_eq!(tags_of(&env, wi).await, ["prioridade::2-alta"]);
    }
    assert_eq!(
        modified(&env, since).await,
        [(t20, vec![retagged(&[critical, high], &[high])])]
    );
    env.stop().await;
}

/// FR-KBN-019, FR-TAG-020: a card moved to a column whose tag its Work Item already has loses the
/// other tags of that name, from a tag column and from `closed`; the cards follow.
#[tokio::test]
async fn fr_kbn_019_a_move_resolves_the_tags_stored_before_the_rule() {
    let env = Env::start().await;
    let doing = tag(&env, "status::doing").await;
    let review = tag(&env, "status::review").await;
    let blocked = tag(&env, "status::blocked").await;
    let (open, closed) = (env.wi("task", None).await, env.wi("task", None).await);
    for wi in [open, closed] {
        store(&env, wi, &[doing, review, blocked]).await;
    }
    env.close(closed).await.expect("close");
    // The board comes after the tags, so its columns hold the cards they give.
    let b = board(&env, "Flow", &[doing, review]).await;
    assert_eq!(holding(&env, b, open).await, [on(doing), on(review)]);
    let since = log_len(&env).await;
    assert_eq!(
        move_card(&env, b, open, on(doing), on(review)).await,
        ["status::review"]
    );
    assert_eq!(
        move_card(&env, b, closed, CLOSED, on(review)).await,
        ["status::review"]
    );
    for wi in [open, closed] {
        assert_eq!(holding(&env, b, wi).await, [on(review)]);
    }
    let entries = modified(&env, since).await;
    assert_eq!(entries.len(), 2);
    for (_, changes) in &entries {
        assert!(
            changes.contains(&retagged(&[doing, review, blocked], &[review])),
            "{changes:?}"
        );
    }
    env.stop().await;
}
