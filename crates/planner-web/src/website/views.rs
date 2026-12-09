//! WEBSITE pages of the Gantt chart and the project audit log (FR-VIEW-003…018, FR-AUD-010,
//! FR-AUD-012; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/gantt` | GET (`sprint`, `release`) | page: `GanttView` |
//! | `/projects/{p}/audit` | GET (`after`, `limit`, `order`) | page (paged) |
//!
//! The Gantt template only scales the day offsets of the business view model to pixels; the
//! audit description is built by the template from the structured entry (LA30). The audit
//! `order` is passed to the business layer as sent; the "Load more" request of the following
//! rows echoes `desc`, any other value as the default ascending order. Both audit pages page as
//! W7 Pages: an htmx request carrying `after` gets the rows fragment, and the response sends
//! `Vary: HX-Request`.

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use planner_business_contracts::dto::FilterInput;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{Fields, Web, WebPath, WebQuery, WebResult, WebState, paged};
use super::render::{fragment, page};
use crate::templates::audit::{AuditOrder, ProjectAuditPage, ProjectAuditRows};
use crate::templates::gantt::{GanttFilters, GanttPage};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/gantt", get(gantt::<S>))
        .route("/projects/{p}/audit", get(audit::<S>))
}

/// The `order` that an audit page's "Load more" keeps: `desc` when the request asked for it.
#[must_use]
pub fn audit_order(query: &Fields) -> AuditOrder {
    if query.get("order") == Some(AuditOrder::Desc.as_param()) {
        AuditOrder::Desc
    } else {
        AuditOrder::Asc
    }
}

/// `GET /projects/{p}/gantt` (`sprint`, `release`): the Gantt chart page.
async fn gantt<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let filters = GanttFilters {
        sprint: web.number("sprint", query.get("sprint"))?,
        release: web.number("release", query.get("release"))?,
    };
    let filter = FilterInput {
        sprint: filters.sprint,
        release: filters.release,
        assignee: None,
    };
    let view = web
        .run(web.services.views().gantt(&web.caller, &p, &filter))
        .await?;
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &GanttPage {
            caller: &web.ctx,
            project: &project,
            view: &view,
            options: &options,
            filters,
        },
    ))
}

/// `GET /projects/{p}/audit` (`after`, `limit`, `order`): a page of the project audit log; an
/// htmx request with `after` gets the following rows, in the requested order.
async fn audit<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let input = web.page::<u32>(&query)?;
    let entries = web
        .run(web.services.audit().project_audit(&web.caller, &p, &input))
        .await?;
    let project = web.project(&p).await?;
    let order = audit_order(&query);
    web.load_switcher().await?;
    Ok(paged(if web.htmx && input.after.is_some() {
        fragment(
            StatusCode::OK,
            &ProjectAuditRows {
                project: Some(&project),
                page: &entries,
                order,
            },
        )
    } else {
        page(
            StatusCode::OK,
            &ProjectAuditPage {
                caller: &web.ctx,
                project: Some(&project),
                page: &entries,
                order,
            },
        )
    }))
}
