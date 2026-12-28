//! What the business layer reads in an input that both applications pass on as given (FR-PLT-034 to
//! FR-PLT-036): the numbers of the fields, the users, the tags, the dates and the filter, and the
//! order of the refusals.

mod support;

use planner_business::internal::input::{whole, wip_limit};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardPatch, BulkEditInput, CardMoveInput, ColumnOrderInput, CommentPatch, FilterInput,
    GanttFilterInput, MemberPatch, NewBoardInput, NewCommentInput, NewReleaseInput,
    NewWorkItemInput, ReleasePatch, SprintPatch, TagPatch, UserInput, WorkItemListInput,
    WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::access::IAccessService as _;
use planner_business_contracts::services::boards::IBoardService as _;
use planner_business_contracts::services::comments::ICommentService as _;
use planner_business_contracts::services::releases::IReleaseService as _;
use planner_business_contracts::services::sprints::ISprintService as _;
use planner_business_contracts::services::tags::ITagService as _;
use planner_business_contracts::services::views::IViewService as _;
use planner_business_contracts::services::work_items::IWorkItemService as _;
use planner_domain::enums::Role;
use planner_domain::ids::SprintId;
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::WipLimit;
use support::*;

/// Every refused field, with its code and its requirement.
fn refused<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
) -> Vec<(String, FieldCode, &'static str)> {
    assert_code(result, Code::ValidationFailed)
        .errors()
        .iter()
        .map(|e| (e.field.to_string(), e.code, e.requirement))
        .collect()
}

/// The tags that a `NOT_FOUND` names, with its requirement.
fn missing<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
) -> (Vec<String>, Option<&'static str>) {
    let error = assert_code(result, Code::NotFound);
    let Some(ErrorExtension::MissingTags(tags)) = error.extension() else {
        panic!("no missing tags: {error:?}");
    };
    (tags.clone(), error.requirement())
}

fn task() -> NewWorkItemInput {
    NewWorkItemInput {
        kind: Some("task".to_owned()),
        title: Some("T".to_owned()),
        desc: Some("D".to_owned()),
        ..NewWorkItemInput::default()
    }
}

/// FR-PLT-036: a value that is no number of its field is refused with the other fields of the
/// request, whatever makes it so; spaces around a number and an empty value are not.
#[tokio::test]
async fn fr_plt_036_a_field_that_takes_a_number_refuses_another_value() {
    let p = Proj::new().await;
    let unit = p.w.work_items_unit();
    for bad in ["abc", "1.5", "-1", "+1", "1e2", "4294967296", "0x1", "1 2"] {
        let given = || Some(bad.to_owned());
        let new = NewWorkItemInput {
            title: None,
            parent: given(),
            sprint: given(),
            release: given(),
            assignee: Some(UserInput::Id(bad.to_owned())),
            ..task()
        };
        let fields: Vec<(String, FieldCode)> =
            refused(unit.create_work_item(&p.member_c(), p.name, &new).await)
                .into_iter()
                .map(|(field, code, _)| (field, code))
                .collect();
        let malformed = |field: &str| (field.to_owned(), FieldCode::Malformed);
        for field in ["parent", "sprint", "release", "assignee"] {
            assert!(fields.contains(&malformed(field)), "{bad}: {fields:?}");
        }
        assert!(
            fields.contains(&("title".to_owned(), FieldCode::Required)),
            "{bad}: with the other fields"
        );
    }

    // A user given as a text of digits is that id (FR-CLI-018).
    let member = p.member.get();
    let assigned = unit
        .create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                assignee: Some(UserInput::IdOrEmail(format!(" {member} "))),
                ..task()
            },
        )
        .await
        .expect("created");
    assert_eq!(assigned.assignee.map(|user| user.id), Some(p.member));

    // Spaces around it; empty is none.
    let parent = p.wi("userstory", "Story").await;
    let created = unit
        .create_work_item(
            &p.member_c(),
            p.name,
            &NewWorkItemInput {
                parent: Some(format!(" {parent} ")),
                sprint: Some(" ".to_owned()),
                release: Some(String::new()),
                assignee: Some(UserInput::Id(String::new())),
                ..task()
            },
        )
        .await
        .expect("created");
    assert_eq!(
        created.item.parent().map(|parent| parent.id.get()),
        Some(parent)
    );
    assert!(created.item.sprint().is_none() && created.assignee.is_none());
    // In a change, empty clears.
    let patch = WorkItemPatch {
        parent: Some(Some(String::new())),
        ..WorkItemPatch::default()
    };
    let changed = unit
        .update_work_item(&p.member_c(), p.name, created.item.id.get(), &patch)
        .await
        .expect("changed");
    assert_eq!(changed.item.parent(), None);
}

/// FR-PLT-036: the numbers of a move, of a reorder, of a bulk edit and of the Gantt filters.
#[tokio::test]
async fn fr_plt_036_the_numbers_of_the_other_operations() {
    let p = Proj::new().await;
    let bad = || Some("abc".to_owned());
    let moved = CardMoveInput {
        wiid: bad(),
        from: bad(),
        to: bad(),
        anchor: bad(),
        place: Some("before".to_owned()),
    };
    let boards = p.w.boards_unit();
    let fields: Vec<String> = refused(boards.move_card(&p.member_c(), p.name, 1, &moved).await)
        .into_iter()
        .map(|(field, code, _)| {
            assert_eq!(code, FieldCode::Malformed, "{field}");
            field
        })
        .collect();
    assert_eq!(fields, ["wiid", "to", "from", "anchor"]);

    for (order, field) in [
        (
            ColumnOrderInput {
                wiids: vec!["1".to_owned(), String::new()],
                ..ColumnOrderInput::default()
            },
            // The field of the order (FR-KBN-025).
            "wiid",
        ),
        (
            ColumnOrderInput {
                wiid: bad(),
                place: Some("end".to_owned()),
                ..ColumnOrderInput::default()
            },
            "wiid",
        ),
    ] {
        let fields = refused(
            boards
                .reorder_column(&p.member_c(), p.name, 1, 1, &order)
                .await,
        );
        assert_eq!(fields.len(), 1, "{fields:?}");
        assert_eq!(
            (fields[0].0.as_str(), fields[0].1),
            (field, FieldCode::Malformed)
        );
    }

    let bulk = BulkEditInput {
        wiids: vec!["x".to_owned()],
        ..BulkEditInput::default()
    };
    let fields = refused(
        p.w.work_items_unit()
            .bulk_update_work_items(&p.member_c(), p.name, &bulk)
            .await,
    );
    assert!(
        fields
            .iter()
            .any(|(field, code, _)| field == "wiids" && *code == FieldCode::Malformed),
        "{fields:?}"
    );

    let views = p.w.views();
    let gantt = |sprint: &str, release: &str| GanttFilterInput {
        sprint: Some(sprint.to_owned()),
        release: Some(release.to_owned()),
    };
    let fields = refused(
        views
            .gantt(&p.viewer_c(), p.name, &gantt("abc", "-1"))
            .await,
    );
    assert_eq!(
        fields,
        [
            ("sprint".to_owned(), FieldCode::Malformed, "FR-VIEW-006"),
            ("release".to_owned(), FieldCode::Malformed, "FR-VIEW-006"),
        ]
    );
    // N3 and D24 of the layer audit: spaces around it, and empty as any.
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-30").await;
    let view = views
        .gantt(&p.viewer_c(), p.name, &gantt(&format!(" {sprint} "), ""))
        .await
        .expect("chart");
    assert_eq!(view.sprint.map(SprintId::get), Some(sprint));
    assert_eq!(view.release, None);
}

/// FR-TAG-021 (web-api.md, Tag designation): only digits are an id; any other value is the written
/// form, exact. A tag that does not exist is refused after the permission check, by the values
/// given.
#[tokio::test]
async fn fr_tag_021_a_tag_is_named_by_id_or_by_written_form() {
    let p = Proj::new().await;
    let scoped = p.tag("area", Some("ui")).await;
    let simple = p.tag("area", None).await;
    let item = p.wi("task", "Task").await;
    let items = p.w.work_items_unit();
    for (given, id) in [
        ("area::ui".to_owned(), scoped),
        ("area".to_owned(), simple),
        (scoped.to_string(), scoped),
        (format!("0{simple}"), simple),
    ] {
        let applied = items
            .apply_tag(&p.member_c(), p.name, item, &given)
            .await
            .expect("applied");
        assert_eq!(applied.detail.tags[0].id.get(), id, "{given}");
        let read =
            p.w.tags_unit()
                .get_tag(&p.viewer_c(), p.name, &given)
                .await
                .expect("read");
        assert_eq!(read.id.get(), id, "{given}");
    }

    for given in [
        "area::",
        "Area",
        "area:ui",
        "::ui",
        "9999999999",
        "no-such",
        "",
    ] {
        let patch = TagPatch::default();
        let expected = (vec![given.to_owned()], Some("FR-TAG-021"));
        assert_eq!(
            missing(items.apply_tag(&p.member_c(), p.name, item, given).await),
            expected
        );
        assert_eq!(
            missing(items.remove_tag(&p.member_c(), p.name, item, given).await),
            expected
        );
        let tags = p.w.tags_unit();
        assert_eq!(
            missing(tags.get_tag(&p.viewer_c(), p.name, given).await),
            expected
        );
        assert_eq!(
            missing(tags.update_tag(&p.member_c(), p.name, given, &patch).await),
            expected
        );
        // Who may not write learns nothing about the tag.
        for tag in [given, "area::ui"] {
            assert_role_refusal(
                items.apply_tag(&p.viewer_c(), p.name, item, tag).await,
                Some(Role::Viewer),
                Role::Member,
            );
            assert_role_refusal(
                tags.delete_tag(&p.viewer_c(), p.name, tag).await,
                Some(Role::Viewer),
                Role::Member,
            );
        }
    }
}

/// FR-WI-039, FR-KBN-020: the tags of a new Work Item and of a board; every one that does not exist
/// is named, in the order given, and nothing is created. A tag named twice is one.
#[tokio::test]
async fn fr_wi_039_the_tags_of_a_new_work_item_and_of_a_board() {
    let p = Proj::new().await;
    let ui = p.tag("area", Some("ui")).await;
    let items = p.w.work_items_unit();
    let tags = |tags: &[&str]| tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>();
    let before = p.log().await.len();
    let new = |given: &[&str]| NewWorkItemInput {
        tags: tags(given),
        ..task()
    };
    assert_eq!(
        missing(
            items
                .create_work_item(
                    &p.member_c(),
                    p.name,
                    &new(&["zz", "area::ui", "900", "zz"])
                )
                .await
        ),
        (tags(&["zz", "900"]), Some("FR-WI-039"))
    );
    assert_role_refusal(
        items
            .create_work_item(&p.viewer_c(), p.name, &new(&["zz"]))
            .await,
        Some(Role::Viewer),
        Role::Member,
    );
    let board = |given: &[&str]| NewBoardInput {
        name: Some("Main".to_owned()),
        tags: tags(given),
    };
    let boards = p.w.boards_unit();
    assert_eq!(
        missing(
            boards
                .create_board(&p.owner_c(), p.name, &board(&["area::ui", "zz"]))
                .await
        ),
        (tags(&["zz"]), Some("FR-TAG-021"))
    );
    assert_role_refusal(
        boards
            .create_board(&p.member_c(), p.name, &board(&["zz"]))
            .await,
        Some(Role::Member),
        Role::Owner,
    );
    assert_eq!(p.log().await.len(), before, "nothing written");

    let created = items
        .create_work_item(&p.member_c(), p.name, &new(&["area::ui", &ui.to_string()]))
        .await
        .expect("created");
    let detail = items
        .get_work_item(&p.member_c(), p.name, created.item.id.get())
        .await
        .expect("read");
    assert_eq!(detail.tags.len(), 1);
    // Two names of one tag are two columns of it.
    assert_code(
        boards
            .create_board(&p.owner_c(), p.name, &board(&["area::ui", &ui.to_string()]))
            .await,
        Code::KbnDuplicateColumn,
    );
}

/// N5 of the layer audit: a new Release with an empty release date has none, as with `null`; a date
/// is still refused (FR-REL-019).
#[tokio::test]
async fn an_empty_release_date_of_a_new_release_is_absent() {
    let p = Proj::new().await;
    let unit = p.w.releases_unit();
    let release = |name: &str, date: Option<&str>| NewReleaseInput {
        name: Some(name.to_owned()),
        releaseddt: date.map(str::to_owned),
        ..NewReleaseInput::default()
    };
    for (name, date) in [("1", None), ("2", Some("")), ("3", Some("  "))] {
        unit.create_release(&p.member_c(), p.name, &release(name, date))
            .await
            .unwrap_or_else(|e| panic!("{date:?}: {e}"));
    }
    let fields = refused(
        unit.create_release(&p.member_c(), p.name, &release("4", Some("2026-06-01")))
            .await,
    );
    assert_eq!(
        (fields[0].0.as_str(), fields[0].1),
        ("releaseddt", FieldCode::NotSettable)
    );
}

/// FR-WI-012: `starteddt` without seconds, as a browser gives a whole minute, is that minute.
#[tokio::test]
async fn fr_wi_012_starteddt_takes_a_whole_minute() {
    let p = Proj::new().await;
    let unit = p.w.work_items_unit();
    for given in ["2026-06-01T10:11", "2026-06-01T10:11Z"] {
        let created = unit
            .create_work_item(
                &p.member_c(),
                p.name,
                &NewWorkItemInput {
                    starteddt: Some(given.to_owned()),
                    ..task()
                },
            )
            .await
            .expect("created");
        assert_eq!(
            created.item.starteddt,
            Some(at_ms("2026-06-01T10:11:00")),
            "{given}"
        );
    }
    for bad in ["2026-06-01T10", "2026-06-01T10:11:", "2026-06-01 10:11"] {
        let new = NewWorkItemInput {
            starteddt: Some(bad.to_owned()),
            ..task()
        };
        let fields = refused(unit.create_work_item(&p.member_c(), p.name, &new).await);
        assert_eq!(fields[0].0, "starteddt", "{bad}");
    }
}

/// TOQ-050, FR-WI-026: a start date-time left as a control shows it, in whole seconds or, when they
/// are zero, in whole minutes, keeps its milliseconds; another one replaces it. The value it was
/// edited from has only the form of the outputs.
#[tokio::test]
async fn toq_050_a_start_left_as_shown_keeps_its_milliseconds() {
    let p = Proj::new().await;
    let unit = p.w.work_items_unit();
    let item = p.wi("task", "Task").await;
    let edit = async |given: &str, stored: Option<&str>| {
        let patch = WorkItemPatch {
            starteddt: Some(Some(given.to_owned())),
            starteddt_stored: stored.map(str::to_owned),
            ..WorkItemPatch::default()
        };
        unit.update_work_item(&p.member_c(), p.name, item, &patch)
            .await
    };
    let stored = "2026-06-01T09:00:00.750Z";
    edit(stored, None).await.expect("stored");
    let entries = p.log().await.len();
    for shown in [
        "2026-06-01T09:00",
        "2026-06-01T09:00:00",
        "2026-06-01T09:00:00Z",
    ] {
        let kept = edit(shown, Some(stored)).await.expect("kept");
        assert_eq!(
            kept.item.starteddt.map(UtcDateTimeMs::format).as_deref(),
            Some(stored),
            "{shown}"
        );
    }
    assert_eq!(p.log().await.len(), entries, "nothing changed");
    for other in ["2026-06-01T09:00", "2026-06-01T09:00:00.75Z", "abc"] {
        assert_eq!(
            refused(edit("2026-06-01T09:00", Some(other)).await),
            [(
                "starteddt_stored".to_owned(),
                FieldCode::Malformed,
                "FR-WI-026"
            )],
            "{other}"
        );
    }
    let changed = edit("2026-06-01T09:01", Some(stored))
        .await
        .expect("changed");
    assert_eq!(changed.item.starteddt, Some(at_ms("2026-06-01T09:01:00")));
}

/// FR-CLI-018, FR-VIEW-040: an e-mail address in the assignee filter is a user for a token and no
/// value for the WEBSITE. The form of the filter is judged first, then the permission, then the
/// address.
#[tokio::test]
async fn fr_cli_018_an_email_in_the_filter_is_for_the_tokens() {
    let p = Proj::new().await;
    let items = p.w.work_items_unit();
    let list = async |caller: &Caller, pairs: &[(&str, &str)]| {
        let input = WorkItemListInput {
            filter: FilterInput {
                pairs: pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect(),
            },
            ..WorkItemListInput::default()
        };
        items.list_work_items(caller, p.name, &input).await
    };
    let unknown = ("assignee", "nobody@example.com");
    let fields = refused(list(&p.member_c(), &[unknown]).await);
    assert_eq!(
        (fields[0].0.as_str(), fields[0].1),
        ("assignee", FieldCode::Malformed)
    );

    let member = p.token_c(p.member).await;
    let error = assert_code(list(&member, &[unknown]).await, Code::NotFound);
    assert_eq!(error.requirement(), Some("FR-CLI-019"));
    let fields = refused(list(&member, &[unknown, ("bogus", "1")]).await);
    assert_eq!(
        (fields[0].0.as_str(), fields[0].1),
        ("bogus", FieldCode::UnknownField)
    );
    let outsider = p.token_c(p.outsider).await;
    assert_role_refusal(list(&outsider, &[unknown]).await, None, Role::Viewer);
}

/// FR-PLT-038: a field given as `null` that cannot be cleared is refused as an empty text of it is, on
/// every `PATCH`; the bulk edit refuses the state so, where an empty text is no choice made
/// (FR-VIEW-102); nothing changes, and a field that is not given stays as it is.
#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one refusal per operation")]
async fn fr_plt_038_null_on_a_field_that_cannot_be_cleared_is_refused() {
    let p = Proj::new().await;
    let wiid = p.wi("task", "Task").await;
    let tag = p.tag("bug", None).await;
    let sprint = p.sprint("One", "2026-01-05", "2026-01-16").await;
    let release = p.release("1.0", None).await;
    let board = NewBoardInput {
        name: Some("Main".to_owned()),
        tags: Vec::new(),
    };
    let board =
        p.w.boards_unit()
            .create_board(&p.owner_c(), p.name, &board)
            .await
            .expect("board");
    let comments = p.w.comments_unit();
    let note = NewCommentInput {
        kind: Some("NOTE".to_owned()),
        text: Some("Text".to_owned()),
    };
    let comment = comments
        .create_comment(&p.member_c(), p.name, wiid, &note)
        .await
        .expect("comment")
        .comment
        .id
        .get();
    let owner = p.owner_c();
    let start = p.log().await.len();
    let required = |field: &str| (field.to_owned(), FieldCode::Required, "FR-PLT-006");
    for given in [None, Some("  ".to_owned())] {
        let value = || Some(given.clone());
        let patch = WorkItemPatch {
            kind: value(),
            title: value(),
            desc: value(),
            // Cleared, had the others been accepted.
            planstart: Some(None),
            ..WorkItemPatch::default()
        };
        let items = p.w.work_items_unit();
        assert_eq!(
            refused(items.update_work_item(&owner, p.name, wiid, &patch).await),
            [required("kind"), required("title"), required("desc")]
        );
        let patch = CommentPatch { text: value() };
        assert_eq!(
            refused(
                comments
                    .update_comment(&owner, p.name, comment, &patch)
                    .await
            ),
            [required("text")]
        );
        let patch = TagPatch {
            name: value(),
            ..TagPatch::default()
        };
        assert_eq!(
            refused(
                p.w.tags_unit()
                    .update_tag(&owner, p.name, &tag.to_string(), &patch)
                    .await
            ),
            [required("name")]
        );
        let patch = SprintPatch {
            name: value(),
            startdt: value(),
            enddt: value(),
            ..SprintPatch::default()
        };
        assert_eq!(
            refused(
                p.w.sprints_unit()
                    .update_sprint(&owner, p.name, sprint, &patch)
                    .await
            ),
            [required("name"), required("startdt"), required("enddt")]
        );
        let patch = ReleasePatch {
            name: value(),
            ..ReleasePatch::default()
        };
        assert_eq!(
            refused(
                p.w.releases_unit()
                    .update_release(&owner, p.name, release, &patch)
                    .await
            ),
            [required("name")]
        );
        let patch = BoardPatch {
            name: value(),
            base: Some(Some(board.base())),
            ..BoardPatch::default()
        };
        assert_eq!(
            refused(
                p.w.boards_unit()
                    .update_board(&owner, p.name, board.id.get(), &patch)
                    .await
            ),
            [required("name")]
        );
        assert_eq!(
            refused(
                p.w.access()
                    .update_member(
                        &owner,
                        p.name,
                        &UserInput::from(p.member.get()),
                        &MemberPatch { role: value() },
                    )
                    .await
            ),
            [required("role")]
        );
    }

    let bulk = |state: Option<Option<&str>>, sprint: Option<Option<String>>| BulkEditInput {
        wiids: vec![wiid.to_string()],
        state: state.map(|state| state.map(str::to_owned)),
        sprint,
        ..BulkEditInput::default()
    };
    let items = p.w.work_items_unit();
    for sprint in [None, Some(Some(sprint.to_string()))] {
        assert_eq!(
            refused(
                items
                    .bulk_update_work_items(&owner, p.name, &bulk(Some(None), sprint))
                    .await
            ),
            [("state".to_owned(), FieldCode::Required, "FR-VIEW-102")]
        );
    }
    assert_eq!(
        refused(
            items
                .bulk_update_work_items(&owner, p.name, &bulk(Some(Some(" ")), None))
                .await
        ),
        [("changes".to_owned(), FieldCode::Required, "FR-VIEW-102")]
    );
    assert_eq!(p.log().await.len(), start, "nothing changed");
}

/// FR-KBN-036, FR-PLT-036: a WIP limit is a whole number written as in every other field, from 1 to
/// the largest.
#[test]
fn fr_kbn_036_a_wip_limit_is_read_as_every_other_number() {
    for (text, limit) in [("1", 1), ("007", 7), ("65535", 65_535)] {
        assert_eq!(wip_limit(text).map(WipLimit::get), Ok(limit), "{text}");
        assert_eq!(whole::<u32>(text), Some(u32::from(limit)), "{text}");
    }
    for text in [
        "+5",
        "1e2",
        "5.0",
        "1.5",
        "abc",
        "",
        "-",
        "--1",
        "0x1",
        "1 2",
        " 5",
        // What JSON gives with an exponent.
        "9223372036854775808",
        "-9223372036854775808",
        "99999999999999999999",
    ] {
        assert_eq!(wip_limit(text), Err(FieldCode::Malformed), "{text}");
        assert_eq!(whole::<u32>(text), None, "{text}");
    }
    for text in ["0", "-0", "-1", "65536", "9223372036854775807"] {
        assert_eq!(wip_limit(text), Err(FieldCode::OutOfRange), "{text}");
        assert_eq!(whole::<u16>(text).filter(|n| *n > 0), None, "{text}");
    }
}
