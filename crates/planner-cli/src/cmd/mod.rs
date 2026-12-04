//! One module per noun of the command map (docs/technical-spec/cli.md#command-map).
//!
//! Each noun module declares its verbs as a clap `Subcommand` enum and a `run` function that
//! takes the parsed verb and a [`Context`], and returns the exit code of a printed outcome or
//! a [`CliError`] (printed by `main` through `output`).

mod args;
pub mod audit;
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

use std::path::Path;

use clap::Subcommand;
use serde_json::json;

use crate::client::{ApiClient, ApiRequest};
use crate::config::{ConfigStore, DeviceId, Settings};
use crate::exit::Exit;
use crate::output::{self, CliError};

/// The nouns of `planner <noun> <verb>` (C2).
#[derive(Debug, Subcommand)]
pub enum Command {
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
    /// Local configuration: server URL and token.
    #[command(subcommand)]
    Config(config::ConfigCommand),
}

/// Runs a parsed command.
pub fn run(command: Command) -> Result<Exit, CliError> {
    match command {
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
    }
}

/// Everything a command needs at run time: the configuration file, the effective settings
/// and the `DEVICE-ID`.
///
/// Loading it ensures the `DEVICE-ID` exists (FR-AUTH-012). Commands that need neither
/// configuration nor credentials (`planner schema`) do not load it.
pub struct Context {
    store: ConfigStore,
    settings: Settings,
    device_id: DeviceId,
}

impl Context {
    /// Opens the configuration file, generates and saves the `DEVICE-ID` when absent, and
    /// applies the environment overrides.
    pub fn load() -> Result<Self, CliError> {
        let mut store = ConfigStore::open()?;
        let device_id = store.ensure_device_id()?;
        let settings = Settings::resolve(&store)?;
        Ok(Self {
            store,
            settings,
            device_id,
        })
    }

    /// The `DEVICE-ID` of this device.
    #[must_use]
    pub fn device_id(&self) -> &DeviceId {
        &self.device_id
    }

    /// The effective settings (file values with the environment overrides).
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The configuration file, for the local `config` commands.
    pub fn store_mut(&mut self) -> &mut ConfigStore {
        &mut self.store
    }

    /// The WEB API client, built from the effective settings: checks the server URL policy
    /// and that a token is configured.
    pub fn client(&self) -> Result<ApiClient, CliError> {
        ApiClient::new(&self.settings, &self.device_id)
    }

    /// Sends `request` and prints the outcome: on 2xx the body unchanged on stdout, otherwise
    /// the problem on stderr; returns the exit code of the status.
    pub fn call(&self, request: &ApiRequest) -> Result<Exit, CliError> {
        let response = self.client()?.send(request)?;
        output::emit_api_response(response.status, &response.body)
    }

    /// Sends `request` for a binary resource (the user photo): on 2xx streams the body into
    /// `dest` and prints `{"path": "<dest>"}`; otherwise prints the problem.
    pub fn download(&self, request: &ApiRequest, dest: &Path) -> Result<Exit, CliError> {
        match self.client()?.download(request, dest)? {
            None => output::print_json(&json!({ "path": dest.to_string_lossy() })),
            Some(response) => output::emit_api_response(response.status, &response.body),
        }
    }
}
