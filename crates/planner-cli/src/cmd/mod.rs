//! One module per noun of the command map (docs/technical-spec/cli.md#command-map).
//!
//! Each noun module declares its verbs as a clap `Subcommand` enum and a `run` function that
//! takes the parsed verb and a [`Context`], and returns the exit code of a printed outcome or
//! a [`CliError`] (printed by `main` through `output`).

pub mod args;
pub mod audit;
pub mod auth;
pub mod board;
pub mod comment;
pub mod config;
pub mod designators;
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
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use clap::Subcommand;
use serde_json::json;

use crate::client::{ApiClient, ApiRequest, ApiResponse, Bearer, TokenReply};
use crate::config::{
    ConfigStore, DeviceId, EnvCredential, LoginTokens, NewLoginTokens, Secret, StatusEnv,
    effective_server_url,
};
use crate::exit::Exit;
use crate::login::CLIENT_ID;
use crate::output::{self, CliError, CredentialKind, DetailRewrite, ErrorCode};
use crate::utc;
use designators::TagArg;
use planner_api_types::dto::Tag;
use planner_api_types::pagination::Page;

/// The nouns of `planner <noun> <verb>` (C2).
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Log the CLI in, create setup tokens, log out, show the login status (who am I).
    #[command(subcommand)]
    Auth(auth::AuthCommand),
    /// Projects the token can read.
    ///
    /// Projects are created and deleted only by a platform administrator on the WEBSITE; the
    /// CLI cannot create or delete one (FR-CLI-006). `planner project list` shows the projects
    /// this login can read.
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
    ///
    /// With a command group (`planner schema wi`) only that group's commands, with only the
    /// conventions, codes and shapes that apply to them; with a group and a subcommand
    /// (`planner schema wi create`) only that command. Needs no server and no credentials.
    Schema(schema::SchemaArgs),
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
        Command::Schema(args) => schema::run(&args),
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
    /// The `detail` texts written on a matching failure (cli.md, User arguments); the first
    /// that matches applies.
    rewrites: RefCell<Vec<DetailRewrite>>,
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
            rewrites: RefCell::new(Vec::new()),
        })
    }

    /// Writes `rewrite.detail` on a failure response of this run that matches it, unless a
    /// rewrite added before matches too (cli.md, User arguments: FR-CLI-019, FR-ACC-025).
    pub fn rewrite_failure_detail(&self, rewrite: DetailRewrite) {
        self.rewrites.borrow_mut().push(rewrite);
    }

    /// The tag ids of `tags`, in order (cli.md, Tag arguments; C17, FR-CLI-014, FR-CLI-015): an
    /// id as it is; written forms resolved from `GET /projects/{project}/tags`, read by pages
    /// of 200 until every written form matched or the listing ends. Without a written form no
    /// request is sent. A failed listing is printed and its exit code returned as `Err`.
    ///
    /// Errors: a written form that matches no tag of the project (exit 5, local `NOT_FOUND`,
    /// FR-CLI-015), the command's request then not being sent; those of
    /// [`Context::authorised`].
    pub fn resolve_tags(
        &self,
        project: &str,
        tags: &[TagArg],
    ) -> Result<Result<Vec<u16>, Exit>, CliError> {
        let mut wanted: Vec<&str> = Vec::new();
        for tag in tags {
            if let TagArg::Written(text) = tag
                && !wanted.contains(&text.as_str())
            {
                wanted.push(text);
            }
        }
        let mut found: Vec<(String, u16)> = Vec::new();
        // The scoped forms `name::value` of a wanted text that is a scoped tag's name alone,
        // named by the failure when that text matches no tag.
        let mut scoped: Vec<String> = Vec::new();
        let mut offset: Option<u64> = None;
        while !wanted.iter().all(|w| found.iter().any(|(f, _)| f == w)) {
            let request = ApiRequest::get(&["projects", project, "tags"])
                .query("limit", TAG_PAGE)
                .query_opt("offset", offset);
            let page = match self.authorised(|api, bearer| {
                let response = api.send(&request, bearer)?;
                Ok(if Exit::from_http(response.status) == Exit::Success {
                    Sent::Done(response)
                } else {
                    Sent::Failed(response)
                })
            })? {
                Ok(response) => tag_page(&response.body)?,
                Err(exit) => return Ok(Err(exit)),
            };
            for tag in page.items {
                let written = match &tag.value {
                    Some(value) => format!("{}::{value}", tag.name),
                    None => tag.name.clone(),
                };
                if wanted.contains(&written.as_str()) {
                    found.push((written, tag.id));
                } else if tag.value.is_some() && wanted.contains(&tag.name.as_str()) {
                    scoped.push(written);
                }
            }
            offset = next_tag_offset(offset, page.total);
            if offset.is_none() {
                break;
            }
        }
        let unmatched: Vec<&str> = wanted
            .iter()
            .copied()
            .filter(|w| !found.iter().any(|(f, _)| f == w))
            .collect();
        if !unmatched.is_empty() {
            return Err(CliError::new(
                ErrorCode::NotFound,
                tag_not_found_detail(project, &unmatched, &scoped),
            ));
        }
        Ok(Ok(tags
            .iter()
            .map(|tag| match tag {
                TagArg::Id(id) => *id,
                TagArg::Written(text) => found
                    .iter()
                    .find(|(f, _)| f == text)
                    .map_or(0, |(_, id)| *id),
            })
            .collect()))
    }

    /// The written forms of the tags `ids`, for the tag filter options, which send a written
    /// form (cli.md, Tag arguments, Filter direction): the project's tag list is read page by
    /// page until every id has matched or the list ends. An id of no tag fails with the local
    /// `NOT_FOUND` (exit 5), whose detail names `planner tag list`. `Ok(Err(exit))` when a tag
    /// listing request fails, its failure already reported.
    ///
    /// Errors: a local failure of a tag listing request, or the local `NOT_FOUND`.
    pub fn resolve_tag_written_forms(
        &self,
        project: &str,
        ids: &[u16],
    ) -> Result<Result<BTreeMap<u16, String>, Exit>, CliError> {
        let mut found: BTreeMap<u16, String> = BTreeMap::new();
        let mut offset: Option<u64> = None;
        while !ids.iter().all(|id| found.contains_key(id)) {
            let request = ApiRequest::get(&["projects", project, "tags"])
                .query("limit", TAG_PAGE)
                .query_opt("offset", offset);
            let page = match self.authorised(|api, bearer| {
                let response = api.send(&request, bearer)?;
                Ok(if Exit::from_http(response.status) == Exit::Success {
                    Sent::Done(response)
                } else {
                    Sent::Failed(response)
                })
            })? {
                Ok(response) => tag_page(&response.body)?,
                Err(exit) => return Ok(Err(exit)),
            };
            for tag in page.items {
                if ids.contains(&tag.id) {
                    let written = match &tag.value {
                        Some(value) => format!("{}::{value}", tag.name),
                        None => tag.name.clone(),
                    };
                    found.insert(tag.id, written);
                }
            }
            offset = next_tag_offset(offset, page.total);
            if offset.is_none() {
                break;
            }
        }
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| !found.contains_key(id))
            .map(u16::to_string)
            .collect();
        if !missing.is_empty() {
            return Err(CliError::new(
                ErrorCode::NotFound,
                format!(
                    "no tag of project {project} has the id {}; planner tag list --project \
                     {project} lists the project's tags with their ids",
                    missing.join(", ")
                ),
            ));
        }
        Ok(Ok(found))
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
        Ok(self.credential_of(EnvCredential::from_env()?))
    }

    /// The credential of `auth status`: as [`Context::credential`], except that a malformed
    /// `PLANNER_DEVICE_ID` beside `PLANNER_TOKEN` is returned as `Err(<the value given>)`, to
    /// be reported, not raised (cli.md, `auth status`; FR-AUTH-064).
    ///
    /// Errors: those of [`StatusEnv::from_env`] (exit 8).
    pub fn status_credential(&self) -> Result<Result<Credential, String>, CliError> {
        Ok(match StatusEnv::from_env()? {
            StatusEnv::DeviceIdInvalid { device_id } => Err(device_id),
            StatusEnv::Credential(env) => Ok(self.credential_of(env)),
        })
    }

    /// The credential of `env`, else the stored `login` token.
    fn credential_of(&self, env: EnvCredential) -> Credential {
        match env {
            EnvCredential::Setup { token, device_id } => Credential::Setup { token, device_id },
            EnvCredential::NotSetupToken { device_id } => Credential::NotSetupToken { device_id },
            EnvCredential::None => match self.login.borrow().clone() {
                Some(tokens) => Credential::Login(tokens),
                None => Credential::None,
            },
        }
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
                        &self.rewrites.borrow(),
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
                    &self.rewrites.borrow(),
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

/// The page size of the tag listing read to resolve tag written forms (cli.md, Tag
/// arguments).
const TAG_PAGE: u32 = 200;

/// The offset of the page of the tag listing after the one at `offset` (`None`: the first), or
/// `None` when that page reached `total` (cli.md, Tag arguments, Resolution).
fn next_tag_offset(offset: Option<u64>, total: u32) -> Option<u64> {
    let next = offset.unwrap_or(0) + u64::from(TAG_PAGE);
    (next < u64::from(total)).then_some(next)
}

/// A page of the tag listing.
fn tag_page(body: &[u8]) -> Result<Page<Tag>, CliError> {
    serde_json::from_slice(body).map_err(|e| {
        CliError::new(
            ErrorCode::Network,
            format!("the tag listing of the server is not a page of tags: {e}"),
        )
    })
}

/// The `detail` of a tag written form that matches no tag (cli.md, Tag arguments; FR-CLI-015):
/// the `unmatched` forms, then, for a form that is only the name of scoped tags, those tags'
/// written forms (`scoped`, `name::value`), so that the agent can write one of them.
fn tag_not_found_detail(project: &str, unmatched: &[&str], scoped: &[String]) -> String {
    let mut detail = format!(
        "No tag of project {project} is written {}; run planner tag list --project {project} \
         for the valid tags.",
        unmatched.join(", ")
    );
    for name in unmatched {
        let mut forms: Vec<&str> = scoped
            .iter()
            .map(String::as_str)
            .filter(|form| form.split_once("::").is_some_and(|(n, _)| n == *name))
            .collect();
        if forms.is_empty() {
            continue;
        }
        forms.sort_unstable();
        forms.dedup();
        let _ = write!(
            detail,
            " {name} is the name of scoped tags only; write one of: {}.",
            forms.join(", ")
        );
    }
    detail
}

/// The `detail` of the `TOKEN_INVALID` failure of a `PLANNER_TOKEN` that is not a well-formed
/// setup token (FR-AUTH-045).
pub const NOT_A_SETUP_TOKEN: &str = "PLANNER_TOKEN is not a well-formed setup token (expected \
     plnr_st_…); run planner auth setup-token for one, then set PLANNER_TOKEN and \
     PLANNER_DEVICE_ID to its token and device_id.";

/// The `TOKEN_INVALID` failure of a `PLANNER_TOKEN` that is not a setup token (FR-AUTH-045).
fn not_a_setup_token() -> CliError {
    CliError::new(ErrorCode::TokenInvalid, NOT_A_SETUP_TOKEN)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A scoped tag written without its value: the not-found detail lists its scoped forms
    /// (FR-CLI-015).
    #[test]
    fn fr_cli_015_scoped_name_alone_lists_its_scoped_forms() {
        let scoped = vec![
            "ht2prio::low".to_owned(),
            "ht2prio::high".to_owned(),
            "other::x".to_owned(),
        ];
        let detail = tag_not_found_detail("p1", &["ht2prio", "nosuch"], &scoped);
        assert_eq!(
            detail,
            "No tag of project p1 is written ht2prio, nosuch; run planner tag list --project p1 \
             for the valid tags. ht2prio is the name of scoped tags only; write one of: \
             ht2prio::high, ht2prio::low."
        );
        assert_eq!(
            tag_not_found_detail("p1", &["nosuch"], &[]),
            "No tag of project p1 is written nosuch; run planner tag list --project p1 for the \
             valid tags."
        );
    }

    /// A malformed setup token is named as such, with the expected prefix.
    #[test]
    fn not_a_setup_token_names_the_expected_form() {
        assert!(NOT_A_SETUP_TOKEN.contains("not a well-formed setup token (expected plnr_st_…)"));
        let scrubbed = output::scrub(NOT_A_SETUP_TOKEN.as_bytes());
        assert_eq!(
            &*scrubbed,
            NOT_A_SETUP_TOKEN.as_bytes(),
            "the prefix is no secret"
        );
    }
}

/// Helpers of the request-building tests of the noun modules.
#[cfg(test)]
pub mod testing {
    use reqwest::Url;

    use super::Command;
    use crate::client::{ApiRequest, request_url};

    /// Parses `planner <args…>` as the binary does.
    pub fn parse(args: &[&str]) -> Result<Command, clap::Error> {
        crate::try_parse_from(args.iter().copied()).map(|cli| cli.command)
    }

    /// The `/api/v1` requests a parsed command sends, its tag arguments taken as resolved:
    /// none for a local command and for the `auth` commands, whose requests are their own.
    pub fn requests_of(command: Command) -> Vec<ApiRequest> {
        let one = |r: Result<ApiRequest, crate::output::CliError>| vec![r.expect("request")];
        match command {
            Command::Project(c) => one(super::project::request(c)),
            Command::Member(c) => one(super::member::request(c)),
            Command::Wi(c) => one(super::wi::request(c, &[12])),
            Command::Comment(c) => one(super::comment::request(c)),
            Command::Tag(c) => one(super::tag::request(c, Some(12))),
            Command::Sprint(c) => one(super::sprint::request(c)),
            Command::Release(c) => one(super::release::request(c)),
            Command::Board(c) => one(super::board::request(c, vec![12])),
            Command::Gantt(c) => vec![super::gantt::request(c)],
            Command::Audit(c) => vec![super::audit::request(c)],
            Command::User(c) => vec![super::user::request(c)],
            Command::Auth(_) | Command::DeviceId(_) | Command::Config(_) | Command::Schema(_) => {
                Vec::new()
            }
        }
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
