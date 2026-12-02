//! `planner-server`: the planner server binary (presentation layer).
//!
//! Configuration is read from `PLANNER_*` environment variables (operations.md, O5); the only
//! command-line flags are `--help` and `--version`.
//!
//! The run follows architecture.md, Startup sequence: step 1 loads the configuration; the
//! container wires the layers (LA20); the Maintenance unit runs steps 2–7; step 8 binds the
//! listener and logs `ready`. Then the server serves requests and runs the hourly periodic
//! task until SIGTERM or SIGINT (graceful shutdown, exit 0) or until the instance guard is lost
//! (A10: it stops accepting requests at once and exits non-zero). Logs are JSON lines on
//! stdout, filtered by `PLANNER_LOG` (O2). A failed step ends the process with a non-zero exit
//! code and one `startup failed` line naming the step.

mod config;
mod container;
mod listener;
mod scheduler;

use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use planner_business_contracts::services::maintenance::IMaintenanceService;
// Dependency edges of the crate graph (layered-architecture.md LA9) named only by `container`.
use planner_api_types as _;
use planner_data as _;
use tracing_subscriber::EnvFilter;

use crate::config::{Config, DEFAULT_LOG, LOG_VARIABLE};
use crate::container::Container;

/// planner server: WEB API (`/api/v1`) and WEBSITE. Configured through `PLANNER_*` environment
/// variables.
#[derive(Debug, Parser)]
#[command(name = "planner-server", version, about)]
struct Args {}

fn main() -> ExitCode {
    let _args = Args::parse();
    let filter_error = init_logging();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return failed("runtime", &error.to_string()),
    };
    if let Some(error) = filter_error {
        return failed("configuration", &error);
    }
    runtime.block_on(run())
}

/// Installs the JSON subscriber on stdout with the `PLANNER_LOG` filter (O2). An invalid
/// filter installs `info` and is returned, so that the refusal is itself a JSON line.
fn init_logging() -> Option<String> {
    let text = std::env::var(LOG_VARIABLE)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_LOG.to_owned());
    let (filter, error) = match EnvFilter::try_new(&text) {
        Ok(filter) => (filter, None),
        Err(error) => (
            EnvFilter::new(DEFAULT_LOG),
            Some(format!("{LOG_VARIABLE}: not a tracing filter: {error}")),
        ),
    };
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(std::io::stdout)
        .init();
    error
}

/// Logs the `startup failed` line of `step` and returns the failure exit code.
fn failed(step: &'static str, cause: &str) -> ExitCode {
    tracing::error!(step, cause, "startup failed");
    ExitCode::FAILURE
}

/// The startup sequence, then the service until shutdown or instance guard loss.
async fn run() -> ExitCode {
    // Step 1.
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(
                step = "configuration",
                variable = error.variable,
                cause = error.reason,
                "startup failed"
            );
            return ExitCode::FAILURE;
        }
    };
    let container = match Container::build(&config).await {
        Ok(container) => container,
        Err(error) => {
            tracing::error!(
                step = "container",
                component = error.component,
                cause = error.cause,
                "startup failed"
            );
            return ExitCode::FAILURE;
        }
    };
    let maintenance = container.maintenance();
    // Steps 2–7.
    if let Err(error) = maintenance.startup().await {
        tracing::error!(
            step = "startup",
            code = error.code().as_str(),
            cause = error.detail(),
            "startup failed"
        );
        return ExitCode::FAILURE;
    }
    // Step 8.
    let listener = match listener::bind(config.listen_addr).await {
        Ok(listener) => listener,
        Err(error) => return failed("listener", &error.to_string()),
    };
    let router =
        planner_web::router::router(Arc::clone(&container.services), container.web_config());
    tracing::info!(listen_addr = %config.listen_addr, "ready");

    let code = tokio::select! {
        served = listener::serve(listener, router, listener::shutdown_signal()) => match served {
            Ok(()) => {
                tracing::info!("server stopped");
                ExitCode::SUCCESS
            }
            Err(error) => {
                tracing::error!(%error, "the listener failed");
                ExitCode::FAILURE
            }
        },
        lost = maintenance.instance_guard_lost() => {
            // The listener future is dropped: no further request is accepted (A10).
            let cause = lost.map_or_else(|e| e.detail().to_owned(), |never| match never {});
            tracing::error!(cause, "server stopped: the instance guard is lost");
            ExitCode::FAILURE
        },
        never = scheduler::run(maintenance, &container.limits) => match never {},
    };
    container.close().await;
    code
}
