//! WEBSITE pages of projects, settings and membership (FR-PRJ-001, FR-PRJ-010, FR-ACC-001,
//! FR-ACC-009, FR-ACC-014, FR-ACC-018, FR-ACC-019, FR-ACC-020; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/` | GET | page: the readable projects (paged) |
//! | `/projects` | GET | the page of `/` |
//! | `/projects/{p}` | GET, PATCH (`desc`) | page: the Overview, project with `desc` and the Work Item tree / fragment: `desc` |
//! | `/projects/{p}/edit` | GET | fragment: `desc` form |
//! | `/projects/{p}/members` | GET, POST (`user`, `role`) | page: members (paged) / fragment: member row |
//! | `/projects/{p}/members/{user_id}` | PATCH (`role`), DELETE | fragment: member row / empty |
//! | `/projects/{p}/user-search` | GET (`q`) | fragment: `UserSearchResult` |

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use planner_business_contracts::dto::{MemberPatch, NewMemberInput, ProjectSettingsPatch};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{FormNumbers, Web, WebPath, WebQuery, WebResult, WebState, Write, paged};
use super::render::{empty, fragment, page};
use crate::templates::projects::{
    MemberRow, MemberRows, Members, ProjectDesc, ProjectDescForm, ProjectPage, ProjectRows,
    Projects, UserSearch,
};

/// The form the user search results submit with: the member add form of `members.html`.
const MEMBER_ADD_FORM: &str = "member-add";

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/", get(projects::<S>))
        .route("/projects", get(projects::<S>))
        .route(
            "/projects/{p}",
            get(project::<S>).patch(update_settings::<S>),
        )
        .route("/projects/{p}/edit", get(edit_settings::<S>))
        .route(
            "/projects/{p}/members",
            get(members::<S>).post(add_member::<S>),
        )
        .route(
            "/projects/{p}/members/{user_id}",
            axum::routing::patch(update_member::<S>).delete(remove_member::<S>),
        )
        .route("/projects/{p}/user-search", get(user_search::<S>))
}

/// `GET /` and `GET /projects`: the readable projects; an htmx request with `after` gets the
/// following rows.
async fn projects<S: IServices>(web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let input = web.page::<u16>(&query)?;
    let list = web
        .run(web.services.projects().list_projects(&web.caller, &input))
        .await?;
    Ok(paged(if web.htmx && input.after.is_some() {
        fragment(StatusCode::OK, &ProjectRows { page: &list })
    } else {
        page(
            StatusCode::OK,
            &Projects {
                caller: &web.ctx,
                page: &list,
            },
        )
    }))
}

/// `GET /projects/{p}`: the Overview page, with the description and the Work Item tree
/// (FR-PRJ-010, FR-VIEW-019…027).
async fn project<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let settings = web
        .run(web.services.projects().get_settings(&web.caller, &p))
        .await?;
    let tree = web
        .run(web.services.views().work_item_tree(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    Ok(page(
        StatusCode::OK,
        &ProjectPage {
            caller: &web.ctx,
            project: &project,
            settings: &settings,
            tree: &tree,
        },
    ))
}

/// `PATCH /projects/{p}` (`desc`): the description fragment.
async fn update_settings<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let patch = ProjectSettingsPatch {
        desc: form.get("desc").map(|desc| Some(desc.to_owned())),
    };
    let settings = web
        .run(
            web.services
                .projects()
                .update_settings(&web.caller, &p, &patch),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ProjectDesc {
            project: &project,
            settings: &settings,
        },
    ))
}

/// `GET /projects/{p}/edit`: the description form, with the level and role of the `PATCH`.
async fn edit_settings<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let settings = web
        .run(web.services.projects().get_settings(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProjectDescForm {
            project: &project,
            settings: &settings,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/members`: the members page; an htmx request with `after` gets the
/// following rows.
async fn members<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let input = web.page::<u32>(&query)?;
    let list = web
        .run(web.services.access().list_members(&web.caller, &p, &input))
        .await?;
    let project = web.project(&p).await?;
    Ok(paged(if web.htmx && input.after.is_some() {
        fragment(
            StatusCode::OK,
            &MemberRows {
                project: &project,
                page: &list,
                csrf_token: web.csrf(),
            },
        )
    } else {
        page(
            StatusCode::OK,
            &Members {
                caller: &web.ctx,
                project: &project,
                page: &list,
            },
        )
    }))
}

/// `POST /projects/{p}/members` (`user`, `role`): the new member's row.
async fn add_member<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let input = NewMemberInput {
        user: numbers.number("user", "FR-ACC-009", form.get("user")),
        role: form.text("role"),
    };
    web.form_numbers(numbers)?;
    let member = web
        .run(web.services.access().add_member(&web.caller, &p, &input))
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &MemberRow {
            project: &project,
            member: &member,
            csrf_token: web.csrf(),
        },
    ))
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`): the member's row.
async fn update_member<S: IServices>(
    WebPath((p, user_id)): WebPath<(String, u32)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let patch = MemberPatch {
        role: form.text("role"),
    };
    let member = web
        .run(
            web.services
                .access()
                .update_member(&web.caller, &p, user_id, &patch),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &MemberRow {
            project: &project,
            member: &member,
            csrf_token: web.csrf(),
        },
    ))
}

/// `DELETE /projects/{p}/members/{user_id}`: empty.
async fn remove_member<S: IServices>(
    WebPath((p, user_id)): WebPath<(String, u32)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(
        web.services
            .access()
            .remove_member(&web.caller, &p, user_id),
    )
    .await?;
    Ok(empty())
}

/// `GET /projects/{p}/user-search` (`q`): the results, as radio buttons of the member add form.
async fn user_search<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let result = web
        .run(web.services.access().search_project_users(
            &web.caller,
            &p,
            query.get("q").unwrap_or_default(),
        ))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &UserSearch {
            result: &result,
            field: "user",
            form: MEMBER_ADD_FORM,
            multiple: false,
        },
    ))
}
