//! The WEBSITE axum router: pages and htmx fragments (web-api.md W7, WEBSITE routes).
//!
//! Every handler is generic over `S: IServices` (LA15) and takes the session `Caller` from
//! [`extract::Web`] (`GET`) or [`extract::Write`] (`POST`, `PUT`, `PATCH`, `DELETE`, after the
//! CSRF checks). It passes form and query values to one service operation as strings in the
//! input DTOs (LA10), renders the sprint 4 templates through [`render`] (SE7 header, T9), and
//! renders a refusal as the error fragment (htmx) or `error.html` ([`extract::WebError`]).
//! Rights, flags and the `GUI` device come from the business layer (LA1, LA29). Every full
//! page carries the project switcher, and every 200 full project page writes the
//! remembered-project cookie ([`switcher`]; web-api.md Project switcher targets; security.md
//! SE8).
//!
//! # Routes
//!
//! Registered by [`routes`]:
//!
//! | Route | Methods | Module |
//! |-------|---------|--------|
//! | `/auth/login` | GET | [`auth`] |
//! | `/auth/callback` | GET | [`auth`] |
//! | `/auth/logout` | POST | [`auth`] |
//! | `/oauth/authorize` | GET, POST | [`oauth`] |
//! | `/oauth/result` | GET | [`oauth`] |
//! | `/` | GET | [`projects`] |
//! | `/projects` | GET | [`projects`] |
//! | `/projects/{p}` | GET, PATCH | [`projects`] |
//! | `/projects/{p}/edit` | GET | [`projects`] |
//! | `/projects/{p}/members` | GET, POST | [`projects`] |
//! | `/projects/{p}/members/{user_id}` | PATCH, DELETE | [`projects`] |
//! | `/projects/{p}/user-search` | GET | [`projects`] |
//! | `/projects/{p}/workitems` | GET, POST | [`work_items`] |
//! | `/projects/{p}/workitems/new` | GET | [`work_items`] |
//! | `/projects/{p}/workitems/{id}` | GET, PATCH, DELETE | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/panel` | GET | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/panel/{section}` | GET | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/close` | POST | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/links/new` | GET | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/links/search` | GET | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/comments` | GET, POST | [`work_items`] |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET | [`work_items`] |
//! | `/projects/{p}/comments/{id}` | GET, PATCH, DELETE | [`work_items`] |
//! | `/projects/{p}/comments/{id}/edit` | GET | [`work_items`] |
//! | `/projects/{p}/tags` | GET, POST | [`planning`] |
//! | `/projects/{p}/tags/new` | GET | [`planning`] |
//! | `/projects/{p}/tags/{id}` | GET, PATCH, DELETE | [`planning`] |
//! | `/projects/{p}/tags/{id}/edit` | GET | [`planning`] |
//! | `/projects/{p}/sprints` | GET, POST | [`planning`] |
//! | `/projects/{p}/sprints/new` | GET | [`planning`] |
//! | `/projects/{p}/sprints/{id}` | GET, PATCH, DELETE | [`planning`] |
//! | `/projects/{p}/sprints/{id}/edit` | GET | [`planning`] |
//! | `/projects/{p}/sprints/{id}/activate` | POST | [`planning`] |
//! | `/projects/{p}/sprints/{id}/close` | POST | [`planning`] |
//! | `/projects/{p}/releases` | GET, POST | [`planning`] |
//! | `/projects/{p}/releases/new` | GET | [`planning`] |
//! | `/projects/{p}/releases/{id}` | GET, PATCH, DELETE | [`planning`] |
//! | `/projects/{p}/releases/{id}/edit` | GET | [`planning`] |
//! | `/projects/{p}/releases/{id}/release` | POST | [`planning`] |
//! | `/projects/{p}/boards` | GET, POST | [`boards`] |
//! | `/projects/{p}/boards/new` | GET | [`boards`] |
//! | `/projects/{p}/boards/switcher` | GET | [`boards`] |
//! | `/projects/{p}/boards/{id}` | GET, PATCH, DELETE | [`boards`] |
//! | `/projects/{p}/boards/{id}/edit` | GET | [`boards`] |
//! | `/projects/{p}/boards/{id}/columns/new` | GET | [`boards`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH | [`boards`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/new` | GET | [`boards`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET | [`boards`] |
//! | `/projects/{p}/boards/{id}/moves` | POST | [`boards`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT | [`boards`] |
//! | `/projects/{p}/gantt` | GET | [`views`] |
//! | `/projects/{p}/audit` | GET | [`views`] |
//! | `/projects/{p}/filter-values` | GET | [`views`] |
//! | `/projects/{p}/tag-search` | GET | [`views`] |
//! | `/users/{id}` | GET | [`identity`] |
//! | `/users/{id}/photo` | GET | [`identity`] |
//! | `/profile` | GET, PATCH | [`identity`] |
//! | `/profile/edit` | GET | [`identity`] |
//! | `/profile/photo` | PUT, DELETE | [`identity`] |
//! | `/tokens` | GET | [`identity`] |
//! | `/tokens/{id}/revoke` | POST | [`identity`] |
//! | `/admin/projects` | GET, POST | [`admin`] |
//! | `/admin/new-project` | GET | [`admin`] |
//! | `/admin/projects/{p}` | GET, DELETE | [`admin`] |
//! | `/admin/user-search` | GET | [`admin`] |
//! | `/admin/users` | GET | [`admin`] |
//! | `/admin/users/{id}` | GET, PATCH | [`admin`] |
//! | `/admin/users/{id}/edit` | GET | [`admin`] |
//! | `/admin/users/{id}/photo` | PUT, DELETE | [`admin`] |
//! | `/admin/users/{id}/deactivate` | POST | [`admin`] |
//! | `/admin/users/{id}/reactivate` | POST | [`admin`] |
//! | `/admin/users/{id}/admin` | PUT, DELETE | [`admin`] |
//! | `/admin/audit` | GET | [`admin`] |

use axum::Router;
use planner_business_contracts::services::registry::IServices;

pub mod admin;
pub mod auth;
pub mod boards;
pub mod extract;
pub mod identity;
pub mod oauth;
pub mod planning;
pub mod projects;
pub mod render;
pub mod switcher;
pub mod views;
pub mod work_items;

pub use extract::{Site, WebState};

/// Every WEBSITE route, with the [`WebState`] as state.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .merge(auth::routes::<S>())
        .merge(oauth::routes::<S>())
        .merge(projects::routes::<S>())
        .merge(work_items::routes::<S>())
        .merge(planning::routes::<S>())
        .merge(boards::routes::<S>())
        .merge(views::routes::<S>())
        .merge(identity::routes::<S>())
        .merge(admin::routes::<S>())
        // P8: the remembered-project cookie of the full project pages (security.md SE8).
        .route_layer(axum::middleware::from_fn(switcher::remember_project))
}
