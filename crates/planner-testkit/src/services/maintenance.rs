//! Fake of `IMaintenanceService`.

use std::convert::Infallible;

use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use tokio::sync::watch;

use super::{CallLog, FakeMethod};

/// The fake [`IMaintenanceService`] (module [`crate::services`]).
///
/// [`IMaintenanceService::instance_guard_lost`] differs from the other operations: with a
/// queued result or a default (an error, its only possible result) it completes at once with
/// it; without one it does not panic but stays pending until the test calls
/// [`FakeMaintenanceService::lose_instance_guard`], as the real guard is held until it is lost.
#[derive(Debug)]
pub struct FakeMaintenanceService {
    log: CallLog,
    /// The loss of the instance guard, once the test reports it.
    lost: watch::Sender<Option<BusinessError>>,
    /// The scripted results and recorded calls of [`IMaintenanceService::startup`].
    pub startup: FakeMethod<(), ()>,
    /// The scripted results and recorded calls of [`IMaintenanceService::instance_guard_lost`].
    pub instance_guard_lost: FakeMethod<(), Infallible>,
    /// The scripted results and recorded calls of [`IMaintenanceService::purge_sessions`].
    pub purge_sessions: FakeMethod<(), ()>,
    /// The scripted results and recorded calls of
    /// [`IMaintenanceService::purge_login_credentials`].
    pub purge_login_credentials: FakeMethod<(), ()>,
    /// The scripted results and recorded calls of [`IMaintenanceService::sweep_photos`].
    pub sweep_photos: FakeMethod<(), ()>,
    /// The scripted results and recorded calls of [`IMaintenanceService::readiness`].
    pub readiness: FakeMethod<(), bool>,
    /// The scripted results and recorded calls of [`IMaintenanceService::shutdown`].
    pub shutdown: FakeMethod<(), ()>,
}

impl FakeMaintenanceService {
    /// A fake with no scripted result, no recorded call, and the instance guard held.
    #[must_use]
    pub fn new() -> Self {
        const NAME: &str = "FakeMaintenanceService";
        let log = CallLog::default();
        Self {
            lost: watch::Sender::new(None),
            startup: FakeMethod::new(NAME, "startup", &log),
            instance_guard_lost: FakeMethod::new(NAME, "instance_guard_lost", &log),
            purge_sessions: FakeMethod::new(NAME, "purge_sessions", &log),
            purge_login_credentials: FakeMethod::new(NAME, "purge_login_credentials", &log),
            sweep_photos: FakeMethod::new(NAME, "sweep_photos", &log),
            readiness: FakeMethod::new(NAME, "readiness", &log),
            shutdown: FakeMethod::new(NAME, "shutdown", &log),
            log,
        }
    }

    /// The names of the methods called on this fake, in call order.
    #[must_use]
    pub fn calls(&self) -> Vec<&'static str> {
        self.log.names()
    }

    /// Reports the instance guard lost: every pending and later unscripted
    /// `instance_guard_lost` completes with `error`.
    pub fn lose_instance_guard(&self, error: BusinessError) {
        self.lost.send_replace(Some(error));
    }
}

impl Default for FakeMaintenanceService {
    fn default() -> Self {
        Self::new()
    }
}

impl IMaintenanceService for FakeMaintenanceService {
    fn startup(&self) -> impl Future<Output = Result<(), BusinessError>> + Send {
        std::future::ready(self.startup.call(()))
    }

    fn instance_guard_lost(
        &self,
    ) -> impl Future<Output = Result<Infallible, BusinessError>> + Send {
        let scripted = self.instance_guard_lost.try_call(());
        let mut lost = self.lost.subscribe();
        async move {
            if let Some(result) = scripted {
                return result;
            }
            // `Err` only when the fake is dropped: the guard is then never reported lost.
            let error = match lost.wait_for(Option::is_some).await {
                Ok(value) => value.clone(),
                Err(_) => None,
            };
            match error {
                Some(error) => Err(error),
                None => std::future::pending().await,
            }
        }
    }

    fn purge_sessions(&self) -> impl Future<Output = Result<(), BusinessError>> + Send {
        std::future::ready(self.purge_sessions.call(()))
    }

    fn purge_login_credentials(&self) -> impl Future<Output = Result<(), BusinessError>> + Send {
        std::future::ready(self.purge_login_credentials.call(()))
    }

    fn sweep_photos(&self) -> impl Future<Output = Result<(), BusinessError>> + Send {
        std::future::ready(self.sweep_photos.call(()))
    }

    fn readiness(&self) -> impl Future<Output = Result<bool, BusinessError>> + Send {
        std::future::ready(self.readiness.call(()))
    }

    /// Records the call; it returns nothing, so it needs no scripted result.
    fn shutdown(&self) -> impl Future<Output = ()> + Send {
        let _ = self.shutdown.try_call(());
        std::future::ready(())
    }
}
