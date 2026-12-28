//! WEBSITE pages of the Gantt chart and the project audit log, and the searches of the filter bar
//! and of the lists of tags (FR-VIEW-003…018, FR-AUD-010, FR-AUD-012; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/gantt` | GET (`sprint`, `release`) | page: `GanttView` |
//! | `/projects/{p}/audit` | GET (`page`, `order`) | page (paged) |
//! | `/projects/{p}/filter-values` | GET (`view`, `field`, `op`, `q`) | fragment: the filter bar's suggestions |
//! | `/projects/{p}/tag-search` | GET (`q`) | fragment: the tags that a list of tags shows |
//!
//! The Gantt template only scales the day offsets of the business view model to pixels; the
//! audit description is built by the template from the structured entry (LA30). Both audit pages
//! page as every list (web-api.md List pages); `order` is passed to the business layer as sent.

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use planner_business_contracts::dto::{FilterField, FilterOp, FilterView, GanttFilterInput};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use planner_domain::ids::{ReleaseId, SprintId};

use super::extract::{Web, WebPath, WebQuery, WebResult, WebState};
use super::render::{fragment, page};
use crate::templates::audit::ProjectAuditPage;
use crate::templates::filter_bar::FilterValues;
use crate::templates::gantt::{GanttFilters, GanttPage};
use crate::templates::tags::TagMatches;

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/gantt", get(gantt::<S>))
        .route("/projects/{p}/audit", get(audit::<S>))
        .route("/projects/{p}/filter-values", get(filter_values::<S>))
        .route("/projects/{p}/tag-search", get(tag_search::<S>))
}

/// `GET /projects/{p}/gantt` (`sprint`, `release`): the Gantt chart page.
async fn gantt<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["sprint", "release"], &[])?;
    let filter = GanttFilterInput {
        sprint: query.text("sprint"),
        release: query.text("release"),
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
            filters: GanttFilters {
                sprint: view.sprint.map(SprintId::get),
                release: view.release.map(ReleaseId::get),
            },
        },
    ))
}

/// `GET /projects/{p}/audit` (`page`, `order`): a page of the project audit log.
async fn audit<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let entries = web
        .run(
            web.services
                .audit()
                .project_audit(&web.caller, &p, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond(&format!("/projects/{p}/audit"), "", entries.total) {
        return Ok(last);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ProjectAuditPage {
            caller: &web.ctx,
            project: Some(&project),
            page: &entries,
            at: request.at,
        },
    ))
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
    web.accept(&query, &["view", "field", "op", "q"], &[])?;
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

/// `GET /projects/{p}/tag-search` (`q`, as typed): the tags whose written form contains `q`, for the
/// lists of tags of the drawer, the Work Item page and the bulk edit (FR-KBN-076, FR-VIEW-073,
/// FR-VIEW-095). The business layer compares.
async fn tag_search<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["q"], &[])?;
    let found = web
        .run(
            web.services
                .views()
                .search_tags(&web.caller, &p, query.get("q")),
        )
        .await?;
    Ok(fragment(StatusCode::OK, &TagMatches { tags: &found.tags }))
}
