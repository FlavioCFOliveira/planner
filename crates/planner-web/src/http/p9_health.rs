//! P9 `/health` and `/ready` responses (O3; operations.md, Observability).
//!
//! * `/health`: 200 while the process runs.
//! * `/ready`: 200 when the Maintenance unit reports that the startup sequence completed and
//!   `IDataSource::ping` succeeds; 503 otherwise, including when the check itself fails.
//!
//! Neither needs a session or a token, and neither has a body.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::registry::IServices;

/// `GET /health`: 200.
#[allow(
    clippy::unused_async,
    reason = "an axum handler is an async fn; the response needs no await"
)]
pub async fn health() -> StatusCode {
    StatusCode::OK
}

/// `GET /ready`: 200 when ready, 503 otherwise.
pub async fn ready<S: IServices>(State(services): State<Arc<S>>) -> StatusCode {
    match services.maintenance().readiness().await {
        Ok(true) => StatusCode::OK,
        Ok(false) => StatusCode::SERVICE_UNAVAILABLE,
        Err(error) => {
            tracing::warn!(code = error.code().as_str(), "readiness check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}
