//! Scheduler of the periodic tasks (architecture.md, Periodic tasks; security.md SE5).
//!
//! Every hour: the Maintenance unit's session purge, login code and refresh credential purge
//! and photo sweep, then `retain_recent` on the P2 buckets. The first run is startup step 7,
//! done by `IMaintenanceService::startup`, so the first tick of this scheduler is one period
//! after it starts. A failed part is logged and the next run retries it: every part is
//! idempotent.

use std::convert::Infallible;
use std::time::Duration;

use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_web::http::p2_rate_limit::RateLimits;
use tokio::time::{Instant, MissedTickBehavior};

/// The interval of the periodic task, 1 h (operations.md, Configuration: fixed values).
pub const PERIOD: Duration = Duration::from_secs(3600);

/// Runs the periodic task every [`PERIOD`], forever.
pub async fn run<M: IMaintenanceService>(maintenance: &M, limits: &RateLimits) -> Infallible {
    let mut interval = tokio::time::interval_at(Instant::now() + PERIOD, PERIOD);
    // A run delayed past its tick does not cause a burst of catch-up runs.
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        run_once(maintenance, limits).await;
    }
}

/// One run of the periodic task.
async fn run_once<M: IMaintenanceService>(maintenance: &M, limits: &RateLimits) {
    if let Err(error) = maintenance.purge_sessions().await {
        tracing::error!(
            part = "session_purge",
            code = error.code().as_str(),
            detail = error.detail(),
            "periodic task part failed"
        );
    }
    if let Err(error) = maintenance.purge_login_credentials().await {
        tracing::error!(
            part = "login_credential_purge",
            code = error.code().as_str(),
            detail = error.detail(),
            "periodic task part failed"
        );
    }
    if let Err(error) = maintenance.sweep_photos().await {
        tracing::error!(
            part = "photo_sweep",
            code = error.code().as_str(),
            detail = error.detail(),
            "periodic task part failed"
        );
    }
    limits.retain_recent();
}
