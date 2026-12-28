//! `IMaintenanceService`: contract of the maintenance business unit (layered-architecture.md#business-units).
//!
//! Startup sequence, recovery, periodic tasks (architecture.md, Startup sequence; Periodic
//! tasks). `planner-server` calls the startup and schedules the periodic parts; the operations
//! have no caller, since no request drives them (LA20).

use std::convert::Infallible;

use crate::error::BusinessError;

/// The maintenance unit (layered-architecture.md, Business units).
pub trait IMaintenanceService: Send + Sync {
    /// Runs the startup sequence steps 2–7: acquires the instance guard, migrates the central
    /// database, recovers projects left in `provisioning` or `deleting`, migrates every
    /// project database, checks the versions and runs the periodic parts once (architecture.md,
    /// Startup sequence; D16, D22, D23, D26). An error ends the process.
    fn startup(&self) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Completes only when the instance guard is lost, with the error that reports it; the
    /// server then stops (architecture.md A10).
    fn instance_guard_lost(&self)
    -> impl Future<Output = Result<Infallible, BusinessError>> + Send;

    /// The session purge: deletes the sessions past the idle or the absolute timeout
    /// (architecture.md, Periodic tasks; security.md SE2).
    fn purge_sessions(&self) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The login code and refresh credential purge: deletes the login codes whose `expiresdt`
    /// has passed and the replaced refresh credentials issued 30 days ago or more
    /// (architecture.md, Periodic tasks; FR-AUTH-052, FR-AUTH-070).
    fn purge_login_credentials(&self) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The photo sweep: deletes the unreferenced photo files older than
    /// `PLANNER_PHOTO_DELETE_DELAY` (architecture.md, Periodic tasks; User photo storage).
    fn sweep_photos(&self) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The readiness check of `/ready` (P9): `true` when the startup completed and
    /// `IDataSource::ping` succeeds; `false` before the startup completes; an error when the
    /// ping fails (layered-architecture.md P9; operations.md, Observability).
    fn readiness(&self) -> impl Future<Output = Result<bool, BusinessError>> + Send;

    /// The end of the service, once no request is served: closes the data source, waiting for
    /// the operations in progress (`IDataSource::close`). No operation works after it.
    fn shutdown(&self) -> impl Future<Output = ()> + Send;
}
