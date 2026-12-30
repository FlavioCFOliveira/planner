//! WEBSITE administrator pages (FR-PRJ-008, FR-PRJ-009, FR-ACC-007, FR-ACC-010…016,
//! FR-ACC-021, FR-IDN-006, FR-IDN-007, FR-IDN-010…020, FR-AUD-011, FR-AUD-012, FR-PRJ-024…031, FR-PRJ-036…041,
//! FR-IDN-035…040, FR-AUD-023…031; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/admin/projects` | GET (the filter, `order`, `limit`, `page`), POST (`name`, repeated `owner`) | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh` |
//! | `/admin/new-project` | GET | fragment: create dialog with the owner search; not under `/admin/projects`, where `new` is the page of a project of that name (FR-PRJ-036) |
//! | `/admin/projects/{p}` | GET (the filter of the members, `order`, `limit`, `page`), DELETE | page: the project, its description and its members, 303 to the canonical address / `HX-Refresh` for the list, `HX-Redirect` to it for the page of the project |
//! | `/admin/user-search` | GET (`q`) | fragment: `UserSearchResult` |
//! | `/admin/users` | GET (the filter, `order`, `limit`, `page`) | page: list and filter bar (paged), 303 to the canonical address |
//! | `/admin/users/{id}` | GET, PATCH (`name`, `email`, `displayname`) | page: the user's `ProfileView` / fragment |
//! | `/admin/users/{id}/edit` | GET | fragment: profile form |
//! | `/admin/users/{id}/photo` | PUT (`multipart/form-data`, field `photo`; body limit 2,162,688 bytes, P5), DELETE | fragment: photo, and the avatar of the header out of band for the caller's own |
//! | `/admin/users/{id}/deactivate` | POST | `HX-Refresh` |
//! | `/admin/users/{id}/reactivate` | POST | `HX-Refresh` |
//! | `/admin/users/{id}/admin` | PUT, DELETE | `HX-Refresh` |
//! | `/admin/audit` | GET (the filter, `order`, `limit`, `page`) | page: list and filter bar (paged), 303 to the canonical address; to an htmx request, 200 with `HX-Redirect` to it |
//!
//! Administrator status is checked by each operation; a non-administrator receives the unit's
//! `FORBIDDEN`, rendered as any refusal (LA1).

use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{NewProjectInput, ProfileView};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;

use super::boards::redirect_to;
use super::extract::{
    Act, PhotoWrite, Web, WebPath, WebQuery, WebResult, WebState, Write, deleted_with_page,
};
use super::identity::{photo_changed, profile_patch};
use super::planning::planning_request;
use super::render::{fragment, page, refresh};
use crate::http::p5_body_limit::PHOTO_BODY_LIMIT;
use crate::templates::admin::{
    AdminProjectPage, AdminProjectsPage, AdminUsersPage, OWNER_FIELD, PROJECT_ADD_FORM,
    PROJECTS_PATH, ProjectDialog, USERS_PATH, admin_project_query, user_query,
};
use crate::templates::audit::{PlatformAuditPage, audit_query};
use crate::templates::identity::{ProfileForm, ProfileFragment, ProfilePage, ProfilePath};
use crate::templates::projects::{UserSearch, member_query};
use crate::templates::urls::admin_project_url;

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route(
            "/admin/projects",
            get(projects::<S>).post(create_project::<S>),
        )
        .route("/admin/new-project", get(new_project::<S>))
        .route(
            "/admin/projects/{p}",
            get(project::<S>).delete(delete_project::<S>),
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

/// `GET /admin/projects`: every project under the filter of the address (FR-PRJ-024…031; web-api.md
/// List pages). An address that is not in canonical form is answered with 303 to the canonical one.
async fn projects<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery, uri: Uri) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(
            web.services
                .projects()
                .administered_projects(&web.caller, &input),
        )
        .await?;
    let filter = admin_project_query(&list);
    if let Some(canonical) = request.canonical(&uri, PROJECTS_PATH, filter, &list.page) {
        return Ok(canonical);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &AdminProjectsPage {
            caller: &web.ctx,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// `POST /admin/projects` (`name`, repeated `owner`): `HX-Refresh`.
async fn create_project<S: IServices>(Write { web, form }: Write<S>) -> WebResult {
    web.accept(&form, &["name"], &[OWNER_FIELD])?;
    let input = NewProjectInput {
        name: form.text("name"),
        owners: form.texts(OWNER_FIELD),
    };
    web.run(web.services.projects().create_project(&web.caller, &input))
        .await?;
    Ok(refresh())
}

/// `GET /admin/new-project`: the create dialog, for administrators only.
async fn new_project<S: IServices>(web: Web<S>) -> WebResult {
    web.run(web.services.projects().new_project_form(&web.caller))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProjectDialog {
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /admin/projects/{p}`: the administration page of the project, with its members under the filter of
/// the address (FR-PRJ-036…041; web-api.md List pages). `administered_project` is the first call: it
/// decides who opens the page. An address that is not in canonical form is answered with 303 to the
/// canonical one.
async fn project<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let administered = web
        .run(
            web.services
                .projects()
                .administered_project(&web.caller, &p),
        )
        .await?;
    let list = web
        .run(web.services.access().list_members(&web.caller, &p, &input))
        .await?;
    let path = admin_project_url(&administered.settings.name).to_string();
    if let Some(canonical) = request.canonical(&uri, &path, member_query(&list), &list.page) {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &AdminProjectPage {
            caller: &web.ctx,
            project: &project,
            id: administered.id,
            settings: &administered.settings,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// `DELETE /admin/projects/{p}`: `HX-Refresh` for the list; `HX-Redirect` to it for the page of the
/// project (FR-PRJ-031, FR-PRJ-040).
async fn delete_project<S: IServices>(
    WebPath(p): WebPath<String>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.run(web.services.projects().delete_project(&web.caller, &p))
        .await?;
    Ok(deleted_with_page(
        &state.site.public_origin,
        &headers,
        PROJECTS_PATH,
    ))
}

/// `GET /admin/user-search` (`q`): the results, as checkboxes of the project create dialog.
async fn user_search<S: IServices>(web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    web.accept(&query, &["q"], &[])?;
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

/// `GET /admin/users`: every user under the filter of the address (FR-IDN-035…040; web-api.md List
/// pages), as [`projects`].
async fn users<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery, uri: Uri) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.identity().list_users(&web.caller, &input))
        .await?;
    if let Some(canonical) = request.canonical(&uri, USERS_PATH, user_query(&list), &list.page) {
        return Ok(canonical);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &AdminUsersPage {
            caller: &web.ctx,
            list: &list,
            at: request.at(&list.page),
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
    let patch = profile_patch(&web, &form)?;
    let profile = web
        .run(
            web.services
                .identity()
                .update_user_profile(&web.caller, id, &patch),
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
    Ok(photo_changed(&web, &profile, admin_path(&profile)))
}

/// `DELETE /admin/users/{id}/photo`: the photo fragment.
async fn remove_photo<S: IServices>(WebPath(id): WebPath<u32>, Act(web): Act<S>) -> WebResult {
    let profile = web
        .run(web.services.identity().remove_user_photo(&web.caller, id))
        .await?;
    Ok(photo_changed(&web, &profile, admin_path(&profile)))
}

/// `POST /admin/users/{id}/deactivate`: `HX-Refresh` (FR-IDN-039).
async fn deactivate<S: IServices>(WebPath(id): WebPath<u32>, Act(web): Act<S>) -> WebResult {
    web.run(web.services.identity().deactivate_user(&web.caller, id))
        .await?;
    Ok(refresh())
}

/// `POST /admin/users/{id}/reactivate`: `HX-Refresh` (FR-IDN-039).
async fn reactivate<S: IServices>(WebPath(id): WebPath<u32>, Act(web): Act<S>) -> WebResult {
    web.run(web.services.identity().reactivate_user(&web.caller, id))
        .await?;
    Ok(refresh())
}

/// `PUT /admin/users/{id}/admin`: `HX-Refresh` (FR-IDN-039).
async fn grant_admin<S: IServices>(WebPath(id): WebPath<u32>, Act(web): Act<S>) -> WebResult {
    web.run(web.services.access().grant_admin(&web.caller, id))
        .await?;
    Ok(refresh())
}

/// `DELETE /admin/users/{id}/admin`: `HX-Refresh` (FR-IDN-039).
async fn remove_admin<S: IServices>(WebPath(id): WebPath<u32>, Act(web): Act<S>) -> WebResult {
    web.run(web.services.access().remove_admin(&web.caller, id))
        .await?;
    Ok(refresh())
}

/// `GET /admin/audit`: the central audit log under the filter of the address, as [`projects`]. An htmx
/// request comes from the filter bar, which asks before it leaves the page: an accepted filter is
/// answered with 200 and `HX-Redirect` to the canonical address, a refused one as any refusal
/// (FR-AUD-023…031).
async fn audit<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery, uri: Uri) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.audit().platform_audit(&web.caller, &input))
        .await?;
    let (path, filter) = ("/admin/audit", audit_query(&list));
    if web.htmx {
        return Ok(redirect_to(&request.address(path, filter, &list.page)));
    }
    if let Some(canonical) = request.canonical(&uri, path, filter, &list.page) {
        return Ok(canonical);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &PlatformAuditPage {
            caller: &web.ctx,
            project: None,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}
