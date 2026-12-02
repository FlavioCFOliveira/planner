//! WEBSITE pages of Work Items, comments and tag application (FR-VIEW-002, FR-VIEW-006,
//! FR-WI-*, FR-CLS-*, FR-CMT-*, FR-TAG-005, FR-TAG-006; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/workitems` | GET (`sprint`, `release`, `parent`, `after`, `limit`, `order`), POST | page: list and filters (paged) / fragment: row |
//! | `/projects/{p}/workitems/new` | GET | fragment: create form |
//! | `/projects/{p}/workitems/{id}` | GET, PATCH, DELETE | page: `WorkItemDetail` with tags, links, children and comments / fragment: summary / empty |
//! | `/projects/{p}/workitems/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/workitems/{id}/close` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | fragment: summary |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE | fragment: the Work Item's tags |
//! | `/projects/{p}/workitems/{id}/comments` | GET (`after`, `limit`), POST | fragment: comment page / fragment: comment |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET | fragment: comment form |
//! | `/projects/{p}/comments/{id}` | GET, PATCH (`text`), DELETE | fragment: comment / empty |
//! | `/projects/{p}/comments/{id}/edit` | GET | fragment: text form |
//!
//! `/projects/{p}/workitems/{id}/blocks/{blocked_id}` (PUT, DELETE) is not registered: which
//! Work Item's blocking-link fragment the response carries is open (see the report of #108).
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

use super::extract::{Fields, Web, WebPath, WebQuery, WebResult, WebState, Write, paged};
use super::render::{empty, fragment, page};
use crate::templates::comments::{CommentEdit, CommentForm, CommentFragment, CommentItems};
use crate::templates::work_items::{
    WorkItemDetailPage, WorkItemFilters, WorkItemForm, WorkItemList, WorkItemRow, WorkItemRows,
    WorkItemSummary, WorkItemTags,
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
        .route("/projects/{p}/workitems/{id}/close", post(close::<S>))
        .route("/projects/{p}/workitems/{id}/reopen", post(reopen::<S>))
        .route(
            "/projects/{p}/workitems/{id}/tags/{tag_id}",
            put(apply_tag::<S>).delete(remove_tag::<S>),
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

/// The text of a `PATCH` member: present is a change (empty clears, FR-PLT-006), absent is
/// unchanged.
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, empty clears (web-api.md Representation)"
)]
fn text_patch(form: &Fields, name: &str) -> Option<Option<String>> {
    form.get(name).map(|value| Some(value.to_owned()))
}

/// `GET /projects/{p}/workitems`: the list with its filters; an htmx request with `after` gets
/// the following rows.
async fn list<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let filters = WorkItemFilters {
        sprint: web.number("sprint", query.get("sprint"))?,
        release: web.number("release", query.get("release"))?,
        parent: web.number("parent", query.get("parent"))?,
    };
    let input = WorkItemListInput {
        sprint: filters.sprint,
        release: filters.release,
        parent: filters.parent,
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
    let input = NewWorkItemInput {
        kind: form.text("kind"),
        title: form.text("title"),
        desc: form.text("desc"),
        parent: web.number("parent", form.get("parent"))?,
        planstart: form.text("planstart"),
        planend: form.text("planend"),
        starteddt: form.text("starteddt"),
        sprint: web.number("sprint", form.get("sprint"))?,
        release: web.number("release", form.get("release"))?,
    };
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
    Ok(fragment(
        StatusCode::OK,
        &WorkItemForm {
            project: &project,
            item: None,
            options: &options,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/workitems/{id}`: the detail page with its tags, blocking links, children
/// (first page) and comments (first page).
async fn detail<S: IServices>(web: Web<S>, WebPath((p, id)): WebPath<(String, u32)>) -> WebResult {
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
    let patch = WorkItemPatch {
        kind: form.text("kind"),
        title: form.text("title"),
        desc: form.text("desc"),
        parent: web.number_patch("parent", form.get("parent"))?,
        planstart: text_patch(&form, "planstart"),
        planend: text_patch(&form, "planend"),
        starteddt: text_patch(&form, "starteddt"),
        sprint: web.number_patch("sprint", form.get("sprint"))?,
        release: web.number_patch("release", form.get("release"))?,
    };
    let detail = web
        .run(
            web.services
                .work_items()
                .update_work_item(&web.caller, &p, id, &patch),
        )
        .await?;
    summary(&web, &p, &detail).await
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
