//! Fakes of every `planner-business-contracts` interface, for presentation-layer tests without
//! the business layer (layered-architecture.md LA16, LA24; testing.md › Layer tests).
//!
//! One `Fake<Unit>Service` per `I<Unit>Service`, and [`FakeServices`], the [`IServices`]
//! registry holding one of each. Every operation of a fake is a public [`FakeMethod`] field of
//! the same name, through which a test scripts the operation's results and reads the calls it
//! received:
//!
//! ```
//! use std::sync::Arc;
//!
//! use planner_business_contracts::caller::Caller;
//! use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
//! use planner_business_contracts::services::registry::IServices;
//! use planner_business_contracts::services::sprints::ISprintService;
//! use planner_domain::ids::UserId;
//! use planner_domain::values::SessionIdHash;
//! use planner_testkit::services::FakeServices;
//!
//! # tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
//! let services = Arc::new(FakeServices::new());
//! services.sprints().delete_sprint.push_err(BusinessError::new(
//!     ErrorKind::NotFound,
//!     Code::NotFound,
//!     "The Sprint does not exist.",
//! ));
//!
//! // The presentation layer under test holds `services` (an `Arc<impl IServices>`).
//! let caller = Caller::session(UserId::new(1).unwrap(), SessionIdHash::new([0; 32]));
//! let result = services.sprints().delete_sprint(&caller, "acme", 7).await;
//!
//! assert_eq!(result.unwrap_err().code(), Code::NotFound);
//! assert_eq!(
//!     services.sprints().delete_sprint.calls(),
//!     vec![(caller, "acme".to_owned(), 7)]
//! );
//! # });
//! ```
//!
//! What a call does: it records its inputs (owned: `&str` as `String`, `&T` as `T`,
//! `Option<&str>` as `Option<String>`) and the method name in the fake's ordered log, then
//! returns the first queued result of that method ([`FakeMethod::push`]), or else the method's
//! default ([`FakeMethod::set_default`]). A call with neither panics, naming the method: an
//! unscripted call is a defect of the test. The one exception is
//! [`IMaintenanceService::instance_guard_lost`], which without a scripted result completes only
//! when the test calls [`FakeMaintenanceService::lose_instance_guard`].
//!
//! Every fake is `Send + Sync` and every future it returns is `Send`; the futures complete
//! without awaiting anything (except `instance_guard_lost`, above).
//!
//! [`IServices`]: planner_business_contracts::services::registry::IServices
//! [`IMaintenanceService::instance_guard_lost`]: planner_business_contracts::services::maintenance::IMaintenanceService::instance_guard_lost

mod access;
mod audit;
mod authentication;
mod boards;
mod comments;
mod identity;
mod maintenance;
mod projects;
mod registry;
mod releases;
mod sprints;
mod tags;
mod views;
mod work_items;

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use planner_business_contracts::error::BusinessError;

pub use access::FakeAccessService;
pub use audit::FakeAuditService;
pub use authentication::FakeAuthenticationService;
pub use boards::FakeBoardService;
pub use comments::FakeCommentService;
pub use identity::FakeIdentityService;
pub use maintenance::FakeMaintenanceService;
pub use projects::FakeProjectService;
pub use registry::FakeServices;
pub use releases::FakeReleaseService;
pub use sprints::FakeSprintService;
pub use tags::FakeTagService;
pub use views::FakeViewService;
pub use work_items::FakeWorkItemService;

/// The result of an operation `T`.
type OpResult<T> = Result<T, BusinessError>;

/// A default result, built anew for each call that finds no queued result.
type DefaultFn<T> = Arc<dyn Fn() -> OpResult<T> + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panicking test may poison the lock; the fake stays usable for its assertions.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The ordered log of the method names called on one fake service, shared by its methods.
#[derive(Clone, Default)]
pub(crate) struct CallLog(Arc<Mutex<Vec<&'static str>>>);

impl CallLog {
    fn push(&self, method: &'static str) {
        lock(&self.0).push(method);
    }

    pub(crate) fn names(&self) -> Vec<&'static str> {
        lock(&self.0).clone()
    }
}

impl fmt::Debug for CallLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(lock(&self.0).iter()).finish()
    }
}

/// The scripted results and the recorded calls of one method.
struct MethodState<A, T> {
    queue: VecDeque<OpResult<T>>,
    default: Option<DefaultFn<T>>,
    calls: Vec<A>,
}

/// One operation of a fake service: its scripted results and its recorded calls.
///
/// `A` is the tuple of the call's inputs, owned (`()` for an operation without inputs other
/// than `&self`); `T` is the operation's success value.
pub struct FakeMethod<A, T> {
    service: &'static str,
    method: &'static str,
    log: CallLog,
    state: Mutex<MethodState<A, T>>,
}

impl<A, T> fmt::Debug for FakeMethod<A, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = lock(&self.state);
        f.debug_struct("FakeMethod")
            .field("service", &self.service)
            .field("method", &self.method)
            .field("queued", &state.queue.len())
            .field("has_default", &state.default.is_some())
            .field("calls", &state.calls.len())
            .field("log", &self.log)
            .finish()
    }
}

impl<A: Clone, T> FakeMethod<A, T> {
    pub(crate) fn new(service: &'static str, method: &'static str, log: &CallLog) -> Self {
        Self {
            service,
            method,
            log: log.clone(),
            state: Mutex::new(MethodState {
                queue: VecDeque::new(),
                default: None,
                calls: Vec::new(),
            }),
        }
    }

    /// The method's name, as the trait declares it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.method
    }

    /// Queues `result`: the next call that finds no earlier queued result returns it. Several
    /// queued results are returned by successive calls, in order.
    pub fn push(&self, result: Result<T, BusinessError>) {
        lock(&self.state).queue.push_back(result);
    }

    /// Queues the success value `value` ([`FakeMethod::push`]).
    pub fn push_ok(&self, value: T) {
        self.push(Ok(value));
    }

    /// Queues the error `error` ([`FakeMethod::push`]).
    pub fn push_err(&self, error: BusinessError) {
        self.push(Err(error));
    }

    /// Sets the result returned by every call that finds no queued result, replacing any
    /// earlier default.
    pub fn set_default(&self, result: Result<T, BusinessError>)
    where
        T: Clone + Send + Sync + 'static,
    {
        self.set_default_with(move || result.clone());
    }

    /// As [`FakeMethod::set_default`], with the result built by `make` for each call: for a
    /// success type that is not `Clone`, or a result that varies.
    pub fn set_default_with(
        &self,
        make: impl Fn() -> Result<T, BusinessError> + Send + Sync + 'static,
    ) {
        lock(&self.state).default = Some(Arc::new(make));
    }

    /// Removes the default: a call that finds no queued result panics again.
    pub fn clear_default(&self) {
        lock(&self.state).default = None;
    }

    /// The number of queued results not yet returned.
    #[must_use]
    pub fn queued(&self) -> usize {
        lock(&self.state).queue.len()
    }

    /// The inputs of every call received, in call order.
    #[must_use]
    pub fn calls(&self) -> Vec<A> {
        lock(&self.state).calls.clone()
    }

    /// The number of calls received.
    #[must_use]
    pub fn call_count(&self) -> usize {
        lock(&self.state).calls.len()
    }

    /// Records a call with `args` and returns its scripted result: the first queued one, else
    /// the default, else `None`.
    pub(crate) fn try_call(&self, args: A) -> Option<Result<T, BusinessError>> {
        self.log.push(self.method);
        let default = {
            let mut state = lock(&self.state);
            state.calls.push(args);
            if let Some(result) = state.queue.pop_front() {
                return Some(result);
            }
            state.default.clone()
        };
        // Built outside the lock: `make` may use the fake.
        default.map(|make| make())
    }

    /// As [`FakeMethod::try_call`], panicking when the call has no scripted result.
    pub(crate) fn call(&self, args: A) -> Result<T, BusinessError> {
        match self.try_call(args) {
            Some(result) => result,
            None => panic!(
                "{}::{} called with no scripted result: push one or set a default",
                self.service, self.method
            ),
        }
    }
}

/// Conversion of an operation input to the owned value a [`FakeMethod`] records.
pub(crate) trait Own<O> {
    fn own(self) -> O;
}

impl<T: Clone> Own<T> for &T {
    fn own(self) -> T {
        self.clone()
    }
}

impl Own<String> for &str {
    fn own(self) -> String {
        self.to_owned()
    }
}

impl Own<Option<String>> for Option<&str> {
    fn own(self) -> Option<String> {
        self.map(str::to_owned)
    }
}

impl Own<u16> for u16 {
    fn own(self) -> u16 {
        self
    }
}

impl Own<u32> for u32 {
    fn own(self) -> u32 {
        self
    }
}

impl Own<Option<u32>> for Option<u32> {
    fn own(self) -> Self {
        self
    }
}

impl Own<planner_business_contracts::dto::LinkRole> for planner_business_contracts::dto::LinkRole {
    fn own(self) -> Self {
        self
    }
}

impl<T: Clone> Own<Vec<T>> for &[T] {
    fn own(self) -> Vec<T> {
        self.to_vec()
    }
}

impl Own<planner_business_contracts::dto::FilterView>
    for planner_business_contracts::dto::FilterView
{
    fn own(self) -> Self {
        self
    }
}

impl Own<planner_business_contracts::dto::FilterMode>
    for planner_business_contracts::dto::FilterMode
{
    fn own(self) -> Self {
        self
    }
}

impl Own<planner_business_contracts::dto::PlanningTarget>
    for planner_business_contracts::dto::PlanningTarget
{
    fn own(self) -> Self {
        self
    }
}

impl Own<planner_business_contracts::dto::UserEmailPurpose>
    for planner_business_contracts::dto::UserEmailPurpose
{
    fn own(self) -> Self {
        self
    }
}

/// Declares a fake service: its struct with one public [`FakeMethod`] field per operation, its
/// constructor, its ordered log, and its implementation of the contract.
///
/// Each operation is written `fn name(arg: InputType => RecordedType, ...) -> SuccessType;`.
macro_rules! fake_service {
    (
        $(#[$meta:meta])*
        $name:ident: $contract:ident {
            $(
                fn $method:ident($($arg:ident: $arg_ty:ty => $own_ty:ty),* $(,)?) -> $out:ty;
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug)]
        pub struct $name {
            log: $crate::services::CallLog,
            $(
                #[doc = concat!(
                    "The scripted results and recorded calls of [`",
                    stringify!($contract), "::", stringify!($method), "`]."
                )]
                pub $method: $crate::services::FakeMethod<($($own_ty,)*), $out>,
            )*
        }

        impl $name {
            /// A fake with no scripted result and no recorded call.
            #[must_use]
            pub fn new() -> Self {
                let log = $crate::services::CallLog::default();
                Self {
                    $(
                        $method: $crate::services::FakeMethod::new(
                            stringify!($name),
                            stringify!($method),
                            &log,
                        ),
                    )*
                    log,
                }
            }

            /// The names of the methods called on this fake, in call order.
            #[must_use]
            pub fn calls(&self) -> Vec<&'static str> {
                self.log.names()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl $contract for $name {
            $(
                fn $method(
                    &self,
                    $($arg: $arg_ty),*
                ) -> impl Future<Output = Result<$out, BusinessError>> + Send {
                    std::future::ready(self.$method.call((
                        $(<$arg_ty as $crate::services::Own<$own_ty>>::own($arg),)*
                    )))
                }
            )*
        }
    };
}
pub(crate) use fake_service;

#[cfg(test)]
mod tests;
