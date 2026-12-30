//! WEBSITE pages of project tags, Sprints and Releases (FR-TAG-*, FR-SPR-*, FR-REL-*;
//! web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/tags` | GET (the filter, `order`, `limit`, `page`), POST | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh` |
//! | `/projects/{p}/tags/new` | GET | fragment: create dialog |
//! | `/projects/{p}/tags/{id}` | GET, PATCH, DELETE | fragment: tag row / `HX-Refresh` |
//! | `/projects/{p}/tags/{id}/edit` | GET | fragment: edit dialog |
//! | `/projects/{p}/sprints` | GET (the filter, `order`, `limit`, `page`), POST | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh` |
//! | `/projects/{p}/sprints/new` | GET | fragment: create dialog |
//! | `/projects/{p}/sprints/{id}` | GET, PATCH, DELETE | page: Sprint, its progress and its Work Items (whole) / fragment: Sprint / `HX-Refresh` from the list page |
//! | `/projects/{p}/sprints/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/sprints/{id}/activate` | POST | fragment: Sprint |
//! | `/projects/{p}/sprints/{id}/close` | POST | fragment: Sprint |
//! | `/projects/{p}/releases` | GET (the filter, `order`, `limit`, `page`), POST | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh` |
//! | `/projects/{p}/releases/new` | GET | fragment: create dialog |
//! | `/projects/{p}/releases/{id}` | GET, PATCH, DELETE | page: Release, its progress and its Work Items (whole) / fragment: Release / `HX-Refresh` from the list page |
//! | `/projects/{p}/releases/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/releases/{id}/release` | POST (`releaseddt`) | fragment: Release |
//!
//! `HX-Current-URL` tells whether a request of a Sprint or of a Release comes from its list. From the
//! list, every change is answered with `HX-Refresh`, and `edit` with a dialog (FR-SPR-049, FR-SPR-050,
//! FR-REL-032); from the item page, with the fragment above (FR-SPR-051, FR-REL-035). A tag has no item
//! page (FR-TAG-025), so its changes all come from its list.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::routing::{get, post};
use planner_business_contracts::dto::{
    NewReleaseInput, NewSprintInput, NewTagInput, PlanningListInput, PlanningTarget, ReleaseInput,
    ReleasePatch, ReleaseView, SprintPatch, SprintView, TagPatch,
};
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;

use super::boards::split_query;
use super::extract::{
    Act, Fields, ListRequest, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write,
    deleted_from, is_from_list,
};
use super::render::{fragment, page, refresh};
use crate::filter::WEB_LIST_KEYS;
use crate::templates::planning::{
    ReleaseDialog, ReleaseForm, ReleaseFragment, ReleasePage, ReleasesPage, SprintDialog,
    SprintForm, SprintFragment, SprintPage, SprintsPage, release_query, sprint_query,
};
use crate::templates::planning_items::PlanningSection;
use crate::templates::tags::{TagDialog, TagRow, TagsPage, tag_query};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/tags", get(tags::<S>).post(create_tag::<S>))
        .route("/projects/{p}/tags/new", get(new_tag::<S>))
        .route(
            "/projects/{p}/tags/{id}",
            get(tag::<S>).patch(update_tag::<S>).delete(delete_tag::<S>),
        )
        .route("/projects/{p}/tags/{id}/edit", get(edit_tag::<S>))
        .route(
            "/projects/{p}/sprints",
            get(sprints::<S>).post(create_sprint::<S>),
        )
        .route("/projects/{p}/sprints/new", get(new_sprint::<S>))
        .route(
            "/projects/{p}/sprints/{id}",
            get(sprint::<S>)
                .patch(update_sprint::<S>)
                .delete(delete_sprint::<S>),
        )
        .route("/projects/{p}/sprints/{id}/edit", get(edit_sprint::<S>))
        .route(
            "/projects/{p}/sprints/{id}/activate",
            post(activate_sprint::<S>),
        )
        .route("/projects/{p}/sprints/{id}/close", post(close_sprint::<S>))
        .route(
            "/projects/{p}/releases",
            get(releases::<S>).post(create_release::<S>),
        )
        .route("/projects/{p}/releases/new", get(new_release::<S>))
        .route(
            "/projects/{p}/releases/{id}",
            get(release::<S>)
                .patch(update_release::<S>)
                .delete(delete_release::<S>),
        )
        .route("/projects/{p}/releases/{id}/edit", get(edit_release::<S>))
        .route(
            "/projects/{p}/releases/{id}/release",
            post(release_release::<S>),
        )
}

// ---------------------------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------------------------

/// `GET /projects/{p}/tags`: the tag list under the filter of the address (FR-TAG-022…027), as
/// [`sprints`].
async fn tags<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.tags().list_tags(&web.caller, &p, &input))
        .await?;
    let path = web.in_project(&p, "/tags")?;
    if let Some(canonical) = request.canonical(&uri, &path, tag_query(&list), &list.page) {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &TagsPage {
            caller: &web.ctx,
            project: &project,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// The form field of the "No colour" checkbox of the tag forms (web-api.md W7, Tag colour).
const COLOR_NONE: &str = "color_none";

/// The fields of the tag forms.
const TAG_FIELDS: &[&str] = &["name", "value", "color", COLOR_NONE, "desc"];

/// The fields of the Sprint forms.
const SPRINT_FIELDS: &[&str] = &["name", "goal", "startdt", "enddt"];

/// The fields of the Release forms, with the date that the business layer refuses there.
const RELEASE_FIELDS: &[&str] = &["name", "desc", "plandt", "releaseddt"];

/// `POST /projects/{p}/tags` (`name`, `value`, `color`, `color_none`, `desc`):
/// `HX-Refresh`. With `color_none` the tag has no colour, whatever the colour well holds (W7, Tag
/// colour). An empty or blank `value` makes a simple tag (FR-TAG-014, in the business layer).
async fn create_tag<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, TAG_FIELDS, &[])?;
    let input = NewTagInput {
        name: form.text("name"),
        desc: form.text("desc"),
        color: if form.get(COLOR_NONE).is_some() {
            None
        } else {
            form.text("color")
        },
        value: form.text("value"),
    };
    web.run(web.services.tags().create_tag(&web.caller, &p, &input))
        .await?;
    Ok(refresh())
}

/// `GET /projects/{p}/tags/new`: the create dialog, with the level of the `POST`.
async fn new_tag<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &TagDialog {
            project: &project,
            tag: None,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/tags/{id}`: the tag's row; `{id}` is its id or its written form, as on the WEB
/// API (FR-TAG-021), and so in the routes below.
async fn tag<S: IServices>(web: Web<S>, WebPath((p, tag)): WebPath<(String, String)>) -> WebResult {
    let tag = web
        .run(web.services.tags().get_tag(&web.caller, &p, &tag))
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &TagRow {
            project: &project,
            tag: &tag,
        },
    ))
}

/// `PATCH /projects/{p}/tags/{id}`: `HX-Refresh`. With `color_none` the colour is cleared,
/// as `null` clears it (W7, Tag colour); without it the colour is the well's value.
async fn update_tag<S: IServices>(
    WebPath((p, tag)): WebPath<(String, String)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, TAG_FIELDS, &[])?;
    let patch = TagPatch {
        name: form.patch_text("name"),
        desc: form.patch_text("desc"),
        color: if form.get(COLOR_NONE).is_some() {
            Some(None)
        } else {
            form.patch_text("color")
        },
        value: form.patch_text("value"),
    };
    web.run(
        web.services
            .tags()
            .update_tag(&web.caller, &p, &tag, &patch),
    )
    .await?;
    Ok(refresh())
}

/// `DELETE /projects/{p}/tags/{id}`: `HX-Refresh` from the list page, else empty.
async fn delete_tag<S: IServices>(
    WebPath((p, tag)): WebPath<(String, String)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.run(web.services.tags().delete_tag(&web.caller, &p, &tag))
        .await?;
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        &web.in_project(&p, "/tags")?,
    ))
}

/// `GET /projects/{p}/tags/{id}/edit`: the edit dialog, with the level of the `PATCH`.
async fn edit_tag<S: IServices>(
    web: Web<S>,
    WebPath((p, tag)): WebPath<(String, String)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let tag = web
        .run(web.services.tags().get_tag(&web.caller, &p, &tag))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &TagDialog {
            project: &project,
            tag: Some(&tag),
            csrf_token: web.csrf(),
        },
    ))
}

/// The request of a list filtered by one field and a free text (Sprints, Releases, tags, members): the
/// pairs of `query` that are no page parameter are the filter, passed on as given (LA10).
///
/// # Errors
///
/// 400 `INVALID_REQUEST` for a page parameter given twice or a malformed `page` (P6).
pub(super) fn planning_request<S: IServices>(
    web: &Web<S>,
    query: Fields,
) -> Result<(ListRequest, PlanningListInput), WebError> {
    let (filter, params) = split_query(web, query.0, WEB_LIST_KEYS)?;
    let number = web.page_number("page", params.page.as_deref())?;
    let request = ListRequest::new(number, params.limit, params.order);
    let page = request.input.clone();
    Ok((request, PlanningListInput { filter, page }))
}

// ---------------------------------------------------------------------------------------------
// Sprints
// ---------------------------------------------------------------------------------------------

/// `GET /projects/{p}/sprints`: the Sprint list under the filter of the address (FR-SPR-038…050;
/// web-api.md List pages). An address that is not in canonical form is answered with 303 to the
/// canonical one.
async fn sprints<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.sprints().list_sprints(&web.caller, &p, &input))
        .await?;
    let path = web.in_project(&p, "/sprints")?;
    if let Some(canonical) = request.canonical(&uri, &path, sprint_query(&list), &list.page) {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &SprintsPage {
            caller: &web.ctx,
            project: &project,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// Whether the request comes from the Sprint list of `p`.
fn of_sprints<S: IServices>(
    web: &Web<S>,
    state: &WebState<S>,
    headers: &HeaderMap,
    p: &str,
) -> Result<bool, WebError> {
    let list = web.in_project(p, "/sprints")?;
    Ok(is_from_list(&state.site.public_origin, headers, &list))
}

/// The answer to a change that left `view`: `HX-Refresh` for the list, else its fragment.
async fn sprint_changed<S: IServices>(
    web: &Web<S>,
    p: &str,
    view: &SprintView,
    of_list: bool,
) -> WebResult {
    if of_list {
        return Ok(refresh());
    }
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &SprintFragment {
            project: &project,
            view,
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/sprints` (`name`, `goal`, `startdt`, `enddt`): `HX-Refresh`.
async fn create_sprint<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, SPRINT_FIELDS, &[])?;
    let input = NewSprintInput {
        name: form.text("name"),
        goal: form.text("goal"),
        startdt: form.text("startdt"),
        enddt: form.text("enddt"),
    };
    web.run(
        web.services
            .sprints()
            .create_sprint(&web.caller, &p, &input),
    )
    .await?;
    Ok(refresh())
}

/// `GET /projects/{p}/sprints/new`: the create dialog, with the level of the `POST`.
async fn new_sprint<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &SprintDialog {
            project: &project,
            sprint: None,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/sprints/{id}`: the Sprint page, with every Work Item assigned to the
/// Sprint (FR-SPR-030…036).
async fn sprint<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let view = web
        .run(web.services.sprints().get_sprint(&web.caller, &p, id))
        .await?;
    let target = PlanningTarget::Sprint(view.sprint.id);
    let items = web
        .run(web.services.views().planning_items(&web.caller, &p, target))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &SprintPage {
            caller: &web.ctx,
            project: &project,
            view: &view,
            section: PlanningSection {
                project: &project.name,
                target,
                items: &items,
            },
        },
    ))
}

/// `PATCH /projects/{p}/sprints/{id}`: the Sprint, or `HX-Refresh` from the list page.
async fn update_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, SPRINT_FIELDS, &[])?;
    let patch = SprintPatch {
        name: form.patch_text("name"),
        goal: form.patch_text("goal"),
        startdt: form.patch_text("startdt"),
        enddt: form.patch_text("enddt"),
    };
    let view = web
        .run(
            web.services
                .sprints()
                .update_sprint(&web.caller, &p, id, &patch),
        )
        .await?;
    let of_list = of_sprints(&web, &state, &headers, &p)?;
    sprint_changed(&web, &p, &view, of_list).await
}

/// `DELETE /projects/{p}/sprints/{id}`: `HX-Refresh` from the list page, else empty.
async fn delete_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.run(web.services.sprints().delete_sprint(&web.caller, &p, id))
        .await?;
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        &web.in_project(&p, "/sprints")?,
    ))
}

/// `GET /projects/{p}/sprints/{id}/edit`: the edit form, in a dialog from the list page, with the
/// level of the `PATCH`.
async fn edit_sprint<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let view = web
        .run(web.services.sprints().get_sprint(&web.caller, &p, id))
        .await?;
    if of_sprints(&web, &state, &headers, &p)? {
        return Ok(fragment(
            StatusCode::OK,
            &SprintDialog {
                project: &project,
                sprint: Some(&view.sprint),
                csrf_token: web.csrf(),
            },
        ));
    }
    Ok(fragment(
        StatusCode::OK,
        &SprintForm {
            project: &project,
            sprint: &view.sprint,
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/sprints/{id}/activate`: the Sprint, or `HX-Refresh` from the list
/// page.
async fn activate_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    let view = web
        .run(web.services.sprints().activate_sprint(&web.caller, &p, id))
        .await?;
    let of_list = of_sprints(&web, &state, &headers, &p)?;
    sprint_changed(&web, &p, &view, of_list).await
}

/// `POST /projects/{p}/sprints/{id}/close`: the Sprint, or `HX-Refresh` from the list
/// page.
async fn close_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    let view = web
        .run(web.services.sprints().close_sprint(&web.caller, &p, id))
        .await?;
    let of_list = of_sprints(&web, &state, &headers, &p)?;
    sprint_changed(&web, &p, &view, of_list).await
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// `GET /projects/{p}/releases`: the Release list under the filter of the address (FR-REL-031…034;
/// web-api.md List pages). An address that is not in canonical form is answered with 303 to the
/// canonical one.
async fn releases<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(
            web.services
                .releases()
                .list_releases(&web.caller, &p, &input),
        )
        .await?;
    let path = web.in_project(&p, "/releases")?;
    if let Some(canonical) = request.canonical(&uri, &path, release_query(&list), &list.page) {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ReleasesPage {
            caller: &web.ctx,
            project: &project,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// Whether the request comes from the Release list of `p`.
fn of_releases<S: IServices>(
    web: &Web<S>,
    state: &WebState<S>,
    headers: &HeaderMap,
    p: &str,
) -> Result<bool, WebError> {
    let list = web.in_project(p, "/releases")?;
    Ok(is_from_list(&state.site.public_origin, headers, &list))
}

/// The answer to a change that left `view`: `HX-Refresh` for the list, else its fragment.
async fn release_changed<S: IServices>(
    web: &Web<S>,
    p: &str,
    view: &ReleaseView,
    of_list: bool,
) -> WebResult {
    if of_list {
        return Ok(refresh());
    }
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ReleaseFragment {
            project: &project,
            view,
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/releases` (`name`, `desc`, `plandt`): `HX-Refresh`. A `releaseddt`
/// sent anyway is passed on and refused by the business layer (DM6).
async fn create_release<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, RELEASE_FIELDS, &[])?;
    let input = NewReleaseInput {
        name: form.text("name"),
        desc: form.text("desc"),
        plandt: form.text("plandt"),
        releaseddt: form.text("releaseddt"),
    };
    web.run(
        web.services
            .releases()
            .create_release(&web.caller, &p, &input),
    )
    .await?;
    Ok(refresh())
}

/// `GET /projects/{p}/releases/new`: the create dialog, with the level of the `POST`.
async fn new_release<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ReleaseDialog {
            project: &project,
            release: None,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/releases/{id}`: the Release page, with every Work Item assigned to the
/// Release (FR-REL-027…029).
async fn release<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let view = web
        .run(web.services.releases().get_release(&web.caller, &p, id))
        .await?;
    let target = PlanningTarget::Release(view.release.id);
    let items = web
        .run(web.services.views().planning_items(&web.caller, &p, target))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ReleasePage {
            caller: &web.ctx,
            project: &project,
            view: &view,
            section: PlanningSection {
                project: &project.name,
                target,
                items: &items,
            },
        },
    ))
}

/// `PATCH /projects/{p}/releases/{id}`: the Release, or `HX-Refresh` from the list page.
async fn update_release<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, RELEASE_FIELDS, &[])?;
    let patch = ReleasePatch {
        name: form.patch_text("name"),
        desc: form.patch_text("desc"),
        plandt: form.patch_text("plandt"),
        releaseddt: form.patch_text("releaseddt"),
    };
    let view = web
        .run(
            web.services
                .releases()
                .update_release(&web.caller, &p, id, &patch),
        )
        .await?;
    let of_list = of_releases(&web, &state, &headers, &p)?;
    release_changed(&web, &p, &view, of_list).await
}

/// `DELETE /projects/{p}/releases/{id}`: `HX-Refresh` from the list page, else empty.
async fn delete_release<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.run(web.services.releases().delete_release(&web.caller, &p, id))
        .await?;
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        &web.in_project(&p, "/releases")?,
    ))
}

/// `GET /projects/{p}/releases/{id}/edit`: the edit form, in a dialog from the list page, with the
/// level of the `PATCH`.
async fn edit_release<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let view = web
        .run(web.services.releases().get_release(&web.caller, &p, id))
        .await?;
    if of_releases(&web, &state, &headers, &p)? {
        return Ok(fragment(
            StatusCode::OK,
            &ReleaseDialog {
                project: &project,
                release: Some(&view.release),
                csrf_token: web.csrf(),
            },
        ));
    }
    Ok(fragment(
        StatusCode::OK,
        &ReleaseForm {
            project: &project,
            release: &view.release,
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/releases/{id}/release` (`releaseddt`): the Release, or `HX-Refresh` from
/// the list page.
async fn release_release<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["releaseddt"], &[])?;
    let input = ReleaseInput {
        releaseddt: form.text("releaseddt"),
    };
    let view = web
        .run(
            web.services
                .releases()
                .release_release(&web.caller, &p, id, &input),
        )
        .await?;
    let of_list = of_releases(&web, &state, &headers, &p)?;
    release_changed(&web, &p, &view, of_list).await
}
