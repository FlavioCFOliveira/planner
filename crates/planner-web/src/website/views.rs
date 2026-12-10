//! WEBSITE pages of the Gantt chart and the project audit log (FR-VIEW-003…018, FR-AUD-010,
//! FR-AUD-012; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/gantt` | GET (`sprint`, `release`) | page: `GanttView` |
//! | `/projects/{p}/audit` | GET (`after`, `limit`, `order`) | page (paged) |
//! | `/projects/{p}/filter-values` | GET (`view`, `field`, `op`, `q`) | fragment: the filter bar's suggestions |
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
use planner_business_contracts::dto::{FilterField, FilterOp, FilterView, GanttFilterInput};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{Fields, Web, WebPath, WebQuery, WebResult, WebState, paged};
use super::render::{fragment, page};
use crate::templates::audit::{AuditOrder, ProjectAuditPage, ProjectAuditRows};
use crate::templates::filter_bar::FilterValues;
use crate::templates::gantt::{GanttFilters, GanttPage};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/gantt", get(gantt::<S>))
        .route("/projects/{p}/audit", get(audit::<S>))
        .route("/projects/{p}/filter-values", get(filter_values::<S>))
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
    let filter = GanttFilterInput {
        sprint: filters.sprint,
        release: filters.release,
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

/// `GET /projects/{p}/filter-values` (`view` `list` or `board`; optional `field`, `op` `eq`,
/// `not` or `or`, `q`): the suggestions of the filter bar, the fields of the view, the
/// operators of a field or the values of a field and operator (FR-VIEW-047). A `view` that is
/// neither is 400 `INVALID_REQUEST` (P6); a field or operator the view does not take is the
/// business layer's refusal.
async fn filter_values<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let view = match query.get("view") {
        Some("list") => FilterView::List,
        Some("board") => FilterView::Board,
        _ => {
            return Err(web.invalid("The parameter `view` must be `list` or `board`.".to_owned()));
        }
    };
    let field = query.get("field").filter(|f| !f.is_empty());
    let op = query.get("op").filter(|o| !o.is_empty());
    let suggestions = web
        .run(web.services.views().filter_suggestions(
            &web.caller,
            &p,
            view,
            field,
            op,
            query.get("q"),
        ))
        .await?;
    let field = field.and_then(FilterField::from_name);
    let op = op.and_then(|op| {
        [FilterOp::Is, FilterOp::IsNot, FilterOp::IsOneOf]
            .into_iter()
            .find(|o| o.as_param() == op)
    });
    Ok(fragment(
        StatusCode::OK,
        &FilterValues {
            field,
            op: field.and(op),
            suggestions: &suggestions,
        },
    ))
}
