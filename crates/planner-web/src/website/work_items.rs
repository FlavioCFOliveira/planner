//! WEBSITE pages of Work Items, comments and tag application (FR-VIEW-002, FR-VIEW-006,
//! FR-WI-*, FR-CLS-*, FR-CMT-*, FR-TAG-005, FR-TAG-006; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/workitems` | GET (`sprint`, `release`, `parent`, `assignee`, `after`, `limit`, `order`), POST | page: list and filters (paged) / fragment: row |
//! | `/projects/{p}/workitems/new` | GET | fragment: create form |
//! | `/projects/{p}/workitems/{id}` | GET, PATCH, DELETE | page: `WorkItemDetail` with tags, links, children and comments / fragment: summary / empty |
//! | `/projects/{p}/workitems/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/workitems/{id}/assign` | GET | fragment: assignee form |
//! | `/projects/{p}/workitems/{id}/close` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE | fragment: the Work Item's tags |
//! | `/projects/{p}/workitems/{id}/comments` | GET (`after`, `limit`), POST | fragment: comment page / fragment: comment |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET | fragment: comment form |
//! | `/projects/{p}/comments/{id}` | GET, PATCH (`text`), DELETE | fragment: comment / empty |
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
//! A comment fragment needs the Work Item id as a business output, so the comment list and form
//! read the Work Item first (`get_work_item`) instead of building an id from the path (LA10).

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{
    CommentPatch, NewCommentInput, NewWorkItemInput, PageInput, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::time::UtcDateTimeMs;

use super::extract::{
    Fields, FormNumbers, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write, paged,
};
use super::render::{empty, fragment, page};
use crate::templates::comments::{CommentEdit, CommentForm, CommentFragment, CommentItems};
use crate::templates::work_items::{
    WorkItemAssignForm, WorkItemBlocks, WorkItemDetailPage, WorkItemFilters, WorkItemForm,
    WorkItemList, WorkItemRow, WorkItemRows, WorkItemSummary, WorkItemTags,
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

/// `GET /projects/{p}/workitems`: the list with its filters; an htmx request with `after` gets
/// the following rows.
async fn list<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let filters = WorkItemFilters {
        sprint: web.number("sprint", query.get("sprint"))?,
        release: web.number("release", query.get("release"))?,
        parent: web.number("parent", query.get("parent"))?,
        assignee: web.assignee_filter(query.get("assignee"))?,
    };
    let input = WorkItemListInput {
        sprint: filters.sprint,
        release: filters.release,
        parent: filters.parent,
        assignee: filters.assignee,
        // The WEBSITE offers none of the kind, title and state filters (FR-VIEW-028).
        kinds: Vec::new(),
        title: None,
        state: None,
        page: web.page(&query)?,
    };
    let items = web
        .run(
            web.services
                .work_items()
                .list_work_items(&web.caller, &p, &input),
        )
        .await?;
    let project = web.project(&p).await?;
    if web.htmx && input.page.after.is_some() {
        return Ok(paged(fragment(
            StatusCode::OK,
            &WorkItemRows {
                project: &project,
                page: &items,
                filters,
            },
        )));
    }
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    web.load_switcher().await?;
    Ok(paged(page(
        StatusCode::OK,
        &WorkItemList {
            caller: &web.ctx,
            project: &project,
            page: &items,
            options: &options,
            filters,
        },
    )))
}

/// `POST /projects/{p}/workitems`: the new Work Item's row.
async fn create<S: IServices>(
    WebPath(p): WebPath<String>,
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
    };
    web.form_numbers(numbers)?;
    let item = web
        .run(
            web.services
                .work_items()
                .create_work_item(&web.caller, &p, &input),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemRow {
            project: &project,
            item: &item,
        },
    ))
}

/// `GET /projects/{p}/workitems/new`: the create form, with the level of the `POST`.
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

/// `GET /projects/{p}/workitems/{id}`: the detail page with its tags, blocking links, children
/// (first page) and comments (first page).
async fn detail<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
) -> WebResult {
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let children_input = WorkItemListInput {
        parent: Some(id),
        ..WorkItemListInput::default()
    };
    let children = web
        .run(
            web.services
                .work_items()
                .list_work_items(&web.caller, &p, &children_input),
        )
        .await?;
    let comments = web
        .run(
            web.services
                .comments()
                .list_comments(&web.caller, &p, id, &PageInput::default()),
        )
        .await?;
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
            comments: &comments,
            tag_options: &tag_options,
        },
    ))
}

/// `PATCH /projects/{p}/workitems/{id}`: the summary fragment.
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, form }: Write<S>,
) -> WebResult {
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
    summary(&web, &p, &detail).await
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
async fn summary<S: IServices>(
    web: &Web<S>,
    p: &str,
    detail: &planner_business_contracts::dto::WorkItemDetail,
) -> WebResult {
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

/// `DELETE /projects/{p}/workitems/{id}`: empty.
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(
        web.services
            .work_items()
            .delete_work_item(&web.caller, &p, id),
    )
    .await?;
    Ok(empty())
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

/// `POST /projects/{p}/workitems/{id}/close`: the summary fragment.
async fn close<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .close_work_item(&web.caller, &p, id),
        )
        .await?;
    summary(&web, &p, &detail).await
}

/// `POST /projects/{p}/workitems/{id}/reopen`: the summary fragment.
async fn reopen<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .reopen_work_item(&web.caller, &p, id),
        )
        .await?;
    summary(&web, &p, &detail).await
}

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}`: the Work Item's tags.
async fn apply_tag<S: IServices>(
    WebPath((p, id, tag_id)): WebPath<(String, u32, u16)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .apply_tag(&web.caller, &p, id, tag_id),
        )
        .await?;
    tags(&web, &p, &detail).await
}

/// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}`: the Work Item's tags.
async fn remove_tag<S: IServices>(
    WebPath((p, id, tag_id)): WebPath<(String, u32, u16)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let detail = web
        .run(
            web.services
                .work_items()
                .remove_tag(&web.caller, &p, id, tag_id),
        )
        .await?;
    tags(&web, &p, &detail).await
}

/// The tags fragment of `detail`, with one apply button per project tag not applied.
async fn tags<S: IServices>(
    web: &Web<S>,
    p: &str,
    detail: &planner_business_contracts::dto::WorkItemDetail,
) -> WebResult {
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

/// `GET /projects/{p}/workitems/{id}/comments` (`after`, `limit`): a page of comments.
async fn comments<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let input = web.page::<u32>(&query)?;
    let list = web
        .run(
            web.services
                .comments()
                .list_comments(&web.caller, &p, id, &input),
        )
        .await?;
    let detail = web
        .run(web.services.work_items().get_work_item(&web.caller, &p, id))
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &CommentItems {
            project: &project,
            wiid: detail.item.id,
            page: &list,
        },
    ))
}

/// `POST /projects/{p}/workitems/{id}/comments` (`kind`, `text`): the new comment.
async fn create_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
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
    comment_fragment(&web, &p, &view).await
}

/// `GET /projects/{p}/workitems/{id}/comments/new`: the comment form, with the level of the
/// `POST`.
async fn comment_form<S: IServices>(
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
        &CommentForm {
            project: &project,
            wiid: detail.item.id,
            csrf_token: web.csrf(),
        },
    ))
}

/// The fragment of one comment.
async fn comment_fragment<S: IServices>(
    web: &Web<S>,
    p: &str,
    view: &planner_business_contracts::dto::CommentView,
) -> WebResult {
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &CommentFragment {
            project: &project,
            view,
        },
    ))
}

/// `GET /projects/{p}/comments/{id}`: the comment.
async fn comment<S: IServices>(web: Web<S>, WebPath((p, id)): WebPath<(String, u32)>) -> WebResult {
    let view = web
        .run(web.services.comments().get_comment(&web.caller, &p, id))
        .await?;
    comment_fragment(&web, &p, &view).await
}

/// `PATCH /projects/{p}/comments/{id}` (`text`): the comment.
async fn update_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, form }: Write<S>,
) -> WebResult {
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
    comment_fragment(&web, &p, &view).await
}

/// `DELETE /projects/{p}/comments/{id}`: empty.
async fn delete_comment<S: IServices>(
    WebPath((p, id)): WebPath<(String, u32)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(web.services.comments().delete_comment(&web.caller, &p, id))
        .await?;
    Ok(empty())
}

/// `GET /projects/{p}/comments/{id}/edit`: the text form, with the rights of the `PATCH`.
async fn comment_edit<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u32)>,
) -> WebResult {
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
            csrf_token: web.csrf(),
        },
    ))
}
