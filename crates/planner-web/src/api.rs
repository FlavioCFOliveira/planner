//! The `/api/v1` axum router (web-api.md W1, Resource map).
//!
//! Every handler is generic over `S: IServices` (LA15) and does only presentation work: it
//! parses the path, query string and body into the input DTOs (P6, LA10), calls one service
//! method with the `Caller` of [`auth::token_auth`], and maps the output to the response body
//! or the `BusinessError` to problem details (LA13). Level, role and visibility are decided by
//! the services (LA1). Projects are addressed by name (W6); the project parameter is always
//! named `{p}`, which the request log reads (P7).
//!
//! Success (web-api.md W8): a creating `POST` answers 201 with the JSON body of the new
//! resource and `Location` = its `/api/v1` path ([`extract::Created`]); any other operation
//! with an output 200 with its JSON body; an operation that returns nothing 204 without a
//! body. Paged lists answer `{"items", "total", "limit", "offset"}` (W3).
//!
//! # Routes
//!
//! Prefix `/api/v1` ([`PREFIX`]), registered by [`routes`]:
//!
//! | Resource | Methods |
//! |----------|---------|
//! | `/projects` | GET |
//! | `/projects/{p}` | GET, PATCH |
//! | `/projects/{p}/members` | GET, POST |
//! | `/projects/{p}/members/{user_id}` | PATCH, DELETE |
//! | `/projects/{p}/user-search` | GET |
//! | `/projects/{p}/workitems` | GET, POST |
//! | `/projects/{p}/workitems/bulk` | POST |
//! | `/projects/{p}/workitems/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/workitems/{id}/close` | POST |
//! | `/projects/{p}/workitems/{id}/reopen` | POST |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE |
//! | `/projects/{p}/workitems/{id}/comments` | GET, POST |
//! | `/projects/{p}/comments/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/tags` | GET, POST |
//! | `/projects/{p}/tags/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/sprints` | GET, POST |
//! | `/projects/{p}/sprints/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/sprints/{id}/activate` | POST |
//! | `/projects/{p}/sprints/{id}/close` | POST |
//! | `/projects/{p}/sprints/{id}/assign` | POST |
//! | `/projects/{p}/sprints/{id}/unassign` | POST |
//! | `/projects/{p}/releases` | GET, POST |
//! | `/projects/{p}/releases/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/releases/{id}/release` | POST |
//! | `/projects/{p}/releases/{id}/assign` | POST |
//! | `/projects/{p}/releases/{id}/unassign` | POST |
//! | `/projects/{p}/boards` | GET, POST |
//! | `/projects/{p}/boards/{id}` | GET, PATCH, DELETE |
//! | `/projects/{p}/boards/{id}/columns` | POST |
//! | `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH, DELETE |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/place` | PUT |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET |
//! | `/projects/{p}/boards/{id}/moves` | POST |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT |
//! | `/projects/{p}/gantt` | GET |
//! | `/projects/{p}/audit` | GET |
//! | `/users/{id}` | GET |
//! | `/users/{id}/photo` | GET |
//! | `/me` | GET |
//! | `/me/token` | DELETE |
//! | `/oauth/token` | POST, outside the token authentication ([`oauth`]) |

use std::sync::Arc;

use axum::Router;
use planner_business_contracts::services::registry::IServices;

pub mod auth;
pub mod boards;
pub mod bulk;
pub mod comments;
pub mod convert;
pub mod extract;
pub mod me;
pub mod oauth;
pub mod projects;
pub mod releases;
pub mod sprints;
pub mod tags;
pub mod users;
pub mod views;
pub mod work_items;

/// The base path of the WEB API (W1).
pub const PREFIX: &str = "/api/v1";

/// Every `/api/v1` route, with the services as state. The token authentication
/// ([`auth::token_auth`]) and the token bucket are layered on by the router assembly.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new().nest(
        PREFIX,
        Router::new()
            .merge(projects::routes::<S>())
            .merge(users::routes::<S>())
            .merge(work_items::routes::<S>())
            .merge(comments::routes::<S>())
            .merge(tags::routes::<S>())
            .merge(sprints::routes::<S>())
            .merge(releases::routes::<S>())
            .merge(boards::routes::<S>())
            .merge(views::routes::<S>())
            .merge(me::routes::<S>()),
    )
}
