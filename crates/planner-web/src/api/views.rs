//! `/projects/{p}/gantt` and `/projects/{p}/audit`: token clients read the Gantt data and the
//! project audit log (FR-VIEW-003…010, FR-AUD-010, FR-AUD-012).
//!
//! The Gantt positions, axis and markers are computed by the Views unit and returned as they
//! are; the audit entries carry their structured fields only (LA30).

use std::sync::Arc;

use axum::routing::get;
use axum::{Json, Router};
use planner_api_types::dto::{AuditListResponse, FilterQuery, GanttResponse};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::FilterInput;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::convert;
use super::extract::{Api, ApiPath, ApiQuery, ApiResult};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/projects/{p}/gantt", get(gantt::<S>))
        .route("/projects/{p}/audit", get(project_audit::<S>))
}

/// `GET /projects/{p}/gantt` (`sprint`, `release`): the Gantt view model, not paged
/// (FR-VIEW-003…010; web-api.md Pagination, Scope).
async fn gantt<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<FilterQuery>,
) -> ApiResult<Json<GanttResponse>> {
    let filter = FilterInput {
        sprint: query.sprint,
        release: query.release,
        assignee: None,
    };
    let view = api
        .services
        .views()
        .gantt(&api.caller, &project, &filter)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::gantt(&view)))
}

/// `GET /projects/{p}/audit` (`after`, `limit`, `order`) (FR-AUD-010, FR-AUD-012).
async fn project_audit<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<AuditListResponse>> {
    let page = api.page_input::<u32>(query)?;
    let entries = api
        .services
        .audit()
        .project_audit(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(entries, convert::audit_entry)))
}
