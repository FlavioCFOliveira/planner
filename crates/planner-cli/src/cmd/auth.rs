//! `auth`: login, setup-token, logout, status (cli.md, Login; FR-AUTH-030…071, UC-AUTH-001,
//! UC-AUTH-002, UC-AUTH-004).
//!
//! `auth login` runs the OAuth 2.0 authorization code flow with PKCE (C11): one invocation
//! waits at the same time for the browser hand-back on a loopback listener and for a pasted
//! `<code>#<state>` line on stdin; a separate invocation can complete the pending login with
//! `--code`. Credential writes happen under the lock of `config.lock` (C12).

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use clap::{Args, Subcommand};
use planner_api_types::limits::LOGIN_MINUTES;
use serde_json::{Value, json};

use super::{Context, Credential, Refresh, is_token_expired, problem_code, refresh_locked};
use crate::client::{ApiClient, ApiRequest, ApiResponse, Bearer, TokenReply};
use crate::config::{ConfigStore, DeviceId, NewLoginTokens, PendingLogin, Secret, login_live};
use crate::exit::Exit;
use crate::login::{self, AuthorizeParams, CLIENT_ID, Callback, Event, Outcome, TokenKind};
use crate::output::{self, CliError, CredentialKind, ErrorCode};
use crate::schema::{Meta, Sends};
use crate::utc;

/// `planner auth <verb>`.
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Log the CLI in through the browser and store its user-wide token; waits up to {login-minutes} min.
    ///
    /// First writes one JSON line to stderr:
    /// `{"event":"login_url","url":URL,"browser_opened":BOOL}`. Open URL in a browser on any
    /// device, sign in and authorise. If the browser runs on this device, the login then
    /// completes by itself. Otherwise the page shows one value `CODE#STATE`: write it as one
    /// line on this command's stdin (no prompt is shown; empty lines are ignored), or, if this
    /// command cannot stay running, run `planner auth login --code 'CODE#STATE'` in another
    /// invocation within {login-minutes} minutes; the first invocation then ends with success too. On
    /// success prints `{"logged_in":true,...}` on stdout. Never started automatically by other
    /// commands.
    #[command(after_help = private_ca!())]
    Login(LoginArgs),
    /// Create a setup token for automation (CI): shown once, never stored; waits up to {login-minutes} min.
    ///
    /// Same browser login as `auth login` (the stderr `login_url` line, the stdin paste of
    /// `CODE#STATE`), under a new DEVICE-ID generated for this token alone; there is no
    /// `--code`. Prints `{"kind":"setup-token","token","device_id","expires"}` once: give the
    /// automation `PLANNER_TOKEN=<token>` and `PLANNER_DEVICE_ID=<device_id>`. Nothing is
    /// written to this device.
    SetupToken,
    /// Revoke and remove the stored login token; prints {"revoked": true|false}, exit 0.
    ///
    /// The stored credentials are removed even when the server cannot be reached or refuses;
    /// `revoked` says whether the server revoked the token. It acts only on the login token
    /// stored on this device: with `PLANNER_TOKEN` set, it still revokes and removes that stored
    /// login token, and the setup token in `PLANNER_TOKEN` is neither revoked nor affected
    /// (FR-AUTH-042).
    Logout,
    /// Who am I: server, DEVICE-ID, user and token expiries; exit 0 when not logged in, except
    /// `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` (exit 8).
    ///
    /// Without a usable token prints `{"logged_in": false, ...}`, exit 0; when a token exists
    /// but cannot be used, `reason` gives the code and `run` the command to run. A
    /// `PLANNER_TOKEN` that is not a well-formed setup token (`plnr_st_` followed by 43
    /// characters) is reported without sending anything: `reason` `TOKEN_INVALID` and `fix`
    /// saying how to correct `PLANNER_TOKEN`. A well-formed setup token the server refuses is
    /// reported with the server's code as `reason` (for example `TOKEN_INVALID` for a token it
    /// does not know, `TOKEN_REVOKED`, `TOKEN_EXPIRED`) and no `fix`: run `planner auth
    /// setup-token` for a new one. A setup token whose `PLANNER_DEVICE_ID` is malformed
    /// (`reason` `DEVICE_ID_INVALID`, nothing sent) or is not the token's (`reason`
    /// `DEVICE_MISMATCH`) is reported the same way, with `device_id` the value given and `fix`
    /// saying how to correct `PLANNER_DEVICE_ID` (FR-AUTH-064). The one exception to exit 0
    /// for a credential that cannot be used: `PLANNER_TOKEN` set while `PLANNER_DEVICE_ID` is
    /// not set fails with `DEVICE_ID_MISSING`, exit 8, whose detail says how to set it.
    Status,
}

/// `auth login`.
#[derive(Debug, Args)]
pub struct LoginArgs {
    /// Complete this device's pending login with the CODE#STATE value of the code page.
    #[arg(long, value_name = "CODE#STATE")]
    code: Option<String>,
}

/// The output and codes of each verb (`planner schema`). The `auth` commands declare their
/// complete code lists, the traits `every command` and `config` aside (cli.md, Command codes):
/// their credential handling differs from the other commands'. `login` and `setup-token`: the
/// code exchange refusals, the login steps, the server URL checks, the transport and a failure
/// response of the token endpoint (a form body); `logout` none, as it prints {"revoked": …}
/// whatever the server does; `status` reports every credential refusal, a malformed
/// `PLANNER_DEVICE_ID` included, in its exit-0 output, and fails only without `PLANNER_DEVICE_ID`
/// beside `PLANNER_TOKEN`, on the server URL checks, the transport and a failure response of a
/// refresh or of `GET /api/v1/me` that is not an authentication refusal.
pub const META: &[Meta] = &[
    Meta {
        verb: "login",
        output: "LoginResult",
        sends: Sends::Own,
        codes: &[
            "INVALID_REQUEST",
            "AUTH_CLIENT_INVALID",
            "AUTH_CODE_INVALID",
            "AUTH_CODE_EXPIRED",
            "AUTH_PKCE_MISMATCH",
            "IDN_DEACTIVATED",
            "LOGIN_REFUSED",
            "LOGIN_TIMEOUT",
            "LOGIN_SUPERSEDED",
            "LOGIN_REQUEST_INVALID",
            "LOGIN_CODE_MALFORMED",
            "LOGIN_STATE_MISMATCH",
            "LOGIN_NOT_PENDING",
            "SERVER_URL_MISSING",
            "INSECURE_URL",
            "NETWORK",
            "HTTPS_REQUIRED",
            "RATE_LIMITED",
            "PROCESSING_TIMEOUT",
            "RETRY_EXHAUSTED",
            "POOL_EXHAUSTED",
            "INTERNAL",
            "PAYLOAD_TOO_LARGE",
            "REQUEST_TIMEOUT",
        ],
        field_codes: &[],
    },
    Meta {
        verb: "setup-token",
        output: "SetupTokenResult",
        sends: Sends::Own,
        codes: &[
            "INVALID_REQUEST",
            "AUTH_CLIENT_INVALID",
            "AUTH_CODE_INVALID",
            "AUTH_CODE_EXPIRED",
            "AUTH_PKCE_MISMATCH",
            "IDN_DEACTIVATED",
            "LOGIN_REFUSED",
            "LOGIN_TIMEOUT",
            "LOGIN_REQUEST_INVALID",
            "LOGIN_CODE_MALFORMED",
            "LOGIN_STATE_MISMATCH",
            "SERVER_URL_MISSING",
            "INSECURE_URL",
            "NETWORK",
            "HTTPS_REQUIRED",
            "RATE_LIMITED",
            "PROCESSING_TIMEOUT",
            "RETRY_EXHAUSTED",
            "POOL_EXHAUSTED",
            "INTERNAL",
            "PAYLOAD_TOO_LARGE",
            "REQUEST_TIMEOUT",
        ],
        field_codes: &[],
    },
    Meta {
        verb: "logout",
        output: "LogoutResult",
        sends: Sends::Own,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "status",
        output: "AuthStatus",
        sends: Sends::Own,
        codes: &[
            "DEVICE_ID_MISSING",
            "SERVER_URL_MISSING",
            "INSECURE_URL",
            "NETWORK",
            "HTTPS_REQUIRED",
            "RATE_LIMITED",
            "PROCESSING_TIMEOUT",
            "RETRY_EXHAUSTED",
            "POOL_EXHAUSTED",
            "INTERNAL",
            "PAYLOAD_TOO_LARGE",
            "REQUEST_TIMEOUT",
        ],
        field_codes: &[],
    },
];

/// Runs an `auth` command.
pub fn run(command: AuthCommand, ctx: &Context) -> Result<Exit, CliError> {
    match command {
        AuthCommand::Login(LoginArgs { code: Some(value) }) => login_with_code(ctx, &value),
        AuthCommand::Login(LoginArgs { code: None }) => browser_login(ctx, TokenKind::Login),
        AuthCommand::SetupToken => browser_login(ctx, TokenKind::SetupToken),
        AuthCommand::Logout => logout(ctx),
        AuthCommand::Status => status(ctx),
    }
}

/// The token endpoint codes of a code exchange (web-api.md, Token endpoint), which `login`
/// and `setup-token` declare; for the schema tests.
#[cfg(test)]
pub(crate) const fn exchange_codes() -> &'static [&'static str] {
    &[
        "INVALID_REQUEST",
        "AUTH_CLIENT_INVALID",
        "AUTH_CODE_INVALID",
        "AUTH_CODE_EXPIRED",
        "AUTH_PKCE_MISMATCH",
        "IDN_DEACTIVATED",
    ]
}

/// One login in progress: what the steps after Start need (cli.md, `auth login` and `auth
/// setup-token`).
struct Flow<'a> {
    ctx: &'a Context,
    api: &'a ApiClient,
    kind: TokenKind,
    state: &'a str,
    verifier: &'a Secret,
    device_id: &'a DeviceId,
}

/// Whether an exchange completed the login, and the exit code of what it printed.
type Exchanged = (bool, Exit);

/// `auth login` (without `--code`) and `auth setup-token`.
fn browser_login(ctx: &Context, kind: TokenKind) -> Result<Exit, CliError> {
    let api = ctx.api()?;
    // Start (cli.md): the wall-clock time the deadline counts from.
    let created = utc::now();
    let state = login::random_value()?;
    let verifier = Secret::new(login::random_value()?);
    let challenge = login::challenge(verifier.expose());
    let device_id = match kind {
        TokenKind::Login => ctx.device_id.clone(),
        TokenKind::SetupToken => DeviceId::generate()?,
    };
    if kind == TokenKind::Login {
        let _lock = ctx.store.lock()?;
        let mut fresh = ctx.store.reopen()?;
        fresh.set_pending_login(&state, &verifier, created);
        fresh.save()?;
    }
    let params = AuthorizeParams {
        challenge: &challenge,
        state: &state,
        device_id: device_id.as_str(),
        kind,
    };
    let authorize = api.site_url(&["oauth", "authorize"]);
    let printed = login::authorize_url(authorize.clone(), &paste_redirect_uri(&api), &params);
    let (tx, rx) = mpsc::channel();
    let mut browser_opened = false;
    let mut loopback = None;
    // No listener, no browser path: the login goes on with the pasted code.
    if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        && let Ok(addr) = listener.local_addr()
    {
        let redirect = login::loopback_redirect_uri(addr.port());
        let browser_url = login::authorize_url(authorize, &redirect, &params);
        login::spawn_listener(listener, state.clone(), tx.clone());
        browser_opened = login::browser_usable(|name| std::env::var_os(name))
            && login::open_browser(&browser_url);
        loopback = Some(redirect);
    }
    output::print_event(&json!({
        "event": "login_url",
        "url": printed.as_str(),
        "browser_opened": browser_opened,
    }));
    login::spawn_stdin_reader(tx.clone());

    let flow = Flow {
        ctx,
        api: &api,
        kind,
        state: &state,
        verifier: &verifier,
        device_id: &device_id,
    };
    // One deadline for both commands (FR-AUTH-066): `created` + 10 minutes on the wall clock,
    // checked once per second. `login` re-reads the saved `pending_login` at each tick, so its
    // deadline is the saved `created`, the rule `--code` applies, and a completion or
    // replacement by another invocation is noticed (FR-AUTH-067). `setup-token` saves nothing
    // (FR-AUTH-058, FR-AUTH-060): its deadline is its in-memory `created`. The monotonic clock
    // only paces the tick.
    let mut last_tick = Instant::now();
    loop {
        let now = Instant::now();
        if now.duration_since(last_tick) >= TICK {
            last_tick = now;
            let step = match kind {
                TokenKind::Login => {
                    let fresh = ctx.store.reopen()?;
                    let step = wait_step(fresh.pending_login().as_ref(), &state, utc::now());
                    if step == WaitStep::Consumed {
                        return consumed(&fresh, &state, &device_id);
                    }
                    step
                }
                TokenKind::SetupToken => deadline_step(Some(created), utc::now()),
            };
            if step == WaitStep::Expired {
                return flow.timeout();
            }
        }
        match rx.recv_timeout(TICK) {
            Ok(Event::Line(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                let code = login::parse_code_value(&line, &state)?;
                return flow
                    .exchange(code, &paste_redirect_uri(&api))
                    .map(|(_, exit)| exit);
            }
            Ok(Event::Callback(hit, stream)) => {
                let redirect = loopback.as_deref().unwrap_or_default();
                return flow.hand_back(hit, stream, redirect);
            }
            // End of stdin: the wait goes on for the hand-back and the completion by another
            // invocation. The channel cannot disconnect: `tx` lives until the end.
            Ok(Event::StdinClosed)
            | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
    }
}

impl Flow<'_> {
    /// Exchanges `code` (cli.md, Exchange). For `login`, under the lock, after checking that
    /// the pending login is still this one.
    fn exchange(&self, code: &str, redirect_uri: &str) -> Result<Exchanged, CliError> {
        match self.kind {
            TokenKind::Login => {
                let _lock = self.ctx.store.lock()?;
                let mut fresh = self.ctx.store.reopen()?;
                if !holds_pending(&fresh, self.state) {
                    return consumed(&fresh, self.state, self.device_id).map(|exit| (true, exit));
                }
                exchange_login_locked(
                    self.api,
                    &mut fresh,
                    self.device_id,
                    &LoginCode {
                        code,
                        verifier: self.verifier,
                        redirect_uri,
                        state: self.state,
                    },
                )
            }
            TokenKind::SetupToken => self.exchange_setup_token(code, redirect_uri),
        }
    }

    /// The exchange of `auth setup-token`: nothing is stored; the token is printed once.
    fn exchange_setup_token(&self, code: &str, redirect_uri: &str) -> Result<Exchanged, CliError> {
        let reply = self.api.token(
            self.device_id,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", CLIENT_ID),
                ("code", code),
                ("code_verifier", self.verifier.expose()),
                ("redirect_uri", redirect_uri),
                ("token_kind", TokenKind::SetupToken.as_str()),
            ],
        )?;
        match reply {
            TokenReply::Granted(grant) => {
                let expires = grant
                    .expiresdt
                    .clone()
                    .or_else(|| grant.access_expires(utc::now()));
                let exit = output::print_json_unscrubbed(&json!({
                    "kind": "setup-token",
                    "token": grant.access_token.expose(),
                    "device_id": self.device_id.as_str(),
                    "expires": expires,
                }))?;
                Ok((true, exit))
            }
            reply => print_exchange_failure(reply, CredentialKind::SetupToken).map(|e| (false, e)),
        }
    }

    /// Handles the matching hand-back (cli.md, Hand-back) and answers the browser with a 302
    /// to the WEBSITE result page.
    fn hand_back(
        &self,
        hit: Callback,
        stream: TcpStream,
        redirect_uri: &str,
    ) -> Result<Exit, CliError> {
        let answer = |outcome| {
            let result = self.api.site_url(&["oauth", "result"]);
            login::respond_redirect(
                stream,
                &login::result_url(result, outcome, self.device_id.as_str()),
            );
        };
        match hit {
            Callback::Code(code) => {
                let exchanged = self.exchange(&code, redirect_uri);
                answer(match exchanged {
                    Ok((true, _)) => Outcome::Authorized,
                    _ => Outcome::Failed,
                });
                exchanged.map(|(_, exit)| exit)
            }
            Callback::Refused => {
                answer(Outcome::Refused);
                Err(CliError::new(
                    ErrorCode::LoginRefused,
                    "the login was refused on the consent page; no token was created",
                ))
            }
            other => {
                // Only `Failed` reaches here: the listener answers the others itself.
                answer(Outcome::Failed);
                let error: String = match other {
                    Callback::Failed(error) => error,
                    _ => String::new(),
                }
                .chars()
                .filter(char::is_ascii_graphic)
                .take(64)
                .collect();
                Err(CliError::new(
                    ErrorCode::LoginRequestInvalid,
                    format!(
                        "the server refused the authorization request with error `{error}`; \
                         run the command again"
                    ),
                ))
            }
        }
    }

    /// After 10 minutes (cli.md, Timeout): for `login`, under the lock, the pending login ends
    /// if it is still this one; if another invocation consumed it meanwhile, that outcome
    /// applies instead (cli.md, Pending consumed).
    fn timeout(&self) -> Result<Exit, CliError> {
        if self.kind == TokenKind::Login {
            let _lock = self.ctx.store.lock()?;
            let mut fresh = self.ctx.store.reopen()?;
            if !holds_pending(&fresh, self.state) {
                return consumed(&fresh, self.state, self.device_id);
            }
            fresh.clear_pending_login();
            fresh.save()?;
        }
        Err(CliError::new(
            ErrorCode::LoginTimeout,
            format!("no login completed within {LOGIN_MINUTES} minutes; run the command again"),
        ))
    }
}

/// The values of one `login` code exchange.
struct LoginCode<'a> {
    code: &'a str,
    verifier: &'a Secret,
    redirect_uri: &'a str,
    state: &'a str,
}

/// `<server_url>/oauth/code`: the redirect URI of the pasted-code mode (security.md,
/// Authorization request).
fn paste_redirect_uri(api: &ApiClient) -> String {
    api.site_url(&["oauth", "code"]).into()
}

/// What a waiting `auth login` does after re-reading its pending login (cli.md, Wait).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitStep {
    /// The pending login is still this one and younger than 10 minutes.
    Wait,
    /// The pending login no longer holds this `state` (cli.md, Pending consumed).
    Consumed,
    /// The pending login is still this one and its saved `created` is 10 minutes old or more,
    /// or unreadable (FR-AUTH-066, cli.md Timeout).
    Expired,
}

/// How often a waiting login checks its deadline and, for `login`, its pending login (cli.md,
/// Wait).
const TICK: Duration = Duration::from_secs(1);

/// [`WaitStep::Wait`] while a login started at `created` is live at `now` ([`login_live`],
/// the deadline `--code` applies too), else [`WaitStep::Expired`].
fn deadline_step(created: Option<i64>, now: i64) -> WaitStep {
    if login_live(created, now) {
        WaitStep::Wait
    } else {
        WaitStep::Expired
    }
}

/// The [`WaitStep`] of the `auth login` with `state` given the saved `pending` login at `now`
/// (Unix seconds): consumed when it holds another login or none, else the [`deadline_step`] of
/// its saved `created`.
fn wait_step(pending: Option<&PendingLogin>, state: &str, now: i64) -> WaitStep {
    match pending {
        Some(p) if p.state == state => deadline_step(p.created, now),
        _ => WaitStep::Consumed,
    }
}

/// Whether `store` still holds the pending login with `state`.
fn holds_pending(store: &ConfigStore, state: &str) -> bool {
    store.pending_login().is_some_and(|p| p.state == state)
}

/// The pending login no longer holds `state` (cli.md, Pending consumed): completed by another
/// invocation → the `login` result from the stored credentials (FR-AUTH-067); otherwise
/// replaced by another `auth login` → `LOGIN_SUPERSEDED`.
fn consumed(store: &ConfigStore, state: &str, device_id: &DeviceId) -> Result<Exit, CliError> {
    if store.completed_state() == Some(state) {
        return print_login_result(store, device_id);
    }
    Err(CliError::new(
        ErrorCode::LoginSuperseded,
        "another planner auth login replaced this pending login; complete that one instead",
    ))
}

/// `{"logged_in": true, "kind": "login", "device_id", "access_expires", "refresh_expires"}`.
fn print_login_result(store: &ConfigStore, device_id: &DeviceId) -> Result<Exit, CliError> {
    let tokens = store.login_tokens();
    output::print_json(&json!({
        "logged_in": true,
        "kind": "login",
        "device_id": device_id.as_str(),
        "access_expires": tokens.as_ref().and_then(|t| t.access_expires_text.clone()),
        "refresh_expires": tokens.and_then(|t| t.refresh_expires),
    }))
}

/// The `login` exchange with the lock held and `store` re-read under it (cli.md, Exchange):
/// on success the credentials are written, `pending_login` removed and `completed_state` set;
/// a refusal keeps the pending login.
fn exchange_login_locked(
    api: &ApiClient,
    store: &mut ConfigStore,
    device_id: &DeviceId,
    login: &LoginCode<'_>,
) -> Result<Exchanged, CliError> {
    let replaced = store.login_tokens().map(|t| t.refresh);
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("client_id", CLIENT_ID),
        ("code", login.code),
        ("code_verifier", login.verifier.expose()),
        ("redirect_uri", login.redirect_uri),
        ("token_kind", TokenKind::Login.as_str()),
    ];
    if let Some(replaced) = &replaced {
        pairs.push(("replaced_refresh_token", replaced.expose()));
    }
    match api.token(device_id, &pairs)? {
        TokenReply::Granted(grant) => {
            let refresh = grant.refresh_token.as_ref().ok_or_else(|| {
                CliError::new(
                    ErrorCode::Network,
                    "the token endpoint returned no refresh_token for a login token",
                )
            })?;
            let access_expires = grant.access_expires(utc::now());
            store.set_login_tokens(&NewLoginTokens {
                access: &grant.access_token,
                access_expires: access_expires.as_deref(),
                refresh,
                refresh_expires: grant.expiresdt.as_deref(),
            });
            store.clear_pending_login();
            store.set_completed_state(login.state);
            store.save()?;
            print_login_result(store, device_id).map(|exit| (true, exit))
        }
        reply => print_exchange_failure(reply, CredentialKind::Login).map(|e| (false, e)),
    }
}

/// Prints a refused or failed exchange (cli.md, Token endpoint failures).
fn print_exchange_failure(reply: TokenReply, kind: CredentialKind) -> Result<Exit, CliError> {
    match reply {
        TokenReply::Refused { status, error } => {
            Ok(output::emit_token_refusal(status, &error, kind))
        }
        TokenReply::Other(response) => output::emit_api_response(response.status, &response.body),
        TokenReply::Granted(_) => Ok(Exit::Success),
    }
}

/// `auth login --code <code#state>` (FR-AUTH-055): completes the pending login of this device
/// under the lock.
fn login_with_code(ctx: &Context, value: &str) -> Result<Exit, CliError> {
    let api = ctx.api()?;
    let _lock = ctx.store.lock()?;
    let mut fresh = ctx.store.reopen()?;
    let pending = fresh
        .pending_login()
        .filter(|p| p.is_live(utc::now()))
        .ok_or_else(|| {
            CliError::new(
                ErrorCode::LoginNotPending,
                format!(
                    "no pending login on this device, or it is {LOGIN_MINUTES} minutes old or \
                     more; run planner auth login first"
                ),
            )
        })?;
    let code = login::parse_code_value(value, &pending.state)?;
    exchange_login_locked(
        &api,
        &mut fresh,
        &ctx.device_id,
        &LoginCode {
            code,
            verifier: &pending.code_verifier,
            redirect_uri: &paste_redirect_uri(&api),
            state: &pending.state,
        },
    )
    .map(|(_, exit)| exit)
}

/// `auth logout` (FR-AUTH-042, cli.md `auth logout`): under the lock, revoke the stored token
/// with `DELETE /api/v1/me/token`, remove it in every case, print `{"revoked": bool}`, exit 0.
fn logout(ctx: &Context) -> Result<Exit, CliError> {
    let _lock = ctx.store.lock()?;
    let mut fresh = ctx.store.reopen()?;
    let revoked = match fresh.login_tokens() {
        None => false,
        Some(tokens) => {
            let revoked = revoke(
                ctx,
                &mut fresh,
                tokens.access.as_ref(),
                tokens.usable_access(utc::now()).is_some(),
            );
            fresh.clear_login_tokens();
            fresh.save()?;
            revoked
        }
    };
    output::print_json(&json!({ "revoked": revoked }))
}

/// Revokes the stored token: refreshes first when the access credential has expired; `true`
/// only on a 204.
fn revoke(ctx: &Context, store: &mut ConfigStore, access: Option<&Secret>, usable: bool) -> bool {
    let Ok(api) = ctx.api() else {
        return false;
    };
    let access = match access {
        Some(access) if usable => access.clone(),
        _ => match refresh_locked(&api, store, &ctx.device_id, access) {
            Ok(Refresh::Fresh(tokens)) => match tokens.access {
                Some(access) => access,
                None => return false,
            },
            _ => return false,
        },
    };
    let bearer = Bearer {
        token: &access,
        device_id: &ctx.device_id,
    };
    api.send(&ApiRequest::delete(&["me", "token"]), bearer)
        .is_ok_and(|response| response.status == 204)
}

/// `auth status` (FR-AUTH-064, cli.md `auth status`).
fn status(ctx: &Context) -> Result<Exit, CliError> {
    let report = StatusReport {
        server_url: ctx.server_url.as_deref(),
    };
    let credential = match ctx.status_credential()? {
        Ok(credential) => credential,
        // A malformed PLANNER_DEVICE_ID beside PLANNER_TOKEN: reported, no request sent
        // (FR-AUTH-064, OQ-118).
        Err(device_id) => {
            return report.unusable(
                &device_id,
                CredentialKind::SetupToken,
                "DEVICE_ID_INVALID",
                Some(DEVICE_ID_FIX),
            );
        }
    };
    match credential {
        Credential::None => report.not_logged_in(&ctx.device_id),
        // Checked here, nothing sent: not the server's TOKEN_INVALID, which has no fix.
        Credential::NotSetupToken { device_id } => report.unusable(
            device_id.as_str(),
            CredentialKind::SetupToken,
            "TOKEN_INVALID",
            Some(TOKEN_FIX),
        ),
        Credential::Setup { token, device_id } => {
            let api = ctx.api()?;
            let response = api.send(
                &me(),
                Bearer {
                    token: &token,
                    device_id: &device_id,
                },
            )?;
            report.finish(&response, CredentialKind::SetupToken, &device_id)
        }
        Credential::Login(tokens) => {
            let api = ctx.api()?;
            let device_id = &ctx.device_id;
            let access = match tokens.usable_access(utc::now()) {
                Some(access) => access.clone(),
                None => match status_refresh(ctx, &api, tokens.access.as_ref(), &report)? {
                    Ok(access) => access,
                    Err(exit) => return Ok(exit),
                },
            };
            let send = |token: &Secret| api.send(&me(), Bearer { token, device_id });
            let mut response = send(&access)?;
            if is_token_expired(&response) {
                let access = match status_refresh(ctx, &api, Some(&access), &report)? {
                    Ok(access) => access,
                    Err(exit) => return Ok(exit),
                };
                response = send(&access)?;
            }
            report.finish(&response, CredentialKind::Login, device_id)
        }
    }
}

/// `GET /api/v1/me`.
fn me() -> ApiRequest {
    ApiRequest::get(&["me"])
}

/// A refresh for `auth status`: a refusal is reported as not logged in, not as a failure.
fn status_refresh(
    ctx: &Context,
    api: &ApiClient,
    rejected: Option<&Secret>,
    report: &StatusReport<'_>,
) -> Result<Result<Secret, Exit>, CliError> {
    match ctx.refresh(api, rejected)? {
        Refresh::Fresh(tokens) => tokens.access.map(Ok).ok_or_else(|| {
            CliError::new(
                ErrorCode::Network,
                "the token endpoint returned no access credential",
            )
        }),
        Refresh::Refused { error, .. } => report
            .unusable(
                ctx.device_id.as_str(),
                CredentialKind::Login,
                error.reason(),
                None,
            )
            .map(Err),
        Refresh::Other(response) => {
            output::emit_api_response(response.status, &response.body).map(Err)
        }
        Refresh::LoggedOut => report.not_logged_in(&ctx.device_id).map(Err),
    }
}

/// The `fix` of `auth status` for a setup token whose `DEVICE-ID` is malformed or not the
/// token's (cli.md, `auth status`; FR-AUTH-064): the sentence that also ends the `detail` of
/// `DEVICE_ID_MISSING` and `DEVICE_ID_INVALID`.
const DEVICE_ID_FIX: &str = output::DEVICE_ID_FIX_HINT;

/// The `fix` of `auth status` for a `PLANNER_TOKEN` that is not a setup token (`TOKEN_INVALID`,
/// FR-AUTH-045; cli.md, `auth status`).
const TOKEN_FIX: &str = "Set PLANNER_TOKEN to the setup token that planner auth setup-token \
                         printed (plnr_st_ followed by 43 characters), or run planner auth \
                         setup-token for a new token.";

/// The `fix` of `auth status` for a 401 of `GET /api/v1/me` with code `reason` (cli.md, `auth
/// status`): only a setup token's `DEVICE_MISMATCH` has one, the agent correcting
/// `PLANNER_DEVICE_ID`; a token the server refuses (its `TOKEN_INVALID` included, for a
/// well-formed token it does not know) needs a new token, which `run` names.
fn server_refusal_fix(kind: CredentialKind, reason: &str) -> Option<&'static str> {
    (kind == CredentialKind::SetupToken && reason == "DEVICE_MISMATCH").then_some(DEVICE_ID_FIX)
}

/// The outputs of `auth status`.
struct StatusReport<'a> {
    server_url: Option<&'a str>,
}

impl StatusReport<'_> {
    /// No credential: `{"logged_in": false, "server_url", "device_id"}`.
    fn not_logged_in(&self, device_id: &DeviceId) -> Result<Exit, CliError> {
        output::print_json(&self.not_logged_in_value(device_id))
    }

    fn not_logged_in_value(&self, device_id: &DeviceId) -> Value {
        json!({
            "logged_in": false,
            "server_url": self.server_url,
            "device_id": device_id.as_str(),
        })
    }

    /// A credential that cannot be used: `kind`, the `reason` and the command to `run`, and
    /// `fix` when given; `device_id` is the one sent, or the malformed one given.
    fn unusable(
        &self,
        device_id: &str,
        kind: CredentialKind,
        reason: &str,
        fix: Option<&str>,
    ) -> Result<Exit, CliError> {
        output::print_json(&self.unusable_value(device_id, kind, reason, fix))
    }

    /// The object of [`StatusReport::unusable`]. Only a `PLANNER_TOKEN` that is not a setup
    /// token (checked by the CLI) and a setup token whose `DEVICE-ID` is malformed or not the
    /// token's carry `fix` (cli.md, `auth status`); the callers pass it for those cases only.
    fn unusable_value(
        &self,
        device_id: &str,
        kind: CredentialKind,
        reason: &str,
        fix: Option<&str>,
    ) -> Value {
        let mut value = json!({
            "logged_in": false,
            "server_url": self.server_url,
            "device_id": device_id,
            "kind": kind.as_str(),
            "reason": reason,
            "run": kind.command(),
        });
        if let (Some(fix), Value::Object(members)) = (fix, &mut value) {
            members.insert("fix".to_owned(), json!(fix));
        }
        value
    }

    /// A usable credential, from the body of `GET /api/v1/me`.
    fn usable_value(&self, me: &Value, kind: CredentialKind, device_id: &DeviceId) -> Value {
        let user = &me["user"];
        let token = &me["token"];
        json!({
            "logged_in": true,
            "server_url": self.server_url,
            "device_id": device_id.as_str(),
            "user": {
                "id": user["id"],
                "name": user["name"],
                "displayname": user["displayname"],
                "display": user["display"],
                "email": user["email"],
            },
            "kind": kind.as_str(),
            "access_expires": token["access_expiresdt"],
            "refresh_expires": match kind {
                CredentialKind::Login => token["expiresdt"].clone(),
                CredentialKind::SetupToken => Value::Null,
            },
        })
    }

    /// The answer of `GET /api/v1/me`: usable on 2xx, unusable on a 401 problem, otherwise
    /// printed as any API failure.
    fn finish(
        &self,
        response: &ApiResponse,
        kind: CredentialKind,
        device_id: &DeviceId,
    ) -> Result<Exit, CliError> {
        if response.status == 401
            && let Some(reason) = problem_code(&response.body)
        {
            let fix = server_refusal_fix(kind, &reason);
            return self.unusable(device_id.as_str(), kind, &reason, fix);
        }
        if Exit::from_http(response.status) != Exit::Success {
            return output::emit_api_response(response.status, &response.body);
        }
        let me: Value = serde_json::from_slice(&response.body).map_err(|e| {
            CliError::new(
                ErrorCode::Network,
                format!("the answer of GET /api/v1/me is not JSON: {e}"),
            )
        })?;
        output::print_json(&self.usable_value(&me, kind, device_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LOGIN_LIFETIME_SECS;

    const STATE: &str = "sssssssssssssssssssssssssssssssssssssssssss";

    fn pending(state: &str, created: Option<i64>) -> PendingLogin {
        PendingLogin {
            state: state.to_owned(),
            code_verifier: Secret::new("v".repeat(43)),
            created,
        }
    }

    /// FR-AUTH-066: a waiting login keeps waiting while its saved `created` is younger than
    /// 10 minutes, and ends from exactly 10 minutes on, the `--code` rule.
    #[test]
    fn wait_step_follows_the_saved_deadline() {
        let created = 1_796_378_400;
        let p = pending(STATE, Some(created));
        for now in [created - 5, created, created + LOGIN_LIFETIME_SECS - 1] {
            assert_eq!(wait_step(Some(&p), STATE, now), WaitStep::Wait, "{now}");
            assert!(p.is_live(now));
        }
        for now in [created + LOGIN_LIFETIME_SECS, created + 86_400] {
            assert_eq!(wait_step(Some(&p), STATE, now), WaitStep::Expired, "{now}");
            assert!(!p.is_live(now), "--code refuses at the same moment");
        }
    }

    /// FR-AUTH-066: `auth setup-token`, whose `created` is in memory only, has the same
    /// deadline as `auth login` and `--code`: live up to 10 minutes after `created`, expired
    /// from exactly 10 minutes on.
    #[test]
    fn deadline_step_of_an_in_memory_created() {
        let created = 1_796_378_400;
        for now in [created, created + LOGIN_LIFETIME_SECS - 1] {
            assert_eq!(deadline_step(Some(created), now), WaitStep::Wait, "{now}");
        }
        for now in [created + LOGIN_LIFETIME_SECS, created + 86_400] {
            assert_eq!(
                deadline_step(Some(created), now),
                WaitStep::Expired,
                "{now}"
            );
        }
        let saved = pending(STATE, Some(created));
        for now in [
            created + LOGIN_LIFETIME_SECS - 1,
            created + LOGIN_LIFETIME_SECS,
        ] {
            assert_eq!(
                deadline_step(Some(created), now),
                wait_step(Some(&saved), STATE, now),
                "one deadline for setup-token and login at {now}"
            );
        }
    }

    /// FR-AUTH-066: an unreadable saved `created` counts as expired, as for `--code`.
    #[test]
    fn wait_step_of_an_unreadable_created_is_expired() {
        let p = pending(STATE, None);
        assert_eq!(wait_step(Some(&p), STATE, 0), WaitStep::Expired);
    }

    /// cli.md, Pending consumed: no pending login, or one of another login, is consumed,
    /// whatever its age (completion or replacement wins over the deadline).
    #[test]
    fn wait_step_of_a_consumed_pending_login() {
        let created = 1_796_378_400;
        assert_eq!(wait_step(None, STATE, created), WaitStep::Consumed);
        let other = pending(&"o".repeat(43), Some(created));
        for now in [created, created + 2 * LOGIN_LIFETIME_SECS] {
            assert_eq!(wait_step(Some(&other), STATE, now), WaitStep::Consumed);
        }
    }

    fn device() -> DeviceId {
        DeviceId::parse("AbCdEfGhIjKlMnOpQrStUv12").expect("valid")
    }

    /// FR-AUTH-064: without a credential the status needs no server: `logged_in` false with
    /// the server URL (null when none is configured) and the `DEVICE-ID`.
    #[test]
    fn status_object_without_a_token() {
        assert_eq!(
            StatusReport { server_url: None }.not_logged_in_value(&device()),
            json!({"logged_in": false, "server_url": null, "device_id": "AbCdEfGhIjKlMnOpQrStUv12"})
        );
        assert_eq!(
            StatusReport {
                server_url: Some("https://p.example.org")
            }
            .not_logged_in_value(&device())["server_url"],
            "https://p.example.org"
        );
    }

    /// FR-AUTH-064: an unusable credential names its kind, the reason and the command.
    #[test]
    fn status_object_of_an_unusable_token() {
        let report = StatusReport {
            server_url: Some("https://p.example.org"),
        };
        assert_eq!(
            report.unusable_value(
                device().as_str(),
                CredentialKind::Login,
                "REFRESH_EXPIRED",
                None
            ),
            json!({
                "logged_in": false,
                "server_url": "https://p.example.org",
                "device_id": "AbCdEfGhIjKlMnOpQrStUv12",
                "kind": "login",
                "reason": "REFRESH_EXPIRED",
                "run": "planner auth login",
            })
        );
        let setup = report.unusable_value(
            device().as_str(),
            CredentialKind::SetupToken,
            "TOKEN_REVOKED",
            server_refusal_fix(CredentialKind::SetupToken, "TOKEN_REVOKED"),
        );
        assert_eq!(setup["run"], "planner auth setup-token");
        assert_eq!(setup["kind"], "setup-token");
        assert!(setup.get("fix").is_none());
    }

    /// FR-AUTH-064 (OQ-118): a setup token whose `DEVICE-ID` is malformed or not the token's is
    /// reported with the value given, the reason that names the case, the command and `fix`.
    #[test]
    fn status_object_of_a_bad_setup_device_id() {
        let report = StatusReport {
            server_url: Some("https://p.example.org"),
        };
        let short = "A".repeat(23);
        assert_eq!(
            report.unusable_value(
                &short,
                CredentialKind::SetupToken,
                "DEVICE_ID_INVALID",
                Some(DEVICE_ID_FIX)
            ),
            json!({
                "logged_in": false,
                "server_url": "https://p.example.org",
                "device_id": short,
                "kind": "setup-token",
                "reason": "DEVICE_ID_INVALID",
                "run": "planner auth setup-token",
                "fix": "Set PLANNER_DEVICE_ID to the device_id that planner auth setup-token \
                        printed with this token, or run planner auth setup-token for a new token.",
            })
        );
        assert_eq!(
            server_refusal_fix(CredentialKind::SetupToken, "DEVICE_MISMATCH"),
            Some(DEVICE_ID_FIX)
        );
        // A login token's device mismatch is a refused refresh: no fix (only the setup-token
        // rows carry one).
        assert_eq!(
            server_refusal_fix(CredentialKind::Login, "DEVICE_MISMATCH"),
            None
        );
    }

    /// FR-AUTH-064, cli.md `auth status`: a `PLANNER_TOKEN` that is not a setup token is
    /// reported with reason `TOKEN_INVALID`, the command and the `fix` of the specification.
    #[test]
    fn status_object_of_a_malformed_setup_token() {
        let report = StatusReport { server_url: None };
        assert_eq!(
            report.unusable_value(
                device().as_str(),
                CredentialKind::SetupToken,
                "TOKEN_INVALID",
                Some(TOKEN_FIX)
            ),
            json!({
                "logged_in": false,
                "server_url": null,
                "device_id": "AbCdEfGhIjKlMnOpQrStUv12",
                "kind": "setup-token",
                "reason": "TOKEN_INVALID",
                "run": "planner auth setup-token",
                "fix": "Set PLANNER_TOKEN to the setup token that planner auth setup-token \
                        printed (plnr_st_ followed by 43 characters), or run planner auth \
                        setup-token for a new token.",
            })
        );
        // A well-formed setup token the server refuses as TOKEN_INVALID (unknown to it): the
        // same reason, but no fix, since correcting the format cannot help.
        assert_eq!(
            server_refusal_fix(CredentialKind::SetupToken, "TOKEN_INVALID"),
            None
        );
        assert_eq!(
            server_refusal_fix(CredentialKind::Login, "TOKEN_INVALID"),
            None
        );
    }

    /// cli.md, `auth status`, Usable: from `GET /api/v1/me`; `refresh_expires` null for a
    /// setup token.
    #[test]
    fn status_object_of_a_usable_token() {
        let me = json!({
            "user": {"id": 7, "name": "ana", "display": "Ana", "displayname": "Ana", "email": null},
            "token": {"id": 3, "kind": "login", "deviceid": "AbCdEfGhIjKlMnOpQrStUv12",
                      "issueddt": "2026-12-04T10:00:00Z", "refresheddt": "2026-12-04T10:00:00Z",
                      "expiresdt": "2027-01-03T10:00:00Z", "access_expiresdt": "2026-12-04T18:00:00Z"},
        });
        let report = StatusReport {
            server_url: Some("https://p.example.org"),
        };
        let login = report.usable_value(&me, CredentialKind::Login, &device());
        assert_eq!(
            login,
            json!({
                "logged_in": true,
                "server_url": "https://p.example.org",
                "device_id": "AbCdEfGhIjKlMnOpQrStUv12",
                "user": {"id": 7, "name": "ana", "displayname": "Ana", "display": "Ana", "email": null},
                "kind": "login",
                "access_expires": "2026-12-04T18:00:00Z",
                "refresh_expires": "2027-01-03T10:00:00Z",
            })
        );
        let setup = report.usable_value(&me, CredentialKind::SetupToken, &device());
        assert_eq!(setup["refresh_expires"], Value::Null);
        assert_eq!(setup["kind"], "setup-token");
    }

    #[test]
    fn exchange_codes_are_declared_by_login_and_setup_token() {
        for meta in &META[..2] {
            for code in exchange_codes() {
                assert!(meta.codes.contains(code), "{} lacks {code}", meta.verb);
            }
        }
    }
}
