//! The CLI contract: schema, JSON streams, exit codes, device binding, overrides and
//! configuration permissions (testing.md T3, T8, End-to-end CLI tests; cli.md; FR-AUTH-010).
//!
//! * `local`: needs no server and no database; runs on Linux, macOS and Windows (T8). A loopback
//!   [`FakeServer`] answers canned statuses, so every exit code 0, 2–8 is produced here.
//! * `e2e`: against the real `planner-server` (Linux and macOS, T8); skipped by the filter
//!   `--skip e2e::`.

mod support;

use serde_json::{Value, json};
use support::{
    Canned, FUTURE, FakeServer, Outcome, Sandbox, UNKNOWN_ACCESS, UNKNOWN_REFRESH, closed_url,
    setup_env,
};

/// The access credential of the stored `login` token of the local tests.
const TOKEN: &str = "plnr_at_bG9jYWwtY29udHJhY3QtdGVzdC10b2tlbi0wMDAwMDA";
/// Its refresh credential.
const REFRESH: &str = "plnr_rt_bG9jYWwtY29udHJhY3QtdGVzdC10b2tlbi0wMDAwMDA";
/// A setup token for `PLANNER_TOKEN`.
const SETUP: &str = "plnr_st_bG9jYWwtY29udHJhY3QtdGVzdC10b2tlbi0wMDAwMDA";
/// The `DEVICE-ID` of [`SETUP`], for `PLANNER_DEVICE_ID`.
const SETUP_DEVICE: &str = "SetupTokenDeviceId000001";

fn is_device_id(text: &str) -> bool {
    text.len() == 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `planner <args>` with no configuration at all (commands that load none).
fn bare(args: &[&str]) -> Outcome {
    let scratch = support::Scratch::new("bare");
    let sandbox_free = Sandbox::new();
    // Commands below never read the configuration; on Windows outside CI no sandbox exists,
    // and the real directory is not touched by them.
    let mut command = match &sandbox_free {
        Some(sandbox) => sandbox.command(),
        None => assert_cmd::Command::new(env!("CARGO_BIN_EXE_planner")),
    };
    let output = command
        .args(args)
        .current_dir(scratch.path())
        .output()
        .expect("run planner");
    Outcome {
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        code: output.status.code().expect("exit code"),
        stdout: String::from_utf8(output.stdout).expect("UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("UTF-8"),
    }
}

mod local {
    use std::collections::BTreeMap;

    use clap::ArgAction;

    use super::*;

    /// One argument as the parser defines it.
    #[derive(Debug, PartialEq, Eq)]
    #[allow(
        clippy::struct_excessive_bools,
        reason = "the schema's boolean members"
    )]
    struct ParsedArg {
        required: bool,
        repeatable: bool,
        flag: bool,
        positional: bool,
        default: Option<String>,
        values: Vec<String>,
    }

    /// Every leaf command of the parser, by path, with its arguments by name.
    fn walk() -> BTreeMap<Vec<String>, BTreeMap<String, ParsedArg>> {
        fn visit(
            command: &clap::Command,
            path: &mut Vec<String>,
            out: &mut BTreeMap<Vec<String>, BTreeMap<String, ParsedArg>>,
        ) {
            for sub in command.get_subcommands() {
                if sub.get_name() == "help" {
                    continue;
                }
                path.push(sub.get_name().to_owned());
                if sub.has_subcommands() {
                    visit(sub, path, out);
                } else {
                    let args = sub
                        .get_arguments()
                        .filter(|a| !matches!(a.get_id().as_str(), "help" | "version"))
                        .map(|a| {
                            let name = a.get_long().map_or_else(
                                || a.get_id().as_str().to_owned(),
                                |l| format!("--{l}"),
                            );
                            let flag = matches!(a.get_action(), ArgAction::SetTrue);
                            let parsed = ParsedArg {
                                required: a.is_required_set(),
                                repeatable: matches!(a.get_action(), ArgAction::Append),
                                flag,
                                positional: a.is_positional(),
                                default: (!flag)
                                    .then(|| a.get_default_values().first())
                                    .flatten()
                                    .map(|d| d.to_string_lossy().into_owned()),
                                values: a
                                    .get_possible_values()
                                    .iter()
                                    .map(|v| v.get_name().to_owned())
                                    .collect(),
                            };
                            (name, parsed)
                        })
                        .collect();
                    out.insert(path.clone(), args);
                }
                path.pop();
            }
        }
        let mut root = planner_cli::command();
        root.build();
        let mut out = BTreeMap::new();
        visit(&root, &mut Vec::new(), &mut out);
        out
    }

    /// The schema's commands, in the same form as [`walk`].
    fn schema_commands(doc: &Value) -> BTreeMap<Vec<String>, BTreeMap<String, ParsedArg>> {
        doc["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|c| {
                let path: Vec<String> = c["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .map(|s| s.as_str().expect("segment").to_owned())
                    .collect();
                let args = c["arguments"]
                    .as_array()
                    .expect("arguments")
                    .iter()
                    .map(|a| {
                        let default = match &a["default"] {
                            Value::Null => None,
                            Value::String(s) => Some(s.clone()),
                            other => Some(other.to_string()),
                        };
                        let values = a["values"].as_array().map_or_else(Vec::new, |v| {
                            v.iter()
                                .map(|x| x["value"].as_str().expect("value").to_owned())
                                .collect()
                        });
                        let parsed = ParsedArg {
                            required: a["required"].as_bool().expect("required"),
                            repeatable: a["repeatable"].as_bool().expect("repeatable"),
                            flag: a["type"] == "flag",
                            positional: a["positional"].as_bool().expect("positional"),
                            default,
                            values,
                        };
                        (a["name"].as_str().expect("name").to_owned(), parsed)
                    })
                    .collect();
                (path, args)
            })
            .collect()
    }

    /// cli.md, Output: every local `code` and its exit code.
    const LOCAL_CODES: [(&str, u64); 19] = [
        ("USAGE", 2),
        ("INSECURE_URL", 2),
        ("TOKEN_MISSING", 3),
        ("TOKEN_INVALID", 3),
        ("DEVICE_ID_MISSING", 8),
        ("DEVICE_ID_INVALID", 8),
        ("LOGIN_REFUSED", 3),
        ("LOGIN_TIMEOUT", 3),
        ("LOGIN_SUPERSEDED", 3),
        ("LOGIN_REQUEST_INVALID", 2),
        ("LOGIN_CODE_MALFORMED", 2),
        ("LOGIN_STATE_MISMATCH", 2),
        ("LOGIN_NOT_PENDING", 2),
        ("NETWORK", 7),
        ("CONFIG_UNREADABLE", 8),
        ("CONFIG_PERMISSIONS", 8),
        ("IO_ERROR", 8),
        ("SERVER_URL_MISSING", 8),
        ("NOT_FOUND", 5),
    ];

    /// cli.md, Help and schema: `planner schema` lists exactly the commands and arguments the
    /// parser defines, needs no configuration, and every command line built from it parses.
    #[test]
    fn schema_lists_exactly_what_clap_parses() {
        let out = bare(&["schema"]);
        let doc = out.success();
        assert_eq!(doc["name"], "planner");
        assert_eq!(doc["version"], env!("CARGO_PKG_VERSION"));
        let mut parsed = walk();
        let described = schema_commands(&doc);
        assert_eq!(
            parsed.keys().collect::<Vec<_>>(),
            described.keys().collect::<Vec<_>>(),
            "command paths"
        );
        // The CLI sends only the paging options given, so clap holds no default for them and the
        // schema states the server's (cli.md, Command map; web-api.md W3).
        for (path, args) in &mut parsed {
            if !args.contains_key("--offset") {
                continue;
            }
            for (name, default) in [("--limit", "50"), ("--offset", "0"), ("--order", "asc")] {
                if let Some(arg) = args.get_mut(name) {
                    assert_eq!(arg.default, None, "{path:?} {name}");
                    arg.default = Some(default.to_owned());
                }
            }
        }
        assert_eq!(parsed, described);

        // Every exit code and local code is described.
        let exits: Vec<u64> = doc["exit_codes"]
            .as_array()
            .expect("exit codes")
            .iter()
            .map(|e| e["code"].as_u64().expect("code"))
            .collect();
        assert_eq!(exits, [0, 2, 3, 4, 5, 6, 7, 8]);
        let locals: BTreeMap<&str, u64> = doc["local_codes"]
            .as_array()
            .expect("local codes")
            .iter()
            .map(|c| {
                (
                    c["code"].as_str().expect("code"),
                    c["exit"].as_u64().expect("exit"),
                )
            })
            .collect();
        let expected: BTreeMap<&str, u64> = LOCAL_CODES.into_iter().collect();
        assert_eq!(locals, expected);

        // A minimal command line built from the schema alone parses: required arguments and
        // one member of each exactly-one group.
        for command in doc["commands"].as_array().expect("commands") {
            let mut line: Vec<String> = vec!["planner".to_owned()];
            line.extend(
                command["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .map(|s| s.as_str().expect("segment").to_owned()),
            );
            let mut wanted: Vec<&Value> = command["arguments"]
                .as_array()
                .expect("arguments")
                .iter()
                .filter(|a| a["required"] == true)
                .collect();
            for group in command["groups"].as_array().expect("groups") {
                if group["rule"] == "exactly_one" {
                    let first = &group["arguments"][0];
                    let arg = command["arguments"]
                        .as_array()
                        .expect("arguments")
                        .iter()
                        .find(|a| a["name"] == *first)
                        .expect("group member is an argument");
                    wanted.push(arg);
                }
            }
            for arg in wanted {
                let value = match arg["type"].as_str().expect("type") {
                    "integer" => "1".to_owned(),
                    "enum" => arg["values"][0]["value"]
                        .as_str()
                        .expect("value")
                        .to_owned(),
                    "flag" => String::new(),
                    _ => "x".to_owned(),
                };
                let name = arg["name"].as_str().expect("name");
                if arg["positional"] == true {
                    line.push(value);
                } else {
                    line.push(name.to_owned());
                    if arg["type"] != "flag" {
                        line.push(value);
                    }
                }
            }
            planner_cli::command()
                .try_get_matches_from(&line)
                .unwrap_or_else(|e| panic!("{line:?} does not parse: {e}"));
            // An argument the schema does not list is refused.
            let mut extra = line.clone();
            extra.push("--not-in-the-schema".to_owned());
            assert!(planner_cli::command().try_get_matches_from(&extra).is_err());
        }
    }

    /// The schema never holds a configured token (cli.md, Secrets).
    #[test]
    fn schema_holds_no_token() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let out = sandbox.run_with(&["schema"], &setup_env(SETUP, SETUP_DEVICE), None);
        out.success();
        assert!(!out.stdout.contains(SETUP));
    }

    /// `--version` is JSON on stdout, exit 0 (cli.md, Help and schema).
    #[test]
    fn version_is_json() {
        let out = bare(&["--version"]);
        assert_eq!(
            out.success(),
            json!({ "version": env!("CARGO_PKG_VERSION") })
        );
    }

    /// `--help` is text on stdout, exit 0, on the root and on a command.
    #[test]
    fn help_is_text() {
        for args in [&["--help"][..], &["wi", "create", "--help"]] {
            let out = bare(args);
            assert_eq!(out.code, 0, "{out:#?}");
            assert!(out.stderr.is_empty(), "{out:#?}");
            assert!(out.stdout.contains("Usage:"), "{out:#?}");
            assert!(serde_json::from_str::<Value>(&out.stdout).is_err());
            assert!(!out.stdout.contains('\u{1b}'), "no colour: {out:#?}");
        }
    }

    /// Parse errors: exit 2, `USAGE`, the missing argument names in `detail` (C5, #133).
    #[test]
    fn parse_errors_are_usage_exit_2() {
        let out = bare(&["wi", "create", "--project", "p"]);
        let problem = out.local(2, "USAGE");
        let detail = problem["detail"].as_str().expect("detail");
        assert!(detail.contains("--kind"), "{detail}");
        assert!(detail.contains("--title"), "{detail}");
        assert!(!detail.contains("Usage:"), "{detail}");
        for args in [
            &["frobnicate"][..],
            &["wi"],
            &[],
            &["wi", "list", "--project", "p", "--limit", "many"],
            // web-api.md W3: --limit is 1 to 200, refused before any request.
            &["wi", "list", "--project", "p", "--limit", "0"],
            &[
                "board",
                "cards",
                "1",
                "--project",
                "p",
                "--column",
                "2",
                "--limit",
                "201",
            ],
            &["project", "list", "--limit", "201"],
            // FR-CLI-022, FR-PLT-024: no cursor option; --offset is digits only.
            &["project", "list", "--after", "1"],
            &["wi", "list", "--project", "p", "--after", "1"],
            &["wi", "list", "--project", "p", "--offset", "-1"],
            &["wi", "list", "--project", "p", "--offset", "x"],
            &["wi", "list", "--project", "p", "--offset", "1.5"],
            &[
                "wi",
                "create",
                "--project",
                "p",
                "--kind",
                "saga",
                "--title",
                "t",
                "--desc",
                "d",
            ],
            &[
                "board",
                "move",
                "--project",
                "p",
                "1",
                "--wi",
                "1",
                "--from",
                "1",
                "--to",
                "2",
                "--anchor",
                "3",
            ],
        ] {
            bare(args).local(2, "USAGE");
        }
    }

    /// NFR-USE-003 (cli.md, Usage failures, C20): a usage failure names the most specific
    /// help and lists the valid names of a command group or subcommand that does not exist.
    #[test]
    fn nfr_use_003_usage_failures_name_the_most_specific_help() {
        let detail = |args: &[&str]| {
            bare(args).local(2, "USAGE")["detail"]
                .as_str()
                .expect("detail")
                .to_owned()
        };
        let d = detail(&["wi", "create", "--project", "p"]);
        assert!(d.ends_with("; see planner wi create --help"), "{d}");
        let d = detail(&["wi", "nosuchverb"]);
        assert!(
            d.contains(
                "; valid subcommands of wi: list, show, create, update, assign, unassign, \
                 delete, close, reopen, tag, untag, block, unblock; see planner wi --help"
            ),
            "{d}"
        );
        let d = detail(&["nosuchgroup"]);
        assert!(
            d.contains("; valid command groups: auth, project, member, wi,"),
            "{d}"
        );
        assert!(d.ends_with("; see planner --help"), "{d}");
        let d = detail(&["wi"]);
        assert_eq!(d, "a subcommand is required; see planner wi --help");
        // A non-numeric id names what is expected and the listing command.
        let d = detail(&["wi", "show", "abc", "--project", "p"]);
        assert!(d.contains("expected a Work Item id"), "{d}");
        assert!(d.contains("planner wi list"), "{d}");
        assert!(d.ends_with("; see planner wi show --help"), "{d}");
        // A DATETIME_MS without the trailing Z is refused before any request.
        let d = detail(&[
            "wi",
            "update",
            "--project",
            "p",
            "3",
            "--starteddt",
            "2026-12-07T10:11:12",
        ]);
        assert!(d.contains("YYYY-MM-DDTHH:MM:SSZ"), "{d}");
    }

    /// FR-CLI-010…012 through the binary: a group, a command, and the usage failures.
    #[test]
    fn fr_cli_010_012_schema_filters_by_group_and_command() {
        let doc = bare(&["schema", "wi"]).success();
        let commands = doc["commands"].as_array().expect("commands");
        assert!(commands.len() > 1, "{commands:?}");
        assert!(commands.iter().all(|c| c["path"][0] == "wi"));
        let doc = bare(&["schema", "wi", "create"]).success();
        assert_eq!(doc["commands"].as_array().expect("commands").len(), 1);
        assert_eq!(doc["commands"][0]["path"], json!(["wi", "create"]));
        let out = bare(&["schema", "nosuchgroup"]);
        let detail = out.local(2, "USAGE")["detail"].as_str().unwrap().to_owned();
        assert!(detail.contains("valid command groups: "), "{detail}");
        let out = bare(&["schema", "wi", "nosuchverb"]);
        let detail = out.local(2, "USAGE")["detail"].as_str().unwrap().to_owned();
        assert!(
            detail.contains("valid subcommands of wi: list,"),
            "{detail}"
        );
    }

    /// FR-CLI-016, FR-CLI-017 (cli.md, Help content, C19): the top-level help states the exit
    /// codes, the environment, the files and the private-CA trust; `config set-server --help`
    /// and `auth login --help` state the private-CA trust.
    #[test]
    fn fr_cli_016_017_help_content() {
        const PRIVATE_CA: &str = "To trust a server certificate issued by a private \
             certificate authority, set SSL_CERT_FILE to a PEM file holding that authority's \
             certificate (or SSL_CERT_DIR to a directory of them); while either is set, the \
             system certificate store is not used.";
        // The platform-dependent text, the same on every system, one output line each.
        const PLATFORM_LINES: [&str; 5] = [
            "  XDG_CONFIG_HOME, HOME  Where the configuration directory is (see Files); \
             XDG_CONFIG_HOME is read on Linux only",
            "  DISPLAY, WAYLAND_DISPLAY, SSH_CONNECTION, SSH_TTY  Read on Linux only: `planner \
             auth login` opens a browser only when DISPLAY or WAYLAND_DISPLAY is set and neither \
             SSH_CONNECTION nor SSH_TTY is set. On macOS it opens no browser for now: open the \
             url of the login_url line (stderr) yourself, then paste the login code on standard \
             input",
            "  Linux: $XDG_CONFIG_HOME/planner/config.toml, else $HOME/.config/planner/config.toml",
            "  macOS: $HOME/Library/Application Support/planner/config.toml",
            "  The file holds the server URL, this device's DEVICE-ID and the login token, readable \
             by its owner only; config.lock beside it serialises writes",
        ];
        let top = bare(&["--help"]).stdout;
        for code in 2..=8 {
            assert!(top.contains(&format!("\n  {code}  ")), "exit {code}: {top}");
        }
        for needle in [
            "Exit codes:",
            "Environment:",
            "Files:",
            "Private CA:",
            "PLANNER_SERVER_URL",
            "PLANNER_TOKEN",
            "PLANNER_DEVICE_ID",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
            "HTTPS_PROXY",
            "NO_PROXY",
            "XDG_CONFIG_HOME",
            "WAYLAND_DISPLAY",
            "SSH_CONNECTION",
            "config.toml",
            "config.lock",
            PRIVATE_CA,
        ] {
            assert!(top.contains(needle), "{needle}: {top}");
        }
        for line in PLATFORM_LINES {
            assert!(top.lines().any(|l| l == line), "{line}: {top}");
        }
        for args in [
            &["config", "set-server", "--help"][..],
            &["auth", "login", "--help"],
        ] {
            let help = bare(args).stdout;
            assert!(help.contains(PRIVATE_CA), "{args:?}: {help}");
        }
    }

    /// The sandbox isolates the configuration: the file appears where the sandbox expects,
    /// owner-only on Unix (cli.md, Protection).
    #[test]
    fn device_id_is_generated_saved_and_reused() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let first = sandbox.device_id();
        assert!(is_device_id(&first), "{first}");
        assert!(
            sandbox.config_path().exists(),
            "the configuration is at {}",
            sandbox.config_path().display()
        );
        assert_eq!(sandbox.device_id(), first);
        // The DEVICE-ID has no environment override.
        let out = sandbox.run_with(
            &["device-id", "show"],
            &[("PLANNER_DEVICE_ID", "AAAAAAAAAAAAAAAAAAAAAAAA")],
            None,
        );
        assert_eq!(out.success()["device_id"], first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| {
                std::fs::metadata(p).expect("metadata").permissions().mode() & 0o7777
            };
            assert_eq!(mode(sandbox.config_path()), 0o600);
            assert_eq!(mode(sandbox.config_path().parent().expect("dir")), 0o700);
        }
    }

    /// `config set-server` saves the URL and prints it; no command accepts a credential
    /// entered by hand: `config set-token` does not exist (cli.md, Command map; FR-AUTH-045).
    #[test]
    fn config_set_server_saves_the_url_and_no_token_is_entered_by_hand() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let out = sandbox.run(&["config", "set-server", "https://planner.example.org"]);
        assert_eq!(
            out.success(),
            json!({ "server_url": "https://planner.example.org/" })
        );
        let text = std::fs::read_to_string(sandbox.config_path()).expect("config");
        assert!(text.contains("server_url = \"https://planner.example.org/\""));
        let out = sandbox.run_with(&["config", "set-token"], &[], Some(&format!("{TOKEN}\n")));
        out.local(2, "USAGE");
        assert!(!out.stderr.contains(TOKEN), "{out:#?}");
        let text = std::fs::read_to_string(sandbox.config_path()).expect("config");
        assert!(!text.contains(TOKEN), "{text}");
    }

    /// Exit 8 `SERVER_URL_MISSING`, exit 3 `TOKEN_MISSING` with the `planner auth login` hint
    /// (FR-AUTH-063), exit 7 `NETWORK`; `PLANNER_TOKEN` without `PLANNER_DEVICE_ID` (8
    /// `DEVICE_ID_MISSING`), with an invalid one (8 `DEVICE_ID_INVALID`), or holding no setup
    /// token (3 `TOKEN_INVALID`) (cli.md, Configuration and credentials, Missing values,
    /// Overrides; Exit codes).
    #[test]
    fn missing_values_and_unreachable_server() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        sandbox
            .run(&["project", "list"])
            .local(8, "SERVER_URL_MISSING");
        let url = closed_url();
        sandbox.run(&["config", "set-server", &url]).success();
        let problem = sandbox.run(&["project", "list"]).local(3, "TOKEN_MISSING");
        assert!(
            problem["detail"]
                .as_str()
                .is_some_and(|d| d.contains("run planner auth login ")),
            "{problem}"
        );
        let out = sandbox.run_with(&["project", "list"], &setup_env(SETUP, SETUP_DEVICE), None);
        out.local(7, "NETWORK");
        assert!(!out.stderr.contains(SETUP));
        let out = sandbox.run_with(&["project", "list"], &[("PLANNER_TOKEN", SETUP)], None);
        out.local(8, "DEVICE_ID_MISSING");
        assert!(!out.stderr.contains(SETUP));
        sandbox
            .run_with(&["project", "list"], &setup_env(SETUP, "GUI"), None)
            .local(8, "DEVICE_ID_INVALID");
        let out = sandbox.run_with(&["project", "list"], &setup_env(TOKEN, SETUP_DEVICE), None);
        out.local(3, "TOKEN_INVALID");
        assert!(!out.stderr.contains(TOKEN));
    }

    /// The server URL policy at both entry points: `config set-server` and
    /// `PLANNER_SERVER_URL` (cli.md, Transport).
    #[test]
    fn non_loopback_http_and_invalid_urls_are_refused() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        for url in [
            "http://planner.example.org",
            "http://10.1.2.3:8080",
            "ftp://127.0.0.1",
        ] {
            sandbox
                .run(&["config", "set-server", url])
                .local(2, "INSECURE_URL");
            sandbox
                .run_with(
                    &["project", "list"],
                    &[
                        ("PLANNER_SERVER_URL", url),
                        ("PLANNER_TOKEN", SETUP),
                        ("PLANNER_DEVICE_ID", SETUP_DEVICE),
                    ],
                    None,
                )
                .local(2, "INSECURE_URL");
        }
        for url in ["not a url", "planner.example.org"] {
            sandbox
                .run(&["config", "set-server", url])
                .local(2, "USAGE");
            sandbox
                .run_with(
                    &["project", "list"],
                    &[
                        ("PLANNER_SERVER_URL", url),
                        ("PLANNER_TOKEN", SETUP),
                        ("PLANNER_DEVICE_ID", SETUP_DEVICE),
                    ],
                    None,
                )
                .local(2, "USAGE");
        }
        for url in [
            "http://127.0.0.1:9",
            "http://[::1]:9",
            "http://localhost:9",
            "https://h.example",
        ] {
            sandbox.run(&["config", "set-server", url]).success();
        }
        // Nothing refused was saved over the last accepted value.
        let text = std::fs::read_to_string(sandbox.config_path()).expect("config");
        assert!(
            text.contains("server_url = \"https://h.example/\""),
            "{text}"
        );
    }

    /// Exit 8 `CONFIG_UNREADABLE` for an invalid configuration file, without echoing the token
    /// it holds.
    #[test]
    fn invalid_configuration_is_exit_8() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        sandbox.device_id();
        std::fs::write(sandbox.config_path(), format!("access_token = {TOKEN}\n")).expect("write");
        let out = sandbox.run(&["device-id", "show"]);
        out.local(8, "CONFIG_UNREADABLE");
        assert!(!out.stderr.contains(TOKEN), "{out:#?}");
        std::fs::write(sandbox.config_path(), "colour = \"blue\"\n").expect("write");
        sandbox
            .run(&["device-id", "show"])
            .local(8, "CONFIG_UNREADABLE");
    }

    /// Exit 8 for a configuration file that cannot be read (Unix: mode 000; skipped as root).
    #[cfg(unix)]
    #[test]
    fn unreadable_configuration_is_exit_8() {
        use std::os::unix::fs::PermissionsExt;
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        sandbox.device_id();
        let path = sandbox.config_path();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        if std::fs::File::open(path).is_ok() {
            return;
        }
        sandbox
            .run(&["device-id", "show"])
            .local(8, "CONFIG_UNREADABLE");
    }

    /// Exit 8 `CONFIG_PERMISSIONS` for a file readable by others: mode bits on Unix.
    #[cfg(unix)]
    #[test]
    fn configuration_readable_by_others_is_exit_8() {
        use std::os::unix::fs::PermissionsExt;
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        sandbox.store_login(&closed_url(), TOKEN, FUTURE, REFRESH, FUTURE);
        for mode in [0o644, 0o640, 0o604] {
            std::fs::set_permissions(sandbox.config_path(), std::fs::Permissions::from_mode(mode))
                .expect("chmod");
            sandbox
                .run(&["project", "list"])
                .local(8, "CONFIG_PERMISSIONS");
        }
    }

    /// Exit 8 `CONFIG_PERMISSIONS` for a file whose DACL grants access to someone else: an
    /// extra ACE for Everyone (`S-1-1-0`). Proven in Windows CI only.
    #[cfg(windows)]
    #[test]
    fn configuration_with_an_extra_ace_is_exit_8() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        sandbox.store_login(&closed_url(), TOKEN, FUTURE, REFRESH, FUTURE);
        let status = std::process::Command::new("icacls")
            .arg(sandbox.config_path())
            .args(["/grant", "*S-1-1-0:(R)"])
            .status()
            .expect("run icacls");
        assert!(status.success(), "icacls /grant");
        sandbox
            .run(&["project", "list"])
            .local(8, "CONFIG_PERMISSIONS");
    }

    /// A sandbox configured against a fake server answering `response`.
    fn against(response: Canned) -> Option<(Sandbox, FakeServer)> {
        let sandbox = Sandbox::new()?;
        let server = FakeServer::start(response);
        sandbox.store_login(&server.url(), TOKEN, FUTURE, REFRESH, FUTURE);
        Some((sandbox, server))
    }

    /// Exit 0: the body unchanged on stdout; the request carries the token and the
    /// `DEVICE-ID` (FR-CLI-004, FR-AUTH-014) and asks `/api/v1`.
    #[test]
    fn success_prints_the_body_unchanged_and_sends_credentials() {
        let body = r#"{"items":[{"name":"p","role":"owner"}],"total":6,"limit":5,"offset":5}"#;
        let Some((sandbox, server)) = against(Canned::new("200 OK", "application/json", body))
        else {
            return;
        };
        let device = sandbox.device_id();
        let out = sandbox.run(&["project", "list", "--limit", "5", "--offset", "5"]);
        out.success();
        assert_eq!(out.stdout, format!("{body}\n"));
        let received = server.received();
        assert_eq!(received.len(), 1);
        let request = &received[0];
        assert_eq!(
            request.request_line,
            "GET /api/v1/projects?limit=5&offset=5 HTTP/1.1"
        );
        assert_eq!(
            request.header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        assert_eq!(request.header("x-device-id"), Some(device.as_str()));
    }

    /// A 204 with no body prints `{}` (cli.md, Output).
    #[test]
    fn no_content_prints_an_empty_object() {
        let Some((sandbox, _server)) = against(Canned::new("204 No Content", "text/plain", ""))
        else {
            return;
        };
        let out = sandbox.run(&["wi", "delete", "--project", "p", "7"]);
        assert_eq!(out.success(), json!({}));
    }

    /// Every status class: the server's problem unchanged on stderr, nothing on stdout, and
    /// the exit code of cli.md, Exit codes.
    #[test]
    fn problem_statuses_map_to_exit_codes() {
        let cases = [
            ("400 Bad Request", "INVALID_REQUEST", 2),
            ("401 Unauthorized", "TOKEN_REVOKED", 3),
            ("403 Forbidden", "FORBIDDEN", 4),
            ("404 Not Found", "NOT_FOUND", 5),
            ("405 Method Not Allowed", "INVALID_REQUEST", 2),
            ("408 Request Timeout", "REQUEST_TIMEOUT", 7),
            ("409 Conflict", "CLS_OPEN_CHILDREN", 6),
            ("413 Payload Too Large", "PAYLOAD_TOO_LARGE", 2),
            ("418 I'm a teapot", "TEAPOT", 2),
            ("422 Unprocessable Entity", "VALIDATION_FAILED", 2),
            ("429 Too Many Requests", "RATE_LIMITED", 7),
            ("500 Internal Server Error", "INTERNAL", 7),
            ("503 Service Unavailable", "POOL_EXHAUSTED", 7),
        ];
        for (status, code, exit) in cases {
            let canned = Canned::problem(status, code);
            let body = String::from_utf8(canned.body.clone()).expect("UTF-8");
            let Some((sandbox, _server)) = against(canned) else {
                return;
            };
            let out = sandbox.run(&["project", "show", "--project", "p"]);
            let problem = out.refused(exit, code);
            if exit == 3 {
                // An authentication failure: only `detail` is replaced, by the hint (cli.md,
                // Authentication hints; FR-AUTH-069).
                let mut expected: Value = serde_json::from_str(&body).expect("JSON");
                expected["detail"] = problem["detail"].clone();
                expected["exit"] = json!(exit);
                assert_eq!(problem, expected, "{status}");
                assert!(
                    problem["detail"]
                        .as_str()
                        .is_some_and(|d| d.contains("run planner auth login ")),
                    "{problem}"
                );
            } else {
                // FR-CLI-013 (cli.md, Failure object): the members unchanged and in their
                // order, `exit` appended.
                let expected = format!(
                    "{},\"exit\":{exit}}}\n",
                    body.strip_suffix('}').expect("an object")
                );
                assert_eq!(out.stderr, expected, "{status}: unchanged but for exit");
            }
        }
    }

    /// A redirect is not followed and is exit 7 with a synthesized `NETWORK` problem; the
    /// token never reaches the redirect target (cli.md, Redirects).
    #[test]
    fn redirects_are_not_followed() {
        let target = FakeServer::start(Canned::new("200 OK", "application/json", "{}"));
        let mut redirect = Canned::new("302 Found", "text/html", "<a>moved</a>");
        redirect
            .headers
            .push(format!("Location: {}/api/v1/projects", target.url()));
        let Some((sandbox, server)) = against(redirect) else {
            return;
        };
        let problem = sandbox.run(&["project", "list"]).refused(7, "NETWORK");
        assert_eq!(problem["status"], 302);
        assert_eq!(problem["title"], "Found");
        assert_eq!(server.received().len(), 1);
        assert!(target.received().is_empty(), "the redirect was followed");
    }

    /// A failure body that is not a problem object (a proxy's HTML page) is replaced by a
    /// synthesized problem; the exit code follows the status (cli.md, Non-problem failure
    /// responses).
    #[test]
    fn non_problem_failure_bodies_are_synthesized() {
        for (status, title, exit) in [
            ("502 Bad Gateway", "Bad Gateway", 7),
            ("404 Not Found", "Not Found", 5),
            ("403 Forbidden", "Forbidden", 4),
        ] {
            let Some((sandbox, _server)) =
                against(Canned::new(status, "text/html", "<html>proxy</html>"))
            else {
                return;
            };
            let problem = sandbox.run(&["project", "list"]).refused(exit, "NETWORK");
            assert_eq!(problem["title"], title);
            assert_eq!(
                problem["status"],
                status[..3].parse::<u64>().expect("status")
            );
        }
    }

    /// The credential in use is redacted from a server problem that echoes it.
    #[test]
    fn token_echoed_by_the_server_is_redacted() {
        let body = json!({
            "title": "Bad Request",
            "status": 400,
            "detail": format!("token {TOKEN} is not known"),
            "code": "INVALID_REQUEST",
        });
        let Some((sandbox, _server)) = against(Canned::new(
            "400 Bad Request",
            "application/problem+json",
            &body.to_string(),
        )) else {
            return;
        };
        let out = sandbox.run(&["project", "list"]);
        let problem = out.refused(2, "INVALID_REQUEST");
        assert!(!out.stderr.contains(TOKEN), "{out:#?}");
        assert_eq!(problem["detail"], "token [REDACTED] is not known");
    }

    /// `PLANNER_SERVER_URL` replaces the file's server URL; `PLANNER_TOKEN` with
    /// `PLANNER_DEVICE_ID` supplies a setup token sent with that DEVICE-ID in place of the
    /// stored login token and the device's own (cli.md, Overrides; FR-AUTH-014, FR-AUTH-061);
    /// an empty variable counts as unset.
    #[test]
    fn environment_overrides_replace_the_file() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let server = FakeServer::start(Canned::new("200 OK", "application/json", "{}"));
        sandbox.store_login(
            &closed_url(),
            UNKNOWN_ACCESS,
            FUTURE,
            UNKNOWN_REFRESH,
            FUTURE,
        );
        let device = sandbox.device_id();
        sandbox
            .run_with(
                &["project", "list"],
                &[
                    ("PLANNER_SERVER_URL", &server.url()),
                    ("PLANNER_TOKEN", SETUP),
                    ("PLANNER_DEVICE_ID", SETUP_DEVICE),
                ],
                None,
            )
            .success();
        let received = server.received();
        assert_eq!(
            received[0].header("authorization"),
            Some(format!("Bearer {SETUP}").as_str())
        );
        assert_eq!(received[0].header("x-device-id"), Some(SETUP_DEVICE));
        // PLANNER_DEVICE_ID alone is ignored: the stored token and the device's own DEVICE-ID.
        sandbox
            .run_with(
                &["project", "list"],
                &[
                    ("PLANNER_SERVER_URL", &server.url()),
                    ("PLANNER_DEVICE_ID", SETUP_DEVICE),
                ],
                None,
            )
            .success();
        let received = server.received();
        assert_eq!(
            received[1].header("authorization"),
            Some(format!("Bearer {UNKNOWN_ACCESS}").as_str())
        );
        assert_eq!(received[1].header("x-device-id"), Some(device.as_str()));
        // Empty variables: the file's values (the closed port) apply.
        sandbox
            .run_with(
                &["project", "list"],
                &[
                    ("PLANNER_SERVER_URL", ""),
                    ("PLANNER_TOKEN", ""),
                    ("PLANNER_DEVICE_ID", ""),
                ],
                None,
            )
            .local(7, "NETWORK");
        assert_eq!(server.received().len(), 2);
    }

    /// cli.md, Assignee arguments (C23; testing.md, `make cli-no-server`, rmp #217): an empty
    /// `--assignee`, `--assignee` with `--no-assignee`, and an empty `wi assign --user` fail
    /// `USAGE` locally, with no request.
    #[test]
    fn assignee_usage_failures_send_nothing() {
        let Some((sandbox, server)) = against(Canned::problem("500 Internal Server Error", "X"))
        else {
            return;
        };
        let cases: [&[&str]; 9] = [
            &["wi", "list", "--project", "p", "--assignee", ""],
            &["board", "show", "--project", "p", "1", "--assignee", ""],
            &[
                "board",
                "cards",
                "--project",
                "p",
                "1",
                "--column",
                "2",
                "--assignee",
                "",
            ],
            &[
                "wi",
                "create",
                "--project",
                "p",
                "--kind",
                "task",
                "--title",
                "T",
                "--desc",
                "d",
                "--assignee",
                "",
            ],
            &["wi", "assign", "--project", "p", "7", "--user", ""],
            &[
                "wi",
                "list",
                "--project",
                "p",
                "--assignee",
                "7",
                "--no-assignee",
            ],
            &[
                "board",
                "show",
                "--project",
                "p",
                "1",
                "--assignee",
                "7",
                "--no-assignee",
            ],
            &[
                "board",
                "cards",
                "--project",
                "p",
                "1",
                "--column",
                "2",
                "--no-assignee",
                "--assignee",
                "a@example.com",
            ],
            &["wi", "assign", "--project", "p", "7"],
        ];
        for args in cases {
            let problem = sandbox.run(args).local(2, "USAGE");
            let detail = problem["detail"].as_str().expect("detail");
            assert!(
                detail.contains("--assignee") || detail.contains("--user"),
                "{args:?}: {problem}"
            );
        }
        assert!(server.received().is_empty(), "nothing was sent");
    }

    /// cli.md, Assignee arguments (C23): what the assignee commands send: `wi assign` and `wi
    /// unassign` `PATCH` the Work Item; `--assignee` of a user id or a percent-encoded e-mail
    /// address and `--no-assignee=true` reach the list, board and card page queries.
    #[test]
    fn assignee_commands_send_their_requests() {
        let body = r#"{"items":[],"total":0,"limit":50,"offset":0}"#;
        let Some((sandbox, server)) = against(Canned::new("200 OK", "application/json", body))
        else {
            return;
        };
        let cases: [(&[&str], &str, &str); 7] = [
            (
                &["wi", "assign", "--project", "p", "7", "--user", "12"],
                "PATCH /api/v1/projects/p/workitems/7 ",
                "",
            ),
            (
                &["wi", "unassign", "--project", "p", "7"],
                "PATCH /api/v1/projects/p/workitems/7 ",
                "",
            ),
            (
                &["wi", "list", "--project", "p", "--assignee", "12"],
                "GET /api/v1/projects/p/workitems?",
                "assignee=12",
            ),
            (
                &[
                    "wi",
                    "list",
                    "--project",
                    "p",
                    "--assignee",
                    "Ana@Example.com",
                ],
                "GET /api/v1/projects/p/workitems?",
                "assignee=Ana%40Example.com",
            ),
            (
                &["wi", "list", "--project", "p", "--no-assignee"],
                "GET /api/v1/projects/p/workitems?",
                // `--no-assignee` sends the canonical `assignee=None` (FR-VIEW-046, C24).
                "assignee=None",
            ),
            (
                &["board", "show", "--project", "p", "3", "--assignee", "12"],
                "GET /api/v1/projects/p/boards/3?",
                "assignee=12",
            ),
            (
                &[
                    "board",
                    "cards",
                    "--project",
                    "p",
                    "3",
                    "--column",
                    "4",
                    "--no-assignee",
                ],
                "GET /api/v1/projects/p/boards/3/columns/4/cards?",
                // `--no-assignee` sends the canonical `assignee=None` (FR-VIEW-046, C24).
                "assignee=None",
            ),
        ];
        for (i, (args, start, query)) in cases.iter().enumerate() {
            sandbox.run(args).success();
            let received = server.received();
            let line = &received[i].request_line;
            assert!(line.starts_with(start), "{args:?}: {line}");
            assert!(line.contains(query), "{args:?}: {line}");
        }
    }

    /// cli.md, Help and schema (rmp #217): `schema wi assign` lists `WI_ASSIGNEE_INELIGIBLE`
    /// and `ACC_USER_AMBIGUOUS`, `schema wi unassign` neither; the help documents the assignee
    /// commands and arguments.
    #[test]
    fn assignee_schema_and_help() {
        let codes = |verb: &str| -> Vec<String> {
            let doc = bare(&["schema", "wi", verb]).success();
            doc["commands"][0]["codes"]
                .as_array()
                .expect("codes")
                .iter()
                .map(|c| c.as_str().expect("code").to_owned())
                .collect()
        };
        let assign = codes("assign");
        for code in ["WI_ASSIGNEE_INELIGIBLE", "ACC_USER_AMBIGUOUS"] {
            assert!(assign.iter().any(|c| c == code), "{code}: {assign:?}");
        }
        let unassign = codes("unassign");
        for code in ["WI_ASSIGNEE_INELIGIBLE", "ACC_USER_AMBIGUOUS"] {
            assert!(!unassign.iter().any(|c| c == code), "{code}: {unassign:?}");
        }
        let create = codes("create");
        assert!(
            create.iter().any(|c| c == "WI_ASSIGNEE_INELIGIBLE"),
            "{create:?}"
        );

        let wi = bare(&["wi", "--help"]).stdout;
        for verb in ["assign", "unassign"] {
            assert!(wi.contains(&format!("\n  {verb} ")), "{verb}: {wi}");
        }
        let assign = bare(&["wi", "assign", "--help"]).stdout;
        for needle in [
            "--user <USER>",
            "WI_ASSIGNEE_INELIGIBLE",
            "planner member list",
        ] {
            assert!(assign.contains(needle), "{needle}: {assign}");
        }
        let unassign = bare(&["wi", "unassign", "--help"]).stdout;
        assert!(unassign.contains("assignee"), "{unassign}");
        for args in [
            &["wi", "list", "--help"][..],
            &["board", "show", "--help"],
            &["board", "cards", "--help"],
        ] {
            let help = bare(args).stdout;
            for needle in ["--assignee <USER>", "--no-assignee"] {
                assert!(help.contains(needle), "{args:?} {needle}: {help}");
            }
        }
        let create = bare(&["wi", "create", "--help"]).stdout;
        assert!(create.contains("--assignee <USER>"), "{create}");
        let members = bare(&["member", "list", "--help"]).stdout;
        assert!(members.contains("email"), "{members}");
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod e2e {
    use std::path::Path;

    use super::*;
    use crate::support::UNKNOWN_SETUP;
    use crate::support::server::{PROJECT, TestServer};
    use crate::support::tls::unrelated_ca;

    /// Stores a fixture `login` token of `user` bound to `sandbox`'s DEVICE-ID.
    fn logged_in(server: &mut TestServer, sandbox: &Sandbox, user: u32) -> (String, String) {
        let device = sandbox.device_id();
        let token = server.insert_login_token(user, &device);
        let refresh = token.refresh.expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, &refresh, FUTURE);
        (token.secret, refresh)
    }

    /// FR-CLI-021, FR-CLI-016 (cli.md, Server certificate, Server certificate failures; TOQ-055):
    /// a server certificate is accepted only when a trusted root signed it for the host of the
    /// server URL. Untrusted: exit 7, `NETWORK`, no `status`, `detail` naming `planner --help`.
    /// With `SSL_CERT_FILE` or `SSL_CERT_DIR` set the roots are those of the locations named, both
    /// variables together, a certificate that cannot be used among them being skipped.
    #[test]
    fn fr_cli_021_only_the_trusted_roots_verify_the_server() {
        #[track_caller]
        fn refused(out: &Outcome) {
            let problem = out.local(7, "NETWORK");
            let detail = problem["detail"].as_str().expect("detail");
            assert!(
                detail.starts_with("The server certificate could not be verified;")
                    && detail.ends_with("see Private CA in planner --help."),
                "{detail}"
            );
        }
        let mut server = TestServer::start();
        let device = "SetupDeviceOfTheTlsCases";
        let setup = server.insert_setup_token(server.owner_id, device);
        let url = server.url();
        // No variable set: the system trust, which does not hold the harness's CA.
        let sandbox = Sandbox::new().expect("sandbox");
        let run = |url: &str, trust: &[(&str, &Path)]| {
            let mut env = setup_env(&setup.secret, device).to_vec();
            env.push(("PLANNER_SERVER_URL", url));
            env.extend(
                trust
                    .iter()
                    .map(|(name, path)| (*name, path.to_str().expect("a UTF-8 path"))),
            );
            sandbox.run_with(&["project", "list"], &env, None)
        };
        refused(&run(&url, &[]));

        let ca = server.ca_file();
        let other = sandbox.scratch().join("other.pem");
        std::fs::write(&other, unrelated_ca()).expect("write the other CA");
        let dir_of = |name: &str, source: &Path| {
            let dir = sandbox.scratch().join(name);
            std::fs::create_dir(&dir).expect("create a certificate directory");
            std::fs::copy(source, dir.join("root.pem")).expect("copy a CA");
            dir
        };
        let (ca_dir, other_dir) = (dir_of("ca", ca), dir_of("other", &other));

        // The locations hold the CA: accepted.
        run(&url, &[("SSL_CERT_FILE", ca)]).success();
        run(&url, &[("SSL_CERT_DIR", &ca_dir)]).success();
        run(
            &url,
            &[("SSL_CERT_FILE", &other), ("SSL_CERT_DIR", &ca_dir)],
        )
        .success();
        let mixed = sandbox.scratch().join("mixed.pem");
        let pem = std::fs::read_to_string(ca).expect("read the CA");
        std::fs::write(
            &mixed,
            format!("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n{pem}"),
        )
        .expect("write the mixed bundle");
        run(&url, &[("SSL_CERT_FILE", &mixed)]).success();

        // The locations hold another CA only: refused.
        refused(&run(&url, &[("SSL_CERT_FILE", &other)]));
        refused(&run(&url, &[("SSL_CERT_DIR", &other_dir)]));
        // The CA is trusted, but its certificate names 127.0.0.1 and no other host.
        let localhost = url.replace("127.0.0.1", "localhost");
        refused(&run(&localhost, &[("SSL_CERT_FILE", ca)]));
        drop(server);
    }

    /// Against the real server: device binding (FR-AUTH-010), the setup-token and server URL
    /// overrides (FR-AUTH-061, FR-AUTH-068, FR-AUTH-069), and the exit codes a server produces
    /// (2, 3, 4, 5, 6), each with stdout empty and one problem on stderr.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one server for the whole server contract"
    )]
    fn contract_against_the_server() {
        let mut server = TestServer::start();
        let url = server.url();
        let owner = server.owner_id;

        let sandbox = server.sandbox();
        let (access, refresh) = logged_in(&mut server, &sandbox, owner);

        // Exit 0: one JSON value on stdout.
        let page = sandbox.run(&["project", "list"]).success();
        assert_eq!(page["items"][0]["name"], PROJECT, "{page}");

        // FR-AUTH-010: the login token used from another device is refused, with the login
        // hint, and never printed.
        let other = server.sandbox();
        assert_ne!(other.device_id(), sandbox.device_id());
        other.store_login(&url, &access, FUTURE, &refresh, FUTURE);
        let out = other.run(&["project", "list"]);
        out.auth_refused("DEVICE_MISMATCH", "planner auth login");
        assert!(!out.stderr.contains(&access));

        // A setup token works with its own DEVICE-ID from any device, and not with another
        // (FR-AUTH-061, FR-AUTH-010); the stored login token is then ignored.
        let setup_device = "SetupDeviceOfTheContract";
        let setup = server.insert_setup_token(owner, setup_device);
        other
            .run_with(
                &["project", "list"],
                &setup_env(&setup.secret, setup_device),
                None,
            )
            .success();
        let out = sandbox.run_with(
            &["project", "list"],
            &setup_env(&setup.secret, &sandbox.device_id()),
            None,
        );
        out.auth_refused("DEVICE_MISMATCH", "planner auth setup-token");
        assert!(!out.stderr.contains(&setup.secret));

        // PLANNER_TOKEN: an unknown login token in the file, the setup token in the
        // environment.
        let overridden = server.sandbox();
        overridden.store_login(&url, UNKNOWN_ACCESS, FUTURE, UNKNOWN_REFRESH, FUTURE);
        overridden
            .run(&["project", "list"])
            .auth_refused("TOKEN_INVALID", "planner auth login");
        overridden
            .run_with(
                &["project", "list"],
                &setup_env(&setup.secret, setup_device),
                None,
            )
            .success();
        // PLANNER_SERVER_URL: a closed port in the file, the server in the environment; and
        // the policy applies to the variable.
        overridden
            .run(&["config", "set-server", &closed_url()])
            .success();
        let env = setup_env(&setup.secret, setup_device);
        overridden
            .run_with(&["project", "list"], &env, None)
            .local(7, "NETWORK");
        let with_url = [env[0], env[1], ("PLANNER_SERVER_URL", url.as_str())];
        overridden
            .run_with(&["project", "list"], &with_url, None)
            .success();
        // Plain http on a host that is not loopback.
        let insecure = url.replace("https://127.0.0.1", "http://planner.example.org");
        let with_insecure = [env[0], env[1], ("PLANNER_SERVER_URL", insecure.as_str())];
        overridden
            .run_with(&["project", "list"], &with_insecure, None)
            .local(2, "INSECURE_URL");

        // Exit 5: unknown id.
        sandbox
            .run(&["wi", "show", "--project", PROJECT, "999999"])
            .refused(5, "NOT_FOUND");
        // Exit 2: validation refused by the server.
        let problem = sandbox
            .run(&[
                "sprint",
                "create",
                "--project",
                PROJECT,
                "--name",
                "Backwards",
                "--startdt",
                "2026-12-10",
                "--enddt",
                "2026-12-01",
            ])
            .refused(2, "VALIDATION_FAILED");
        assert!(problem["errors"].is_array(), "{problem}");
        // Exit 6: a business rule (CLS_* family).
        let epic = sandbox
            .run(&[
                "wi",
                "create",
                "--project",
                PROJECT,
                "--kind",
                "epic",
                "--title",
                "Parent",
                "--desc",
                "d",
            ])
            .success();
        let epic_id = epic["id"].to_string();
        sandbox
            .run(&[
                "wi",
                "create",
                "--project",
                PROJECT,
                "--kind",
                "feature",
                "--title",
                "Child",
                "--desc",
                "d",
                "--parent",
                &epic_id,
            ])
            .success();
        sandbox
            .run(&["wi", "close", "--project", PROJECT, &epic_id])
            .refused(6, "CLS_OPEN_CHILDREN");
        // Exit 4: a viewer's token writing (the token has its user's role, FR-AUTH-008).
        let viewer = server.insert_user("viewer", false);
        sandbox
            .run(&[
                "member",
                "add",
                "--project",
                PROJECT,
                "--user",
                &viewer.to_string(),
                "--role",
                "viewer",
            ])
            .success();
        let reader = server.sandbox();
        logged_in(&mut server, &reader, viewer);
        reader
            .run(&["project", "show", "--project", PROJECT])
            .success();
        reader
            .run(&[
                "wi",
                "create",
                "--project",
                PROJECT,
                "--kind",
                "epic",
                "--title",
                "No",
                "--desc",
                "d",
            ])
            .refused(4, "FORBIDDEN");
        // Exit 3: an unknown setup token, then a revoked one, each with the setup-token hint.
        sandbox
            .run_with(
                &["project", "list"],
                &setup_env(UNKNOWN_SETUP, setup_device),
                None,
            )
            .auth_refused("TOKEN_INVALID", "planner auth setup-token");
        let session = server.session(owner);
        server.revoke_on_website(&session, setup.id);
        sandbox
            .run_with(
                &["project", "list"],
                &setup_env(&setup.secret, setup_device),
                None,
            )
            .auth_refused("TOKEN_REVOKED", "planner auth setup-token");
        drop(server);
    }
}
