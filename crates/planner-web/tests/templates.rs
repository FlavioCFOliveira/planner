//! WEBSITE render tests (testing.md T9, task #66).
//!
//! Every template struct renders its empty, typical and maximal fixture (`common`) through
//! `render_buffer`, the path of the response helpers. Each output is parsed and checked
//! (`html`: parse errors, CSRF field, escaping, `UTC` marker, SE7) and compared with its
//! committed `insta` snapshot. Targeted tests follow: the LA29 flags drive the controls, a
//! nameless user reads `User #<id>` (LA32), the FR-PLT-008 formats, and each Gantt case of
//! FR-VIEW-011 to FR-VIEW-018.

mod common;
mod html;

use std::collections::BTreeSet;
use std::sync::LazyLock;

use askama::Template;
use common::{CSRF, REQUEST_ID, Variant, World, XSS};
use html::{Dom, attr, elements, strings, text, with_attr, with_class};
use planner_business_contracts::dto::{GanttRow, GanttView, UserCard, WorkItemTree};
use planner_web::templates as t;
use planner_web::templates::admin::{AdminProjectForm, AdminUserRow};
use planner_web::templates::audit::PlatformAuditPage;
use planner_web::templates::boards::{BoardConfig, BoardItems, BoardNew, BoardPage, BoardsPage};
use planner_web::templates::comments::{CommentFragment, Comments};
use planner_web::templates::gantt::{GanttFilters, GanttPage, LABEL_WIDTH, PX_PER_DAY};
use planner_web::templates::identity::{
    PhotoFragment, ProfileForm, ProfilePage, ProfilePath, UserCardFragment,
};
use planner_web::templates::layout::{ErrorFragment, ErrorPage, FieldError, Layout, Login};
use planner_web::templates::messages;
use planner_web::templates::oauth::RefusedPage;
use planner_web::templates::planning::{
    ReleaseFragment, ReleasesPage, SprintFragment, SprintsPage,
};
use planner_web::templates::projects::{MemberRow, Members, ProjectDesc, ProjectPage, UserSearch};
use planner_web::templates::tags::{TagForm, TagRows, TagsPage};
use planner_web::templates::tokens::TokenRow;
use planner_web::templates::work_items::{
    WorkItemBlocks, WorkItemDetailPage, WorkItemForm, WorkItemList, WorkItemRow, WorkItemSummary,
    WorkItemTags,
};
use planner_web::website::render::{RenderSize, render_buffer};

/// The three worlds, built once.
static WORLDS: LazyLock<[World; 3]> = LazyLock::new(|| Variant::ALL.map(World::new));

fn world(variant: Variant) -> &'static World {
    &WORLDS[Variant::ALL
        .iter()
        .position(|v| *v == variant)
        .expect("variant")]
}

/// Renders `template` as a response would, parses and validates it, and compares it with the
/// snapshot `name`.
fn check<T: Template + RenderSize>(name: &str, template: &T) -> Dom {
    let out = render_buffer(template).unwrap_or_else(|e| panic!("{name}: render failed: {e}"));
    let dom = html::parse(name, &out);
    html::validate(name, &dom, CSRF, &out);
    escaped(name, &dom);
    insta::assert_snapshot!(name, html::normalise(&out));
    dom
}

/// Renders, parses and validates `template` without a snapshot (targeted tests).
fn render<T: Template + RenderSize>(name: &str, template: &T) -> Dom {
    let out = render_buffer(template).unwrap_or_else(|e| panic!("{name}: render failed: {e}"));
    let dom = html::parse(name, &out);
    html::validate(name, &dom, CSRF, &out);
    escaped(name, &dom);
    dom
}

/// Wherever the payload's script text reaches the tree, the whole payload is there as text or
/// as an attribute value: none of it was parsed as markup.
fn escaped(name: &str, dom: &Dom) {
    for s in strings(dom) {
        if s.contains("alert(1)") {
            assert!(s.contains(XSS), "{name}: payload altered: {s:?}");
        }
    }
}

/// True when the payload reaches the output intact.
fn carries_payload(dom: &Dom) -> bool {
    strings(dom).iter().any(|s| s.contains(XSS))
}

/// One test per template struct: its three fixtures. `true` marks a struct with a text field,
/// whose maximal output must carry the payload intact (escaping, testing.md T9).
macro_rules! snapshots {
    ($($test:ident, $text:literal => |$w:ident| $build:expr;)+) => {$(
        #[test]
        fn $test() {
            for variant in Variant::ALL {
                let $w = world(variant);
                let template = $build;
                let name = format!("{}_{}", stringify!($test), variant.name());
                let dom = check(&name, &template);
                if $text && variant == Variant::Maximal {
                    assert!(carries_payload(&dom), "{name}: payload not rendered");
                }
            }
        }
    )+};
}

crate::every_template!(snapshots);
/// The templates without input fields have one fixture.
#[test]
fn fieldless_templates() {
    check("login", &Login::default());
    check("admin_project_form", &AdminProjectForm { csrf_token: CSRF });
    check("oauth_refused", &RefusedPage);
}

// ---------------------------------------------------------------------------------------------
// Rights and state flags drive the controls (LA29)
// ---------------------------------------------------------------------------------------------

/// The request attributes that make a control: htmx requests and the `planner.js` URLs.
const CONTROL_ATTRS: [&str; 8] = [
    "hx-get",
    "hx-post",
    "hx-put",
    "hx-patch",
    "hx-delete",
    "data-move-url",
    "data-order-url",
    "data-block-url",
];

/// Every control of `dom`, as `<attribute> <url>`.
fn controls(dom: &Dom) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    html::walk(dom.root(), &mut |n| {
        for a in CONTROL_ATTRS {
            if let Some(url) = attr(n, a) {
                out.insert(format!("{a} {url}"));
            }
        }
    });
    out
}

/// `with` minus `without`.
fn added(with: &BTreeSet<String>, without: &BTreeSet<String>) -> BTreeSet<String> {
    with.difference(without).cloned().collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// Renders `build` with every flag false, then with each flag alone, and checks that each flag
/// adds exactly its controls (LA29: a control is absent when its flag is false).
fn flags<const N: usize>(
    name: &str,
    expected: [&[&str]; N],
    build: impl Fn([bool; N]) -> BTreeSet<String>,
) {
    let none = build([false; N]);
    for (i, want) in expected.iter().enumerate() {
        let mut on = [false; N];
        on[i] = true;
        assert_eq!(
            added(&build(on), &none),
            set(want),
            "{name}: flag {i} alone"
        );
        let mut off = [true; N];
        off[i] = false;
        let all = build([true; N]);
        assert_eq!(
            added(&all, &build(off)),
            set(want),
            "{name}: every flag but {i}"
        );
    }
}

#[test]
fn sprint_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "sprint",
        [
            &["hx-get /projects/demo/sprints/3/edit"],
            &["hx-post /projects/demo/sprints/3/activate"],
            &["hx-post /projects/demo/sprints/3/close"],
            &["hx-delete /projects/demo/sprints/3"],
        ],
        |[can_edit, can_activate, can_close, can_delete]| {
            let mut view = w.sprint_view.clone();
            view.can_edit = can_edit;
            view.can_activate = can_activate;
            view.can_close = can_close;
            view.can_delete = can_delete;
            controls(&render(
                "sprint",
                &SprintFragment {
                    project: &w.project,
                    view: &view,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

#[test]
fn release_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "release",
        [
            &["hx-get /projects/demo/releases/1/edit"],
            &["hx-post /projects/demo/releases/1/release"],
            &["hx-delete /projects/demo/releases/1"],
        ],
        |[can_edit, can_release, can_delete]| {
            let mut view = w.release_view.clone();
            view.can_edit = can_edit;
            view.can_release = can_release;
            view.can_delete = can_delete;
            controls(&render(
                "release",
                &ReleaseFragment {
                    project: &w.project,
                    view: &view,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

#[test]
fn comment_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "comment",
        [
            &["hx-get /projects/demo/comments/1/edit"],
            &["hx-delete /projects/demo/comments/1"],
        ],
        |[can_edit, can_delete]| {
            let mut view = w.comment_view.clone();
            view.can_edit = can_edit;
            view.can_delete = can_delete;
            controls(&render(
                "comment",
                &CommentFragment {
                    project: &w.project,
                    view: &view,
                },
            ))
        },
    );
}

#[test]
fn work_item_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "wi_summary",
        [
            &[
                "hx-get /projects/demo/workitems/10/edit",
                // The Assign button follows `can_write` (FR-WI-029; business-outputs.md).
                "hx-get /projects/demo/workitems/10/assign",
                "hx-delete /projects/demo/workitems/10",
            ],
            &["hx-post /projects/demo/workitems/10/close"],
            &["hx-post /projects/demo/workitems/10/reopen"],
        ],
        |[can_write, can_close, can_reopen]| {
            let mut project = w.project.clone();
            project.can_write = can_write;
            let mut detail = w.detail.clone();
            detail.can_close = can_close;
            detail.can_reopen = can_reopen;
            controls(&render(
                "wi_summary",
                &WorkItemSummary {
                    project: &project,
                    detail: &detail,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

#[test]
fn token_flag_drives_revoke() {
    let w = world(Variant::Typical);
    flags(
        "token_row",
        [&["hx-post /tokens/5/revoke"]],
        |[can_revoke]| {
            let mut token = w.token.clone();
            token.can_revoke = can_revoke;
            controls(&render(
                "token_row",
                &TokenRow {
                    token: &token,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

#[test]
fn admin_user_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "admin_user_row",
        [
            &["hx-post /admin/users/3/deactivate"],
            &["hx-post /admin/users/3/reactivate"],
            &["hx-put /admin/users/3/admin"],
            &["hx-delete /admin/users/3/admin"],
        ],
        |[
            can_deactivate,
            can_reactivate,
            can_grant_admin,
            can_remove_admin,
        ]| {
            let mut view = w.admin_user.clone();
            view.can_deactivate = can_deactivate;
            view.can_reactivate = can_reactivate;
            view.can_grant_admin = can_grant_admin;
            view.can_remove_admin = can_remove_admin;
            controls(&render(
                "admin_user_row",
                &AdminUserRow {
                    view: &view,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

#[test]
fn board_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    let mut move_urls = vec!["data-move-url /projects/demo/boards/1/moves".to_owned()];
    move_urls.extend(w.board_view.columns.iter().map(|c| {
        format!(
            "data-order-url /projects/demo/boards/1/columns/{}/order",
            c.id.get()
        )
    }));
    let move_urls: Vec<&str> = move_urls.iter().map(String::as_str).collect();
    flags(
        "board",
        [&move_urls, &["hx-get /projects/demo/boards/1/edit"]],
        |[can_move, can_manage_settings]| {
            let mut board = w.board_view.clone();
            board.can_move = can_move;
            let mut project = w.project.clone();
            project.can_manage_settings = can_manage_settings;
            controls(&render(
                "board",
                &BoardPage {
                    caller: &w.caller,
                    project: &project,
                    board: &board,
                    options: &w.options,
                    filters: w.board_filters,
                },
            ))
        },
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one flags check per template that can_write governs"
)]
fn can_write_drives_the_project_controls() {
    let w = world(Variant::Typical);
    let with = |can_write: bool| {
        let mut project = w.project.clone();
        project.can_write = can_write;
        project
    };
    flags(
        "wi_list",
        [&["hx-get /projects/demo/workitems/new"]],
        |[on]| {
            controls(&render(
                "wi_list",
                &WorkItemList {
                    caller: &w.caller,
                    project: &with(on),
                    page: &w.work_items,
                    options: &w.options,
                    filters: w.wi_filters,
                },
            ))
        },
    );
    flags(
        "comments",
        [&["hx-get /projects/demo/workitems/10/comments/new"]],
        |[on]| {
            controls(&render(
                "comments",
                &Comments {
                    project: &with(on),
                    wiid: w.detail.item.id,
                    page: &w.comments,
                },
            ))
        },
    );
    flags(
        "sprints",
        [&["hx-get /projects/demo/sprints/new"]],
        |[on]| {
            controls(&render(
                "sprints",
                &SprintsPage {
                    caller: &w.caller,
                    project: &with(on),
                    page: &w.sprints,
                },
            ))
        },
    );
    flags(
        "releases",
        [&["hx-get /projects/demo/releases/new"]],
        |[on]| {
            controls(&render(
                "releases",
                &ReleasesPage {
                    caller: &w.caller,
                    project: &with(on),
                    page: &w.releases,
                },
            ))
        },
    );
    flags(
        "tags",
        [&[
            "hx-get /projects/demo/tags/new",
            "hx-get /projects/demo/tags/1/edit",
            "hx-delete /projects/demo/tags/1",
            "hx-get /projects/demo/tags/2/edit",
            "hx-delete /projects/demo/tags/2",
            "hx-get /projects/demo/tags/3/edit",
            "hx-delete /projects/demo/tags/3",
        ]],
        |[on]| {
            controls(&render(
                "tags",
                &TagsPage {
                    caller: &w.caller,
                    project: &with(on),
                    page: &w.tags,
                },
            ))
        },
    );
    flags(
        "wi_tags",
        [&[
            "hx-delete /projects/demo/workitems/10/tags/1",
            "hx-put /projects/demo/workitems/10/tags/2",
            "hx-put /projects/demo/workitems/10/tags/3",
        ]],
        |[on]| {
            controls(&render(
                "wi_tags",
                &WorkItemTags {
                    project: &with(on),
                    wiid: w.detail.item.id,
                    tags: &w.detail.tags,
                    tag_options: &w.tag_options,
                    csrf_token: CSRF,
                },
            ))
        },
    );
    flags(
        "wi_blocks",
        [&[
            "hx-delete /projects/demo/workitems/12/blocks/10?shown=10",
            "data-block-url /projects/demo/workitems/{id}/blocks/10?shown=10",
        ]],
        |[on]| {
            controls(&render(
                "wi_blocks",
                &WorkItemBlocks {
                    project: &with(on),
                    wiid: w.detail.item.id,
                    blocked_by: &w.detail.blocked_by,
                    blocks: &w.detail.blocks,
                    can_block: false,
                    csrf_token: CSRF,
                },
            ))
        },
    );
}

/// The "Blocks" add form renders only with `can_block`, independently of `can_write`, which
/// governs the "Blocked by" controls (business-outputs.md Rights and state flags; FR-WI-009).
#[test]
fn can_block_drives_the_blocks_form() {
    let w = world(Variant::Typical);
    flags(
        "wi_blocks",
        [
            &[
                "hx-delete /projects/demo/workitems/12/blocks/10?shown=10",
                "data-block-url /projects/demo/workitems/{id}/blocks/10?shown=10",
            ],
            &["data-block-url /projects/demo/workitems/10/blocks/{blocked_id}?shown=10"],
        ],
        |[can_write, can_block]| {
            let mut project = w.project.clone();
            project.can_write = can_write;
            controls(&render(
                "wi_blocks",
                &WorkItemBlocks {
                    project: &project,
                    wiid: w.detail.item.id,
                    blocked_by: &w.detail.blocked_by,
                    blocks: &w.detail.blocks,
                    can_block,
                    csrf_token: CSRF,
                },
            ))
        },
    );
    // The detail page passes `WorkItemDetail::can_block` to the fragment.
    for can_block in [false, true] {
        let mut detail = w.detail.clone();
        detail.can_block = can_block;
        let dom = render(
            "wi_detail",
            &WorkItemDetailPage {
                caller: &w.caller,
                project: &w.project,
                detail: &detail,
                children: &w.children,
                comments: &w.comments,
                tag_options: &w.tag_options,
            },
        );
        assert_eq!(
            with_attr(
                &dom,
                "data-block-url",
                "/projects/demo/workitems/10/blocks/{blocked_id}?shown=10"
            )
            .len(),
            usize::from(can_block)
        );
    }
}

#[test]
fn can_manage_settings_drives_the_settings_controls() {
    let w = world(Variant::Typical);
    let with = |on: bool| {
        let mut project = w.project.clone();
        project.can_manage_settings = on;
        project
    };
    flags("project_desc", [&["hx-get /projects/demo/edit"]], |[on]| {
        controls(&render(
            "project_desc",
            &ProjectDesc {
                project: &with(on),
                settings: &w.settings,
            },
        ))
    });
    flags(
        "members",
        [&[
            "hx-get /projects/demo/user-search",
            "hx-post /projects/demo/members",
            "hx-patch /projects/demo/members/2",
            "hx-delete /projects/demo/members/2",
            "hx-patch /projects/demo/members/3",
            "hx-delete /projects/demo/members/3",
        ]],
        |[on]| {
            controls(&render(
                "members",
                &Members {
                    caller: &w.caller,
                    project: &with(on),
                    page: &w.members,
                },
            ))
        },
    );
    flags("boards", [&["hx-get /projects/demo/boards/new"]], |[on]| {
        controls(&render(
            "boards",
            &BoardsPage {
                caller: &w.caller,
                project: &with(on),
                page: &w.boards,
            },
        ))
    });
}

#[test]
fn is_admin_shows_the_administration_links() {
    let w = world(Variant::Typical);
    let admin_links = |is_admin: bool| {
        let mut caller = w.caller.clone();
        caller.ctx.is_admin = is_admin;
        let dom = render("layout", &Layout { caller: &caller });
        elements(&dom, "a")
            .iter()
            .filter_map(|a| attr(a, "href"))
            .filter(|href| href.starts_with("/admin/"))
            .collect::<Vec<_>>()
    };
    assert_eq!(admin_links(false), Vec::<String>::new());
    assert_eq!(
        admin_links(true),
        ["/admin/projects", "/admin/users", "/admin/audit"]
    );
}

#[test]
fn has_photo_shows_the_photo_and_its_removal() {
    let w = world(Variant::Typical);
    for has_photo in [false, true] {
        let mut profile = w.profile.clone();
        profile.has_photo = has_photo;
        let dom = render(
            "photo",
            &PhotoFragment {
                profile: &profile,
                base: w.profile_path,
                csrf_token: CSRF,
            },
        );
        // The photo is a Tabler avatar whose `style` names the photo URL (SE7 typed value).
        let photo_style = format!(
            "background-image: url(/users/{}/photo)",
            profile.user.id.get()
        );
        assert_eq!(
            with_attr(&dom, "style", &photo_style).len(),
            usize::from(has_photo)
        );
        assert_eq!(
            !with_attr(&dom, "hx-delete", "/profile/photo").is_empty(),
            has_photo
        );
        // The upload form is always offered (FR-IDN-007).
        assert_eq!(with_attr(&dom, "hx-put", "/profile/photo").len(), 1);

        let card = UserCard {
            user: w.user_card.user.clone(),
            has_photo,
        };
        let dom = render("user_card", &UserCardFragment { card: &card });
        assert_eq!(
            with_attr(&dom, "style", "background-image: url(/users/3/photo)").len(),
            usize::from(has_photo)
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Users (LA32, FR-IDN-027, FR-IDN-030)
// ---------------------------------------------------------------------------------------------

/// The text of every `.user` element.
fn user_texts(dom: &Dom) -> Vec<String> {
    with_class(dom, "user").iter().map(text).collect()
}

#[test]
fn a_nameless_user_reads_user_hash_id() {
    let w = world(Variant::Empty);
    let m = world(Variant::Maximal);
    assert_eq!(
        user_texts(&render("layout", &Layout { caller: &w.caller })),
        ["User #1"]
    );
    assert_eq!(
        user_texts(&render(
            "comment",
            &CommentFragment {
                project: &w.project,
                view: &w.comment_view,
            }
        )),
        ["User #2"]
    );
    assert_eq!(
        user_texts(&render(
            "member_row",
            &MemberRow {
                project: &w.project,
                member: &w.member,
                csrf_token: CSRF
            }
        )),
        ["User #2"]
    );
    assert_eq!(
        user_texts(&render(
            "admin_user_row",
            &AdminUserRow {
                view: &w.admin_user,
                csrf_token: CSRF
            }
        )),
        ["User #2"]
    );
    assert_eq!(
        user_texts(&render(
            "user_card",
            &UserCardFragment { card: &w.user_card }
        )),
        ["User #2"]
    );
    let search = render(
        "user_search",
        &UserSearch {
            result: &m.search,
            field: "user",
            form: "member-add",
            multiple: false,
        },
    );
    let texts = user_texts(&search);
    assert_eq!(texts.len(), 20);
    assert_eq!(texts[1], "User #2");
    assert_eq!(texts[0], XSS);
    let audit = render(
        "platform_audit",
        &PlatformAuditPage {
            caller: &w.caller,
            project: None,
            page: &m.platform_audit,
            order: m.audit_order,
        },
    );
    assert_eq!(
        user_texts(&audit),
        ["User #1", "User #9", "User #9", "User #9", "User #9"]
    );
}

#[test]
fn the_idp_subject_is_never_rendered() {
    for variant in Variant::ALL {
        let w = world(variant);
        for out in [
            ProfilePage {
                caller: &w.caller,
                profile: &w.profile,
                base: w.profile_path,
            }
            .render()
            .expect("render"),
            ProfileForm {
                profile: &w.profile,
                base: w.profile_path,
                csrf_token: CSRF,
            }
            .render()
            .expect("render"),
        ] {
            assert!(!out.contains("idp-subject-never-rendered"));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Date formats (FR-PLT-008)
// ---------------------------------------------------------------------------------------------

#[test]
fn dates_and_date_times_follow_fr_plt_008() {
    let w = world(Variant::Typical);
    // Work Item 12 was closed at 14:05:09 UTC on 30 November 2026; Work Item 10 is planned
    // from 1 December 2026 (FR-PLT-008 acceptance criteria).
    let closed = render(
        "wi_row",
        &WorkItemRow {
            project: &w.project,
            item: &w.work_items.items[2],
        },
    );
    let cells: Vec<String> = elements(&closed, "td").iter().map(text).collect();
    // Columns: id, kind, title, parent, Sprint, Release, assignee, planned start, planned end,
    // state, closed.
    assert_eq!(cells[10], "2026-11-30 14:05:09 UTC");
    let planned = render(
        "wi_row",
        &WorkItemRow {
            project: &w.project,
            item: &w.work_items.items[0],
        },
    );
    let cells: Vec<String> = elements(&planned, "td").iter().map(text).collect();
    assert_eq!(cells[7], "2026-12-01");
    assert_eq!(cells[10], "");
    // The edit form keeps the seconds of `starteddt` in its datetime-local value.
    let form = render(
        "wi_form",
        &WorkItemForm {
            project: &w.project,
            item: Some(&w.work_items.items[0].item),
            options: &w.options,
            assignees: None,
            csrf_token: CSRF,
        },
    );
    assert_eq!(
        with_attr(&form, "name", "starteddt")
            .iter()
            .filter_map(|i| attr(i, "value"))
            .collect::<Vec<_>>(),
        ["2026-12-01T09:00:00"]
    );
}

// ---------------------------------------------------------------------------------------------
// Gantt chart (FR-VIEW-004…018)
// ---------------------------------------------------------------------------------------------

/// The chart `<svg>` of a Gantt page, if drawn.
fn chart(dom: &Dom) -> Option<markup5ever_rcdom::Handle> {
    with_attr(dom, "aria-label", "Gantt chart")
        .into_iter()
        .next()
}

/// The number of elements of class `class` inside the chart.
fn marks(dom: &Dom, class: &str) -> usize {
    let Some(chart) = chart(dom) else { return 0 };
    let mut count = 0;
    html::walk(&chart, &mut |n| {
        if attr(n, "class").as_deref() == Some(class) {
            count += 1;
        }
    });
    count
}

/// The text of every element of class `class` inside the chart.
fn mark_texts(dom: &Dom, class: &str) -> Vec<String> {
    let Some(chart) = chart(dom) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    html::walk(&chart, &mut |n| {
        if attr(n, "class").as_deref() == Some(class) {
            out.push(text(n));
        }
    });
    out
}

/// The first element of class `class` inside the chart.
fn first_mark(dom: &Dom, class: &str) -> markup5ever_rcdom::Handle {
    let chart = chart(dom).expect("chart");
    let mut found = None;
    html::walk(&chart, &mut |n| {
        if found.is_none() && attr(n, "class").as_deref() == Some(class) {
            found = Some(n.clone());
        }
    });
    found.unwrap_or_else(|| panic!("no .{class}"))
}

/// Renders the Gantt case `name` (snapshot `gantt_<name>`) with the typical project.
fn gantt_case(name: &str, view: &GanttView, filters: GanttFilters) -> Dom {
    let w = world(Variant::Typical);
    check(
        &format!("gantt_{name}"),
        &GanttPage {
            caller: &w.caller,
            project: &w.project,
            view,
            options: &w.options,
            filters,
        },
    )
}

fn one_row(row: GanttRow, days: u32) -> GanttView {
    GanttView {
        axis: Some(common::axis(common::date(2026, 11, 25), days)),
        rows: vec![row],
        sprints: Vec::new(),
        releases: Vec::new(),
    }
}

#[test]
fn gantt_planned_bar_fr_view_004() {
    let dom = gantt_case(
        "fr_view_004_planned_bar",
        &one_row(
            GanttRow {
                plan: Some(common::span(2, 5, false)),
                ..common::gantt_row(1, "Planned")
            },
            10,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-bar-plan"), 1);
    assert_eq!(marks(&dom, "g-inverted"), 0);
    let bar = first_mark(&dom, "g-bar-plan");
    assert_eq!(
        attr(&bar, "x"),
        Some((LABEL_WIDTH + 2 * PX_PER_DAY).to_string())
    );
    assert_eq!(attr(&bar, "width"), Some((4 * PX_PER_DAY).to_string()));
}

#[test]
fn gantt_single_plan_date_fr_view_011() {
    let dom = gantt_case(
        "fr_view_011_plan_marker",
        &one_row(
            GanttRow {
                plan_marker: Some(3),
                ..common::gantt_row(1, "One date")
            },
            10,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-marker-plan"), 1);
    assert_eq!(marks(&dom, "g-bar-plan"), 0);
    let marker = first_mark(&dom, "g-marker-plan");
    assert_eq!(
        attr(&marker, "cx"),
        Some((LABEL_WIDTH + 3 * PX_PER_DAY + PX_PER_DAY / 2).to_string())
    );
}

#[test]
fn gantt_open_history_fr_view_012() {
    let dom = gantt_case(
        "fr_view_012_open_history",
        &one_row(
            GanttRow {
                history: Some(common::history(1, 6, false, true)),
                ..common::gantt_row(1, "Open")
            },
            7,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-bar-history"), 1);
    assert_eq!(marks(&dom, "g-open"), 1);
}

#[test]
fn gantt_closed_history_fr_view_005() {
    let dom = gantt_case(
        "fr_view_005_closed_history",
        &one_row(
            GanttRow {
                history: Some(common::history(1, 4, false, false)),
                ..common::gantt_row(1, "Closed")
            },
            7,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-bar-history"), 1);
    assert_eq!(marks(&dom, "g-open"), 0);
}

#[test]
fn gantt_closed_without_start_fr_view_013() {
    let dom = gantt_case(
        "fr_view_013_close_marker",
        &one_row(
            GanttRow {
                close_marker: Some(4),
                ..common::gantt_row(1, "Closed only")
            },
            7,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-marker-close"), 1);
    assert_eq!(marks(&dom, "g-bar-history"), 0);
}

#[test]
fn gantt_inverted_bars_fr_view_014() {
    let dom = gantt_case(
        "fr_view_014_inverted",
        &one_row(
            GanttRow {
                plan: Some(common::span(1, 5, true)),
                history: Some(common::history(2, 6, true, false)),
                ..common::gantt_row(1, "Inverted")
            },
            7,
        ),
        GanttFilters::default(),
    );
    assert_eq!(marks(&dom, "g-bar-plan"), 1);
    assert_eq!(marks(&dom, "g-bar-history"), 1);
    assert_eq!(marks(&dom, "g-inverted"), 2);
    // Drawn from the earlier date to the later one.
    let bar = first_mark(&dom, "g-bar-plan");
    assert_eq!(
        attr(&bar, "x"),
        Some((LABEL_WIDTH + PX_PER_DAY).to_string())
    );
    assert_eq!(attr(&bar, "width"), Some((5 * PX_PER_DAY).to_string()));
}

#[test]
fn gantt_rows_and_labels_fr_view_015() {
    let rows = vec![
        GanttRow {
            plan_marker: Some(0),
            ..common::gantt_row(3, "First")
        },
        GanttRow {
            close_marker: Some(1),
            ..common::gantt_row(8, "Second")
        },
        GanttRow {
            plan: Some(common::span(0, 2, false)),
            ..common::gantt_row(21, XSS)
        },
    ];
    let view = GanttView {
        rows,
        ..one_row(common::gantt_row(1, "unused"), 3)
    };
    let dom = gantt_case("fr_view_015_rows", &view, GanttFilters::default());
    assert_eq!(
        mark_texts(&dom, "g-row-label"),
        [
            "#3 First".to_owned(),
            "#8 Second".to_owned(),
            format!("#21 {XSS}")
        ]
    );
}

#[test]
fn gantt_axis_fr_view_016() {
    let days = 40;
    let dom = gantt_case(
        "fr_view_016_axis",
        &one_row(
            GanttRow {
                plan: Some(common::span(0, 39, false)),
                ..common::gantt_row(1, "Long")
            },
            days,
        ),
        GanttFilters::default(),
    );
    // One grid line per day; a label on the first day of each month.
    assert_eq!(marks(&dom, "g-grid"), 40);
    assert_eq!(mark_texts(&dom, "g-label"), ["2026-12-01", "2027-01-01"]);
    let svg = chart(&dom).expect("chart");
    assert_eq!(
        attr(&svg, "width"),
        Some((LABEL_WIDTH + days * PX_PER_DAY).to_string())
    );
}

#[test]
fn gantt_sprints_and_releases_whatever_the_filters_fr_view_017() {
    let view = GanttView {
        axis: Some(common::axis(common::date(2026, 11, 25), 20)),
        rows: Vec::new(),
        sprints: vec![common::gantt_sprint(
            2,
            "Sprint 2",
            common::span(0, 13, false),
        )],
        releases: vec![common::gantt_release(1, "1.0.0", Some(15), Some(19))],
    };
    let filters = GanttFilters {
        sprint: Some(3),
        release: Some(1),
    };
    let dom = gantt_case("fr_view_017_no_rows", &view, filters);
    assert_eq!(marks(&dom, "g-sprint"), 1);
    assert_eq!(mark_texts(&dom, "g-sprint-label"), ["Sprint 2"]);
    assert_eq!(marks(&dom, "g-release-planned"), 1);
    assert_eq!(marks(&dom, "g-release-released"), 1);
    assert_eq!(mark_texts(&dom, "g-release-label"), ["1.0.0", "1.0.0"]);
    assert_eq!(marks(&dom, "g-row-label"), 0);
    // The filters stay selected.
    let selected: Vec<String> = elements(&dom, "option")
        .iter()
        .filter(|o| attr(o, "selected").is_some())
        .map(text)
        .collect();
    assert_eq!(selected, ["Sprint 3", "1.0.0"]);
}

#[test]
fn gantt_nothing_to_show_fr_view_018() {
    let view = GanttView {
        axis: None,
        rows: Vec::new(),
        sprints: Vec::new(),
        releases: Vec::new(),
    };
    let filters = GanttFilters {
        sprint: Some(2),
        release: None,
    };
    let dom = gantt_case("fr_view_018_empty", &view, filters);
    assert!(chart(&dom).is_none());
    assert!(with_class(&dom, "gantt-legend").is_empty());
    let notices: Vec<String> = with_class(&dom, "notice").iter().map(text).collect();
    assert_eq!(notices, ["Nothing to show for these filters"]);
}

// ---------------------------------------------------------------------------------------------
// Sprint 4 conformance decisions (task #166)
// ---------------------------------------------------------------------------------------------

/// The error fragment (architecture.md Error display, Error messages, A18; testing.md Error
/// display): Tabler's dismissible danger alert with the catalogue heading and message (never
/// `detail`), one `li` per refused field carrying `data-field`, `data-code`,
/// `data-requirement` and the catalogue message, and the request id; `status`, `code` and
/// `requirement` are in `data-` attributes only. The error page renders it without the close
/// button.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one fixture per case of testing.md Error display"
)]
fn the_error_fragment_carries_codes_in_data_attributes() {
    let fields = [
        FieldError::new("name", "MALFORMED", Some("FR-TAG-012")),
        FieldError::new("enddt", "END_BEFORE_START", Some("FR-SPR-017")),
        FieldError::new("zz", "FIELD_CODE", Some("FR-X-001")),
    ];
    let fragment = ErrorFragment {
        status: 400,
        heading: messages::error_heading("VALIDATION_FAILED", 400),
        message: messages::error_message("VALIDATION_FAILED", None, 400),
        fields: &fields,
        code: "VALIDATION_FAILED",
        requirement: None,
        request_id: REQUEST_ID,
    };
    let dom = render("error_fragment", &fragment);
    let alert = with_class(&dom, "alert-danger");
    assert_eq!(alert.len(), 1);
    let class = attr(&alert[0], "class").unwrap_or_default();
    assert!(class.contains("alert-dismissible"), "{class}");
    assert_eq!(attr(&alert[0], "role").as_deref(), Some("alert"));
    assert_eq!(attr(&alert[0], "data-status").as_deref(), Some("400"));
    assert_eq!(
        attr(&alert[0], "data-code").as_deref(),
        Some("VALIDATION_FAILED")
    );
    assert_eq!(attr(&alert[0], "data-requirement"), None);
    assert_eq!(
        with_class(&dom, "alert-heading")
            .iter()
            .map(text)
            .collect::<Vec<_>>(),
        ["Check your input"]
    );
    let close = with_class(&dom, "btn-close");
    assert_eq!(close.len(), 1);
    assert_eq!(attr(&close[0], "data-bs-dismiss").as_deref(), Some("alert"));
    assert_eq!(attr(&close[0], "type").as_deref(), Some("button"));
    assert_eq!(attr(&close[0], "aria-label").as_deref(), Some("close"));
    let items: Vec<[Option<String>; 4]> = elements(&dom, "li")
        .iter()
        .map(|li| {
            [
                attr(li, "data-field"),
                attr(li, "data-code"),
                attr(li, "data-requirement"),
                Some(text(li)),
            ]
        })
        .collect();
    let row = |parts: [&str; 4]| parts.map(|p| Some(p.to_owned()));
    assert_eq!(
        items,
        [
            row([
                "name",
                "MALFORMED",
                "FR-TAG-012",
                "name: Use 1 to 50 characters: lower-case letters, digits, _ or -."
            ]),
            row([
                "enddt",
                "END_BEFORE_START",
                "FR-SPR-017",
                "enddt: The end date must be on or after the start date."
            ]),
            row([
                "zz",
                "FIELD_CODE",
                "FR-X-001",
                "zz: This value was refused."
            ]),
        ]
    );
    let all = text(&alert[0]);
    for hidden in [
        "VALIDATION_FAILED",
        "MALFORMED",
        "END_BEFORE_START",
        "FIELD_CODE",
        "FR-",
        "400",
        "Error ",
    ] {
        assert!(!all.contains(hidden), "{hidden} visible: {all}");
    }
    let order = [
        "Check your input",
        "Some values were not accepted. Correct them and try again.",
        "name: Use",
        "Request id:",
        REQUEST_ID,
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|part| {
            all.find(part)
                .unwrap_or_else(|| panic!("{part} missing: {all}"))
        })
        .collect();
    assert!(positions.is_sorted(), "{all}");
    assert_eq!(
        with_class(&dom, "message")
            .iter()
            .map(text)
            .collect::<Vec<_>>(),
        fields.iter().map(|f| f.message).collect::<Vec<_>>()
    );

    // A 409 business rule: no list; heading of its status, the code's message; code and
    // requirement in data- attributes only.
    let conflict = ErrorFragment {
        code: "ACC_LAST_OWNER",
        requirement: Some("FR-ACC-014"),
        status: 409,
        heading: messages::error_heading("ACC_LAST_OWNER", 409),
        message: messages::error_message("ACC_LAST_OWNER", Some("FR-ACC-014"), 409),
        fields: &[],
        ..fragment
    };
    let dom = render("error_fragment", &conflict);
    assert_eq!(elements(&dom, "li").len(), 0);
    let alert = &with_class(&dom, "alert-danger")[0];
    assert_eq!(attr(alert, "data-status").as_deref(), Some("409"));
    assert_eq!(attr(alert, "data-code").as_deref(), Some("ACC_LAST_OWNER"));
    assert_eq!(
        attr(alert, "data-requirement").as_deref(),
        Some("FR-ACC-014")
    );
    let all = text(alert);
    assert!(
        all.contains("Could not make this change")
            && all.contains(
                "A project must keep at least one owner. Make another member an owner first."
            ),
        "{all}"
    );
    assert!(
        !all.contains("ACC_LAST_OWNER") && !all.contains("FR-ACC-014"),
        "{all}"
    );
    assert_eq!(with_class(&dom, "btn-close").len(), 1);

    // A field-bound refusal: the heading of its status, the VALIDATION_FAILED message and one
    // entry carrying the business code (architecture.md Field-bound refusals).
    let bound = messages::field_bound(
        "TAG_DUPLICATE",
        Some("FR-TAG-007"),
        "POST",
        "/projects/{p}/tags",
    )
    .expect("field-bound");
    let entry = [FieldError {
        field: bound.field,
        code: "TAG_DUPLICATE",
        requirement: Some("FR-TAG-007"),
        message: bound.message,
    }];
    let tag = ErrorFragment {
        code: "TAG_DUPLICATE",
        requirement: Some("FR-TAG-007"),
        status: 409,
        heading: messages::error_heading("TAG_DUPLICATE", 409),
        message: messages::error_message("VALIDATION_FAILED", None, 409),
        fields: &entry,
        ..fragment
    };
    let dom = render("error_fragment", &tag);
    let alert = &with_class(&dom, "alert-danger")[0];
    assert_eq!(attr(alert, "data-code").as_deref(), Some("TAG_DUPLICATE"));
    let li = elements(&dom, "li");
    assert_eq!(li.len(), 1);
    assert_eq!(attr(&li[0], "data-field").as_deref(), Some("name"));
    assert_eq!(attr(&li[0], "data-code").as_deref(), Some("TAG_DUPLICATE"));
    assert_eq!(
        text(&li[0]),
        "name: A tag with this name and value already exists in this project."
    );
    assert!(
        text(alert)
            .trim_start()
            .starts_with("Could not make this change"),
        "{}",
        text(alert)
    );

    // A 500.
    let failure = ErrorFragment {
        code: "INTERNAL",
        requirement: None,
        status: 500,
        heading: messages::error_heading("INTERNAL", 500),
        message: messages::error_message("INTERNAL", None, 500),
        fields: &[],
        ..fragment
    };
    let dom = render("error_fragment", &failure);
    let alert = &with_class(&dom, "alert-danger")[0];
    assert_eq!(attr(alert, "data-status").as_deref(), Some("500"));
    let all = text(alert);
    assert!(
        all.contains("Something went wrong")
            && all.contains("give the request id to an administrator")
            && all.contains(REQUEST_ID),
        "{all}"
    );
    assert!(!all.contains("INTERNAL") && !all.contains("500"), "{all}");

    // The error page includes the same fragment, without the close button; its #errors
    // carries neither aria-live nor tabindex.
    let page = ErrorPage {
        status: 400,
        heading: fragment.heading,
        message: fragment.message,
        fields: &fields,
        code: "VALIDATION_FAILED",
        requirement: None,
        request_id: REQUEST_ID,
    };
    let dom = render("error_page", &page);
    assert_eq!(elements(&dom, "li").len(), 3);
    assert!(with_class(&dom, "btn-close").is_empty());
    assert!(with_class(&dom, "alert-dismissible").is_empty());
    let area = with_attr(&dom, "id", "errors");
    assert_eq!(area.len(), 1);
    assert_eq!(attr(&area[0], "aria-live"), None);
    assert_eq!(attr(&area[0], "tabindex"), None);
}

/// `layout.html`: `#errors` is focusable by script, outside the tab sequence, and is no live
/// region, the alert's `role="alert"` being one (A18).
#[test]
fn the_error_area_is_focusable_without_a_live_region() {
    let w = world(Variant::Typical);
    let dom = render("layout", &Layout { caller: &w.caller });
    let area = with_attr(&dom, "id", "errors");
    assert_eq!(area.len(), 1);
    assert_eq!(attr(&area[0], "tabindex").as_deref(), Some("-1"));
    assert_eq!(attr(&area[0], "aria-live"), None);
}

/// The profile page is titled with the name to display, or `User #<id>` (LA32; N4), for the
/// own profile and the administrator's view alike.
#[test]
fn the_profile_title_is_the_name_to_display() {
    let w = world(Variant::Typical);
    let e = world(Variant::Empty);
    for base in [ProfilePath::Own, ProfilePath::Admin(w.profile.user.id)] {
        for (profile, want) in [(&w.profile, "Ana"), (&e.profile, "User #1")] {
            let dom = render(
                "profile_page",
                &ProfilePage {
                    caller: &w.caller,
                    profile,
                    base,
                },
            );
            let titles: Vec<String> = elements(&dom, "title").iter().map(text).collect();
            assert_eq!(titles, [format!("{want} - planner")]);
            let headings: Vec<String> = elements(&dom, "h1").iter().map(text).collect();
            assert_eq!(headings, [want]);
        }
    }
}

/// The photo input carries no `accept` attribute (LA29; N3).
#[test]
fn the_photo_input_has_no_accept() {
    let w = world(Variant::Typical);
    let dom = render(
        "photo",
        &PhotoFragment {
            profile: &w.profile,
            base: w.profile_path,
            csrf_token: CSRF,
        },
    );
    let inputs = with_attr(&dom, "type", "file");
    assert_eq!(inputs.len(), 1);
    assert_eq!(attr(&inputs[0], "accept"), None);
}

/// "Apply a tag" and the board forms offer every tag of `TagOptions`, unpaged, whatever page of
/// the tag list is loaded (business-outputs.md `TagOptions`).
#[test]
fn tag_options_feed_apply_a_tag_and_the_board_forms() {
    let w = world(Variant::Typical);
    let m = world(Variant::Maximal);
    // A tag list page shorter than the options: the controls follow the options.
    let options = &m.tag_options;
    assert_eq!(options.tags.len(), 50);
    let dom = render(
        "wi_tags",
        &WorkItemTags {
            project: &w.project,
            wiid: w.detail.item.id,
            tags: &[],
            tag_options: options,
            csrf_token: CSRF,
        },
    );
    let puts = controls(&dom)
        .into_iter()
        .filter(|c| c.starts_with("hx-put "))
        .count();
    assert_eq!(puts, 50);

    let ids = |dom: &Dom| -> Vec<String> {
        elements(dom, "option")
            .iter()
            .filter_map(|o| attr(o, "value"))
            .filter(|v| !v.is_empty())
            .collect()
    };
    let want: Vec<String> = options
        .tags
        .iter()
        .map(|t| t.id.get().to_string())
        .collect();
    let dom = render(
        "board_new",
        &BoardNew {
            project: &w.project,
            tags: options,
            csrf_token: CSRF,
        },
    );
    assert_eq!(ids(&dom), want);
    let dom = render(
        "board_config",
        &BoardConfig {
            project: &w.project,
            board: &w.board,
            tags: options,
            csrf_token: CSRF,
        },
    );
    assert_eq!(ids(&dom), want);
}

/// Tags render as GitLab-style scoped-label pills from the one `tag` macro (architecture.md
/// A17, Tag pills): a simple tag is one pill filled with its colour; a scoped tag is a
/// two-part pill, `name` on the colour, a visually hidden `::`, `value` framed by the colour;
/// a colourless tag takes `#737373`; the text colour on the tag colour follows the 0.1791
/// luminance rule, the value text colour the 0.26222 rule (tag colour or `#e5e5e5`). Typical fixture: `bug` #D63A2F, `priority::high` #007ACC, `frontend`.
#[test]
fn tag_pills_follow_a17() {
    let w = world(Variant::Typical);
    let dom = render(
        "tag_rows",
        &TagRows {
            project: &w.project,
            page: &w.tags,
        },
    );
    let pills = with_class(&dom, "planner-tag");
    assert_eq!(pills.len(), 3);
    let class = |n| attr(n, "class").expect("class");
    let style = |n| attr(n, "style").expect("style");
    // Simple, coloured: L(#D63A2F) = 0.17 < 0.1791, white text.
    assert_eq!(class(&pills[0]), "badge badge-pill planner-tag");
    assert_eq!(
        style(&pills[0]),
        "background-color:#D63A2F;border-color:#D63A2F;color:#ffffff"
    );
    assert_eq!(text(&pills[0]), "bug");
    // Scoped: L(#007ACC) = 0.183 > 0.1791, black text on the name part; L < 0.26222 (3.36:1 on
    // #262626), so the value text falls back to #e5e5e5.
    assert_eq!(
        class(&pills[1]),
        "badge badge-pill planner-tag planner-tag-scoped"
    );
    assert_eq!(
        style(&pills[1]),
        "background-color:#007ACC;border-color:#007ACC"
    );
    assert_eq!(text(&pills[1]), "priority::high");
    let name = with_class(&dom, "planner-tag-name");
    assert_eq!(name.len(), 1);
    assert_eq!(style(&name[0]), "background-color:#007ACC;color:#000000");
    assert_eq!(text(&name[0]), "priority");
    let value = with_class(&dom, "planner-tag-value");
    assert_eq!(value.len(), 1);
    assert_eq!(style(&value[0]), "color:#e5e5e5");
    assert_eq!(text(&value[0]), "high");
    let hidden: Vec<String> = with_class(&dom, "visually-hidden")
        .iter()
        .map(text)
        .filter(|t| t == "::")
        .collect();
    assert_eq!(hidden.len(), 1);
    // Colourless: #737373, white text; no aria-label on any pill.
    assert_eq!(
        style(&pills[2]),
        "background-color:#737373;border-color:#737373;color:#ffffff"
    );
    assert_eq!(text(&pills[2]), "frontend");
    assert!(pills.iter().all(|p| attr(p, "aria-label").is_none()));

    // The same pills in "Apply a tag" (`priority::high`, `frontend`) and in the applied tags.
    let pill_texts =
        |dom: &Dom| -> Vec<String> { with_class(dom, "planner-tag").iter().map(text).collect() };
    let dom = render(
        "wi_tags",
        &WorkItemTags {
            project: &w.project,
            wiid: w.detail.item.id,
            tags: &w.detail.tags,
            tag_options: &w.tag_options,
            csrf_token: CSRF,
        },
    );
    assert_eq!(pill_texts(&dom), ["priority::high", "frontend", "bug"]);
    // The board-form select keeps plain `name::value` options.
    let dom = render(
        "board_new",
        &BoardNew {
            project: &w.project,
            tags: &w.tag_options,
            csrf_token: CSRF,
        },
    );
    let options: Vec<String> = elements(&dom, "option").iter().map(text).collect();
    assert!(
        options.contains(&"priority::high".to_owned()),
        "{options:?}"
    );
}

/// The tag and board list pages are paged: a full page ends with "Load more", requesting the
/// list route with `after` = the `next` key (web-api.md W3; N1).
#[test]
fn the_tag_and_board_lists_are_paged() {
    let m = world(Variant::Maximal);
    let w = world(Variant::Typical);
    let pager = |dom: &Dom| -> Vec<(String, String)> {
        with_class(dom, "pager")
            .iter()
            .flat_map(|p| {
                let mut out = Vec::new();
                html::walk(p, &mut |n| {
                    if let (Some(url), Some(vals)) = (attr(n, "hx-get"), attr(n, "hx-vals")) {
                        out.push((url, vals));
                    }
                });
                out
            })
            .collect()
    };
    let tags = render(
        "tags",
        &TagsPage {
            caller: &m.caller,
            project: &m.project,
            page: &m.tags,
        },
    );
    assert_eq!(
        pager(&tags),
        [(
            format!("/projects/{}/tags", m.project.name.as_str()),
            r#"{"after": "50"}"#.to_owned()
        )]
    );
    let boards = render(
        "boards",
        &BoardsPage {
            caller: &m.caller,
            project: &m.project,
            page: &m.boards,
        },
    );
    assert_eq!(
        pager(&boards),
        [(
            format!("/projects/{}/boards", m.project.name.as_str()),
            format!(r#"{{"after": "{}"}}"#, u16::MAX - 1)
        )]
    );
    // A last page has no pager.
    let tags = render(
        "tag_rows",
        &TagRows {
            project: &w.project,
            page: &w.tags,
        },
    );
    assert_eq!(pager(&tags), Vec::<(String, String)>::new());
    let boards = render(
        "board_items",
        &BoardItems {
            project: &w.project,
            page: &w.boards,
        },
    );
    assert_eq!(pager(&boards), Vec::<(String, String)>::new());
}

// ---------------------------------------------------------------------------------------------
// The checks themselves
// ---------------------------------------------------------------------------------------------

#[test]
fn the_checks_reject_what_they_must() {
    let found = |html: &str| html::violations(&html::parse("check", html), CSRF);
    let rejected = |html: &str| !found(html).is_empty();
    assert!(found(r#"<form hx-post="/x"><button>Go</button></form>"#)[0].contains("0 csrf_token"));
    assert!(rejected(&format!(
        r#"<form hx-post="/x"><input type="hidden" name="csrf_token" value="{CSRF}"><input type="hidden" name="csrf_token" value="{CSRF}"></form>"#
    )));
    // T9: an `hx-delete` form carries no `csrf_token` field (security.md CSRF step 2).
    assert!(
        found(&format!(
            r#"<form hx-delete="/x"><input type="hidden" name="csrf_token" value="{CSRF}"></form>"#
        ))[0]
            .contains("1 csrf_token fields, expected 0")
    );
    assert!(!rejected(
        r#"<form hx-delete="/x"><button>Remove</button></form>"#
    ));
    for method in ["hx-put", "hx-patch"] {
        assert!(rejected(&format!(
            r#"<form {method}="/x"><button>Go</button></form>"#
        )));
        assert!(!rejected(&format!(
            r#"<form {method}="/x"><input type="hidden" name="csrf_token" value="{CSRF}"></form>"#
        )));
    }
    assert!(rejected(
        r#"<form method="post" action="/x"><input type="hidden" name="csrf_token" value="other"></form>"#
    ));
    assert!(!rejected(
        r#"<form method="get" action="/x"><select name="sprint"></select></form>"#
    ));
    assert!(rejected("<p><script>alert(1)</script></p>"));
    assert!(rejected(r#"<p onclick="x()">x</p>"#));
    // SE7 (2026-12-03): a `style` attribute takes only typed values: a number or percentage, a
    // `Color`, the photo URL of a user id; never free text.
    assert!(!rejected(
        r#"<span style="background-color: #A1b2C3"></span>"#
    ));
    assert!(!rejected(
        r#"<div style="width: 42%; height: 1.5rem"></div>"#
    ));
    assert!(!rejected(
        r#"<span style="background-image: url(/users/3/photo)"></span>"#
    ));
    assert!(rejected(r#"<p style="color:red">x</p>"#));
    assert!(rejected(
        r#"<p style="width: 1px; background: url(/x.png)">x</p>"#
    ));
    assert!(rejected(
        r#"<span style="background-image: url(https://example.org/users/3/photo)"></span>"#
    ));
    assert!(rejected(
        r#"<span style="background-color: #A1B2C3 !important"></span>"#
    ));
    assert!(rejected(r#"<span style="--x: 1"></span>"#));
    assert!(rejected("<p>2026-11-30 14:05:09</p>"));
    assert!(rejected("<p>2026-11-30T14:05:09 UTC</p>"));
    assert!(!rejected("<p>2026-11-30 14:05:09 UTC and 2026-12-01</p>"));
    assert!(rejected(
        r#"<label for="d">Started</label><input type="datetime-local" step="1" id="d">"#
    ));
    assert!(!rejected(
        r#"<label for="d">Started (UTC)</label><input type="datetime-local" step="1" id="d" value="2026-12-01T09:00:00">"#
    ));
}

#[test]
#[should_panic(expected = "parse errors")]
fn a_parse_error_fails() {
    let _ = html::parse("nested", "<form><form></form></form>");
}

// ---------------------------------------------------------------------------------------------
// Tag form colour (task #193; web-api.md W7, Tag colour)
// ---------------------------------------------------------------------------------------------

/// The tag forms edit the colour with a colour well, `<input type="color" class="form-control
/// form-control-color" name="color">`, and the "No colour" checkbox `color_none` (value `1`):
/// the create form checks it and leaves the well without a value; the edit form sets the well
/// to the tag's colour and checks the box only for a tag without a colour. `value` is a plain
/// optional text field (FR-TAG-002, FR-TAG-014): never `required`.
#[test]
fn the_tag_form_offers_the_colour_well_and_no_colour() {
    let w = world(Variant::Typical);
    let coloured = common::tag(7, "priority", Some("high"), Some(0x33_66_99), None);
    let plain = common::tag(8, "backend", None, None, None);
    for (tag, well, checked) in [
        (None, None, true),
        (Some(&coloured), Some("#336699"), false),
        (Some(&plain), None, true),
    ] {
        let dom = render(
            "tag_form",
            &TagForm {
                project: &w.project,
                tag,
                csrf_token: CSRF,
            },
        );
        let wells = with_attr(&dom, "type", "color");
        assert_eq!(wells.len(), 1);
        assert_eq!(attr(&wells[0], "name").as_deref(), Some("color"));
        assert_eq!(
            attr(&wells[0], "class").as_deref(),
            Some("form-control form-control-color")
        );
        assert_eq!(attr(&wells[0], "value").as_deref(), well, "{tag:?}");
        assert_eq!(attr(&wells[0], "alpha"), None);
        assert_eq!(attr(&wells[0], "colorspace"), None);
        let boxes = with_attr(&dom, "name", "color_none");
        assert_eq!(boxes.len(), 1);
        assert_eq!(attr(&boxes[0], "type").as_deref(), Some("checkbox"));
        assert_eq!(
            attr(&boxes[0], "class").as_deref(),
            Some("form-check-input")
        );
        assert_eq!(attr(&boxes[0], "value").as_deref(), Some("1"));
        assert_eq!(attr(&boxes[0], "checked").is_some(), checked, "{tag:?}");
        let labels: Vec<String> = with_class(&dom, "form-check")
            .iter()
            .map(|l| text(l).trim().to_owned())
            .collect();
        assert_eq!(labels, ["No colour"]);
        let values = with_attr(&dom, "name", "value");
        assert_eq!(values.len(), 1);
        assert_eq!(attr(&values[0], "required"), None);
    }
}

// ---------------------------------------------------------------------------------------------
// Overview Work Item tree (FR-VIEW-019…027; architecture.md, Overview Work Item tree;
// testing.md, Overview tree)
// ---------------------------------------------------------------------------------------------

/// A rendered tree node: id from its link, nesting depth, whether it is a `<details>` and
/// whether that is `open`, the progress text and the bar width.
#[derive(Debug, PartialEq, Eq)]
struct RenderedNode {
    id: u32,
    depth: u8,
    details: bool,
    open: bool,
    progress: Option<String>,
    width: Option<String>,
}

/// The element children of `node`.
fn element_children(node: &markup5ever_rcdom::Handle) -> Vec<markup5ever_rcdom::Handle> {
    node.children
        .borrow()
        .iter()
        .filter(|c| html::tag(c).is_some())
        .cloned()
        .collect()
}

fn child_named(node: &markup5ever_rcdom::Handle, name: &str) -> markup5ever_rcdom::Handle {
    element_children(node)
        .into_iter()
        .find(|c| html::tag(c).as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no <{name}> child"))
}

/// The node content (`summary` or `span.planner-tree-node`) as a [`RenderedNode`]; checks that
/// it holds phrasing content only (`span`, `a`).
fn rendered(
    content: &markup5ever_rcdom::Handle,
    depth: u8,
    details: Option<&markup5ever_rcdom::Handle>,
) -> RenderedNode {
    let mut link = None;
    let mut progress = None;
    let mut width = None;
    html::walk(content, &mut |n| {
        let Some(name) = html::tag(n) else { return };
        if std::ptr::eq(n.as_ref(), content.as_ref()) {
            return;
        }
        assert!(
            name == "span" || name == "a",
            "only phrasing content in a node: <{name}>"
        );
        let class = attr(n, "class").unwrap_or_default();
        if name == "a" {
            link = attr(n, "href");
        } else if class == "planner-tree-progress" {
            let label = element_children(n).into_iter().next().expect("label");
            progress = Some(text(&label));
        } else if class == "progress-bar" {
            width = attr(n, "style");
        }
    });
    let link = link.expect("title link");
    RenderedNode {
        id: link
            .rsplit('/')
            .next()
            .and_then(|id| id.parse().ok())
            .expect("id"),
        depth,
        details: details.is_some(),
        open: details.is_some_and(|d| attr(d, "open").is_some()),
        progress,
        width,
    }
}

/// The nodes of the list `ul` in document order, `depth` being the list's; the "No parent"
/// group item is returned apart, with its `open` state and its nodes.
fn rendered_list(
    ul: &markup5ever_rcdom::Handle,
    depth: u8,
    out: &mut Vec<RenderedNode>,
    group: &mut Option<(bool, Vec<RenderedNode>)>,
) {
    for li in element_children(ul) {
        assert_eq!(html::tag(&li).as_deref(), Some("li"));
        let inner = element_children(&li);
        assert_eq!(inner.len(), 1, "one element per item");
        let item = &inner[0];
        match html::tag(item).as_deref() {
            Some("details") => {
                let summary = child_named(item, "summary");
                let nested = child_named(item, "ul");
                if depth == 0 && text(&summary) == "No parent" {
                    assert!(group.is_none(), "one group");
                    let mut nodes = Vec::new();
                    rendered_list(&nested, 0, &mut nodes, &mut None);
                    *group = Some((attr(item, "open").is_some(), nodes));
                    continue;
                }
                out.push(rendered(&summary, depth, Some(item)));
                rendered_list(&nested, depth + 1, out, group);
            }
            Some("span") => {
                assert_eq!(attr(item, "class").as_deref(), Some("planner-tree-node"));
                out.push(rendered(item, depth, None));
            }
            other => panic!("unexpected tree item {other:?}"),
        }
    }
}

/// What a list of the tree must render as (architecture.md, Overview Work Item tree).
fn expected_nodes(
    nodes: &[planner_business_contracts::dto::WorkItemTreeNode],
    roots: bool,
) -> Vec<RenderedNode> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let details = nodes.get(i + 1).is_some_and(|n| n.depth == node.depth + 1);
            RenderedNode {
                id: node.id.get(),
                depth: node.depth,
                details,
                open: details && roots && node.depth == 0,
                progress: node.progress.map(|p| format!("{}/{}", p.closed, p.total)),
                width: node
                    .progress
                    .map(|p| format!("width:{}%", u64::from(p.closed) * 100 / u64::from(p.total))),
            }
        })
        .collect()
}

/// Renders the Overview page of `tree` and checks its tree against the view model; returns the
/// parsed page.
fn overview_case(name: &str, tree: &WorkItemTree, snapshot: bool) -> Dom {
    let w = world(Variant::Typical);
    let page = ProjectPage {
        caller: &w.caller,
        project: &w.project,
        settings: &w.settings,
        tree,
    };
    let dom = if snapshot {
        check(name, &page)
    } else {
        render(name, &page)
    };
    let lists = with_class(&dom, "planner-tree");
    let empty = tree.roots.is_empty() && tree.no_parent.is_empty();
    let messages: Vec<String> = with_class(&dom, "empty-title").iter().map(text).collect();
    if empty {
        assert_eq!(lists.len(), 0, "{name}: no list when empty");
        assert_eq!(messages, ["No open Work Items"], "FR-VIEW-027");
        return dom;
    }
    assert_eq!(messages, Vec::<String>::new(), "{name}: no empty state");
    assert_eq!(lists.len(), 1, "{name}: one tree");
    let mut roots = Vec::new();
    let mut group = None;
    rendered_list(&lists[0], 0, &mut roots, &mut group);
    assert_eq!(roots, expected_nodes(&tree.roots, true), "{name}: roots");
    match group {
        None => assert!(tree.no_parent.is_empty(), "{name}: group missing"),
        Some((open, nodes)) => {
            assert!(open, "{name}: FR-VIEW-026 the group is expanded");
            assert_eq!(
                nodes,
                expected_nodes(&tree.no_parent, false),
                "{name}: group"
            );
        }
    }
    dom
}

#[test]
fn overview_tree_fixtures_render_the_view_model() {
    for variant in Variant::ALL {
        overview_case(
            &format!("overview_tree_{variant:?}"),
            &world(variant).tree,
            false,
        );
    }
}

#[test]
fn overview_tree_volume_of_10000_nodes() {
    let volume = common::volume::Volume::new();
    assert_eq!(
        volume.tree.roots.len() + volume.tree.no_parent.len(),
        10_000
    );
    overview_case("overview_tree_10000", &volume.tree, false);
}

#[test]
fn overview_scenarios_fr_view_022_to_027() {
    use planner_domain::enums::WorkItemKind::{Defect, Epic, Feature, Spike, Task, UserStory};
    let node = common::tree_node;
    // Epic #1 > Feature #2 > User Story #3 > Tasks #5, #6 (closed #4 counted): #2 and #3
    // collapsed, #1 expanded, no group.
    let dom = overview_case(
        "overview_fr_view_025_epic",
        &WorkItemTree {
            roots: vec![
                node(1, Epic, "Epic", 0, Some((1, 3))),
                node(2, Feature, "Feature", 1, Some((1, 3))),
                node(3, UserStory, "Story", 2, Some((1, 3))),
                node(5, Task, "T5", 3, None),
                node(6, Task, "T6", 3, None),
            ],
            no_parent: Vec::new(),
        },
        true,
    );
    let bars = with_class(&dom, "progress-bar");
    assert_eq!(bars.len(), 3);
    for bar in &bars {
        assert_eq!(attr(bar, "style").as_deref(), Some("width:33%"));
        assert_eq!(attr(bar, "aria-valuenow").as_deref(), Some("33"));
        assert_eq!(attr(bar, "aria-label").as_deref(), Some("33% Complete"));
    }
    let badges: Vec<String> = with_class(&dom, "badge")
        .iter()
        .map(text)
        .filter(|b| b != "member")
        .collect();
    assert!(
        badges.starts_with(&[
            "epic".to_owned(),
            "feature".to_owned(),
            "userstory".to_owned(),
            "task".to_owned(),
            "task".to_owned()
        ]),
        "{badges:?}"
    );
    // A User Story whose Tasks are all closed: full bar, no child, not collapsible; a Spike
    // without Task: no progress; the group after the roots.
    let dom = overview_case(
        "overview_fr_view_022_group",
        &WorkItemTree {
            roots: vec![
                node(10, Defect, "Defect", 0, Some((1, 2))),
                node(11, Task, "T11", 1, None),
                node(13, Spike, "Spike", 0, None),
            ],
            no_parent: vec![
                node(30, Feature, "Feature", 0, None),
                node(31, UserStory, "Story", 1, None),
                node(40, UserStory, "Done story", 0, Some((2, 2))),
                node(33, Task, "Task", 0, None),
            ],
        },
        true,
    );
    let widths: Vec<String> = with_class(&dom, "progress-bar")
        .iter()
        .filter_map(|b| attr(b, "style"))
        .collect();
    assert_eq!(widths, ["width:50%", "width:100%"]);
    let summaries: Vec<String> = elements(&dom, "summary").iter().map(text).collect();
    assert_eq!(
        summaries.iter().position(|s| s == "No parent"),
        Some(1),
        "the group follows the root nodes (#10 is the only collapsible root)"
    );
    // FR-VIEW-027.
    overview_case(
        "overview_fr_view_027_empty",
        &WorkItemTree::default(),
        false,
    );
}

// ---------------------------------------------------------------------------------------------
// Error display per form family (architecture.md Error display, A18; task #197)
// ---------------------------------------------------------------------------------------------

/// Every `<form>` of every template carries `novalidate`, and no control carries `maxlength`
/// (A18, Constraint attributes).
macro_rules! form_rules {
    ($($test:ident, $text:literal => |$w:ident| $build:expr;)+) => {
        #[test]
        fn every_form_is_novalidate_without_maxlength() {
            $(
                for variant in Variant::ALL {
                    let $w = world(variant);
                    let name = format!("{}_{}", stringify!($test), variant.name());
                    let dom = render(&name, &$build);
                    for form in elements(&dom, "form") {
                        assert!(attr(&form, "novalidate").is_some(), "{name}: form without novalidate");
                    }
                    assert!(with_any_attr(&dom, "maxlength").is_empty(), "{name}: maxlength");
                }
            )+
        }
    };
}

crate::every_template!(form_rules);

type Node = markup5ever_rcdom::Handle;

/// Every element of `dom` carrying the attribute `name`.
fn with_any_attr(dom: &Dom, name: &str) -> Vec<Node> {
    let mut out = Vec::new();
    html::walk(dom.root(), &mut |n| {
        if attr(n, name).is_some() {
            out.push(n.clone());
        }
    });
    out
}

/// The parent of `node`.
fn parent_of(node: &Node) -> Option<Node> {
    let weak = node.parent.take();
    let up = weak.as_ref().and_then(std::rc::Weak::upgrade);
    node.parent.set(weak);
    up
}

/// `node` and its ancestors, nearest first.
fn self_and_ancestors(node: &Node) -> Vec<Node> {
    let mut out = vec![node.clone()];
    while let Some(up) = parent_of(out.last().expect("node")) {
        out.push(up);
    }
    out
}

/// True when `node` is `ancestor` or lies inside it.
fn inside(node: &Node, ancestor: &Node) -> bool {
    self_and_ancestors(node)
        .iter()
        .any(|n| std::rc::Rc::ptr_eq(n, ancestor))
}

/// The elements of `dom` in document order, `<template>` contents excluded, as the browser's
/// DOM queries see them.
fn live_elements(dom: &Dom) -> Vec<Node> {
    fn visit(node: &Node, out: &mut Vec<Node>) {
        if html::tag(node).is_some() {
            out.push(node.clone());
        }
        for child in node.children.borrow().iter() {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(dom.root(), &mut out);
    out
}

/// The form owner of a control: the form its `form` attribute names, else its nearest `<form>`
/// ancestor (HTML, form owner).
fn form_owner(dom: &Dom, control: &Node) -> Option<Node> {
    if let Some(id) = attr(control, "form") {
        return live_elements(dom)
            .into_iter()
            .find(|n| attr(n, "id").as_deref() == Some(&id));
    }
    self_and_ancestors(control)
        .into_iter()
        .skip(1)
        .find(|n| html::tag(n).as_deref() == Some("form"))
}

/// `form.elements`: the listed elements whose form owner is `form`.
fn form_elements(dom: &Dom, form: &Node) -> Vec<Node> {
    const LISTED: [&str; 7] = [
        "button", "fieldset", "input", "object", "output", "select", "textarea",
    ];
    live_elements(dom)
        .into_iter()
        .filter(|n| html::tag(n).is_some_and(|t| LISTED.contains(&t.as_str())))
        .filter(|n| form_owner(dom, n).is_some_and(|f| std::rc::Rc::ptr_eq(&f, form)))
        .collect()
}

/// The scope of `form`: its nearest `[data-error-scope]` ancestor or itself.
fn error_scope(form: &Node) -> Node {
    self_and_ancestors(form)
        .into_iter()
        .find(|n| attr(n, "data-error-scope").is_some())
        .unwrap_or_else(|| form.clone())
}

/// A18 Field to control, steps 1 and 2: the anchor `[data-error-for~=field]` in the scope, else
/// the single control of `form.elements` named `field` that is not hidden and not disabled.
fn resolve(dom: &Dom, form: &Node, field: &str) -> Option<Node> {
    let scope = error_scope(form);
    let anchor = live_elements(dom).into_iter().find(|n| {
        attr(n, "data-error-for").is_some_and(|v| v.split_ascii_whitespace().any(|f| f == field))
            && inside(n, &scope)
    });
    if anchor.is_some() {
        return anchor;
    }
    let mut named: Vec<Node> = form_elements(dom, form)
        .into_iter()
        .filter(|c| {
            attr(c, "name").as_deref() == Some(field)
                && attr(c, "type").as_deref() != Some("hidden")
                && attr(c, "disabled").is_none()
        })
        .collect();
    if named.len() == 1 { named.pop() } else { None }
}

/// The key of a control in the family tables: `#id`, else `name=<name>`.
fn control_key(node: &Node) -> String {
    attr(node, "id").map_or_else(
        || format!("name={}", attr(node, "name").unwrap_or_default()),
        |id| format!("#{id}"),
    )
}

/// The constraint attributes of a control (A18 Constraint attributes): `required`, `pattern`,
/// and `email` for `type="email"`.
fn constraints(node: &Node) -> Vec<String> {
    let mut out = Vec::new();
    if attr(node, "required").is_some() {
        out.push("required".to_owned());
    }
    if let Some(pattern) = attr(node, "pattern") {
        out.push(format!("pattern={pattern}"));
    }
    if attr(node, "type").as_deref() == Some("email") {
        out.push("email".to_owned());
    }
    out
}

/// One form family of A18 Field to control over one rendered fixture.
///
/// * `form`: picks the family's forms by an attribute (`hx-post`, `hx-patch`, `data-block-url`,
///   `id`, ...) whose value contains the given text;
/// * `cases`: each field the family's write can refuse and the key of the control it resolves
///   to (a key prefix, for ids that carry an entity id), `None` when it stays in the alert;
/// * `constrained`: each control key prefix with its constraint attributes; every other
///   control of the form carries none.
fn family(
    name: &str,
    dom: &Dom,
    form: (&str, &str),
    cases: &[(&str, Option<&str>)],
    constrained: &[(&str, &[&str])],
) {
    let forms: Vec<Node> = elements(dom, "form")
        .into_iter()
        .filter(|f| attr(f, form.0).is_some_and(|v| v.contains(form.1)))
        .collect();
    assert!(!forms.is_empty(), "{name}: no form with {form:?}");
    for f in &forms {
        assert!(attr(f, "novalidate").is_some(), "{name}: novalidate");
        for (field, want) in cases {
            let got = resolve(dom, f, field).map(|c| control_key(&c));
            match want {
                Some(prefix) => assert!(
                    got.as_deref().is_some_and(|k| k.starts_with(prefix)),
                    "{name}: {field} resolves to {got:?}, expected {prefix}"
                ),
                None => assert_eq!(got, None, "{name}: {field} must stay in the alert"),
            }
        }
        for control in form_elements(dom, f) {
            let key = control_key(&control);
            let want: Vec<String> = constrained
                .iter()
                .find(|(prefix, _)| key.starts_with(prefix))
                .map_or_else(Vec::new, |(_, attrs)| {
                    attrs.iter().map(|a| (*a).to_owned()).collect()
                });
            assert_eq!(
                constraints(&control),
                want,
                "{name}: constraint attributes of {key}"
            );
        }
    }
    // Each anchor lies inside the scope of a form of the family.
    for anchor in with_any_attr(dom, "data-error-for") {
        assert!(
            forms.iter().any(|f| inside(&anchor, &error_scope(f))),
            "{name}: anchor {} outside every scope",
            control_key(&anchor)
        );
    }
}

const TAG_PATTERN: &str = "pattern=[a-z0-9_\\-]{1,50}";

#[test]
fn admin_projects_and_project_description_resolve_their_fields() {
    let dom = render("admin_project_form", &AdminProjectForm { csrf_token: CSRF });
    family(
        "admin_project_form",
        &dom,
        ("hx-post", "/admin/projects"),
        &[
            ("name", Some("#admin-project-name")),
            ("owners", Some("#admin-project-owner-search")),
        ],
        &[(
            "#admin-project-name",
            &["required", "pattern=[a-z][a-z0-9_]{0,49}"],
        )],
    );
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "project_desc_form",
            &t::projects::ProjectDescForm {
                project: &w.project,
                settings: &w.settings,
                csrf_token: CSRF,
            },
        );
        family(
            "project_desc_form",
            &dom,
            ("hx-patch", "/projects/"),
            &[("desc", Some("#project-desc"))],
            &[],
        );
    }
}

#[test]
fn members_resolve_role_and_the_user_anchor() {
    let w = world(Variant::Maximal);
    let dom = render(
        "members",
        &Members {
            caller: &w.caller,
            project: &w.project,
            page: &w.members,
        },
    );
    family(
        "members",
        &dom,
        ("id", "member-add"),
        &[
            ("role", Some("#member-add-role")),
            ("user", Some("#member-search")),
        ],
        &[],
    );
    let dom = render(
        "member_row",
        &MemberRow {
            project: &w.project,
            member: &w.member,
            csrf_token: CSRF,
        },
    );
    family(
        "member_row",
        &dom,
        ("hx-patch", "/members/"),
        &[("role", Some("name=role"))],
        &[],
    );
    // User searches (step 3): the search input itself is the control named `q`.
    let searches: Vec<Node> = with_attr(&dom_of_members(w), "name", "q");
    assert_eq!(searches.len(), 1);
    assert!(attr(&searches[0], "hx-get").is_some());
}

fn dom_of_members(w: &World) -> Dom {
    render(
        "members",
        &Members {
            caller: &w.caller,
            project: &w.project,
            page: &w.members,
        },
    )
}

#[test]
fn work_items_and_their_actions_resolve_their_fields() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "wi_form",
            &WorkItemForm {
                project: &w.project,
                item: w.edited.as_ref(),
                options: &w.options,
                assignees: if w.edited.is_none() {
                    Some(&w.assignee_options)
                } else {
                    None
                },
                csrf_token: CSRF,
            },
        );
        let create = w.edited.is_none();
        let mut cases = vec![
            ("title", Some("#wi-title")),
            ("desc", Some("#wi-desc")),
            ("parent", Some("#wi-parent")),
            ("sprint", Some("#wi-sprint")),
            ("release", Some("#wi-release")),
            ("planstart", Some("#wi-planstart")),
            ("planend", Some("#wi-planend")),
            ("starteddt", Some("#wi-starteddt")),
        ];
        let mut constrained: Vec<(&str, &[&str])> = vec![("#wi-title", &["required"])];
        if create {
            cases.push(("kind", Some("#wi-kind")));
            constrained.push(("#wi-kind", &["required"]));
            // FR-WI-038: `WI_ASSIGNEE_INELIGIBLE` and `MALFORMED` on the create form's select.
            cases.push(("assignee", Some("#wi-assignee")));
        } else {
            // The edit form has no assignee control: the refusal stays in the alert.
            cases.push(("assignee", None));
        }
        family(
            "wi_form",
            &dom,
            (if create { "hx-post" } else { "hx-patch" }, "/workitems"),
            &cases,
            &constrained,
        );
    }
    let w = world(Variant::Maximal);
    let dom = render(
        "wi_blocks",
        &WorkItemBlocks {
            project: &w.project,
            wiid: w.detail.item.id,
            blocked_by: &w.detail.blocked_by,
            blocks: &w.detail.blocks,
            can_block: w.detail.can_block,
            csrf_token: CSRF,
        },
    );
    family(
        "wi_blocks",
        &dom,
        ("data-block-url", "/blocks/"),
        &[("wiid", Some("#wi-block"))],
        &[],
    );
    // The client check of a blocking-link id reads its message from the catalogue.
    for form in with_any_attr(&dom, "data-block-url") {
        assert_eq!(
            attr(&form, "data-wiid-message").as_deref(),
            Some("Enter a Work Item id (a whole number above 0).")
        );
    }
}

#[test]
fn comments_and_tags_resolve_their_fields() {
    let w = world(Variant::Typical);
    let dom = render(
        "comment_form",
        &t::comments::CommentForm {
            project: &w.project,
            wiid: w.detail.item.id,
            csrf_token: CSRF,
        },
    );
    family(
        "comment_form",
        &dom,
        ("hx-post", "/comments"),
        &[
            ("kind", Some("#comment-kind")),
            ("text", Some("#comment-text")),
        ],
        &[
            ("#comment-kind", &["required"]),
            ("#comment-text", &["required"]),
        ],
    );
    let dom = render(
        "comment_edit",
        &t::comments::CommentEdit {
            project: &w.project,
            comment: &w.comment_view.comment,
            csrf_token: CSRF,
        },
    );
    family(
        "comment_edit",
        &dom,
        ("hx-patch", "/comments/"),
        &[("text", Some("#comment-edit-"))],
        &[("#comment-edit-", &["required"])],
    );
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "tag_form",
            &TagForm {
                project: &w.project,
                tag: w.edited_tag.as_ref(),
                csrf_token: CSRF,
            },
        );
        family(
            "tag_form",
            &dom,
            (
                if w.edited_tag.is_some() {
                    "hx-patch"
                } else {
                    "hx-post"
                },
                "/tags",
            ),
            &[
                ("name", Some("#tag-name")),
                ("value", Some("#tag-value")),
                ("color", Some("#tag-color")),
                ("desc", Some("#tag-desc")),
            ],
            &[
                ("#tag-name", &["required", TAG_PATTERN]),
                ("#tag-value", &[TAG_PATTERN]),
            ],
        );
    }
}

#[test]
fn sprints_and_releases_resolve_their_fields() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "sprint_form",
            &t::planning::SprintForm {
                project: &w.project,
                sprint: w.edited_sprint.as_ref(),
                csrf_token: CSRF,
            },
        );
        family(
            "sprint_form",
            &dom,
            (
                if w.edited_sprint.is_some() {
                    "hx-patch"
                } else {
                    "hx-post"
                },
                "/sprints",
            ),
            &[
                ("name", Some("#sprint-name")),
                ("goal", Some("#sprint-goal")),
                ("startdt", Some("#sprint-startdt")),
                ("enddt", Some("#sprint-enddt")),
            ],
            &[
                ("#sprint-name", &["required"]),
                ("#sprint-startdt", &["required"]),
                ("#sprint-enddt", &["required"]),
            ],
        );
        let dom = render(
            "release_form",
            &t::planning::ReleaseForm {
                project: &w.project,
                release: w.edited_release.as_ref(),
                csrf_token: CSRF,
            },
        );
        family(
            "release_form",
            &dom,
            (
                if w.edited_release.is_some() {
                    "hx-patch"
                } else {
                    "hx-post"
                },
                "/releases",
            ),
            &[
                ("name", Some("#release-name")),
                ("desc", Some("#release-desc")),
                ("plandt", Some("#release-plandt")),
                ("releaseddt", None),
            ],
            &[("#release-name", &["required"])],
        );
    }
    let w = world(Variant::Maximal);
    let dom = render(
        "release",
        &ReleaseFragment {
            project: &w.project,
            view: &w.release_view,
            csrf_token: CSRF,
        },
    );
    family(
        "release action",
        &dom,
        ("hx-post", "/release"),
        &[("releaseddt", Some("#release-date-"))],
        &[("#release-date-", &["required"])],
    );
}

#[test]
fn boards_resolve_name_and_the_tags_anchor() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "board_new",
            &BoardNew {
                project: &w.project,
                tags: &w.tag_options,
                csrf_token: CSRF,
            },
        );
        family(
            "board_new",
            &dom,
            ("hx-post", "/boards"),
            &[("name", Some("#board-new-name")), ("tags", Some("name="))],
            &[("#board-new-name", &["required"])],
        );
        let anchors = with_attr(&dom, "data-error-for", "tags");
        assert_eq!(anchors.len(), 1);
        assert!(attr(&anchors[0], "data-tag-add").is_some());
        let dom = render(
            "board_config",
            &BoardConfig {
                project: &w.project,
                board: &w.board,
                tags: &w.tag_options,
                csrf_token: CSRF,
            },
        );
        family(
            "board_config",
            &dom,
            ("hx-patch", "/boards/"),
            &[
                ("name", Some("#board-config-name-")),
                ("tags", Some("name=")),
            ],
            &[("#board-config-name-", &["required"])],
        );
    }
}

#[test]
fn profiles_and_tokens_resolve_their_fields() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = render(
            "profile_form",
            &ProfileForm {
                profile: &w.profile,
                base: w.profile_path,
                csrf_token: CSRF,
            },
        );
        family(
            "profile_form",
            &dom,
            ("hx-patch", ""),
            &[
                ("name", Some("#profile-name")),
                ("email", Some("#profile-email")),
                ("displayname", Some("#profile-displayname")),
            ],
            &[("#profile-email", &["email"])],
        );
        let dom = render(
            "photo_fragment",
            &PhotoFragment {
                profile: &w.profile,
                base: w.profile_path,
                csrf_token: CSRF,
            },
        );
        family(
            "photo_fragment",
            &dom,
            ("hx-put", "/photo"),
            &[("photo", Some("#photo-file-"))],
            &[],
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Work Item assignee (testing.md T9, Assignee; FR-WI-028, FR-WI-030, FR-WI-034, FR-WI-037,
// FR-WI-038, FR-VIEW-034, FR-KBN-032, FR-KBN-033, FR-ACC-027; rmp #217, #221)
// ---------------------------------------------------------------------------------------------

/// `(value, label, selected)` of each option of the one select `#id`.
fn select_options(dom: &Dom, id: &str) -> Vec<(String, String, bool)> {
    let selects = with_attr(dom, "id", id);
    assert_eq!(selects.len(), 1, "one #{id}");
    let mut options = Vec::new();
    html::walk(&selects[0], &mut |node| {
        if html::tag(node).as_deref() == Some("option") {
            options.push((
                attr(node, "value").unwrap_or_default(),
                text(node),
                attr(node, "selected").is_some(),
            ));
        }
    });
    options
}

/// An option `(value, label, selected)`.
fn opt(value: &str, label: &str, selected: bool) -> (String, String, bool) {
    (value.to_owned(), label.to_owned(), selected)
}

fn wi_list_dom(w: &World) -> Dom {
    render(
        "wi_list",
        &WorkItemList {
            caller: &w.caller,
            project: &w.project,
            page: &w.work_items,
            options: &w.options,
            filters: w.wi_filters,
        },
    )
}

fn board_dom(w: &World) -> Dom {
    render(
        "board",
        &BoardPage {
            caller: &w.caller,
            project: &w.project,
            board: &w.board_view,
            options: &w.options,
            filters: w.board_filters,
        },
    )
}

/// FR-VIEW-034, FR-KBN-032: the assignee filter selects of the list and the board hold "Any",
/// "No assignee" and every assignee of the options (a nameless one as `User #<id>`), the active
/// filter selected; a filtered user absent from the options is one more option, selected; the
/// "load more" URLs carry the filter.
#[test]
fn fr_view_034_fr_kbn_032_the_assignee_filter_selects() {
    let typical = world(Variant::Typical);
    let dom = wi_list_dom(typical);
    assert_eq!(
        select_options(&dom, "wi-filter-assignee"),
        [
            opt("", "Any", false),
            opt("none", "No assignee", false),
            opt("2", "Ana Silva", false),
            opt("3", "Rui Costa", true),
            opt("4", "User #4", false),
        ]
    );
    assert!(
        strings(&dom).iter().any(|s| s.contains("assignee=3")),
        "the list's load more carries the filter"
    );
    let dom = board_dom(typical);
    assert_eq!(
        select_options(&dom, "board-filter-assignee"),
        [
            opt("", "Any", false),
            opt("none", "No assignee", true),
            opt("2", "Ana Silva", false),
            opt("3", "Rui Costa", false),
            opt("4", "User #4", false),
        ]
    );
    assert!(
        strings(&dom).iter().any(|s| s.contains("assignee=none")),
        "the column's load more carries the filter"
    );

    let maximal = world(Variant::Maximal);
    let options = select_options(&wi_list_dom(maximal), "wi-filter-assignee");
    assert_eq!(
        options,
        [
            opt("", "Any", false),
            opt("none", "No assignee", false),
            opt("1", XSS, false),
            opt("9", "User #9", false),
            opt("35", "User #35", true),
        ]
    );
    assert_eq!(
        select_options(&board_dom(maximal), "board-filter-assignee"),
        [
            opt("", "Any", false),
            opt("none", "No assignee", false),
            opt("1", XSS, false),
            opt("9", "User #9", true),
        ]
    );

    // No filter: nothing selected, so "Any" shows.
    let empty = world(Variant::Empty);
    assert_eq!(
        select_options(&wi_list_dom(empty), "wi-filter-assignee"),
        [opt("", "Any", false), opt("none", "No assignee", false)]
    );
    assert_eq!(
        select_options(&board_dom(empty), "board-filter-assignee"),
        [opt("", "Any", false), opt("none", "No assignee", false)]
    );
}

/// FR-WI-037, FR-KBN-033: the list rows, the children table, the board cards and the item page
/// show the assignee by name to display (`User #<id>` without one), or "No assignee".
#[test]
fn fr_wi_037_fr_kbn_033_the_assignee_shows_on_rows_cards_and_the_item_page() {
    let w = world(Variant::Typical);
    let rows = render(
        "wi_rows",
        &t::work_items::WorkItemRows {
            project: &w.project,
            page: &w.work_items,
            filters: w.wi_filters,
        },
    );
    assert_eq!(user_texts(&rows), ["Ana Silva", "Rui Costa"]);
    let row_texts: Vec<String> = elements(&rows, "tr").iter().map(text).collect();
    assert!(row_texts[2].contains("No assignee"), "{row_texts:?}");
    let row = render(
        "wi_row",
        &WorkItemRow {
            project: &w.project,
            item: &w.work_item_view,
        },
    );
    assert_eq!(user_texts(&row), ["User #4"]);
    let summary = render(
        "wi_summary",
        &WorkItemSummary {
            project: &w.project,
            detail: &w.detail,
            csrf_token: CSRF,
        },
    );
    assert_eq!(user_texts(&summary), ["Ana Silva"]);
    let detail = render(
        "wi_detail",
        &WorkItemDetailPage {
            caller: &w.caller,
            project: &w.project,
            detail: &w.detail,
            children: &w.children,
            comments: &w.comments,
            tag_options: &w.tag_options,
        },
    );
    let texts = user_texts(&detail);
    assert!(
        texts.contains(&"Rui Costa".to_owned()),
        "the child's assignee: {texts:?}"
    );
    let cards = render(
        "column_cards",
        &t::boards::ColumnCards {
            project: &w.project,
            board_id: w.board_view.id.get(),
            column_id: w.board_view.columns[0].id.get(),
            page: &w.column_cards,
            filters: w.board_filters,
        },
    );
    let assignees: Vec<String> = with_class(&cards, "card-assignee")
        .iter()
        .map(text)
        .collect();
    assert_eq!(assignees, ["Ana Silva", "No assignee"]);
    let m = world(Variant::Maximal);
    let card = render(
        "card",
        &t::boards::CardFragment {
            project: &m.project,
            card: &m.card,
        },
    );
    assert_eq!(user_texts(&card), [XSS]);
    let summary = render(
        "wi_summary",
        &WorkItemSummary {
            project: &m.project,
            detail: &m.detail,
            csrf_token: CSRF,
        },
    );
    assert_eq!(user_texts(&summary), ["User #9"]);
    let e = world(Variant::Empty);
    let summary = render(
        "wi_summary",
        &WorkItemSummary {
            project: &e.project,
            detail: &e.detail,
            csrf_token: CSRF,
        },
    );
    assert!(user_texts(&summary).is_empty(), "no user named");
    assert!(
        strings(&summary).iter().any(|s| s == "No assignee"),
        "no assignee is said"
    );
}

fn assign_form_dom(w: &World) -> Dom {
    render(
        "wi_assign_form",
        &t::work_items::WorkItemAssignForm {
            project: &w.project,
            detail: &w.detail,
            options: &w.assignee_options,
            csrf_token: CSRF,
        },
    )
}

/// FR-WI-028, FR-WI-030, FR-WI-034: the assignee form submits `PATCH …/workitems/{id}` with
/// `assignee` only: "No assignee" (empty) then the assignable members, the current assignee
/// selected; a current assignee no longer assignable is one more option, selected, labelled
/// " (not assignable)". `WI_ASSIGNEE_INELIGIBLE` and `MALFORMED` on `assignee` resolve to its
/// select (A18, Field to control).
#[test]
fn fr_wi_028_030_034_the_assign_form() {
    let typical = world(Variant::Typical);
    let dom = assign_form_dom(typical);
    assert_eq!(
        select_options(&dom, "wi-assign-assignee"),
        [
            opt("", "No assignee", false),
            opt("2", "Ana Silva", true),
            opt("3", "Rui Costa", false),
        ]
    );
    let forms = elements(&dom, "form");
    assert_eq!(forms.len(), 1);
    assert_eq!(
        attr(&forms[0], "hx-patch").as_deref(),
        Some("/projects/demo/workitems/10")
    );
    // Only the assignee (and the CSRF token) is submitted.
    let names: BTreeSet<String> = with_any_attr(&dom, "name")
        .iter()
        .filter_map(|n| attr(n, "name"))
        .collect();
    assert_eq!(names, set(&["assignee", "csrf_token"]));
    family(
        "wi_assign_form",
        &dom,
        ("hx-patch", "/workitems/"),
        &[("assignee", Some("#wi-assign-assignee"))],
        &[],
    );

    let maximal = world(Variant::Maximal);
    assert_eq!(
        select_options(&assign_form_dom(maximal), "wi-assign-assignee"),
        [
            opt("", "No assignee", false),
            opt("1", XSS, false),
            opt("9", "User #9 (not assignable)", true),
        ]
    );
    let empty = world(Variant::Empty);
    assert_eq!(
        select_options(&assign_form_dom(empty), "wi-assign-assignee"),
        [opt("", "No assignee", true), opt("2", "User #2", false)]
    );
}

/// FR-WI-038: the create form offers the assignee select ("No assignee" selected, then the
/// assignable members); the edit form has no assignee control, so an assignee refusal there
/// stays in the alert.
#[test]
fn fr_wi_038_the_create_form_has_the_assignee_select_and_the_edit_form_none() {
    let empty = world(Variant::Empty);
    assert!(
        empty.edited.is_none(),
        "the empty variant renders the create form"
    );
    let create = render(
        "wi_form",
        &WorkItemForm {
            project: &empty.project,
            item: None,
            options: &empty.options,
            assignees: Some(&empty.assignee_options),
            csrf_token: CSRF,
        },
    );
    assert_eq!(
        select_options(&create, "wi-assignee"),
        [opt("", "No assignee", true), opt("2", "User #2", false)]
    );
    let typical = world(Variant::Typical);
    let edit = render(
        "wi_form",
        &WorkItemForm {
            project: &typical.project,
            item: typical.edited.as_ref(),
            options: &typical.options,
            assignees: None,
            csrf_token: CSRF,
        },
    );
    assert!(
        with_attr(&edit, "id", "wi-assignee").is_empty(),
        "no assignee select"
    );
    assert!(
        with_attr(&edit, "name", "assignee").is_empty(),
        "no assignee field"
    );
}

/// FR-ACC-027: the members page shows each member's e-mail, nothing when absent.
#[test]
fn fr_acc_027_the_member_list_shows_the_email() {
    let w = world(Variant::Typical);
    let dom = render(
        "members",
        &Members {
            caller: &w.caller,
            project: &w.project,
            page: &w.members,
        },
    );
    let headers: Vec<String> = elements(&dom, "th").iter().map(text).collect();
    assert!(headers.iter().any(|h| h == "E-mail"), "{headers:?}");
    let rows: Vec<Vec<String>> = elements(&dom, "tr")
        .iter()
        .skip(1)
        .map(|tr| {
            let mut cells = Vec::new();
            html::walk(tr, &mut |n| {
                if html::tag(n).as_deref() == Some("td") {
                    cells.push(text(n));
                }
            });
            cells
        })
        .filter(|cells| cells.len() > 1)
        .collect();
    assert_eq!(
        rows[0][..2],
        ["Ana Silva".to_owned(), "ana.silva@example.com".to_owned()]
    );
    assert_eq!(rows[1][..2], ["Rui Costa".to_owned(), String::new()]);
}
