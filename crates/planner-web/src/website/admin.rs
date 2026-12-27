//! WEBSITE administrator pages (FR-PRJ-008, FR-PRJ-009, FR-ACC-007, FR-ACC-010…016,
//! FR-ACC-021, FR-IDN-006, FR-IDN-007, FR-IDN-010…020, FR-AUD-011, FR-AUD-012; web-api.md
//! WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/admin/projects` | GET (`page`, `order`), POST (`name`, repeated `owner`) | page: projects (paged) / `HX-Refresh` |
//! | `/admin/projects/new` | GET | fragment: create form with the owner search |
//! | `/admin/projects/{p}` | DELETE | `HX-Refresh` |
//! | `/admin/user-search` | GET (`q`) | fragment: `UserSearchResult` |
//! | `/admin/users` | GET (`page`, `order`) | page: users (paged) |
//! | `/admin/users/{id}` | GET, PATCH (`name`, `email`, `displayname`) | page: the user's `ProfileView` / fragment |
//! | `/admin/users/{id}/edit` | GET | fragment: profile form |
//! | `/admin/users/{id}/photo` | PUT (`multipart/form-data`, field `photo`; body limit 2,162,688 bytes, P5), DELETE | fragment: photo |
//! | `/admin/users/{id}/deactivate` | POST | fragment: user row |
//! | `/admin/users/{id}/reactivate` | POST | fragment: user row |
//! | `/admin/users/{id}/admin` | PUT, DELETE | fragment: user row |
//! | `/admin/audit` | GET (`page`, `order`) | page: central audit log (paged) |
//!
//! Administrator status is checked by each operation; a non-administrator receives the unit's
//! `FORBIDDEN`, rendered as any refusal (LA1).

use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{AdminUserView, NewProjectInput, ProfileView};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;

use super::extract::{
    FormNumbers, PhotoWrite, Web, WebPath, WebQuery, WebResult, WebState, Write, deleted_from,
};
use super::identity::profile_patch;
use super::render::{fragment, page, refresh};
use crate::http::p5_body_limit::PHOTO_BODY_LIMIT;
use crate::templates::admin::{
    AdminProjectForm, AdminProjectsPage, AdminUserRow, AdminUsersPage, OWNER_FIELD,
    PROJECT_ADD_FORM,
};
use crate::templates::audit::PlatformAuditPage;
use crate::templates::identity::{
    PhotoFragment, ProfileForm, ProfileFragment, ProfilePage, ProfilePath,
};
use crate::templates::projects::UserSearch;

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route(
            "/admin/projects",
            get(projects::<S>).post(create_project::<S>),
        )
        .route("/admin/projects/new", get(new_project::<S>))
        .route(
            "/admin/projects/{p}",
            axum::routing::delete(delete_project::<S>),
        )
        .route("/admin/user-search", get(user_search::<S>))
        .route("/admin/users", get(users::<S>))
        .route("/admin/users/{id}", get(user::<S>).patch(update_user::<S>))
        .route("/admin/users/{id}/edit", get(edit_user::<S>))
        .route(
            "/admin/users/{id}/photo",
            put(set_photo::<S>)
                .delete(remove_photo::<S>)
                .layer(DefaultBodyLimit::max(PHOTO_BODY_LIMIT)),
        )
        .route("/admin/users/{id}/deactivate", post(deactivate::<S>))
        .route("/admin/users/{id}/reactivate", post(reactivate::<S>))
        .route(
            "/admin/users/{id}/admin",
            put(grant_admin::<S>).delete(remove_admin::<S>),
        )
        .route("/admin/audit", get(audit::<S>))
}

/// `GET /admin/projects`: the projects page (`page`, `order`), by name (web-api.md Project
/// listing, List pages).
async fn projects<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .projects()
                .list_projects(&web.caller, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond("/admin/projects", "", list.total) {
        return Ok(last);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &AdminProjectsPage {
            caller: &web.ctx,
            page: &list,
            at: request.at,
        },
    ))
}

/// `POST /admin/projects` (`name`, repeated `owner`): `HX-Refresh`.
async fn create_project<S: IServices>(Write { web, form }: Write<S>) -> WebResult {
    let mut numbers = FormNumbers::new();
    let input = NewProjectInput {
        name: form.text("name"),
        owners: numbers.numbers("owners", "FR-ACC-015", form.all(OWNER_FIELD)),
    };
    web.form_numbers(numbers)?;
    web.run(web.services.projects().create_project(&web.caller, &input))
        .await?;
    Ok(refresh())
}

/// `GET /admin/projects/new`: the create form, for administrators only.
async fn new_project<S: IServices>(web: Web<S>) -> WebResult {
    web.run(web.services.projects().new_project_form(&web.caller))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &AdminProjectForm {
            csrf_token: web.csrf(),
        },
    ))
}

/// `DELETE /admin/projects/{p}`: `HX-Refresh`.
async fn delete_project<S: IServices>(
    WebPath(p): WebPath<String>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(web.services.projects().delete_project(&web.caller, &p))
        .await?;
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        "/admin/projects",
    ))
}

/// `GET /admin/user-search` (`q`): the results, as checkboxes of the project create form.
async fn user_search<S: IServices>(web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let result = web
        .run(
            web.services
                .access()
                .search_users(&web.caller, query.get("q").unwrap_or_default()),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &UserSearch {
            result: &result,
            field: OWNER_FIELD,
            form: PROJECT_ADD_FORM,
            multiple: true,
        },
    ))
}

/// `GET /admin/users`: the users page (`page`, `order`; web-api.md List pages).
async fn users<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .identity()
                .list_users(&web.caller, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond("/admin/users", "", list.total) {
        return Ok(last);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &AdminUsersPage {
            caller: &web.ctx,
            page: &list,
            at: request.at,
        },
    ))
}

/// The profile path of `profile` under `/admin/users`.
const fn admin_path(profile: &ProfileView) -> ProfilePath {
    ProfilePath::Admin(profile.user.id)
}

/// `GET /admin/users/{id}`: the user's profile page.
async fn user<S: IServices>(mut web: Web<S>, WebPath(id): WebPath<u32>) -> WebResult {
    let profile = web
        .run(web.services.identity().user_profile(&web.caller, id))
        .await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ProfilePage {
            caller: &web.ctx,
            profile: &profile,
            base: admin_path(&profile),
        },
    ))
}

/// `PATCH /admin/users/{id}` (`name`, `email`, `displayname`): the profile fragment.
async fn update_user<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let profile = web
        .run(
            web.services
                .identity()
                .update_user_profile(&web.caller, id, &profile_patch(&form)),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProfileFragment {
            profile: &profile,
            base: admin_path(&profile),
        },
    ))
}

/// `GET /admin/users/{id}/edit`: the profile form.
async fn edit_user<S: IServices>(web: Web<S>, WebPath(id): WebPath<u32>) -> WebResult {
    let profile = web
        .run(web.services.identity().user_profile(&web.caller, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProfileForm {
            profile: &profile,
            base: admin_path(&profile),
            csrf_token: web.csrf(),
        },
    ))
}

/// The photo fragment of `profile`.
fn photo_fragment<S: IServices>(web: &Web<S>, profile: &ProfileView) -> Response {
    fragment(
        StatusCode::OK,
        &PhotoFragment {
            profile,
            base: admin_path(profile),
            csrf_token: web.csrf(),
        },
    )
}

/// `PUT /admin/users/{id}/photo` (`photo`): the photo fragment.
async fn set_photo<S: IServices>(
    WebPath(id): WebPath<u32>,
    PhotoWrite { web, photo }: PhotoWrite<S>,
) -> WebResult {
    let profile = web
        .run(
            web.services
                .identity()
                .set_user_photo(&web.caller, id, &photo),
        )
        .await?;
    Ok(photo_fragment(&web, &profile))
}

/// `DELETE /admin/users/{id}/photo`: the photo fragment.
async fn remove_photo<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let profile = web
        .run(web.services.identity().remove_user_photo(&web.caller, id))
        .await?;
    Ok(photo_fragment(&web, &profile))
}

/// The row of `view`.
fn user_row<S: IServices>(web: &Web<S>, view: &AdminUserView) -> Response {
    fragment(
        StatusCode::OK,
        &AdminUserRow {
            view,
            csrf_token: web.csrf(),
        },
    )
}

/// `POST /admin/users/{id}/deactivate`: the user row.
async fn deactivate<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let view = web
        .run(web.services.identity().deactivate_user(&web.caller, id))
        .await?;
    Ok(user_row(&web, &view))
}

/// `POST /admin/users/{id}/reactivate`: the user row.
async fn reactivate<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let view = web
        .run(web.services.identity().reactivate_user(&web.caller, id))
        .await?;
    Ok(user_row(&web, &view))
}

/// `PUT /admin/users/{id}/admin`: the user row.
async fn grant_admin<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let view = web
        .run(web.services.access().grant_admin(&web.caller, id))
        .await?;
    Ok(user_row(&web, &view))
}

/// `DELETE /admin/users/{id}/admin`: the user row.
async fn remove_admin<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let view = web
        .run(web.services.access().remove_admin(&web.caller, id))
        .await?;
    Ok(user_row(&web, &view))
}

/// `GET /admin/audit` (`page`, `order`): a page of the central audit log.
async fn audit<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let request = web.list(&query)?;
    let entries = web
        .run(
            web.services
                .audit()
                .platform_audit(&web.caller, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond("/admin/audit", "", entries.total) {
        return Ok(last);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &PlatformAuditPage {
            caller: &web.ctx,
            project: None,
            page: &entries,
            at: request.at,
        },
    ))
}
