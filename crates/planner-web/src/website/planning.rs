//! WEBSITE pages of project tags, Sprints and Releases (FR-TAG-*, FR-SPR-*, FR-REL-*;
//! web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/tags` | GET (`page`, `limit`, `order`), POST | page: tags (paged) / `HX-Refresh` |
//! | `/projects/{p}/tags/new` | GET | fragment: create form |
//! | `/projects/{p}/tags/{id}` | GET, PATCH, DELETE | fragment: tag row / `HX-Refresh` |
//! | `/projects/{p}/tags/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/sprints` | GET (`page`, `limit`, `order`), POST | page: Sprints (paged) / `HX-Refresh` |
//! | `/projects/{p}/sprints/new` | GET | fragment: create form |
//! | `/projects/{p}/sprints/{id}` | GET, PATCH, DELETE | page: Sprint, its progress and its Work Items (whole) / fragment: Sprint / `HX-Refresh` from the list page |
//! | `/projects/{p}/sprints/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/sprints/{id}/activate` | POST | fragment: Sprint |
//! | `/projects/{p}/sprints/{id}/close` | POST | fragment: Sprint |
//! | `/projects/{p}/releases` | GET (`page`, `limit`, `order`), POST | page: Releases (paged) / `HX-Refresh` |
//! | `/projects/{p}/releases/new` | GET | fragment: create form |
//! | `/projects/{p}/releases/{id}` | GET, PATCH, DELETE | page: Release, its progress and its Work Items (whole) / fragment: Release / `HX-Refresh` from the list page |
//! | `/projects/{p}/releases/{id}/edit` | GET | fragment: edit form |
//! | `/projects/{p}/releases/{id}/release` | POST (`releaseddt`) | fragment: Release |

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use planner_business_contracts::dto::{
    NewReleaseInput, NewSprintInput, NewTagInput, PlanningTarget, ReleaseInput, ReleasePatch,
    ReleaseView, SprintPatch, SprintView, TagPatch,
};
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_domain::entities::Tag;

use super::extract::{Act, Web, WebPath, WebQuery, WebResult, WebState, Write, deleted_from};
use super::render::{fragment, page, refresh};
use crate::templates::planning::{
    ReleaseForm, ReleaseFragment, ReleasePage, ReleasesPage, SprintForm, SprintFragment,
    SprintPage, SprintsPage,
};
use crate::templates::planning_items::PlanningSection;
use crate::templates::tags::{TagForm, TagRow, TagsPage};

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

/// `GET /projects/{p}/tags`: the tags page (`page`, `limit`, `order`; web-api.md List pages).
async fn tags<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .tags()
                .list_tags(&web.caller, &p, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond(&web.in_project(&p, "/tags")?, "", &list) {
        return Ok(last);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &TagsPage {
            caller: &web.ctx,
            project: &project,
            page: &list,
            at: request.at(&list),
        },
    ))
}

/// The row of `tag`.
async fn tag_row<S: IServices>(web: &Web<S>, p: &str, tag: &Tag) -> WebResult {
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &TagRow {
            project: &project,
            tag,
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

/// `GET /projects/{p}/tags/new`: the create form, with the level of the `POST`.
async fn new_tag<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &TagForm {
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
    tag_row(&web, &p, &tag).await
}

/// `PATCH /projects/{p}/tags/{id}`: the tag's row. With `color_none` the colour is cleared,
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
    let tag = web
        .run(
            web.services
                .tags()
                .update_tag(&web.caller, &p, &tag, &patch),
        )
        .await?;
    tag_row(&web, &p, &tag).await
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

/// `GET /projects/{p}/tags/{id}/edit`: the edit form, with the level of the `PATCH`.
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
        &TagForm {
            project: &project,
            tag: Some(&tag),
            csrf_token: web.csrf(),
        },
    ))
}

// ---------------------------------------------------------------------------------------------
// Sprints
// ---------------------------------------------------------------------------------------------

/// `GET /projects/{p}/sprints`: the Sprints page (`page`, `limit`, `order`; web-api.md List pages).
async fn sprints<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .sprints()
                .list_sprints(&web.caller, &p, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond(&web.in_project(&p, "/sprints")?, "", &list) {
        return Ok(last);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &SprintsPage {
            caller: &web.ctx,
            project: &project,
            page: &list,
            at: request.at(&list),
        },
    ))
}

/// The fragment of `view`.
async fn sprint_fragment<S: IServices>(web: &Web<S>, p: &str, view: &SprintView) -> WebResult {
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

/// `GET /projects/{p}/sprints/new`: the create form, with the level of the `POST`.
async fn new_sprint<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &SprintForm {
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

/// `PATCH /projects/{p}/sprints/{id}`: the Sprint.
async fn update_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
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
    sprint_fragment(&web, &p, &view).await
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

/// `GET /projects/{p}/sprints/{id}/edit`: the edit form, with the level of the `PATCH`.
async fn edit_sprint<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let view = web
        .run(web.services.sprints().get_sprint(&web.caller, &p, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &SprintForm {
            project: &project,
            sprint: Some(&view.sprint),
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/sprints/{id}/activate`: the Sprint.
async fn activate_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Act(web): Act<S>,
) -> WebResult {
    let view = web
        .run(web.services.sprints().activate_sprint(&web.caller, &p, id))
        .await?;
    sprint_fragment(&web, &p, &view).await
}

/// `POST /projects/{p}/sprints/{id}/close`: the Sprint.
async fn close_sprint<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Act(web): Act<S>,
) -> WebResult {
    let view = web
        .run(web.services.sprints().close_sprint(&web.caller, &p, id))
        .await?;
    sprint_fragment(&web, &p, &view).await
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// `GET /projects/{p}/releases`: the Releases page (`page`, `limit`, `order`; web-api.md List pages).
async fn releases<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .releases()
                .list_releases(&web.caller, &p, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond(&web.in_project(&p, "/releases")?, "", &list) {
        return Ok(last);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ReleasesPage {
            caller: &web.ctx,
            project: &project,
            page: &list,
            at: request.at(&list),
        },
    ))
}

/// The fragment of `view`.
async fn release_fragment<S: IServices>(web: &Web<S>, p: &str, view: &ReleaseView) -> WebResult {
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

/// `GET /projects/{p}/releases/new`: the create form, with the level of the `POST`.
async fn new_release<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ReleaseForm {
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

/// `PATCH /projects/{p}/releases/{id}`: the Release.
async fn update_release<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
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
    release_fragment(&web, &p, &view).await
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

/// `GET /projects/{p}/releases/{id}/edit`: the edit form, with the level of the `PATCH`.
async fn edit_release<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let view = web
        .run(web.services.releases().get_release(&web.caller, &p, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ReleaseForm {
            project: &project,
            release: Some(&view.release),
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /projects/{p}/releases/{id}/release` (`releaseddt`): the Release.
async fn release_release<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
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
    release_fragment(&web, &p, &view).await
}
