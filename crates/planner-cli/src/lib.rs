//! `planner`: the AI-agent-oriented CLI, client of the planner WEB API (`/api/v1`).
//!
//! Not layered (LA18); depends on `planner-api-types` only among planner crates.
//!
//! The crate is a library with a thin binary (`src/main.rs`), so that the local logic is unit
//! tested with `cargo test -p planner-cli --lib` and the end-to-end tests can walk the parser
//! ([`command`]). The library is not a public API: only the binary and the tests use it.

/// The sentence that tells how to trust a server certificate issued by a private certificate
/// authority (cli.md, Help content; FR-CLI-016, FR-CLI-017), as a literal for `concat!` and the
/// clap attributes of `planner --help`, `config set-server --help` and `auth login --help`.
macro_rules! private_ca {
    () => {
        "To trust a server certificate issued by a private certificate authority, set \
         SSL_CERT_FILE to a PEM file holding that authority's certificate (or SSL_CERT_DIR to a \
         directory of them); while either is set, the system certificate store is not used."
    };
}

/// What the help of every bulk operation says (FR-CLI-026), as a literal for `concat!`.
macro_rules! bulk_rules {
    () => {
        "Work Items are changed one by one, at most {bulk-items-max} of them, so that some can be \
         changed while others are refused. One for which everything asked is already so is \
         accepted and stays unchanged; one that does not exist is refused on its own.\n\
         \n\
         Every Work Item accepted: exit 0, the result on stdout: outcome (all), changed, unchanged, \
         replaced_tags, refused ([]). At least one refused: exit 9, on stderr the failure object \
         `WORK_ITEMS_REFUSED` with the same result: outcome is some (those in changed stay changed) \
         or none (nothing changed), and refused gives for each its id, code, requirement, detail and \
         the data that the refusal names. A failure of the server in the middle (exit 7) says in \
         bulk_progress what was done; without an answer, the detail says that it is not known \
         whether the changes were applied. A refusal of the whole operation has the exit code of \
         its class, and nothing changed."
    };
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod acl_windows;
mod client;
mod cmd;
mod config;
pub mod exit;
mod limits;
mod login;
mod output;
mod schema;
mod utc;

use std::any::TypeId;

use clap::{ColorChoice, CommandFactory, FromArgMatches, Parser};

use crate::exit::Exit;

/// The text after the top-level help (cli.md, Help content; C19, FR-CLI-016): exit codes,
/// environment variables, files and the private-CA sentence.
const AFTER_HELP: &str = concat!(
    "Run `planner schema` for every command, argument, output shape and error code as one JSON \
     document (`planner schema <group> [<subcommand>]` for one part). Log in once with \
     `planner auth login`. Who am I: `planner auth status` shows the server, the DEVICE-ID, \
     the logged-in user and the token's expiry.\n",
    "\n",
    "Exit codes:\n",
    "  0  Success: 2xx\n",
    "  2  Usage: invalid arguments, or the server refused the input (parse error; server URL \
     that does not parse; 400, 413, 422, any other 4xx)\n",
    "  3  Authentication: 401; no token configured; token endpoint invalid_grant or \
     invalid_client; login refused, timed out or superseded\n",
    "  4  Permission: 403\n",
    "  5  Not found: 404 (IDN_NO_PHOTO included); a tag id of a filter option that matches no tag (local NOT_FOUND)\n",
    "  6  Business rule or conflict: 409\n",
    "  7  Network or server: connection failure, timeout, 408, 429, 5xx, 1xx, 3xx, any other \
     status\n",
    "  8  Local failure: configuration unreadable or invalid, no server URL configured, file \
     permissions too open or not settable, local I/O error\n",
    "  9  Work Items refused: a bulk operation (wi bulk-edit, sprint or release assign and \
     unassign) refused at least one Work Item; the others are done: read outcome, changed, \
     unchanged and refused on stderr\n",
    "\n",
    "Environment:\n",
    "  PLANNER_SERVER_URL  Server URL; replaces the one saved by `planner config set-server`\n",
    "  PLANNER_TOKEN  Setup token (plnr_st_...) used instead of the stored login token, which is \
     then ignored and never refreshed; needs PLANNER_DEVICE_ID\n",
    "  PLANNER_DEVICE_ID  The DEVICE-ID of the setup token in PLANNER_TOKEN; ignored without \
     PLANNER_TOKEN\n",
    "  SSL_CERT_FILE  PEM file of the trusted server certificate roots; replaces the system \
     certificate store\n",
    "  SSL_CERT_DIR  Directories of trusted server certificate roots; replaces the system \
     certificate store\n",
    "  HTTPS_PROXY, HTTP_PROXY, ALL_PROXY, NO_PROXY (or https_proxy, http_proxy, all_proxy, \
     no_proxy)  Proxy for the requests, and the hosts reached without it\n",
    "  XDG_CONFIG_HOME, HOME  Where the configuration directory is (see Files); XDG_CONFIG_HOME \
     is read on Linux only\n",
    "  DISPLAY, WAYLAND_DISPLAY, SSH_CONNECTION, SSH_TTY  Read on Linux only: `planner auth \
     login` opens a browser only when DISPLAY or WAYLAND_DISPLAY is set and neither \
     SSH_CONNECTION nor SSH_TTY is set. On macOS it opens no browser for now: open the url of \
     the login_url line (stderr) yourself, then paste the login code on standard input\n",
    "\n",
    "Files:\n",
    "  Linux: $XDG_CONFIG_HOME/planner/config.toml, else $HOME/.config/planner/config.toml\n",
    "  macOS: $HOME/Library/Application Support/planner/config.toml\n",
    "  The file holds the server URL, this device's DEVICE-ID and the login token, readable by its owner only; \
     config.lock beside it serialises writes\n",
    "\n",
    "Private CA:\n",
    "  ",
    private_ca!(),
);

/// planner CLI: JSON-only client of the planner WEB API, designed for AI agents.
#[derive(Debug, Parser)]
#[command(
    name = "planner",
    version,
    about,
    after_help = AFTER_HELP,
    color = ColorChoice::Never
)]
struct Cli {
    #[command(subcommand)]
    command: cmd::Command,
}

/// Parses the process command line and runs the command; every failure goes through
/// `output`. Returns the exit code (cli.md, Exit codes).
#[must_use]
pub fn run() -> Exit {
    let cli = match command()
        .try_get_matches()
        .and_then(|matches| Cli::from_arg_matches(&matches))
    {
        Ok(cli) => cli,
        Err(e) => {
            // The leading arguments name the help a usage failure points to (NFR-USE-003); a
            // non-UTF-8 argument is only read here, lossily, never parsed this way.
            let rest: Vec<String> = std::env::args_os()
                .skip(1)
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            return output::emit_clap_error(&e, &rest, &command());
        }
    };
    cmd::run(cli.command).unwrap_or_else(|e| output::emit_error(&e))
}

/// The clap definition of the command line, the one `run` parses and `planner schema`
/// describes, every numeric argument accepting a negative value as its value, which the server
/// refuses, and its help showing the limits of `planner-api-types`.
#[must_use]
pub fn command() -> clap::Command {
    repeatable_wi_usage(negative_numbers_are_values(limits::fill_help(
        Cli::command(),
    )))
}

/// The commands of a group in their order, each with its usage line when it is not that of clap.
type Usages = Vec<(String, Option<String>)>;

/// `root` with the usage line of every command whose `--wi` is repeatable (`wi bulk-edit`,
/// `sprint`/`release` `assign`/`unassign`, `board reorder`) showing `--wi <ID>...` (NFR-USE-003): clap writes one
/// `<ID>` for an option that takes one value per occurrence, which, followed by the positional
/// `<ID>`, reads as one `--wi` taking two values. The line is clap's own, with only that
/// change.
fn repeatable_wi_usage(mut root: clap::Command) -> clap::Command {
    let mut built = root.clone();
    built.build();
    // Every command, not only those to change: `mut_subcommand` moves the one it changes to the end
    // of the list, so changing all of them in their order keeps it.
    let mut groups: Vec<(String, Usages)> = Vec::new();
    for group in built
        .get_subcommands_mut()
        .filter(|g| g.get_name() != "help")
    {
        let mut commands = Vec::new();
        for sub in group
            .get_subcommands_mut()
            .filter(|s| s.get_name() != "help")
        {
            let repeatable = sub.get_arguments().any(|arg| {
                arg.get_long() == Some("wi") && matches!(arg.get_action(), clap::ArgAction::Append)
            });
            let usage = repeatable.then(|| {
                let rendered = sub.render_usage().to_string();
                rendered
                    .strip_prefix("Usage: ")
                    .unwrap_or(&rendered)
                    .replacen("--wi <ID>", "--wi <ID>...", 1)
            });
            commands.push((sub.get_name().to_owned(), usage));
        }
        groups.push((group.get_name().to_owned(), commands));
    }
    for (group, commands) in groups {
        root = root.mut_subcommand(group, |group| {
            commands.into_iter().fold(group, |group, (name, usage)| {
                group.mut_subcommand(name, |command| match usage {
                    Some(usage) => command.override_usage(usage),
                    None => command,
                })
            })
        });
    }
    root
}

/// Parses `planner <args…>` (`args` without the program name) as `run` does, for the tests, which
/// build the command once.
#[cfg(test)]
fn try_parse_from<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<Cli, clap::Error> {
    static COMMAND: std::sync::LazyLock<clap::Command> = std::sync::LazyLock::new(command);
    COMMAND
        .clone()
        .try_get_matches_from(std::iter::once("planner").chain(args))
        .and_then(|matches| Cli::from_arg_matches(&matches))
}

/// Whether `arg` takes a number (an id, alone or among other designations, a page size, an offset
/// or a WIP limit).
fn takes_a_number(arg: &clap::Arg) -> bool {
    use cmd::designators as d;
    let parser = arg.get_value_parser().type_id();
    [
        TypeId::of::<d::Id16>(),
        TypeId::of::<d::Id32>(),
        TypeId::of::<d::PageLimit>(),
        TypeId::of::<d::CardLimit>(),
        TypeId::of::<d::PageOffset>(),
        TypeId::of::<d::WipLimit>(),
        TypeId::of::<d::TagArg>(),
        TypeId::of::<d::UserArg>(),
        TypeId::of::<d::FilterUser>(),
        TypeId::of::<d::FilterTag>(),
        TypeId::of::<d::FilterSprint>(),
        TypeId::of::<d::FilterRelease>(),
        TypeId::of::<d::FilterParent>(),
    ]
    .into_iter()
    .any(|t| parser == t)
}

/// `command` and its subcommands with `allow_negative_numbers` on every argument that takes a
/// number, positional or option (NFR-USE-003): `--offset -1` or `wi show -1` is then sent, and the
/// server refuses it, instead of clap's "unexpected argument '-1'".
fn negative_numbers_are_values(mut command: clap::Command) -> clap::Command {
    let numeric: Vec<clap::Id> = command
        .get_arguments()
        .filter(|arg| takes_a_number(arg))
        .map(|arg| arg.get_id().clone())
        .collect();
    for id in numeric {
        command = command.mut_arg(id, |arg| arg.allow_negative_numbers(true));
    }
    let subcommands: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .collect();
    for name in subcommands {
        command = command.mut_subcommand(name, negative_numbers_are_values);
    }
    command
}
