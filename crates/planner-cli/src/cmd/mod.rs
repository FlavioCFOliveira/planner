//! One module per noun of the command map (docs/technical-spec/cli.md#command-map).
//!
//! Each noun module declares its verbs as a clap `Subcommand` enum and a `run` function that
//! takes the parsed verb and a [`Context`], and returns the exit code of a printed outcome or
//! a [`CliError`] (printed by `main` through `output`).

mod args;
pub mod audit;
pub mod auth;
pub mod board;
pub mod comment;
pub mod config;
pub mod device_id;
pub mod gantt;
pub mod member;
pub mod project;
pub mod release;
pub mod schema;
pub mod sprint;
pub mod tag;
pub mod user;
pub mod wi;

use std::cell::RefCell;
use std::path::Path;

use clap::Subcommand;
use serde_json::json;

use crate::client::{ApiClient, ApiRequest, ApiResponse, Bearer, TokenReply};
use crate::config::{
    ConfigStore, DeviceId, EnvCredential, LoginTokens, NewLoginTokens, Secret, effective_server_url,
};
use crate::exit::Exit;
use crate::login::CLIENT_ID;
use crate::output::{self, CliError, CredentialKind, ErrorCode};
use crate::utc;

/// The nouns of `planner <noun> <verb>` (C2).
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Log the CLI in, create setup tokens, log out, show the login status.
    #[command(subcommand)]
    Auth(auth::AuthCommand),
    /// Projects the token can read.
    #[command(subcommand)]
    Project(project::ProjectCommand),
    /// Project membership and roles.
    #[command(subcommand)]
    Member(member::MemberCommand),
    /// Work Items: create, change, close, tag and block.
    #[command(subcommand)]
    Wi(wi::WiCommand),
    /// Comments of Work Items: the typed work log.
    #[command(subcommand)]
    Comment(comment::CommentCommand),
    /// Project tags, simple or scoped (`name::value`).
    #[command(subcommand)]
    Tag(tag::TagCommand),
    /// Sprints: planned, active, closed.
    #[command(subcommand)]
    Sprint(sprint::SprintCommand),
    /// Releases: unreleased until their release date is set.
    #[command(subcommand)]
    Release(release::ReleaseCommand),
    /// Kanban boards: columns, cards, moves and card order.
    #[command(subcommand)]
    Board(board::BoardCommand),
    /// The Gantt chart of the project's Work Items.
    #[command(subcommand)]
    Gantt(gantt::GanttCommand),
    /// The project audit log.
    #[command(subcommand)]
    Audit(audit::AuditCommand),
    /// Users: name to display and photo.
    #[command(subcommand)]
    User(user::UserCommand),
    /// The DEVICE-ID of this device.
    #[command(name = "device-id", subcommand)]
    DeviceId(device_id::DeviceIdCommand),
    /// Local configuration: the server URL.
    #[command(subcommand)]
    Config(config::ConfigCommand),
    /// Print one JSON document describing every command, argument, output and error code.
    Schema,
}

/// Runs a parsed command.
pub fn run(command: Command) -> Result<Exit, CliError> {
    match command {
        Command::Auth(verb) => auth::run(verb, &Context::load()?),
        Command::Project(verb) => project::run(verb, &Context::load()?),
        Command::Member(verb) => member::run(verb, &Context::load()?),
        Command::Wi(verb) => wi::run(verb, &Context::load()?),
        Command::Comment(verb) => comment::run(verb, &Context::load()?),
        Command::Tag(verb) => tag::run(verb, &Context::load()?),
        Command::Sprint(verb) => sprint::run(verb, &Context::load()?),
        Command::Release(verb) => release::run(verb, &Context::load()?),
        Command::Board(verb) => board::run(verb, &Context::load()?),
        Command::Gantt(verb) => gantt::run(verb, &Context::load()?),
        Command::Audit(verb) => audit::run(verb, &Context::load()?),
        Command::User(verb) => user::run(verb, &Context::load()?),
        Command::DeviceId(verb) => device_id::run(&verb, &Context::load()?),
        Command::Config(verb) => config::run(verb, &mut Context::load()?),
        Command::Schema => schema::run(),
    }
}

/// The credential a command authenticates with (cli.md, Configuration and credentials):
/// `PLANNER_TOKEN` first, else the stored `login` token.
#[derive(Debug)]
pub enum Credential {
    /// No `PLANNER_TOKEN` and no stored refresh credential.
    None,
    /// A setup token from the environment.
    Setup {
        /// `PLANNER_TOKEN`.
        token: Secret,
        /// `PLANNER_DEVICE_ID`.
        device_id: DeviceId,
    },
    /// `PLANNER_TOKEN` is not a setup token.
    NotSetupToken {
        /// `PLANNER_DEVICE_ID`.
        device_id: DeviceId,
    },
    /// The stored `login` token.
    Login(LoginTokens),
}

/// The outcome of one request attempt: a success value, or a failed response to print.
pub enum Sent<T> {
    /// 2xx.
    Done(T),
    /// Any other status.
    Failed(ApiResponse),
}

/// The outcome of a refresh (cli.md, Refresh).
pub enum Refresh {
    /// The stored `login` token after the refresh (or after another process's refresh).
    Fresh(LoginTokens),
    /// The token endpoint refused; on `invalid_grant` the stored credentials were removed.
    Refused {
        /// The HTTP status.
        status: u16,
        /// The RFC 6749 error body.
        error: crate::client::TokenError,
    },
    /// Another failure response (403 `HTTPS_REQUIRED`, 429, 5xx).
    Other(ApiResponse),
    /// No refresh credential is stored any more (another process logged out).
    LoggedOut,
}

/// Everything a command needs at run time: the configuration file, the effective server URL
/// and the `DEVICE-ID`.
///
/// Loading it ensures the `DEVICE-ID` exists (FR-AUTH-012). Commands that need neither
/// configuration nor credentials (`planner schema`) do not load it.
pub struct Context {
    store: ConfigStore,
    server_url: Option<String>,
    device_id: DeviceId,
    /// The stored `login` token as last read or refreshed by this run.
    login: RefCell<Option<LoginTokens>>,
}

impl Context {
    /// Opens the configuration file, generates and saves the `DEVICE-ID` when absent, and
    /// applies the server URL override.
    pub fn load() -> Result<Self, CliError> {
        let mut store = ConfigStore::open()?;
        let device_id = store.ensure_device_id()?;
        let server_url = effective_server_url(&store)?;
        let login = RefCell::new(store.login_tokens());
        Ok(Self {
            store,
            server_url,
            device_id,
            login,
        })
    }

    /// The `DEVICE-ID` of this device.
    #[must_use]
    pub fn device_id(&self) -> &DeviceId {
        &self.device_id
    }

    /// The configuration file, for the local `config` commands.
    pub fn store_mut(&mut self) -> &mut ConfigStore {
        &mut self.store
    }

    /// The WEB API client for the effective server URL (checks the URL policy).
    pub fn api(&self) -> Result<ApiClient, CliError> {
        ApiClient::new(self.server_url.as_deref())
    }

    /// The credential of this run: `PLANNER_TOKEN` first, else the stored `login` token.
    ///
    /// Errors: those of [`EnvCredential::from_env`] (exit 8).
    pub fn credential(&self) -> Result<Credential, CliError> {
        Ok(match EnvCredential::from_env()? {
            EnvCredential::Setup { token, device_id } => Credential::Setup { token, device_id },
            EnvCredential::NotSetupToken { device_id } => Credential::NotSetupToken { device_id },
            EnvCredential::None => match self.login.borrow().clone() {
                Some(tokens) => Credential::Login(tokens),
                None => Credential::None,
            },
        })
    }

    /// Refreshes the stored `login` token under the lock (cli.md, Refresh); `rejected` is the
    /// access credential that expired or was refused as expired.
    pub fn refresh(&self, api: &ApiClient, rejected: Option<&Secret>) -> Result<Refresh, CliError> {
        let _lock = self.store.lock()?;
        let mut fresh = self.store.reopen()?;
        let outcome = refresh_locked(api, &mut fresh, &self.device_id, rejected)?;
        *self.login.borrow_mut() = fresh.login_tokens();
        Ok(outcome)
    }

    /// Runs `op` with the run's credential: a setup token as it is; the `login` token
    /// refreshed first when it expires within 60 s, and refreshed once more and retried once
    /// after a 401 `TOKEN_EXPIRED` (cli.md, Credential storage and refresh). A failure is
    /// printed, its `detail` replaced by the hint of the credential on a 401 (C14), and its
    /// exit code returned as `Err`.
    ///
    /// Errors: no credential (exit 3, `TOKEN_MISSING`); `PLANNER_TOKEN` not a setup token
    /// (exit 3, `TOKEN_INVALID`); server URL or local failures; network failure (exit 7).
    pub fn authorised<T>(
        &self,
        op: impl Fn(&ApiClient, Bearer<'_>) -> Result<Sent<T>, CliError>,
    ) -> Result<Result<T, Exit>, CliError> {
        let api = self.api()?;
        match self.credential()? {
            Credential::None => Err(CliError::new(
                ErrorCode::TokenMissing,
                output::NOT_LOGGED_IN,
            )),
            Credential::NotSetupToken { .. } => Err(not_a_setup_token()),
            Credential::Setup { token, device_id } => {
                let bearer = Bearer {
                    token: &token,
                    device_id: &device_id,
                };
                match op(&api, bearer)? {
                    Sent::Done(value) => Ok(Ok(value)),
                    Sent::Failed(r) => Ok(Err(output::emit_api_failure(
                        r.status,
                        &r.body,
                        CredentialKind::SetupToken,
                    )?)),
                }
            }
            Credential::Login(tokens) => {
                let access = match tokens.usable_access(utc::now()) {
                    Some(access) => access.clone(),
                    None => match self.fresh_access(&api, tokens.access.as_ref())? {
                        Ok(access) => access,
                        Err(exit) => return Ok(Err(exit)),
                    },
                };
                let bearer = |token| Bearer {
                    token,
                    device_id: &self.device_id,
                };
                let response = match op(&api, bearer(&access))? {
                    Sent::Done(value) => return Ok(Ok(value)),
                    Sent::Failed(response) => response,
                };
                let response = if is_token_expired(&response) {
                    let access = match self.fresh_access(&api, Some(&access))? {
                        Ok(access) => access,
                        Err(exit) => return Ok(Err(exit)),
                    };
                    match op(&api, bearer(&access))? {
                        Sent::Done(value) => return Ok(Ok(value)),
                        Sent::Failed(response) => response,
                    }
                } else {
                    response
                };
                Ok(Err(output::emit_api_failure(
                    response.status,
                    &response.body,
                    CredentialKind::Login,
                )?))
            }
        }
    }

    /// A refreshed access credential, or the exit code of a printed refresh failure.
    fn fresh_access(
        &self,
        api: &ApiClient,
        rejected: Option<&Secret>,
    ) -> Result<Result<Secret, Exit>, CliError> {
        match self.refresh(api, rejected)? {
            Refresh::Fresh(tokens) => tokens.access.map(Ok).ok_or_else(|| {
                CliError::new(
                    ErrorCode::Network,
                    "the token endpoint returned no access credential",
                )
            }),
            outcome => emit_refresh_failure(outcome).map(Err),
        }
    }

    /// Sends `request` and prints the outcome: on 2xx the body unchanged on stdout, otherwise
    /// the problem on stderr; returns the exit code of the status.
    pub fn call(&self, request: &ApiRequest) -> Result<Exit, CliError> {
        let outcome = self.authorised(|api, bearer| {
            let response = api.send(request, bearer)?;
            Ok(if Exit::from_http(response.status) == Exit::Success {
                Sent::Done(response)
            } else {
                Sent::Failed(response)
            })
        })?;
        match outcome {
            Ok(response) => output::emit_api_response(response.status, &response.body),
            Err(exit) => Ok(exit),
        }
    }

    /// Sends `request` for a binary resource (the user photo): on 2xx streams the body into
    /// `dest` and prints `{"path": "<dest>"}`; otherwise prints the problem.
    pub fn download(&self, request: &ApiRequest, dest: &Path) -> Result<Exit, CliError> {
        let outcome = self.authorised(|api, bearer| {
            Ok(match api.download(request, bearer, dest)? {
                None => Sent::Done(()),
                Some(response) => Sent::Failed(response),
            })
        })?;
        match outcome {
            Ok(()) => output::print_json(&json!({ "path": dest.to_string_lossy() })),
            Err(exit) => Ok(exit),
        }
    }
}

/// The `TOKEN_INVALID` failure of a `PLANNER_TOKEN` that is not a setup token (FR-AUTH-045).
fn not_a_setup_token() -> CliError {
    CliError::new(
        ErrorCode::TokenInvalid,
        "PLANNER_TOKEN is not a setup token (plnr_st_...); run `planner auth setup-token` for \
         one, then set PLANNER_TOKEN and PLANNER_DEVICE_ID to its token and device_id.",
    )
}

/// Whether a failed response is a 401 `TOKEN_EXPIRED`, the one 401 that is refreshed (cli.md,
/// Reactive refresh).
#[must_use]
pub fn is_token_expired(response: &ApiResponse) -> bool {
    response.status == 401 && problem_code(&response.body).as_deref() == Some("TOKEN_EXPIRED")
}

/// The `code` member of a problem body.
#[must_use]
pub fn problem_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()?
        .get("code")?
        .as_str()
        .map(str::to_owned)
}

/// Prints a refresh failure of a command and returns its exit code: a refusal as a token
/// endpoint failure with the `planner auth login` hint (exit 3 for `invalid_grant`), another
/// response as any API failure.
///
/// Errors: no stored credential any more (exit 3, `TOKEN_MISSING`).
fn emit_refresh_failure(outcome: Refresh) -> Result<Exit, CliError> {
    match outcome {
        Refresh::Refused { status, error } => Ok(output::emit_token_refusal(
            status,
            &error,
            CredentialKind::Login,
        )),
        Refresh::Other(response) => output::emit_api_response(response.status, &response.body),
        Refresh::LoggedOut => Err(CliError::new(
            ErrorCode::TokenMissing,
            output::NOT_LOGGED_IN,
        )),
        Refresh::Fresh(_) => Ok(Exit::Success),
    }
}

/// The refresh of cli.md, Refresh, with the lock held by the caller and `store` re-read under
/// it: when the stored access credential differs from `rejected` and is still valid, another
/// process refreshed and it is used; otherwise `grant_type=refresh_token` is sent and the new
/// credentials are written. On `invalid_grant` the stored credentials are removed. A network
/// failure keeps them (exit 7).
pub fn refresh_locked(
    api: &ApiClient,
    store: &mut ConfigStore,
    device_id: &DeviceId,
    rejected: Option<&Secret>,
) -> Result<Refresh, CliError> {
    let Some(tokens) = store.login_tokens() else {
        return Ok(Refresh::LoggedOut);
    };
    let now = utc::now();
    if let Some(access) = tokens.usable_access(now)
        && rejected != Some(access)
    {
        return Ok(Refresh::Fresh(tokens));
    }
    let reply = api.token(
        device_id,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("refresh_token", tokens.refresh.expose()),
        ],
    )?;
    match reply {
        TokenReply::Granted(grant) => {
            let refresh = grant.refresh_token.as_ref().ok_or_else(|| {
                CliError::new(
                    ErrorCode::Network,
                    "the token endpoint returned no refresh_token for a login token",
                )
            })?;
            let access_expires = grant.access_expires(now);
            store.set_login_tokens(&NewLoginTokens {
                access: &grant.access_token,
                access_expires: access_expires.as_deref(),
                refresh,
                refresh_expires: grant.expiresdt.as_deref(),
            });
            store.save()?;
            store
                .login_tokens()
                .map(Refresh::Fresh)
                .ok_or_else(|| CliError::new(ErrorCode::IoError, "the credentials were not stored"))
        }
        TokenReply::Refused { status, error } => {
            if error.error == "invalid_grant" {
                store.clear_login_tokens();
                store.save()?;
            }
            Ok(Refresh::Refused { status, error })
        }
        TokenReply::Other(response) => Ok(Refresh::Other(response)),
    }
}

/// Helpers of the request-building tests of the noun modules.
#[cfg(test)]
pub mod testing {
    use clap::Parser;
    use reqwest::Url;

    use super::Command;
    use crate::client::{ApiRequest, request_url};

    /// Parses `planner <args…>` as the binary does.
    pub fn parse(args: &[&str]) -> Result<Command, clap::Error> {
        crate::Cli::try_parse_from(std::iter::once("planner").chain(args.iter().copied()))
            .map(|cli| cli.command)
    }

    /// The request target `path?query` of `request` under `https://planner.test`.
    pub fn target(request: &ApiRequest) -> String {
        let base = Url::parse("https://planner.test").expect("base URL");
        let url = request_url(&base, request);
        match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_owned(),
        }
    }
}
