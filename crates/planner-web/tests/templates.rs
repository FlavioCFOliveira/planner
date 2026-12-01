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
use common::{CSRF, Variant, World, XSS};
use html::{Dom, attr, elements, strings, text, with_attr, with_class};
use planner_business_contracts::dto::{GanttRow, GanttView, UserCard};
use planner_web::templates::admin::{
    AdminProjectForm, AdminProjectRow, AdminProjectRows, AdminProjectsPage, AdminUserRow,
    AdminUserRows, AdminUsersPage, OWNER_FIELD, PROJECT_ADD_FORM,
};
use planner_web::templates::audit::{PlatformAuditPage, ProjectAuditPage};
use planner_web::templates::boards::{
    BoardConfig, BoardNew, BoardPage, BoardsPage, CardFragment, ColumnCards,
};
use planner_web::templates::comments::{
    CommentEdit, CommentForm, CommentFragment, CommentItems, Comments,
};
use planner_web::templates::gantt::{GanttFilters, GanttPage, LABEL_WIDTH, PX_PER_DAY};
use planner_web::templates::identity::{
    PhotoFragment, ProfileForm, ProfileFragment, ProfilePage, UserCardFragment,
};
use planner_web::templates::layout::{ErrorFragment, ErrorPage, Layout, Login, NavProject};
use planner_web::templates::planning::{
    ReleaseForm, ReleaseFragment, ReleasePage, ReleaseRows, ReleasesPage, SprintForm,
    SprintFragment, SprintPage, SprintRows, SprintsPage,
};
use planner_web::templates::projects::{
    MemberRow, MemberRows, Members, ProjectDesc, ProjectDescForm, ProjectPage, ProjectRows,
    Projects, UserSearch,
};
use planner_web::templates::tags::{TagForm, TagRow, TagsPage};
use planner_web::templates::tokens::{
    TokenForm, TokenRow, TokenRows, TokenSecretFragment, TokensPage,
};
use planner_web::templates::work_items::{
    WorkItemBlocks, WorkItemDetailPage, WorkItemForm, WorkItemList, WorkItemRow, WorkItemRows,
    WorkItemSummary, WorkItemTags,
};
use planner_web::website::render::{RenderSize, render_buffer};

/// The request id of the error fixtures (P7).
const REQUEST_ID: &str = "8f14e45f-ceea-467f-a8f1-9f2b3c1d0e7a";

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

snapshots! {
    layout, true => |w| Layout { caller: &w.caller };
    nav_project, false => |w| NavProject { project: &w.project };
    error_page, false => |w| ErrorPage {
        status: w.error_status,
        code: w.error_code,
        requirement: w.error_requirement,
        request_id: REQUEST_ID,
    };
    error_fragment, false => |w| ErrorFragment {
        status: w.error_status,
        code: w.error_code,
        requirement: w.error_requirement,
        request_id: REQUEST_ID,
    };
    profile_page, true => |w| ProfilePage { caller: &w.caller, profile: &w.profile, base: w.profile_path };
    profile_fragment, true => |w| ProfileFragment { profile: &w.profile, base: w.profile_path };
    profile_form, true => |w| ProfileForm { profile: &w.profile, base: w.profile_path, csrf_token: CSRF };
    photo_fragment, false => |w| PhotoFragment { profile: &w.profile, base: w.profile_path, csrf_token: CSRF };
    user_card, false => |w| UserCardFragment { card: &w.user_card };
    projects, true => |w| Projects { caller: &w.caller, page: &w.projects };
    project_rows, false => |w| ProjectRows { page: &w.projects };
    project_page, true => |w| ProjectPage { caller: &w.caller, project: &w.project, settings: &w.settings };
    project_desc, true => |w| ProjectDesc { project: &w.project, settings: &w.settings };
    project_desc_form, true => |w| ProjectDescForm { project: &w.project, settings: &w.settings, csrf_token: CSRF };
    members, true => |w| Members { caller: &w.caller, project: &w.project, page: &w.members };
    member_rows, true => |w| MemberRows { project: &w.project, page: &w.members, csrf_token: CSRF };
    member_row, false => |w| MemberRow { project: &w.project, member: &w.member, csrf_token: CSRF };
    user_search, true => |w| UserSearch {
        result: &w.search,
        field: if w.search_multiple { OWNER_FIELD } else { "user" },
        form: if w.search_multiple { PROJECT_ADD_FORM } else { "member-add" },
        multiple: w.search_multiple,
    };
    wi_list, true => |w| WorkItemList {
        caller: &w.caller,
        project: &w.project,
        page: &w.work_items,
        options: &w.options,
        filters: w.wi_filters,
    };
    wi_rows, true => |w| WorkItemRows { project: &w.project, page: &w.work_items, filters: w.wi_filters };
    wi_row, true => |w| WorkItemRow { project: &w.project, item: &w.work_item };
    wi_detail, true => |w| WorkItemDetailPage {
        caller: &w.caller,
        project: &w.project,
        detail: &w.detail,
        children: &w.children,
        comments: &w.comments,
        project_tags: &w.tags,
    };
    wi_summary, true => |w| WorkItemSummary { project: &w.project, detail: &w.detail, csrf_token: CSRF };
    wi_form, true => |w| WorkItemForm {
        project: &w.project,
        item: w.edited.as_ref(),
        options: &w.options,
        csrf_token: CSRF,
    };
    wi_tags, false => |w| WorkItemTags {
        project: &w.project,
        wiid: w.detail.item.id,
        tags: &w.detail.tags,
        project_tags: &w.tags,
        csrf_token: CSRF,
    };
    wi_blocks, false => |w| WorkItemBlocks {
        project: &w.project,
        wiid: w.detail.item.id,
        blocked_by: &w.detail.blocked_by,
        blocks: &w.detail.blocks,
        csrf_token: CSRF,
    };
    comments, true => |w| Comments { project: &w.project, wiid: w.detail.item.id, page: &w.comments, csrf_token: CSRF };
    comment_items, true => |w| CommentItems { project: &w.project, wiid: w.detail.item.id, page: &w.comments, csrf_token: CSRF };
    comment, true => |w| CommentFragment { project: &w.project, view: &w.comment_view, csrf_token: CSRF };
    comment_form, false => |w| CommentForm { project: &w.project, wiid: w.detail.item.id, csrf_token: CSRF };
    comment_edit, true => |w| CommentEdit { project: &w.project, comment: &w.comment_view.comment, csrf_token: CSRF };
    boards, true => |w| BoardsPage { caller: &w.caller, project: &w.project, boards: &w.boards };
    board, true => |w| BoardPage {
        caller: &w.caller,
        project: &w.project,
        board: &w.board_view,
        options: &w.options,
        filters: w.board_filters,
    };
    card, true => |w| CardFragment { project: &w.project, card: &w.card };
    column_cards, true => |w| ColumnCards {
        project: &w.project,
        board_id: w.board_view.id,
        column_id: w.board_view.columns[0].id,
        page: &w.column_cards,
        filters: w.board_filters,
    };
    board_new, false => |w| BoardNew { project: &w.project, tags: &w.tags, csrf_token: CSRF };
    board_config, true => |w| BoardConfig { project: &w.project, board: &w.board, tags: &w.tags, csrf_token: CSRF };
    gantt, true => |w| GanttPage {
        caller: &w.caller,
        project: &w.project,
        view: &w.gantt,
        options: &w.options,
        filters: w.gantt_filters,
    };
    sprints, true => |w| SprintsPage { caller: &w.caller, project: &w.project, page: &w.sprints };
    sprint_rows, true => |w| SprintRows { project: &w.project, page: &w.sprints, csrf_token: CSRF };
    sprint_page, true => |w| SprintPage { caller: &w.caller, project: &w.project, view: &w.sprint_view };
    sprint, true => |w| SprintFragment { project: &w.project, view: &w.sprint_view, csrf_token: CSRF };
    sprint_form, true => |w| SprintForm { project: &w.project, sprint: w.edited_sprint.as_ref(), csrf_token: CSRF };
    releases, true => |w| ReleasesPage { caller: &w.caller, project: &w.project, page: &w.releases };
    release_rows, true => |w| ReleaseRows { project: &w.project, page: &w.releases, csrf_token: CSRF };
    release_page, true => |w| ReleasePage { caller: &w.caller, project: &w.project, view: &w.release_view };
    release, true => |w| ReleaseFragment { project: &w.project, view: &w.release_view, csrf_token: CSRF };
    release_form, true => |w| ReleaseForm { project: &w.project, release: w.edited_release.as_ref(), csrf_token: CSRF };
    project_audit, true => |w| ProjectAuditPage {
        caller: &w.caller,
        project: Some(&w.project),
        page: &w.project_audit,
        order: w.audit_order,
    };
    platform_audit, true => |w| PlatformAuditPage {
        caller: &w.caller,
        project: None,
        page: &w.platform_audit,
        order: w.audit_order,
    };
    tags, true => |w| TagsPage { caller: &w.caller, project: &w.project, tags: &w.tags };
    tag_row, true => |w| TagRow { project: &w.project, tag: &w.tag, csrf_token: CSRF };
    tag_form, true => |w| TagForm { project: &w.project, tag: w.edited_tag.as_ref(), csrf_token: CSRF };
    admin_projects, true => |w| AdminProjectsPage { caller: &w.caller, page: &w.projects };
    admin_project_rows, false => |w| AdminProjectRows { page: &w.projects, csrf_token: CSRF };
    admin_project_row, false => |w| AdminProjectRow { item: &w.project_item, csrf_token: CSRF };
    admin_users, true => |w| AdminUsersPage { caller: &w.caller, page: &w.admin_users };
    admin_user_rows, true => |w| AdminUserRows { page: &w.admin_users, csrf_token: CSRF };
    admin_user_row, false => |w| AdminUserRow { view: &w.admin_user, csrf_token: CSRF };
    tokens, true => |w| TokensPage { caller: &w.caller, page: &w.tokens };
    token_rows, false => |w| TokenRows { page: &w.tokens, csrf_token: CSRF };
    token_row, false => |w| TokenRow { token: &w.token, csrf_token: CSRF };
    token_form, false => |w| TokenForm { choices: &w.choices, csrf_token: CSRF };
}

/// The templates without input fields have one fixture.
#[test]
fn fieldless_templates() {
    check("login", &Login);
    check("admin_project_form", &AdminProjectForm { csrf_token: CSRF });
    let w = world(Variant::Typical);
    check("token_secret", &TokenSecretFragment { secret: &w.secret });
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
                    csrf_token: CSRF,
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
                    csrf_token: CSRF,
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
                    tags: &w.tags,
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
                    project_tags: &w.tags,
                    csrf_token: CSRF,
                },
            ))
        },
    );
    flags(
        "wi_blocks",
        [&[
            "hx-delete /projects/demo/workitems/12/blocks/10",
            "data-block-url /projects/demo/workitems/{id}/blocks/10",
            "data-block-url /projects/demo/workitems/10/blocks/{blocked_id}",
        ]],
        |[on]| {
            controls(&render(
                "wi_blocks",
                &WorkItemBlocks {
                    project: &with(on),
                    wiid: w.detail.item.id,
                    blocked_by: &w.detail.blocked_by,
                    blocks: &w.detail.blocks,
                    csrf_token: CSRF,
                },
            ))
        },
    );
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
                boards: &w.boards,
            },
        ))
    });
}

#[test]
fn is_admin_shows_the_administration_links() {
    let w = world(Variant::Typical);
    let admin_links = |is_admin: bool| {
        let mut caller = w.caller.clone();
        caller.is_admin = is_admin;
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
        assert_eq!(!elements(&dom, "img").is_empty(), has_photo);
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
            with_attr(&dom, "src", "/users/3/photo").len(),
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
                csrf_token: CSRF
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
    assert_eq!(cells[9], "2026-11-30 14:05:09 UTC");
    let planned = render(
        "wi_row",
        &WorkItemRow {
            project: &w.project,
            item: &w.work_items.items[0],
        },
    );
    let cells: Vec<String> = elements(&planned, "td").iter().map(text).collect();
    assert_eq!(cells[6], "2026-12-01");
    assert_eq!(cells[9], "");
    // The edit form keeps the seconds of `starteddt` in its datetime-local value.
    let form = render(
        "wi_form",
        &WorkItemForm {
            project: &w.project,
            item: Some(&w.work_items.items[0]),
            options: &w.options,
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
        sprint: Some(planner_domain::ids::SprintId::new(3)),
        release: Some(planner_domain::ids::ReleaseId::new(1)),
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
        sprint: Some(planner_domain::ids::SprintId::new(2)),
        release: None,
    };
    let dom = gantt_case("fr_view_018_empty", &view, filters);
    assert!(chart(&dom).is_none());
    assert!(with_class(&dom, "gantt-legend").is_empty());
    let notices: Vec<String> = with_class(&dom, "notice").iter().map(text).collect();
    assert_eq!(notices, ["Nothing to show for these filters"]);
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
    assert!(rejected(
        r#"<form hx-delete="/x"><input type="hidden" name="csrf_token" value="other"></form>"#
    ));
    assert!(!rejected(
        r#"<form method="get" action="/x"><select name="sprint"></select></form>"#
    ));
    assert!(rejected("<p><script>alert(1)</script></p>"));
    assert!(rejected(r#"<p style="color:red" onclick="x()">x</p>"#));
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
