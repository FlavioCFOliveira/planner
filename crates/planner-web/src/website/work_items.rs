//! WEBSITE pages of Work Items, comments and tag application (FR-VIEW-002, FR-VIEW-006,
//! FR-WI-*, FR-CLS-*, FR-CMT-*, FR-TAG-005, FR-TAG-006; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/workitems` | GET (the filter, `order`, `page`), POST (`context`) | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh`; with `context=board`, `HX-Redirect` to the board as shown |
//! | `/projects/{p}/workitems/new` | GET | fragment: create dialog |
//! | `/projects/{p}/workitems/{id}` | GET (`children_page`, `comments_page`), PATCH, DELETE | page: `WorkItemDetail` with tags, links, children and comments / fragment: summary / empty |
//! | `/projects/{p}/workitems/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/workitems/{id}/assign` | GET | fragment: assignee form |
//! | `/projects/{p}/workitems/{id}/panel` | GET | fragment: the content of the board drawer |
//! | `/projects/{p}/workitems/{id}/panel/{section}` | GET (`edit`) | fragment: one section of the drawer, or its edit form |
//! | `/projects/{p}/workitems/{id}/close` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE | fragment: the Work Item's tags |
//! | `/projects/{p}/workitems/{id}/comments` | GET (`page`), POST (`drawer`) | fragment: the comments section |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET | fragment: comment form |
//! | `/projects/{p}/comments/{id}` | GET, PATCH (`text`), DELETE (`page`, `drawer`) | fragment: comment; after `DELETE`, the comments section |
//! | `/projects/{p}/comments/{id}/edit` | GET | fragment: text form |
//!
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE (`shown`) | fragment: the blocking links of the Work Item named by `shown` |
//!
//! A blocking-link request carries `shown`, the Work Item displayed on the page: in the query
//! string for `DELETE`, as a form field or in the query string for `PUT`. A `shown` that is
//! missing or names neither `{id}` nor `{blocked_id}` is refused with 400 `INVALID_REQUEST`
//! (P6) before the business operation runs (web-api.md WEBSITE routes, Blocking-link
//! requests).
//!
//! A Work Item write sent from the board drawer carries `drawer=1` (form field, or query string
//! for `hx-delete`). Its success response is what the drawer re-renders, instead of the fragment
//! of the item page: after `PATCH`, the section named by `section`, or nothing without one; after
//! `close` and `reopen`, the section `main`; after a tag write, the tags shown. The body of each
//! card of the Work Item on the board shown, or of its row in the Work Item list shown, follows,
//! out of band (FR-KBN-076, FR-KBN-077, FR-KBN-079, FR-VIEW-060; web-api.md WEBSITE routes, Write
//! responses). `HX-Current-URL` tells the board or the list.
//!
//! The comments section and the comment form need the Work Item id as a business output: the
//! `GET` routes read the Work Item (`get_work_item`), a comment write takes the id of the
//! comment, instead of building one from the path (LA10).

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{
    AssigneeOptions, BoardReadInput, CommentPatch, FilterInput, FilterMode, FilterOptions,
    FilterView, NewCommentInput, NewWorkItemInput, ProjectContext, TagOptions, WorkItemDetail,
    WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::ids::WorkItemId;
use planner_domain::time::UtcDateTimeMs;

use super::boards::{
    board_return, current_board, current_list, not_found, redirect_to, split_query,
};
use super::extract::{
    Fields, FormNumbers, HX_CURRENT_URL, ListRequest, Web, WebError, WebPath, WebQuery, WebResult,
    WebState, Write, deleted_from, page_input, parse_page,
};
use super::render::{
    empty, fragment, fragment_with, page, refresh, render_buffer, rendered, replace_url,
    see_other_to,
};
use crate::filter::{self, WEB_LIST_KEYS};
use crate::http::p4_origin::PublicOrigin;
use crate::templates::boards::{CardBody, ColumnTag};
use crate::templates::comments::{CommentEdit, CommentForm, CommentFragment, Comments, CommentsAt};
use crate::templates::pagination::{self, ListAddress, ListOrder, page_count};
use crate::templates::work_items::{
    CHILDREN_PAGE, COMMENTS_PAGE, ItemUrl, PanelChoices, PanelSection, WorkItemAssignForm,
    WorkItemBlocks, WorkItemDetailPage, WorkItemForm, WorkItemList, WorkItemPanel,
    WorkItemPanelField, WorkItemPanelMain, WorkItemPanelTags, WorkItemRowBody, WorkItemSummary,
    WorkItemTags,
};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/workitems", get(list::<S>).post(create::<S>))
        .route("/projects/{p}/workitems/new", get(new_form::<S>))
        .route(
            "/projects/{p}/workitems/{id}",
            get(detail::<S>).patch(update::<S>).delete(delete::<S>),
        )
        .route("/projects/{p}/workitems/{id}/edit", get(edit_form::<S>))
        .route("/projects/{p}/workitems/{id}/assign", get(assign_form::<S>))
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

/// `GET /projects/{p}/workitems` (the filter, `order`, `page`): the list with its filter bar. A
/// request whose query string is not the canonical form of its filter, `order` and `page`, or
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
    let request = ListRequest::new(page_number, params.order);
    let input = WorkItemListInput {
        filter,
        page: request.input,
    };
    let view = web
        .run(
            web.services
                .work_items()
                .list_work_item_rows(&web.caller, &p, &input),
        )
        .await?;
    let path = format!("/projects/{p}/workitems");
    let address = ListAddress {
        path: path.as_str(),
        query: filter::canonical(&view.filter),
        order: request.at.order,
    };
    let shown = pagination::beyond(page_number, view.page.total).unwrap_or(page_number);
    let canonical = pagination::href(&address, shown).to_string();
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
            at: request.at,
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
    let mut numbers = FormNumbers::new();
    let input = NewWorkItemInput {
        kind: form.text("kind"),
        title: form.text("title"),
        desc: form.text("desc"),
        parent: numbers.number("parent", "FR-WI-015", form.get("parent")),
        planstart: form.text("planstart"),
        planend: form.text("planend"),
        starteddt: form.text("starteddt"),
        sprint: numbers.number("sprint", "FR-SPR-010", form.get("sprint")),
        release: numbers.number("release", "FR-REL-006", form.get("release")),
        // Empty is no assignee (web-api.md WEBSITE routes, Assignee controls; FR-WI-038).
        assignee: numbers.number("assignee", "FR-WI-038", form.get("assignee")),
        // The repeated field `tag`, tag ids (FR-WI-039).
        tags: numbers.numbers("tag", "FR-WI-039", form.all("tag")),
    };
    web.form_numbers(numbers)?;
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
            None,
        )));
    }
    Ok(refresh())
}

/// `GET /projects/{p}/workitems/new`: the create dialog, with the level of the `POST`.
async fn new_form<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    let assignees = web
        .run(web.services.views().assignee_options(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemForm {
            project: &project,
            item: None,
            options: &options,
            assignees: Some(&assignees),
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/{id}` (`children_page`, `comments_page`): the detail page with
/// its tags, blocking links, and a page of its children and of its comments, chosen
/// independently (FR-PLT-030). A page beyond the last of either list is answered with one 303
/// to the address with both pages corrected (FR-PLT-032).
async fn detail<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let children_page = web.page_of(&query, CHILDREN_PAGE)?;
    let comments_page = web.page_of(&query, COMMENTS_PAGE)?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let children_input = WorkItemListInput {
        filter: FilterInput {
            pairs: vec![("parent".to_owned(), id.to_string())],
        },
        page: page_input(children_page, None),
    };
    let children = web
        .run(
            web.services
                .work_items()
                .list_work_items(&web.caller, &p, &children_input),
        )
        .await?
        .page;
    let comments = web
        .run(web.services.comments().list_comments(
            &web.caller,
            &p,
            id,
            &page_input(comments_page, None),
        ))
        .await?;
    let last = (
        pagination::beyond(children_page, children.total),
        pagination::beyond(comments_page, comments.total),
    );
    if last != (None, None) {
        let item = ItemUrl {
            project: &p,
            wiid: id,
            children_page: last.0.unwrap_or(children_page),
            comments_page: last.1.unwrap_or(comments_page),
        };
        return Ok(see_other_to(&item.to_string()));
    }
    let tag_options = web
        .run(web.services.views().tag_options(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &WorkItemDetailPage {
            caller: &web.ctx,
            project: &project,
            detail: &detail,
            children: &children,
            children_page,
            comments: &comments,
            comments_page,
            tag_options: &tag_options,
        },
    ))
}

/// `PATCH /projects/{p}/workitems/{id}`: the summary fragment; from the drawer, the section named
/// by `section`, if any, with the out-of-band card bodies.
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    let drawer = Drawer::of(&form, &Fields::default());
    let section = if drawer.on {
        saved_section(&web, &form)?
    } else {
        None
    };
    let mut numbers = FormNumbers::new();
    let patch = WorkItemPatch {
        kind: form.text("kind"),
        title: form.text("title"),
        desc: form.text("desc"),
        parent: numbers.number_patch("parent", "FR-WI-015", form.get("parent")),
        planstart: form.patch_text("planstart"),
        planend: form.patch_text("planend"),
        starteddt: started(&web, &form)?,
        sprint: numbers.number_patch("sprint", "FR-SPR-010", form.get("sprint")),
        release: numbers.number_patch("release", "FR-REL-006", form.get("release")),
        // The assignee form: empty unassigns, a number assigns; absent (the edit form) leaves
        // the assignee unchanged (web-api.md WEBSITE routes, Assignee controls).
        assignee: numbers.number_patch("assignee", "FR-WI-028", form.get("assignee")),
    };
    web.form_numbers(numbers)?;
    let detail = web
        .run(
            web.services
                .work_items()
                .update_work_item(&web.caller, &p, id, &patch),
        )
        .await?;
    if !drawer.on {
        return summary(&web, &p, &detail).await;
    }
    let cards = drawer.cards(&web, &state, &headers, &p, id).await;
    match section {
        Some(section) => section_saved(&web, &p, id, section, &cards).await,
        None => Ok(rendered(StatusCode::OK, cards)),
    }
}

/// The parameter naming the section of the drawer that a write re-renders.
const SECTION: &str = "section";

/// The `section` of a write from the drawer: absent for a value saved as soon as it is chosen,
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
                "The parameter `{SECTION}` does not name a section of the drawer with a form."
            ))
        })
}

/// The answer to a form saved in the drawer: the section `section` of the Work Item `id` as now
/// stored, followed by `cards`.
async fn section_saved<S: IServices>(
    web: &Web<S>,
    p: &str,
    id: u32,
    section: PanelSection,
    cards: &str,
) -> WebResult {
    let view = web
        .run(
            web.services
                .work_items()
                .work_item_panel(&web.caller, p, id),
        )
        .await?;
    let project = web.project(p).await?;
    if section == PanelSection::Main {
        return Ok(fragment_with(
            StatusCode::OK,
            &WorkItemPanelMain {
                project: &project,
                view: &view,
                edit: false,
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
            oob_parent: section == PanelSection::Parent,
            choices: None,
            csrf_token: web.csrf(),
        },
        cards,
    ))
}

/// The `starteddt` member of a Work Item edit (web-api.md WEBSITE routes, Start date-time;
/// TOQ-050): when the hidden `starteddt_stored` holds the stored value and the submitted
/// `starteddt`, which the control edits to the second, equals it truncated to the second, the
/// stored value is sent, so its milliseconds stay and nothing changes (FR-AUD-017); otherwise
/// the submitted value. A `starteddt_stored` not in the W15 form is 400 `INVALID_REQUEST`,
/// before any business call (P6).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, empty clears (web-api.md Representation)"
)]
fn started<S: IServices>(web: &Web<S>, form: &Fields) -> Result<Option<Option<String>>, WebError> {
    let submitted = form.patch_text("starteddt");
    let stored = match form.get("starteddt_stored") {
        None | Some("") => return Ok(submitted),
        Some(text) => text,
    };
    let at = UtcDateTimeMs::parse(stored)
        .ok()
        .filter(|at| at.format() == stored)
        .ok_or_else(|| {
            web.invalid(
                "The parameter `starteddt_stored` is not a date-time YYYY-MM-DDTHH:MM:SS.sssZ."
                    .to_owned(),
            )
        })?;
    let unchanged = submitted
        .as_ref()
        .and_then(Option::as_deref)
        .is_some_and(|text| {
            UtcDateTimeMs::parse_local(text.trim()).is_ok_and(|given| {
                given.millisecond() == 0 && given.to_whole_seconds() == at.to_whole_seconds()
            })
        });
    Ok(if unchanged {
        Some(Some(stored.to_owned()))
    } else {
        submitted
    })
}

/// The summary fragment of `detail`.
async fn summary<S: IServices>(web: &Web<S>, p: &str, detail: &WorkItemDetail) -> WebResult {
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemSummary {
            project: &project,
            detail,
            csrf_token: web.csrf(),
        },
    ))
}

/// The drawer context of a Work Item request: `drawer=1` in the form or the query string
/// (web-api.md WEBSITE routes, Write responses; FR-KBN-044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Drawer {
    /// The request comes from the drawer.
    on: bool,
}

impl Drawer {
    /// The drawer context of `form` and `query`.
    fn of(form: &Fields, query: &Fields) -> Self {
        Self {
            on: form.get(DRAWER) == Some("1") || query.get(DRAWER) == Some("1"),
        }
    }

    /// The out-of-band body of the cards of `id` on the board shown, or of its row in the Work
    /// Item list shown (`HX-Current-URL`): empty outside the drawer and on any other page.
    async fn cards<S: IServices>(
        self,
        web: &Web<S>,
        state: &WebState<S>,
        headers: &HeaderMap,
        p: &str,
        id: u32,
    ) -> String {
        if !self.on {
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

    /// The body of the row of `id` in the Work Item list, linking its tags with the filter and
    /// the order of `query`, whether or not the Work Item still satisfies the filter: the list is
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
            order: params.order.as_deref().and_then(ListOrder::from_param),
            oob: true,
        };
        render_buffer(&body).unwrap_or_else(|error| {
            tracing::error!(%error, "row body render failed");
            String::new()
        })
    }
}

/// The parameter of the drawer context.
const DRAWER: &str = "drawer";

/// `DELETE /projects/{p}/workitems/{id}`: empty from the drawer, whose page `planner.js` updates
/// (FR-VIEW-060); otherwise `HX-Refresh` from the list page, else empty.
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.run(
        web.services
            .work_items()
            .delete_work_item(&web.caller, &p, id),
    )
    .await?;
    if Drawer::of(&form, &query).on {
        return Ok(empty());
    }
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        &format!("/projects/{p}/workitems"),
    ))
}

/// `GET /projects/{p}/workitems/{id}/edit`: the edit form, with the level of the `PATCH`.
async fn edit_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemForm {
            project: &project,
            item: Some(&detail.item),
            options: &options,
            assignees: None,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/{id}/assign`: the assignee form, with the level of the `PATCH`
/// (FR-WI-028, FR-WI-029).
async fn assign_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let options = web
        .run(web.services.views().assignee_options(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemAssignForm {
            project: &project,
            detail: &detail,
            options: &options,
            csrf_token: web.csrf(),
        },
    ))
}

/// What the drawer offers for the fields saved as soon as a value is chosen ([`PanelChoices`]).
struct Choices {
    assignees: AssigneeOptions,
    options: FilterOptions,
    tags: TagOptions,
}

impl Choices {
    /// The choices of `project`; `None`, with no read, for a caller who may not write, whom the
    /// drawer offers no control (FR-KBN-073).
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

/// `GET /projects/{p}/workitems/{id}/panel/{section}` (`edit`): one section of the drawer as now
/// stored; with `edit=1`, its form, with the level of the `PATCH` (FR-KBN-076, FR-KBN-077). An
/// unknown section, or `edit=1` on a section without a form, is 404.
async fn panel_section<S: IServices>(
    web: Web<S>,
    WebPath((p, id, section)): WebPath<(String, u32, String)>,
    WebQuery(query): WebQuery,
) -> WebResult {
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
    let view = web
        .run(
            web.services
                .work_items()
                .work_item_panel(&web.caller, &p, id),
        )
        .await?;
    if section == PanelSection::Main {
        return Ok(fragment(
            StatusCode::OK,
            &WorkItemPanelMain {
                project: &project,
                view: &view,
                edit,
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
            choices: choices.as_ref().map(Choices::as_choices),
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/workitems/{id}/close`: the summary fragment; from the drawer, its section
/// `main` with the out-of-band card bodies.
async fn close<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .close_work_item(&web.caller, &p, id),
        )
        .await?;
    let drawer = Drawer::of(&form, &Fields::default());
    if !drawer.on {
        return summary(&web, &p, &detail).await;
    }
    let cards = drawer.cards(&web, &state, &headers, &p, id).await;
    section_saved(&web, &p, id, PanelSection::Main, &cards).await
}

/// `POST /projects/{p}/workitems/{id}/reopen`: the summary fragment; from the drawer, its section
/// `main` with the out-of-band card bodies.
async fn reopen<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .reopen_work_item(&web.caller, &p, id),
        )
        .await?;
    let drawer = Drawer::of(&form, &Fields::default());
    if !drawer.on {
        return summary(&web, &p, &detail).await;
    }
    let cards = drawer.cards(&web, &state, &headers, &p, id).await;
    section_saved(&web, &p, id, PanelSection::Main, &cards).await
}

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}`: the Work Item's tags.
async fn apply_tag<S: IServices>(
    WebPath((p, id, tag_id)): WebPath<(String, u32, u16)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .apply_tag(&web.caller, &p, id, tag_id),
        )
        .await?;
    let drawer = Drawer::of(&form, &query);
    let cards = drawer.cards(&web, &state, &headers, &p, id).await;
    tags(&web, &p, &detail, drawer, &cards).await
}

/// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}`: the Work Item's tags.
async fn remove_tag<S: IServices>(
    WebPath((p, id, tag_id)): WebPath<(String, u32, u16)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .remove_tag(&web.caller, &p, id, tag_id),
        )
        .await?;
    let drawer = Drawer::of(&form, &query);
    let cards = drawer.cards(&web, &state, &headers, &p, id).await;
    tags(&web, &p, &detail, drawer, &cards).await
}

/// The tags fragment of `detail`, with one apply button per project tag not applied; from the
/// drawer, the tags it shows, followed by `cards`.
async fn tags<S: IServices>(
    web: &Web<S>,
    p: &str,
    detail: &WorkItemDetail,
    drawer: Drawer,
    cards: &str,
) -> WebResult {
    if drawer.on {
        let shown = WorkItemPanelTags { tags: &detail.tags };
        return Ok(fragment_with(StatusCode::OK, &shown, cards));
    }
    let tag_options = web
        .run(web.services.views().tag_options(&web.caller, p))
        .await?;
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemTags {
            project: &project,
            wiid: detail.item.id,
            tags: &detail.tags,
            tag_options: &tag_options,
            csrf_token: web.csrf(),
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
    Write { web, .. }: Write<S>,
) -> WebResult {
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

/// The blocking-links fragment of the Work Item `shown`, read after the change.
async fn blocks<S: IServices>(web: &Web<S>, p: &str, shown: u32) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .get_work_item(&web.caller, p, shown),
        )
        .await?;
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemBlocks {
            project: &project,
            wiid: detail.item.id,
            blocked_by: &detail.blocked_by,
            blocks: &detail.blocks,
            can_block: detail.can_block,
            csrf_token: web.csrf(),
        },
    ))
}

/// The page of the comments that a section answers with (web-api.md List pages, Writes:
/// comments).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// This page, or the last one when it no longer exists.
    Page(u32),
    /// The last page, which holds a comment just created.
    Last,
}

/// The comments section of the Work Item `wiid` at the page `wanted`, and that page's number.
async fn comments_section<S: IServices>(
    web: &Web<S>,
    p: &str,
    wiid: WorkItemId,
    wanted: Wanted,
    children_page: u32,
    drawer: bool,
) -> Result<(Response, u32), WebError> {
    let (mut number, mut seek) = match wanted {
        Wanted::Page(number) => (number, false),
        Wanted::Last => (1, true),
    };
    let list = loop {
        let list = web
            .run(web.services.comments().list_comments(
                &web.caller,
                p,
                wiid.get(),
                &page_input(number, None),
            ))
            .await?;
        let count = page_count(list.total).max(1);
        // Each further read goes to a lower page, but the one read that looks for the last.
        if number > count || (seek && number < count) {
            (number, seek) = (count, false);
        } else {
            break list;
        }
    };
    let project = web.project(p).await?;
    let section = fragment(
        StatusCode::OK,
        &Comments {
            project: &project,
            wiid,
            page: &list,
            at: CommentsAt {
                page: number,
                children_page,
                drawer,
            },
        },
    );
    Ok((section, number))
}

/// The answer to a comment write: the comments section at the page `wanted`; outside the drawer
/// with `HX-Replace-Url`, the address of the item page showing that page and the page of the
/// children of `HX-Current-URL` (web-api.md List pages, Writes: comments).
async fn comments_written<S: IServices>(
    web: &Web<S>,
    public: &PublicOrigin,
    headers: &HeaderMap,
    p: &str,
    wiid: WorkItemId,
    wanted: Wanted,
    drawer: bool,
) -> WebResult {
    let children_page = if drawer {
        1
    } else {
        shown_children_page(public, headers, p, wiid)
    };
    let (mut response, comments_page) =
        comments_section(web, p, wiid, wanted, children_page, drawer).await?;
    if !drawer {
        let item = ItemUrl {
            project: p,
            wiid: wiid.get(),
            children_page,
            comments_page,
        };
        replace_url(&mut response, &item.to_string());
    }
    Ok(response)
}

/// The page of the children shown on the item page of `wiid`, from `HX-Current-URL`; 1 when the
/// request was sent from another page or the address states none.
fn shown_children_page(
    public: &PublicOrigin,
    headers: &HeaderMap,
    p: &str,
    wiid: WorkItemId,
) -> u32 {
    let item = ItemUrl {
        project: p,
        wiid: wiid.get(),
        children_page: 1,
        comments_page: 1,
    };
    headers
        .get(&HX_CURRENT_URL)
        .and_then(|url| public.same_origin_path(url.to_str().ok()?))
        .and_then(|address| address.split_once('?'))
        .filter(|(path, _)| *path == item.to_string())
        .and_then(|(_, query)| {
            filter::query_pairs(Some(query))
                .into_iter()
                .find(|(name, _)| name == CHILDREN_PAGE)
        })
        .and_then(|(_, page)| parse_page(&page))
        .unwrap_or(1)
}

/// `GET /projects/{p}/workitems/{id}/comments` (`page`): the comments section rendered for the
/// board drawer; a page beyond the last gives the last (web-api.md List pages, Drawer).
async fn comments<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let wanted = Wanted::Page(web.page_of(&query, "page")?);
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let (section, _) = comments_section(&web, &p, detail.item.id, wanted, 1, true).await?;
    Ok(section)
}

/// `POST /projects/{p}/workitems/{id}/comments` (`kind`, `text`, `drawer`): the comments section
/// at its last page, which holds the new comment.
async fn create_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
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
    comments_written(
        &web,
        &state.site.public_origin,
        &headers,
        &p,
        view.comment.wiid(),
        Wanted::Last,
        Drawer::of(&form, &Fields::default()).on,
    )
    .await
}

/// `GET /projects/{p}/workitems/{id}/comments/new`: the comment form, with the level of the
/// `POST`.
async fn comment_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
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
            drawer: Drawer::of(&Fields::default(), &query).on,
            csrf_token: web.csrf(),
        },
    ))
}

/// The place of the section of a comment, `page` and `drawer` of its address (web-api.md List
/// pages, Writes: comments).
fn comment_at<S: IServices>(web: &Web<S>, query: &Fields) -> Result<CommentsAt, WebError> {
    Ok(CommentsAt {
        page: web.page_of(query, "page")?,
        children_page: 1,
        drawer: Drawer::of(&Fields::default(), query).on,
    })
}

/// The fragment of one comment.
async fn comment_fragment<S: IServices>(
    web: &Web<S>,
    p: &str,
    view: &planner_business_contracts::dto::CommentView,
    at: CommentsAt,
) -> WebResult {
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &CommentFragment {
            project: &project,
            view,
            at,
        },
    ))
}

/// `GET /projects/{p}/comments/{id}`: the comment.
async fn comment<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let at = comment_at(&web, &query)?;
    let view = web
        .run(web.services.comments().get_comment(&web.caller, &p, id))
        .await?;
    comment_fragment(&web, &p, &view, at).await
}

/// `PATCH /projects/{p}/comments/{id}` (`text`): the comment.
async fn update_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    Write { web, form }: Write<S>,
) -> WebResult {
    let at = comment_at(&web, &query)?;
    let patch = CommentPatch {
        text: form.text("text"),
    };
    let view = web
        .run(
            web.services
                .comments()
                .update_comment(&web.caller, &p, id, &patch),
        )
        .await?;
    comment_fragment(&web, &p, &view, at).await
}

/// `DELETE /projects/{p}/comments/{id}` (`page`, `drawer`): the comments section at the page
/// shown, or the last one when the deletion emptied it.
async fn delete_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let at = comment_at(&web, &query)?;
    // The Work Item of the comment, which only the comment names.
    let view = web
        .run(web.services.comments().get_comment(&web.caller, &p, id))
        .await?;
    web.run(web.services.comments().delete_comment(&web.caller, &p, id))
        .await?;
    comments_written(
        &web,
        &state.site.public_origin,
        &headers,
        &p,
        view.comment.wiid(),
        Wanted::Page(at.page),
        at.drawer,
    )
    .await
}

/// `GET /projects/{p}/comments/{id}/edit`: the text form, with the rights of the `PATCH`.
async fn comment_edit<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let at = comment_at(&web, &query)?;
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
            comment: &view.comment,
            at,
            csrf_token: web.csrf(),
        },
    ))
}
