//! WEBSITE pages of Work Items, comments and tag application (FR-VIEW-002, FR-VIEW-006,
//! FR-WI-*, FR-CLS-*, FR-CMT-*, FR-TAG-005, FR-TAG-006; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/workitems` | GET (the filter, `order`, `limit`, `page`), POST (`context`) | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh`; with `context=board`, `HX-Redirect` to the board as shown |
//! | `/projects/{p}/workitems/new` | GET (`parent`) | fragment: create dialog |
//! | `/projects/{p}/workitems/bulk` | GET, POST (repeated `wiid`, `add_tags` and `remove_tags`; `state`, `assignee`, `sprint`, `release`, `parent`) | fragment: the fields of the bulk edit / its outcome |
//! | `/projects/{p}/workitems/bulk/fields` | GET (repeated `kind`) | fragment: which of those fields the kinds admit |
//! | `/projects/{p}/workitems/bulk/parents` | GET (`q`, repeated `kind`) | fragment: the Work Items that can be the parent of a bulk edit |
//! | `/projects/{p}/workitems/{id}` | GET (`children_limit`, `children_page`, `activity`, `activity_order`, `activity_limit`, `activity_page`), PATCH, DELETE | page: the Work Item page / fragment: a section / empty, or `HX-Redirect` to the list from the page |
//! | `/projects/{p}/workitems/{id}/panel` | GET | fragment: the content of the board drawer |
//! | `/projects/{p}/workitems/{id}/panel/{section}` | GET (`edit`, `place`) | fragment: one section of the drawer or of the page, or its edit form |
//! | `/projects/{p}/workitems/{id}/close` | POST | fragment: the section `main` |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | fragment: the section `main` |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE | fragment: the tags shown |
//! | `/projects/{p}/workitems/{id}/links/new` | GET | fragment: the form that adds a blocking link |
//! | `/projects/{p}/workitems/{id}/links/search` | GET (`q`, `role`) | fragment: the Work Items a new link may name |
//! | `/projects/{p}/workitems/{id}/comments` | GET (`page`, `limit`, `order`), POST (`limit`) | fragment: the comments of the drawer, or the activity of the page |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET (`limit`) | fragment: comment form of the drawer |
//! | `/projects/{p}/comments/{id}` | GET, PATCH (`text`), DELETE (`page`, `limit`) | fragment: comment; after `DELETE`, as after a creation |
//! | `/projects/{p}/comments/{id}/edit` | GET | fragment: text form |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE (`shown`) | fragment: the section of the blocking links of the Work Item named by `shown` |
//!
//! A blocking-link request carries `shown`, the Work Item displayed on the page: in the query
//! string for `DELETE`, as a form field or in the query string for `PUT`. A `shown` that is
//! missing or names neither `{id}` nor `{blocked_id}` is refused with 400 `INVALID_REQUEST`
//! (P6) before the business operation runs (web-api.md WEBSITE routes, Blocking-link
//! requests).
//!
//! A write states where it comes from (`Place`): `place=page` on the item page, `drawer=1` in
//! the drawer (form field, or query string). The success response is the same section in both:
//! after `PATCH`, the one named by `section`, or nothing without one; after `close` and
//! `reopen`, the section `main`; after a tag write, the tags shown. From the drawer, the body of
//! each card of the Work Item on the board shown, or of its row in the Work Item list shown,
//! follows, out of band (FR-KBN-076, FR-KBN-077, FR-KBN-079, FR-VIEW-060; web-api.md WEBSITE
//! routes, Write responses); `HX-Current-URL` tells the board or the list. The item page reads
//! itself again instead (FR-VIEW-075).
//!
//! The comments section needs the Work Item id as a business output, not one built from the path
//! (LA10): the list of comments and each write of a comment give it. A handler of an operation that
//! the WEB API offers too asks for the operation first, so that both give the same refusal (LA35);
//! what its page needs besides comes in the output, or is read after.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{
    ActivityInput, ActivityShow, AssigneeOptions, BoardReadInput, BulkEditInput, CommentPatch,
    CommentView, FilterInput, FilterMode, FilterOptions, FilterView, LinkRole, NewCommentInput,
    NewWorkItemInput, ProjectContext, ResultPage, TagOptions, UserInput, WorkItemActivityView,
    WorkItemDetail, WorkItemListInput, WorkItemPageView, WorkItemPanelView, WorkItemPatch,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::ids::WorkItemId;

use super::boards::{
    board_return, current_board, current_list, not_found, redirect_to, split_query,
};
use super::extract::{
    Act, Fields, HX_CURRENT_URL, ListRequest, Web, WebError, WebPath, WebQuery, WebResult,
    WebState, Write, page_input, parse_page,
};
use super::render::{
    empty, fragment, fragment_with, page, refresh, render_buffer, rendered, replace_url,
    see_other_to,
};
use crate::filter::{self, WEB_LIST_KEYS};
use crate::http::p4_origin::PublicOrigin;
use crate::templates::activity::{
    ACTIVITY, ACTIVITY_LIMIT, ACTIVITY_ORDER, ACTIVITY_PAGE, Activity, ActivityAt, ActivitySection,
    show_param,
};
use crate::templates::boards::{CardBody, ColumnTag};
use crate::templates::comments::{CommentEdit, CommentForm, CommentFragment, Comments, CommentsAt};
use crate::templates::pagination::{self, ListAddress, page_count};
use crate::templates::work_items::{
    CHILDREN_LIMIT, CHILDREN_PAGE, ChildrenAt, ItemUrl, PanelChoices, PanelPlace, PanelSection,
    RowPlace, WorkItemBulk, WorkItemBulkFields, WorkItemBulkParents, WorkItemBulkResult,
    WorkItemDetailPage, WorkItemForm, WorkItemLinks, WorkItemLinksForm, WorkItemLinksResults,
    WorkItemList, WorkItemPanel, WorkItemPanelField, WorkItemPanelMain, WorkItemPanelTags,
    WorkItemRowBody,
};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/workitems", get(list::<S>).post(create::<S>))
        .route("/projects/{p}/workitems/new", get(new_form::<S>))
        .route(
            "/projects/{p}/workitems/bulk",
            get(bulk_form::<S>).post(bulk_edit::<S>),
        )
        .route("/projects/{p}/workitems/bulk/fields", get(bulk_fields::<S>))
        .route(
            "/projects/{p}/workitems/bulk/parents",
            get(bulk_parents::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}",
            get(detail::<S>).patch(update::<S>).delete(delete::<S>),
        )
        .route("/projects/{p}/workitems/{id}/panel", get(panel::<S>))
        .route(
            "/projects/{p}/workitems/{id}/panel/{section}",
            get(panel_section::<S>),
        )
        .route("/projects/{p}/workitems/{id}/close", post(close::<S>))
        .route("/projects/{p}/workitems/{id}/reopen", post(reopen::<S>))
        .route(
            "/projects/{p}/workitems/{id}/tags/{tag_id}",
            put(apply_tag::<S>).delete(remove_tag::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            put(add_blocking::<S>).delete(remove_blocking::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/links/new",
            get(link_form::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/links/search",
            get(link_search::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/comments",
            get(comments::<S>).post(create_comment::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/comments/new",
            get(comment_form::<S>),
        )
        .route(
            "/projects/{p}/comments/{id}",
            get(comment::<S>)
                .patch(update_comment::<S>)
                .delete(delete_comment::<S>),
        )
        .route("/projects/{p}/comments/{id}/edit", get(comment_edit::<S>))
}

/// `GET /projects/{p}/workitems` (the filter, `order`, `limit`, `page`): the list with its filter bar.
/// A request whose query string is not the canonical form of its filter, `order`, `limit` and `page`, or
/// whose page is beyond the last, is answered with one 303 to the canonical address of the page
/// to show (FR-VIEW-035…055, FR-PLT-030, FR-PLT-032; web-api.md Work Item filter, List pages).
async fn list<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (filter, params) = split_query(&web, query.0, WEB_LIST_KEYS)?;
    let page_number = web.page_number("page", params.page.as_deref())?;
    let request = ListRequest::new(page_number, params.limit, params.order);
    let input = WorkItemListInput {
        filter,
        page: request.input.clone(),
    };
    let view = web
        .run(
            web.services
                .work_items()
                .list_work_item_rows(&web.caller, &p, &input),
        )
        .await?;
    let path = web.in_project(&p, "/workitems")?;
    let at = request.at(&view.page);
    let address = ListAddress {
        path: path.as_str(),
        query: filter::canonical(&view.filter),
        order: at.order,
        limit: at.limit,
    };
    let shown =
        pagination::beyond(page_number, view.page.total, view.page.limit).unwrap_or(page_number);
    let canonical = pagination::href(address, shown).to_string();
    // A canonical filter carries no `?` of its own.
    if uri.query().unwrap_or_default() != canonical.split_once('?').map_or("", |(_, q)| q) {
        return Ok(see_other_to(&canonical));
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &WorkItemList {
            caller: &web.ctx,
            project: &project,
            rows: &view,
            at,
        },
    ))
}

/// `POST /projects/{p}/workitems` (`context`): `HX-Refresh`; created from a board column
/// (`context=board`, FR-KBN-042), 200 with `HX-Redirect` to the board as shown.
async fn create<S: IServices>(
    WebPath(p): WebPath<String>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(
        &form,
        &[
            "kind",
            "title",
            "desc",
            "parent",
            "planstart",
            "planend",
            "starteddt",
            "sprint",
            "release",
            "assignee",
            "context",
        ],
        &["tag"],
    )?;
    let input = NewWorkItemInput {
        kind: form.text("kind"),
        title: form.text("title"),
        desc: form.text("desc"),
        parent: form.text("parent"),
        planstart: form.text("planstart"),
        planend: form.text("planend"),
        starteddt: form.text("starteddt"),
        sprint: form.text("sprint"),
        release: form.text("release"),
        // Empty is no assignee (web-api.md WEBSITE routes, Assignee controls; FR-WI-038).
        assignee: form.text("assignee").map(UserInput::Id),
        // The repeated field `tag` (FR-WI-039).
        tags: form.texts("tag"),
    };
    web.run(
        web.services
            .work_items()
            .create_work_item(&web.caller, &p, &input),
    )
    .await?;
    if form.get("context") == Some("board") {
        return Ok(redirect_to(&board_return(
            &state.site.public_origin,
            &headers,
            &p,
            &web.in_project(&p, "/boards")?,
            None,
        )));
    }
    Ok(refresh())
}

/// `GET /projects/{p}/workitems/new` (`parent`): the create dialog, with the level of the `POST`;
/// with `parent`, that Work Item is filled in and only the kinds it admits are offered
/// (FR-VIEW-063, FR-VIEW-076).
async fn new_form<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["parent"], &[])?;
    let parent = query.get("parent");
    let options = web
        .run(
            web.services
                .views()
                .creation_options(&web.caller, &p, parent),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemForm {
            options: &options,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/bulk`: the fields of the bulk edit, with the level of the `POST`
/// (FR-VIEW-095).
async fn bulk_form<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let views = web.services.views();
    let assignees = web.run(views.assignee_options(&web.caller, &p)).await?;
    let options = web.run(views.bulk_edit_options(&web.caller, &p)).await?;
    let tags = web.run(views.tag_options(&web.caller, &p)).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemBulk {
            project: &project,
            assignees: &assignees,
            options: &options,
            tags: &tags,
        },
    ))
}

/// The change of the field `name` of a bulk edit: `none` clears it (FR-VIEW-095); any other value is
/// passed on as given, an empty one being no change.
#[allow(
    clippy::option_option,
    reason = "as a PATCH: omitted is unchanged, `none` clears (web-api.md Representation)"
)]
fn bulk_change(form: &Fields, name: &str) -> Option<Option<String>> {
    form.text(name)
        .map(|value| Some(value).filter(|value| value != "none"))
}

/// `POST /projects/{p}/workitems/bulk`: the outcome of the bulk edit, 200 also when some Work Items
/// were refused; a refusal of the whole operation is the error fragment (FR-VIEW-098…103).
async fn bulk_edit<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    // `q` is the text of the search for a parent, which is in the form and changes nothing.
    web.accept(
        &form,
        &["state", "assignee", "sprint", "release", "parent", "q"],
        &["wiid", "add_tags", "remove_tags"],
    )?;
    let input = BulkEditInput {
        wiids: form.texts("wiid"),
        state: form.patch_text("state"),
        assignee: bulk_change(&form, "assignee").map(|user| user.map(UserInput::Id)),
        add_tags: form.texts("add_tags"),
        remove_tags: form.texts("remove_tags"),
        sprint: bulk_change(&form, "sprint"),
        release: bulk_change(&form, "release"),
        parent: bulk_change(&form, "parent"),
    };
    let result = web
        .run(
            web.services
                .work_items()
                .bulk_update_work_items(&web.caller, &p, &input),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemBulkResult {
            // Its text only, with no read: nothing can hide the outcome of the changes made.
            project: &web.project_name(&p)?,
            result: &result,
            request_id: web.request_id.as_str(),
        },
    ))
}

/// `GET /projects/{p}/workitems/bulk/fields` (repeated `kind`): which fields the bulk edit admits for
/// Work Items of these kinds, and why not (FR-VIEW-096).
async fn bulk_fields<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &[], &["kind"])?;
    let fields = web
        .run(
            web.services
                .work_items()
                .bulk_edit_fields(&web.caller, &p, &kinds(&query)),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemBulkFields { fields: &fields },
    ))
}

/// The repeated parameter `kind`, as given.
fn kinds(query: &Fields) -> Vec<String> {
    query.all("kind").map(str::to_owned).collect()
}

/// `GET /projects/{p}/workitems/bulk/parents` (`q`, repeated `kind`): the first open Work Items
/// found by `title` or `#<id>` that can be the parent of every kind `kind` (FR-VIEW-095). Nothing
/// without a text.
async fn bulk_parents<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["q"], &["kind"])?;
    let text = query.get("q").unwrap_or_default();
    let found = web
        .run(
            web.services
                .work_items()
                .parent_candidates(&web.caller, &p, &kinds(&query), text),
        )
        .await?;
    Ok(found.map_or_else(empty, |found| {
        fragment(StatusCode::OK, &WorkItemBulkParents { found: &found })
    }))
}

/// The activity that the address `query` of an item page asks for: absent or empty is the
/// default, any other value than those of [`show_param`] and the orders that the business layer
/// reads is 400 `INVALID_REQUEST` (FR-VIEW-083).
fn activity_at<S: IServices>(web: &Web<S>, query: &Fields) -> Result<ActivityAt, WebError> {
    let show = parse_show(web.once(query, ACTIVITY)?.unwrap_or_default()).ok_or_else(|| {
        web.invalid(format!(
            "The parameter `{ACTIVITY}` is neither `comments` nor `history`."
        ))
    })?;
    let order = match web.once(query, ACTIVITY_ORDER)?.unwrap_or_default() {
        "" => None,
        text => {
            let order = web.services.work_items().list_order(Some(text));
            Some(order.ok_or_else(|| {
                web.invalid(format!(
                    "The parameter `{ACTIVITY_ORDER}` is neither `asc` nor `desc`."
                ))
            })?)
        }
    };
    Ok(ActivityAt {
        show,
        order,
        limit: web.page_limit(web.once(query, ACTIVITY_LIMIT)?)?,
        page: web.page_of(query, ACTIVITY_PAGE)?,
    })
}

/// The value `text` of the parameter `activity`.
fn parse_show(text: &str) -> Option<ActivityShow> {
    if text.is_empty() {
        return Some(ActivityShow::All);
    }
    [ActivityShow::Comments, ActivityShow::History]
        .into_iter()
        .find(|show| show_param(*show) == Some(text))
}

/// The page `at` of the activity of the Work Item `id`.
async fn read_activity<S: IServices>(
    web: &Web<S>,
    p: &str,
    id: u32,
    at: ActivityAt,
) -> Result<WorkItemActivityView, WebError> {
    let input = ActivityInput {
        show: at.show,
        page: page_input(
            at.page,
            at.limit.map(|limit| limit.to_string()),
            at.order.map(|order| order.as_param().to_owned()),
        ),
    };
    web.run(
        web.services
            .work_items()
            .work_item_activity(&web.caller, p, id, &input),
    )
    .await
}

/// `GET /projects/{p}/workitems/{id}` (`children_limit`, `children_page`, `activity`,
/// `activity_order`, `activity_limit`, `activity_page`): the Work Item page, with a page of its
/// children and one of its activity, chosen independently, as the size of each (FR-VIEW-065,
/// FR-PLT-030, FR-PLT-040). A page beyond the last of either list is
/// answered with one 303 to the address with both pages corrected (FR-PLT-032).
async fn detail<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(
        &query,
        &[
            CHILDREN_LIMIT,
            CHILDREN_PAGE,
            ACTIVITY,
            ACTIVITY_ORDER,
            ACTIVITY_LIMIT,
            ACTIVITY_PAGE,
        ],
        &[],
    )?;
    let children_at = ChildrenAt {
        page: web.page_of(&query, CHILDREN_PAGE)?,
        limit: web.page_limit(web.once(&query, CHILDREN_LIMIT)?)?,
    };
    let at = activity_at(&web, &query)?;
    let item = web
        .run(
            web.services
                .work_items()
                .work_item_page(&web.caller, &p, id),
        )
        .await?;
    let children_input = WorkItemListInput {
        filter: FilterInput {
            pairs: vec![("parent".to_owned(), id.to_string())],
        },
        page: page_input(
            children_at.page,
            children_at.limit.map(|limit| limit.to_string()),
            None,
        ),
    };
    let children = web
        .run(
            web.services
                .work_items()
                .list_work_item_rows(&web.caller, &p, &children_input),
        )
        .await?
        .page;
    let activity = read_activity(&web, &p, id, at).await?;
    let last = (
        pagination::beyond(children_at.page, children.total, children.limit),
        pagination::beyond(at.page, activity.page.total, activity.page.limit),
    );
    if last != (None, None) {
        let name = web.project_name(&p)?;
        let item = ItemUrl {
            project: name.as_str(),
            wiid: id,
            children: ChildrenAt {
                page: last.0.unwrap_or(children_at.page),
                ..children_at
            },
            activity: at.at_page(last.1.unwrap_or(at.page)),
        };
        return Ok(see_other_to(&item.to_string()));
    }
    let project = web.project(&p).await?;
    let choices = Choices::read(&web, &project).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &WorkItemDetailPage {
            caller: &web.ctx,
            project: &project,
            page: &item,
            children: &children,
            children_at,
            activity: Activity::new(
                &project.name,
                item.panel.detail.item.id,
                &activity,
                children_at,
                at,
            ),
            choices: choices.as_ref().map(Choices::as_choices),
        },
    ))
}

/// `PATCH /projects/{p}/workitems/{id}`: the section named by `section`, if any; from the drawer,
/// with the out-of-band card bodies.
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(
        &form,
        &[
            "kind",
            "title",
            "desc",
            "parent",
            "planstart",
            "planend",
            "starteddt",
            "starteddt_stored",
            "sprint",
            "release",
            "assignee",
            SECTION,
            PLACE,
            "drawer",
        ],
        &[],
    )?;
    let place = Place::of(&form, &Fields::default());
    let section = saved_section(&web, &form)?;
    let patch = WorkItemPatch {
        kind: form.patch_text("kind"),
        title: form.patch_text("title"),
        desc: form.patch_text("desc"),
        parent: form.patch_text("parent"),
        planstart: form.patch_text("planstart"),
        planend: form.patch_text("planend"),
        starteddt: form.patch_text("starteddt"),
        // The value shown: the control edits whole seconds (TOQ-050).
        starteddt_stored: form.text("starteddt_stored"),
        sprint: form.patch_text("sprint"),
        release: form.patch_text("release"),
        // The assignee select: empty unassigns, a number assigns; absent (any other field) leaves
        // the assignee unchanged (web-api.md WEBSITE routes, Assignee controls).
        assignee: form.text("assignee").map(|id| Some(UserInput::Id(id))),
    };
    web.run(
        web.services
            .work_items()
            .update_work_item(&web.caller, &p, id, &patch),
    )
    .await?;
    let cards = place.cards(&web, &state, &headers, &p, id).await;
    match section {
        Some(section) => section_saved(&web, &p, id, section, place, &cards).await,
        None => Ok(rendered(StatusCode::OK, cards)),
    }
}

/// The parameter naming the section that a write re-renders.
const SECTION: &str = "section";

/// The `section` of a write: absent for a value saved as soon as it is chosen,
/// whose control stays as it is; a section edited by a form (FR-KBN-077); any other value is
/// 400 `INVALID_REQUEST` (P6).
fn saved_section<S: IServices>(
    web: &Web<S>,
    form: &Fields,
) -> Result<Option<PanelSection>, WebError> {
    let Some(name) = form.get(SECTION) else {
        return Ok(None);
    };
    PanelSection::from_name(name)
        .filter(|section| section.has_form())
        .map(Some)
        .ok_or_else(|| {
            web.invalid(format!(
                "The parameter `{SECTION}` does not name a section with a form."
            ))
        })
}

/// The Work Item `id` as the sections of `place` show it, and their place.
async fn read_sections<S: IServices>(
    web: &Web<S>,
    p: &str,
    id: u32,
    place: Place,
) -> Result<(WorkItemPanelView, PanelPlace), WebError> {
    let items = web.services.work_items();
    match place {
        Place::Drawer => {
            let view = web.run(items.work_item_panel(&web.caller, p, id)).await?;
            Ok((view, PanelPlace::Drawer))
        }
        Place::Page => {
            let page: WorkItemPageView = web.run(items.work_item_page(&web.caller, p, id)).await?;
            let at = PanelPlace::of_page(&page);
            Ok((page.panel, at))
        }
    }
}

/// The answer to a form saved in the drawer or on the item page: the section `section` of the
/// Work Item `id` as now stored, followed by `cards`.
async fn section_saved<S: IServices>(
    web: &Web<S>,
    p: &str,
    id: u32,
    section: PanelSection,
    place: Place,
    cards: &str,
) -> WebResult {
    let (view, at) = read_sections(web, p, id, place).await?;
    let project = web.project(p).await?;
    if section == PanelSection::Main {
        return Ok(fragment_with(
            StatusCode::OK,
            &WorkItemPanelMain {
                project: &project,
                view: &view,
                edit: false,
                place: at,
                csrf_token: web.csrf(),
            },
            cards,
        ));
    }
    Ok(fragment_with(
        StatusCode::OK,
        &WorkItemPanelField {
            project: &project,
            view: &view,
            section,
            edit: false,
            // The page has the link in its header, which it reads again.
            oob_parent: section == PanelSection::Parent && place == Place::Drawer,
            place: at,
            choices: None,
            csrf_token: web.csrf(),
        },
        cards,
    ))
}

/// Where a request of a Work Item comes from (web-api.md WEBSITE routes, Write responses;
/// FR-KBN-044, FR-VIEW-073): the item page says `place=page`, in the form or the query string;
/// the drawer, which says `drawer=1`, is any other request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The drawer of a board or of the Work Item list.
    Drawer,
    /// The item page.
    Page,
}

/// The parameter of [`Place`].
const PLACE: &str = "place";

/// The parameters of a request that state its [`Place`].
const PLACES: &[&str] = &[PLACE, "drawer"];

impl Place {
    /// The place that `form` or `query` states.
    fn of(form: &Fields, query: &Fields) -> Self {
        if [form, query].iter().any(|f| f.get(PLACE) == Some("page")) {
            Self::Page
        } else {
            Self::Drawer
        }
    }

    /// The out-of-band body of the cards of `id` on the board shown, or of its row in the Work
    /// Item list shown (`HX-Current-URL`): empty on the item page and on any other page.
    async fn cards<S: IServices>(
        self,
        web: &Web<S>,
        state: &WebState<S>,
        headers: &HeaderMap,
        p: &str,
        id: u32,
    ) -> String {
        if self == Self::Page {
            return String::new();
        }
        let public = &state.site.public_origin;
        if let Some((board, _, query)) = current_board(public, headers, p) {
            Self::board_cards(web, p, id, board, query).await
        } else if let Some(query) = current_list(public, headers, p) {
            Self::list_row(web, p, id, query).await
        } else {
            String::new()
        }
    }

    /// The body of the cards of `id` on the board `board`, read under `search=#<id>` and linking
    /// its tags with the filter `query` of the board: empty for a Work Item the board does not
    /// show. A failed read leaves the cards as they are: the write itself succeeded.
    async fn board_cards<S: IServices>(
        web: &Web<S>,
        p: &str,
        id: u32,
        board: u16,
        query: &str,
    ) -> String {
        let Ok(project) = web
            .services
            .projects()
            .project_context(&web.caller, p)
            .await
        else {
            return String::new();
        };
        let shown = FilterInput {
            pairs: filter::query_pairs(Some(query)),
        };
        let applied = web
            .services
            .views()
            .resolve_filter(
                &web.caller,
                p,
                FilterView::Board,
                &shown,
                FilterMode::Remembered,
            )
            .await
            .unwrap_or_default();
        let input = BoardReadInput {
            filter: FilterInput {
                pairs: vec![("search".to_owned(), format!("#{id}"))],
            },
            recent: Vec::new(),
        };
        let Ok(view) = web
            .services
            .boards()
            .get_board(&web.caller, p, board, &input)
            .await
        else {
            return String::new();
        };
        let Some(card) = view
            .columns
            .iter()
            .flat_map(|c| c.cards.items.iter())
            .find(|c| c.item.id.get() == id)
        else {
            return String::new();
        };
        let body = CardBody {
            project: &project,
            board_id: board,
            body_column: None,
            column_tag: ColumnTag::default(),
            card,
            filter: &applied,
            oob: true,
        };
        render_buffer(&body).unwrap_or_else(|error| {
            tracing::error!(%error, "card body render failed");
            String::new()
        })
    }

    /// The body of the row of `id` in the Work Item list, linking its tags with the filter,
    /// the order and the page size of `query`, whether or not the Work Item still satisfies the filter: the list is
    /// read again when the drawer closes (FR-VIEW-060). A failed read leaves the row as it is.
    async fn list_row<S: IServices>(web: &Web<S>, p: &str, id: u32, query: &str) -> String {
        let Ok((shown, params)) = filter::split(filter::query_pairs(Some(query)), WEB_LIST_KEYS)
        else {
            return String::new();
        };
        let Ok(project) = web
            .services
            .projects()
            .project_context(&web.caller, p)
            .await
        else {
            return String::new();
        };
        let applied = web
            .services
            .views()
            .resolve_filter(
                &web.caller,
                p,
                FilterView::List,
                &shown,
                FilterMode::Remembered,
            )
            .await
            .unwrap_or_default();
        let Ok(row) = web
            .services
            .work_items()
            .work_item_row(&web.caller, p, id)
            .await
        else {
            return String::new();
        };
        let body = WorkItemRowBody {
            project: &project,
            row: &row,
            filter: &applied,
            order: web
                .services
                .work_items()
                .list_order(params.order.as_deref()),
            // One that a list refuses is left out: the change itself succeeded.
            limit: web.page_limit(params.limit.as_deref()).unwrap_or_default(),
            oob: true,
            place: RowPlace::LIST,
        };
        render_buffer(&body).unwrap_or_else(|error| {
            tracing::error!(%error, "row body render failed");
            String::new()
        })
    }
}

/// `DELETE /projects/{p}/workitems/{id}`: empty from the drawer, whose page `planner.js` updates
/// (FR-VIEW-060); from the item page, `HX-Redirect` to the Work Item list as its navigation entry
/// opens it (FR-VIEW-055, FR-VIEW-068).
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    Act(web): Act<S>,
) -> WebResult {
    web.accept(&query, PLACES, &[])?;
    web.run(
        web.services
            .work_items()
            .delete_work_item(&web.caller, &p, id),
    )
    .await?;
    Ok(match Place::of(&Fields::default(), &query) {
        Place::Drawer => empty(),
        Place::Page => redirect_to(&web.in_project(&p, "/workitems?state=open&order=desc")?),
    })
}

/// What the drawer and the item page offer for the fields saved as soon as a value is chosen ([`PanelChoices`]).
struct Choices {
    assignees: AssigneeOptions,
    options: FilterOptions,
    tags: TagOptions,
}

impl Choices {
    /// The choices of `project`; `None`, with no read, for a caller who may not write, whom the
    /// drawer and the item page offer no control (FR-KBN-073, FR-VIEW-072).
    async fn read<S: IServices>(
        web: &Web<S>,
        project: &ProjectContext,
    ) -> Result<Option<Self>, WebError> {
        if !project.can_write {
            return Ok(None);
        }
        let (views, p) = (web.services.views(), project.name.as_str());
        Ok(Some(Self {
            assignees: web.run(views.assignee_options(&web.caller, p)).await?,
            options: web.run(views.filter_options(&web.caller, p)).await?,
            tags: web.run(views.tag_options(&web.caller, p)).await?,
        }))
    }

    /// The choices as the templates borrow them.
    const fn as_choices(&self) -> PanelChoices<'_> {
        PanelChoices {
            assignees: &self.assignees,
            options: &self.options,
            tags: &self.tags,
        }
    }
}

/// `GET /projects/{p}/workitems/{id}/panel`: the content of the board drawer, with its header out
/// of band (FR-KBN-073 to FR-KBN-075).
async fn panel<S: IServices>(web: Web<S>, WebPath((p, id)): WebPath<(String, u32)>) -> WebResult {
    let view = web
        .run(
            web.services
                .work_items()
                .work_item_panel(&web.caller, &p, id),
        )
        .await?;
    let project = web.project(&p).await?;
    let choices = Choices::read(&web, &project).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemPanel {
            project: &project,
            view: &view,
            choices: choices.as_ref().map(Choices::as_choices),
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/{id}/panel/{section}` (`edit`, `place`): one section of the drawer,
/// or with `place=page` of the item page, as now stored; with `edit=1`, its form, with the level of the `PATCH` (FR-KBN-076, FR-KBN-077). An
/// unknown section, or `edit=1` on a section without a form, is 404.
async fn panel_section<S: IServices>(
    web: Web<S>,
    WebPath((p, id, section)): WebPath<(String, u32, String)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["edit", PLACE], &[])?;
    let edit = query.get("edit") == Some("1");
    let section = PanelSection::from_name(&section)
        .filter(|section| !edit || section.has_form())
        .ok_or_else(|| not_found(&web, "The drawer has no such section."))?;
    let project = if edit {
        web.run(web.services.projects().write_context(&web.caller, &p))
            .await?
    } else {
        web.project(&p).await?
    };
    let place = Place::of(&Fields::default(), &query);
    let (view, at) = read_sections(&web, &p, id, place).await?;
    if section == PanelSection::Main {
        return Ok(fragment(
            StatusCode::OK,
            &WorkItemPanelMain {
                project: &project,
                view: &view,
                edit,
                place: at,
                csrf_token: web.csrf(),
            },
        ));
    }
    let choices = if section.has_choices() {
        Choices::read(&web, &project).await?
    } else {
        None
    };
    Ok(fragment(
        StatusCode::OK,
        &WorkItemPanelField {
            project: &project,
            view: &view,
            section,
            edit,
            oob_parent: false,
            place: at,
            choices: choices.as_ref().map(Choices::as_choices),
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/workitems/{id}/close`: the section `main`; from the drawer, with the
/// out-of-band card bodies.
async fn close<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, PLACES, &[])?;
    web.run(
        web.services
            .work_items()
            .close_work_item(&web.caller, &p, id),
    )
    .await?;
    let place = Place::of(&form, &Fields::default());
    let cards = place.cards(&web, &state, &headers, &p, id).await;
    section_saved(&web, &p, id, PanelSection::Main, place, &cards).await
}

/// `POST /projects/{p}/workitems/{id}/reopen`: the section `main`; from the drawer, with the
/// out-of-band card bodies.
async fn reopen<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, PLACES, &[])?;
    web.run(
        web.services
            .work_items()
            .reopen_work_item(&web.caller, &p, id),
    )
    .await?;
    let place = Place::of(&form, &Fields::default());
    let cards = place.cards(&web, &state, &headers, &p, id).await;
    section_saved(&web, &p, id, PanelSection::Main, place, &cards).await
}

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}`, `{tag_id}` being the id of the tag or its
/// written form, as on the WEB API (FR-TAG-021): the tags shown, without those that the tag
/// applied replaced; `planner.js` clears these in the list of tags too (FR-KBN-076).
async fn apply_tag<S: IServices>(
    WebPath((p, id, tag)): WebPath<(String, u32, String)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&query, PLACES, &[])?;
    web.accept(&form, PLACES, &[])?;
    let applied = web
        .run(
            web.services
                .work_items()
                .apply_tag(&web.caller, &p, id, &tag),
        )
        .await?;
    let cards = Place::of(&form, &query)
        .cards(&web, &state, &headers, &p, id)
        .await;
    Ok(tags(&applied.detail, &cards))
}

/// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}`: the tags shown.
async fn remove_tag<S: IServices>(
    WebPath((p, id, tag)): WebPath<(String, u32, String)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.accept(&query, PLACES, &[])?;
    let detail = web
        .run(
            web.services
                .work_items()
                .remove_tag(&web.caller, &p, id, &tag),
        )
        .await?;
    let cards = Place::of(&Fields::default(), &query)
        .cards(&web, &state, &headers, &p, id)
        .await;
    Ok(tags(&detail, &cards))
}

/// The tags of `detail` as the drawer and the item page show them, followed by `cards`.
fn tags(detail: &WorkItemDetail, cards: &str) -> Response {
    fragment_with(
        StatusCode::OK,
        &WorkItemPanelTags { tags: &detail.tags },
        cards,
    )
}

/// `GET /projects/{p}/workitems/{id}/links/new`: the form that adds a blocking link, with the
/// level of the `PUT` (FR-VIEW-078).
async fn link_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemLinksForm {
            project: &project,
            wiid: detail.item.id,
            can_block: detail.can_block,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/{id}/links/search` (`q`, `role`): the first Work Items found by
/// `title` or `#<id>` that a new blocking link may name (FR-VIEW-078). Without a text it answers
/// nothing. A `role` that is missing or unknown is 400 `INVALID_REQUEST` (P6).
async fn link_search<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["role", "q"], &[])?;
    let role = query
        .get("role")
        .and_then(LinkRole::from_literal)
        .ok_or_else(|| {
            web.invalid("The parameter `role` is neither `blocked_by` nor `blocks`.".to_owned())
        })?;
    let text = query.get("q").unwrap_or_default();
    let Some(found) = web
        .run(
            web.services
                .work_items()
                .link_candidates(&web.caller, &p, id, role, text),
        )
        .await?
    else {
        return Ok(empty());
    };
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemLinksResults {
            project: &project,
            wiid: id,
            role,
            found: &found,
        },
    ))
}

/// `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}` (`shown`, form field or query): the
/// blocking links of the Work Item `shown`.
async fn add_blocking<S: IServices>(
    WebPath((p, id, blocked_id)): WebPath<(String, u32, u32)>,
    WebQuery(query): WebQuery,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&query, &[SHOWN, PLACE], &[])?;
    // `wiid` is the Work Item chosen in the form, whose radio buttons send it; the address names it.
    web.accept(&form, &[SHOWN, "wiid"], &[])?;
    let shown = shown(
        &web,
        form.get(SHOWN).or_else(|| query.get(SHOWN)),
        id,
        blocked_id,
    )?;
    web.run(
        web.services
            .work_items()
            .add_blocking(&web.caller, &p, id, blocked_id),
    )
    .await?;
    blocks(&web, &p, shown).await
}

/// `DELETE /projects/{p}/workitems/{id}/blocks/{blocked_id}` (`shown`, query): the blocking
/// links of the Work Item `shown`.
async fn remove_blocking<S: IServices>(
    WebPath((p, id, blocked_id)): WebPath<(String, u32, u32)>,
    WebQuery(query): WebQuery,
    Act(web): Act<S>,
) -> WebResult {
    web.accept(&query, &[SHOWN, PLACE], &[])?;
    let shown = shown(&web, query.get(SHOWN), id, blocked_id)?;
    web.run(
        web.services
            .work_items()
            .remove_blocking(&web.caller, &p, id, blocked_id),
    )
    .await?;
    blocks(&web, &p, shown).await
}

/// The parameter naming the Work Item displayed on the page of a blocking-link request.
const SHOWN: &str = "shown";

/// The `shown` of a blocking-link request: present, a number, and one of the two ends of the
/// link, else 400 `INVALID_REQUEST` (P6; web-api.md WEBSITE routes, Blocking-link requests).
fn shown<S: IServices>(
    web: &Web<S>,
    value: Option<&str>,
    id: u32,
    blocked_id: u32,
) -> Result<u32, WebError> {
    match web.number::<u32>(SHOWN, value)? {
        Some(shown) if shown == id || shown == blocked_id => Ok(shown),
        Some(_) => Err(web.invalid(format!(
            "The parameter `{SHOWN}` must name one of the two Work Items of the link."
        ))),
        None => Err(web.invalid(format!("The parameter `{SHOWN}` is missing."))),
    }
}

/// The section of the blocking links of the Work Item `shown`, read after the change.
async fn blocks<S: IServices>(web: &Web<S>, p: &str, shown: u32) -> WebResult {
    let item = web
        .run(
            web.services
                .work_items()
                .work_item_page(&web.caller, p, shown),
        )
        .await?;
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemLinks {
            project: &project,
            page: &item,
        },
    ))
}

/// The page of the comments, or of the activity, that a section answers with (web-api.md List pages, Writes:
/// comments).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// This page, or the last one when it no longer exists.
    Page(u32),
    /// The page that holds a comment just created: the last one, or the first when the newest
    /// come first.
    New,
}

/// The search for the page of a list that a write answers with, one read at a time.
#[derive(Debug, Clone, Copy)]
struct PageSeek {
    /// The page to read.
    number: u32,
    /// The last page is wanted, whatever `number` is.
    last: bool,
}

impl PageSeek {
    /// True when `page`, just read, is the one wanted; otherwise `number` is the page to read
    /// next: the last one. Each further read goes to a lower page, but the one read that looks for
    /// the last.
    const fn found<T>(&mut self, page: &ResultPage<T>) -> bool {
        let count = page_count(page.total, page.limit);
        let count = if count == 0 { 1 } else { count };
        if self.number > count || (self.last && self.number < count) {
            self.number = count;
            self.last = false;
            false
        } else {
            true
        }
    }
}

/// The comments section of the drawer for the Work Item `id`, at the page `wanted` of the size
/// `limit` and in the order `order`, both as given. The first thing asked is the list, whose refusals are those of the WEB API.
async fn comments_section<S: IServices>(
    web: &Web<S>,
    p: &str,
    id: u32,
    wanted: Wanted,
    (limit, order): (Option<String>, Option<String>),
) -> WebResult {
    let mut seek = match wanted {
        Wanted::Page(number) => PageSeek {
            number,
            last: false,
        },
        Wanted::New => PageSeek {
            number: 1,
            last: true,
        },
    };
    let list = loop {
        let list = web
            .run(web.services.comments().list_comments(
                &web.caller,
                p,
                id,
                &page_input(seek.number, limit.clone(), order.clone()),
            ))
            .await?;
        if seek.found(&list.page) {
            break list;
        }
    };
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &Comments {
            project: &project,
            wiid: list.wiid,
            page: &list.page,
            number: seek.number,
            limit: limit.is_some().then_some(list.page.limit),
        },
    ))
}

/// The section `#activity` of the Work Item `wiid` after a comment write on its page, with
/// `HX-Replace-Url`, the address showing it (FR-VIEW-084): what the address shown asks for, at
/// the page `wanted`.
async fn activity_section<S: IServices>(
    web: &Web<S>,
    p: &str,
    wiid: WorkItemId,
    shown: ItemShown,
    wanted: Wanted,
) -> WebResult {
    let mut at = shown.activity;
    let last = match wanted {
        Wanted::Page(number) => {
            at.page = number;
            false
        }
        Wanted::New => {
            at.page = 1;
            // The history holds no comment.
            if at.show == ActivityShow::History {
                at.show = ActivityShow::All;
            }
            !at.newest_first()
        }
    };
    let mut seek = PageSeek {
        number: at.page,
        last,
    };
    let view = loop {
        at.page = seek.number;
        let view = read_activity(web, p, wiid.get(), at).await?;
        if seek.found(&view.page) {
            break view;
        }
    };
    let project = web.project(p).await?;
    let mut response = fragment(
        StatusCode::OK,
        &ActivitySection {
            project: &project,
            wiid,
            activity: Activity::new(&project.name, wiid, &view, shown.children, at),
            csrf_token: web.csrf(),
        },
    );
    let address = ItemUrl {
        project: project.name.as_str(),
        wiid: wiid.get(),
        children: shown.children,
        activity: at,
    };
    replace_url(&mut response, &address.to_string());
    Ok(response)
}

/// What an item page shows of its two lists, from its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ItemShown {
    /// The part of the children.
    children: ChildrenAt,
    /// The part of the activity.
    activity: ActivityAt,
}

/// The address of the page that sends a write of a comment, and what it shows if it is an item page.
#[derive(Debug, Clone, Copy)]
struct SentFrom<'h> {
    path: &'h str,
    shown: ItemShown,
}

impl<'h> SentFrom<'h> {
    /// The page that `HX-Current-URL` names. Read before the write, so that the refusal of a page
    /// size comes with nothing changed.
    ///
    /// # Errors
    ///
    /// The refusal of a page size, as the business layer gives it.
    fn of<S: IServices>(
        web: &Web<S>,
        public: &PublicOrigin,
        headers: &'h HeaderMap,
    ) -> Result<Self, WebError> {
        let (path, query) = headers
            .get(&HX_CURRENT_URL)
            .and_then(|url| public.same_origin_path(url.to_str().ok()?))
            .and_then(|address| address.split_once('?'))
            .unwrap_or_default();
        Ok(Self {
            path,
            shown: ItemShown::read(web, &Fields(filter::query_pairs(Some(query))))?,
        })
    }

    /// What the item page of `wiid` shows: the default when the request comes from another page.
    fn item(&self, p: &str, wiid: WorkItemId) -> ItemShown {
        if self.path == ItemUrl::new(p, wiid.get()).to_string() {
            self.shown
        } else {
            ItemShown {
                children: ChildrenAt::FIRST,
                activity: ActivityAt::FIRST,
            }
        }
    }
}

impl ItemShown {
    /// What the item page of the query string `query` shows; the default for each parameter that is
    /// absent or malformed, except a page size, which the business layer refuses.
    fn read<S: IServices>(web: &Web<S>, query: &Fields) -> Result<Self, WebError> {
        let page = |name| query.get(name).and_then(parse_page).unwrap_or(1);
        Ok(Self {
            children: ChildrenAt {
                page: page(CHILDREN_PAGE),
                limit: web.page_limit(query.get(CHILDREN_LIMIT))?,
            },
            activity: ActivityAt {
                show: query.get(ACTIVITY).and_then(parse_show).unwrap_or_default(),
                order: web
                    .services
                    .work_items()
                    .list_order(query.get(ACTIVITY_ORDER)),
                limit: web.page_limit(query.get(ACTIVITY_LIMIT))?,
                page: page(ACTIVITY_PAGE),
            },
        })
    }
}

/// `GET /projects/{p}/workitems/{id}/comments` (`page`, `limit`, `order`): the comments section rendered for the
/// board drawer; a page beyond the last gives the last (web-api.md List pages, Drawer).
async fn comments<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let wanted = Wanted::Page(request.page);
    let place = (request.input.limit, request.input.order);
    comments_section(&web, &p, id, wanted, place).await
}

/// `POST /projects/{p}/workitems/{id}/comments` (`kind`, `text`; `limit`, query): the comments
/// section of the drawer, or the activity of the item page, at the page that holds the new comment.
async fn create_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&query, &["limit"], &[])?;
    web.accept(&form, &["kind", "text", PLACE, "drawer"], &[])?;
    // Both before the write: a page size refused changes nothing.
    let limit = web.page_limit(query.get("limit"))?;
    let from = SentFrom::of(&web, &state.site.public_origin, &headers)?;
    let input = NewCommentInput {
        kind: form.text("kind"),
        text: form.text("text"),
    };
    let view = web
        .run(
            web.services
                .comments()
                .create_comment(&web.caller, &p, id, &input),
        )
        .await?;
    let wiid = view.comment.wiid();
    match Place::of(&form, &Fields::default()) {
        Place::Drawer => {
            let place = (limit.map(|limit| limit.to_string()), None);
            comments_section(&web, &p, wiid.get(), Wanted::New, place).await
        }
        Place::Page => activity_section(&web, &p, wiid, from.item(&p, wiid), Wanted::New).await,
    }
}

/// `GET /projects/{p}/workitems/{id}/comments/new` (`limit`): the comment form of the drawer, with
/// the level of the `POST`.
async fn comment_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["limit", "drawer"], &[])?;
    let limit = web.page_limit(query.get("limit"))?;
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &CommentForm {
            project: &project,
            wiid: detail.item.id,
            drawer: true,
            limit,
            csrf_token: web.csrf(),
        },
    ))
}

/// The place of a comment that its request states: in the drawer, the page of the section and its
/// size, in the `page` and the `limit` of the address; on the item page, what the page shows (web-api.md List pages, Writes:
/// comments).
#[derive(Debug, Clone, Copy)]
enum CommentPlace {
    /// The drawer, at this page of the comments, of this size when one was chosen.
    Drawer(u32, Option<u16>),
    /// The item page.
    Page,
}

impl CommentPlace {
    /// The place that `query` states; a malformed `page`, or a name that states no place, is 400
    /// `INVALID_REQUEST`, and a `limit` that a list refuses is refused as the list does.
    fn of<S: IServices>(web: &Web<S>, query: &Fields) -> Result<Self, WebError> {
        web.accept(query, &["page", "limit", "drawer", PLACE], &[])?;
        let limit = web.page_limit(query.get("limit"))?;
        Ok(match Place::of(&Fields::default(), query) {
            Place::Drawer => Self::Drawer(web.page_of(query, "page")?, limit),
            Place::Page => Self::Page,
        })
    }

    /// The place as the templates take it, for a comment of `wiid`.
    fn at(self, from: &SentFrom<'_>, p: &str, wiid: WorkItemId) -> CommentsAt {
        match self {
            Self::Drawer(page, limit) => CommentsAt::Drawer { page, limit },
            Self::Page => {
                let shown = from.item(p, wiid);
                CommentsAt::Page {
                    children: shown.children,
                    activity: shown.activity,
                }
            }
        }
    }
}

/// The fragment of one comment; the item page shows the photo of its author too.
async fn comment_fragment<S: IServices>(
    web: &Web<S>,
    from: &SentFrom<'_>,
    p: &str,
    view: &CommentView,
    place: CommentPlace,
) -> WebResult {
    let project = web.project(p).await?;
    let photo = match place {
        CommentPlace::Drawer(..) => false,
        CommentPlace::Page => {
            web.run(
                web.services
                    .identity()
                    .user_card(&web.caller, view.author.id.get()),
            )
            .await?
            .has_photo
        }
    };
    Ok(fragment(
        StatusCode::OK,
        &CommentFragment {
            project: &project,
            view,
            at: place.at(from, p, view.comment.wiid()),
            photo,
        },
    ))
}

/// `GET /projects/{p}/comments/{id}`: the comment.
async fn comment<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> WebResult {
    let place = CommentPlace::of(&web, &query)?;
    let from = SentFrom::of(&web, &state.site.public_origin, &headers)?;
    let view = web
        .run(web.services.comments().get_comment(&web.caller, &p, id))
        .await?;
    comment_fragment(&web, &from, &p, &view, place).await
}

/// `PATCH /projects/{p}/comments/{id}` (`text`): the comment.
async fn update_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["text"], &[])?;
    let place = CommentPlace::of(&web, &query)?;
    let from = SentFrom::of(&web, &state.site.public_origin, &headers)?;
    let patch = CommentPatch {
        text: form.patch_text("text"),
    };
    let view = web
        .run(
            web.services
                .comments()
                .update_comment(&web.caller, &p, id, &patch),
        )
        .await?;
    comment_fragment(&web, &from, &p, &view, place).await
}

/// `DELETE /projects/{p}/comments/{id}` (`page`, `limit`): the comments section of the drawer, or the
/// activity of the item page, at the page shown, or the last one when the deletion emptied it.
async fn delete_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    let place = CommentPlace::of(&web, &query)?;
    let from = SentFrom::of(&web, &state.site.public_origin, &headers)?;
    let wiid = web
        .run(web.services.comments().delete_comment(&web.caller, &p, id))
        .await?;
    match place {
        CommentPlace::Drawer(page, limit) => {
            let place = (limit.map(|limit| limit.to_string()), None);
            comments_section(&web, &p, wiid.get(), Wanted::Page(page), place).await
        }
        CommentPlace::Page => {
            let shown = from.item(&p, wiid);
            let wanted = Wanted::Page(shown.activity.page);
            activity_section(&web, &p, wiid, shown, wanted).await
        }
    }
}

/// `GET /projects/{p}/comments/{id}/edit`: the text form, with the rights of the `PATCH`.
async fn comment_edit<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> WebResult {
    let place = CommentPlace::of(&web, &query)?;
    let from = SentFrom::of(&web, &state.site.public_origin, &headers)?;
    let view = web
        .run(
            web.services
                .comments()
                .edit_comment_form(&web.caller, &p, id),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &CommentEdit {
            project: &project,
            view: &view,
            at: place.at(&from, &p, view.comment.wiid()),
            csrf_token: web.csrf(),
        },
    ))
}
