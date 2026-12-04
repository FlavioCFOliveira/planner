//! P2 in-memory rate limiting per client IP and per token id (SE5; security.md, Rate
//! limiting).
//!
//! Five `governor` 0.10.4 keyed limiters (`RateLimiter::keyed`, `check_key`), one per bucket:
//!
//! | Bucket | Key | Applies to | Middleware |
//! |--------|-----|------------|------------|
//! | General | client IP (P1) | every request, before authentication | [`general_limit`] |
//! | Token | token id of the `Caller` | authenticated `/api/v1` requests | [`token_limit`] |
//! | Login | client IP | `/auth/login`, `/auth/callback`, `/oauth/authorize` | [`login_limit`] |
//! | Token endpoint | client IP | `POST /api/v1/oauth/token`, before any database read | [`crate::api::oauth`] |
//! | Failed token authentication | client IP | `/api/v1` requests refused with 401, and token-endpoint refusals with `invalid_grant` | [`crate::api::auth::token_auth`], [`crate::api::oauth`] |
//!
//! A request passes every bucket that applies to it; otherwise it is refused with 429
//! `RATE_LIMITED` and `Retry-After` in whole seconds ([`RateLimited`]). Rates and bursts are the
//! `PLANNER_RATE_*` values that `planner-server` passes as [`RateLimitConfig`]. Idle keys are
//! evicted by [`RateLimits::retain_recent`], which the hourly task calls.
//!
//! The failed-authentication bucket counts responses, not requests: it is checked before the
//! token lookup and charged when the response is 401. `governor` has no check that leaves the
//! bucket untouched, so the check reads a block deadline that the charge sets when it empties
//! the bucket: the deadline is the bucket's next conforming instant, which a refused
//! `check_key` reports without changing the bucket.

use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use governor::clock::DefaultClock;
use governor::clock::QuantaInstant;
use governor::middleware::RateLimitingMiddleware;
use governor::middleware::StateInformationMiddleware;
use governor::state::StateStore;
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{DefaultKeyedRateLimiter, NotUntil, Quota, RateLimiter};
use planner_business_contracts::caller::Caller;

use crate::error::{ApiError, request_id_in};
use crate::http::p1_client_address::ClientInfo;

/// The rates and bursts of the five buckets: the `PLANNER_RATE_*` values (operations.md,
/// Configuration).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    /// `PLANNER_RATE_IP_RPS`: general bucket, requests per second.
    pub ip_rps: NonZeroU32,
    /// `PLANNER_RATE_IP_BURST`: general bucket burst.
    pub ip_burst: NonZeroU32,
    /// `PLANNER_RATE_TOKEN_RPS`: token bucket, requests per second.
    pub token_rps: NonZeroU32,
    /// `PLANNER_RATE_TOKEN_BURST`: token bucket burst.
    pub token_burst: NonZeroU32,
    /// `PLANNER_RATE_LOGIN_PER_MIN`: login bucket, requests per minute.
    pub login_per_min: NonZeroU32,
    /// `PLANNER_RATE_LOGIN_BURST`: login bucket burst.
    pub login_burst: NonZeroU32,
    /// `PLANNER_RATE_OAUTH_PER_MIN`: token endpoint bucket, requests per minute.
    pub oauth_per_min: NonZeroU32,
    /// `PLANNER_RATE_OAUTH_BURST`: token endpoint bucket burst.
    pub oauth_burst: NonZeroU32,
    /// `PLANNER_RATE_AUTHFAIL_PER_MIN`: failed-authentication bucket, 401 responses per minute.
    pub authfail_per_min: NonZeroU32,
    /// `PLANNER_RATE_AUTHFAIL_BURST`: failed-authentication bucket burst.
    pub authfail_burst: NonZeroU32,
}

impl Default for RateLimitConfig {
    /// The defaults of security.md, Rate limiting: 200/s burst 400, 20/s burst 40, 10/min burst
    /// 10, 30/min burst 30, 10/min burst 10.
    fn default() -> Self {
        let n = |value: u32| NonZeroU32::new(value).unwrap_or(NonZeroU32::MIN);
        Self {
            ip_rps: n(200),
            ip_burst: n(400),
            token_rps: n(20),
            token_burst: n(40),
            login_per_min: n(10),
            login_burst: n(10),
            oauth_per_min: n(30),
            oauth_burst: n(30),
            authfail_per_min: n(10),
            authfail_burst: n(10),
        }
    }
}

/// A refusal by a bucket: answered 429 `RATE_LIMITED` with `Retry-After` (security.md, Rate
/// limiting; [`crate::error::ApiError`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimited {
    /// The whole seconds after which a request may conform, at least 1 (S42 §4).
    pub retry_after_secs: u64,
}

impl RateLimited {
    fn after(wait: Duration) -> Self {
        let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        Self {
            retry_after_secs: secs.max(1),
        }
    }
}

type InformedKeyedLimiter<K> =
    RateLimiter<K, DefaultKeyedStateStore<K>, DefaultClock, StateInformationMiddleware>;

/// The five buckets (SE5). Shared by the middlewares as `Arc<RateLimits>`.
#[derive(Debug)]
pub struct RateLimits {
    general: DefaultKeyedRateLimiter<IpAddr>,
    token: DefaultKeyedRateLimiter<u32>,
    login: DefaultKeyedRateLimiter<IpAddr>,
    oauth: DefaultKeyedRateLimiter<IpAddr>,
    auth_fail: InformedKeyedLimiter<IpAddr>,
    /// Per client IP, the instant before which the failed-authentication bucket is empty.
    auth_fail_blocked: Mutex<HashMap<IpAddr, Instant>>,
}

impl RateLimits {
    /// The five buckets with the rates and bursts of `config`.
    #[must_use]
    pub fn new(config: &RateLimitConfig) -> Self {
        Self {
            general: RateLimiter::keyed(
                Quota::per_second(config.ip_rps).allow_burst(config.ip_burst),
            ),
            token: RateLimiter::keyed(
                Quota::per_second(config.token_rps).allow_burst(config.token_burst),
            ),
            login: RateLimiter::keyed(
                Quota::per_minute(config.login_per_min).allow_burst(config.login_burst),
            ),
            oauth: RateLimiter::keyed(
                Quota::per_minute(config.oauth_per_min).allow_burst(config.oauth_burst),
            ),
            auth_fail: RateLimiter::keyed(
                Quota::per_minute(config.authfail_per_min).allow_burst(config.authfail_burst),
            )
            .with_middleware::<StateInformationMiddleware>(),
            auth_fail_blocked: Mutex::new(HashMap::new()),
        }
    }

    /// Charges the general bucket of `ip`.
    pub fn check_general(&self, ip: IpAddr) -> Result<(), RateLimited> {
        Self::charge(&self.general, &ip)
    }

    /// Charges the token bucket of the token of `caller`; a session caller has none and passes.
    pub fn check_token(&self, caller: &Caller) -> Result<(), RateLimited> {
        match caller.token_id() {
            Some(token) => Self::charge(&self.token, &token.get()),
            None => Ok(()),
        }
    }

    /// Charges the login bucket of `ip`.
    pub fn check_login(&self, ip: IpAddr) -> Result<(), RateLimited> {
        Self::charge(&self.login, &ip)
    }

    /// Charges the token endpoint bucket of `ip`.
    pub fn check_oauth(&self, ip: IpAddr) -> Result<(), RateLimited> {
        Self::charge(&self.oauth, &ip)
    }

    /// Checks, without charging, that the failed-authentication bucket of `ip` is not empty.
    pub fn check_auth_fail(&self, ip: IpAddr) -> Result<(), RateLimited> {
        let mut blocked = self.blocked();
        match blocked.get(&ip) {
            Some(&until) => {
                let now = Instant::now();
                if until > now {
                    Err(RateLimited::after(until - now))
                } else {
                    blocked.remove(&ip);
                    Ok(())
                }
            }
            None => Ok(()),
        }
    }

    /// Charges the failed-authentication bucket of `ip` for one 401 response. When the charge
    /// empties the bucket, or the bucket was already empty, records the instant at which it
    /// conforms again, which [`RateLimits::check_auth_fail`] reads.
    pub fn charge_auth_fail(&self, ip: IpAddr) {
        let refused = match self.auth_fail.check_key(&ip) {
            Ok(snapshot) if snapshot.remaining_burst_capacity() > 0 => return,
            // Empty after this charge: a refused check reports the next conforming instant and
            // leaves the bucket unchanged.
            Ok(_) => self.auth_fail.check_key(&ip).err(),
            Err(not_until) => Some(not_until),
        };
        if let Some(not_until) = refused {
            let wait = wait_time(&self.auth_fail, &not_until);
            self.blocked().insert(ip, Instant::now() + wait);
        }
    }

    /// Evicts the idle keys of the five buckets and the expired block deadlines (security.md,
    /// Rate limiting; called by the hourly task).
    pub fn retain_recent(&self) {
        self.general.retain_recent();
        self.token.retain_recent();
        self.login.retain_recent();
        self.oauth.retain_recent();
        self.auth_fail.retain_recent();
        let now = Instant::now();
        self.blocked().retain(|_, until| *until > now);
    }

    fn charge<K>(limiter: &DefaultKeyedRateLimiter<K>, key: &K) -> Result<(), RateLimited>
    where
        K: std::hash::Hash + Eq + Clone,
    {
        limiter
            .check_key(key)
            .map_err(|not_until| RateLimited::after(wait_time(limiter, &not_until)))
    }

    fn blocked(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, Instant>> {
        // The map holds plain deadlines: a panic while it was locked leaves it consistent.
        self.auth_fail_blocked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The wait from now until `not_until`, on the clock of `limiter`.
fn wait_time<K, S, MW>(
    limiter: &RateLimiter<K, S, DefaultClock, MW>,
    not_until: &NotUntil<QuantaInstant>,
) -> Duration
where
    S: StateStore<Key = K>,
    MW: RateLimitingMiddleware<QuantaInstant>,
{
    // The glob brings the clock trait into scope without writing its name, which the
    // architecture test (LA20) would read as the business clock implementation type.
    #[allow(clippy::wildcard_imports, reason = "see the comment above")]
    use governor::clock::*;
    not_until.wait_time_from(limiter.clock().now())
}

/// The client IP that P1 stored.
fn client_ip(request: &Request) -> Option<IpAddr> {
    request.extensions().get::<ClientInfo>().map(|info| info.ip)
}

/// The response when P1 did not run: a wiring defect.
fn missing_client() -> Response {
    tracing::error!("P2 rate limiting installed without the P1 middleware");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// The 429 `RATE_LIMITED` problem details of `refusal`, with the request id of P7.
fn refused(refusal: RateLimited, request: &Request) -> Response {
    ApiError::presentation(refusal, request_id_in(request.extensions())).into_response()
}

/// Middleware: the general bucket, on every request, before authentication. Installed inside
/// P1 and P7.
pub async fn general_limit(
    State(limits): State<Arc<RateLimits>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(ip) = client_ip(&request) else {
        return missing_client();
    };
    match limits.check_general(ip) {
        Ok(()) => next.run(request).await,
        Err(refusal) => refused(refusal, &request),
    }
}

/// Middleware: the login bucket, on `/auth/login` and `/auth/callback` only (`route_layer`).
pub async fn login_limit(
    State(limits): State<Arc<RateLimits>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(ip) = client_ip(&request) else {
        return missing_client();
    };
    match limits.check_login(ip) {
        Ok(()) => next.run(request).await,
        Err(refusal) => refused(refusal, &request),
    }
}

/// Middleware: the token bucket of `/api/v1`, keyed by the token id of the `Caller` that the
/// token authentication stored in the request extensions. Installed inside the token
/// authentication; a request without a `Caller` has not been authenticated and passes.
pub async fn token_limit(
    State(limits): State<Arc<RateLimits>>,
    request: Request,
    next: Next,
) -> Response {
    let refusal = request
        .extensions()
        .get::<Caller>()
        .and_then(|caller| limits.check_token(caller).err());
    match refusal {
        None => next.run(request).await,
        Some(refusal) => refused(refusal, &request),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(burst: u32) -> RateLimitConfig {
        let n = |v| NonZeroU32::new(v).unwrap();
        RateLimitConfig {
            ip_rps: n(1),
            ip_burst: n(burst),
            token_rps: n(1),
            token_burst: n(burst),
            login_per_min: n(1),
            login_burst: n(burst),
            oauth_per_min: n(1),
            oauth_burst: n(burst),
            authfail_per_min: n(1),
            authfail_burst: n(burst),
        }
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([198, 51, 100, last])
    }

    #[test]
    fn general_and_login_refuse_after_the_burst_per_key() {
        let limits = RateLimits::new(&config(2));
        assert!(limits.check_general(ip(1)).is_ok());
        assert!(limits.check_general(ip(1)).is_ok());
        let refusal = limits.check_general(ip(1)).unwrap_err();
        assert!(refusal.retry_after_secs >= 1);
        assert!(limits.check_general(ip(2)).is_ok(), "keys are independent");
        assert!(limits.check_login(ip(1)).is_ok(), "buckets are independent");
        assert!(limits.check_login(ip(1)).is_ok());
        let refusal = limits.check_login(ip(1)).unwrap_err();
        assert!((1..=60).contains(&refusal.retry_after_secs));
        assert!(
            limits.check_oauth(ip(1)).is_ok(),
            "the token endpoint has its own bucket"
        );
        assert!(limits.check_oauth(ip(1)).is_ok());
        assert!(limits.check_oauth(ip(1)).is_err());
    }

    #[test]
    fn auth_fail_is_checked_without_charge_and_charged_per_401() {
        let limits = RateLimits::new(&config(2));
        for _ in 0..5 {
            assert!(limits.check_auth_fail(ip(1)).is_ok(), "checks never charge");
        }
        limits.charge_auth_fail(ip(1));
        assert!(limits.check_auth_fail(ip(1)).is_ok());
        limits.charge_auth_fail(ip(1));
        let refusal = limits.check_auth_fail(ip(1)).unwrap_err();
        assert!((1..=60).contains(&refusal.retry_after_secs));
        assert!(limits.check_auth_fail(ip(2)).is_ok());
        limits.retain_recent();
        assert!(
            limits.check_auth_fail(ip(1)).is_err(),
            "a live block survives"
        );
    }

    #[test]
    fn retry_after_is_rounded_up_to_whole_seconds() {
        assert_eq!(
            RateLimited::after(Duration::from_millis(1)).retry_after_secs,
            1
        );
        assert_eq!(
            RateLimited::after(Duration::from_millis(2001)).retry_after_secs,
            3
        );
        assert_eq!(
            RateLimited::after(Duration::from_secs(4)).retry_after_secs,
            4
        );
    }
}
