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
use common::{CSRF, REQUEST_ID, Variant, World, XSS, at};
use html::{Dom, attr, elements, strings, text, with_attr, with_class};
use planner_business_contracts::dto::{
    ActivityItem, ActivityNames, ActivityShow, AdministeredProjectListView, AppliedFilter,
    AuditListView, BoardColumnSummary, BoardListView, BoardTagOption, BoardTagOptions,
    BulkEditFields, BulkEditParents, CardPlacesView, CreationOptions, EmptyList, EmptyPlanningList,
    FilterField, FilterOp, FilterValue, GanttRow, GanttView, LinkRole, MemberListView, MyWork,
    OpenIssues, OverviewSprint, PlanningItems, PlanningTarget, ProjectContext, ProjectListView,
    ProjectOverview, ReleaseListView, ResultPage, SpecialValue, SprintListView, SprintTime,
    TagListView, TokenView, UnassignedWork, UserCard, UserListView, Velocity, WorkItemCandidates,
    WorkItemPageView, WorkItemRowView, WorkItemRowsView, WorkItemState, WorkItemTotals,
};
use planner_domain::entities::{AuditChange, AuditValue, Release, Sprint, Tag};
use planner_domain::enums::{
    AuditAction, BoardColumnKind, PlatformAuditEntity, ProjectAuditEntity, ReleaseState, Role,
    SprintState, TagType, TokenKind, UserState, WorkItemKind,
};
use planner_domain::values::DeviceId;
use planner_web::templates as t;
use planner_web::templates::activity::{Activity, ActivityAt, ActivitySection};
use planner_web::templates::admin::{
    AdminProjectPage, AdminProjectsPage, AdminUsersPage, ProjectDialog,
};
use planner_web::templates::audit::{PlatformAuditPage, ProjectAuditPage};
use planner_web::templates::boards::{BoardConfig, BoardNew, BoardPage, BoardsPage, ColumnTag};
use planner_web::templates::comments::{CommentFragment, Comments, CommentsAt};
use planner_web::templates::gantt::{GanttFilters, GanttPage, LABEL_WIDTH, PX_PER_DAY};
use planner_web::templates::identity::{
    PhotoFragment, ProfileForm, ProfilePage, ProfilePath, UserCardFragment,
};
use planner_web::templates::layout::{ErrorFragment, ErrorPage, FieldError, Layout, Login};
use planner_web::templates::messages;
use planner_web::templates::oauth::RefusedPage;
use planner_web::templates::pagination::ListOrder;
use planner_web::templates::planning::{
    ReleaseFragment, ReleasePage, ReleasesPage, SprintFragment, SprintPage, SprintsPage,
};
use planner_web::templates::projects::{
    DescPlace, MEMBER_ADD_FORM, MemberAddDialog, MemberDialog, Members, ProjectDesc,
    ProjectDescDialog, ProjectPage, Projects, UserSearch,
};
use planner_web::templates::tags::{TagDialog, TagsPage};
use planner_web::templates::tokens::TokensPage;
use planner_web::templates::work_items::{
    ChildrenAt, PanelPlace, PanelSection, RowPlace, WorkItemBulk, WorkItemBulkFields,
    WorkItemBulkResult, WorkItemDetailPage, WorkItemForm, WorkItemLinks, WorkItemLinksForm,
    WorkItemLinksResults, WorkItemList, WorkItemPanel, WorkItemPanelField, WorkItemPanelMain,
    WorkItemPanelTags, WorkItemRowBody,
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
    check("project_dialog", &ProjectDialog { csrf_token: CSRF });
    check("oauth_refused", &RefusedPage);
}

// ---------------------------------------------------------------------------------------------
// Rights and state flags drive the controls (LA29)
// ---------------------------------------------------------------------------------------------

/// The request attributes that make a control: htmx requests and the `planner.js` URLs.
const CONTROL_ATTRS: [&str; 9] = [
    "hx-get",
    "hx-post",
    "hx-put",
    "hx-patch",
    "hx-delete",
    "data-move-url",
    "data-order-url",
    "data-block-url",
    "data-place-url",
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
            &["hx-get /projects/demo/comments/1/edit?place=page"],
            &["hx-delete /projects/demo/comments/1?place=page"],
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
                    at: page_at(),
                    photo: false,
                },
            ))
        },
    );
}

/// The item page of `page` for a caller with the rights `project`, over the children and the
/// activity of `w`.
fn item_dom(w: &World, project: &ProjectContext, page: &WorkItemPageView) -> Dom {
    render(
        "wi_detail",
        &WorkItemDetailPage {
            caller: &w.caller,
            project,
            page,
            children: &w.children,
            children_at: ChildrenAt::FIRST,
            activity: common::activity(w),
            choices: if project.can_write {
                common::panel_choices(w)
            } else {
                None
            },
        },
    )
}

/// The page `page` of the children, with no page size chosen.
const fn children_page(page: u32) -> ChildrenAt {
    ChildrenAt { page, limit: None }
}

/// The place of a comment on the item page as it opens.
const fn page_at() -> CommentsAt {
    CommentsAt::Page {
        children: ChildrenAt::FIRST,
        activity: ActivityAt::FIRST,
    }
}

/// FR-VIEW-065, FR-VIEW-068: each control of the item page follows the right of its operation; the
/// close and reopen controls follow their own flags.
#[test]
fn work_item_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    let item = "/projects/demo/workitems/10";
    flags(
        "wi_detail",
        [
            &[
                "hx-get /projects/demo/workitems/10/panel/main?edit=1&place=page",
                "hx-get /projects/demo/workitems/10/panel/parent?edit=1&place=page",
                "hx-get /projects/demo/workitems/10/panel/planstart?edit=1&place=page",
                "hx-get /projects/demo/workitems/10/panel/planend?edit=1&place=page",
                "hx-get /projects/demo/workitems/10/panel/starteddt?edit=1&place=page",
                "hx-patch /projects/demo/workitems/10",
                "hx-delete /projects/demo/workitems/10?place=page",
                "hx-get /projects/demo/workitems/10/links/new",
                "hx-delete /projects/demo/workitems/12/blocks/10?shown=10&place=page",
                "hx-post /projects/demo/workitems/10/comments",
            ],
            &["hx-post /projects/demo/workitems/10/close"],
            &["hx-post /projects/demo/workitems/10/reopen"],
            &["hx-get /projects/demo/workitems/new?parent=10"],
        ],
        |[can_write, can_close, can_reopen, can_add_child]| {
            let mut project = w.project.clone();
            project.can_write = can_write;
            let mut page = w.page.clone();
            page.can_add_child = can_add_child;
            page.panel.detail.can_close = can_close;
            page.panel.detail.can_reopen = can_reopen;
            controls(&item_dom(w, &project, &page))
        },
    );
    // The deletion goes to the list, so it is asked in a dialog and changes no part of the page.
    let dom = item_dom(w, &w.project, &w.page);
    let delete = by_id(&dom, "confirm-workitem-delete-10-form");
    assert_eq!(
        attr(&delete, "hx-delete"),
        Some(format!("{item}?place=page"))
    );
    assert_eq!(attr(&delete, "hx-swap").as_deref(), Some("none"));
}

#[test]
fn token_flag_drives_revoke() {
    let w = world(Variant::Typical);
    flags("tokens", [&["hx-post /tokens/5/revoke"]], |[can_revoke]| {
        let mut token = w.token.clone();
        token.can_revoke = can_revoke;
        token.revoked = !can_revoke;
        controls(&tokens_dom(w, &common::whole(vec![token])))
    });
}

#[test]
fn admin_user_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    flags(
        "admin_users",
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
            controls(&users_dom(w, &common::user_list(common::whole(vec![view]))))
        },
    );
}

/// `v` as string slices.
fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// LA29 on the board page (FR-KBN-036, FR-KBN-042, FR-KBN-043, FR-KBN-047…049, FR-KBN-056):
/// `can_move` adds the move and order URLs and `Move to start` / `Move to end` on each card;
/// `can_manage_settings` (the owner, FR-KBN-016) adds Configure, `Create list` and `Create new
/// board`; `can_configure` of a column adds the drag URL, the WIP limit form and the `Remove list`
/// confirmation, which names that column only (FR-KBN-070); `can_create` of a column adds its "+".
#[test]
fn board_flags_drive_the_controls() {
    let w = world(Variant::Typical);
    let base = "/projects/demo/boards/1";
    let mut move_urls = vec![format!("data-move-url {base}/moves")];
    move_urls.extend(
        w.board_view
            .columns
            .iter()
            .map(|c| format!("data-order-url {base}/columns/{}/order", c.id.get())),
    );
    let owner = vec![
        format!("hx-get {base}/edit"),
        format!("hx-get {base}/columns/new"),
        "hx-get /projects/demo/boards/new".to_owned(),
    ];
    let mut lists = Vec::new();
    lists.extend(
        w.board_view
            .columns
            .iter()
            .filter(|c| c.tag.is_some())
            .flat_map(|c| {
                let column = format!("{base}/columns/{}", c.id.get());
                [
                    format!("hx-patch {column}"),
                    format!("hx-delete {column}"),
                    format!("data-place-url {column}/place"),
                ]
            }),
    );
    let writer: Vec<String> = w
        .board_view
        .columns
        .iter()
        .filter(|c| c.kind != BoardColumnKind::Closed)
        .map(|c| format!("hx-get {base}/columns/{}/new", c.id.get()))
        .collect();
    assert!(
        w.board_view
            .columns
            .iter()
            .any(|c| c.kind == BoardColumnKind::Closed),
        "the fixture has a closed column"
    );
    let (move_urls, owner) = (strs(&move_urls), strs(&owner));
    let (writer, lists) = (strs(&writer), strs(&lists));
    let page = |[can_move, can_manage_settings, can_create, can_configure]: [bool; 4]| {
        let mut board = w.board_view.clone();
        board.can_move = can_move;
        for column in &mut board.columns {
            column.can_create &= can_create;
            column.can_configure = can_configure && column.tag.is_some();
        }
        let mut project = w.project.clone();
        project.can_manage_settings = can_manage_settings;
        render(
            "board",
            &BoardPage {
                caller: &w.caller,
                project: &project,
                board: &board,
            },
        )
    };
    flags("board", [&move_urls, &owner, &writer, &lists], |on| {
        controls(&page(on))
    });
    // `Move to start` / `Move to end` only with `can_move` (FR-KBN-043).
    let card_moves = |dom: &Dom| {
        let mut n = 0;
        html::walk(dom.root(), &mut |node| {
            if attr(node, "data-card-move").is_some() {
                n += 1;
            }
        });
        n
    };
    assert_eq!(card_moves(&page([false, true, true, true])), 0);
    let cards: usize = w
        .board_view
        .columns
        .iter()
        .map(|c| c.cards.items.len())
        .sum();
    assert_eq!(card_moves(&page([true, false, false, false])), 2 * cards);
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
        [&[
            "hx-get /projects/demo/workitems/new",
            "hx-post /projects/demo/workitems/bulk",
        ]],
        |[on]| {
            controls(&render(
                "wi_list",
                &WorkItemList {
                    caller: &w.caller,
                    project: &with(on),
                    rows: &w.wi_rows,
                    at: at(&w.wi_rows.page, None),
                },
            ))
        },
    );
    flags(
        "comments",
        [&["hx-get /projects/demo/workitems/10/comments/new?drawer=1"]],
        |[on]| {
            controls(&render(
                "comments",
                &Comments {
                    project: &with(on),
                    wiid: w.detail.item.id,
                    page: &w.comments,
                    number: 1,
                    limit: None,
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
                    list: &w.sprints,
                    at: at(&w.sprints.page, None),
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
                    list: &w.releases,
                    at: at(&w.releases.page, None),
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
                    list: &w.tags,
                    at: at(&w.tags.page, None),
                },
            ))
        },
    );
}

/// FR-VIEW-078, FR-WI-009: the form that adds a blocking link says what it adds only with
/// `can_block`; otherwise it adds an Issue that blocks the Work Item.
#[test]
fn can_block_drives_the_blocks_form() {
    let w = world(Variant::Typical);
    for can_block in [false, true] {
        let dom = render(
            "wi_links_form",
            &WorkItemLinksForm {
                project: &w.project,
                wiid: w.detail.item.id,
                can_block,
                csrf_token: CSRF,
            },
        );
        let role = by_id(&dom, "links-role");
        assert_eq!(attr(&role, "name").as_deref(), Some("role"));
        if can_block {
            assert_eq!(
                select_options(&dom, "links-role"),
                [
                    opt("blocked_by", "is blocked by", true),
                    opt("blocks", "blocks", false)
                ]
            );
        } else {
            assert_eq!(attr(&role, "type").as_deref(), Some("hidden"));
            assert_eq!(attr(&role, "value").as_deref(), Some("blocked_by"));
        }
        // The search sends the role with the text, and neither is sent by the form.
        let search = by_id(&dom, "links-search");
        assert_eq!(
            attr(&search, "hx-include").as_deref(),
            Some("#links-role"),
            "{can_block}"
        );
        assert!(form_owner(&dom, &search).is_none());
        assert!(form_owner(&dom, &role).is_none());
        assert_form_cancel("wi_links_form", &dom, false);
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
                place: DescPlace::Overview,
            },
        ))
    });
    flags(
        "members",
        [&[
            "hx-get /projects/demo/members/new",
            "hx-get /projects/demo/members/2/edit",
            "hx-delete /projects/demo/members/2",
            "hx-get /projects/demo/members/3/edit",
            "hx-delete /projects/demo/members/3",
        ]],
        |[on]| {
            controls(&render(
                "members",
                &Members {
                    caller: &w.caller,
                    project: &with(on),
                    list: &w.members,
                    at: at(&w.members.page, None),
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
                list: &w.boards,
                at: at(&w.boards.page, None),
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
        profile.photo = has_photo.then(common::photo_version);
        let dom = render(
            "photo",
            &PhotoFragment {
                profile: &profile,
                base: w.profile_path,
                csrf_token: CSRF,
                own: false,
            },
        );
        // The photo is a Tabler avatar whose `style` names the photo URL (SE7 typed value).
        let photo_style = format!(
            "background-image: url(/users/{}/photo?v={})",
            profile.user.id.get(),
            common::photo_version().as_str()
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

/// FR-IDN-034: the user menu of the header shows the photo of the session user, at the address of its
/// version, else the icon. The avatar is decorative: the menu button keeps its name.
#[test]
fn fr_idn_034_the_header_shows_the_photo_or_the_icon() {
    let w = world(Variant::Typical);
    for photo in [None, Some(common::photo_version())] {
        let mut caller = w.caller.clone();
        caller.ctx.photo.clone_from(&photo);
        let dom = render("layout", &Layout { caller: &caller });
        let avatar = by_id(&dom, "header-avatar");
        assert_eq!(attr(&avatar, "class").as_deref(), Some("avatar avatar-sm"));
        assert_eq!(attr(&avatar, "hx-swap-oob"), None);
        assert_eq!(
            attr(&avatar, "style"),
            photo.as_ref().map(|version| format!(
                "background-image: url(/users/{}/photo?v={})",
                w.caller.user.id.get(),
                version.as_str()
            ))
        );
        // What `planner.js` needs to bring a page that the browser kept up to date: the version, the
        // address up to it, and the icon, hidden behind a photo.
        assert_eq!(
            attr(&avatar, "data-version").as_deref(),
            Some(photo.as_ref().map_or("", |version| version.as_str()))
        );
        assert_eq!(
            attr(&avatar, "data-photo"),
            Some(format!("/users/{}/photo?v=", w.caller.user.id.get()))
        );
        let icons: Vec<Node> = with_attr(&dom, "class", "icon ti ti-user")
            .into_iter()
            .filter(|icon| inside(icon, &avatar))
            .collect();
        assert_eq!(icons.len(), 1);
        assert_eq!(attr(&icons[0], "hidden").is_some(), photo.is_some());
        assert_eq!(
            (attr(&avatar, "role"), attr(&avatar, "aria-label")),
            (None, None)
        );
        let button = with_attr(&dom, "aria-label", "Open user menu");
        assert_eq!(button.len(), 1);
        assert!(inside(&avatar, &button[0]));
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
                at: page_at(),
                photo: false,
                project: &w.project,
                view: &w.comment_view,
            }
        )),
        ["User #2"]
    );
    assert_eq!(
        user_texts(&render(
            "members",
            &Members {
                caller: &w.caller,
                project: &w.project,
                list: &common::member_list(common::whole(vec![w.member.clone()])),
                at: t::pagination::ListAt::FIRST,
            }
        )),
        ["User #1", "User #2"]
    );
    assert_eq!(
        user_texts(&users_dom(
            w,
            &common::user_list(common::whole(vec![w.admin_user.clone()]))
        )),
        ["User #1", "User #2"]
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
            form: MEMBER_ADD_FORM,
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
            list: &m.platform_audit,
            at: at(&m.platform_audit.page, None),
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
    let dom = item_dom(w, &w.project, &w.page);
    assert_eq!(panel_value(&dom, PanelSection::PlanStart), "2026-12-01");
    assert_eq!(
        panel_value(&dom, PanelSection::Started),
        "2026-12-01 09:00:00 UTC"
    );
    let mut page = w.page.clone();
    page.panel.detail.item = w.work_item.clone();
    let dates = words(&by_id(&item_dom(w, &w.project, &page), "wi-page-dates"));
    assert!(
        dates.starts_with("Closed2026-11-30 14:05:09 UTC"),
        "{dates}"
    );
    // The edit form keeps the seconds of `starteddt` in its datetime-local value.
    let form = panel_field_dom(w, PanelSection::Started, true);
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
        sprint: None,
        release: None,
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
        sprint: None,
        release: None,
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
        sprint: None,
        release: None,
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
            own: false,
        },
    );
    let inputs = with_attr(&dom, "type", "file");
    assert_eq!(inputs.len(), 1);
    assert_eq!(attr(&inputs[0], "accept"), None);
}

/// The list of tags of a Work Item and the board forms offer every tag of `TagOptions`, unpaged, whatever page of
/// the tag list is loaded (business-outputs.md `TagOptions`).
#[test]
fn tag_options_feed_apply_a_tag_and_the_board_forms() {
    let w = world(Variant::Typical);
    let m = world(Variant::Maximal);
    // A tag list page shorter than the options: the controls follow the options.
    let options = &m.tag_options;
    assert_eq!(options.tags.len(), 50);
    let choices = |columns| common::board_tags(&options.tags, columns);
    let dom = render(
        "wi_panel_field",
        &WorkItemPanelField {
            project: &w.project,
            view: &w.panel,
            section: PanelSection::Tags,
            edit: false,
            oob_parent: false,
            place: PanelPlace::Drawer,
            choices: common::panel_choices(m),
            csrf_token: CSRF,
        },
    );
    assert_eq!(with_any_attr(&dom, "data-tag-url").len(), 50);

    let ids = |dom: &Dom| -> Vec<String> {
        with_any_attr(dom, "data-tag-option")
            .iter()
            .filter(|o| attr(o, "hidden").is_none())
            .filter_map(|o| attr(o, "data-tag-option"))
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
            tags: &choices(&[]),
            csrf_token: CSRF,
        },
    );
    assert_eq!(ids(&dom), want);
    let dom = render(
        "board_config",
        &BoardConfig {
            project: &w.project,
            board: &w.board,
            tags: &choices(&w.board.columns),
            csrf_token: CSRF,
        },
    );
    // The configuration offers the tags that define no column of the board (FR-KBN-066).
    let used: Vec<String> = w
        .board
        .columns
        .iter()
        .filter_map(|c| c.kind.tag_id())
        .map(|t| t.get().to_string())
        .collect();
    let free: Vec<String> = want.into_iter().filter(|t| !used.contains(t)).collect();
    assert_eq!(ids(&dom), free);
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
        "tags",
        &TagsPage {
            caller: &w.caller,
            project: &w.project,
            list: &w.tags,
            at: at(&w.tags.page, None),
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

    // The same pills among the tags applied to a Work Item, then in its list of tags.
    let pill_texts =
        |dom: &Dom| -> Vec<String> { with_class(dom, "planner-tag").iter().map(text).collect() };
    assert_eq!(
        pill_texts(&panel_field_dom(w, PanelSection::Tags, false)),
        ["bug", "bug", "priority::high", "frontend"]
    );
    // The same pills in the tag picker of a board form (FR-KBN-072), each option before the
    // templates of the rows.
    let dom = render(
        "board_new",
        &BoardNew {
            project: &w.project,
            tags: &w.new_board_tags,
            csrf_token: CSRF,
        },
    );
    let all = ["bug", "priority::high", "frontend"];
    assert_eq!(pill_texts(&dom), [all, all].concat());
}

/// The links of the pagination blocks of `dom`, one block per element: its name, its summary,
/// and per entry the label, the class list and the address.
type BlockView = (String, String, Vec<(String, String, Option<String>)>);

fn blocks(dom: &Dom) -> Vec<BlockView> {
    blocks_in(dom.root())
}

/// The pagination blocks of `node`, itself included.
fn blocks_in(node: &markup5ever_rcdom::Handle) -> Vec<BlockView> {
    let mut out = Vec::new();
    html::walk(node, &mut |n| {
        let class = attr(n, "class").unwrap_or_default();
        if class != "card-footer d-flex flex-wrap align-items-center justify-content-end gap-2" {
            return;
        }
        let children = element_children(n);
        let [summary, nav, sizes] = &children[..] else {
            panic!("a block is a summary, a nav and the dropdown of the page size");
        };
        assert_eq!(
            attr(summary, "class").as_deref(),
            Some("m-0 me-auto text-secondary")
        );
        let label = attr(nav, "aria-label").expect("a named nav");
        size_menu(sizes, &label);
        let list = &element_children(nav)[0];
        assert_eq!(
            attr(list, "class").as_deref(),
            Some("pagination flex-wrap justify-content-end")
        );
        let entries = element_children(list)
            .iter()
            .map(|item| {
                let link = &element_children(item)[0];
                assert_eq!(
                    attr(item, "class").is_some_and(|c| c.contains("active")),
                    attr(link, "aria-current").as_deref() == Some("page"),
                    "active and aria-current go together"
                );
                (
                    attr(link, "aria-label").unwrap_or_else(|| text(link)),
                    attr(item, "class").unwrap_or_default(),
                    attr(link, "href"),
                )
            })
            .collect();
        out.push((label, text(summary), entries));
    });
    out
}

/// One link of the menu of the page sizes: its text, whether it is the current one, its address and
/// what it asks for in place.
type SizeView = (String, bool, String, Option<String>);

/// The links of the dropdown `node` of the page size of the list named `label` (FR-PLT-039;
/// architecture.md Pagination block, Page size), whose parts go together: the button shows the size
/// of the one current link, and its name holds that text and the name of the list.
fn size_menu(node: &Node, label: &str) -> Vec<SizeView> {
    assert_eq!(attr(node, "class").as_deref(), Some("dropup"));
    let children = element_children(node);
    let [button, menu] = &children[..] else {
        panic!("a dropdown is a button and a menu");
    };
    assert_eq!(html::tag(button).as_deref(), Some("button"));
    assert_eq!(attr(button, "data-bs-toggle").as_deref(), Some("dropdown"));
    assert_eq!(attr(button, "aria-expanded").as_deref(), Some("false"));
    assert_eq!(attr(button, "disabled"), None, "FR-PLT-031");
    assert_eq!(
        attr(menu, "class").as_deref(),
        Some("dropdown-menu dropdown-menu-end")
    );
    let links: Vec<SizeView> = element_children(menu)
        .iter()
        .map(|link| {
            let current = attr(link, "aria-current");
            assert_eq!(
                attr(link, "class").as_deref(),
                Some(if current.is_some() {
                    "dropdown-item active"
                } else {
                    "dropdown-item"
                })
            );
            assert!(current.is_none_or(|current| current == "true"));
            assert!(attr(link, "data-page-size").is_some());
            (
                text(link),
                attr(link, "aria-current").is_some(),
                attr(link, "href").expect("an address"),
                attr(link, "hx-get"),
            )
        })
        .collect();
    let current: Vec<&str> = links.iter().filter(|l| l.1).map(|l| l.0.as_str()).collect();
    let [size] = current[..] else {
        panic!("{label}: one current size, not {current:?}");
    };
    let shown = format!("{size} per page");
    assert_eq!(text(button), shown);
    assert_eq!(
        attr(button, "aria-label"),
        Some(format!("{shown}, {label}"))
    );
    links
}

/// The links of the page sizes of each block of `dom`.
fn size_menus(dom: &Dom) -> Vec<Vec<SizeView>> {
    let blocks = blocks(dom);
    let menus = with_class(dom, "dropup");
    assert_eq!(menus.len(), blocks.len(), "one dropdown per block");
    menus
        .iter()
        .zip(&blocks)
        .map(|(menu, block)| size_menu(menu, &block.0))
        .collect()
}

/// The links of a menu that load the page: text, current, address.
fn plain(menu: &[SizeView]) -> Vec<(&str, bool, &str)> {
    menu.iter()
        .map(|(text, current, href, hx_get)| {
            assert_eq!(*hx_get, None, "{href}");
            (text.as_str(), *current, href.as_str())
        })
        .collect()
}

/// FR-PLT-031, FR-PLT-039, FR-PLT-040: the menu offers the four sizes, the one applied current, each
/// linking to the first page with it, 100 written too; another size applied is a fifth, in ascending
/// order; it is there and enabled with no record and with one page.
#[test]
fn fr_plt_039_the_page_size_control() {
    let w = world(Variant::Typical);
    let menu_of = |total, page, limit: u16, given: Option<u16>| {
        let mut list = common::tag_list(common::paged(w.tags.page.items.clone(), total, 1));
        list.page.limit = limit;
        let dom = render(
            "tags",
            &TagsPage {
                caller: &w.caller,
                project: &w.project,
                list: &list,
                at: t::pagination::ListAt {
                    page,
                    order: Some(ListOrder::Desc),
                    limit: given,
                },
            },
        );
        (size_menus(&dom).remove(0), blocks(&dom).remove(0))
    };
    let list = "/projects/demo/tags?order=desc";
    for total in [0, 1, 1_200] {
        let (menu, block) = menu_of(total, 1, 100, None);
        assert_eq!(
            plain(&menu),
            [
                ("50", false, format!("{list}&limit=50").as_str()),
                ("100", true, &format!("{list}&limit=100")),
                ("500", false, &format!("{list}&limit=500")),
                ("1000", false, &format!("{list}&limit=1000")),
            ],
            "{total}"
        );
        // An address without a size gives page links without one.
        assert!(
            block
                .2
                .iter()
                .flat_map(|e| &e.2)
                .all(|href| !href.contains("limit")),
            "{block:?}"
        );
    }
    let (menu, block) = menu_of(1_200, 3, 75, Some(75));
    let shown: Vec<_> = menu.iter().map(|l| (l.0.as_str(), l.1)).collect();
    assert_eq!(
        shown,
        [
            ("50", false),
            ("75", true),
            ("100", false),
            ("500", false),
            ("1000", false)
        ]
    );
    assert_eq!(menu[0].2, format!("{list}&limit=50"), "the first page");
    assert_eq!(block.1, "1200 records, 16 pages");
    assert_eq!(
        block.2[0].2,
        Some(format!("{list}&limit=75&page=2")),
        "the page links keep the size"
    );
    assert_eq!(block.2[1].2, Some(format!("{list}&limit=75")));
}

/// FR-PLT-040, FR-AUD-028: the order control of the audit log keeps the page size of the address, and
/// shows the order applied, also when the address states none; the other links then state none either.
#[test]
fn fr_plt_040_the_order_of_the_audit_log_keeps_the_page_size() {
    let w = world(Variant::Typical);
    for (limit, kept) in [(None, ""), (Some(500), "&limit=500")] {
        for (order, shown, other) in [
            (ListOrder::Desc, "Newest first", "asc"),
            (ListOrder::Asc, "Oldest first", "desc"),
        ] {
            let mut list = w.project_audit.clone();
            list.order = order;
            let dom = audit_dom(
                w,
                &list,
                t::pagination::ListAt {
                    limit,
                    ..t::pagination::ListAt::FIRST
                },
            );
            let (text, _, href) = order_control(&dom);
            assert_eq!(text, shown);
            assert_eq!(
                href,
                Some(format!("/projects/demo/audit?order={other}{kept}"))
            );
            assert_eq!(
                blocks(&dom)[0].2[2].2,
                Some(with_suffix(
                    "/projects/demo/audit",
                    format!("{kept}&page=2").trim_start_matches('&')
                ))
            );
        }
    }
}

/// The tags page of a list of `total` tags at `page`.
fn tags_page(total: u32, page: u32) -> Dom {
    let w = world(Variant::Typical);
    let list = common::tag_list(common::paged(w.tags.page.items.clone(), total, page));
    check(
        &format!("pagination_{total}_records_page_{page}"),
        &TagsPage {
            caller: &w.caller,
            project: &w.project,
            list: &list,
            at: at(&list.page, None),
        },
    )
}

/// FR-PLT-027 to FR-PLT-031 (testing.md Pagination tests, WEBSITE, block): the summary with its
/// singular forms, the current page marked once, the controls disabled at the ends without an
/// address, the ellipsis, for 0, 1, 50, 51 and 1,000 records.
#[test]
fn fr_plt_027_031_the_pagination_block() {
    let entry = |label: &str, class: &str, href: Option<&str>| {
        (
            label.to_owned(),
            format!("page-item{class}"),
            href.map(str::to_owned),
        )
    };
    let (first, second) = (
        Some("/projects/demo/tags"),
        Some("/projects/demo/tags?page=2"),
    );
    let one_page = |records: &str| {
        vec![(
            "Pagination".to_owned(),
            records.to_owned(),
            vec![
                entry("Previous page", " disabled", None),
                entry("Page 1", " active", first),
                entry("Next page", " disabled", None),
            ],
        )]
    };
    assert_eq!(
        blocks(&tags_page(0, 1)),
        [(
            "Pagination".to_owned(),
            "0 records, 0 pages".to_owned(),
            vec![
                entry("Previous page", " disabled", None),
                entry("Next page", " disabled", None),
            ]
        )]
    );
    assert_eq!(blocks(&tags_page(1, 1)), one_page("1 record, 1 page"));
    assert_eq!(blocks(&tags_page(50, 1)), one_page("50 records, 1 page"));
    assert_eq!(
        blocks(&tags_page(51, 2)),
        [(
            "Pagination".to_owned(),
            "51 records, 2 pages".to_owned(),
            vec![
                entry("Previous page", "", first),
                entry("Page 1", "", first),
                entry("Page 2", " active", second),
                entry("Next page", " disabled", None),
            ]
        )]
    );
    let dom = tags_page(1_000, 10);
    let block = &blocks(&dom)[0];
    assert_eq!(block.1, "1000 records, 20 pages");
    let labels: Vec<&str> = block.2.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Previous page",
            "Page 1",
            "…",
            "Page 9",
            "Page 10",
            "Page 11",
            "…",
            "Page 20",
            "Next page"
        ]
    );
    assert_eq!(block.2[0].2.as_deref(), Some("/projects/demo/tags?page=9"));
    assert_eq!(block.2[8].2.as_deref(), Some("/projects/demo/tags?page=11"));
    // A disabled control stays a link for assistive technology, outside the tab sequence.
    let disabled = with_attr(&tags_page(0, 1), "aria-disabled", "true");
    assert_eq!(disabled.len(), 2);
    for link in disabled {
        assert_eq!(attr(&link, "role").as_deref(), Some("link"));
        assert_eq!(attr(&link, "tabindex").as_deref(), Some("-1"));
    }
}

/// The cards whose last part is a pagination block (architecture.md Pagination block, Place).
fn closed_cards(dom: &Dom) -> usize {
    let mut n = 0;
    html::walk(dom.root(), &mut |node| {
        let is_card =
            attr(node, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == "card"));
        let mut children = element_children(node);
        // With the oldest first, the form of a new comment follows the block (FR-VIEW-084).
        children.pop_if(|c| attr(c, "class").as_deref() == Some("wi-activity-new"));
        if is_card
            && children
                .last()
                .is_some_and(|c| !blocks_in(c).is_empty() && html::tag(c).as_deref() == Some("div"))
        {
            n += 1;
        }
    });
    n
}

/// FR-PLT-027, FR-PLT-033: every template that shows a paged list ends it with exactly one
/// block, whatever the fixture, and a board has none; "Load more" is left on the board column
/// only.
#[test]
fn fr_plt_027_every_paged_list_has_one_block() {
    let paged: BTreeSet<&str> = [
        "projects",
        "members",
        "wi_list",
        "wi_activity",
        "comments_drawer",
        "boards",
        "sprints",
        "releases",
        "project_audit",
        "platform_audit",
        "tags",
        "admin_projects",
        "admin_project",
        "admin_users",
        "tokens",
    ]
    .into();
    let mut seen = BTreeSet::new();
    macro_rules! count {
        ($($name:ident, $text:literal => |$w:ident| $build:expr;)+) => {$(
            for variant in Variant::ALL {
                let $w = world(variant);
                let name = stringify!($name);
                let out = render_buffer(&$build).expect("render");
                let dom = html::parse(name, &out);
                let found = blocks(&dom);
                let want = match name {
                    // Without children or activity, a text (FR-VIEW-076, FR-VIEW-088).
                    "wi_detail" => {
                        usize::from($w.children.total > 0) + usize::from($w.activity.page.total > 0)
                    }
                    "wi_activity" if $w.activity.page.total == 0 => 0,
                    // The drawer of a Work Item without comments shows a text (FR-PLT-031).
                    "comments_drawer" if $w.comments.total == 0 => 0,
                    _ => usize::from(paged.contains(name)),
                };
                assert_eq!(found.len(), want, "{name} ({})", variant.name());
                if want > 0 {
                    seen.insert(name);
                }
                assert!(
                    !out.contains("Load more") || matches!(name, "board" | "column_cards"),
                    "{name}: a pager of its own"
                );
                assert_eq!(
                    closed_cards(&dom),
                    want,
                    "{name}: the block ends the card of its list, but for the form of a new comment"
                );
            }
        )+};
    }
    crate::every_template!(count);
    assert_eq!(seen.len(), paged.len() + 1, "{seen:?}");
}

/// An item page at page 2 of 3 of its children and page 3 of 3 of its comments, newest first, with the
/// page size 50 chosen for both.
fn two_lists_dom() -> Dom {
    let w = world(Variant::Typical);
    let children = common::paged(w.children.items.clone(), 120, 2);
    let mut view = w.activity.clone();
    view.page = common::paged(view.page.items, 120, 3);
    render(
        "wi_detail",
        &WorkItemDetailPage {
            caller: &w.caller,
            project: &w.project,
            page: &w.page,
            children: &children,
            children_at: ChildrenAt {
                page: 2,
                limit: Some(50),
            },
            activity: Activity::new(
                &w.project.name,
                w.detail.item.id,
                &view,
                ChildrenAt {
                    page: 2,
                    limit: Some(50),
                },
                ActivityAt {
                    show: ActivityShow::Comments,
                    order: Some(ListOrder::Desc),
                    limit: Some(50),
                    page: 3,
                },
            ),
            choices: None,
        },
    )
}

/// FR-PLT-030, FR-VIEW-083: the two blocks of the item page are named, keep what the other list
/// shows and end at their own section; the links of the activity replace it in place, those of the
/// children load the page.
#[test]
fn fr_plt_030_the_two_blocks_of_the_item_page() {
    let dom = two_lists_dom();
    let item = "/projects/demo/workitems/10";
    let addresses = |block: &BlockView| -> Vec<Option<String>> {
        block.2.iter().map(|e| e.2.clone()).collect()
    };
    let some = |tail: &str| Some(format!("{item}{tail}"));
    let found = blocks(&dom);
    assert_eq!(found[0].0, "Children pagination");
    let kept = "activity=comments&activity_order=desc&activity_limit=50&activity_page=3#children";
    assert_eq!(
        addresses(&found[0]),
        [
            some(&format!("?children_limit=50&{kept}")),
            some(&format!("?children_limit=50&{kept}")),
            some(&format!("?children_limit=50&children_page=2&{kept}")),
            some(&format!("?children_limit=50&children_page=3&{kept}")),
            some(&format!("?children_limit=50&children_page=3&{kept}")),
        ]
    );
    assert_eq!(found[1].0, "Activity pagination");
    let shown = "?children_limit=50&children_page=2&activity=comments&activity_order=desc";
    let first = format!("{shown}&activity_limit=50");
    assert_eq!(
        addresses(&found[1]),
        [
            some(&format!("{first}&activity_page=2#activity")),
            some(&format!("{first}#activity")),
            some(&format!("{first}&activity_page=2#activity")),
            some(&format!("{first}&activity_page=3#activity")),
            None,
        ]
    );
    let page_links: Vec<Node> = with_class(&dom, "page-link")
        .into_iter()
        .filter(|n| attr(n, "href").is_some())
        .collect();
    let activity = by_id(&dom, "activity");
    for link in &page_links {
        let href = attr(link, "href").expect("href");
        if inside(link, &activity) {
            assert_eq!(
                attr(link, "hx-get").as_deref(),
                href.strip_suffix("#activity"),
                "{href}"
            );
            assert_activity_swap(link);
        } else {
            assert_eq!(attr(link, "hx-get"), None, "{href}");
        }
    }
    for id in ["children", "activity"] {
        assert_eq!(with_attr(&dom, "id", id).len(), 1, "#{id}");
    }
}

/// FR-PLT-040, FR-VIEW-083, FR-VIEW-087: on the item page a size opens the first page of its own list and
/// leaves the other as it is, in place for the activity; the links of the activity keep both sizes.
#[test]
fn fr_plt_040_the_two_page_sizes_of_the_item_page() {
    let dom = two_lists_dom();
    let item = "/projects/demo/workitems/10";
    let kept = "activity=comments&activity_order=desc&activity_limit=50&activity_page=3#children";
    let shown = "?children_limit=50&children_page=2&activity=comments&activity_order=desc";
    let sizes = size_menus(&dom);
    let children = plain(&sizes[0]);
    assert_eq!(
        children[1],
        (
            "100",
            false,
            format!("{item}?children_limit=100&{kept}").as_str()
        )
    );
    assert_eq!(sizes[1].len(), 4);
    for (size, current, href, hx_get) in &sizes[1] {
        let want = format!("{item}{shown}&activity_limit={size}");
        assert_eq!(*current, size == "50");
        assert_eq!(*href, format!("{want}#activity"));
        assert_eq!(hx_get.as_deref(), Some(want.as_str()), "in place");
    }
    let menu = &with_class(&dom, "dropup")[1];
    for link in element_children(&element_children(menu)[1]) {
        assert_activity_swap(&link);
    }
    // The choice, the order and the date-times of the activity keep both sizes.
    let activity = by_id(&dom, "activity");
    for link in elements(&dom, "a") {
        let href = attr(&link, "href").unwrap_or_default();
        if inside(&link, &activity) && href.contains('?') && href.starts_with(item) {
            assert!(
                href.contains("?children_limit=50&children_page=2"),
                "{href}"
            );
            assert!(href.contains("activity_limit="), "{href}");
        }
    }
}

/// Asserts that a link takes the activity from the page it links to, whose address is then shown.
fn assert_activity_swap(link: &Node) {
    for (name, want) in [
        ("hx-select", "#activity"),
        ("hx-target", "#activity"),
        ("hx-swap", "outerHTML"),
        ("hx-push-url", "true"),
    ] {
        assert_eq!(attr(link, name).as_deref(), Some(want), "{name}");
    }
}

/// The item pages of the typical Sprint and Release over `items`: path of the page, parameter of
/// the target in the filter, page.
fn planning_pages(
    w: &World,
    project: &ProjectContext,
    items: &PlanningItems,
) -> [(&'static str, &'static str, Dom); 2] {
    let sprint = PlanningTarget::Sprint(w.sprint_view.sprint.id);
    let release = PlanningTarget::Release(w.release_view.release.id);
    [
        (
            "/projects/demo/sprints/3",
            "sprint=3",
            render(
                "sprint_page",
                &SprintPage {
                    caller: &w.caller,
                    project,
                    view: &w.sprint_view,
                    section: common::planning_section(project, sprint, items),
                },
            ),
        ),
        (
            "/projects/demo/releases/1",
            "release=1",
            render(
                "release_page",
                &ReleasePage {
                    caller: &w.caller,
                    project,
                    view: &w.release_view,
                    section: common::planning_section(project, release, items),
                },
            ),
        ),
    ]
}

/// The text of `node` with each run of whitespace as one space.
fn words(node: &markup5ever_rcdom::Handle) -> String {
    text(node).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// FR-SPR-030 to FR-SPR-032, FR-REL-027: the three groups in order, each with its name, its
/// condition, its count and its Work Items, or "No Work Items".
#[test]
fn fr_spr_030_032_fr_rel_027_the_groups_of_an_item_page() {
    for (variant, want) in [
        (
            Variant::Typical,
            [
                (
                    "Unstarted open and unassigned 1",
                    vec!["task #4 Write the login page No assignee"],
                ),
                (
                    "Ongoing open and assigned 1",
                    vec!["defect #5 Logout keeps the session Ana Silva"],
                ),
                (
                    "Completed closed 2",
                    vec![
                        "task #6 Register the client No assignee",
                        "spike #7 Compare the libraries Ana Silva",
                    ],
                ),
            ],
        ),
        (
            Variant::Empty,
            [
                ("Unstarted open and unassigned 0", Vec::new()),
                ("Ongoing open and assigned 0", Vec::new()),
                ("Completed closed 0", Vec::new()),
            ],
        ),
    ] {
        let w = world(Variant::Typical);
        for (page, _, dom) in planning_pages(w, &w.project, &world(variant).planning_items) {
            for (id, (header, items)) in ["unstarted", "ongoing", "completed"].iter().zip(&want) {
                let section = by_id(&dom, id);
                let parts = element_children(&section);
                assert_eq!(parts.len(), 2, "{page} #{id}: header, list");
                assert_eq!(words(&parts[0]), *header, "{page}");
                if items.is_empty() {
                    assert_eq!(words(&parts[1]), "No Work Items", "{page} #{id}");
                } else {
                    let shown: Vec<String> =
                        element_children(&parts[1]).iter().map(words).collect();
                    assert_eq!(shown, *items, "{page} #{id}");
                }
            }
        }
    }
    let w = world(Variant::Typical);
    for (page, _, dom) in planning_pages(w, &w.project, &w.planning_items) {
        for id in 4..=7 {
            let href = format!("/projects/demo/workitems/{id}");
            assert_eq!(with_attr(&dom, "href", &href).len(), 1, "{page}: {href}");
        }
    }
}

/// FR-SPR-034, FR-SPR-035, FR-REL-028: `<closed>/<total>`, the percentage rounded down with its
/// bar, neither without a Work Item, and the two links to the filtered Work Item list with their
/// counts.
#[test]
fn fr_spr_034_035_fr_rel_028_the_progress_and_the_links() {
    let w = world(Variant::Typical);
    for (totals, progress, percent) in [
        ([1, 0, 2], "2/3", Some("66")),
        ([0, 1, 199], "199/200", Some("99")),
        ([0, 0, 200], "200/200", Some("100")),
        ([1, 0, 0], "0/1", Some("0")),
        ([0, 0, 0], "0/0", None),
    ] {
        let total: u32 = totals.iter().sum();
        let [unstarted, ongoing, completed] = totals.map(|n| common::planning_tasks(1, n));
        let items = PlanningItems {
            unstarted,
            ongoing,
            completed,
            open: totals[0] + totals[1],
            progress: (total > 0).then(|| common::progress(totals[2], total)),
        };
        for (page, target, dom) in planning_pages(w, &w.project, &items) {
            let card = by_id(&dom, "progress");
            let open = totals[0] + totals[1];
            let label = percent.map_or(String::new(), |n| format!(" {n}%"));
            let hidden = percent.map_or(String::new(), |n| format!(" {n}% Complete"));
            assert_eq!(
                words(&card),
                format!(
                    "Progress {progress}{label} Open Work Items {open} Closed Work Items {}{hidden}",
                    totals[2]
                ),
                "{page}"
            );
            let bars = with_class(&dom, "progress-bar");
            assert_eq!(bars.len(), usize::from(percent.is_some()), "{page}");
            if let (Some(bar), Some(n)) = (bars.first(), percent) {
                assert_eq!(attr(bar, "style"), Some(format!("width:{n}%")), "{page}");
                assert_eq!(attr(bar, "role").as_deref(), Some("progressbar"));
                assert_eq!(attr(bar, "aria-valuenow").as_deref(), Some(n));
            }
            for state in ["open", "closed"] {
                let href = format!("/projects/demo/workitems?{target}&state={state}");
                assert_eq!(with_attr(&dom, "href", &href).len(), 1, "{page}: {href}");
            }
        }
    }
}

/// FR-SPR-033, FR-REL-027: a group above every page size and limit is shown whole, in order,
/// with its count and no pagination block.
#[test]
fn fr_spr_033_fr_rel_027_a_group_is_shown_whole() {
    let w = world(Variant::Typical);
    let items = PlanningItems {
        unstarted: common::planning_tasks(1_000, 201),
        ..PlanningItems::default()
    };
    for (page, _, dom) in planning_pages(w, &w.project, &items) {
        let parts = element_children(&by_id(&dom, "unstarted"));
        assert_eq!(
            words(&parts[0]),
            "Unstarted open and unassigned 201",
            "{page}"
        );
        let shown: Vec<String> = element_children(&parts[1]).iter().map(words).collect();
        let want: Vec<String> = (1_000..1_201)
            .map(|id| format!("task #{id} Task {id} No assignee"))
            .collect();
        assert_eq!(shown, want, "{page}");
        assert!(blocks(&dom).is_empty(), "{page}: no pagination block");
    }
}

/// FR-SPR-036, FR-REL-029: the progress and the groups are the same for a reader and for a
/// writer, and hold no control.
#[test]
fn fr_spr_036_fr_rel_029_the_groups_are_read_only() {
    let w = world(Variant::Typical);
    let render_as = |can_write: bool| {
        let mut project = w.project.clone();
        project.can_write = can_write;
        planning_pages(w, &project, &w.planning_items)
    };
    for ((page, _, reader), (_, _, writer)) in render_as(false).iter().zip(&render_as(true)) {
        for id in ["progress", "unstarted", "ongoing", "completed"] {
            let (read, written) = (by_id(reader, id), by_id(writer, id));
            assert_eq!(words(&read), words(&written), "{page} #{id}");
            html::walk(&written, &mut |n| {
                assert!(
                    CONTROL_ATTRS.iter().all(|a| attr(n, a).is_none())
                        && !matches!(html::tag(n).as_deref(), Some("button" | "form")),
                    "{page} #{id}: a control"
                );
            });
        }
    }
}

/// web-api.md List pages, Drawer: in the board drawer the page links swap the section and keep,
/// as `href`, the item page for a new tab; every comment control carries `drawer=1`.
#[test]
fn the_drawer_block_swaps_the_comments_section() {
    let w = world(Variant::Typical);
    let comments = common::paged(w.comments.items.clone(), 120, 2);
    let item = "/projects/demo/workitems/10";
    let dom = render(
        "comments_drawer",
        &Comments {
            project: &w.project,
            wiid: w.detail.item.id,
            page: &comments,
            number: 2,
            limit: None,
        },
    );
    assert_eq!(
        blocks(&dom)[0].2[..3]
            .iter()
            .map(|e| e.2.clone().expect("an address"))
            .collect::<Vec<_>>(),
        [
            format!("{item}?activity=comments#activity"),
            format!("{item}?activity=comments#activity"),
            format!("{item}?activity=comments&activity_page=2#activity"),
        ]
    );
    let mut swaps = Vec::new();
    html::walk(dom.root(), &mut |n| {
        if attr(n, "class").as_deref() == Some("page-link") {
            swaps.push((
                attr(n, "hx-get").expect("hx-get"),
                attr(n, "hx-target").expect("hx-target"),
                attr(n, "hx-swap").expect("hx-swap"),
            ));
        }
    });
    let swap = |tail: &str| {
        (
            format!("{item}/comments{tail}"),
            "#comments".to_owned(),
            "outerHTML".to_owned(),
        )
    };
    assert_eq!(
        swaps,
        [
            swap(""),
            swap(""),
            swap("?page=2"),
            swap("?page=3"),
            swap("?page=3")
        ]
    );
    let urls = controls(&dom);
    for url in [
        "hx-get /projects/demo/workitems/10/comments/new?drawer=1",
        "hx-get /projects/demo/comments/1/edit?page=2&drawer=1",
        "hx-delete /projects/demo/comments/1?page=2&drawer=1",
    ] {
        assert!(urls.contains(url), "{url}: {urls:?}");
    }
    for (size, _, href, hx_get) in &size_menus(&dom)[0] {
        assert_eq!(*hx_get, Some(format!("{item}/comments?limit={size}")));
        assert_eq!(
            *href,
            format!("{item}?activity=comments&activity_limit={size}#activity")
        );
    }
}

/// FR-PLT-040: a size chosen in the drawer is kept by every link and write of its section.
#[test]
fn fr_plt_040_the_drawer_keeps_the_page_size_of_the_comments() {
    let w = world(Variant::Typical);
    let comments = common::paged(w.comments.items.clone(), 120, 2);
    let item = "/projects/demo/workitems/10";
    let dom = render(
        "comments_drawer",
        &Comments {
            project: &w.project,
            wiid: w.detail.item.id,
            page: &comments,
            number: 2,
            limit: Some(50),
        },
    );
    let urls = controls(&dom);
    for url in [
        "hx-get /projects/demo/workitems/10/comments?limit=50&page=3",
        "hx-get /projects/demo/workitems/10/comments?limit=1000",
        "hx-get /projects/demo/workitems/10/comments/new?limit=50&drawer=1",
        "hx-get /projects/demo/comments/1/edit?limit=50&page=2&drawer=1",
        "hx-delete /projects/demo/comments/1?limit=50&page=2&drawer=1",
    ] {
        assert!(urls.contains(url), "{url}: {urls:?}");
    }
    assert_eq!(
        attr(&by_id(&dom, "comments"), "data-limit").as_deref(),
        Some("50"),
        "for the drafts"
    );
    let form = render(
        "comment_form",
        &t::comments::CommentForm {
            project: &w.project,
            wiid: w.detail.item.id,
            drawer: true,
            limit: Some(50),
            csrf_token: CSRF,
        },
    );
    assert_eq!(
        attr(&elements(&form, "form")[0], "hx-post"),
        Some(format!("{item}/comments?limit=50"))
    );
}

/// FR-PLT-030, FR-KBN-061 (web-api.md List pages): the links of the Work Item list keep the
/// canonical filter, then the order; those of the board list always carry `all=1`.
#[test]
fn fr_plt_030_page_links_keep_the_parameters_of_the_list() {
    let w = world(Variant::Typical);
    let mut rows = w.wi_rows.clone();
    rows.page = common::paged(rows.page.items, 120, 2);
    let desc = Some(t::pagination::ListOrder::Desc);
    let dom = render(
        "wi_list",
        &WorkItemList {
            caller: &w.caller,
            project: &w.project,
            rows: &rows,
            at: at(&rows.page, desc),
        },
    );
    let query = planner_web::filter::canonical_query(&w.wi_filter);
    assert!(!query.is_empty(), "the fixture is filtered");
    let entries = &blocks(&dom)[0].2;
    let list = "/projects/demo/workitems";
    assert_eq!(
        entries[0].2,
        Some(format!("{list}?{query}&order=desc")),
        "page 1 carries no page"
    );
    assert_eq!(
        entries[4].2,
        Some(format!("{list}?{query}&order=desc&page=3"))
    );
    let boards = common::board_list(common::paged(w.boards.page.items.clone(), 51, 1));
    let dom = render(
        "boards",
        &BoardsPage {
            caller: &w.caller,
            project: &w.project,
            list: &boards,
            at: at(&boards.page, None),
        },
    );
    let entries = &blocks(&dom)[0].2;
    assert_eq!(entries[1].2.as_deref(), Some("/projects/demo/boards?all=1"));
    assert_eq!(
        entries[2].2.as_deref(),
        Some("/projects/demo/boards?all=1&page=2")
    );
}

// ---------------------------------------------------------------------------------------------
// The checks themselves
// ---------------------------------------------------------------------------------------------

/// A Cancel action that sends nothing (FR-PLT-013), for the samples the checks accept.
const CANCEL: &str = r#"<button type="button">Cancel</button>"#;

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
    assert!(!rejected(&format!(
        r#"<form hx-delete="/x"><button>Remove</button>{CANCEL}</form>"#
    )));
    for method in ["hx-put", "hx-patch"] {
        assert!(rejected(&format!(
            r#"<form {method}="/x"><button>Go</button></form>"#
        )));
        assert!(!rejected(&format!(
            r#"<form {method}="/x"><input type="hidden" name="csrf_token" value="{CSRF}"><button>Go</button>{CANCEL}</form>"#
        )));
    }
    assert!(rejected(
        r#"<form method="post" action="/x"><input type="hidden" name="csrf_token" value="other"></form>"#
    ));
    assert!(!rejected(
        r#"<form method="get" action="/x"><select name="sprint"></select><button>Filter</button><button type="reset">Cancel</button></form>"#
    ));
    // FR-PLT-011 to FR-PLT-013: a confirm control and a Cancel action that sends nothing.
    let get = |body: &str| format!(r#"<form method="get" action="/x">{body}</form>"#);
    assert!(found(&get(CANCEL))[0].contains("no confirm control"));
    assert!(found(&get("<button>Go</button>"))[0].contains("no Cancel action"));
    assert!(
        found(&get(
            r#"<button>Go</button><button type="button" hx-post="/x">Cancel</button>"#
        ))[0]
            .contains("would send a request")
    );
    assert!(
        found(&get("<button>Go</button><button>Cancel</button>"))[0]
            .contains("would send a request")
    );
    // FR-PLT-022: the consent page's Cancel refuses the request, a submit with decision=deny.
    assert!(!rejected(&get(
        r#"<button name="decision" value="approve">Authorise</button><button name="decision" value="deny">Cancel</button>"#
    )));
    // Controls bound by `form`, and the dismissing Cancel of a confirm dialog (FR-PLT-018).
    assert!(!rejected(
        r#"<form method="get" id="f"></form><button form="f">Go</button><button type="button" form="f">Cancel</button>"#
    ));
    assert!(!rejected(
        r#"<div class="modal"><form method="get" id="f"></form><button type="button" data-bs-dismiss="modal">Cancel</button><button form="f">Go</button></div>"#
    ));
    assert!(rejected(
        r#"<div class="modal"><form method="get" id="f"></form><button type="button">Cancel</button><button form="f">Go</button></div>"#
    ));
    // The question about unsaved text of the drawer (FR-KBN-078) is dismissed by `Keep editing`.
    let discard = |label: &str| {
        format!(
            r#"<div class="modal" data-panel-discard><button type="button" data-bs-dismiss="modal">{label}</button></div>"#
        )
    };
    assert!(!rejected(&discard("Keep editing")));
    assert!(rejected(&discard("No")));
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
    assert!(!rejected(
        r#"<span style="background-image: url(/users/3/photo?v=9f86d081884c7d65)"></span>"#
    ));
    for version in ["", "x-1", "ab)c", "ab&w=1"] {
        assert!(rejected(&format!(
            r#"<span style="background-image: url(/users/3/photo?v={version})"></span>"#
        )));
    }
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
            "tag_dialog",
            &TagDialog {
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
// The blocks of the Overview page (FR-VIEW-106 to FR-VIEW-121; architecture.md, Overview page)
// ---------------------------------------------------------------------------------------------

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

/// True when `node` has the class `class`.
fn has_class(node: &Node, class: &str) -> bool {
    attr(node, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == class))
}

/// The elements under `node`, itself included, that `wanted` accepts, in document order.
fn all_in(node: &Node, wanted: impl Fn(&Node) -> bool) -> Vec<Node> {
    let mut out = Vec::new();
    html::walk(node, &mut |n| {
        if html::tag(n).is_some() && wanted(n) {
            out.push(n.clone());
        }
    });
    out
}

/// The addresses of the links to the Work Item list under `node`.
fn list_links(node: &Node) -> Vec<String> {
    all_in(node, |n| html::tag(n).as_deref() == Some("a"))
        .iter()
        .filter_map(|a| attr(a, "href"))
        .filter(|href| href.contains("/workitems?"))
        .collect()
}

/// The Overview page of the typical world with `overview`, seen as `project`, against its snapshot.
fn overview_page(name: &str, project: &ProjectContext, overview: &ProjectOverview) -> Dom {
    let w = world(Variant::Typical);
    check(
        name,
        &ProjectPage {
            caller: &w.caller,
            project,
            settings: &w.settings,
            overview,
        },
    )
}

/// A block of a page, with the page: a document that is dropped takes the children of its nodes with it.
struct Block {
    node: Node,
    _page: Dom,
}

impl std::ops::Deref for Block {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.node
    }
}

/// The block `id` of `page`.
fn block_of(page: Dom, id: &str) -> Block {
    Block {
        node: by_id(&page, id),
        _page: page,
    }
}

/// The `h2` headings of the content, in document order.
fn block_titles(dom: &Dom) -> Vec<String> {
    let page = with_class(dom, "planner-overview");
    assert_eq!(page.len(), 1);
    all_in(&page[0], |n| html::tag(n).as_deref() == Some("h2"))
        .iter()
        .map(words)
        .collect()
}

/// Each column of the page as its class and the titles of its blocks.
fn columns(dom: &Dom) -> Vec<(String, Vec<String>)> {
    element_children(&with_class(dom, "planner-overview")[0])
        .iter()
        .map(|column| {
            let titles = all_in(column, |n| html::tag(n).as_deref() == Some("h2"));
            (
                attr(column, "class").unwrap_or_default(),
                titles.iter().map(words).collect(),
            )
        })
        .collect()
}

/// The address of the list under the canonical form of `tokens`.
fn list_address(tokens: Vec<planner_business_contracts::dto::AppliedToken>) -> String {
    let filter = AppliedFilter {
        tokens,
        ..AppliedFilter::default()
    };
    format!(
        "/projects/demo/workitems?{}",
        planner_web::filter::canonical_query(&filter)
    )
}

/// The token `field=value` of a special value.
fn special(
    field: FilterField,
    value: SpecialValue,
) -> planner_business_contracts::dto::AppliedToken {
    common::token(field, FilterOp::Is, vec![FilterValue::Special(value)])
}

fn open_state() -> planner_business_contracts::dto::AppliedToken {
    common::token(
        FilterField::State,
        FilterOp::Is,
        vec![FilterValue::State(WorkItemState::Open)],
    )
}

/// FR-VIEW-106: the document order is the reading order, and the columns of a wide screen never
/// leave one empty, with My work or without it.
#[test]
fn the_overview_blocks_are_in_order_in_two_columns() {
    let w = world(Variant::Typical);
    let dom = overview_page("overview_with_my_work", &w.project, &w.overview);
    let titles = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        columns(&dom),
        [
            ("col-12".to_owned(), titles(&["Totals"])),
            ("col-lg-8".to_owned(), titles(&["My work"])),
            (
                "col-lg-4".to_owned(),
                titles(&["Current Sprint", "Open Issues", "Description"])
            ),
        ]
    );
    // The headings of the rows and of the Sprint are one level below those of the blocks.
    assert_eq!(elements(&dom, "h1").len(), 1);
    assert!(elements(&dom, "h4").is_empty());

    let without = ProjectOverview {
        my_work: None,
        ..w.overview.clone()
    };
    let dom = overview_page("overview_without_my_work", &w.project, &without);
    assert_eq!(
        columns(&dom),
        [
            ("col-12".to_owned(), titles(&["Totals"])),
            (
                "col-lg-8".to_owned(),
                titles(&["Current Sprint", "Open Issues"])
            ),
            ("col-lg-4".to_owned(), titles(&["Description"])),
        ]
    );
    assert_eq!(block_titles(&dom).len(), 4, "no title of My work");
    assert!(!block_titles(&dom).contains(&"My work".to_owned()));
}

/// The page takes the whole of `main` (U, 2026-12-29): it has no page header, its heading is there for
/// assistive technology, and its body has the full width and is what the stylesheet stretches to the
/// bottom.
#[test]
fn the_overview_takes_the_whole_content_area() {
    let w = world(Variant::Typical);
    for my_work in [w.overview.my_work.clone(), None] {
        let dom = render(
            "overview",
            &ProjectPage {
                caller: &w.caller,
                project: &w.project,
                settings: &w.settings,
                overview: &ProjectOverview {
                    my_work,
                    ..w.overview.clone()
                },
            },
        );
        let main = by_id(&dom, "content");
        assert!(all_in(&main, |n| has_class(n, "container-xl")).is_empty());
        let containers = with_class(&dom, "container-fluid");
        assert_eq!(containers.len(), 1);
        assert!(inside(&containers[0], &with_class(&dom, "page-body")[0]));
        assert!(has_class(&containers[0], "planner-fill"));
        assert!(inside(
            &with_class(&dom, "planner-overview")[0],
            &containers[0]
        ));
        assert!(with_class(&dom, "page-header").is_empty());
        assert_eq!(element_children(&main).len(), 1, "only the page body");
        let headings = elements(&dom, "h1");
        assert_eq!(headings.len(), 1);
        assert_eq!(text(&headings[0]), w.project.name.as_str());
        assert_eq!(
            attr(&headings[0], "class").as_deref(),
            Some("visually-hidden")
        );
        assert!(inside(&headings[0], &containers[0]));
    }
    let css = include_str!("../assets/css/planner.css");
    assert!(css.contains("@media screen and (min-width: 992px) {\n  .planner-fill {"));
}

/// The card of the totals whose label is `label`, in a page of the typical world with `totals`.
fn total_card(totals: &WorkItemTotals, label: &str) -> Block {
    let w = world(Variant::Typical);
    let overview = ProjectOverview {
        totals: totals.clone(),
        ..w.overview.clone()
    };
    let page = render(
        label,
        &ProjectPage {
            caller: &w.caller,
            project: &w.project,
            settings: &w.settings,
            overview: &overview,
        },
    );
    let cards = all_in(&by_id(&page, "totals"), |n| has_class(n, "card-body"));
    assert_eq!(cards.len(), 4);
    let node = cards
        .into_iter()
        .find(|card| words(&child_named(card, "h3")) == label)
        .expect("the card");
    Block { node, _page: page }
}

/// FR-VIEW-116 to FR-VIEW-121: the four cards in order, each number with its line, and a label opens
/// the list with exactly the Work Items counted.
#[test]
fn the_totals_show_the_numbers_of_the_output() {
    let totals = common::typical_totals();
    let kinds = common::token(
        FilterField::Kind,
        FilterOp::IsOneOf,
        totals
            .backlog_kinds
            .iter()
            .map(|kind| FilterValue::Kind(*kind))
            .collect(),
    );
    let closed = common::token(
        FilterField::State,
        FilterOp::Is,
        vec![FilterValue::State(WorkItemState::Closed)],
    );
    for (label, said, link) in [
        (
            "Open tasks",
            "Open tasks 16 Work Items: 6 ongoing, 2 blocked",
            Some(vec![open_state()]),
        ),
        (
            "Completed",
            "Completed 8 8 of 24 Work Items33%33% Complete",
            Some(vec![closed]),
        ),
        (
            "Backlog",
            "Backlog 3 Work Items in no Sprint",
            Some(vec![
                special(FilterField::Sprint, SpecialValue::None),
                kinds,
                open_state(),
            ]),
        ),
        (
            "Average velocity",
            "Average velocity1.4 Work Items per day, last 3 closed Sprints",
            None,
        ),
    ] {
        let card = total_card(&totals, label);
        assert_eq!(words(&card), said, "{label}");
        let link: Vec<String> = link.map(list_address).into_iter().collect();
        assert_eq!(list_links(&card), link, "{label}");
    }
    let one = WorkItemTotals {
        velocity: Some(Velocity {
            tenths: 5,
            sprints: 1,
        }),
        ..totals
    };
    assert_eq!(
        words(&total_card(&one, "Average velocity")),
        "Average velocity0.5 Work Items per day, last 1 closed Sprint"
    );
    // The labels are in the order of the cards, below the only `h2` of the block.
    let w = world(Variant::Typical);
    let page = overview_page("overview_totals", &w.project, &w.overview);
    let labels: Vec<String> = all_in(&by_id(&page, "totals"), |n| {
        html::tag(n).as_deref() == Some("h3")
    })
    .iter()
    .map(words)
    .collect();
    assert_eq!(
        labels,
        ["Open tasks", "Completed", "Backlog", "Average velocity"]
    );
}

/// FR-VIEW-117 to FR-VIEW-121: without a Work Item, the numbers are 0, with no percentage, bar or
/// donut, and the velocity without a closed Sprint is a mark that is read out in words.
#[test]
fn the_totals_of_a_project_without_work() {
    let totals = common::no_totals();
    for (label, said) in [
        (
            "Open tasks",
            "Open tasks 0 Work Items: 0 ongoing, 0 blocked",
        ),
        ("Completed", "Completed 0 0 of 0 Work Items"),
        ("Backlog", "Backlog 0 Work Items in no Sprint"),
        (
            "Average velocity",
            "Average velocity–no value No closed Sprint yet",
        ),
    ] {
        let card = total_card(&totals, label);
        assert_eq!(words(&card), said, "{label}");
        let drawn = all_in(&card, |n| {
            html::tag(n).as_deref() == Some("svg") || has_class(n, "progress")
        });
        assert!(drawn.is_empty(), "{label}");
    }
}

/// FR-VIEW-121: a slice for each kind, with the start and the length of the output, the
/// class of the kind, which has one colour in the stylesheet, and a tooltip of its own that says its
/// kind and its count. The accessible name says all of them, and no slice is a tab stop.
#[test]
fn a_donut_has_one_slice_for_each_kind() {
    let totals = WorkItemTotals {
        completed: common::kind_counts(&[(WorkItemKind::Task, 209), (WorkItemKind::Spike, 1)]),
        ..common::maximal_totals()
    };
    let css = include_str!("../assets/css/planner.css");
    for (label, counts) in [
        ("Open tasks", &totals.open),
        ("Completed", &totals.completed),
        ("Backlog", &totals.backlog),
    ] {
        let card = total_card(&totals, label);
        let donut = all_in(&card, |n| html::tag(n).as_deref() == Some("svg"));
        assert_eq!(donut.len(), 1, "{label}");
        assert_eq!(attr(&donut[0], "role").as_deref(), Some("img"));
        assert_eq!(attr(&donut[0], "style"), None);
        let slices = all_in(&donut[0], |n| html::tag(n).as_deref() == Some("circle"));
        assert_eq!(slices.len(), counts.kinds.len(), "{label}");
        let said: Vec<String> = (counts.kinds.iter())
            .map(|k| format!("{} {}", k.kind.as_str(), k.count))
            .collect();
        assert_eq!(
            attr(&donut[0], "aria-label"),
            Some(format!("{label} by kind: {}", said.join(", ")))
        );
        let native = all_in(&donut[0], |n| {
            html::tag(n).as_deref() == Some("title") || attr(n, "title").is_some()
        });
        assert!(native.is_empty(), "a second tooltip, of the browser");
        assert!(all_in(&donut[0], |n| attr(n, "tabindex").is_some()).is_empty());
        let parted = all_in(&donut[0], |n| html::tag(n).as_deref() == Some("path"));
        assert_eq!(parted.len(), slices.len(), "a line where each slice starts");
        for (line, k) in parted.iter().zip(&counts.kinds) {
            let turn = t::overview::turn(&k.start);
            assert_eq!(
                attr(line, "transform"),
                Some(format!("rotate({turn} 32 32)"))
            );
        }
        for (slice, k) in slices.iter().zip(&counts.kinds) {
            let kind = k.kind.as_str();
            assert_eq!(attr(slice, "class"), Some(format!("is-{kind}")));
            assert_eq!(
                attr(slice, "stroke-dasharray"),
                Some(format!("{} 1000", k.length))
            );
            assert_eq!(attr(slice, "pathLength").as_deref(), Some("1000"));
            assert_eq!(
                attr(slice, "stroke-dashoffset"),
                Some(format!("-{}", k.start))
            );
            for (name, value) in [
                ("data-bs-toggle", "tooltip"),
                ("data-bs-title", &format!("{kind}: {}", k.count)),
                ("data-bs-delay", "0"),
                ("data-bs-animation", "false"),
                ("data-bs-custom-class", "planner-donut-tip"),
            ] {
                assert_eq!(attr(slice, name).as_deref(), Some(value), "{name}");
            }
            assert!(css.contains(&format!(".planner-donut .is-{kind} {{")));
        }
    }
}

/// FR-VIEW-109: the totals of the header are of all the work, the states are in words, and a row
/// shows neither its state nor its assignee, nor its tags, which the Work Item list shows.
#[test]
fn my_work_shows_its_totals_and_its_rows() {
    let w = world(Variant::Typical);
    let shown = |work: MyWork| {
        let overview = ProjectOverview {
            my_work: Some(work),
            ..w.overview.clone()
        };
        let dom = render(
            "my_work",
            &ProjectPage {
                caller: &w.caller,
                project: &w.project,
                settings: &w.settings,
                overview: &overview,
            },
        );
        block_of(dom, "my-work")
    };
    let mut rows = w.overview.my_work.clone().expect("My work").rows;
    rows[0].open_blockers = 2;
    rows[0].overdue = true;
    rows[1].open_blockers = 1;
    let block = shown(MyWork {
        rows: rows.clone(),
        total: 12,
        overdue: 4,
        unassigned: None,
    });
    let badges: Vec<String> = all_in(&block, |n| has_class(n, "badge"))
        .iter()
        .map(words)
        .collect();
    assert_eq!(badges[..2], ["12 open", "4 overdue"]);
    let bodies: Vec<String> = all_in(&block, |n| has_class(n, "wi-row-body"))
        .iter()
        .map(words)
        .collect();
    assert_eq!(bodies.len(), rows.len());
    assert!(bodies[0].contains(" overdue"), "{}", bodies[0]);
    assert!(
        bodies[0].ends_with("Blocked by 2 open Issues"),
        "{}",
        bodies[0]
    );
    assert!(
        bodies[1].ends_with("Blocked by 1 open Issue"),
        "{}",
        bodies[1]
    );
    assert!(!bodies.iter().any(|b| b.contains("ssignee")), "{bodies:?}");
    // The rows are a list, and none of them opens the drawer.
    let items = all_in(&block, |n| has_class(n, "wi-row"));
    assert!(items.iter().all(|li| attr(li, "data-wiid").is_none()));
    // No tag of a tagged Work Item, and no link to the list but the one to all of the work.
    let tag_nodes = |n: &Node| {
        has_class(n, "wi-row-tags")
            || has_class(n, "planner-tag")
            || attr(n, "data-card-tag").is_some()
    };
    assert_eq!(rows[0].tags.len(), 2);
    assert!(all_in(&block, tag_nodes).is_empty());
    for tag in &rows[0].tags {
        assert!(!bodies[0].contains(tag.name.as_str()), "{}", bodies[0]);
    }
    assert_eq!(
        list_links(&block),
        [list_address(vec![
            special(FilterField::Assignee, SpecialValue::Me),
            open_state()
        ])]
    );
    let listed = row_dom(&rows[0], false);
    assert_eq!(with_class(&listed, "wi-row-tags").len(), 1);
    assert_eq!(
        with_any_attr(&listed, "data-card-tag").len(),
        rows[0].tags.len()
    );

    // No overdue one: no such count.
    let block = shown(MyWork {
        overdue: 0,
        ..common::my_work(vec![common::row(common::Wi::minimal(1, "One").build())])
    });
    assert_eq!(
        all_in(&block, |n| has_class(n, "badge"))
            .iter()
            .map(words)
            .collect::<Vec<_>>(),
        ["1 open"]
    );
}

/// FR-VIEW-110: without work, the message and the one link that the business layer names, and no
/// link to all of the work.
#[test]
fn an_empty_my_work_offers_what_has_no_assignee() {
    let w = world(Variant::Typical);
    let none = special(FilterField::Assignee, SpecialValue::None);
    for (name, unassigned, links) in [
        (
            "overview_my_work_empty_sprint",
            Some(UnassignedWork::CurrentSprint),
            vec![list_address(vec![
                none.clone(),
                special(FilterField::Sprint, SpecialValue::Current),
                open_state(),
            ])],
        ),
        (
            "overview_my_work_empty_project",
            Some(UnassignedWork::Project),
            vec![list_address(vec![none, open_state()])],
        ),
        ("overview_my_work_empty", None, Vec::new()),
    ] {
        let overview = ProjectOverview {
            my_work: Some(MyWork {
                unassigned,
                ..MyWork::default()
            }),
            ..w.overview.clone()
        };
        let block = block_of(overview_page(name, &w.project, &overview), "my-work");
        assert!(words(&block).contains("No open Work Items assigned to you"));
        assert_eq!(list_links(&block), links, "{name}");
    }
}

/// FR-VIEW-111 to FR-VIEW-113: each case of the block.
#[test]
fn the_current_sprint_block_has_one_form_for_each_case() {
    let w = world(Variant::Typical);
    let OverviewSprint::Active(active) = &w.overview.sprint else {
        panic!("the typical world has an active Sprint");
    };
    let block = |name: &str, sprint: OverviewSprint| {
        let overview = ProjectOverview {
            sprint,
            ..w.overview.clone()
        };
        block_of(overview_page(name, &w.project, &overview), "current-sprint")
    };
    let unassigned = list_address(vec![
        special(FilterField::Assignee, SpecialValue::None),
        special(FilterField::Sprint, SpecialValue::Current),
        open_state(),
    ]);
    // The words of the time left, singular and plural.
    for (name, time, said) in [
        ("overview_sprint_left_1", SprintTime::Left(1), "1 day left"),
        ("overview_sprint_left_2", SprintTime::Left(2), "2 days left"),
        ("overview_sprint_today", SprintTime::EndsToday, "ends today"),
        (
            "overview_sprint_ended_1",
            SprintTime::EndedAgo(1),
            "ended 1 day ago",
        ),
        (
            "overview_sprint_ended_2",
            SprintTime::EndedAgo(2),
            "ended 2 days ago",
        ),
    ] {
        let mut sprint = active.clone();
        sprint.time = time;
        let block = block(name, OverviewSprint::Active(sprint));
        let shown = words(&block);
        let time = all_in(&block, |n| words(n) == said);
        assert_eq!(time.len(), 1, "{name}: {shown}");
        assert!(shown.contains("2/5 closed40%"), "{name}: {shown}");
        assert!(
            shown.ends_with("Unstarted1 Ongoing2 Completed2"),
            "{name}: {shown}"
        );
        assert_eq!(list_links(&block), [unassigned.as_str()], "{name}");
    }
    // A Sprint without Work Items and without a goal: 0/0, no percentage, no bar, no link.
    let mut bare = active.clone();
    bare.sprint = common::sprint(
        2,
        "Sprint 2",
        None,
        common::date(2026, 11, 30),
        common::date(2026, 12, 13),
        planner_domain::enums::SprintState::Active,
    );
    bare.progress = None;
    (bare.unstarted, bare.ongoing, bare.completed) = (0, 0, 0);
    let node = block("overview_sprint_without_work", OverviewSprint::Active(bare));
    let shown = words(&node);
    assert!(
        shown.contains("0/0 closed") && !shown.contains('%'),
        "{shown}"
    );
    assert!(
        all_in(&node, |n| has_class(n, "progress-bar")
            || has_class(n, "planner-long"))
        .is_empty()
    );
    assert_eq!(list_links(&node), Vec::<String>::new());
    // No active Sprint: the next one, or the list.
    let next = common::sprint(
        3,
        "Sprint 3",
        None,
        common::date(2026, 12, 14),
        common::date(2026, 12, 27),
        planner_domain::enums::SprintState::Planned,
    );
    for (name, sprint, said, href) in [
        (
            "overview_sprint_next",
            OverviewSprint::Next(next),
            "Current Sprint No active Sprint Next: Sprint 3 2026-12-14 to 2026-12-27",
            "/projects/demo/sprints/3",
        ),
        (
            "overview_sprint_none",
            OverviewSprint::None,
            "Current Sprint No active Sprint View the Sprints",
            "/projects/demo/sprints",
        ),
    ] {
        let node = block(name, sprint);
        assert_eq!(words(&node), said, "{name}");
        let links = all_in(&node, |n| html::tag(n).as_deref() == Some("a"));
        assert_eq!(links.len(), 1, "{name}");
        assert_eq!(attr(&links[0], "href").as_deref(), Some(href), "{name}");
    }
}

/// FR-VIEW-114: the total is of all of them, the assignee only of those with one, and the link to
/// all of them only with at least one.
#[test]
fn the_open_issues_block_lists_the_first_ones() {
    let w = world(Variant::Typical);
    let page = |name: &str, issues: OpenIssues| {
        let overview = ProjectOverview {
            issues,
            ..w.overview.clone()
        };
        block_of(overview_page(name, &w.project, &overview), "open-issues")
    };
    let block = page(
        "overview_issues_more",
        OpenIssues {
            total: 7,
            ..w.overview.issues.clone()
        },
    );
    assert!(words(&block).starts_with("Open Issues 7 #20 "));
    let items: Vec<String> = all_in(&block, |n| has_class(n, "list-group-item"))
        .iter()
        .map(words)
        .collect();
    assert!(items[0].contains("Assignee "), "{items:?}");
    assert!(!items[1].contains("ssignee"), "{items:?}");
    let issue = common::token(
        FilterField::Kind,
        FilterOp::Is,
        vec![FilterValue::Kind(WorkItemKind::Issue)],
    );
    assert_eq!(
        list_links(&block),
        [format!(
            "{}&order=asc",
            list_address(vec![issue, open_state()])
        )]
    );
    let block = page("overview_issues_none", OpenIssues::default());
    assert_eq!(words(&block), "Open Issues 0 No open Issues");
    assert_eq!(list_links(&block), Vec::<String>::new());
}

/// FR-VIEW-111, FR-VIEW-115: the whole goal and the whole description are in the page, each with a
/// native control, and the stylesheet shows the first 3 and 6 lines.
#[test]
fn a_long_goal_and_a_long_description_are_whole_in_the_page() {
    let w = world(Variant::Maximal);
    let dom = render(
        "long texts",
        &ProjectPage {
            caller: &w.caller,
            project: &w.project,
            settings: &w.settings,
            overview: &w.overview,
        },
    );
    let OverviewSprint::Active(active) = &w.overview.sprint else {
        panic!("the maximal world has an active Sprint");
    };
    let goal = active.sprint.goal().expect("a goal").as_str();
    let desc = w.settings.desc.as_ref().expect("a description").as_str();
    let long = with_class(&dom, "planner-long");
    let shown: Vec<(bool, String, String)> = long
        .iter()
        .map(|n| {
            let details = child_named(n, "details");
            assert!(attr(&details, "open").is_none());
            (
                has_class(n, "planner-long-3"),
                text(&all_in(n, |n| has_class(n, "desc"))[0]),
                words(&child_named(&details, "summary")),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (true, goal.to_owned(), "Full goal".to_owned()),
            (false, desc.to_owned(), "Full description".to_owned()),
        ]
    );
    let css = include_str!("../assets/css/planner.css");
    for lines in [3, 6] {
        assert!(
            css.contains(&format!(
                ".planner-long-{lines} > .desc {{\n  -webkit-line-clamp: {lines};"
            )),
            "{lines} lines"
        );
    }
}

/// FR-PRJ-010, FR-VIEW-107 (U, 2026-12-29): an administrator without a role edits the description
/// and has no My work; one who is `owner` has both.
#[test]
fn the_overview_of_an_administrator() {
    let w = world(Variant::Typical);
    let mut caller = w.caller.clone();
    caller.ctx.is_admin = true;
    for (name, role, my_work) in [
        ("overview_administrator", None, None),
        (
            "overview_administrator_owner",
            Some(planner_domain::enums::Role::Owner),
            w.overview.my_work.clone(),
        ),
    ] {
        let has_work = my_work.is_some();
        let project = ProjectContext {
            role,
            can_write: true,
            can_manage_settings: true,
            ..w.project.clone()
        };
        let overview = ProjectOverview {
            my_work,
            ..w.overview.clone()
        };
        let dom = check(
            name,
            &ProjectPage {
                caller: &caller,
                project: &project,
                settings: &w.settings,
                overview: &overview,
            },
        );
        assert_eq!(
            block_titles(&dom).len(),
            4 + usize::from(has_work),
            "{name}"
        );
        assert!(
            controls(&dom).contains("hx-get /projects/demo/edit"),
            "{name}"
        );
        assert_eq!(
            with_attr(&dom, "id", "my-work").len(),
            usize::from(has_work)
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Error display per form family (architecture.md Error display, A18; task #197)
// ---------------------------------------------------------------------------------------------

/// Every `<form>` of every template carries `novalidate`, and no control carries a constraint of a
/// value besides `required`: the limits and the forms of the values are rules of the business
/// layer (LA29). No control is of a type whose value the browser empties or rewrites when it does not
/// like the text typed, which the business layer then never sees (FR-PLT-034, FR-PLT-036); the date
/// controls are documented (architecture.md, Constraint attributes).
macro_rules! form_rules {
    ($($test:ident, $text:literal => |$w:ident| $build:expr;)+) => {
        #[test]
        fn every_form_is_novalidate_and_no_control_holds_a_rule() {
            $(
                for variant in Variant::ALL {
                    let $w = world(variant);
                    let name = format!("{}_{}", stringify!($test), variant.name());
                    let dom = render(&name, &$build);
                    for form in elements(&dom, "form") {
                        assert!(attr(&form, "novalidate").is_some(), "{name}: form without novalidate");
                    }
                    for rule in ["pattern", "min", "max", "minlength", "maxlength"] {
                        assert!(with_any_attr(&dom, rule).is_empty(), "{name}: {rule}");
                    }
                    for input in elements(&dom, "input") {
                        let kind = attr(&input, "type").unwrap_or_default();
                        assert!(
                            !["number", "email", "url", "range", "month", "week", "time"].contains(&kind.as_str()),
                            "{name}: an input of the type {kind}"
                        );
                    }
                }
            )+
        }
    };
}

crate::every_template!(form_rules);

type Node = markup5ever_rcdom::Handle;

/// Every dialog is rendered hidden, with `aria-hidden="true"`: Bootstrap removes the attribute
/// while the dialog is shown, and by its absence `planner.css` and `planner.js` know that a
/// dialog is open (FR-KBN-044, FR-PLT-018, FR-PLT-019: the drawer rises above the backdrop, and
/// Esc closes the dialog, not the drawer).
macro_rules! dialog_rules {
    ($($test:ident, $text:literal => |$w:ident| $build:expr;)+) => {
        #[test]
        fn every_dialog_is_rendered_with_aria_hidden() {
            let mut dialogs = 0;
            $(
                for variant in Variant::ALL {
                    let $w = world(variant);
                    let name = format!("{}_{}", stringify!($test), variant.name());
                    let dom = render(&name, &$build);
                    for node in with_any_attr(&dom, "class") {
                        if attr(&node, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == "modal")) {
                            dialogs += 1;
                            assert_eq!(attr(&node, "aria-hidden").as_deref(), Some("true"), "{name}: #{:?}", attr(&node, "id"));
                        }
                    }
                }
            )+
            assert!(dialogs > 0);
        }
    };
}

crate::every_template!(dialog_rules);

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

/// The constraint attributes of a control (A18 Constraint attributes): `required`.
fn constraints(node: &Node) -> Vec<String> {
    let mut out = Vec::new();
    if attr(node, "required").is_some() {
        out.push("required".to_owned());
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

#[test]
fn admin_projects_and_project_description_resolve_their_fields() {
    let dom = render("project_dialog", &ProjectDialog { csrf_token: CSRF });
    family(
        "project_dialog",
        &dom,
        ("hx-post", "/admin/projects"),
        &[
            ("name", Some("#project-add-name")),
            ("owners", Some("#project-owner-search")),
        ],
        &[("#project-add-name", &["required"])],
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
        family(
            "project_desc_dialog",
            &project_desc_dialog_dom(w),
            ("hx-patch", "/projects/"),
            &[("desc", Some("#project-desc"))],
            &[],
        );
    }
}

fn project_desc_dialog_dom(w: &World) -> Dom {
    render(
        "project_desc_dialog",
        &ProjectDescDialog {
            project: &w.project,
            settings: &w.settings,
            csrf_token: CSRF,
        },
    )
}

#[test]
fn members_resolve_role_and_the_user_anchor() {
    let w = world(Variant::Maximal);
    let dom = render(
        "member_add_dialog",
        &MemberAddDialog {
            project: &w.project,
            csrf_token: CSRF,
        },
    );
    family(
        "member_add_dialog",
        &dom,
        ("id", MEMBER_ADD_FORM),
        &[
            ("role", Some("#member-add-role")),
            ("user", Some("#member-search")),
        ],
        &[],
    );
    // User searches (step 3): the search input itself is the control named `q`. The form that adds
    // the member does not send it.
    let searches: Vec<Node> = with_attr(&dom, "name", "q");
    assert_eq!(searches.len(), 1);
    assert!(attr(&searches[0], "hx-get").is_some());
    assert!(form_owner(&dom, &searches[0]).is_none());
    family(
        "member_dialog",
        &member_dialog_dom(w),
        ("hx-patch", "/members/"),
        &[("role", Some("#member-role"))],
        &[],
    );
}

fn member_dialog_dom(w: &World) -> Dom {
    render(
        "member_dialog",
        &MemberDialog {
            project: &w.project,
            member: &w.member,
            csrf_token: CSRF,
        },
    )
}

#[test]
fn work_items_and_their_actions_resolve_their_fields() {
    for variant in Variant::ALL {
        let w = world(variant);
        family(
            "wi_form",
            &wi_new_dom(w),
            ("hx-post", "/workitems"),
            &[
                ("kind", Some("#wi-kind")),
                ("title", Some("#wi-title")),
                ("desc", Some("#wi-desc")),
                ("parent", Some("#wi-parent")),
                ("sprint", Some("#wi-sprint")),
                ("release", Some("#wi-release")),
                ("planstart", Some("#wi-planstart")),
                ("planend", Some("#wi-planend")),
                ("starteddt", Some("#wi-starteddt")),
                // FR-WI-038: `WI_ASSIGNEE_INELIGIBLE` and `MALFORMED` on the select.
                ("assignee", Some("#wi-assignee")),
            ],
            &[
                ("#wi-title", &["required"]),
                ("#wi-kind", &["required"]),
                // FR-WI-005: the server refuses an empty `desc`.
                ("#wi-desc", &["required"]),
            ],
        );
        let dom = render(
            "wi_links_form",
            &WorkItemLinksForm {
                project: &w.project,
                wiid: w.detail.item.id,
                can_block: true,
                csrf_token: CSRF,
            },
        );
        // A refused link is told at the search (A18, Field-bound refusals).
        family(
            "wi_links_form",
            &dom,
            ("id", "links-form"),
            &[("wiid", Some("#links-search"))],
            &[],
        );
    }
}

#[test]
fn comments_and_tags_resolve_their_fields() {
    let w = world(Variant::Typical);
    let dom = render(
        "comment_form",
        &t::comments::CommentForm {
            limit: None,
            drawer: false,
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
            at: page_at(),
            project: &w.project,
            view: &w.comment_view,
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
            "tag_dialog",
            &TagDialog {
                project: &w.project,
                tag: w.edited_tag.as_ref(),
                csrf_token: CSRF,
            },
        );
        family(
            "tag_dialog",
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
            &[("#tag-name", &["required"])],
        );
    }
}

#[test]
fn sprints_and_releases_resolve_their_fields() {
    for variant in Variant::ALL {
        let w = world(variant);
        let sprint = &w.sprint_view.sprint;
        let release = &w.release_view.release;
        // The edit form of the item page, then the dialogs of the list: create and edit.
        let mut forms = vec![(
            "sprint_form",
            "hx-patch",
            render(
                "sprint_form",
                &t::planning::SprintForm {
                    project: &w.project,
                    sprint,
                    csrf_token: CSRF,
                },
            ),
        )];
        for (sprint, write) in [(None, "hx-post"), (Some(sprint), "hx-patch")] {
            forms.push(("sprint_dialog", write, sprint_dialog_dom(w, sprint)));
        }
        for (name, write, dom) in &forms {
            family(
                name,
                dom,
                (write, "/sprints"),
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
        }
        let mut forms = vec![(
            "release_form",
            "hx-patch",
            render(
                "release_form",
                &t::planning::ReleaseForm {
                    project: &w.project,
                    release,
                    csrf_token: CSRF,
                },
            ),
        )];
        for (release, write) in [(None, "hx-post"), (Some(release), "hx-patch")] {
            forms.push(("release_dialog", write, release_dialog_dom(w, release)));
        }
        for (name, write, dom) in &forms {
            family(
                name,
                dom,
                (write, "/releases"),
                &[
                    ("name", Some("#release-name")),
                    ("desc", Some("#release-desc")),
                    ("plandt", Some("#release-plandt")),
                    ("releaseddt", None),
                ],
                &[("#release-name", &["required"])],
            );
        }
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
                tags: &w.new_board_tags,
                csrf_token: CSRF,
            },
        );
        family(
            "board_new",
            &dom,
            ("hx-post", "/boards"),
            &[
                ("name", Some("#board-new-name")),
                ("tags", Some("#board-column-tag")),
            ],
            &[("#board-new-name", &["required"])],
        );
        let anchors = with_attr(&dom, "data-error-for", "tags");
        assert_eq!(anchors.len(), 1);
        assert!(attr(&anchors[0], "data-tag-picker").is_some());
        let dom = render(
            "board_config",
            &BoardConfig {
                project: &w.project,
                board: &w.board,
                tags: &w.board_tags,
                csrf_token: CSRF,
            },
        );
        family(
            "board_config",
            &dom,
            ("hx-patch", "/boards/"),
            &[
                ("name", Some("#board-config-name-")),
                ("tags", Some("#board-column-tag")),
            ],
            &[("#board-config-name-", &["required"])],
        );
        family(
            "column_new",
            &column_new_dom(w),
            ("hx-post", "/columns"),
            &[("tags", Some("#column-new-tag"))],
            // A button takes no constraint attribute: `aria-required` states the rule.
            &[],
        );
        for column in w.board.columns.iter().filter(|c| takes_items(c)) {
            family(
                "column_item_new",
                &column_item_new_dom(w, column),
                ("hx-post", "/workitems"),
                &[
                    ("kind", Some("#column-item-kind")),
                    ("title", Some("#column-item-title")),
                    ("desc", Some("#column-item-desc")),
                    // A hidden field: its refusal stays in the alert.
                    ("tag", None),
                ],
                &[
                    ("#column-item-kind", &["required"]),
                    ("#column-item-title", &["required"]),
                    ("#column-item-desc", &["required"]),
                ],
            );
        }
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
            &[],
        );
        let dom = render(
            "photo_fragment",
            &PhotoFragment {
                profile: &w.profile,
                base: w.profile_path,
                csrf_token: CSRF,
                own: false,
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
// FR-WI-038, FR-VIEW-047, FR-KBN-034, FR-KBN-040, FR-ACC-027; rmp #217, #221, #223)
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
    wi_rows_dom(w, &w.project, &w.wi_rows, None)
}

/// The list page of `rows` for the rights of `project`, in the order of the address `order`.
fn wi_rows_dom(
    w: &World,
    project: &ProjectContext,
    rows: &WorkItemRowsView,
    order: Option<ListOrder>,
) -> Dom {
    wi_rows_at(w, project, rows, at(&rows.page, order))
}

/// The Work Item list at the place `at` of its address.
fn wi_rows_at(
    w: &World,
    project: &ProjectContext,
    rows: &WorkItemRowsView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "wi_list",
        &WorkItemList {
            caller: &w.caller,
            project,
            rows,
            at,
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
        },
    )
}

/// The pills of the filter bar of `dom`: `(field, op, value label, hidden key, hidden value,
/// remove link)`.
fn pills(dom: &Dom) -> Vec<(String, String, String, String, String, String)> {
    with_attr(dom, "data-filter-applied", "")
        .iter()
        .map(|pill| {
            let part = |class: &str| {
                let mut out = String::new();
                html::walk(pill, &mut |n| {
                    if attr(n, "class").as_deref() == Some(class) {
                        out = text(n);
                    }
                });
                out
            };
            let mut hidden = (String::new(), String::new());
            let mut remove = String::new();
            html::walk(pill, &mut |n| {
                if attr(n, "type").as_deref() == Some("hidden") {
                    hidden = (
                        attr(n, "name").unwrap_or_default(),
                        attr(n, "value").unwrap_or_default(),
                    );
                }
                if attr(n, "data-filter-remove").is_some() {
                    remove = attr(n, "href").unwrap_or_default();
                }
            });
            (
                part("filter-token-field"),
                part("filter-token-op"),
                part("filter-token-value"),
                hidden.0,
                hidden.1,
                remove,
            )
        })
        .collect()
}

/// FR-VIEW-047, FR-VIEW-048, FR-KBN-034 (superseding FR-VIEW-034 and FR-KBN-032, deprecated
/// 2026-12-10): the filter bar of the list and the board shows one pill per applied value, the
/// assignee by name to display (`User #<id>` without one), each with the hidden input of its
/// canonical key and value and a remove link to the canonical address without it; the free
/// text is the `search` input; the column load URLs carry the canonical filter.
#[test]
fn fr_view_047_048_fr_kbn_034_the_filter_bar_pills() {
    let typical = world(Variant::Typical);
    let dom = wi_list_dom(typical);
    let list = "/projects/demo/workitems";
    let pill = |f: &str, o: &str, v: &str, k: &str, h: &str, r: &str| {
        (
            f.to_owned(),
            o.to_owned(),
            v.to_owned(),
            k.to_owned(),
            h.to_owned(),
            r.to_owned(),
        )
    };
    assert_eq!(
        pills(&dom),
        [
            pill(
                "Assignee",
                "=",
                "Rui Costa",
                "assignee",
                "3",
                &format!("{list}?sprint=2&search=sign%20in")
            ),
            pill(
                "Sprint",
                "=",
                "Sprint 2",
                "sprint",
                "2",
                &format!("{list}?assignee=3&search=sign%20in")
            ),
        ]
    );
    let search = with_attr(&dom, "data-filter-input", "");
    assert_eq!(attr(&search[0], "value").as_deref(), Some("sign in"));
    for variant in Variant::ALL {
        let w = world(variant);
        // Every pill of the list and the board: hidden input and remove link canonical.
        for (dom, filter, path) in [
            (
                wi_list_dom(w),
                &w.wi_filter,
                format!("/projects/{}/workitems", w.project.name.as_str()),
            ),
            (
                board_dom(w),
                &w.board_view.filter,
                format!(
                    "/projects/{}/boards/{}",
                    w.project.name.as_str(),
                    w.board_view.id.get()
                ),
            ),
        ] {
            let mut want = Vec::new();
            for (t, token) in filter.tokens.iter().enumerate() {
                for (v, value) in token.values.iter().enumerate() {
                    want.push((
                        token.op.key(token.field),
                        planner_web::filter::value_text(value),
                        planner_web::filter::address(
                            &path,
                            &planner_web::filter::without_value(filter, t, v),
                        ),
                    ));
                }
            }
            let got: Vec<(String, String, String)> =
                pills(&dom).into_iter().map(|p| (p.3, p.4, p.5)).collect();
            assert_eq!(got, want, "{path} ({})", variant.name());
        }
        // The column's "Load more" carries the canonical filter of the board.
        let query = planner_web::filter::canonical_query(&w.board_view.filter);
        let pager_urls: Vec<String> = strings(&board_dom(w))
            .into_iter()
            .filter(|s| s.contains("/cards"))
            .collect();
        if !query.is_empty() {
            for url in &pager_urls {
                assert!(url.ends_with(&format!("?{query}")), "{url}");
            }
        }
    }
}

/// FR-WI-037, FR-KBN-040 (superseding FR-KBN-033): the list rows, the children table, the board
/// cards and the item page show the assignee by name to display (`User #<id>` without one), or
/// "No assignee".
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one render per surface that shows the assignee"
)]
fn fr_wi_037_fr_kbn_040_the_assignee_shows_on_rows_cards_and_the_item_page() {
    let w = world(Variant::Typical);
    let mut rows = w.wi_rows.clone();
    rows.page.items.push(WorkItemRowView {
        assignee: w.work_item_view.assignee.clone(),
        ..common::row(common::Wi::minimal(13, "Nameless").build())
    });
    let list = wi_rows_dom(w, &w.project, &rows, None);
    let assignees: Vec<String> = with_class(&list, "wi-row-assignee")
        .iter()
        .map(text)
        .collect();
    assert_eq!(
        assignees,
        [
            "Assignee Ana Silva",
            "Assignee Rui Costa",
            "No assignee",
            "Assignee User #4"
        ]
    );
    let reader = |w: &World| ProjectContext {
        can_write: false,
        ..w.project.clone()
    };
    let shown = |w: &World| panel_value(&item_dom(w, &reader(w), &w.page), PanelSection::Assignee);
    assert_eq!(shown(w), "Ana Silva");
    let children = common::whole(rows.page.items[1..].to_vec());
    let page = render(
        "wi_detail",
        &WorkItemDetailPage {
            caller: &w.caller,
            project: &reader(w),
            page: &w.page,
            children: &children,
            children_at: ChildrenAt::FIRST,
            activity: common::activity(w),
            choices: None,
        },
    );
    let section = by_id(&page, "children");
    let assignees: Vec<String> = with_class(&page, "wi-row-assignee")
        .iter()
        .filter(|n| inside(n, &section))
        .map(text)
        .collect();
    assert_eq!(
        assignees,
        ["Assignee Rui Costa", "No assignee", "Assignee User #4"]
    );
    let cards = render(
        "column_cards",
        &t::boards::ColumnCards {
            project: &w.project,
            board_id: w.board_view.id.get(),
            column_id: w.board_view.columns[0].id.get(),
            column_tag: ColumnTag::of(&w.board_view.columns[0]),
            page: &w.column_cards,
            filter: &w.board_view.filter,
            following: false,
            can_move: w.board_view.can_move,
        },
    );
    let assignees: Vec<String> = with_class(&cards, "board-card-assignee")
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
            board_id: m.board_view.id.get(),
            column_id: m.board_view.columns[0].id.get(),
            column_tag: ColumnTag::of(&m.board_view.columns[0]),
            filter: &m.board_view.filter,
            can_move: m.board_view.can_move,
        },
    );
    assert_eq!(user_texts(&card), [XSS]);
    assert_eq!(shown(m), "User #9");
    assert_eq!(shown(world(Variant::Empty)), "None");
}

/// FR-WI-038: the create form offers the assignee select ("No assignee" selected, then the
/// assignable members).
#[test]
fn fr_wi_038_the_create_form_has_the_assignee_select() {
    assert_eq!(
        select_options(&wi_new_dom(world(Variant::Empty)), "wi-assignee"),
        [opt("", "No assignee", true), opt("2", "User #2", false)]
    );
}

/// FR-ACC-027, FR-ACC-030: a row of the member list shows the e-mail, nothing when absent.
#[test]
fn fr_acc_027_the_member_list_shows_the_email() {
    let w = world(Variant::Typical);
    let dom = members_dom(w, &w.project, &w.members, at(&w.members.page, None));
    let shown: Vec<Vec<String>> = plan_rows(&dom).iter().map(plan_row_parts).collect();
    assert_eq!(
        shown,
        [
            vec!["Ana Silva", "#2", "ana.silva@example.com", "owner"],
            vec!["Rui Costa", "#3", w.members.page.items[1].role.as_str()],
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// WEBSITE forms: the confirm action and the Cancel action (FR-PLT-011 to FR-PLT-022). The
// structural rule of `html` checks every render; these tests check the behaviour of each kind.
// ---------------------------------------------------------------------------------------------

/// The controls labelled `Cancel` of `dom`.
fn cancels(dom: &Dom) -> Vec<Node> {
    let mut out = Vec::new();
    html::walk(dom.root(), &mut |n| {
        if matches!(html::tag(n).as_deref(), Some("button" | "a")) && text(n).trim() == "Cancel" {
            out.push(n.clone());
        }
    });
    out
}

/// The only element of `dom` whose `id` is `id`.
fn by_id(dom: &Dom, id: &str) -> Node {
    let found = with_attr(dom, "id", id);
    assert_eq!(found.len(), 1, "one element #{id}");
    found[0].clone()
}

/// True when `node` lies inside an element of class `modal`.
fn in_dialog(node: &Node) -> bool {
    self_and_ancestors(node)
        .iter()
        .any(|n| attr(n, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == "modal")))
}

/// Asserts the one Cancel of an edit or create form: `data-cancel="restore"` inside the
/// `data-restore` root of an inline edit form (FR-PLT-014), or `data-cancel="slot"`
/// (FR-PLT-015). Either is a plain button, with no request attribute and no link.
fn assert_form_cancel(name: &str, dom: &Dom, edit: bool) {
    // The Cancel of a delete dialog in the same fragment (FR-PLT-019) is not the form's.
    let found: Vec<Node> = cancels(dom).into_iter().filter(|c| !in_dialog(c)).collect();
    assert_eq!(found.len(), 1, "{name}: one Cancel");
    let cancel = &found[0];
    assert_eq!(attr(cancel, "type").as_deref(), Some("button"), "{name}");
    for a in CONTROL_ATTRS.iter().chain(&["href"]) {
        assert_eq!(attr(cancel, a), None, "{name}: Cancel carries {a}");
    }
    let roots = with_any_attr(dom, "data-restore");
    if edit {
        assert_eq!(
            attr(cancel, "data-cancel").as_deref(),
            Some("restore"),
            "{name}"
        );
        assert_eq!(roots.len(), 1, "{name}: one data-restore root");
        assert!(inside(cancel, &roots[0]), "{name}: Cancel inside its root");
    } else {
        assert_eq!(
            attr(cancel, "data-cancel").as_deref(),
            Some("slot"),
            "{name}"
        );
        assert!(roots.is_empty(), "{name}: a create form restores nothing");
    }
}

/// FR-PLT-014, FR-PLT-015: the Cancel of an inline edit form restores the read-only view it
/// replaced; the Cancel of a create form opened into a slot closes it and empties the slot.
/// Both act in the browser alone (`planner.js`), so neither sends a request (FR-PLT-013).
#[test]
#[allow(clippy::too_many_lines, reason = "one render per edit or create form")]
fn fr_plt_014_015_edit_forms_restore_and_create_forms_close_their_slot() {
    for variant in Variant::ALL {
        let w = world(variant);
        let name = |n: &str| format!("{n}_{}", variant.name());
        let dom = render(
            "sprint_form",
            &t::planning::SprintForm {
                project: &w.project,
                sprint: &w.sprint_view.sprint,
                csrf_token: CSRF,
            },
        );
        assert_form_cancel(&name("sprint_form"), &dom, true);
        let dom = render(
            "release_form",
            &t::planning::ReleaseForm {
                project: &w.project,
                release: &w.release_view.release,
                csrf_token: CSRF,
            },
        );
        assert_form_cancel(&name("release_form"), &dom, true);
        let edits = [
            render(
                "comment_edit",
                &t::comments::CommentEdit {
                    at: page_at(),
                    project: &w.project,
                    view: &w.comment_view,
                    csrf_token: CSRF,
                },
            ),
            render(
                "profile_form",
                &ProfileForm {
                    profile: &w.profile,
                    base: w.profile_path,
                    csrf_token: CSRF,
                },
            ),
            render(
                "project_desc_form",
                &t::projects::ProjectDescForm {
                    project: &w.project,
                    settings: &w.settings,
                    csrf_token: CSRF,
                },
            ),
        ];
        for dom in &edits {
            assert_form_cancel(&name("edit form"), dom, true);
        }
        let creates = [render(
            "comment_form",
            &t::comments::CommentForm {
                limit: None,
                drawer: true,
                project: &w.project,
                wiid: w.detail.item.id,
                csrf_token: CSRF,
            },
        )];
        for dom in &creates {
            assert_form_cancel(&name("create form"), dom, false);
        }
    }
}

/// FR-PLT-015: every slot a "New ..." control opens a form into is marked for the slot Cancel
/// (`data-form-slot`), and that control targets it; the slots of the form dialogs are marked for
/// `planner.js` to show the dialog loaded into them (`data-dialog-slot`, FR-KBN-066).
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one render per page with a form slot"
)]
fn fr_plt_015_every_form_slot_is_marked() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = true;
    project.can_manage_settings = true;
    let pages = [
        (
            "wi-dialog-slot",
            render(
                "wi_list",
                &WorkItemList {
                    caller: &w.caller,
                    project: &project,
                    rows: &w.wi_rows,
                    at: at(&w.wi_rows.page, None),
                },
            ),
        ),
        (
            "sprint-dialog-slot",
            render(
                "sprints",
                &SprintsPage {
                    caller: &w.caller,
                    project: &project,
                    list: &w.sprints,
                    at: at(&w.sprints.page, None),
                },
            ),
        ),
        (
            "release-dialog-slot",
            render(
                "releases",
                &ReleasesPage {
                    caller: &w.caller,
                    project: &project,
                    list: &w.releases,
                    at: at(&w.releases.page, None),
                },
            ),
        ),
        (
            "tag-dialog-slot",
            render(
                "tags",
                &TagsPage {
                    caller: &w.caller,
                    project: &project,
                    list: &w.tags,
                    at: at(&w.tags.page, None),
                },
            ),
        ),
        (
            "member-dialog-slot",
            members_dom(w, &project, &w.members, at(&w.members.page, None)),
        ),
        (
            "member-dialog-slot",
            admin_project_dom(w, &project, &w.members),
        ),
        (
            "project-dialog-slot",
            admin_project_dom(w, &project, &w.members),
        ),
        (
            "board-dialog-slot",
            render(
                "boards",
                &BoardsPage {
                    caller: &w.caller,
                    project: &project,
                    list: &w.boards,
                    at: at(&w.boards.page, None),
                },
            ),
        ),
        (
            "board-config-slot",
            render(
                "board",
                &BoardPage {
                    caller: &w.caller,
                    project: &project,
                    board: &w.board_view,
                },
            ),
        ),
        (
            "project-dialog-slot",
            admin_projects_dom(w, &w.administered, at(&w.administered.page, None)),
        ),
        (
            "comment-form-slot",
            render(
                "comments",
                &Comments {
                    project: &project,
                    wiid: w.detail.item.id,
                    page: &w.comments,
                    number: 1,
                    limit: None,
                },
            ),
        ),
        ("links-form-slot", item_dom(w, &project, &w.page)),
        ("wi-dialog-slot", item_dom(w, &project, &w.page)),
    ];
    for (slot, dom) in &pages {
        let node = by_id(dom, slot);
        let dialog = matches!(
            *slot,
            "wi-dialog-slot"
                | "sprint-dialog-slot"
                | "release-dialog-slot"
                | "tag-dialog-slot"
                | "member-dialog-slot"
                | "board-dialog-slot"
                | "project-dialog-slot"
                | "board-config-slot"
        );
        assert_eq!(attr(&node, "data-dialog-slot").is_some(), dialog, "{slot}");
        assert_eq!(attr(&node, "data-form-slot").is_some(), !dialog, "{slot}");
        assert!(
            !with_attr(dom, "hx-target", &format!("#{slot}")).is_empty(),
            "{slot}: opened by a control"
        );
    }
}

/// The create dialog of the Work Item list (FR-VIEW-063).
fn wi_new_dom(w: &World) -> Dom {
    render(
        "wi_form",
        &WorkItemForm {
            options: &CreationOptions {
                parent: None,
                kinds: WorkItemKind::ALL.to_vec(),
                ..w.creation.clone()
            },
            csrf_token: CSRF,
        },
    )
}

fn column_new_dom(w: &World) -> Dom {
    render(
        "column_new",
        &t::boards::ColumnNew {
            project: &w.project,
            board: &w.board,
            tags: &w.board_tags,
            csrf_token: CSRF,
        },
    )
}

/// True for a column the create form is opened from: all but `closed` (FR-KBN-042).
fn takes_items(column: &BoardColumnSummary) -> bool {
    column.kind != BoardColumnKind::Closed
}

fn column_item_new_dom(w: &World, column: &BoardColumnSummary) -> Dom {
    render(
        "column_item_new",
        &t::boards::ColumnItemNew {
            project: &w.project,
            column,
            kinds: &planner_domain::enums::WorkItemKind::ALL,
            csrf_token: CSRF,
        },
    )
}

/// FR-KBN-053, FR-KBN-054: the search of the board switcher asks the server whatever the number of
/// boards, the last text typed alone, and the script gets no name to search in.
#[test]
fn fr_kbn_054_every_search_of_the_boards_is_the_servers() {
    let w = world(Variant::Typical);
    for more in [false, true] {
        let mut board = w.board_view.clone();
        board.switcher.more = more;
        let dom = render(
            "board",
            &BoardPage {
                caller: &w.caller,
                project: &w.project,
                board: &board,
            },
        );
        let search = &with_any_attr(&dom, "data-board-search")[0];
        assert_eq!(attr(search, "name").as_deref(), Some("q"), "{more}");
        let get = attr(search, "hx-get").expect("a request");
        assert!(
            get.starts_with("/projects/demo/boards/switcher?current=1"),
            "{get}"
        );
        assert_eq!(attr(search, "hx-sync").as_deref(), Some("this:replace"));
        assert!(with_any_attr(&dom, "data-board-name").is_empty());
    }
}

/// FR-KBN-070, LA36: the answer to the drag of a column names the columns of the board in the order
/// given, `open` and `closed` with them.
#[test]
fn fr_kbn_070_the_answer_to_a_column_drag_is_the_order_given() {
    let mut columns = world(Variant::Typical).board.columns.clone();
    columns.swap(1, 2);
    let dom = render(
        "column_order",
        &t::boards::ColumnOrder { columns: &columns },
    );
    let shown: Vec<String> = with_any_attr(&dom, "data-column-id")
        .iter()
        .filter_map(|n| attr(n, "data-column-id"))
        .collect();
    let given: Vec<String> = columns.iter().map(|c| c.id.get().to_string()).collect();
    assert_eq!(shown, given);
}

/// architecture.md, Date-times and audit changes: a change of the audit log is read as its line, the
/// field, the two values and the arrow apart from each other: `state planned → active`, where a screen
/// reader hears "to" in place of the arrow.
#[test]
fn the_parts_of_an_audit_change_are_set_apart() {
    let w = world(Variant::Typical);
    let view = common::change_view(
        7,
        10,
        common::user(2, Some("Ana Silva")),
        planner_domain::values::DeviceId::Gui,
        Some(common::every_change()),
    );
    let lines: Vec<String> = t::audit::change_lines(&view.entry)
        .into_iter()
        .map(|line| match line.values {
            Some((before, after)) => {
                let shown = |value: &t::audit::ChangeValue| {
                    let dot = if value.color().is_some() { " " } else { "" };
                    format!("{dot}{}", value.text())
                };
                format!(
                    "{} {} → to {}{}",
                    line.label,
                    shown(&before),
                    shown(&after),
                    line.tail
                )
            }
            None => format!("{}{}", line.label, line.tail),
        })
        .collect();
    assert!(lines.iter().filter(|line| line.contains(" → ")).count() > 5);
    let log = common::audit_list(common::whole(vec![view]));
    let dom = audit_dom(w, &log, at(&log.page, None));
    let list = &with_class(&dom, "audit-changes")[0];
    let shown: Vec<String> = element_children(list).iter().map(text).collect();
    assert_eq!(shown, lines);
}

/// FR-KBN-078 (architecture.md, Drafts): the answer to a save holds the title and the description as
/// stored, character by character, and a comment its text, for the script to take.
#[test]
fn fr_kbn_078_an_answer_holds_the_text_stored() {
    let w = world(Variant::Typical);
    let texts = |dom: &Dom| -> Vec<(String, String)> {
        with_any_attr(dom, "data-stored")
            .iter()
            .map(|n| (attr(n, "data-stored").unwrap_or_default(), html::text(n)))
            .collect()
    };
    let item = &w.panel.detail.item;
    for place in [PanelPlace::Drawer, PanelPlace::of_page(&w.page)] {
        let dom = render(
            "wi_panel_main",
            &WorkItemPanelMain {
                project: &w.project,
                view: &w.panel,
                edit: false,
                place,
                csrf_token: CSRF,
            },
        );
        assert_eq!(
            texts(&dom),
            [
                ("title".to_owned(), item.title.as_str().to_owned()),
                ("desc".to_owned(), item.desc.as_str().to_owned())
            ]
        );
    }
}

/// FR-KBN-042, FR-WI-005: the dialog of a column has the mandatory fields only, `kind`, `title`
/// and `desc`; hidden, it sends `context=board` and the tag of a tag column, none for `open`.
/// FR-KBN-072: its title shows the tag of a tag column as a pill and names `open` as plain text.
#[test]
fn fr_kbn_042_the_dialog_of_a_column_has_the_mandatory_fields_only() {
    for variant in Variant::ALL {
        let w = world(variant);
        for column in w.board.columns.iter().filter(|c| takes_items(c)) {
            let dom = column_item_new_dom(w, column);
            let (mut visible, mut hidden) = (Vec::new(), Vec::new());
            html::walk(&elements(&dom, "form")[0], &mut |n| {
                let Some(name) = attr(n, "name") else { return };
                if attr(n, "type").as_deref() == Some("hidden") {
                    hidden.push((name, attr(n, "value").unwrap_or_default()));
                } else {
                    visible.push(name);
                }
            });
            assert_eq!(visible, ["kind", "title", "desc"]);
            let mut want = vec![
                ("csrf_token".to_owned(), CSRF.to_owned()),
                ("context".to_owned(), "board".to_owned()),
            ];
            want.extend(
                column
                    .tag
                    .iter()
                    .map(|t| ("tag".to_owned(), t.id.get().to_string())),
            );
            assert_eq!(hidden, want);
            let title = by_id(&dom, "board-dialog-title");
            let shown = column.tag.as_ref().map_or("Open".to_owned(), written_form);
            assert_eq!(text(&title), format!("New Work Item in {shown}"));
            let pills = with_class(&dom, "planner-tag");
            assert_eq!(pills.len(), usize::from(column.tag.is_some()));
            for pill in &pills {
                assert!(inside(pill, &title));
                assert_eq!(text(pill), shown);
            }
        }
    }
}

/// FR-KBN-042, FR-KBN-066: the "+" of a column loads its form into the dialog slot of the page,
/// which a `member`, who configures no board, has too; a `viewer` has neither, and no column
/// holds a slot for a form.
#[test]
fn fr_kbn_042_the_create_control_of_a_column_opens_the_dialog_slot() {
    let w = world(Variant::Typical);
    for (role, can_manage_settings, can_write) in [
        ("owner", true, true),
        ("member", false, true),
        ("viewer", false, false),
    ] {
        let mut project = w.project.clone();
        project.can_manage_settings = can_manage_settings;
        project.can_write = can_write;
        let mut board = w.board_view.clone();
        for column in &mut board.columns {
            column.can_create &= can_write;
        }
        let dom = render(
            "board",
            &BoardPage {
                caller: &w.caller,
                project: &project,
                board: &board,
            },
        );
        let slots = with_any_attr(&dom, "data-dialog-slot");
        assert_eq!(slots.len(), usize::from(can_write), "{role}: the slot");
        let create: Vec<Node> = with_any_attr(&dom, "hx-get")
            .into_iter()
            .filter(|n| {
                attr(n, "aria-label").is_some_and(|label| label.starts_with("New Work Item in "))
            })
            .collect();
        let takers = w.board.columns.iter().filter(|c| takes_items(c)).count();
        assert_eq!(create.len(), if can_write { takers } else { 0 }, "{role}");
        for control in &create {
            assert_eq!(
                attr(control, "hx-target").as_deref(),
                Some("#board-config-slot"),
                "{role}"
            );
        }
        assert!(
            with_any_attr(&dom, "data-form-slot").is_empty(),
            "{role}: no slot in a column"
        );
    }
}

/// The written form of a tag, `name` or `name::value` (BR-TAG-002).
fn written_form(tag: &Tag) -> String {
    tag.value.as_ref().map_or_else(
        || tag.name.as_str().to_owned(),
        |value| format!("{}::{}", tag.name.as_str(), value.as_str()),
    )
}

/// FR-KBN-072, FR-KBN-066: the board dialogs offer their tags in a tag picker, a combobox whose
/// options are pills named after the written form of the tag; those of the tags that define a
/// column are there, hidden, for `planner.js` to offer again. No dialog has a `<select>` of tags.
#[test]
fn fr_kbn_072_the_board_dialogs_offer_tags_as_pills() {
    for variant in Variant::ALL {
        let w = world(variant);
        let new = render(
            "board_new",
            &BoardNew {
                project: &w.project,
                tags: &w.new_board_tags,
                csrf_token: CSRF,
            },
        );
        for (name, dom, id, label, tags, required) in [
            (
                "column_new",
                column_new_dom(w),
                "column-new-tag",
                "Tag of the new list",
                &w.board_tags,
                true,
            ),
            (
                "board_config",
                board_config_dom(w),
                "board-column-tag",
                "Tag of the new column",
                &w.board_tags,
                false,
            ),
            (
                "board_new",
                new,
                "board-column-tag",
                "Tag of the new column",
                &w.new_board_tags,
                false,
            ),
        ] {
            assert!(elements(&dom, "select").is_empty(), "{name}");
            let picker = by_id(&dom, id);
            assert_eq!(with_any_attr(&dom, "data-tag-picker").len(), 1, "{name}");
            for (key, want) in [
                ("type", "button"),
                ("role", "combobox"),
                ("value", ""),
                ("aria-expanded", "false"),
                ("aria-haspopup", "listbox"),
                ("data-error-for", "tags"),
            ] {
                assert_eq!(attr(&picker, key).as_deref(), Some(want), "{name}: {key}");
            }
            let any = tags.any_offered;
            let shown = if any {
                "Choose a tag"
            } else {
                "No tags available"
            };
            assert_eq!(text(&picker), shown, "{name}");
            assert_eq!(
                attr(&picker, "aria-label"),
                Some(format!("{label}, {shown}"))
            );
            assert_eq!(
                attr(&picker, "aria-disabled"),
                Some((!any).to_string()),
                "{name}"
            );
            // Required, focused and sent, empty at first, in `Create list` only.
            assert_eq!(attr(&picker, "aria-required").is_some(), required, "{name}");
            assert_eq!(
                attr(&picker, "data-dialog-focus").is_some(),
                required,
                "{name}"
            );
            let sent = with_attr(&dom, "id", &format!("{id}-value"));
            assert_eq!(sent.len(), usize::from(required), "{name}");
            for field in &sent {
                assert_eq!(attr(field, "type").as_deref(), Some("hidden"));
                assert_eq!(attr(field, "name").as_deref(), Some("tag"));
                assert_eq!(attr(field, "value").as_deref(), Some(""));
            }

            let list = by_id(&dom, &attr(&picker, "aria-controls").expect("a list"));
            assert_eq!(attr(&list, "role").as_deref(), Some("listbox"), "{name}");
            assert_eq!(attr(&list, "popover").as_deref(), Some("manual"), "{name}");
            options_are_pills(name, &dom, &list, tags);
        }
    }
}

/// Asserts that `list` has one option per tag of `tags`, in order: a pill, named after the written
/// form of the tag, and hidden when the tag is not offered.
fn options_are_pills(name: &str, dom: &Dom, list: &Node, tags: &BoardTagOptions) {
    let options = with_attr_in(list, "data-tag-option");
    assert_eq!(options.len(), tags.tags.len(), "{name}");
    for (option, BoardTagOption { tag, offered }) in options.iter().zip(&tags.tags) {
        let written = written_form(tag);
        for (key, want) in [
            ("role", "option"),
            ("aria-selected", "false"),
            ("aria-label", written.as_str()),
            ("data-tag-option", &tag.id.get().to_string()),
        ] {
            assert_eq!(attr(option, key).as_deref(), Some(want), "{name}: {key}");
        }
        assert_eq!(
            attr(option, "hidden").is_none(),
            *offered,
            "{name}: {written}"
        );
        let pills: Vec<Node> = with_class(dom, "planner-tag")
            .into_iter()
            .filter(|pill| inside(pill, option))
            .collect();
        assert_eq!(pills.len(), 1, "{name}: {written}");
        assert_eq!(text(&pills[0]), written, "{name}");
    }
}

/// FR-KBN-066, FR-KBN-072: with every tag of the project on the board, the picker says so and
/// offers nothing.
#[test]
fn fr_kbn_072_the_picker_states_that_no_tag_is_left() {
    let w = world(Variant::Typical);
    let used: Vec<Tag> = w
        .board
        .columns
        .iter()
        .filter_map(|c| c.tag.clone())
        .collect();
    assert!(!used.is_empty(), "the board has tag columns");
    let tags = common::board_tags(&used, &w.board.columns);
    let dom = render(
        "column_new",
        &t::boards::ColumnNew {
            project: &w.project,
            board: &w.board,
            tags: &tags,
            csrf_token: CSRF,
        },
    );
    let picker = by_id(&dom, "column-new-tag");
    assert_eq!(text(&picker), "No tags available");
    assert_eq!(
        attr(&picker, "aria-label").as_deref(),
        Some("Tag of the new list, No tags available")
    );
    assert_eq!(attr(&picker, "aria-disabled").as_deref(), Some("true"));
}

fn board_config_dom(w: &World) -> Dom {
    render(
        "board_config",
        &BoardConfig {
            project: &w.project,
            board: &w.board,
            tags: &w.board_tags,
            csrf_token: CSRF,
        },
    )
}

/// FR-KBN-066, FR-KBN-067: the forms that configure a board, create a list, create a board and
/// create a Work Item from a column are each a dialog that a click outside does not close (`data-bs-backdrop="static"`) and Esc does
/// (no `data-bs-keyboard`), with a Cancel and a close button that dismiss it, a place for its
/// errors and the alert of a request without an answer.
#[test]
fn fr_kbn_066_067_the_board_forms_are_dialogs() {
    for variant in Variant::ALL {
        let w = world(variant);
        let new = render(
            "board_new",
            &BoardNew {
                project: &w.project,
                tags: &w.new_board_tags,
                csrf_token: CSRF,
            },
        );
        for (name, dom, attribute) in [
            ("board_new", new, "hx-post"),
            ("board_config", board_config_dom(w), "hx-patch"),
            ("column_new", column_new_dom(w), "hx-post"),
            (
                "column_item_new",
                column_item_new_dom(w, &w.board.columns[0]),
                "hx-post",
            ),
            ("wi_new", wi_new_dom(w), "hx-post"),
        ] {
            let modals = with_class(&dom, "modal");
            assert_eq!(modals.len(), 1, "{name}");
            let modal = &modals[0];
            assert_eq!(attr(modal, "data-bs-backdrop").as_deref(), Some("static"));
            assert_eq!(attr(modal, "data-bs-keyboard"), None, "{name}");
            let title = by_id(&dom, &attr(modal, "aria-labelledby").expect("a label"));
            assert!(inside(&title, modal), "{name}");
            let forms = elements(&dom, "form");
            assert_eq!(forms.len(), 1, "{name}");
            assert!(attr(&forms[0], attribute).is_some(), "{name}");
            assert_eq!(attr(&forms[0], "hx-swap").as_deref(), Some("none"));
            assert_eq!(attr(&forms[0], "data-dialog-step").as_deref(), Some("form"));
            let cancel: Vec<Node> = cancels(&dom)
                .into_iter()
                .filter(|c| inside(c, &forms[0]))
                .collect();
            assert_eq!(cancel.len(), 1, "{name}");
            assert_eq!(
                attr(&cancel[0], "data-bs-dismiss").as_deref(),
                Some("modal")
            );
            // One error area per step, and one alert to clone.
            let steps = with_any_attr(&dom, "data-dialog-step");
            assert_eq!(with_any_attr(&dom, "data-error-box").len(), steps.len());
            for step in &steps {
                assert_eq!(with_attr_in(step, "data-error-box").len(), 1, "{name}");
            }
            assert_eq!(with_any_attr(&dom, "data-no-answer").len(), 1, "{name}");
        }
    }
}

/// FR-KBN-068: the configuration form carries the board it was opened with: `base`, its name and
/// the tags of its columns in order, apart from the `name` and `tag` fields that the user edits.
#[test]
fn fr_kbn_068_the_configuration_form_carries_its_base() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = board_config_dom(w);
        let form = &elements(&dom, "form")[0];
        let values = |name: &str| -> Vec<String> {
            let mut out = Vec::new();
            html::walk(form, &mut |n| {
                if attr(n, "name").as_deref() == Some(name) && !in_template(n) {
                    out.push(attr(n, "value").unwrap_or_default());
                }
            });
            out
        };
        let tags: Vec<String> = w
            .board
            .columns
            .iter()
            .filter_map(|c| c.kind.tag_id())
            .map(|t| t.get().to_string())
            .collect();
        assert_eq!(values("context"), ["board"]);
        assert_eq!(values("base"), ["1"]);
        assert_eq!(values("base_name"), [w.board.name.as_str()]);
        assert_eq!(values("base_tag"), tags);
        assert_eq!(values("tag"), tags);
    }
}

/// True when `node` is in the content of a `<template>` that offers a column.
fn in_template(node: &Node) -> bool {
    self_and_ancestors(node)
        .iter()
        .any(|n| html::tag(n).as_deref() == Some("li"))
        && !self_and_ancestors(node)
            .iter()
            .any(|n| attr(n, "data-tag-cols").is_some())
}

/// FR-KBN-069, FR-PLT-019: the deletion is confirmed in a second step of the same dialog, hidden
/// at first; its Cancel leads back to the form and dismisses nothing.
#[test]
fn fr_kbn_069_the_deletion_is_confirmed_inside_the_dialog() {
    let w = world(Variant::Typical);
    let dom = board_config_dom(w);
    let step = &with_attr(&dom, "data-dialog-step", "delete")[0];
    assert!(attr(step, "hidden").is_some());
    let open = with_attr(&dom, "data-dialog-show", "delete");
    assert_eq!(open.len(), 1);
    assert_eq!(text(&open[0]), "Delete this board");
    assert!(!inside(&open[0], step));
    let back = with_attr(&dom, "data-dialog-show", "form");
    assert_eq!(back.len(), 1);
    assert_eq!(text(&back[0]), "Cancel");
    assert_eq!(attr(&back[0], "data-bs-dismiss"), None);
    assert!(inside(&back[0], step));
    let delete = with_any_attr(&dom, "hx-delete");
    assert_eq!(delete.len(), 1);
    assert!(inside(&delete[0], step));
    assert_eq!(
        attr(&delete[0], "hx-delete").as_deref(),
        Some("/projects/demo/boards/1")
    );
}

/// FR-KBN-023 (architecture.md, Board page, Board configuration): each row of the column list, in
/// the form and in the template of an added column, holds its field, a handle and `Remove`, both
/// named after the tag (WCAG 2.2 SC 2.4.6, 4.1.2); no `Up` or `Down` button. The handle is
/// described by the hint of the list, and the dialog holds the live region of the places.
#[test]
fn the_rows_of_the_board_columns_have_a_handle_and_remove() {
    let w = world(Variant::Typical);
    let new = render(
        "board_new",
        &BoardNew {
            project: &w.project,
            tags: &w.new_board_tags,
            csrf_token: CSRF,
        },
    );
    for (name, dom) in [("board_config", board_config_dom(w)), ("board_new", new)] {
        let hint = by_id(&dom, "board-columns-hint");
        assert!(text(&hint).contains("arrow keys"), "{name}");
        let status = with_any_attr(&dom, "data-col-status");
        assert_eq!(status.len(), 1, "{name}");
        assert_eq!(attr(&status[0], "aria-live").as_deref(), Some("polite"));
        let mut tags = BTreeSet::new();
        for row in elements(&dom, "li") {
            let tag = attr(&row, "data-tag-name").expect("the tag of the row");
            let handles = with_attr_in(&row, "data-col-handle");
            assert_eq!(handles.len(), 1, "{name}: {tag}");
            assert_eq!(attr(&handles[0], "type").as_deref(), Some("button"));
            assert_eq!(
                attr(&handles[0], "aria-label"),
                Some(format!("Reorder {tag}"))
            );
            assert_eq!(
                attr(&handles[0], "aria-describedby").as_deref(),
                Some("board-columns-hint")
            );
            let actions = with_attr_in(&row, "data-col");
            assert_eq!(actions.len(), 1, "{name}: {tag}");
            assert_eq!(attr(&actions[0], "data-col").as_deref(), Some("del"));
            assert_eq!(
                attr(&actions[0], "aria-label"),
                Some(format!("Remove {tag}"))
            );
            assert_eq!(with_attr_in(&row, "name").len(), 1, "{name}: {tag}");
            tags.insert(tag);
        }
        assert_eq!(tags, set(&["bug", "priority::high", "frontend"]), "{name}");
    }
}

/// FR-PLT-016, FR-PLT-020: the Cancel of an always-visible add form and of the role form is a
/// reset (the rendered values come back), which `planner.js` extends to the messages and the
/// `data-clear` inputs.
#[test]
fn fr_plt_016_020_add_and_role_forms_reset() {
    let w = world(Variant::Typical);
    let resets = |name: &str, dom: &Dom, n: usize| {
        let found: Vec<Node> = cancels(dom).into_iter().filter(|c| !in_dialog(c)).collect();
        assert_eq!(found.len(), n, "{name}: Cancel count");
        for cancel in &found {
            assert_eq!(attr(cancel, "type").as_deref(), Some("reset"), "{name}");
            assert_eq!(
                attr(cancel, "data-cancel").as_deref(),
                Some("clear"),
                "{name}"
            );
        }
    };
    // The comment form of the item page (FR-VIEW-084).
    let dom = render(
        "comment_form",
        &t::comments::CommentForm {
            limit: None,
            project: &w.project,
            wiid: w.detail.item.id,
            drawer: false,
            csrf_token: CSRF,
        },
    );
    resets("comment_form", &dom, 1);
    // The role form (FR-PLT-020, FR-ACC-033): no submission on change; Save, and the Cancel of a
    // dialog; the role last saved is the one chosen.
    let dom = member_dialog_dom(w);
    let forms = elements(&dom, "form");
    assert_eq!(forms.len(), 1);
    assert_eq!(
        attr(&forms[0], "hx-trigger"),
        None,
        "FR-PLT-020: no hx-trigger"
    );
    let saves: Vec<Node> = elements(&dom, "button")
        .into_iter()
        .filter(|b| attr(b, "type").as_deref() == Some("submit"))
        .collect();
    assert_eq!(saves.len(), 1);
    assert_eq!(text(&saves[0]).trim(), "Save");
    let selected: Vec<Node> = elements(&dom, "option")
        .into_iter()
        .filter(|o| attr(o, "selected").is_some())
        .collect();
    assert_eq!(selected.len(), 1, "the role last saved is selected");
    assert_eq!(
        attr(&selected[0], "value").as_deref(),
        Some(w.member.role.as_str())
    );
}

/// FR-PLT-021: the photo form offers Upload and a Cancel that resets it, clearing the file
/// chosen.
#[test]
fn fr_plt_021_the_photo_form_resets_the_file() {
    let w = world(Variant::Typical);
    let dom = render(
        "photo",
        &PhotoFragment {
            profile: &w.profile,
            base: w.profile_path,
            csrf_token: CSRF,
            own: false,
        },
    );
    let found: Vec<Node> = cancels(&dom)
        .into_iter()
        .filter(|c| !in_dialog(c))
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(attr(&found[0], "type").as_deref(), Some("reset"));
    assert_eq!(attr(&found[0], "data-cancel").as_deref(), Some("clear"));
    let form = &elements(&dom, "form")[0];
    let file: Vec<Node> = elements(&dom, "input")
        .into_iter()
        .filter(|i| attr(i, "type").as_deref() == Some("file"))
        .collect();
    assert!(
        inside(&file[0], form),
        "the file input is reset with the form"
    );
    assert!(text(form).contains("Upload"));
}

/// FR-PLT-017: on the filter bars of the lists, the board and the Gantt chart, Cancel is a
/// reset: it gives back the values rendered from the URL's filter and sends no request.
#[test]
fn fr_plt_017_filter_bars_reset_to_the_url_filter() {
    let w = world(Variant::Maximal);
    let gantt = render(
        "gantt",
        &GanttPage {
            caller: &w.caller,
            project: &w.project,
            view: &w.gantt,
            options: &w.options,
            filters: w.gantt_filters,
        },
    );
    for (name, dom) in [
        ("wi_list", wi_list_dom(w)),
        (
            "sprints",
            sprints_dom(w, &w.project, &w.sprints, at(&w.sprints.page, None)),
        ),
        (
            "releases",
            releases_dom(w, &w.project, &w.releases, at(&w.releases.page, None)),
        ),
        ("board", board_dom(w)),
        ("gantt", gantt),
    ] {
        let filter: Vec<Node> = elements(&dom, "form")
            .into_iter()
            .filter(|f| attr(f, "method").as_deref() == Some("get"))
            .collect();
        assert_eq!(filter.len(), 1, "{name}: one filter bar");
        let found: Vec<Node> = cancels(&dom)
            .into_iter()
            .filter(|c| inside(c, &filter[0]))
            .collect();
        assert_eq!(found.len(), 1, "{name}: one Cancel");
        assert_eq!(attr(&found[0], "type").as_deref(), Some("reset"), "{name}");
        for a in CONTROL_ATTRS {
            assert_eq!(attr(&found[0], a), None, "{name}: Cancel carries {a}");
        }
        // Every select carries at most one rendered choice, the URL's filter (or none: Any).
        for select in elements(&dom, "select")
            .into_iter()
            .filter(|s| inside(s, &filter[0]))
        {
            let mut chosen = 0;
            html::walk(&select, &mut |n| {
                if html::tag(n).as_deref() == Some("option") && attr(n, "selected").is_some() {
                    chosen += 1;
                }
            });
            assert!(chosen <= 1, "{name}: {:?}", attr(&select, "id"));
        }
    }
}

/// Asserts the confirm step `confirm-<id>` (FR-PLT-018): a trigger button outside the dialog
/// opens it; the dialog, not danger-styled, holds the form `confirm-<id>-form` with the
/// request `(attribute, url)`, the confirm control labelled `action` that submits it, and a
/// Cancel that only dismisses the dialog; no form with that request sits outside a dialog.
fn assert_confirm_step(name: &str, dom: &Dom, id: &str, request: (&str, &str), action: &str) {
    let modal_id = format!("confirm-{id}");
    let triggers = with_attr(dom, "data-bs-target", &format!("#{modal_id}"));
    assert_eq!(triggers.len(), 1, "{name}: one trigger of #{modal_id}");
    assert_eq!(attr(&triggers[0], "type").as_deref(), Some("button"));
    assert_eq!(
        attr(&triggers[0], "data-bs-toggle").as_deref(),
        Some("modal")
    );
    assert!(
        !in_dialog(&triggers[0]),
        "{name}: trigger outside the dialog"
    );
    let modal = by_id(dom, &modal_id);
    let mut danger = false;
    html::walk(&modal, &mut |n| {
        danger |= attr(n, "class").is_some_and(|c| c.contains("danger"));
    });
    assert!(
        !danger,
        "{name}: a non-destructive action is not danger-styled"
    );
    let form = by_id(dom, &format!("{modal_id}-form"));
    assert_eq!(html::tag(&form).as_deref(), Some("form"));
    assert!(inside(&form, &modal), "{name}: the form is in the dialog");
    assert_eq!(attr(&form, request.0).as_deref(), Some(request.1), "{name}");
    let submits = with_attr(dom, "form", &format!("{modal_id}-form"));
    assert_eq!(submits.len(), 1, "{name}: one confirm control");
    assert_eq!(attr(&submits[0], "type").as_deref(), Some("submit"));
    assert_eq!(text(&submits[0]).trim(), action, "{name}: FR-PLT-012 label");
    assert!(inside(&submits[0], &modal));
    let dismiss: Vec<Node> = cancels(dom)
        .into_iter()
        .filter(|c| inside(c, &modal))
        .collect();
    assert_eq!(dismiss.len(), 1, "{name}: one Cancel in the dialog");
    assert_eq!(attr(&dismiss[0], "type").as_deref(), Some("button"));
    assert_eq!(
        attr(&dismiss[0], "data-bs-dismiss").as_deref(),
        Some("modal")
    );
    let outside = elements(dom, "form")
        .into_iter()
        .filter(|f| attr(f, request.0).as_deref() == Some(request.1) && !in_dialog(f))
        .count();
    assert_eq!(
        outside, 0,
        "{name}: the operation is reachable only from the dialog"
    );
}

/// FR-PLT-018: closing and reopening a Work Item, activating and closing a Sprint, releasing a
/// Release (with its `releaseddt`, FR-REL-013), granting administrator status, reactivating a
/// user and signing out each go through a confirm dialog; applying a tag does not.
#[test]
#[allow(clippy::too_many_lines, reason = "one block per confirmed operation")]
fn fr_plt_018_single_actions_go_through_a_confirm_dialog() {
    let w = world(Variant::Typical);
    let mut page = w.page.clone();
    page.panel.detail.can_close = true;
    page.panel.detail.can_reopen = true;
    let dom = item_dom(w, &w.project, &page);
    assert_confirm_step(
        "wi close",
        &dom,
        "workitem-close-10",
        ("hx-post", "/projects/demo/workitems/10/close"),
        "Close",
    );
    assert_confirm_step(
        "wi reopen",
        &dom,
        "workitem-reopen-10",
        ("hx-post", "/projects/demo/workitems/10/reopen"),
        "Reopen",
    );
    let mut view = w.sprint_view.clone();
    view.can_activate = true;
    view.can_close = true;
    let dom = render(
        "sprint",
        &SprintFragment {
            project: &w.project,
            view: &view,
            csrf_token: CSRF,
        },
    );
    assert_confirm_step(
        "sprint activate",
        &dom,
        "sprint-activate-3",
        ("hx-post", "/projects/demo/sprints/3/activate"),
        "Activate",
    );
    assert_confirm_step(
        "sprint close",
        &dom,
        "sprint-close-3",
        ("hx-post", "/projects/demo/sprints/3/close"),
        "Close",
    );
    let mut view = w.release_view.clone();
    view.can_release = true;
    let dom = render(
        "release",
        &ReleaseFragment {
            project: &w.project,
            view: &view,
            csrf_token: CSRF,
        },
    );
    assert_confirm_step(
        "release",
        &dom,
        "release-1",
        ("hx-post", "/projects/demo/releases/1/release"),
        "Release",
    );
    // FR-REL-013: the user enters the `releaseddt` in the dialog's form, with its label.
    let date = by_id(&dom, "release-date-1");
    assert_eq!(attr(&date, "type").as_deref(), Some("date"));
    assert_eq!(attr(&date, "name").as_deref(), Some("releaseddt"));
    assert!(inside(&date, &by_id(&dom, "confirm-release-1-form")));
    assert_eq!(with_attr(&dom, "for", "release-date-1").len(), 1);
    let mut view = w.admin_user.clone();
    view.can_grant_admin = true;
    view.can_reactivate = true;
    let dom = users_dom(w, &common::user_list(common::whole(vec![view])));
    assert_confirm_step(
        "make administrator",
        &dom,
        "admin-grant-3",
        ("hx-put", "/admin/users/3/admin"),
        "Make administrator",
    );
    assert_confirm_step(
        "reactivate",
        &dom,
        "user-reactivate-3",
        ("hx-post", "/admin/users/3/reactivate"),
        "Reactivate",
    );
    let dom = render("layout", &Layout { caller: &w.caller });
    assert_confirm_step(
        "sign out",
        &dom,
        "signout-session",
        ("action", "/auth/logout"),
        "Sign out",
    );
    // A tag is applied as soon as it is chosen (FR-VIEW-073).
    let dom = item_dom(w, &w.project, &w.page);
    assert!(!controls(&dom).iter().any(|c| c.contains("/tags/")));
}

/// FR-PLT-022: the consent page's refusal is its Cancel action, labelled `Cancel`, which still
/// refuses the request (`decision=deny`); `Refuse` is gone.
#[test]
fn fr_plt_022_the_consent_refusal_is_labelled_cancel() {
    let w = world(Variant::Typical);
    let out = render_buffer(&t::oauth::ConsentPage {
        view: &w.consent,
        csrf_token: CSRF,
    })
    .expect("render");
    let dom = html::parse("oauth_consent", &out);
    html::validate("oauth_consent", &dom, CSRF, &out);
    let found = cancels(&dom);
    assert_eq!(found.len(), 1);
    assert_eq!(attr(&found[0], "type").as_deref(), Some("submit"));
    assert_eq!(attr(&found[0], "name").as_deref(), Some("decision"));
    assert_eq!(attr(&found[0], "value").as_deref(), Some("deny"));
    assert!(!out.contains("Refuse"));
}

// ---------------------------------------------------------------------------------------------
// The board page of rmp #223 (testing.md, WEBSITE render tests, Board page)
// ---------------------------------------------------------------------------------------------

/// The visible text of the element `node`, without the visually hidden texts.
fn shown_text(node: &markup5ever_rcdom::Handle) -> String {
    fn down(node: &markup5ever_rcdom::Handle, out: &mut String) {
        if attr(node, "class").is_some_and(|c| c.split(' ').any(|c| c == "visually-hidden")) {
            return;
        }
        if let markup5ever_rcdom::NodeData::Text { contents } = &node.data {
            out.push_str(&contents.borrow());
        }
        for child in node.children.borrow().iter() {
            down(child, out);
        }
    }
    let mut out = String::new();
    down(node, &mut out);
    out
}

/// FR-KBN-035, FR-KBN-037: each column header shows its count, `n/limit` with a limit, red
/// (`text-danger`) with the stated "WIP limit exceeded" over the limit, hidden otherwise.
#[test]
fn fr_kbn_035_037_column_counts_and_wip_limits() {
    let w = world(Variant::Typical);
    let dom = board_dom(w);
    let counts = with_attr(&dom, "data-column-count", "");
    let shown: Vec<(String, bool, bool)> = counts
        .iter()
        .map(|c| {
            let hidden_text = with_attr_in(c, "data-wip-exceeded");
            (
                shown_text(c),
                attr(c, "class").is_some_and(|k| k.contains("text-danger")),
                hidden_text.iter().all(|h| attr(h, "hidden").is_none()),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("120".to_owned(), false, false),
            ("120/1".to_owned(), true, true),
            ("120/5".to_owned(), false, false),
            ("120".to_owned(), false, false),
        ]
    );
}

/// The descendants of `node` (itself included) carrying the attribute `name`.
fn with_attr_in(node: &markup5ever_rcdom::Handle, name: &str) -> Vec<markup5ever_rcdom::Handle> {
    let mut out = Vec::new();
    html::walk(node, &mut |n| {
        if attr(n, name).is_some() {
            out.push(n.clone());
        }
    });
    out
}

/// FR-KBN-040: a card with every element shows its Sprint and Release names, its `planend` red
/// and stated overdue, "Blocked by 2 open Issues", the child progress `1/3` and the assignee's
/// photo; a minimal card shows none of them and "No assignee".
#[test]
fn fr_kbn_040_card_contents() {
    let m = world(Variant::Maximal);
    let card = render(
        "card",
        &t::boards::CardFragment {
            project: &m.project,
            card: &m.card,
            board_id: m.board_view.id.get(),
            column_id: m.board_view.columns[0].id.get(),
            column_tag: ColumnTag::of(&m.board_view.columns[0]),
            filter: &m.board_view.filter,
            can_move: m.board_view.can_move,
        },
    );
    let all = text(card.root());
    for part in [
        "Sprint",
        "Release",
        " overdue",
        "Blocked by 2 open Issues",
        "Children closed",
        "1/3",
    ] {
        assert!(all.contains(part), "{part}: {all}");
    }
    let base = format!("/projects/{}", m.project.name.as_str());
    let links = strings(&card);
    assert!(links.contains(&format!("{base}/sprints/3")), "{links:?}");
    assert!(links.contains(&format!("{base}/releases/2")), "{links:?}");
    assert!(links.contains(&"background-image:url(/users/1/photo)".to_owned()));
    assert_eq!(
        with_class(&card, "text-danger").len(),
        2,
        "overdue and blocked"
    );
    // The minimal card.
    let e = world(Variant::Empty);
    let card = render(
        "card",
        &t::boards::CardFragment {
            project: &e.project,
            card: &e.card,
            board_id: e.board_view.id.get(),
            column_id: e.board_view.columns[0].id.get(),
            column_tag: ColumnTag::of(&e.board_view.columns[0]),
            filter: &e.board_view.filter,
            can_move: e.board_view.can_move,
        },
    );
    let all = text(card.root());
    for part in [
        "Sprint",
        "Release",
        "Planned end",
        "Blocked",
        "Children",
        "avatar",
    ] {
        assert!(!all.contains(part), "{part}: {all}");
    }
    assert!(all.contains("No assignee"), "{all}");
    assert_eq!(with_class(&card, "avatar").len(), 0);
}

/// The columns of the board page `dom`, in board order: `(column, title element)`.
fn board_columns(dom: &Dom) -> Vec<(Node, Node)> {
    with_class(dom, "board-column")
        .into_iter()
        .map(|column| {
            let mut title = None;
            html::walk(&column, &mut |n| {
                if attr(n, "class").as_deref() == Some("board-column-title") {
                    title = Some(n.clone());
                }
            });
            (column, title.expect("a column title"))
        })
        .collect()
}

/// FR-KBN-065: the titles are `Open`, the `name` of a simple tag or the `value` of a scoped one,
/// and `Closed`, each with a capital first letter when it has one, and each the text of the title
/// alone, without a pill; the header fragment (the response to a WIP limit change) gives the
/// same; the coloured top border stays.
#[test]
fn fr_kbn_065_column_titles_are_plain_text() {
    let w = world(Variant::Typical);
    let dom = board_dom(w);
    let columns = board_columns(&dom);
    let titles: Vec<String> = columns.iter().map(|(_, title)| text(title)).collect();
    assert_eq!(titles, ["Open", "Bug", "High", "Closed"]);
    for (_, title) in &columns {
        assert!(element_children(title).is_empty(), "{}", text(title));
    }
    let borders: Vec<bool> = columns
        .iter()
        .map(|(column, _)| {
            attr(column, "style").is_some_and(|s| s.starts_with("border-top:4px solid #"))
        })
        .collect();
    assert_eq!(borders, [false, true, true, false]);
    for (column, want) in w.board_view.columns.iter().zip(&titles) {
        let header = render(
            "column_header",
            &t::boards::ColumnHeader {
                project: &w.project,
                board_id: w.board_view.id.get(),
                column,
            },
        );
        let title = with_class(&header, "board-column-title");
        assert_eq!(text(&title[0]), *want);
        assert!(element_children(&title[0]).is_empty(), "{want}");
        assert!(with_class(&header, "planner-tag").is_empty(), "{want}");
    }
    // The first character alone changes, and only a letter.
    for (name, value, want) in [
        ("in-progress", None, "In-progress"),
        ("2nd-line", None, "2nd-line"),
        ("_triage", None, "_triage"),
        ("priority", Some("1-critical"), "1-critical"),
        ("status", Some("review"), "Review"),
        ("type", Some("review"), "Review"),
    ] {
        let mut column = w.board_view.columns[1].clone();
        column.tag = Some(common::tag(1, name, value, None, None));
        let header = render(
            "column_header",
            &t::boards::ColumnHeader {
                project: &w.project,
                board_id: w.board_view.id.get(),
                column: &column,
            },
        );
        assert_eq!(text(&with_class(&header, "board-column-title")[0]), want);
    }
}

/// The tags row of each card in `node`: `(row shown, tags shown, tags hidden)`.
fn card_tags(node: &Node) -> Vec<(bool, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    html::walk(node, &mut |n| {
        if attr(n, "class").as_deref() == Some("board-card-tags") {
            let (hidden, shown): (Vec<Node>, Vec<Node>) = with_attr_in(n, "data-card-tag")
                .into_iter()
                .partition(|a| attr(a, "hidden").is_some());
            out.push((
                attr(n, "hidden").is_none(),
                shown.iter().map(text).collect(),
                hidden.iter().map(text).collect(),
            ));
        }
    });
    out
}

/// FR-KBN-040: on the board page, a card in a tag column hides the tag of that column and shows
/// the others, those of other columns included; a card with no other tag hides the row; the
/// cards of `open` and `closed` show every tag. The out-of-band body of a drawer write, one for
/// every column, shows every tag.
#[test]
fn fr_kbn_040_a_card_hides_the_tag_of_its_own_column() {
    let w = world(Variant::Typical);
    let tags = &w.tag_options.tags;
    let mut view = w.board_view.clone();
    for column in &mut view.columns {
        // Every tag, the tag `bug` alone, none.
        let mut cards = vec![w.card.clone(), w.card.clone(), w.card.clone()];
        cards[0].tags.clone_from(tags);
        cards[1].tags = vec![tags[0].clone()];
        cards[2].tags = Vec::new();
        column.cards.items = cards;
    }
    let dom = render(
        "board",
        &BoardPage {
            caller: &w.caller,
            project: &w.project,
            board: &view,
        },
    );
    let list = |l: &[&str]| -> Vec<String> { l.iter().map(|s| (*s).to_owned()).collect() };
    let (bug, high, front) = ("bug", "priority::high", "frontend");
    let every = vec![
        (true, list(&[bug, high, front]), list(&[])),
        (true, list(&[bug]), list(&[])),
        (false, list(&[]), list(&[])),
    ];
    let got: Vec<_> = board_columns(&dom)
        .iter()
        .map(|(column, _)| card_tags(column))
        .collect();
    assert_eq!(
        got,
        [
            every.clone(),
            vec![
                (true, list(&[high, front]), list(&[bug])),
                (false, list(&[]), list(&[bug])),
                (false, list(&[]), list(&[])),
            ],
            vec![
                (true, list(&[bug, front]), list(&[high])),
                (true, list(&[bug]), list(&[])),
                (false, list(&[]), list(&[])),
            ],
            every,
        ]
    );
    let body = render(
        "card_body",
        &t::boards::CardBody {
            project: &w.project,
            board_id: view.id.get(),
            body_column: None,
            column_tag: ColumnTag::default(),
            card: &view.columns[1].cards.items[0],
            filter: &view.filter,
            oob: true,
        },
    );
    assert_eq!(
        card_tags(body.root()),
        [(true, list(&[bug, high, front]), list(&[]))]
    );
}

/// FR-KBN-019, FR-KBN-035, FR-KBN-037, FR-KBN-040, FR-KBN-050 (architecture.md, Board page,
/// Move): the answer to a card move holds, per column of the board, the count as its header has
/// it, the end line of a list that is not empty, and, in the columns that show the card, the card
/// as the board page renders it there, the tag of the column hidden, after the card named.
#[test]
fn the_answer_to_a_move_is_what_the_board_page_would_show() {
    let w = world(Variant::Typical);
    let mut view = w.board_view.clone();
    for column in &mut view.columns {
        column.cards.items = vec![w.card.clone()];
    }
    let page = render(
        "board",
        &BoardPage {
            caller: &w.caller,
            project: &w.project,
            board: &view,
        },
    );
    let markup = |node: &Node| {
        let mut elements = Vec::new();
        html::walk(node, &mut |n| elements.push((html::tag(n), html::attrs(n))));
        (elements, text(node))
    };
    let answer = |places: &CardPlacesView| {
        render(
            "card_places",
            &t::boards::CardPlaces {
                project: &w.project,
                board_id: view.id.get(),
                places,
            },
        )
    };
    let dom = answer(&w.places);
    let sections = elements(&dom, "section");
    let columns = board_columns(&page);
    assert_eq!(sections.len(), columns.len());
    let after: Vec<Option<String>> = sections
        .iter()
        .map(|s| {
            with_attr_in(s, "data-after")
                .first()
                .map(|list| attr(list, "data-after").unwrap_or_default())
        })
        .collect();
    assert_eq!(
        after,
        [None, Some(String::new()), Some("7".to_owned()), None]
    );
    for ((section, (column, _)), after) in sections.iter().zip(&columns).zip(&after) {
        assert_eq!(
            attr(section, "data-column-id"),
            attr(column, "data-column-id")
        );
        let over = |node: &Node| {
            attr(node, "class").is_some_and(|c| c.split(' ').any(|c| c == "is-wip-exceeded"))
        };
        assert_eq!(over(section), over(column));
        let count = |node: &Node| markup(&with_attr_in(node, "data-column-count")[0]);
        assert_eq!(count(section), count(column));
        let card = |node: &Node| -> Vec<_> {
            with_attr_in(node, "data-panel-url")
                .iter()
                .map(markup)
                .collect()
        };
        if after.is_some() {
            assert_eq!(card(section), card(column));
        } else {
            assert_eq!(card(section), []);
        }
    }
    assert_eq!(
        with_class(&dom, "board-cards-end").len(),
        sections.len(),
        "every column has cards"
    );
    let mut empty = w.places.clone();
    for column in &mut empty.columns {
        column.count = 0;
        column.place = None;
    }
    let dom = answer(&empty);
    assert!(with_class(&dom, "board-cards-end").is_empty());
    assert!(with_any_attr(&dom, "data-panel-url").is_empty());
}

/// FR-KBN-050 (architecture.md, Board page): a column page that more cards follow ends with
/// a pager that loads them, by offset, on click and when revealed, its button kept; the last page
/// has none. The drawer
/// container of the layout is an offcanvas without backdrop and with page scrolling
/// (FR-KBN-044), named by its own label, with its error box and what it shows while a Work Item
/// loads or when it cannot be loaded (FR-KBN-081).
#[test]
fn fr_kbn_044_050_pager_and_drawer_container() {
    let w = world(Variant::Typical);
    let pager = |page: &planner_business_contracts::dto::ResultPage<_>| {
        render(
            "column_cards",
            &t::boards::ColumnCards {
                project: &w.project,
                board_id: w.board_view.id.get(),
                column_id: w.board_view.columns[0].id.get(),
                column_tag: ColumnTag::of(&w.board_view.columns[0]),
                page,
                filter: &w.board_view.filter,
                following: false,
                can_move: w.board_view.can_move,
            },
        )
    };
    let dom = pager(&w.column_cards);
    let buttons = with_attr(&dom, "hx-trigger", "click, revealed");
    assert_eq!(buttons.len(), 1);
    assert_eq!(html::tag(&buttons[0]).as_deref(), Some("button"));
    assert!(text(&buttons[0]).contains("Load more"));
    let shown = w.column_cards.items.len();
    assert_eq!(
        attr(&buttons[0], "hx-vals"),
        Some(format!(r#"{{"offset": "{shown}"}}"#))
    );
    let mut next = w.column_cards.clone();
    (next.offset, next.total) = (50, 200);
    let next = pager(&next);
    assert_eq!(
        attr(
            &with_attr(&next, "hx-trigger", "click, revealed")[0],
            "hx-vals"
        ),
        Some(format!(r#"{{"offset": "{}"}}"#, 50 + shown))
    );
    let mut last = w.column_cards.clone();
    last.total = u32::try_from(shown).expect("total");
    assert!(with_attr(&pager(&last), "hx-trigger", "click, revealed").is_empty());
    let layout = render("layout", &Layout { caller: &w.caller });
    let drawer = with_attr(&layout, "id", "wi-panel");
    assert_eq!(drawer.len(), 1);
    assert_eq!(attr(&drawer[0], "data-bs-scroll").as_deref(), Some("true"));
    assert_eq!(
        attr(&drawer[0], "data-bs-backdrop").as_deref(),
        Some("false")
    );
    assert!(attr(&drawer[0], "class").is_some_and(|c| c.contains("offcanvas-end")));
    assert_eq!(attr(&drawer[0], "aria-label").as_deref(), Some("Work Item"));
    assert_eq!(attr(&drawer[0], "aria-labelledby"), None);
    for name in [
        "data-panel-head",
        "data-error-box",
        "data-panel-body",
        "data-panel-loading",
        "data-panel-failed",
        "data-panel-failed-text",
        "data-panel-retry",
        "data-no-answer",
    ] {
        assert_eq!(with_any_attr(&layout, name).len(), 1, "{name}");
    }
    for name in ["data-panel-loading", "data-panel-failed", "data-no-answer"] {
        let template = &with_any_attr(&layout, name)[0];
        assert_eq!(html::tag(template).as_deref(), Some("template"), "{name}");
        assert!(inside(template, &drawer[0]), "{name}");
    }
    assert_eq!(
        text(&with_any_attr(&layout, "data-panel-retry")[0]),
        "Try again"
    );
    // The drafts are kept per user (FR-KBN-078).
    assert_eq!(
        attr(&elements(&layout, "body")[0], "data-user"),
        Some(w.caller.user.id.get().to_string())
    );
}

/// FR-KBN-078: the question asked before text that cannot be kept as a draft is lost is a dialog
/// outside the drawer; one control dismisses it, the other goes on, and neither sends a request.
#[test]
fn fr_kbn_078_the_discard_question() {
    let w = world(Variant::Typical);
    let dom = render("layout", &Layout { caller: &w.caller });
    let modal = by_id(&dom, "confirm-panel-discard");
    assert!(attr(&modal, "data-panel-discard").is_some());
    assert!(!inside(&modal, &by_id(&dom, "wi-panel")));
    let shown = text(&modal);
    for want in [
        "Discard unsaved text?",
        "This browser could not keep a draft. The text you did not save will be lost.",
    ] {
        assert!(shown.contains(want), "{want}: {shown}");
    }
    let confirm = with_any_attr(&dom, "data-panel-discard-confirm");
    assert_eq!(confirm.len(), 1);
    assert_eq!(text(&confirm[0]), "Discard");
    assert_eq!(attr(&confirm[0], "type").as_deref(), Some("button"));
    let mut keep = 0;
    html::walk(&modal, &mut |n| {
        assert_ne!(html::tag(n).as_deref(), Some("form"));
        keep += usize::from(
            text(n) == "Keep editing" && attr(n, "data-bs-dismiss").as_deref() == Some("modal"),
        );
    });
    assert_eq!(keep, 1);
}

// ---------------------------------------------------------------------------------------------
// The board drawer (FR-KBN-073 to FR-KBN-078, FR-CMT-015, FR-PLT-031)
// ---------------------------------------------------------------------------------------------

/// The fields of the drawer, in the order of FR-KBN-073 and FR-KBN-075.
fn panel_fields() -> impl Iterator<Item = PanelSection> {
    PanelSection::FIELDS
        .into_iter()
        .chain(PanelSection::DETAILS)
}

fn panel_dom(w: &World) -> Dom {
    render(
        "wi_panel",
        &WorkItemPanel {
            project: &w.project,
            view: &w.panel,
            choices: common::panel_choices(w),
            csrf_token: CSRF,
        },
    )
}

fn panel_main_dom(w: &World, edit: bool) -> Dom {
    render(
        "wi_panel_main",
        &WorkItemPanelMain {
            project: &w.project,
            view: &w.panel,
            edit,
            place: PanelPlace::Drawer,
            csrf_token: CSRF,
        },
    )
}

fn panel_field_dom(w: &World, section: PanelSection, edit: bool) -> Dom {
    render(
        "wi_panel_field",
        &WorkItemPanelField {
            project: &w.project,
            view: &w.panel,
            section,
            edit,
            oob_parent: false,
            place: PanelPlace::Drawer,
            choices: common::panel_choices(w),
            csrf_token: CSRF,
        },
    )
}

/// The text of the value of the field `section`, white space collapsed.
fn panel_value(dom: &Dom, section: PanelSection) -> String {
    let row = by_id(dom, &format!("wi-panel-{}", section.as_str()));
    let value = with_class(dom, "wi-panel-value")
        .into_iter()
        .find(|n| inside(n, &row))
        .expect("the value of the field");
    words(&value)
}

/// FR-KBN-073: the content in its order, the title once, the header out of band; "More details" is
/// closed and holds the planned start, the start and the parent (FR-KBN-075).
#[test]
fn fr_kbn_073_075_the_content_of_the_drawer() {
    let w = world(Variant::Typical);
    let dom = panel_dom(w);
    let ids: Vec<String> = live_elements(&dom)
        .iter()
        .filter_map(|n| attr(n, "id"))
        .filter(|id| {
            matches!(
                id.as_str(),
                "wi-panel-head"
                    | "wi-panel-parent-link"
                    | "wi-panel-main"
                    | "wi-panel-name"
                    | "comments"
            ) || panel_fields().any(|s| *id == format!("wi-panel-{}", s.as_str()))
        })
        .collect();
    assert_eq!(
        ids,
        [
            "wi-panel-head",
            "wi-panel-parent-link",
            "wi-panel-main",
            "wi-panel-name",
            "wi-panel-assignee",
            "wi-panel-tags",
            "wi-panel-planend",
            "wi-panel-sprint",
            "wi-panel-release",
            "wi-panel-planstart",
            "wi-panel-starteddt",
            "wi-panel-parent",
            "comments",
        ]
    );
    let title = w.detail.item.title.as_str();
    assert_eq!(
        strings(&dom).iter().filter(|s| s.contains(title)).count(),
        1
    );
    assert_eq!(text(&by_id(&dom, "wi-panel-name")), title);
    let head = by_id(&dom, "wi-panel-head");
    assert_eq!(attr(&head, "hx-swap-oob").as_deref(), Some("innerHTML"));
    assert!(
        words(&head).starts_with("feature #10 Open the item page"),
        "{}",
        words(&head)
    );
    let parent = by_id(&dom, "wi-panel-parent-link");
    assert_eq!(words(&parent), "Identity and access #2");
    let details = elements(&dom, "details");
    assert_eq!(details.len(), 1);
    assert_eq!(attr(&details[0], "open"), None);
    for section in panel_fields() {
        let row = by_id(&dom, &format!("wi-panel-{}", section.as_str()));
        assert_eq!(
            inside(&row, &details[0]),
            PanelSection::DETAILS.contains(&section),
            "{section:?}"
        );
    }
    // The child progress is one link to the item page (FR-KBN-073).
    let item = with_attr(&dom, "href", "/projects/demo/workitems/10");
    assert!(item.iter().any(|a| text(a) == "1/3 children closed"));
    // The open item: Close, no Reopen; Delete in the menu, asked in a dialog without a token.
    assert_eq!(
        words(&by_id(&dom, "wi-panel-main"))
            .matches("Reopen")
            .count(),
        0
    );
    let delete = by_id(&dom, "confirm-workitem-delete-10-form");
    assert_eq!(
        attr(&delete, "hx-delete").as_deref(),
        Some("/projects/demo/workitems/10?drawer=1")
    );
    assert_eq!(attr(&delete, "hx-swap").as_deref(), Some("none"));
    assert!(attr(&delete, "data-panel-delete").is_some());
    assert_confirm_step(
        "drawer close",
        &panel_main_dom(w, false),
        "workitem-close-10",
        ("hx-post", "/projects/demo/workitems/10/close"),
        "Close",
    );
    // No control of the blocking links (FR-KBN-074).
    assert!(!controls(&dom).iter().any(|c| c.contains("/blocks/")));
}

/// FR-KBN-074: names, never an id alone; `None` for a field without a value; the parent, the
/// notice and the child progress are absent when there is nothing to show.
#[test]
fn fr_kbn_074_names_none_and_the_notice() {
    let e = world(Variant::Empty);
    let dom = panel_dom(e);
    for section in panel_fields() {
        assert_eq!(panel_value(&dom, section), "None", "{section:?}");
    }
    assert_eq!(text(&by_id(&dom, "wi-panel-parent-link")), "");
    assert!(with_class(&dom, "alert").is_empty());
    assert!(!text(dom.root()).contains("children closed"));
    // A viewer gets the names as text.
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = false;
    let field = |section| {
        let dom = render(
            "wi_panel_field",
            &WorkItemPanelField {
                project: &project,
                view: &w.panel,
                section,
                edit: false,
                oob_parent: false,
                place: PanelPlace::Drawer,
                choices: None,
                csrf_token: CSRF,
            },
        );
        panel_value(&dom, section)
    };
    assert_eq!(
        panel_fields().map(field).collect::<Vec<_>>(),
        [
            "Ana Silva",
            "bug",
            "2026-12-12",
            "None",
            "1.0.0",
            "2026-12-01",
            "2026-12-01 09:00:00 UTC",
            "Identity and access #2",
        ]
    );
    // The notice, in the read view and in the edit form, links to the item page.
    let mut view = w.panel.clone();
    for (open, want) in [
        (0, None),
        (1, Some("Blocked by 1 open Issue")),
        (2, Some("Blocked by 2 open Issues")),
    ] {
        view.open_blockers = open;
        for edit in [false, true] {
            let dom = render(
                "wi_panel_main",
                &WorkItemPanelMain {
                    project: &w.project,
                    view: &view,
                    edit,
                    place: PanelPlace::Drawer,
                    csrf_token: CSRF,
                },
            );
            let notice = with_class(&dom, "alert-link");
            assert_eq!(notice.first().map(text).as_deref(), want, "{open} {edit}");
            if let Some(link) = notice.first() {
                assert_eq!(
                    attr(link, "href").as_deref(),
                    Some("/projects/demo/workitems/10")
                );
            }
        }
    }
}

/// FR-KBN-073: a viewer is offered no control: no form, no request but the load of the comments,
/// no menu, no list of choices.
#[test]
fn fr_kbn_073_a_viewer_gets_no_control() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = false;
    let mut view = w.panel.clone();
    view.detail.can_close = false;
    let dom = render(
        "wi_panel",
        &WorkItemPanel {
            project: &project,
            view: &view,
            choices: None,
            csrf_token: CSRF,
        },
    );
    assert_eq!(
        controls(&dom),
        set(&["hx-get /projects/demo/workitems/10/comments"])
    );
    for name in ["form", "select", "input"] {
        assert!(elements(&dom, name).is_empty(), "{name}");
    }
    for class in ["dropdown", "modal"] {
        assert!(with_class(&dom, class).is_empty(), "{class}");
    }
    assert!(with_any_attr(&dom, "data-tags-toggle").is_empty());
}

/// FR-KBN-076: the assignee, the Sprint and the Release are selects that send themselves alone,
/// `None` first, with the stored value selected and in `data-saved`; an assignee who is no longer
/// assignable stays as an option.
#[test]
fn fr_kbn_076_the_selects_saved_on_the_choice() {
    let w = world(Variant::Typical);
    let dom = panel_dom(w);
    for (name, saved, options) in [
        (
            "assignee",
            "2",
            vec![
                opt("", "None", false),
                opt("2", "Ana Silva", true),
                opt("3", "Rui Costa", false),
            ],
        ),
        (
            "sprint",
            "",
            vec![
                opt("", "None", true),
                opt("3", "Sprint 3", false),
                opt("2", "Sprint 2", false),
            ],
        ),
        (
            "release",
            "1",
            vec![
                opt("", "None", false),
                opt("1", "1.0.0", true),
                opt("2", "0.9.0", false),
            ],
        ),
    ] {
        let id = format!("wi-panel-{name}-value");
        assert_eq!(select_options(&dom, &id), options, "{name}");
        let select = by_id(&dom, &id);
        for (key, want) in [
            ("name", name),
            ("data-autosave", ""),
            ("data-saved", saved),
            ("hx-patch", "/projects/demo/workitems/10"),
            ("hx-swap", "none"),
            ("hx-sync", "queue last"),
            ("hx-vals", r#"{"drawer":"1"}"#),
        ] {
            assert_eq!(attr(&select, key).as_deref(), Some(want), "{name}: {key}");
        }
        assert_eq!(with_attr(&dom, "for", &id).len(), 1, "{name}: its label");
        assert!(form_owner(&dom, &select).is_none(), "{name}: in no form");
    }
    let m = world(Variant::Maximal);
    assert_eq!(
        select_options(&panel_dom(m), "wi-panel-assignee-value"),
        [
            opt("", "None", false),
            opt("1", XSS, false),
            opt("9", "User #9 (not assignable)", true),
        ]
    );
}

/// LA36: each of the `lists` lists of tags of `dom` asks the server for its search, and gives the
/// script no text to compare.
fn assert_the_search_of_tags_is_the_servers(dom: &Dom, lists: usize) {
    let searches = with_any_attr(dom, "data-tags-search");
    assert_eq!(searches.len(), lists);
    for search in &searches {
        assert_eq!(
            attr(search, "data-url").as_deref(),
            Some("/projects/demo/tag-search")
        );
    }
    assert!(with_any_attr(dom, "data-tag-name").is_empty());
}

/// FR-KBN-076: the list of tags offers every tag of the project as a pill with a checkbox, those
/// applied checked; it is closed, has a search, and no tag asks for a confirmation (FR-PLT-018).
#[test]
fn fr_kbn_076_the_list_of_tags() {
    let w = world(Variant::Typical);
    let dom = panel_field_dom(w, PanelSection::Tags, false);
    let root = by_id(&dom, "wi-panel-tags");
    assert_eq!(attr(&root, "hx-sync").as_deref(), Some("queue all"));
    assert_eq!(words(&by_id(&dom, "wi-panel-tags-shown")), "bug");
    let toggle = with_any_attr(&dom, "data-tags-toggle");
    assert_eq!(attr(&toggle[0], "aria-expanded").as_deref(), Some("false"));
    assert_eq!(
        attr(&toggle[0], "aria-controls").as_deref(),
        Some("wi-panel-tags-list")
    );
    let list = by_id(&dom, "wi-panel-tags-list");
    assert!(attr(&list, "hidden").is_some());
    let search = with_any_attr(&dom, "data-tags-search");
    assert_eq!(attr(&search[0], "type").as_deref(), Some("search"));
    assert_the_search_of_tags_is_the_servers(&dom, 1);
    assert!(attr(&with_any_attr(&dom, "data-tags-empty")[0], "hidden").is_some());
    let rows: Vec<(String, String, String, bool)> = with_class(&dom, "form-check")
        .iter()
        .map(|label| {
            let input = with_any_attr(&dom, "data-tag-url")
                .into_iter()
                .find(|i| inside(i, label))
                .expect("a checkbox");
            assert_eq!(attr(&input, "type").as_deref(), Some("checkbox"));
            assert_eq!(attr(&input, "name"), None);
            (
                text(label),
                attr(&input, "value").expect("value"),
                attr(&input, "data-tag-url").expect("url"),
                attr(&input, "checked").is_some(),
            )
        })
        .collect();
    let row = |name: &str, id: &str, on: bool| {
        (
            name.to_owned(),
            id.to_owned(),
            format!("/projects/demo/workitems/10/tags/{id}"),
            on,
        )
    };
    assert_eq!(
        rows,
        [
            row("bug", "1", true),
            row("priority::high", "2", false),
            row("frontend", "3", false),
        ]
    );
    assert!(with_class(&dom, "modal").is_empty());
    let shown = render(
        "wi_panel_tags",
        &WorkItemPanelTags {
            tags: &w.tag_options.tags,
        },
    );
    let ids: Vec<String> = with_any_attr(&shown, "data-panel-tag")
        .iter()
        .filter_map(|n| attr(n, "data-panel-tag"))
        .collect();
    assert_eq!(ids, ["1", "2", "3"]);
}

/// A form of the drawer: its section, its render, and each field with the key of its control.
type PanelForm = (PanelSection, Dom, Vec<(&'static str, &'static str)>);

/// FR-KBN-077, FR-PLT-012, FR-PLT-014: each form edited in place replaces its section, sends its
/// own field alone, and its Cancel restores what it replaced; a refusal resolves to its control
/// (A18, Field to control), and the first field takes the focus (FR-KBN-082).
#[test]
fn fr_kbn_077_the_forms_edited_in_place() {
    for variant in Variant::ALL {
        let w = world(variant);
        let mut forms: Vec<PanelForm> = vec![(
            PanelSection::Main,
            panel_main_dom(w, true),
            vec![
                ("title", "#wi-panel-edit-title"),
                ("desc", "#wi-panel-edit-desc"),
            ],
        )];
        for (section, field, id) in [
            (PanelSection::PlanEnd, "planend", "#wi-panel-planend-value"),
            (
                PanelSection::PlanStart,
                "planstart",
                "#wi-panel-planstart-value",
            ),
            (
                PanelSection::Started,
                "starteddt",
                "#wi-panel-starteddt-value",
            ),
            (PanelSection::Parent, "parent", "#wi-panel-parent-value"),
        ] {
            forms.push((
                section,
                panel_field_dom(w, section, true),
                vec![(field, id)],
            ));
        }
        for (section, dom, fields) in &forms {
            let name = format!("{section:?} {}", variant.name());
            assert_form_cancel(&name, dom, true);
            let cases: Vec<(&str, Option<&str>)> = fields
                .iter()
                .map(|(field, id)| (*field, Some(*id)))
                .collect();
            family(
                &name,
                dom,
                ("hx-patch", "/workitems/"),
                &cases,
                &[("#wi-panel-edit-title", &["required"])],
            );
            let form = by_id(dom, &format!("wi-panel-{}", section.as_str()));
            assert_eq!(html::tag(&form).as_deref(), Some("form"), "{name}");
            assert_eq!(attr(&form, "hx-target").as_deref(), Some("this"), "{name}");
            assert_eq!(
                attr(&form, "hx-swap").as_deref(),
                Some("outerHTML"),
                "{name}"
            );
            let mut want: BTreeSet<String> = fields.iter().map(|(f, _)| (*f).to_owned()).collect();
            want.extend(set(&["csrf_token", "drawer", "section"]));
            if *section == PanelSection::Started {
                want.insert("starteddt_stored".to_owned());
            }
            let names: BTreeSet<String> = with_any_attr(dom, "name")
                .iter()
                .filter_map(|n| attr(n, "name"))
                .collect();
            assert_eq!(names, want, "{name}");
            let value = |field: &str| attr(&with_attr(dom, "name", field)[0], "value");
            assert_eq!(value("drawer").as_deref(), Some("1"), "{name}");
            assert_eq!(
                value("section").as_deref(),
                Some(section.as_str()),
                "{name}"
            );
            let focus = with_any_attr(dom, "data-edit-focus");
            assert_eq!(focus.len(), 1, "{name}");
            assert_eq!(control_key(&focus[0]), fields[0].1, "{name}");
        }
        // The form of the texts sends what changed and keeps a draft; the others do neither.
        let main = by_id(&forms[0].1, "wi-panel-main");
        assert!(attr(&main, "data-changed-only").is_some());
        assert_eq!(
            attr(&main, "data-draft"),
            Some(format!(
                "{}.{}.main",
                w.project.name.as_str(),
                w.panel.detail.item.id.get()
            ))
        );
        assert!(with_attr(&forms[0].1, "data-bs-toggle", "modal").is_empty());
        for (section, dom, _) in &forms[1..] {
            assert!(with_any_attr(dom, "data-draft").is_empty(), "{section:?}");
        }
    }
    // The read view of each has the button that loads its form in its place.
    let urls = controls(&panel_dom(world(Variant::Typical)));
    for section in ["main", "planend", "planstart", "starteddt", "parent"] {
        let url = format!("hx-get /projects/demo/workitems/10/panel/{section}?edit=1");
        assert!(urls.contains(&url), "{url}: {urls:?}");
    }
}

/// The drawer is part of a page that has the layout: no id of a panel fragment is on it, but that
/// of the header, which is swapped out of band; and no id is twice in one fragment.
#[test]
fn the_ids_of_the_drawer_are_unique_on_the_page() {
    for variant in Variant::ALL {
        let w = world(variant);
        let ids = |dom: &Dom| -> Vec<String> {
            let mut out: Vec<String> = with_any_attr(dom, "id")
                .iter()
                .filter_map(|n| attr(n, "id"))
                .collect();
            let all = out.len();
            out.sort();
            out.dedup();
            assert_eq!(out.len(), all, "{}: {out:?}", variant.name());
            out
        };
        let layout = ids(&render("layout", &Layout { caller: &w.caller }));
        let mut doms = vec![
            panel_dom(w),
            panel_main_dom(w, false),
            panel_main_dom(w, true),
        ];
        for section in panel_fields() {
            doms.push(panel_field_dom(w, section, false));
            if section.has_form() {
                doms.push(panel_field_dom(w, section, true));
            }
        }
        for dom in &doms {
            for id in ids(dom) {
                assert!(id == "wi-panel-head" || !layout.contains(&id), "#{id}");
            }
        }
    }
}

/// FR-CMT-015, FR-KBN-078, FR-VIEW-074, FR-VIEW-084: the form that creates a comment has `NOTE`
/// chosen and offers no empty type, in the drawer and on the item page, which share the drafts of
/// new and edited comments; the one of the item page, always there, takes no focus.
#[test]
fn fr_cmt_015_note_is_chosen_and_the_drafts_are_shared() {
    let w = world(Variant::Typical);
    for drawer in [false, true] {
        let form = render(
            "comment_form",
            &t::comments::CommentForm {
                limit: None,
                project: &w.project,
                wiid: w.detail.item.id,
                drawer,
                csrf_token: CSRF,
            },
        );
        let options = select_options(&form, "comment-kind");
        assert_eq!(options.len(), 15);
        let chosen: Vec<&str> = options
            .iter()
            .filter(|o| o.2)
            .map(|o| o.0.as_str())
            .collect();
        assert_eq!(chosen, ["NOTE"], "drawer {drawer}");
        let edit = render(
            "comment_edit",
            &t::comments::CommentEdit {
                project: &w.project,
                view: &w.comment_view,
                at: if drawer {
                    CommentsAt::Drawer {
                        page: 1,
                        limit: None,
                    }
                } else {
                    page_at()
                },
                csrf_token: CSRF,
            },
        );
        for (dom, key, focus) in [
            (&form, "demo.10.comment", drawer.then_some("#comment-kind")),
            (&edit, "demo.10.comment-1", Some("#comment-edit-1")),
        ] {
            let drafts: Vec<String> = elements(dom, "form")
                .iter()
                .filter_map(|f| attr(f, "data-draft"))
                .collect();
            assert_eq!(drafts, [key], "drawer {drawer}");
            let notes = with_any_attr(dom, "data-draft-note");
            assert_eq!(notes.len(), 1, "{key}");
            for note in &notes {
                assert!(attr(note, "hidden").is_some());
                assert!(text(note).starts_with("Unsaved draft"));
                let changed = &with_any_attr(dom, "data-draft-changed")[0];
                assert!(inside(changed, note) && attr(changed, "hidden").is_some());
            }
            let focused: Vec<String> = with_any_attr(dom, "data-edit-focus")
                .iter()
                .map(control_key)
                .collect();
            assert_eq!(focused, focus.into_iter().collect::<Vec<_>>(), "{key}");
        }
        // The place decides what the answer replaces.
        let form = &elements(&form, "form")[0];
        let target = if drawer { "#comments" } else { "#activity" };
        assert_eq!(attr(form, "hx-target").as_deref(), Some(target));
    }
}

/// FR-PLT-031, FR-KBN-073: the drawer of a Work Item without comments shows `No comments yet` and
/// no block; its form opens above the comments.
#[test]
fn fr_plt_031_the_comments_of_the_drawer() {
    let w = world(Variant::Typical);
    let empty = common::whole(Vec::new());
    for (page, none) in [(&empty, true), (&w.comments, false)] {
        let dom = render(
            "comments_drawer",
            &Comments {
                project: &w.project,
                wiid: w.detail.item.id,
                page,
                number: 1,
                limit: None,
            },
        );
        assert_eq!(blocks(&dom).len(), usize::from(!none));
        assert_eq!(text(dom.root()).contains("No comments yet"), none);
        assert_eq!(with_any_attr(&dom, "data-comment-new").len(), 1);
        let order: Vec<String> = live_elements(&dom)
            .iter()
            .filter_map(|n| attr(n, "id"))
            .filter(|id| id == "comment-form-slot" || id == "comment-list")
            .collect();
        let want: &[&str] = if none {
            &["comment-form-slot"]
        } else {
            &["comment-form-slot", "comment-list"]
        };
        assert_eq!(order, want);
    }
}

// ---------------------------------------------------------------------------------------------
// The Work Item list (FR-VIEW-049 to FR-VIEW-063)
// ---------------------------------------------------------------------------------------------

/// The filter of the tokens `tokens`, without free text.
fn filter_of(tokens: &[(FilterField, FilterValue)]) -> AppliedFilter {
    AppliedFilter {
        tokens: tokens
            .iter()
            .map(|(field, value)| common::token(*field, FilterOp::Is, vec![value.clone()]))
            .collect(),
        search: None,
    }
}

/// The token `state` `=` `state`.
const fn state_token(state: WorkItemState) -> (FilterField, FilterValue) {
    (FilterField::State, FilterValue::State(state))
}

/// The typical list under `filter`, with 12 open and 5 closed Work Items.
fn rows_under(filter: AppliedFilter) -> WorkItemRowsView {
    WorkItemRowsView {
        filter,
        open: 12,
        closed: 5,
        all: 17,
        ..world(Variant::Typical).wi_rows.clone()
    }
}

/// The row `row` as the list renders it, out of band with `oob`.
fn row_dom(row: &WorkItemRowView, oob: bool) -> Dom {
    let w = world(Variant::Typical);
    render(
        "wi_row_body",
        &WorkItemRowBody {
            project: &w.project,
            row,
            filter: &AppliedFilter::default(),
            order: None,
            limit: None,
            oob,
            place: RowPlace::LIST,
        },
    )
}

/// FR-VIEW-049, FR-VIEW-050: the page takes the whole window and has no page header; its heading
/// is there for assistive technology; the bar holds the state selector, the filter bar and the
/// order, in this order.
#[test]
fn fr_view_049_050_the_list_page() {
    for variant in Variant::ALL {
        let dom = wi_list_dom(world(variant));
        assert!(with_class(&dom, "page-header").is_empty());
        let headings = elements(&dom, "h1");
        assert_eq!(headings.len(), 1);
        assert_eq!(text(&headings[0]), "Work Items");
        assert_eq!(
            attr(&headings[0], "class").as_deref(),
            Some("visually-hidden")
        );
        let main = by_id(&dom, "content");
        assert!(
            with_class(&dom, "container-fluid")
                .iter()
                .any(|n| inside(n, &main))
        );
        let bar = &with_class(&dom, "wi-list-topbar")[0];
        let parts: Vec<Option<String>> = element_children(bar)
            .iter()
            .map(|n| attr(n, "class"))
            .collect();
        assert_eq!(
            parts,
            ["wi-list-states", "filter-bar", "btn-list"].map(|c| Some(c.to_owned()))
        );
        // Every id is unique on the page.
        let mut ids: Vec<String> = with_any_attr(&dom, "id")
            .iter()
            .filter_map(|n| attr(n, "id"))
            .collect();
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all, "{}", variant.name());
    }
}

/// FR-VIEW-052, FR-VIEW-054: each state link has its count and replaces the `state` token, the
/// other tokens and the order kept, the page dropped; the one of the filter applied is current.
#[test]
fn fr_view_052_the_state_selector() {
    let w = world(Variant::Typical);
    let list = "/projects/demo/workitems";
    let kind = (
        FilterField::Kind,
        FilterValue::Kind(planner_domain::enums::WorkItemKind::Task),
    );
    for (filter, order, current, hrefs) in [
        (
            filter_of(&[]),
            None,
            "All 17",
            ["?state=open", "?state=closed", ""],
        ),
        (
            filter_of(&[state_token(WorkItemState::Open)]),
            Some(ListOrder::Desc),
            "Open 12",
            [
                "?state=open&order=desc",
                "?state=closed&order=desc",
                "?order=desc",
            ],
        ),
        (
            filter_of(&[kind, state_token(WorkItemState::Closed)]),
            Some(ListOrder::Asc),
            "Closed 5",
            [
                "?kind=task&state=open&order=asc",
                "?kind=task&state=closed&order=asc",
                "?kind=task&order=asc",
            ],
        ),
    ] {
        let mut rows = rows_under(filter);
        rows.page = common::paged(rows.page.items, 120, 2);
        let dom = wi_rows_dom(w, &w.project, &rows, order);
        let nav = &with_any_attr(&dom, "data-wi-states")[0];
        assert_eq!(attr(nav, "aria-label").as_deref(), Some("State"));
        let links = element_children(nav);
        let texts: Vec<String> = links.iter().map(text).collect();
        assert_eq!(texts, ["Open 12", "Closed 5", "All 17"]);
        for (link, href) in links.iter().zip(hrefs) {
            assert_eq!(attr(link, "href"), Some(format!("{list}{href}")));
            let shown = text(link) == current;
            assert_eq!(
                attr(link, "aria-current").as_deref(),
                shown.then_some("page"),
                "{current}"
            );
            assert_eq!(
                attr(link, "class").as_deref(),
                Some(if shown { "btn active" } else { "btn" })
            );
        }
    }
}

/// FR-VIEW-053: the order control shows the order of the list and links to the other one, under
/// the same filter and at the first page; its name states both.
#[test]
fn fr_view_053_the_order_control() {
    let w = world(Variant::Typical);
    for (order, shown, name, href) in [
        (
            None,
            "Oldest first",
            "Order: oldest first. Show newest first",
            "?state=open&order=desc",
        ),
        (
            Some(ListOrder::Asc),
            "Oldest first",
            "Order: oldest first. Show newest first",
            "?state=open&order=desc",
        ),
        (
            Some(ListOrder::Desc),
            "Newest first",
            "Order: newest first. Show oldest first",
            "?state=open&order=asc",
        ),
    ] {
        let mut rows = rows_under(filter_of(&[state_token(WorkItemState::Open)]));
        rows.page = common::paged(rows.page.items, 120, 2);
        let dom = wi_rows_dom(w, &w.project, &rows, order);
        let control = &with_any_attr(&dom, "data-wi-order")[0];
        assert_eq!(text(control), shown);
        assert_eq!(attr(control, "aria-label").as_deref(), Some(name));
        assert_eq!(
            attr(control, "href"),
            Some(format!("/projects/demo/workitems{href}"))
        );
    }
}

/// FR-VIEW-054, FR-VIEW-057, FR-PLT-040: the filter form, the remove links, Clear, the tag links of
/// the rows and the page links keep the order and the page size the address carries, and add none
/// when it carries none; the filter bar of a board has neither.
#[test]
fn fr_view_054_every_address_of_the_list_keeps_the_order() {
    let w = world(Variant::Typical);
    let mut rows = rows_under(filter_of(&[state_token(WorkItemState::Open)]));
    rows.page = common::paged(rows.page.items, 120, 1);
    let list = "/projects/demo/workitems";
    for (order, limit, suffix) in [
        (None, None, ""),
        (Some(ListOrder::Asc), None, "order=asc"),
        (Some(ListOrder::Desc), None, "order=desc"),
        (None, Some(50), "limit=50"),
        (Some(ListOrder::Desc), Some(50), "order=desc&limit=50"),
    ] {
        let place = t::pagination::ListAt {
            limit,
            ..at(&rows.page, order)
        };
        let dom = wi_rows_at(w, &w.project, &rows, place);
        let sized: Vec<Option<String>> = with_attr(&dom, "name", "limit")
            .iter()
            .map(|n| {
                assert!(inside(n, &with_any_attr(&dom, "data-filter-bar")[0]));
                attr(n, "value")
            })
            .collect();
        assert_eq!(sized, Vec::from_iter(limit.map(|l| Some(l.to_string()))));
        // The state selector and the order control.
        let kept = if limit.is_some() { "&limit=50" } else { "" };
        for link in element_children(&with_any_attr(&dom, "data-wi-states")[0]) {
            let href = attr(&link, "href").expect("an address");
            assert!(href.ends_with(suffix), "{href}");
        }
        let other = attr(&with_any_attr(&dom, "data-wi-order")[0], "href").expect("an address");
        let to = if order == Some(ListOrder::Desc) {
            "asc"
        } else {
            "desc"
        };
        assert_eq!(other, format!("{list}?state=open&order={to}{kept}"));
        // `Show all` of the list without a row.
        let mut none = rows.clone();
        none.empty = Some(planner_business_contracts::dto::EmptyList::Open);
        let empty = wi_rows_at(w, &w.project, &none, place);
        let all = &with_class(&empty, "empty-action")[0];
        let all = attr(&element_children(all)[0], "href").expect("an address");
        assert_eq!(all, with_suffix(list, suffix));
        let (first, more) = if suffix.is_empty() {
            (String::new(), String::new())
        } else {
            (format!("?{suffix}"), format!("&{suffix}"))
        };
        let form = with_any_attr(&dom, "data-filter-bar");
        assert_eq!(attr(&form[0], "action").as_deref(), Some(list));
        let hidden: Vec<Option<String>> = with_attr(&dom, "name", "order")
            .iter()
            .map(|n| {
                assert!(inside(n, &form[0]));
                attr(n, "value")
            })
            .collect();
        assert_eq!(
            hidden,
            Vec::from_iter(order.map(|o| Some(o.as_param().to_owned())))
        );
        let clear = with_attr(&dom, "aria-label", "Clear filter");
        assert_eq!(attr(&clear[0], "href"), Some(format!("{list}{first}")));
        assert_eq!(pills(&dom)[0].5, format!("{list}{first}"));
        let tags: Vec<Option<String>> = with_any_attr(&dom, "data-card-tag")
            .iter()
            .map(|n| attr(n, "href"))
            .collect();
        assert_eq!(
            tags,
            ["bug", "priority::high"].map(|tag| Some(format!("{list}?tag={tag}&state=open{more}")))
        );
        assert_eq!(
            blocks(&dom)[0].2[2].2,
            Some(format!("{list}?state=open{more}&page=2"))
        );
    }
    for name in ["order", "limit"] {
        assert!(with_attr(&board_dom(w), "name", name).is_empty(), "{name}");
    }
}

/// `path` with the query string `query`, when it is not empty.
fn with_suffix(path: &str, query: &str) -> String {
    if query.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{query}")
    }
}

/// FR-VIEW-056, FR-VIEW-058: a row shows the kind, the title linking to the item page, `#id`, the
/// Sprint, the overdue `planend`, the tags, the open blockers and the assignee with their photo;
/// it is focusable, named by its title, and gives the address of its drawer.
#[test]
fn fr_view_056_a_row_shows_the_main_fields() {
    let w = world(Variant::Typical);
    let dom = wi_list_dom(w);
    let list = by_id(&dom, "wi-rows");
    let rows = element_children(&list);
    assert_eq!(rows.len(), 3);
    for (row, id) in rows.iter().zip(["10", "11", "12"]) {
        assert_eq!(html::tag(row).as_deref(), Some("li"));
        assert_eq!(attr(row, "data-wiid").as_deref(), Some(id));
        assert_eq!(attr(row, "tabindex").as_deref(), Some("0"));
        assert_eq!(
            attr(row, "data-panel-url"),
            Some(format!("/projects/demo/workitems/{id}/panel"))
        );
        let label = attr(row, "aria-labelledby").expect("a label");
        let title = by_id(&dom, &label);
        assert!(inside(&title, row));
        let links: Vec<Option<String>> = element_children(&title)
            .iter()
            .filter(|n| html::tag(n).as_deref() == Some("a"))
            .map(|n| attr(n, "href"))
            .collect();
        assert_eq!(links, [Some(format!("/projects/demo/workitems/{id}"))]);
    }
    let row = WorkItemRowView {
        sprint: w.wi_rows.page.items[1].sprint.clone(),
        ..w.wi_row.clone()
    };
    let dom = row_dom(&row, false);
    assert_eq!(
        text(&with_class(&dom, "wi-row-title")[0]),
        "feature Sign-in with the identity provider"
    );
    let items: Vec<String> = with_class(&dom, "wi-row-item").iter().map(text).collect();
    assert_eq!(
        items,
        [
            "#10",
            "Sprint Sprint 2",
            "Planned end 2026-12-12 overdue",
            "Open Issues that block it: 2",
            "Assignee Ana Silva",
        ]
    );
    // The word is visible: colour alone does not tell an overdue date (WCAG 2.2, 1.4.1).
    let planend = &with_class(&dom, "wi-row-item")[2];
    assert_eq!(shown_text(planend), "2026-12-12 overdue");
    let mut on_time = row.clone();
    on_time.overdue = false;
    let on_time = row_dom(&on_time, false);
    assert_eq!(
        shown_text(&with_class(&on_time, "wi-row-item")[2]),
        "2026-12-12"
    );
    assert_eq!(with_attr(&dom, "href", "/projects/demo/sprints/2").len(), 1);
    assert_eq!(
        with_class(&dom, "text-danger").len(),
        2,
        "overdue and blocked"
    );
    let avatar = with_class(&dom, "avatar");
    assert_eq!(
        attr(&avatar[0], "style").as_deref(),
        Some("background-image:url(/users/2/photo)")
    );
    let tags: Vec<String> = with_any_attr(&dom, "data-card-tag")
        .iter()
        .map(text)
        .collect();
    assert_eq!(tags, ["bug", "priority::high"]);
    assert!(with_any_attr(&dom, "hx-swap-oob").is_empty());
}

/// FR-VIEW-056: an absent field is not shown, except the assignee, whose placeholder has a text;
/// a closed Work Item says so, and an open one does for assistive technology.
#[test]
fn fr_view_056_absent_fields_and_the_state() {
    let minimal = row_dom(&world(Variant::Empty).wi_row, false);
    let items: Vec<String> = with_class(&minimal, "wi-row-item")
        .iter()
        .map(text)
        .collect();
    assert_eq!(items, ["#1", "No assignee"]);
    for class in ["wi-row-tags", "text-danger", "avatar", "is-closed", "badge"] {
        assert!(with_class(&minimal, class).is_empty(), "{class}");
    }
    let placeholder = &with_class(&minimal, "wi-row-assignee")[0];
    let hidden = element_children(placeholder)
        .into_iter()
        .find(|n| text(n) == "No assignee")
        .expect("the text of the placeholder");
    assert_eq!(attr(&hidden, "class").as_deref(), Some("visually-hidden"));
    let state = |dom: &Dom| text(&element_children(&with_class(dom, "wi-row-meta")[0])[0]);
    assert_eq!(state(&minimal), "Open");
    let closed = row_dom(&world(Variant::Typical).wi_rows.page.items[2], false);
    assert_eq!(state(&closed), "Closed");
    assert_eq!(with_class(&closed, "is-closed").len(), 1);
    assert_eq!(with_class(&closed, "badge").len(), 1);
}

/// FR-VIEW-056 (decided by the user on 2026-12-27): the parent, the Release, `planstart`,
/// `starteddt`, `closeddt` and the child progress are not in a row.
#[test]
fn fr_view_056_a_row_leaves_the_other_fields_to_the_drawer() {
    let w = world(Variant::Typical);
    let item = common::Wi {
        parent: Some((7, planner_domain::enums::WorkItemKind::Epic)),
        planstart: Some(common::date(2026, 10, 1)),
        planend: Some(common::date(2026, 12, 12)),
        starteddt: Some(common::datetime_ms((2026, 10, 2), (9, 0, 0), 0)),
        closeddt: Some(common::datetime_ms((2026, 10, 3), (9, 0, 0), 0)),
        release: Some(8),
        ..common::Wi::minimal(20, "T")
    }
    .build();
    let row = WorkItemRowView {
        item,
        ..w.wi_row.clone()
    };
    let dom = row_dom(&row, false);
    let all = strings(&dom).join(" ");
    for absent in [
        "/workitems/7",
        "/releases/",
        "Release",
        "Parent",
        "Children",
        "2026-10-01",
        "2026-10-02",
        "2026-10-03",
        "ti-rocket",
        "ti-subtask",
    ] {
        assert!(!all.contains(absent), "{absent}: {all}");
    }
    assert!(all.contains("2026-12-12"), "{all}");
}

/// FR-VIEW-060: out of band, the body replaces that of the row, whose label it keeps.
#[test]
fn fr_view_060_the_body_of_a_row_out_of_band() {
    let w = world(Variant::Typical);
    let dom = row_dom(&w.wi_row, true);
    let body = &with_any_attr(&dom, "hx-swap-oob")[0];
    assert_eq!(
        attr(body, "hx-swap-oob").as_deref(),
        Some("outerHTML:.wi-row-body[data-wiid='10']")
    );
    assert_eq!(attr(body, "class").as_deref(), Some("wi-row-body"));
    assert!(inside(&by_id(&dom, "wi-row-10-title"), body));
}

/// FR-VIEW-062: what the list says without a row, by the filter and the counts; the pagination
/// block stays (FR-PLT-031). A new project says it has no Work Item at the address of the
/// navigation too (FR-VIEW-055).
#[test]
fn fr_view_062_the_empty_states() {
    let w = world(Variant::Typical);
    let open = || filter_of(&[state_token(WorkItemState::Open)]);
    let mut searched = open();
    searched.search = Some("x".to_owned());
    let (none, clear) = ("No Work Items match this filter", "Clear filter");
    let (yet, create) = ("No Work Items yet", "New Work Item");
    let cases = [
        (
            filter_of(&[]),
            (0, 0),
            EmptyList::Project,
            yet,
            create,
            None,
        ),
        (open(), (0, 0), EmptyList::Project, yet, create, None),
        (
            open(),
            (0, 5),
            EmptyList::Open,
            "No open Work Items",
            "Show all",
            Some("?order=desc"),
        ),
        (
            filter_of(&[state_token(WorkItemState::Closed)]),
            (0, 0),
            EmptyList::Filter,
            none,
            clear,
            Some("?order=desc"),
        ),
        (
            filter_of(&[state_token(WorkItemState::Closed)]),
            (5, 0),
            EmptyList::Filter,
            none,
            clear,
            Some("?order=desc"),
        ),
        (
            searched,
            (0, 5),
            EmptyList::Filter,
            none,
            clear,
            Some("?order=desc"),
        ),
        (
            filter_of(&[(
                FilterField::Kind,
                FilterValue::Kind(planner_domain::enums::WorkItemKind::Spike),
            )]),
            (0, 0),
            EmptyList::Filter,
            none,
            clear,
            Some("?order=desc"),
        ),
    ];
    for (filter, (open, closed), why, title, action, href) in cases {
        for can_write in [true, false] {
            let mut project = w.project.clone();
            project.can_write = can_write;
            let rows = WorkItemRowsView {
                page: common::whole(Vec::new()),
                filter: filter.clone(),
                open,
                closed,
                all: open + closed,
                empty: Some(why),
            };
            let dom = wi_rows_dom(w, &project, &rows, Some(ListOrder::Desc));
            let what = format!("{filter:?} {open} {closed} {can_write}");
            assert!(
                element_children(&by_id(&dom, "wi-rows")).is_empty(),
                "{what}"
            );
            let empty = with_any_attr(&dom, "data-wi-empty");
            assert_eq!(empty.len(), 1, "{what}");
            assert_eq!(text(&with_class(&dom, "empty-title")[0]), title, "{what}");
            let actions: Vec<Node> = with_class(&dom, "empty-action")
                .iter()
                .flat_map(element_children)
                .collect();
            if href.is_none() && !can_write {
                assert!(actions.is_empty(), "{what}: a viewer creates nothing");
            } else {
                assert_eq!(text(&actions[0]), action, "{what}");
                assert_eq!(
                    attr(&actions[0], "href"),
                    href.map(|q| format!("/projects/demo/workitems{q}")),
                    "{what}"
                );
            }
            assert_eq!(blocks(&dom).len(), 1, "{what}");
        }
    }
    assert!(with_any_attr(&wi_list_dom(w), "data-wi-empty").is_empty());
}

/// FR-VIEW-050, FR-VIEW-063: `New Work Item` opens the dialog slot of the page; a `viewer` has
/// neither.
#[test]
fn fr_view_063_only_a_writer_creates_from_the_list() {
    let w = world(Variant::Typical);
    for can_write in [true, false] {
        let mut project = w.project.clone();
        project.can_write = can_write;
        let dom = wi_rows_dom(w, &project, &w.wi_rows, None);
        let count = usize::from(can_write);
        assert_eq!(with_any_attr(&dom, "data-dialog-slot").len(), count);
        let create = with_attr(&dom, "hx-get", "/projects/demo/workitems/new");
        assert_eq!(create.len(), count);
        assert_eq!(text(dom.root()).contains("New Work Item"), can_write);
        for control in &create {
            assert_eq!(text(control), "New Work Item");
            assert_eq!(
                attr(control, "hx-target").as_deref(),
                Some("#wi-dialog-slot")
            );
        }
    }
}

/// FR-VIEW-063: the dialog offers every field of the create form and starts on the kind.
#[test]
fn fr_view_063_the_create_dialog_has_every_field() {
    let dom = wi_new_dom(world(Variant::Typical));
    let form = &elements(&dom, "form")[0];
    assert_eq!(
        attr(form, "hx-post").as_deref(),
        Some("/projects/demo/workitems")
    );
    let mut names: Vec<String> = with_any_attr(&dom, "name")
        .iter()
        .filter(|n| inside(n, form))
        .filter_map(|n| attr(n, "name"))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "assignee",
            "csrf_token",
            "desc",
            "kind",
            "parent",
            "planend",
            "planstart",
            "release",
            "sprint",
            "starteddt",
            "title",
        ]
    );
    let focus = with_any_attr(&dom, "data-dialog-focus");
    assert_eq!(attr(&focus[0], "name").as_deref(), Some("kind"));
}

// ---------------------------------------------------------------------------------------------
// The bulk edit of the list (FR-VIEW-090 to FR-VIEW-103)
// ---------------------------------------------------------------------------------------------

/// FR-VIEW-050, FR-VIEW-090: `Bulk edit` stands before `New Work Item` for a writer, hidden while
/// the list has no row; a viewer has neither it, nor the panel, nor a checkbox.
#[test]
fn fr_view_090_who_is_offered_the_bulk_edit() {
    for (variant, rows) in [(Variant::Typical, true), (Variant::Empty, false)] {
        let w = world(variant);
        for can_write in [true, false] {
            let mut project = w.project.clone();
            project.can_write = can_write;
            let dom = wi_rows_dom(w, &project, &w.wi_rows, None);
            let open = with_any_attr(&dom, "data-bulk-open");
            let count = usize::from(can_write);
            assert_eq!(open.len(), count);
            assert_eq!(with_any_attr(&dom, "data-wi-bulk").len(), count);
            assert_eq!(with_any_attr(&dom, "data-bulk-all").len(), count);
            assert_eq!(
                with_any_attr(&dom, "data-bulk-item").len(),
                count * w.wi_rows.page.items.len()
            );
            if can_write {
                assert_eq!(attr(&open[0], "hidden").is_none(), rows);
                let bar: Vec<String> =
                    element_children(&parent_of(&open[0]).expect("the buttons of the bar"))
                        .iter()
                        .map(words)
                        .collect();
                assert_eq!(bar[1..], ["Bulk edit", "New Work Item"]);
            }
        }
    }
}

/// FR-VIEW-091, FR-VIEW-092: each checkbox is named by the title, holds the id for the form of the
/// panel, and is outside the body of the row, which the rows of an item page share; the bar states
/// the total of the list and no selection; the panel starts hidden, with nothing to confirm.
#[test]
fn fr_view_091_the_checkboxes_and_the_panel() {
    let w = world(Variant::Maximal);
    let dom = wi_list_dom(w);
    let boxes = with_any_attr(&dom, "data-bulk-item");
    for (input, row) in boxes.iter().zip(&w.wi_rows.page.items) {
        assert_eq!(
            attr(input, "aria-label").as_deref(),
            Some(row.item.title.as_str())
        );
        assert_eq!(attr(input, "value"), Some(row.item.id.get().to_string()));
        assert_eq!(
            attr(input, "data-bulk-item").as_deref(),
            Some(row.item.kind().as_str())
        );
        assert_eq!(attr(input, "form").as_deref(), Some("wi-bulk-form"));
        assert_eq!(attr(input, "name").as_deref(), Some("wiid"));
        // The browser does not check it again on Back (FR-VIEW-094).
        assert_eq!(attr(input, "autocomplete").as_deref(), Some("off"));
        assert!(attr(input, "checked").is_none());
        assert!(
            !self_and_ancestors(input)
                .iter()
                .any(|n| attr(n, "class").is_some_and(|c| c.contains("wi-row-body")))
        );
    }
    let bar = &with_class(&dom, "wi-bulk-bar")[0];
    assert_eq!(
        words(bar),
        format!("Select all {} total · 0 selected", w.wi_rows.page.total)
    );
    let form = by_id(&dom, "wi-bulk-form");
    assert!(attr(&form, "hidden").is_some());
    assert_eq!(attr(&form, "aria-label").as_deref(), Some("Bulk edit"));
    assert_eq!(
        attr(&form, "hx-post"),
        Some(format!(
            "/projects/{}/workitems/bulk",
            w.project.name.as_str()
        ))
    );
    let cancel = &with_any_attr(&dom, "data-bulk-cancel")[0];
    assert!(inside(cancel, &form));
    for request in CONTROL_ATTRS {
        assert!(attr(cancel, request).is_none(), "{request}");
    }
    assert!(text(&form).contains("It is not known whether the changes were applied."));
    let mut project = w.project.clone();
    project.can_write = true;
    let page = item_dom(w, &project, &w.page);
    assert!(with_any_attr(&page, "data-bulk-item").is_empty());
}

/// FR-VIEW-095, FR-VIEW-096: the fields in their order, each starting on no change, which sends
/// nothing, with a choice that clears it where there is one; every one disabled at first; the kinds
/// state what they admit; each field that a refusal can name has its control.
#[test]
fn fr_view_095_096_the_fields_of_the_panel() {
    let w = world(Variant::Typical);
    let dom = render(
        "wi_bulk",
        &WorkItemBulk {
            project: &w.project,
            assignees: &w.assignee_options,
            options: &w.bulk_options,
            tags: &w.tag_options,
        },
    );
    let labels: Vec<String> = with_class(&dom, "form-label").iter().map(words).collect();
    assert_eq!(
        labels,
        [
            "State",
            "Assignee",
            "Add tags",
            "Remove tags",
            "Sprint",
            "Release",
            "Parent"
        ]
    );
    for (field, second) in [
        ("state", ("open", "Open")),
        ("assignee", ("none", "Unassigned")),
        ("sprint", ("none", "No Sprint")),
        ("release", ("none", "No Release")),
        ("parent", ("none", "No parent")),
    ] {
        let options = select_options(&dom, &format!("wi-bulk-{field}"));
        assert_eq!(options[0], opt("", "No change", true), "{field}");
        assert_eq!(options[1], opt(second.0, second.1, false), "{field}");
        assert_eq!(with_attr(&dom, "name", field).len(), 1, "{field}");
    }
    let count = |id: &str| select_options(&dom, id).len();
    assert_eq!(
        count("wi-bulk-assignee"),
        2 + w.assignee_options.members.len()
    );
    assert_eq!(count("wi-bulk-sprint"), 2 + w.bulk_options.sprints.len());
    assert_eq!(count("wi-bulk-release"), 2 + w.bulk_options.releases.len());
    for list in ["add_tags", "remove_tags"] {
        assert_eq!(
            with_attr(&dom, "name", list).len(),
            w.tag_options.tags.len()
        );
        let toggle = &with_attr(&dom, "data-error-for", list)[0];
        assert_eq!(words(toggle), "No change");
        by_id(&dom, &attr(toggle, "aria-controls").expect("its list"));
    }
    assert_the_search_of_tags_is_the_servers(&dom, 2);
    let fields = &elements(&dom, "fieldset")[0];
    assert!(attr(fields, "disabled").is_some());
    // What the kinds selected admit is asked for, not held here (LA29).
    let admitted = &with_any_attr(&dom, "data-bulk-admitted")[0];
    assert_eq!(
        attr(admitted, "data-url").as_deref(),
        Some("/projects/demo/workitems/bulk/fields")
    );
    assert_eq!(words(admitted), "");
    for why in ["sprint-why", "release-why", "parent-why"] {
        assert!(attr(&by_id(&dom, &format!("wi-bulk-{why}")), "hidden").is_some());
    }
}

/// FR-VIEW-096: the answer about the kinds selected gives the reason of each field not admitted, and
/// the kinds of the parents allowed.
#[test]
fn fr_view_096_why_a_field_of_the_panel_is_not_admitted() {
    let answer = |sprint, release, parent| {
        let fields = BulkEditFields {
            sprint,
            release,
            parent,
        };
        let dom = render("wi_bulk_fields", &WorkItemBulkFields { fields: &fields });
        let parents = attr(&with_any_attr(&dom, "data-parents")[0], "data-parents");
        let why: Vec<(String, String)> = with_any_attr(&dom, "data-bulk-why")
            .iter()
            .map(|n| (attr(n, "data-bulk-why").unwrap_or_default(), text(n)))
            .collect();
        (parents.unwrap_or_default(), why)
    };
    let why = |field: &str, text: &str| (field.to_owned(), text.to_owned());
    assert_eq!(
        answer(
            true,
            true,
            BulkEditParents::Kinds(vec![WorkItemKind::UserStory, WorkItemKind::Defect])
        ),
        ("userstory defect".to_owned(), Vec::new())
    );
    assert_eq!(
        answer(false, false, BulkEditParents::Never),
        (
            String::new(),
            vec![
                why(
                    "sprint",
                    "Epics and Features cannot be assigned to a Sprint."
                ),
                why("release", "Issues cannot be assigned to a Release."),
                why(
                    "parent",
                    "Epics, Defects, Refactorings, Spikes and Issues have no parent."
                ),
            ]
        )
    );
    assert_eq!(
        answer(true, true, BulkEditParents::NoneInCommon).1,
        [why(
            "parent",
            "No kind of Work Item can be the parent of all the selected ones."
        )]
    );
}

/// FR-VIEW-103, FR-PLT-010: the lines of an outcome: the reason as the operation on one Work Item
/// shows it, with links to what it names; what a failure left undone is told apart from a refusal.
#[test]
fn fr_view_103_the_lines_of_the_outcome() {
    let lines = |variant| {
        let w = world(variant);
        let dom = render(
            "wi_bulk_result",
            &WorkItemBulkResult {
                project: &w.project.name,
                result: &w.bulk_result,
                request_id: REQUEST_ID,
            },
        );
        let heading: Vec<String> = elements(&dom, "h3").iter().map(words).collect();
        let lines: Vec<(String, String)> = with_any_attr(&dom, "data-bulk-left")
            .iter()
            .map(|n| (attr(n, "data-bulk-left").unwrap_or_default(), words(n)))
            .collect();
        (heading, lines, words(dom.root()))
    };
    let (heading, left, all) = lines(Variant::Empty);
    assert_eq!((heading.len(), left.len()), (0, 0));
    assert_eq!(all, "1 Work Item updated");
    let (heading, left, _) = lines(Variant::Typical);
    assert_eq!(heading, ["2 Work Items updated, 2 refused"]);
    assert_eq!(
        left,
        [
            (
                "24".to_owned(),
                "#24 Pay by card: This Work Item is blocked by an open Issue. Close the Issue or \
                 remove the blocking link first. Open Issues: #25, #26."
                    .to_owned()
            ),
            (
                "27".to_owned(),
                "#27: This item was not found. It may have been deleted, or you may not have \
                 access to it."
                    .to_owned()
            ),
        ]
    );
    let (heading, left, all) = lines(Variant::Maximal);
    assert_eq!(heading, ["2 Work Items updated, 7 refused"]);
    assert!(all.contains("The server failed before the end."), "{all}");
    assert!(all.contains(&format!("Request id: {REQUEST_ID}")), "{all}");
    for (at, end) in [
        (0, "Open children: #42."),
        (1, "Closed Work Items: #43, #44."),
        (2, "Parent: #45."),
        (3, "Closed Sprint: #3."),
        (4, "Released Release: #4."),
        (5, "Closed Sprint: #3. Released Release: #4."),
        (6, "Epics and Features cannot be assigned to a Sprint."),
        (
            7,
            "the server failed while updating it. Look at it before you try again.",
        ),
        (8, "not updated."),
        (9, "#52: not updated."),
    ] {
        assert!(left[at].1.ends_with(end), "{at}: {}", left[at].1);
    }
}

// ---------------------------------------------------------------------------------------------
// The Work Item page (FR-VIEW-065 to FR-VIEW-088)
// ---------------------------------------------------------------------------------------------

/// The section `section` of the item page of `w`, as its route answers.
fn page_field_dom(w: &World, section: PanelSection, edit: bool) -> Dom {
    render(
        "wi_panel_field",
        &WorkItemPanelField {
            project: &w.project,
            view: &w.panel,
            section,
            edit,
            oob_parent: false,
            place: PanelPlace::of_page(&w.page),
            choices: common::panel_choices(w),
            csrf_token: CSRF,
        },
    )
}

/// FR-VIEW-066: the parts in the order of one column, each once, with the hooks of the script; the
/// drawer, whose ids they carry, is not on the page.
#[test]
fn fr_view_066_the_parts_in_the_order_of_the_document() {
    for variant in Variant::ALL {
        let w = world(variant);
        let dom = item_dom(w, &w.project, &w.page);
        let mut ids: Vec<String> = live_elements(&dom)
            .iter()
            .filter_map(|n| attr(n, "id"))
            .collect();
        let parts: Vec<&str> = [
            "wi-page-header",
            "wi-page-title",
            "wi-page-notice",
            "wi-panel-main",
            "wi-page-details",
            "wi-panel-assignee",
            "wi-panel-tags",
            "wi-panel-parent",
            "wi-panel-sprint",
            "wi-panel-release",
            "wi-panel-planstart",
            "wi-panel-planend",
            "wi-panel-starteddt",
            "wi-page-dates",
            "children",
            "links",
            "activity",
        ]
        .into_iter()
        .filter(|id| *id != "children" || variant != Variant::Empty)
        .collect();
        let found: Vec<&String> = ids
            .iter()
            .filter(|id| parts.contains(&id.as_str()))
            .collect();
        assert_eq!(found, parts, "{}", variant.name());
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all, "{}: an id twice", variant.name());
        assert!(!ids.iter().any(|id| id == "wi-panel" || id == "comments"));
        for id in [
            "wi-page-header",
            "wi-page-notice",
            "wi-page-dates",
            "links",
            "activity",
        ] {
            assert!(attr(&by_id(&dom, id), "data-item-part").is_some(), "{id}");
        }
        let page = by_id(&dom, "wi-page");
        let item = format!(
            "/projects/{}/workitems/{}",
            w.project.name.as_str(),
            w.detail.item.id.get()
        );
        assert_eq!(attr(&page, "data-panel-url"), Some(format!("{item}/panel")));
        assert_eq!(with_any_attr(&dom, "data-item-status").len(), 1);
        assert_eq!(with_class(&dom, "container-fluid").len(), 1);
        // One heading of level 1, then the levels in order: h2 per part, h3 per Work Item.
        assert_eq!(elements(&dom, "h1").len(), 1);
        for row in with_class(&dom, "wi-row-title") {
            assert_eq!(html::tag(&row).as_deref(), Some("h3"));
        }
    }
}

/// FR-VIEW-068, FR-VIEW-069, FR-VIEW-070: the header, the bar that repeats it, and the notice.
#[test]
fn fr_view_068_070_the_header_and_the_notice() {
    let w = world(Variant::Typical);
    let dom = item_dom(w, &w.project, &w.page);
    let title = w.detail.item.title.as_str();
    assert_eq!(text(&by_id(&dom, "wi-page-title")), title);
    let parent = &with_class(&dom, "wi-page-parent")[0];
    assert_eq!(words(parent), "Identity and access #2");
    assert_eq!(
        words(&with_class(&dom, "wi-page-info")[0]),
        "Open feature #10 Created 2026-11-30 14:05:09 UTC by Ana Silva"
    );
    let bar = &with_any_attr(&dom, "data-item-bar")[0];
    assert_eq!(attr(bar, "aria-hidden").as_deref(), Some("true"));
    assert!(attr(bar, "hidden").is_some());
    assert_eq!(words(bar), format!("Open#10{title}"));
    let notice = by_id(&dom, "wi-page-notice");
    assert_eq!(words(&notice), "Blocked by 2 open Issues");
    let link = &with_class(&dom, "alert-link")[0];
    assert_eq!(attr(link, "href").as_deref(), Some("#links"));

    // Closed, without parent, blockers or entries in the audit log.
    let mut page = common::bare_page(w.panel.clone());
    page.panel.detail.item = w.work_item.clone();
    page.panel.parent = None;
    page.panel.open_blockers = 0;
    let dom = item_dom(w, &w.project, &page);
    assert!(with_class(&dom, "wi-page-parent").is_empty());
    assert_eq!(
        words(&with_class(&dom, "wi-page-info")[0]),
        "Closed defect #12"
    );
    let notice = by_id(&dom, "wi-page-notice");
    assert!(element_children(&notice).is_empty());
    assert!(words(&by_id(&dom, "wi-page-dates")).ends_with("CreatedNone Last changeNone"));
}

/// FR-VIEW-072: a viewer sees every value, by name and linked, and no control that changes them.
#[test]
fn fr_view_072_a_viewer_sees_values_and_no_control() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = false;
    let mut page = w.page.clone();
    page.panel.detail.can_close = false;
    page.can_add_child = false;
    page.panel.sprint = Some(w.options.sprints[0].clone());
    page.overdue = true;
    let dom = item_dom(w, &project, &page);
    assert_eq!(
        PanelSection::PAGE.map(|section| panel_value(&dom, section)),
        [
            "Ana Silva",
            "bug",
            "Identity and access #2",
            "Sprint 3",
            "1.0.0",
            "2026-12-01",
            "2026-12-12 overdue",
            "2026-12-01 09:00:00 UTC",
        ]
    );
    let planend = by_id(&dom, "wi-panel-planend");
    assert!(
        with_class(&dom, "text-danger")
            .iter()
            .any(|n| inside(n, &planend) && !with_class(&dom, "ti-calendar").is_empty())
    );
    for href in ["/projects/demo/sprints/3", "/projects/demo/releases/1"] {
        assert!(!with_attr(&dom, "href", href).is_empty(), "{href}");
    }
    assert_eq!(
        with_attr(&dom, "style", "background-image:url(/users/2/photo)")
            .iter()
            .filter(|n| inside(n, &by_id(&dom, "wi-panel-assignee")))
            .count(),
        1
    );
    let writes: Vec<String> = controls(&dom)
        .into_iter()
        .filter(|c| !c.starts_with("hx-get /projects/demo/workitems/10"))
        // The rights on a comment are its own flags.
        .filter(|c| !c.contains("/comments/"))
        .collect();
    assert!(writes.is_empty(), "{writes:?}");
    for id in ["wi-page-header", "wi-page-details", "children", "links"] {
        let part = by_id(&dom, id);
        let inner = live_elements(&dom)
            .iter()
            // The page size of a list is for whoever reads it (FR-PLT-039).
            .filter(|n| {
                inside(n, &part) && attr(n, "data-bs-toggle").as_deref() != Some("dropdown")
            })
            .filter(|n| {
                matches!(
                    html::tag(n).as_deref(),
                    Some("form" | "button" | "select" | "input")
                )
            })
            .count();
        assert_eq!(inner, 0, "#{id}");
    }
    assert!(with_class(&dom, "wi-activity-new").is_empty());
}

/// FR-VIEW-072, FR-VIEW-073: under the select, the link with the whole name of the Sprint or the
/// Release chosen, an icon first; the
/// Edit buttons are named by their field; the writes carry `place=page`; the tags are no links.
#[test]
fn fr_view_073_the_controls_of_the_details() {
    let w = world(Variant::Typical);
    let dom = item_dom(w, &w.project, &w.page);
    let links: Vec<(String, String)> = with_any_attr(&dom, "data-item-link")
        .iter()
        .map(|a| {
            (
                attr(a, "aria-label").expect("a name"),
                attr(a, "href").expect("href"),
            )
        })
        .collect();
    assert_eq!(
        links,
        [(
            "Open the Release 1.0.0".to_owned(),
            "/projects/demo/releases/1".to_owned()
        )]
    );
    let link = &with_any_attr(&dom, "data-item-link")[0];
    assert_eq!(html::text(link).trim(), "1.0.0");
    for select in with_any_attr(&dom, "data-autosave") {
        assert_eq!(
            attr(&select, "hx-vals").as_deref(),
            Some(r#"{"place":"page"}"#)
        );
    }
    let details = by_id(&dom, "wi-page-details");
    let names: Vec<String> = with_any_attr(&dom, "aria-label")
        .iter()
        .filter(|n| inside(n, &details))
        .filter_map(|n| attr(n, "aria-label"))
        .filter(|n| n.starts_with("Edit "))
        .collect();
    assert_eq!(
        names,
        [
            "Edit tags",
            "Edit Parent",
            "Edit Planned start",
            "Edit Planned end",
            "Edit Started"
        ]
    );
    let shown = by_id(&dom, "wi-panel-tags-shown");
    assert!(
        !elements(&dom, "a").iter().any(|a| inside(a, &shown)),
        "a tag of the details is no link"
    );
    for variant in Variant::ALL {
        let w = world(variant);
        let main = render(
            "wi_panel_main",
            &WorkItemPanelMain {
                project: &w.project,
                view: &w.panel,
                edit: true,
                place: PanelPlace::of_page(&w.page),
                csrf_token: CSRF,
            },
        );
        let mut forms = vec![(PanelSection::Main, main)];
        for section in PanelSection::PAGE.into_iter().filter(|s| s.has_form()) {
            forms.push((section, page_field_dom(w, section, true)));
        }
        for (section, dom) in &forms {
            let name = format!("{section:?} {}", variant.name());
            assert_form_cancel(&name, dom, true);
            assert_eq!(
                attr(&with_attr(dom, "name", "place")[0], "value").as_deref(),
                Some("page"),
                "{name}"
            );
            assert!(with_attr(dom, "name", "drawer").is_empty(), "{name}");
            assert_eq!(with_any_attr(dom, "data-edit-focus").len(), 1, "{name}");
        }
        // The draft of the title and the description is that of the drawer (FR-VIEW-074).
        let draft = |dom: &Dom| attr(&by_id(dom, "wi-panel-main"), "data-draft");
        assert_eq!(draft(&forms[0].1), draft(&panel_main_dom(w, true)));
    }
}

/// FR-VIEW-076: the children with their progress; `New child` for a writer on an open Work Item
/// whose kind admits children; the section is absent when there are none and can be none.
#[test]
fn fr_view_076_the_children() {
    let w = world(Variant::Typical);
    let none = common::whole(Vec::new());
    let dom_of = |page: &WorkItemPageView, children| {
        render(
            "wi_detail",
            &WorkItemDetailPage {
                caller: &w.caller,
                project: &w.project,
                page,
                children,
                children_at: ChildrenAt::FIRST,
                activity: common::activity(w),
                choices: None,
            },
        )
    };
    let new_child = "hx-get /projects/demo/workitems/new?parent=10";
    let dom = dom_of(&w.page, &w.children);
    assert_eq!(
        words(&with_class(&dom, "wi-children-progress")[0]),
        "1/3 closed33% Complete"
    );
    assert!(controls(&dom).contains(new_child));
    let section = by_id(&dom, "children");
    let row = with_class(&dom, "wi-row")
        .into_iter()
        .find(|n| inside(n, &section))
        .expect("a row");
    // The row opens no drawer; its tag opens the list under that tag alone.
    assert_eq!(attr(&row, "data-panel-url"), None);
    assert_eq!(attr(&row, "tabindex"), None);
    let tags: Vec<String> = with_any_attr(&dom, "data-card-tag")
        .iter()
        .filter(|n| inside(n, &row))
        .filter_map(|n| attr(n, "href"))
        .collect();
    assert_eq!(tags, ["/projects/demo/workitems?tag=bug"]);

    let mut page = w.page.clone();
    page.panel.children = None;
    let dom = dom_of(&page, &none);
    let section = by_id(&dom, "children");
    assert!(words(&section).ends_with("No children yet"));
    assert_eq!(blocks_in(&section).len(), 0);
    assert!(with_class(&dom, "wi-children-progress").is_empty());
    // Closed: no new child (FR-CLS-002), which the business layer says.
    page.can_add_child = false;
    page.panel.detail.item = common::Wi {
        kind: WorkItemKind::UserStory,
        closeddt: Some(common::datetime_ms((2026, 12, 1), (9, 0, 0), 0)),
        ..common::Wi::minimal(10, "Closed")
    }
    .build();
    let dom = dom_of(&page, &none);
    assert!(!controls(&dom).contains(new_child));
    assert_eq!(with_attr(&dom, "id", "children").len(), 1);
    // A Task has no children.
    page.admits_children = false;
    page.panel.detail.item = common::Wi::minimal(10, "Task").build();
    let dom = dom_of(&page, &none);
    assert!(with_attr(&dom, "id", "children").is_empty());
    assert!(!controls(&dom).contains(new_child));
}

/// FR-VIEW-076, BR-WI-014: the create dialog of a parent has it filled in and offers only the
/// kinds it admits; the title takes the focus.
#[test]
fn fr_view_076_the_dialog_of_a_new_child() {
    let w = world(Variant::Typical);
    for (kind, want) in [
        (WorkItemKind::Feature, "feature"),
        (WorkItemKind::UserStory, "userstory"),
        (WorkItemKind::Task, "task"),
    ] {
        let dom = render(
            "wi_form",
            &WorkItemForm {
                options: &CreationOptions {
                    parent: Some(common::wid(71)),
                    kinds: vec![kind],
                    ..w.creation.clone()
                },
                csrf_token: CSRF,
            },
        );
        assert_eq!(
            select_options(&dom, "wi-kind"),
            [opt(want, want, false)],
            "{kind:?}"
        );
        assert_eq!(elements(&dom, "dt").len(), 1, "the kinds explained");
        assert_eq!(
            attr(&by_id(&dom, "wi-parent"), "value").as_deref(),
            Some("71")
        );
        let focus: Vec<String> = with_any_attr(&dom, "data-dialog-focus")
            .iter()
            .map(control_key)
            .collect();
        assert_eq!(focus, ["#wi-title"]);
    }
}

/// FR-VIEW-077: the groups, what stands for an empty one, and the question before a removal.
#[test]
fn fr_view_077_the_blocking_links() {
    let w = world(Variant::Typical);
    let dom_of = |page: &WorkItemPageView| {
        render(
            "wi_links",
            &WorkItemLinks {
                project: &w.project,
                page,
            },
        )
    };
    let groups = |dom: &Dom| -> Vec<String> {
        with_class(dom, "wi-links-group-title")
            .iter()
            .map(words)
            .collect()
    };
    let titles =
        |dom: &Dom| -> Vec<String> { with_class(dom, "wi-row-title").iter().map(words).collect() };
    // A feature: what blocks it only.
    let mut page = w.page.clone();
    page.blocked_by = vec![
        common::issue_row(54, "Broken build", true),
        common::issue_row(55, "Old server", false),
    ];
    let dom = dom_of(&page);
    assert_eq!(groups(&dom), ["Blocked by"]);
    assert_eq!(titles(&dom), ["issue Broken build", "issue Old server"]);
    assert!(words(&by_id(&dom, "links")).contains("Closed"));
    for id in [54, 55] {
        let form = by_id(&dom, &format!("confirm-link-blocked_by-{id}-form"));
        assert_eq!(
            attr(&form, "hx-delete"),
            Some(format!(
                "/projects/demo/workitems/{id}/blocks/10?shown=10&place=page"
            ))
        );
        assert_eq!(attr(&form, "hx-target").as_deref(), Some("#links"));
    }
    let removes: Vec<String> = with_any_attr(&dom, "data-link-remove")
        .iter()
        .filter_map(|n| attr(n, "aria-label"))
        .collect();
    assert_eq!(
        removes,
        [
            "Remove the link with #54 Broken build",
            "Remove the link with #55 Old server"
        ]
    );
    // An Issue: both groups, the empty one said so.
    page.may_block = true;
    page.panel.detail.item = common::issue_row(10, "Issue", true).item;
    page.blocks = vec![common::row(common::Wi::minimal(17, "Deploy").build())];
    page.blocked_by.clear();
    let dom = dom_of(&page);
    assert_eq!(groups(&dom), ["Blocked by: none", "Blocks"]);
    let form = by_id(&dom, "confirm-link-blocks-17-form");
    assert_eq!(
        attr(&form, "hx-delete").as_deref(),
        Some("/projects/demo/workitems/10/blocks/17?shown=10&place=page")
    );
    // An Issue that blocks nothing says so beside what blocks it.
    page.blocked_by = vec![common::issue_row(54, "Broken build", true)];
    page.blocks.clear();
    assert_eq!(groups(&dom_of(&page)), ["Blocked by", "Blocks: none"]);
    page.blocked_by.clear();
    let dom = dom_of(&page);
    assert_eq!(groups(&dom).len(), 0);
    assert!(words(&by_id(&dom, "links")).contains("No blocking links"));
}

/// FR-VIEW-078: each result is a choice of the form that carries the address of its link.
#[test]
fn fr_view_078_the_results_of_the_search() {
    let w = world(Variant::Typical);
    let items = vec![common::issue_row(54, "Broken build", true).item];
    for (role, address) in [
        (
            LinkRole::BlockedBy,
            "/projects/demo/workitems/54/blocks/10?shown=10&place=page",
        ),
        (
            LinkRole::Blocks,
            "/projects/demo/workitems/10/blocks/54?shown=10&place=page",
        ),
    ] {
        for more in [false, true] {
            let dom = render(
                "wi_links_results",
                &WorkItemLinksResults {
                    project: &w.project,
                    wiid: 10,
                    role,
                    found: &WorkItemCandidates {
                        items: items.clone(),
                        more,
                    },
                },
            );
            let radio = &with_attr(&dom, "name", "wiid")[0];
            assert_eq!(attr(radio, "type").as_deref(), Some("radio"));
            assert_eq!(attr(radio, "form").as_deref(), Some("links-form"));
            assert_eq!(attr(radio, "data-block-url").as_deref(), Some(address));
            assert_eq!(text(dom.root()).contains("More match"), more);
        }
    }
    let none = render(
        "wi_links_results",
        &WorkItemLinksResults {
            project: &w.project,
            wiid: 10,
            role: LinkRole::BlockedBy,
            found: &WorkItemCandidates::default(),
        },
    );
    assert_eq!(words(none.root()), "No Issue found");
}

/// The activity `items` at `at`, as the section shows it to a writer or a viewer.
fn activity_dom(
    items: Vec<ActivityItem>,
    names: ActivityNames,
    at: ActivityAt,
    can_write: bool,
) -> Dom {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = can_write;
    let view = planner_business_contracts::dto::WorkItemActivityView {
        page: common::whole(items),
        comments: 3,
        changes: 5,
        all: 8,
        names,
    };
    render(
        "wi_activity",
        &ActivitySection {
            project: &project,
            wiid: w.detail.item.id,
            activity: Activity::new(&project.name, w.detail.item.id, &view, children_page(2), at),
            csrf_token: CSRF,
        },
    )
}

/// The words of each line of history of one entry with `changes`, without the name and the
/// date-time.
fn lines_of(changes: Vec<AuditChange>, names: ActivityNames) -> Vec<String> {
    let actor = common::user(2, Some("Ana Silva"));
    // A second change, so that every line is an item of the list of the entry.
    let mut changes = changes;
    changes.push(AuditChange::name_only("desc"));
    changes.push(AuditChange::name_only("desc"));
    let entry = common::change_view(345, 10, actor, DeviceId::Gui, Some(changes));
    let dom = activity_dom(
        vec![ActivityItem::Change(entry)],
        names,
        ActivityAt::FIRST,
        false,
    );
    let list = &with_class(&dom, "wi-activity-changes")[0];
    let mut lines: Vec<String> = element_children(list).iter().map(words).collect();
    lines.truncate(lines.len() - 2);
    lines
}

/// The words of the one line of `change` over [`common::every_name`].
fn line_of(change: AuditChange) -> String {
    let lines = lines_of(vec![change], common::every_name("Checkout"));
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines[0].clone()
}

/// FR-VIEW-085: every row of the table Lines of history.
#[test]
#[allow(clippy::too_many_lines, reason = "one case per row of the table")]
fn fr_view_085_the_words_of_every_line() {
    use AuditValue::{Absent, Date, DateTimeMs, Id, Ids, Text};
    let day = |d| Date(common::date(2026, 12, d));
    let at = |second| DateTimeMs(common::datetime_ms((2026, 12, 21), (10, 30, second), 999));
    let set_changed_cleared = |field, one: AuditValue, two: AuditValue| {
        [
            line_of(AuditChange::values(field, Absent, one.clone())),
            line_of(AuditChange::values(field, one.clone(), two)),
            line_of(AuditChange::values(field, one, Absent)),
        ]
    };
    assert_eq!(
        line_of(AuditChange::values(
            "title",
            Text("Old".to_owned()),
            Text("New".to_owned())
        )),
        "changed the title from Old to New"
    );
    assert_eq!(
        line_of(AuditChange::name_only("desc")),
        "changed the description"
    );
    assert_eq!(
        set_changed_cleared("parent", Id(33), Id(34)),
        [
            "added #33 Checkout as parent",
            "changed the parent from #33 Checkout to #34 Checkout",
            "removed the parent #33 Checkout",
        ]
    );
    assert_eq!(
        set_changed_cleared("planstart", day(21), day(22)),
        [
            "set the planned start to 2026-12-21",
            "changed the planned start from 2026-12-21 to 2026-12-22",
            "removed the planned start 2026-12-21",
        ]
    );
    assert_eq!(
        set_changed_cleared("planend", day(21), day(22)),
        [
            "set the planned end to 2026-12-21",
            "changed the planned end from 2026-12-21 to 2026-12-22",
            "removed the planned end 2026-12-21",
        ]
    );
    assert_eq!(
        set_changed_cleared("starteddt", at(0), at(5)),
        [
            "set the start to 2026-12-21 10:30:00 UTC",
            "changed the start from 2026-12-21 10:30:00 UTC to 2026-12-21 10:30:05 UTC",
            "removed the start 2026-12-21 10:30:00 UTC",
        ]
    );
    assert_eq!(
        line_of(AuditChange::values("closeddt", Absent, at(0))),
        "closed this Work Item"
    );
    assert_eq!(
        line_of(AuditChange::values("closeddt", at(0), Absent)),
        "reopened this Work Item"
    );
    assert_eq!(
        set_changed_cleared("sprint", Id(2), Id(3)),
        [
            "added this to the Sprint Sprint 2",
            "moved this from the Sprint Sprint 2 to the Sprint Sprint 3",
            "removed this from the Sprint Sprint 2",
        ]
    );
    assert_eq!(
        line_of(AuditChange::values("release", Absent, Id(1))),
        "added this to the Release 1.0.0"
    );
    assert_eq!(
        line_of(AuditChange::values("release", Id(1), Absent)),
        "removed this from the Release 1.0.0"
    );
    assert_eq!(
        set_changed_cleared("assignee", Id(2), Id(9)),
        [
            "assigned this to Ana Silva",
            "assigned this to User #9 and unassigned Ana Silva",
            "unassigned Ana Silva",
        ]
    );
    let ids = |field, before: &[u32], after: &[u32]| {
        line_of(AuditChange::values(
            field,
            Ids(before.to_vec()),
            Ids(after.to_vec()),
        ))
    };
    for (before, after, want) in [
        (&[3][..], &[1, 3][..], "added the tag bug"),
        (&[], &[1, 2], "added the tags bug priority::high"),
        (&[1], &[], "removed the tag bug"),
        (&[1, 2, 3], &[3], "removed the tags bug priority::high"),
        // Only the difference (FR-VIEW-085).
        (
            &[1, 2],
            &[1, 3],
            "added the tag frontend and removed the tag priority::high",
        ),
    ] {
        assert_eq!(ids("tags", before, after), want);
    }
    for (field, before, after, want) in [
        (
            "blocked_by",
            &[][..],
            &[33][..],
            "marked this as blocked by #33 Checkout",
        ),
        (
            "blocked_by",
            &[33],
            &[],
            "removed the block by #33 Checkout",
        ),
        ("blocks", &[], &[34], "marked this as blocking #34 Checkout"),
        ("blocks", &[34], &[], "removed the block on #34 Checkout"),
    ] {
        assert_eq!(ids(field, before, after), want);
    }
    let moved = |before, after| {
        line_of(AuditChange::board_column(
            planner_domain::ids::BoardId::new(1),
            planner_domain::ids::BoardColumnId::new(before),
            planner_domain::ids::BoardColumnId::new(after),
        ))
    };
    assert_eq!(
        moved(1, 2),
        "moved this from Open to bug on the board Delivery"
    );
    assert_eq!(
        moved(2, 3),
        "moved this from bug to Closed on the board Delivery"
    );
}

/// FR-VIEW-086: what no longer exists is said so, with its id, beside what does.
#[test]
fn fr_view_086_deleted_references() {
    assert_eq!(
        lines_of(common::deleted_changes(), common::every_name("Checkout")),
        [
            "moved this from a deleted list (#965) to a deleted list (#966) on a deleted board (#907)",
            "added #72 (deleted) as parent",
            "added this to a deleted Sprint (#73)",
            "removed this from a deleted Release (#74)",
            "added a deleted tag (#905)",
            "removed the block by #76 (deleted)",
        ]
    );
    let mixed = AuditChange::values(
        "tags",
        AuditValue::Ids(vec![6]),
        AuditValue::Ids(vec![1, 5]),
    );
    assert_eq!(
        line_of(mixed),
        "added the tag bug, a deleted tag (#5) and removed a deleted tag (#6)"
    );
    let gone = AuditChange::values("assignee", AuditValue::Absent, AuditValue::Id(88));
    assert_eq!(line_of(gone), "assigned this to User #88");
}

/// FR-VIEW-085, FR-VIEW-087: one change inline, several in a list under one name and date-time, the
/// state and the column first; `via CLI`; an entry without details; the date-time links to the
/// line on the page shown; Work Items, Sprints and Releases are links and tags are pills.
#[test]
fn fr_view_085_087_an_entry_of_the_history() {
    let entry = |id, device, changes| {
        ActivityItem::Change(common::change_view(
            id,
            10,
            common::user(2, Some("Ana Silva")),
            device,
            changes,
        ))
    };
    let cli = || DeviceId::Device(common::device());
    let title = AuditChange::values(
        "title",
        AuditValue::Text("Old".to_owned()),
        AuditValue::Text("New".to_owned()),
    );
    let closed = AuditChange::values(
        "closeddt",
        AuditValue::Absent,
        AuditValue::DateTimeMs(common::datetime_ms((2026, 11, 30), (14, 5, 9), 456)),
    );
    let at = ActivityAt {
        show: ActivityShow::History,
        order: Some(ListOrder::Desc),
        ..ActivityAt::FIRST
    };
    let dom = activity_dom(
        vec![
            entry(1, DeviceId::Gui, None),
            entry(2, cli(), Some(vec![title.clone()])),
            entry(3, cli(), Some(vec![title, closed])),
            entry(4, DeviceId::Gui, Some(Vec::new())),
        ],
        common::every_name("Checkout"),
        at,
        true,
    );
    let time = "2026-11-30 14:05:09 UTC";
    let rows = element_children(&by_id(&dom, "activity-list"));
    assert_eq!(
        rows.iter().map(words).collect::<Vec<_>>(),
        [
            format!("Ana Silva created this Work Item {time}"),
            format!("Ana Silva changed the title from Old to New via CLI {time}"),
            format!(
                "Ana Silva via CLI {time}closed this Work Itemchanged the title from Old to New"
            ),
            format!("Ana Silva changed this Work Item (details not recorded) {time}"),
        ]
    );
    for (row, id) in rows.iter().zip(1..) {
        assert_eq!(attr(row, "id"), Some(format!("change-{id}")));
        assert_eq!(attr(row, "class").as_deref(), Some("wi-activity-change"));
        let link = with_class(&dom, "wi-activity-time")
            .into_iter()
            .find(|n| inside(n, row))
            .expect("the date-time");
        assert_eq!(
            attr(&link, "href"),
            Some(format!(
                "/projects/demo/workitems/10?children_page=2&activity=history&activity_order=desc#change-{id}"
            ))
        );
    }
    let dom = activity_dom(
        vec![entry(2, DeviceId::Gui, Some(common::every_change()))],
        common::every_name("Checkout"),
        ActivityAt::FIRST,
        true,
    );
    let list = by_id(&dom, "activity-list");
    let links: BTreeSet<String> = elements(&dom, "a")
        .iter()
        .filter(|a| inside(a, &list))
        .filter_map(|a| attr(a, "href"))
        .collect();
    assert_eq!(
        links,
        set(&[
            "/projects/demo/workitems/10?children_page=2#change-2",
            "/projects/demo/workitems/33",
            "/projects/demo/workitems/34",
            "/projects/demo/sprints/2",
            "/projects/demo/sprints/3",
            "/projects/demo/releases/1",
        ])
    );
    assert_eq!(with_class(&dom, "planner-tag").len(), 3);
}

/// Every icon a line of history can have is an asset, since the test of the icons of the templates
/// reads only the names they write.
#[test]
fn the_icons_of_the_history_exist() {
    let names = common::every_name("Checkout");
    let mut changes = common::every_change();
    changes.push(AuditChange::values(
        "closeddt",
        AuditValue::DateTimeMs(common::datetime_ms((2026, 11, 30), (9, 0, 0), 0)),
        AuditValue::Absent,
    ));
    for changes in [None, Some(Vec::new()), Some(changes)] {
        let view = common::change_view(1, 10, common::user(2, None), DeviceId::Gui, changes);
        for line in t::activity::history_lines(&view.entry, &names) {
            let asset = format!("vendor/tabler-icons/icon-{}.svg", line.icon);
            assert!(planner_web::assets::asset_url(&asset).is_some(), "{asset}");
        }
    }
}

/// FR-VIEW-082: the order control of the activity states the order `shown`, as in the Work Item
/// list, and links to the other one at `href`; its name states both.
fn assert_order_control(dom: &Dom, shown: ListOrder, href: &str) {
    let control = &with_any_attr(dom, "data-activity-order")[0];
    let (label, name) = match shown {
        ListOrder::Desc => ("Newest first", "Order: newest first. Show oldest first"),
        ListOrder::Asc => ("Oldest first", "Order: oldest first. Show newest first"),
    };
    assert_eq!(words(control), label);
    assert_eq!(
        attr(control, "data-activity-order").as_deref(),
        Some(shown.as_param())
    );
    assert_eq!(attr(control, "aria-label").as_deref(), Some(name));
    assert_eq!(attr(control, "href").as_deref(), Some(href));
    assert_activity_swap(control);
}

/// FR-VIEW-081 to FR-VIEW-084, FR-VIEW-088: the choices with their counts, the order, the form,
/// what takes its place in the history, and the text of an empty list.
#[test]
fn fr_view_081_084_the_filter_the_order_and_the_form() {
    let item = "/projects/demo/workitems/10?children_page=2";
    for (show, param, empty) in [
        (ActivityShow::All, "", "No activity yet"),
        (
            ActivityShow::Comments,
            "&activity=comments",
            "No comments yet",
        ),
        (
            ActivityShow::History,
            "&activity=history",
            "No changes recorded",
        ),
    ] {
        // Oldest first by default; an address that asks for it gives links without the order.
        for (order, kept, other, shown) in [
            (None, "", "&activity_order=desc", ListOrder::Asc),
            (
                Some(ListOrder::Asc),
                "",
                "&activity_order=desc",
                ListOrder::Asc,
            ),
            (
                Some(ListOrder::Desc),
                "&activity_order=desc",
                "",
                ListOrder::Desc,
            ),
        ] {
            let what = format!("{show:?} {order:?}");
            let at = ActivityAt {
                show,
                order,
                ..ActivityAt::FIRST
            };
            let dom = activity_dom(Vec::new(), ActivityNames::default(), at, true);
            let nav = &with_class(&dom, "wi-activity-filter")[0];
            assert_eq!(attr(nav, "aria-label").as_deref(), Some("Activity"));
            let choices = element_children(nav);
            assert_eq!(
                choices
                    .iter()
                    .map(|a| (
                        words(a),
                        attr(a, "href").expect("href"),
                        attr(a, "aria-current").is_some()
                    ))
                    .collect::<Vec<_>>(),
                [
                    ("All activity 8", "", ActivityShow::All),
                    ("Comments 3", "&activity=comments", ActivityShow::Comments),
                    ("History 5", "&activity=history", ActivityShow::History),
                ]
                .map(|(label, param, choice)| (
                    label.to_owned(),
                    format!("{item}{param}{kept}"),
                    choice == show
                )),
                "{what}"
            );
            choices.iter().for_each(assert_activity_swap);
            assert_order_control(&dom, shown, &format!("{item}{param}{other}"));
            assert!(words(dom.root()).contains(empty), "{what}");
            assert!(blocks(&dom).is_empty(), "{what}");
            let place = &with_class(&dom, "wi-activity-new")[0];
            if show == ActivityShow::History {
                assert_eq!(words(place), "Show all activity to comment");
                let link = &element_children(place)[0];
                assert_eq!(attr(link, "href"), Some(format!("{item}{kept}")));
                assert_activity_swap(link);
                assert!(elements(&dom, "form").is_empty());
            } else {
                assert_eq!(elements(&dom, "form").len(), 1);
            }
        }
    }
}

/// FR-PLT-027, FR-VIEW-084, FR-VIEW-088: the pagination block follows the list at once; the form is
/// above the list when the newest come first, and after the block when the oldest do. The text of an
/// empty choice stands in the place of the list and of its block.
#[test]
fn fr_view_084_the_place_of_the_form_the_list_and_the_block() {
    let w = world(Variant::Typical);
    let (form, list, block, empty) = (
        "wi-activity-new",
        "wi-activity-list",
        "card-footer",
        "card-body",
    );
    for (order, with_items, without) in [
        (None, [list, block, form], [empty, form]),
        (Some(ListOrder::Asc), [list, block, form], [empty, form]),
        (Some(ListOrder::Desc), [form, list, block], [form, empty]),
    ] {
        for show in [
            ActivityShow::All,
            ActivityShow::Comments,
            ActivityShow::History,
        ] {
            let parts = |items: Vec<ActivityItem>| -> Vec<String> {
                let at = ActivityAt {
                    show,
                    order,
                    ..ActivityAt::FIRST
                };
                let dom = activity_dom(items, common::every_name("Checkout"), at, true);
                element_children(&by_id(&dom, "activity"))
                    .iter()
                    .skip(1) // The header of the card.
                    .map(|part| {
                        let class = attr(part, "class").expect("a class");
                        class.split(' ').next().unwrap_or_default().to_owned()
                    })
                    .collect()
            };
            let item = match show {
                ActivityShow::History => ActivityItem::Change(common::change_view(
                    1,
                    10,
                    common::user(2, None),
                    DeviceId::Gui,
                    None,
                )),
                _ => ActivityItem::Comment(w.comment_view.clone()),
            };
            assert_eq!(parts(vec![item]), with_items, "{show:?} {order:?}");
            assert_eq!(parts(Vec::new()), without, "{show:?} {order:?}");
        }
    }
}

/// FR-VIEW-084, FR-VIEW-087, FR-IDN-006: a comment of the activity has the photo of its author, a
/// date-time that links to it, and controls named by its author and date-time.
#[test]
fn fr_view_084_087_a_comment_of_the_activity() {
    let w = world(Variant::Typical);
    let dom = activity_dom(
        vec![ActivityItem::Comment(w.comment_view.clone())],
        common::every_name("Checkout"),
        ActivityAt {
            order: Some(ListOrder::Desc),
            ..ActivityAt::FIRST
        },
        true,
    );
    let comment = by_id(&dom, "comment-1");
    assert_eq!(
        attr(&with_class(&dom, "wi-activity-time")[0], "href").as_deref(),
        Some("/projects/demo/workitems/10?children_page=2&activity_order=desc#comment-1")
    );
    let named: Vec<String> = with_any_attr(&dom, "aria-label")
        .iter()
        .filter(|n| inside(n, &comment) && !in_dialog(n))
        .filter_map(|n| attr(n, "aria-label"))
        .collect();
    assert_eq!(
        named,
        [
            "Edit comment by Ana Silva, 2026-11-30 14:05:09 UTC",
            "Delete comment by Ana Silva, 2026-11-30 14:05:09 UTC"
        ]
    );
    assert_eq!(
        with_attr(&dom, "style", "background-image:url(/users/2/photo)").len(),
        1
    );
    let delete = by_id(&dom, "confirm-comment-delete-1-form");
    assert_eq!(attr(&delete, "hx-target").as_deref(), Some("#activity"));
}

// ---------------------------------------------------------------------------------------------
// The lists of Sprints, Releases, tags and members (FR-SPR-040 to FR-SPR-050, FR-REL-032 to
// FR-REL-034, FR-TAG-023 to FR-TAG-026, FR-ACC-029 to FR-ACC-034)
// ---------------------------------------------------------------------------------------------

fn sprints_dom(
    w: &World,
    project: &ProjectContext,
    list: &SprintListView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "sprints",
        &SprintsPage {
            caller: &w.caller,
            project,
            list,
            at,
        },
    )
}

fn releases_dom(
    w: &World,
    project: &ProjectContext,
    list: &ReleaseListView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "releases",
        &ReleasesPage {
            caller: &w.caller,
            project,
            list,
            at,
        },
    )
}

fn sprint_dialog_dom(w: &World, sprint: Option<&Sprint>) -> Dom {
    render(
        "sprint_dialog",
        &t::planning::SprintDialog {
            project: &w.project,
            sprint,
            csrf_token: CSRF,
        },
    )
}

fn release_dialog_dom(w: &World, release: Option<&Release>) -> Dom {
    render(
        "release_dialog",
        &t::planning::ReleaseDialog {
            project: &w.project,
            release,
            csrf_token: CSRF,
        },
    )
}

fn tags_dom(
    w: &World,
    project: &ProjectContext,
    list: &TagListView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "tags",
        &TagsPage {
            caller: &w.caller,
            project,
            list,
            at,
        },
    )
}

fn members_dom(
    w: &World,
    project: &ProjectContext,
    list: &MemberListView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "members",
        &Members {
            caller: &w.caller,
            project,
            list,
            at,
        },
    )
}

/// The four lists of `w`, as the address without a parameter shows them: name, the path, the DOM.
fn planning_lists(w: &World, project: &ProjectContext) -> [(&'static str, String, Dom); 4] {
    let path = |list: &str| format!("/projects/{}/{list}", project.name.as_str());
    [
        (
            "sprint",
            path("sprints"),
            sprints_dom(w, project, &w.sprints, at(&w.sprints.page, None)),
        ),
        (
            "release",
            path("releases"),
            releases_dom(w, project, &w.releases, at(&w.releases.page, None)),
        ),
        (
            "tag",
            path("tags"),
            tags_dom(w, project, &w.tags, at(&w.tags.page, None)),
        ),
        (
            "member",
            path("members"),
            members_dom(w, project, &w.members, at(&w.members.page, None)),
        ),
    ]
}

/// The rows of a list of `dom`.
fn plan_rows(dom: &Dom) -> Vec<Node> {
    with_any_attr(dom, "data-plan-row")
}

/// The links of the state selector of `dom`: text, address, current.
fn state_links(dom: &Dom) -> Vec<(String, String, bool)> {
    element_children(&with_any_attr(dom, "data-wi-states")[0])
        .iter()
        .map(|link| {
            (
                text(link),
                attr(link, "href").expect("an address"),
                attr(link, "aria-current").as_deref() == Some("page"),
            )
        })
        .collect()
}

/// FR-SPR-040, FR-SPR-046, FR-REL-032, FR-TAG-023, FR-ACC-029: the lists fill the content area, as the Work Item list:
/// a hidden `h1`, the top bar, then the one list; no table, no page header, no drawer.
#[test]
fn fr_spr_040_the_planning_lists_have_the_shape_of_the_work_item_list() {
    for variant in Variant::ALL {
        let w = world(variant);
        for (name, path, dom) in planning_lists(w, &w.project) {
            let main = by_id(&dom, "content");
            assert!(all_in(&main, |n| has_class(n, "container-xl")).is_empty());
            assert_eq!(all_in(&main, |n| has_class(n, "container-fluid")).len(), 1);
            assert!(elements(&dom, "table").is_empty(), "{name}");
            assert!(with_class(&dom, "page-header").is_empty(), "{name}");
            assert!(with_class(&dom, "offcanvas").is_empty(), "{name}");
            let headings = elements(&dom, "h1");
            assert_eq!(headings.len(), 1, "{name}");
            assert!(has_class(&headings[0], "visually-hidden"), "{name}");
            let bar = &with_class(&dom, "wi-list-topbar")[0];
            for part in ["data-wi-states", "data-filter-bar", "data-wi-order"] {
                let found = with_any_attr(&dom, part);
                assert_eq!(found.len(), 1, "{name}: {part}");
                assert!(inside(&found[0], bar), "{name}: {part}");
            }
            let form = &with_any_attr(&dom, "data-filter-bar")[0];
            assert_eq!(attr(form, "method").as_deref(), Some("get"));
            assert_eq!(attr(form, "action"), Some(path));
            let list = &with_any_attr(&dom, "data-plan-list")[0];
            assert!(has_class(list, "wi-list"), "{name}");
            assert!(attr(list, "aria-label").is_some(), "{name}");
            let rows = by_id(&dom, &format!("{name}-rows"));
            assert!(inside(&rows, list));
            assert_eq!(element_children(&rows).len(), plan_rows(&dom).len());
        }
    }
}

/// The texts that a row of a planning list shows, one per element: the title, the parts of its second
/// line, and the badge. The page lays them out apart, so no white space separates them in the source.
fn plan_row_parts(row: &Node) -> Vec<String> {
    let mut parts = all_in(row, |n| has_class(n, "wi-row-title"));
    for info in all_in(row, |n| has_class(n, "wi-row-info")) {
        parts.extend(element_children(&info));
    }
    let title = parts[0].clone();
    parts.extend(all_in(row, |n| {
        has_class(n, "badge") && !has_class(n, "badge-dot") && !inside(n, &title)
    }));
    parts.iter().map(words).collect()
}

/// FR-SPR-045, FR-SPR-047: a row shows the Sprint: its name, linking to its item page, `#id`, the
/// dates, the goal when it has one, and the state in text; it takes the focus and is named by its
/// title.
#[test]
fn fr_spr_045_a_row_shows_the_sprint() {
    let w = world(Variant::Typical);
    let mut list = w.sprints.clone();
    list.page.items[1] = common::sprint_view(
        common::sprint(
            2,
            "Sprint 2",
            None,
            common::date(2026, 11, 16),
            common::date(2026, 11, 29),
            SprintState::Closed,
        ),
        false,
    );
    let mut project = w.project.clone();
    project.can_write = false;
    let dom = sprints_dom(w, &project, &list, at(&list.page, None));
    let rows = plan_rows(&dom);
    assert_eq!(
        plan_row_parts(&rows[1]),
        ["Sprint 2", "#2", "2026-11-16 to 2026-11-29", "closed"],
        "without a goal"
    );
    assert_eq!(
        plan_row_parts(&rows[0]),
        [
            "Sprint 3",
            "#3",
            "2026-11-30 to 2026-12-13",
            "Finish sign-in.",
            "planned"
        ]
    );
    for (row, id) in rows.iter().zip([3, 2]) {
        assert_eq!(html::tag(row).as_deref(), Some("li"));
        assert_eq!(attr(row, "tabindex").as_deref(), Some("0"));
        let title = by_id(&dom, &attr(row, "aria-labelledby").expect("a label"));
        assert!(inside(&title, row));
        let links = all_in(row, |n| html::tag(n).as_deref() == Some("a"));
        assert_eq!(links.len(), 1);
        assert_eq!(
            attr(&links[0], "href"),
            Some(format!("/projects/demo/sprints/{id}"))
        );
    }
}

/// FR-REL-033: a row says which date is the planned one and which the release date, each only when
/// it is set, and the state in text.
#[test]
fn fr_rel_033_a_row_names_its_dates() {
    let w = world(Variant::Typical);
    let day = common::date(2026, 12, 15);
    let released = common::date(2026, 12, 16);
    let mut project = w.project.clone();
    project.can_write = false;
    for (desc, plandt, releaseddt, want) in [
        (None, None, None, vec!["1.0.0", "#1", "unreleased"]),
        (
            Some("First."),
            Some(day),
            None,
            vec!["1.0.0", "#1", "Planned 2026-12-15", "First.", "unreleased"],
        ),
        (
            None,
            Some(day),
            Some(released),
            vec![
                "1.0.0",
                "#1",
                "Planned 2026-12-15",
                "Released 2026-12-16",
                "released",
            ],
        ),
        (
            None,
            None,
            Some(released),
            vec!["1.0.0", "#1", "Released 2026-12-16", "released"],
        ),
    ] {
        let release = common::release(1, "1.0.0", desc, plandt, releaseddt);
        let list = common::release_list(common::whole(vec![common::release_view(release, false)]));
        let dom = releases_dom(w, &project, &list, at(&list.page, None));
        assert_eq!(plan_row_parts(&plan_rows(&dom)[0]), want);
        assert_eq!(
            with_attr(&dom, "href", "/projects/demo/releases/1").len(),
            1
        );
    }
}

/// FR-SPR-042, FR-SPR-044: the state selector: `Active`, `Planned`, `Closed`, `All`, each with its
/// count, the one shown current; its links keep the free text, the order and the page size, and
/// lead to the first page.
#[test]
fn fr_spr_042_the_states_of_the_sprints() {
    let w = world(Variant::Typical);
    let path = "/projects/demo/sprints";
    for (state, current) in [
        (Some(SprintState::Active), "Active 1"),
        (Some(SprintState::Planned), "Planned 7"),
        (Some(SprintState::Closed), "Closed 60"),
        (None, "All 68"),
    ] {
        let list = SprintListView {
            page: common::paged(w.sprints.page.items.clone(), 120, 2),
            state,
            search: Some("a b".to_owned()),
            planned: 7,
            active: 1,
            closed: 60,
            all: 68,
            empty: None,
        };
        let place = t::pagination::ListAt {
            limit: Some(50),
            ..at(&list.page, Some(ListOrder::Desc))
        };
        let dom = sprints_dom(w, &w.project, &list, place);
        let want = [
            ("Active 1", "?state=active&"),
            ("Planned 7", "?state=planned&"),
            ("Closed 60", "?state=closed&"),
            ("All 68", "?"),
        ]
        .map(|(text, query)| {
            (
                text.to_owned(),
                format!("{path}{query}search=a%20b&order=desc&limit=50"),
                text == current,
            )
        });
        assert_eq!(state_links(&dom), want, "{current}");
    }
}

/// FR-REL-032: the state selector of the Releases: `Unreleased`, `Released`, `All`.
#[test]
fn fr_rel_032_the_states_of_the_releases() {
    let w = world(Variant::Typical);
    let path = "/projects/demo/releases";
    let list = ReleaseListView {
        state: Some(ReleaseState::Released),
        unreleased: 3,
        released: 4,
        all: 7,
        ..w.releases.clone()
    };
    let dom = releases_dom(w, &w.project, &list, at(&list.page, None));
    assert_eq!(
        state_links(&dom),
        [
            ("Unreleased 3", "?state=unreleased", false),
            ("Released 4", "?state=released", true),
            ("All 7", "", false),
        ]
        .map(|(text, query, current)| (text.to_owned(), format!("{path}{query}"), current))
    );
}

/// FR-SPR-041, FR-SPR-044: the order control shows the order and links to the other one; it, the
/// form, the remove link, Clear and the page links keep what the address carries.
#[test]
fn fr_spr_041_every_address_of_the_sprint_list_keeps_the_rest() {
    let w = world(Variant::Typical);
    let path = "/projects/demo/sprints";
    let list = SprintListView {
        page: common::paged(w.sprints.page.items.clone(), 120, 1),
        state: Some(SprintState::Planned),
        search: Some("alpha".to_owned()),
        ..w.sprints.clone()
    };
    for (order, shown, other) in [
        (None, "Oldest first", "desc"),
        (Some(ListOrder::Asc), "Oldest first", "desc"),
        (Some(ListOrder::Desc), "Newest first", "asc"),
    ] {
        let kept = order.map_or_else(String::new, |o| format!("&order={}", o.as_param()));
        let dom = sprints_dom(w, &w.project, &list, at(&list.page, order));
        let control = &with_any_attr(&dom, "data-wi-order")[0];
        assert_eq!(text(control), shown);
        assert_eq!(
            attr(control, "href"),
            Some(format!("{path}?state=planned&search=alpha&order={other}"))
        );
        let bar = &with_any_attr(&dom, "data-filter-bar")[0];
        let fields: Vec<(String, String)> = all_in(bar, |n| attr(n, "name").is_some())
            .iter()
            .map(|n| {
                (
                    attr(n, "name").expect("a name"),
                    attr(n, "value").expect("a value"),
                )
            })
            .collect();
        let want: Vec<(String, String)> = order
            .map(|o| ("order", o.as_param()))
            .into_iter()
            .chain([("state", "planned"), ("search", "alpha")])
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        assert_eq!(fields, want, "the form sends the whole filter");
        assert_eq!(
            pills(&dom),
            [(
                "State".to_owned(),
                "=".to_owned(),
                "planned".to_owned(),
                "state".to_owned(),
                "planned".to_owned(),
                format!("{path}?search=alpha{kept}"),
            )]
        );
        let clear = &with_attr(&dom, "aria-label", "Clear filter")[0];
        assert_eq!(
            attr(clear, "href"),
            Some(with_suffix(path, kept.trim_start_matches('&')))
        );
        assert_eq!(
            blocks(&dom)[0].2[2].2,
            Some(format!("{path}?state=planned&search=alpha{kept}&page=2"))
        );
    }
}

/// FR-SPR-043, FR-REL-032, FR-TAG-023, FR-ACC-029: the suggestions are in the page: the one field, its one operator
/// `=`, and every value of the domain, each with the token it adds, which takes the place of the one
/// there is. The bar states no address of suggestions.
#[test]
fn fr_spr_043_the_suggestions_are_in_the_page() {
    let w = world(Variant::Typical);
    let lists = planning_lists(w, &w.project);
    for ((name, _, dom), (field, literals)) in lists.iter().zip([
        ("state", SprintState::LITERALS),
        ("state", ReleaseState::LITERALS),
        ("type", TagType::LITERALS),
        ("role", Role::LITERALS),
    ]) {
        let bar = &with_any_attr(dom, "data-filter-bar")[0];
        assert_eq!(attr(bar, "data-filter-values-url"), None, "{name}");
        let steps: Vec<Option<String>> = with_any_attr(dom, "data-filter-step")
            .iter()
            .map(|n| {
                assert_eq!(html::tag(n).as_deref(), Some("template"), "{name}");
                assert!(!inside(n, bar), "{name}: no part of the form");
                attr(n, "data-filter-step")
            })
            .collect();
        assert_eq!(
            steps,
            ["field", "op", "value"].map(|step| Some(step.to_owned()))
        );
        let of = |a: &str| -> Vec<Option<String>> {
            with_any_attr(dom, a).iter().map(|n| attr(n, a)).collect()
        };
        assert_eq!(of("data-filter-field"), [Some(field.to_owned())]);
        assert_eq!(of("data-filter-op").len(), 1, "{name}");
        assert_eq!(
            of("data-filter-key"),
            vec![Some(field.to_owned()); literals.len()]
        );
        assert_eq!(of("data-filter-single").len(), literals.len(), "{name}");
        let values: Vec<Option<String>> = literals.iter().map(|l| Some((*l).to_owned())).collect();
        assert_eq!(of("data-filter-value"), values, "{name}");
    }
    // The Work Item list and the boards ask the server for them (FR-VIEW-047).
    for dom in [wi_list_dom(w), board_dom(w)] {
        let bar = &with_any_attr(&dom, "data-filter-bar")[0];
        assert!(attr(bar, "data-filter-values-url").is_some());
        assert!(with_any_attr(&dom, "data-filter-step").is_empty());
    }
}

/// FR-SPR-046, FR-SPR-049 (LA29): each action of a row is there by its flag alone, names its Sprint
/// or Release, and leaves the list as it is until the server answers; a confirmed one goes through a
/// dialog, which is outside the list.
#[test]
#[allow(clippy::too_many_lines, reason = "both lists, every action")]
fn fr_spr_046_the_flags_of_a_row_drive_its_actions() {
    let w = world(Variant::Typical);
    let project = {
        let mut project = w.project.clone();
        project.can_write = false;
        project
    };
    let sprint = |[can_edit, can_activate, can_close, can_delete]: [bool; 4]| {
        let mut list = w.sprints.clone();
        list.page.items.truncate(1);
        let view = &mut list.page.items[0];
        view.can_edit = can_edit;
        view.can_activate = can_activate;
        view.can_close = can_close;
        view.can_delete = can_delete;
        sprints_dom(w, &project, &list, at(&list.page, None))
    };
    flags(
        "sprints",
        [
            &["hx-get /projects/demo/sprints/3/edit"],
            &["hx-post /projects/demo/sprints/3/activate"],
            &["hx-post /projects/demo/sprints/3/close"],
            &["hx-delete /projects/demo/sprints/3"],
        ],
        |on| controls(&sprint(on)),
    );
    let release = |[can_edit, can_release, can_delete]: [bool; 3]| {
        let mut list = w.releases.clone();
        list.page.items.truncate(1);
        let view = &mut list.page.items[0];
        view.can_edit = can_edit;
        view.can_release = can_release;
        view.can_delete = can_delete;
        releases_dom(w, &project, &list, at(&list.page, None))
    };
    flags(
        "releases",
        [
            &["hx-get /projects/demo/releases/1/edit"],
            &["hx-post /projects/demo/releases/1/release"],
            &["hx-delete /projects/demo/releases/1"],
        ],
        |on| controls(&release(on)),
    );
    let labels = |dom: &Dom| -> Vec<Option<String>> {
        all_in(&plan_rows(dom)[0], |n| {
            html::tag(n).as_deref() == Some("button")
        })
        .iter()
        .map(|n| attr(n, "aria-label"))
        .collect()
    };
    let (sprints, releases) = (sprint([true; 4]), release([true; 3]));
    assert_eq!(
        labels(&sprints),
        ["Edit", "Activate", "Close", "Delete"].map(|a| Some(format!("{a} Sprint 3")))
    );
    assert_eq!(
        labels(&releases),
        ["Edit", "Release", "Delete"].map(|a| Some(format!("{a} 1.0.0")))
    );
    assert_confirm_step(
        "activate in the list",
        &sprints,
        "sprint-activate-3",
        ("hx-post", "/projects/demo/sprints/3/activate"),
        "Activate",
    );
    assert_confirm_step(
        "close in the list",
        &sprints,
        "sprint-close-3",
        ("hx-post", "/projects/demo/sprints/3/close"),
        "Close",
    );
    assert_confirm_step(
        "release in the list",
        &releases,
        "release-1",
        ("hx-post", "/projects/demo/releases/1/release"),
        "Release",
    );
    let date = by_id(&releases, "release-date-1");
    assert_eq!(attr(&date, "name").as_deref(), Some("releaseddt"));
    assert_eq!(with_attr(&releases, "for", "release-date-1").len(), 1);
    for (dom, delete) in [
        (&sprints, "sprint-delete-3"),
        (&releases, "release-delete-1"),
    ] {
        let modal = by_id(dom, &format!("confirm-{delete}"));
        assert!(inside(
            &by_id(dom, &format!("confirm-{delete}-form")),
            &modal
        ));
        let list = &with_any_attr(dom, "data-plan-list")[0];
        for modal in with_class(dom, "modal") {
            assert!(!inside(&modal, list), "the list is a container: it clips");
        }
        // The dialogs of the page itself: "Sign out", of the layout, is a plain form.
        let main = by_id(dom, "content");
        let forms = all_in(&main, |n| {
            html::tag(n).as_deref() == Some("form") && in_dialog(n)
        });
        assert!(!forms.is_empty());
        for form in forms {
            assert_eq!(attr(&form, "hx-swap").as_deref(), Some("none"));
        }
    }
}

/// FR-SPR-049, FR-REL-032: a caller who cannot write gets no "New", no slot of a dialog and no
/// action.
#[test]
fn a_viewer_only_reads_the_planning_lists() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_write = false;
    let mut sprints = w.sprints.clone();
    for view in &mut sprints.page.items {
        *view = common::sprint_view(view.sprint.clone(), false);
    }
    let mut releases = w.releases.clone();
    for view in &mut releases.page.items {
        *view = common::release_view(view.release.clone(), false);
    }
    for dom in [
        sprints_dom(w, &project, &sprints, at(&sprints.page, None)),
        releases_dom(w, &project, &releases, at(&releases.page, None)),
    ] {
        let main = by_id(&dom, "content");
        assert!(
            all_in(&main, |n| CONTROL_ATTRS
                .iter()
                .any(|a| attr(n, a).is_some()))
            .is_empty()
        );
        assert!(all_in(&main, |n| has_class(n, "modal")).is_empty());
        assert!(all_in(&main, |n| attr(n, "data-dialog-slot").is_some()).is_empty());
    }
}

/// FR-SPR-048, FR-REL-034: an empty list says whether the project has none, with "New" for who can
/// write, or the filter matches none, with the way to clear it.
#[test]
fn fr_spr_048_an_empty_planning_list_says_why() {
    let w = world(Variant::Typical);
    for can_write in [false, true] {
        let mut project = w.project.clone();
        project.can_write = can_write;
        for (why, sprint, release) in [
            (
                EmptyPlanningList::Project,
                "No Sprints yet",
                "No Releases yet",
            ),
            (
                EmptyPlanningList::Filter,
                "No Sprints match this filter",
                "No Releases match this filter",
            ),
        ] {
            let sprints = SprintListView {
                empty: Some(why),
                ..common::sprint_list(common::whole(Vec::new()))
            };
            let releases = ReleaseListView {
                empty: Some(why),
                ..common::release_list(common::whole(Vec::new()))
            };
            let place = at(&sprints.page, Some(ListOrder::Desc));
            for (dom, title, path, new) in [
                (
                    sprints_dom(w, &project, &sprints, place),
                    sprint,
                    "/projects/demo/sprints",
                    "New Sprint",
                ),
                (
                    releases_dom(w, &project, &releases, place),
                    release,
                    "/projects/demo/releases",
                    "New Release",
                ),
            ] {
                assert!(plan_rows(&dom).is_empty());
                let empty = &with_any_attr(&dom, "data-wi-empty")[0];
                let (want, clear) = match why {
                    EmptyPlanningList::Project if can_write => (vec![title, new], None),
                    EmptyPlanningList::Project => (vec![title], None),
                    EmptyPlanningList::Filter => (
                        vec![title, "Clear filter"],
                        Some(format!("{path}?order=desc")),
                    ),
                };
                let said: Vec<String> = element_children(empty).iter().map(words).collect();
                assert_eq!(said, want);
                let links = all_in(empty, |n| html::tag(n).as_deref() == Some("a"));
                assert_eq!(links.first().and_then(|a| attr(a, "href")), clear);
            }
        }
    }
}

/// FR-SPR-049, FR-REL-032: the forms of the lists are dialogs, as that of a Work Item: named by
/// their title, with a place for the refusal and the values of what they edit.
#[test]
fn fr_spr_049_the_forms_of_the_lists_are_dialogs() {
    let w = world(Variant::Typical);
    let sprint = &w.sprint_view.sprint;
    let release = &w.release_view.release;
    for (dom, id, title, write, field, value) in [
        (
            sprint_dialog_dom(w, None),
            "sprint-dialog",
            "New Sprint",
            ("hx-post", "/projects/demo/sprints"),
            "sprint-name",
            "",
        ),
        (
            sprint_dialog_dom(w, Some(sprint)),
            "sprint-dialog",
            "Edit Sprint",
            ("hx-patch", "/projects/demo/sprints/3"),
            "sprint-name",
            "Sprint 3",
        ),
        (
            release_dialog_dom(w, None),
            "release-dialog",
            "New Release",
            ("hx-post", "/projects/demo/releases"),
            "release-name",
            "",
        ),
        (
            release_dialog_dom(w, Some(release)),
            "release-dialog",
            "Edit Release",
            ("hx-patch", "/projects/demo/releases/1"),
            "release-name",
            "1.0.0",
        ),
    ] {
        let modal = by_id(&dom, id);
        assert_eq!(attr(&modal, "role").as_deref(), Some("dialog"));
        assert_eq!(attr(&modal, "aria-modal").as_deref(), Some("true"));
        let name = by_id(&dom, &attr(&modal, "aria-labelledby").expect("a label"));
        assert_eq!(text(&name), title);
        let forms = elements(&dom, "form");
        assert_eq!(forms.len(), 1, "{title}");
        assert_eq!(attr(&forms[0], write.0).as_deref(), Some(write.1));
        assert_eq!(attr(&forms[0], "hx-swap").as_deref(), Some("none"));
        assert!(!with_any_attr(&dom, "data-error-box").is_empty(), "{title}");
        let control = by_id(&dom, field);
        assert_eq!(
            attr(&control, "value").unwrap_or_default(),
            value,
            "{title}"
        );
    }
}

/// FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-IDN-035, FR-AUD-024: the message of a refused
/// `state`, `type`, `role` or `action` gives the values accepted, those of the domain; the state of a Work Item keeps its own.
#[test]
fn a_refused_state_names_the_values_accepted() {
    for (field, requirement, literals) in [
        ("state", "FR-SPR-039", SprintState::LITERALS),
        ("state", "FR-REL-031", ReleaseState::LITERALS),
        ("type", "FR-TAG-022", TagType::LITERALS),
        ("role", "FR-ACC-028", Role::LITERALS),
        ("state", "FR-IDN-035", UserState::LITERALS),
        ("action", "FR-AUD-024", AuditAction::LITERALS),
    ] {
        assert_eq!(
            messages::field_message("MALFORMED", field, Some(requirement)),
            format!("Use one of these values: {}.", literals.join(", "))
        );
    }
    assert_ne!(
        messages::field_message("MALFORMED", "state", Some("FR-VIEW-036")),
        messages::field_message("MALFORMED", "state", Some("FR-SPR-039"))
    );
}

/// FR-SPR-040, FR-REL-032: the entries of the navigation ask for the newest first, without a filter;
/// FR-TAG-023, FR-ACC-029: those of the tags and the members state no order either.
#[test]
fn the_navigation_opens_the_planning_lists_newest_first() {
    let w = world(Variant::Typical);
    let dom = render(
        "nav_project",
        &t::layout::NavProject {
            project: &w.project,
            section: "sprints",
        },
    );
    for (path, current) in [
        ("/projects/demo/sprints?order=desc", Some("page")),
        ("/projects/demo/releases?order=desc", None),
        ("/projects/demo/tags", None),
        ("/projects/demo/members", None),
    ] {
        let links = with_attr(&dom, "href", path);
        assert_eq!(links.len(), 1, "{path}");
        assert_eq!(attr(&links[0], "aria-current").as_deref(), current);
    }
}

/// The names of the order control of `dom`: its text and its accessible name.
fn order_control(dom: &Dom) -> (String, Option<String>, Option<String>) {
    let control = &with_any_attr(dom, "data-wi-order")[0];
    (
        text(control),
        attr(control, "aria-label"),
        attr(control, "href"),
    )
}

/// FR-TAG-023: the selector of the tags, `Simple`, `Scoped`, `All`, and the order control, by
/// name.
#[test]
fn fr_tag_023_the_selector_and_the_order_of_the_tags() {
    let w = world(Variant::Typical);
    let path = "/projects/demo/tags";
    let list = TagListView {
        tag_type: Some(TagType::Scoped),
        search: Some("p::1".to_owned()),
        simple: 5,
        scoped: 2,
        all: 7,
        ..w.tags.clone()
    };
    let dom = tags_dom(w, &w.project, &list, at(&list.page, Some(ListOrder::Desc)));
    let kept = "search=p::1&order=desc";
    assert_eq!(
        state_links(&dom),
        [
            ("Simple 5", "?type=simple&", false),
            ("Scoped 2", "?type=scoped&", true),
            ("All 7", "?", false),
        ]
        .map(|(text, query, current)| (
            text.to_owned(),
            format!("{path}{query}{kept}"),
            current
        ))
    );
    let selector = &with_any_attr(&dom, "data-wi-states")[0];
    assert_eq!(attr(selector, "aria-label").as_deref(), Some("Type"));
    assert_eq!(
        order_control(&dom),
        (
            "Name Z to A".to_owned(),
            Some("Order: name Z to A. Show name A to Z".to_owned()),
            Some(format!("{path}?type=scoped&search=p::1&order=asc")),
        )
    );
    assert_eq!(
        pills(&dom)[0],
        (
            "Type".to_owned(),
            "=".to_owned(),
            "scoped".to_owned(),
            "type".to_owned(),
            "scoped".to_owned(),
            format!("{path}?{kept}"),
        )
    );
}

/// FR-ACC-029: the selector of the members, `Owner`, `Member`, `Viewer`, `All`, and the order control,
/// which names the order by name.
#[test]
fn fr_acc_029_the_selector_and_the_order_of_the_members() {
    let w = world(Variant::Typical);
    let path = "/projects/demo/members";
    let list = MemberListView {
        role: Some(Role::Viewer),
        owner: 1,
        member: 2,
        viewer: 3,
        all: 6,
        ..w.members.clone()
    };
    for (order, shown, spoken, other, kept) in [
        (
            None,
            "Name A to Z",
            "Order: name A to Z. Show name Z to A",
            "desc",
            "",
        ),
        (
            Some(ListOrder::Desc),
            "Name Z to A",
            "Order: name Z to A. Show name A to Z",
            "asc",
            "order=desc",
        ),
    ] {
        let dom = members_dom(w, &w.project, &list, at(&list.page, order));
        assert_eq!(
            state_links(&dom),
            [
                ("Owner 1", "role=owner", false),
                ("Member 2", "role=member", false),
                ("Viewer 3", "role=viewer", true),
                ("All 6", "", false),
            ]
            .map(|(text, query, current)| {
                let parts: Vec<&str> = [query, kept]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect();
                (
                    text.to_owned(),
                    with_suffix(path, &parts.join("&")),
                    current,
                )
            })
        );
        assert_eq!(
            order_control(&dom),
            (
                shown.to_owned(),
                Some(spoken.to_owned()),
                Some(format!("{path}?role=viewer&order={other}")),
            )
        );
    }
}

/// FR-TAG-024, FR-TAG-025: a row shows the tag as on a card, which is no link, `#id`, the whole `desc`
/// and the colour as a swatch with its value in text, each only when the tag has it; a viewer sees the
/// same without an action.
#[test]
fn fr_tag_024_a_row_shows_the_tag() {
    let w = world(Variant::Typical);
    let long = "First line.\nSecond line, with more to say.\nThird line.";
    let list = common::tag_list(common::whole(vec![
        common::tag(
            2,
            "prioridade",
            Some("1-critica"),
            Some(0xFF_0000),
            Some(long),
        ),
        common::tag(4, "prioridade", None, None, None),
    ]));
    for can_write in [true, false] {
        let mut project = w.project.clone();
        project.can_write = can_write;
        let dom = tags_dom(w, &project, &list, at(&list.page, None));
        let rows = plan_rows(&dom);
        assert_eq!(rows.len(), 2);
        assert_eq!(plan_row_parts(&rows[1]), ["prioridade", "#4"]);
        let whole = &all_in(&rows[0], |n| has_class(n, "plan-row-whole"))[0];
        assert_eq!(text(whole), long);
        let info = &all_in(&rows[0], |n| has_class(n, "wi-row-meta"))[0];
        assert!(words(info).starts_with("#FF0000"), "{}", words(info));
        let dots: Vec<usize> = rows
            .iter()
            .map(|row| all_in(row, |n| has_class(n, "badge-dot")).len())
            .collect();
        assert_eq!(dots, [1, 0]);
        for (row, written) in rows.iter().zip(["prioridade::1-critica", "prioridade"]) {
            let title = by_id(&dom, &attr(row, "aria-labelledby").expect("a label"));
            assert_eq!(text(&title), written);
            assert_eq!(attr(row, "tabindex").as_deref(), Some("0"));
            assert!(all_in(row, |n| html::tag(n).as_deref() == Some("a")).is_empty());
            let edit = all_in(row, |n| attr(n, "data-row-edit").is_some());
            assert_eq!(edit.len(), usize::from(can_write), "what the row opens");
        }
    }
}

/// FR-ACC-030, FR-ACC-031: a row shows the photo, or an icon, both hidden from assistive technology,
/// the name, which is no link, `#id`, the e-mail and the role; who may not manage the membership sees
/// the same without an action.
#[test]
fn fr_acc_030_a_row_shows_the_member() {
    let w = world(Variant::Typical);
    for can_manage_settings in [true, false] {
        let mut project = w.project.clone();
        project.can_manage_settings = can_manage_settings;
        let dom = members_dom(w, &project, &w.members, at(&w.members.page, None));
        for (row, member) in plan_rows(&dom).iter().zip(&w.members.page.items) {
            let title = by_id(&dom, &attr(row, "aria-labelledby").expect("a label"));
            assert_eq!(Some(text(&title)), member.user.display);
            assert!(all_in(row, |n| html::tag(n).as_deref() == Some("a")).is_empty());
            let avatar = &all_in(row, |n| has_class(n, "avatar"))[0];
            assert_eq!(attr(avatar, "style").is_some(), member.has_photo);
            assert_eq!(text(avatar), "");
            let icons = all_in(avatar, |n| {
                attr(n, "aria-hidden").as_deref() == Some("true")
            });
            assert_eq!(icons.is_empty(), member.has_photo);
            let edit = all_in(row, |n| attr(n, "data-row-edit").is_some());
            assert_eq!(edit.len(), usize::from(can_manage_settings));
        }
    }
}

/// FR-TAG-023, FR-ACC-029: a project without tags says so and offers `New tag` to who can write; a
/// filter that matches nothing offers to clear it; the members have no text for a list without a
/// filter.
#[test]
fn fr_tag_023_fr_acc_029_an_empty_list_says_why() {
    let w = world(Variant::Typical);
    for on in [false, true] {
        let mut project = w.project.clone();
        project.can_write = on;
        project.can_manage_settings = on;
        for (why, tag, member) in [
            (
                EmptyPlanningList::Project,
                if on {
                    vec!["No tags yet", "New tag"]
                } else {
                    vec!["No tags yet"]
                },
                None,
            ),
            (
                EmptyPlanningList::Filter,
                vec!["No tags match this filter", "Clear filter"],
                Some(vec!["No members match this filter", "Clear filter"]),
            ),
        ] {
            let mut tags = common::tag_list(common::whole(Vec::new()));
            tags.empty = Some(why);
            let mut members = common::member_list(common::whole(Vec::new()));
            members.empty = Some(why);
            for (dom, want) in [
                (
                    tags_dom(w, &project, &tags, at(&tags.page, None)),
                    Some(tag),
                ),
                (
                    members_dom(w, &project, &members, at(&members.page, None)),
                    member,
                ),
            ] {
                let said: Option<Vec<String>> = with_any_attr(&dom, "data-wi-empty")
                    .first()
                    .map(|empty| element_children(empty).iter().map(words).collect());
                let want: Option<Vec<String>> =
                    want.map(|texts| texts.into_iter().map(str::to_owned).collect());
                assert_eq!(said, want);
            }
        }
    }
}

/// FR-TAG-026, FR-ACC-032, FR-ACC-033: the forms of the tags and of the members are dialogs, as those
/// of the Sprints; the one that adds a member has the user search outside its form, and the one that
/// edits a member names it.
#[test]
fn fr_tag_026_fr_acc_032_033_the_forms_are_dialogs() {
    let w = world(Variant::Typical);
    let tag = common::tag(7, "priority", Some("high"), None, None);
    let tag_dialog = |tag| {
        render(
            "tag_dialog",
            &TagDialog {
                project: &w.project,
                tag,
                csrf_token: CSRF,
            },
        )
    };
    let add = render(
        "member_add_dialog",
        &MemberAddDialog {
            project: &w.project,
            csrf_token: CSRF,
        },
    );
    for (dom, id, title, write) in [
        (
            tag_dialog(None),
            "tag-dialog",
            "New tag",
            ("hx-post", "/projects/demo/tags"),
        ),
        (
            tag_dialog(Some(&tag)),
            "tag-dialog",
            "Edit tag",
            ("hx-patch", "/projects/demo/tags/7"),
        ),
        (
            add,
            "member-dialog",
            "Add member",
            ("hx-post", "/projects/demo/members"),
        ),
        (
            member_dialog_dom(w),
            "member-dialog",
            "Edit member",
            ("hx-patch", "/projects/demo/members/3"),
        ),
    ] {
        let modal = by_id(&dom, id);
        assert_eq!(attr(&modal, "data-bs-backdrop").as_deref(), Some("static"));
        let name = by_id(&dom, &attr(&modal, "aria-labelledby").expect("a label"));
        assert_eq!(text(&name), title);
        let forms = elements(&dom, "form");
        assert_eq!(forms.len(), 1, "{title}");
        assert_eq!(attr(&forms[0], write.0).as_deref(), Some(write.1));
        assert_eq!(attr(&forms[0], "hx-swap").as_deref(), Some("none"));
        // A refusal is shown in the dialog that holds the form and the search.
        let steps = with_any_attr(&dom, "data-dialog-step");
        assert_eq!(steps.len(), 1, "{title}");
        assert!(inside(&forms[0], &steps[0]), "{title}");
        assert_eq!(with_attr_in(&steps[0], "data-error-box").len(), 1);
        assert_eq!(with_any_attr(&dom, "data-no-answer").len(), 1, "{title}");
        let save: Vec<Node> = form_elements(&dom, &forms[0])
            .into_iter()
            .filter(|n| attr(n, "type").as_deref() == Some("submit"))
            .collect();
        assert_eq!(save.len(), 1, "{title}");
        assert_eq!(text(&save[0]), "Save", "{title}");
        let cancel = cancels(&dom);
        assert_eq!(cancel.len(), 1, "{title}");
        assert_eq!(
            attr(&cancel[0], "data-bs-dismiss").as_deref(),
            Some("modal")
        );
        if title == "Add member" {
            let search = by_id(&dom, "member-search");
            assert!(inside(&search, &steps[0]));
            assert!(form_owner(&dom, &search).is_none());
        }
        if title == "Edit member" {
            assert_eq!(words(&with_class(&dom, "confirm-item")[0]), "Rui Costa #3");
        }
    }
}

/// FR-ACC-032, FR-ACC-033: the dialog that adds a member opens with `viewer` chosen, and the one that
/// edits a member with the role last saved, whichever it is; the roles keep their order in both.
#[test]
fn fr_acc_032_033_the_role_chosen_when_a_dialog_opens() {
    let w = world(Variant::Typical);
    let roles = |dom: &Dom, id: &str| {
        let options = all_in(&by_id(dom, id), |n| {
            html::tag(n).as_deref() == Some("option")
        });
        let said = |list: Vec<&Node>| -> Vec<String> {
            list.into_iter()
                .map(|n| attr(n, "value").expect("a value"))
                .collect()
        };
        assert_eq!(
            said(options.iter().collect()),
            ["owner", "member", "viewer"]
        );
        said(
            options
                .iter()
                .filter(|n| attr(n, "selected").is_some())
                .collect(),
        )
    };
    let add = render(
        "member_add_dialog",
        &MemberAddDialog {
            project: &w.project,
            csrf_token: CSRF,
        },
    );
    assert_eq!(roles(&add, "member-add-role"), ["viewer"]);
    for role in Role::ALL {
        let mut member = w.members.page.items[0].clone();
        member.role = role;
        let edit = render(
            "member_dialog",
            &MemberDialog {
                project: &w.project,
                member: &member,
                csrf_token: CSRF,
            },
        );
        assert_eq!(roles(&edit, "member-role"), [role.as_str()]);
    }
}

/// FR-SPR-049, FR-TAG-026, FR-ACC-032, FR-ACC-033: a dialog of the lists opens with the focus on its
/// first field; the forms of the item pages, which share the fields, do not ask for it.
#[test]
fn a_dialog_of_the_lists_opens_on_its_first_field() {
    let w = world(Variant::Typical);
    let tag = w.tags.page.items.first();
    for (dom, field) in [
        (sprint_dialog_dom(w, None), "sprint-name"),
        (
            sprint_dialog_dom(w, Some(&w.sprint_view.sprint)),
            "sprint-name",
        ),
        (release_dialog_dom(w, None), "release-name"),
        (
            render(
                "tag_dialog",
                &TagDialog {
                    project: &w.project,
                    tag,
                    csrf_token: CSRF,
                },
            ),
            "tag-name",
        ),
        (
            render(
                "member_add_dialog",
                &MemberAddDialog {
                    project: &w.project,
                    csrf_token: CSRF,
                },
            ),
            "member-search",
        ),
        (member_dialog_dom(w), "member-role"),
        (
            render("project_dialog", &ProjectDialog { csrf_token: CSRF }),
            "project-add-name",
        ),
    ] {
        let first = with_any_attr(&dom, "data-dialog-focus");
        assert_eq!(first.len(), 1, "{field}");
        assert_eq!(attr(&first[0], "id").as_deref(), Some(field));
    }
    let form = render(
        "sprint_form",
        &t::planning::SprintForm {
            project: &w.project,
            sprint: &w.sprint_view.sprint,
            csrf_token: CSRF,
        },
    );
    assert!(with_any_attr(&form, "data-dialog-focus").is_empty());
}

/// FR-PLT-018, FR-PLT-019: every confirm dialog of the lists names what it is about, by its name and
/// `#id`, and each trigger has its dialog.
#[test]
fn a_confirm_dialog_of_the_lists_names_its_item() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_manage_settings = true;
    let mut sprints = w.sprints.clone();
    for view in &mut sprints.page.items {
        (view.can_activate, view.can_close, view.can_delete) = (true, true, true);
    }
    let mut releases = w.releases.clone();
    for view in &mut releases.page.items {
        (view.can_release, view.can_delete) = (true, true);
    }
    let mut users = w.admin_users.clone();
    for view in &mut users.page.items {
        (view.can_grant_admin, view.can_remove_admin) = (true, true);
        (view.can_deactivate, view.can_reactivate) = (true, true);
    }
    for (dom, actions) in [
        (
            admin_projects_dom(w, &w.administered, at(&w.administered.page, None)),
            1,
        ),
        (users_dom(w, &users), 4),
        (tokens_dom(w, &w.tokens), 1),
        (
            sprints_dom(w, &w.project, &sprints, at(&sprints.page, None)),
            3,
        ),
        (
            releases_dom(w, &w.project, &releases, at(&releases.page, None)),
            2,
        ),
        (tags_dom(w, &w.project, &w.tags, at(&w.tags.page, None)), 1),
        (
            members_dom(w, &project, &w.members, at(&w.members.page, None)),
            1,
        ),
    ] {
        for row in plan_rows(&dom) {
            let title = by_id(&dom, &attr(&row, "aria-labelledby").expect("a label"));
            let id = &plan_row_parts(&row)[1];
            let triggers = all_in(&row, |n| attr(n, "data-bs-target").is_some());
            assert_eq!(triggers.len(), actions);
            for trigger in triggers {
                let target = attr(&trigger, "data-bs-target").expect("a dialog");
                let modal = by_id(&dom, target.trim_start_matches('#'));
                let named = all_in(&modal, |n| has_class(n, "confirm-item"));
                assert_eq!(named.len(), 1, "{target}");
                assert_eq!(
                    words(&named[0]),
                    format!("{} {id}", words(&title)),
                    "{target}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Administration lists, and lists of projects, boards and tokens (architecture.md)
// ---------------------------------------------------------------------------------------------

fn admin_projects_dom(
    w: &World,
    list: &AdministeredProjectListView,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "admin_projects",
        &AdminProjectsPage {
            caller: &w.caller,
            list,
            at,
        },
    )
}

/// The administration page of `project`, whose id is 5.
fn admin_project_dom(w: &World, project: &ProjectContext, list: &MemberListView) -> Dom {
    render(
        "admin_project",
        &AdminProjectPage {
            caller: &w.caller,
            project,
            id: planner_domain::ids::ProjectId::new(5),
            settings: &w.settings,
            list,
            at: at(&list.page, None),
        },
    )
}

fn users_dom(w: &World, list: &UserListView) -> Dom {
    render(
        "admin_users",
        &AdminUsersPage {
            caller: &w.caller,
            list,
            at: at(&list.page, None),
        },
    )
}

fn audit_dom(
    w: &World,
    list: &AuditListView<ProjectAuditEntity>,
    at: t::pagination::ListAt,
) -> Dom {
    render(
        "project_audit",
        &ProjectAuditPage {
            caller: &w.caller,
            project: Some(&w.project),
            list,
            at,
        },
    )
}

fn central_audit_dom(w: &World, list: &AuditListView<PlatformAuditEntity>) -> Dom {
    render(
        "platform_audit",
        &PlatformAuditPage {
            caller: &w.caller,
            project: None,
            list,
            at: at(&list.page, None),
        },
    )
}

fn projects_dom(w: &World, list: &ProjectListView) -> Dom {
    render(
        "projects",
        &Projects {
            caller: &w.caller,
            list,
            at: at(&list.page, None),
        },
    )
}

fn boards_dom(w: &World, project: &ProjectContext, list: &BoardListView) -> Dom {
    render(
        "boards",
        &BoardsPage {
            caller: &w.caller,
            project,
            list,
            at: at(&list.page, None),
        },
    )
}

fn tokens_dom(w: &World, page: &ResultPage<TokenView>) -> Dom {
    render(
        "tokens",
        &TokensPage {
            caller: &w.caller,
            page,
            at: at(page, None),
        },
    )
}

/// The parts of the top bar of a list, each by its mark: the state selector, the menu of the filter
/// bar and the order control.
const TOP_BAR: [&str; 3] = ["data-wi-states", "data-filter-bar", "data-wi-order"];

/// FR-PRJ-026, FR-PRJ-033, FR-IDN-036, FR-AUD-025, FR-KBN-086, FR-AUTH-072: every other list fills the
/// content area as the Work Item list does: a hidden `h1`, the top bar, then the one list. A list
/// filtered by a text alone has no menu of suggestions, and that of the tokens no filter.
#[test]
fn the_other_lists_have_the_shape_of_the_work_item_list() {
    // The parts of `TOP_BAR`, and the filter bars.
    let text_only = ([false, false, true], 1);
    let whole = ([true, true, true], 1);
    let none = ([false, false, false], 0);
    for variant in Variant::ALL {
        let w = world(variant);
        for (name, dom, parts) in [
            ("project-rows", projects_dom(w, &w.projects), text_only),
            (
                "admin-project-rows",
                admin_projects_dom(w, &w.administered, at(&w.administered.page, None)),
                text_only,
            ),
            (
                "board-rows",
                boards_dom(w, &w.project, &w.boards),
                text_only,
            ),
            ("user-rows", users_dom(w, &w.admin_users), whole),
            (
                "audit-rows",
                audit_dom(w, &w.project_audit, at(&w.project_audit.page, None)),
                whole,
            ),
            ("audit-rows", central_audit_dom(w, &w.platform_audit), whole),
            ("token-rows", tokens_dom(w, &w.tokens), none),
        ] {
            let main = by_id(&dom, "content");
            assert!(all_in(&main, |n| has_class(n, "container-xl")).is_empty());
            assert_eq!(all_in(&main, |n| has_class(n, "container-fluid")).len(), 1);
            assert!(elements(&dom, "table").is_empty(), "{name}");
            assert!(with_class(&dom, "page-header").is_empty(), "{name}");
            assert!(with_class(&dom, "offcanvas").is_empty(), "{name}");
            let headings = elements(&dom, "h1");
            assert_eq!(headings.len(), 1, "{name}");
            assert!(has_class(&headings[0], "visually-hidden"), "{name}");
            let bar = &with_class(&dom, "wi-list-topbar")[0];
            let has = |wanted: &str| {
                let found = with_any_attr(&dom, wanted);
                assert!(found.len() < 2, "{name}: {wanted}");
                assert!(found.iter().all(|n| inside(n, bar)), "{name}: {wanted}");
                !found.is_empty()
            };
            let forms = with_class(&dom, "filter-bar").len();
            assert_eq!((TOP_BAR.map(has), forms), parts, "{name}");
            let [_, has_menu, _] = parts.0;
            assert_eq!(
                !with_any_attr(&dom, "data-filter-step").is_empty(),
                has_menu,
                "{name}"
            );
            let list = &with_any_attr(&dom, "data-plan-list")[0];
            assert!(has_class(list, "wi-list"), "{name}");
            assert!(attr(list, "aria-label").is_some(), "{name}");
            let rows = by_id(&dom, name);
            assert!(inside(&rows, list));
            assert_eq!(element_children(&rows).len(), plan_rows(&dom).len());
            for row in plan_rows(&dom) {
                assert_eq!(attr(&row, "tabindex").as_deref(), Some("0"));
                let title = by_id(&dom, &attr(&row, "aria-labelledby").expect("a label"));
                assert!(inside(&title, &row), "{name}");
            }
            for modal in with_class(&dom, "modal") {
                assert!(!inside(&modal, list), "the list is a container: it clips");
            }
        }
    }
}

/// FR-PRJ-028, FR-IDN-038, FR-AUTH-073, FR-PRJ-034, FR-KBN-087: what the rows of these lists show.
#[test]
fn the_rows_of_the_other_lists() {
    let w = world(Variant::Typical);
    let rows =
        |dom: &Dom| -> Vec<Vec<String>> { plan_rows(dom).iter().map(plan_row_parts).collect() };
    let owner = w.caller.user.display.clone().expect("a name");
    assert_eq!(
        rows(&admin_projects_dom(
            w,
            &w.administered,
            at(&w.administered.page, None)
        )),
        [
            vec![
                "demo".to_owned(),
                "#1".to_owned(),
                "1 member".to_owned(),
                format!("Owners: {owner}"),
                "member".to_owned(),
            ],
            vec![
                "ops".to_owned(),
                "#2".to_owned(),
                "2 members".to_owned(),
                format!("Owners: {owner}, User #42"),
                "viewer".to_owned(),
            ],
            vec![
                "website".to_owned(),
                "#3".to_owned(),
                "3 members".to_owned(),
                format!("Owners: {owner}, User #42, User #43"),
                "owner".to_owned(),
            ],
        ]
    );
    let mut users = w.admin_users.clone();
    users.page.items[1].is_deactivated = true;
    let dom = users_dom(w, &users);
    assert_eq!(
        rows(&dom),
        [
            vec![
                "Admin",
                "#1",
                "admin@example.com",
                "administrator",
                "active"
            ],
            vec!["Rui Costa", "#3", "deactivated"],
        ]
    );
    assert_eq!(with_attr(&dom, "href", "/admin/users/3").len(), 1);
    assert_eq!(
        rows(&tokens_dom(w, &w.tokens)),
        [[
            "Device Ab3dEf6hIj9kLm2nOp5qRs8t",
            "#5",
            "Issued 2026-11-30 14:05:09 UTC",
            "Last use 2026-11-30 14:05:09 UTC",
            "Expires 2026-12-30 14:05:09 UTC",
            "login",
        ]]
    );
    assert_eq!(
        rows(&projects_dom(w, &w.projects)),
        [["demo", "member"], ["ops", "viewer"], ["website", "owner"]]
    );
    let dom = boards_dom(w, &w.project, &w.boards);
    for (row, board) in plan_rows(&dom).iter().zip(&w.boards.page.items) {
        let columns = board.columns.iter().filter(|c| c.tag.is_some()).count();
        assert_eq!(
            all_in(row, |n| has_class(n, "wi-row-tag")).len(),
            columns,
            "one tag for each column"
        );
        assert!(
            all_in(row, |n| html::tag(n).as_deref() == Some("a"))
                .iter()
                .all(|a| attr(a, "href")
                    == Some(format!("/projects/demo/boards/{}", board.id.get())))
        );
    }
}

/// FR-AUD-026, FR-AUD-027: an entry names its object by type and id and has no link and no action.
#[test]
fn fr_aud_027_an_entry_has_no_link_and_no_action() {
    let w = world(Variant::Typical);
    for (dom, titles) in [
        (
            audit_dom(w, &w.project_audit, at(&w.project_audit.page, None)),
            vec!["created work item #123", "modified comment #7"],
        ),
        (
            central_audit_dom(w, &w.platform_audit),
            vec!["created project #1"],
        ),
    ] {
        let rows = plan_rows(&dom);
        assert_eq!(rows.len(), titles.len());
        for (row, title) in rows.iter().zip(titles) {
            assert_eq!(plan_row_parts(row)[0], title);
            assert!(
                all_in(row, |n| matches!(
                    html::tag(n).as_deref(),
                    Some("a" | "button")
                ))
                .is_empty()
            );
        }
    }
}

/// FR-IDN-036, FR-AUD-025: the state selectors, and what every address of these lists keeps.
#[test]
fn the_selectors_of_the_users_and_of_the_audit_log() {
    let w = world(Variant::Typical);
    let users = UserListView {
        state: Some(UserState::Active),
        search: Some("ana".to_owned()),
        active: 5,
        deactivated: 2,
        all: 7,
        ..w.admin_users.clone()
    };
    assert_eq!(
        state_links(&users_dom(w, &users)),
        [
            ("Active 5", "?state=active&search=ana", true),
            ("Deactivated 2", "?state=deactivated&search=ana", false),
            ("All 7", "?search=ana", false),
        ]
        .map(|(text, query, current)| (
            text.to_owned(),
            format!("/admin/users{query}"),
            current
        ))
    );
    let log = AuditListView {
        action: Some(AuditAction::Modify),
        from: Some(common::date(2026, 12, 1)),
        to: Some(common::date(2026, 12, 7)),
        create: 1,
        modify: 2,
        delete: 3,
        all: 6,
        ..w.project_audit.clone()
    };
    let dom = audit_dom(w, &log, at(&log.page, Some(ListOrder::Asc)));
    let path = "/projects/demo/audit";
    let kept = "from=2026-12-01&to=2026-12-07&order=asc";
    let links: Vec<(String, bool)> = state_links(&dom)
        .into_iter()
        .map(|(_, href, current)| (href, current))
        .collect();
    assert_eq!(
        links,
        [
            (format!("{path}?action=create&{kept}"), false),
            (format!("{path}?action=modify&{kept}"), true),
            (format!("{path}?action=delete&{kept}"), false),
            (format!("{path}?{kept}"), false),
        ]
    );
    let shown: Vec<(String, String)> = pills(&dom)
        .into_iter()
        .map(|pill| (pill.2, pill.5))
        .collect();
    assert_eq!(
        shown,
        [
            ("modify".to_owned(), format!("{path}?{kept}")),
            (
                "2026-12-01".to_owned(),
                format!("{path}?action=modify&to=2026-12-07&order=asc")
            ),
            (
                "2026-12-07".to_owned(),
                format!("{path}?action=modify&from=2026-12-01&order=asc")
            ),
        ]
    );
}

/// FR-AUD-030, FR-AUD-031: the suggestions of an audit log are in the page: the action with its values,
/// and the two days, whose step holds the token to complete; the one input of a day says that it is in
/// UTC and is no field of the form, which is asked for before the page is left.
#[test]
fn fr_aud_030_the_days_of_the_audit_filter() {
    let w = world(Variant::Typical);
    let dom = audit_dom(w, &w.project_audit, at(&w.project_audit.page, None));
    let steps: Vec<(Option<String>, Option<String>)> = with_any_attr(&dom, "data-filter-step")
        .iter()
        .map(|n| (attr(n, "data-filter-step"), attr(n, "data-filter-for")))
        .collect();
    let step = |step: &str, field: Option<&str>| (Some(step.to_owned()), field.map(str::to_owned));
    assert_eq!(
        steps,
        [
            step("field", None),
            step("op", Some("action")),
            step("value", Some("action")),
            step("op", Some("from")),
            step("value", Some("from")),
            step("op", Some("to")),
            step("value", Some("to")),
        ]
    );
    assert_eq!(with_any_attr(&dom, "data-filter-day").len(), 2);
    for field in ["from", "to"] {
        assert_eq!(with_attr(&dom, "name", field).len(), 1, "{field}: a token");
    }
    let form = &with_any_attr(&dom, "data-filter-ask")[0];
    let day = &with_attr(&dom, "type", "date")[0];
    assert!(inside(day, form));
    assert_eq!(attr(day, "name"), None);
    assert!(attr(day, "aria-label").is_some_and(|label| label.contains("UTC")));
    // No other list has a day, or is asked for.
    for dom in [
        users_dom(w, &w.admin_users),
        sprints_dom(w, &w.project, &w.sprints, at(&w.sprints.page, None)),
    ] {
        assert!(with_any_attr(&dom, "data-filter-date").is_empty());
        assert!(with_any_attr(&dom, "data-filter-ask").is_empty());
    }
}

/// FR-PRJ-030, FR-PRJ-035, FR-IDN-040, FR-AUD-029, FR-KBN-089, FR-AUTH-072: an empty list says why, with
/// the way out of it.
#[test]
fn an_empty_list_of_the_others_says_why() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_manage_settings = false;
    let said = |dom: &Dom| -> Vec<String> {
        assert!(plan_rows(dom).is_empty());
        element_children(&with_any_attr(dom, "data-wi-empty")[0])
            .iter()
            .map(words)
            .collect()
    };
    for (why, projects, administered, boards, entries) in [
        (
            EmptyPlanningList::Project,
            vec!["No projects"],
            vec!["No projects yet", "New project"],
            vec!["No boards yet"],
            vec!["No entries yet"],
        ),
        (
            EmptyPlanningList::Filter,
            vec!["No projects match this filter", "Clear filter"],
            vec!["No projects match this filter", "Clear filter"],
            vec!["No boards match this filter", "Clear filter"],
            vec!["No entries match this filter", "Clear filter"],
        ),
    ] {
        let mut list = common::project_list(common::whole(Vec::new()));
        list.empty = Some(why);
        assert_eq!(said(&projects_dom(w, &list)), projects);
        let mut list = common::administered_list(&list, &w.caller.user);
        list.empty = Some(why);
        let dom = admin_projects_dom(w, &list, at(&list.page, None));
        assert_eq!(said(&dom), administered);
        let mut list = common::board_list(common::whole(Vec::new()));
        list.empty = Some(why);
        assert_eq!(said(&boards_dom(w, &project, &list)), boards);
        let mut list = common::audit_list(common::whole(Vec::new()));
        list.empty = Some(why);
        assert_eq!(said(&audit_dom(w, &list, at(&list.page, None))), entries);
    }
    let mut list = common::user_list(common::whole(Vec::new()));
    list.empty = Some(EmptyPlanningList::Filter);
    assert_eq!(
        said(&users_dom(w, &list)),
        ["No users match this filter", "Clear filter"]
    );
    assert_eq!(
        said(&tokens_dom(w, &common::whole(Vec::new()))),
        ["No active tokens"]
    );
}

/// FR-AUTH-074: the confirmation of a revocation says what stops and how to go on, by the kind of token.
#[test]
fn fr_auth_074_a_revocation_says_what_stops() {
    let w = world(Variant::Typical);
    for (kind, command) in [
        (TokenKind::Login, "run planner auth login there."),
        (TokenKind::SetupToken, "run planner auth setup-token."),
    ] {
        let mut token = w.token.clone();
        token.kind = kind;
        let dom = tokens_dom(w, &common::whole(vec![token]));
        let modal = words(&by_id(&dom, "confirm-token-revoke-5"));
        assert!(modal.contains(command), "{modal}");
    }
}

/// FR-PLT-044: the administration pages and those of the own profile have their navigation, whose entry
/// of the page is current; the administration page of a project and the profile of a user that an
/// administrator opens have that of the administration (FR-PLT-041, FR-IDN-038).
#[test]
fn fr_plt_044_the_pages_have_their_navigation() {
    let w = world(Variant::Typical);
    let profile = |base: ProfilePath| {
        render(
            "profile_page",
            &ProfilePage {
                caller: &w.caller,
                profile: &w.profile,
                base,
            },
        )
    };
    let current = |dom: &Dom| -> Vec<Option<String>> {
        with_attr(dom, "aria-current", "page")
            .iter()
            .filter(|a| has_class(a, "nav-link"))
            .map(|a| attr(a, "href"))
            .collect()
    };
    for (dom, path) in [
        (
            admin_projects_dom(w, &w.administered, at(&w.administered.page, None)),
            "/admin/projects",
        ),
        (users_dom(w, &w.admin_users), "/admin/users"),
        (central_audit_dom(w, &w.platform_audit), "/admin/audit"),
        (projects_dom(w, &w.projects), "/projects"),
        (tokens_dom(w, &w.tokens), "/tokens"),
        (profile(ProfilePath::Own), "/profile"),
        (
            admin_project_dom(w, &w.project, &w.members),
            "/admin/projects",
        ),
        // The own profile too, when it is opened as an administrator.
        (
            profile(ProfilePath::Admin(w.profile.user.id)),
            "/admin/users",
        ),
    ] {
        assert_eq!(current(&dom), [Some(path.to_owned())]);
        let own = with_attr(&dom, "href", "/tokens")
            .iter()
            .filter(|a| has_class(a, "nav-link"))
            .count();
        let of_the_user = ["/profile", "/tokens"].contains(&path);
        assert_eq!(own, usize::from(of_the_user), "{path}");
    }
}

/// FR-PRJ-029: the dialog of a new project keeps the search of the owners out of the form, and the places
/// that `planner.js` needs for those chosen; its Cancel closes it.
#[test]
fn fr_prj_029_the_dialog_of_a_new_project() {
    let dom = render("project_dialog", &ProjectDialog { csrf_token: CSRF });
    let form = &elements(&dom, "form")[0];
    assert_eq!(attr(form, "hx-post").as_deref(), Some("/admin/projects"));
    assert_eq!(attr(form, "hx-swap").as_deref(), Some("none"));
    assert!(!inside(&by_id(&dom, "project-owner-search"), form));
    let owners = &with_any_attr(&dom, "data-owners")[0];
    for place in [
        "data-owners-none",
        "data-owners-chosen",
        "data-owners-search",
        "data-owners-found",
        "data-owners-all",
        "data-owners-status",
    ] {
        let found = with_any_attr(&dom, place);
        assert_eq!(found.len(), 1, "{place}");
        assert!(inside(&found[0], owners), "{place}");
    }
    let found = cancels(&dom);
    assert_eq!(found.len(), 1);
    assert_eq!(attr(&found[0], "data-bs-dismiss").as_deref(), Some("modal"));
}

// ---------------------------------------------------------------------------------------------
// Administration page of a project (FR-PRJ-036…041; architecture.md)
// ---------------------------------------------------------------------------------------------

/// FR-PRJ-036, FR-PRJ-037, FR-PRJ-040: the header, the description and the members, in this order; the
/// name and the id are text; the ways to the Overview page and to the deletion.
#[test]
fn fr_prj_036_037_the_administration_page_of_a_project() {
    for variant in Variant::ALL {
        let w = world(variant);
        let mut project = w.project.clone();
        project.role = None;
        project.can_manage_settings = true;
        let name = project.name.as_str();
        let dom = admin_project_dom(w, &project, &w.members);
        let main = by_id(&dom, "content");
        let headings: Vec<String> = all_in(&main, |n| {
            ["h1", "h2"]
                .iter()
                .any(|tag| html::tag(n).as_deref() == Some(*tag))
                && !with_any_attr(&dom, "data-plan-row")
                    .iter()
                    .any(|row| inside(n, row))
        })
        .iter()
        .map(words)
        .collect();
        assert_eq!(headings, [name, "Description", "Members"]);
        let header = &with_class(&dom, "admin-project-header")[0];
        let said = words(header);
        assert!(
            said.contains("#5 · The name and the id of a project cannot be changed."),
            "{said}"
        );
        assert!(all_in(header, |n| html::tag(n).as_deref() == Some("input")).is_empty());
        let open: Vec<_> = all_in(header, |n| html::tag(n).as_deref() == Some("a"))
            .iter()
            .map(|a| (words(a), attr(a, "href")))
            .collect();
        assert_eq!(
            open,
            [("Open project".to_owned(), Some(format!("/projects/{name}")))]
        );
        let delete = &all_in(header, |n| html::tag(n).as_deref() == Some("button"))[0];
        assert_eq!(words(delete), "Delete");
        assert_eq!(
            attr(delete, "data-bs-target").as_deref(),
            Some("#confirm-project-delete-5")
        );
        let modal = words(&by_id(&dom, "confirm-project-delete-5"));
        for part in ["Delete this project?", name, "#5", "This cannot be undone."] {
            assert!(modal.contains(part), "{part}: {modal}");
        }
        assert_eq!(
            attr(&by_id(&dom, "confirm-project-delete-5-form"), "hx-delete"),
            Some(format!("/admin/projects/{name}"))
        );
        // The writes are those of the project's own pages.
        let found = controls(&dom);
        for control in [
            format!("hx-get /projects/{name}/edit"),
            format!("hx-get /projects/{name}/members/new"),
        ] {
            assert!(found.contains(&control), "{control}: {found:?}");
        }
        for modal in with_class(&dom, "modal") {
            let list = &with_any_attr(&dom, "data-plan-list")[0];
            assert!(!inside(&modal, list), "the list is a container: it clips");
        }
    }
}

/// FR-PRJ-039: the member list of the page is that of the project, but for the path of its links.
#[test]
fn fr_prj_039_the_two_pages_have_one_member_list() {
    let w = world(Variant::Typical);
    let mut project = w.project.clone();
    project.can_manage_settings = true;
    let mut list = w.members.clone();
    list.role = Some(Role::Owner);
    list.search = Some("a b".to_owned());
    list.page.total = 120;
    let parts = |dom: &Dom, path: &str| -> Vec<String> {
        let parts = [
            with_class(dom, "wi-list-topbar")[0].clone(),
            with_any_attr(dom, "data-plan-list")[0].clone(),
        ];
        let mut found = Vec::new();
        for part in &parts {
            html::walk(part, &mut |n| {
                for name in ["href", "action", "hx-get", "data-bs-target", "aria-label"] {
                    if let Some(value) = attr(n, name) {
                        found.push(format!("{name} {}", value.replace(path, "<page>")));
                    }
                }
            });
            found.push(words(part));
        }
        found
    };
    let own = parts(
        &members_dom(w, &project, &list, at(&list.page, None)),
        "/projects/demo/members?",
    );
    let administered = parts(
        &admin_project_dom(w, &project, &list),
        "/admin/projects/demo?",
    );
    let bare = |found: Vec<String>, path: &str| -> Vec<String> {
        found
            .into_iter()
            .map(|part| {
                if part == format!("action {path}") || part == format!("href {path}") {
                    part.replace(path, "<page>")
                } else {
                    part
                }
            })
            .collect()
    };
    let own = bare(own, "/projects/demo/members");
    assert!(own.iter().any(|part| part.starts_with("href <page>")));
    assert_eq!(own, bare(administered, "/admin/projects/demo"));
}

/// FR-PRJ-038, FR-VIEW-115: three lines and a dialog on the administration page, six lines and a form
/// in the place of the block on the Overview page; the dialog names the project, holds the text and has
/// a Cancel.
#[test]
fn fr_prj_038_the_description_is_edited_in_a_dialog() {
    let w = world(Variant::Typical);
    for (place, lines, target) in [
        (
            DescPlace::Overview,
            "planner-long-6",
            "closest .project-desc",
        ),
        (
            DescPlace::Administration,
            "planner-long-3",
            "#project-dialog-slot",
        ),
    ] {
        let mut project = w.project.clone();
        project.can_manage_settings = true;
        let dom = render(
            "project_desc",
            &ProjectDesc {
                project: &project,
                settings: &w.settings,
                place,
            },
        );
        assert_eq!(with_class(&dom, lines).len(), 1, "{place:?}");
        let edit = &elements(&dom, "button")[0];
        assert_eq!(attr(edit, "hx-target").as_deref(), Some(target));
        assert!(attr(edit, "autofocus").is_some(), "{place:?}");
    }
    let dom = project_desc_dialog_dom(w);
    let form = &elements(&dom, "form")[0];
    assert_eq!(attr(form, "hx-target").as_deref(), Some(".project-desc"));
    assert_eq!(attr(form, "hx-swap").as_deref(), Some("outerHTML"));
    assert_eq!(words(&with_class(&dom, "confirm-item")[0]), "demo");
    let field = by_id(&dom, "project-desc");
    assert!(attr(&field, "data-dialog-focus").is_some());
    let stored = w.settings.desc.as_ref().expect("a description");
    assert_eq!(text(&field).trim(), stored.as_str().trim());
    let found = cancels(&dom);
    assert_eq!(found.len(), 1);
    assert_eq!(attr(&found[0], "data-bs-dismiss").as_deref(), Some("modal"));
}

/// FR-PRJ-027, FR-PRJ-028: a row of the administration list opens the administration page of its
/// project, `new` included, and "New project" the dialog, which is at an address of its own.
#[test]
fn fr_prj_028_a_row_opens_the_administration_page() {
    let w = world(Variant::Typical);
    let mut list = w.administered.clone();
    list.page.items[0].name =
        planner_domain::values::ProjectName::new("new").expect("a project name");
    let dom = admin_projects_dom(w, &list, at(&list.page, None));
    for (row, project) in plan_rows(&dom).iter().zip(&list.page.items) {
        let links = all_in(row, |n| html::tag(n).as_deref() == Some("a"));
        assert_eq!(links.len(), 1);
        assert_eq!(
            attr(&links[0], "href"),
            Some(format!("/admin/projects/{}", project.name.as_str()))
        );
    }
    let found = controls(&dom);
    assert!(found.contains("hx-delete /admin/projects/new"), "{found:?}");
    assert!(found.contains("hx-get /admin/new-project"), "{found:?}");
}
