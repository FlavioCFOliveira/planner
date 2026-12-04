//! The CLI contract: schema, JSON streams, exit codes, device binding, overrides and
//! configuration permissions (testing.md T3, T8, End-to-end CLI tests; cli.md; FR-AUTH-010).
//!
//! * `local`: needs no server and no database; runs on Linux, macOS and Windows (T8). A loopback
//!   [`FakeServer`] answers canned statuses, so every exit code 0, 2–8 is produced here.
//! * `e2e`: against the real `planner-server` (Linux only, T8); skipped on macOS and Windows by
//!   the CI filter `--skip e2e::` and compiled on Linux only.

mod support;

use serde_json::{Value, json};
use support::{Canned, FakeServer, Outcome, Sandbox, UNKNOWN_TOKEN, closed_url};

/// A token-shaped secret for the local tests.
const TOKEN: &str = "plnr_bG9jYWwtY29udHJhY3QtdGVzdC10b2tlbi0wMDAwMDAw";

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

    /// cli.md, Help and schema: `planner schema` lists exactly the commands and arguments the
    /// parser defines, needs no configuration, and every command line built from it parses.
    #[test]
    fn schema_lists_exactly_what_clap_parses() {
        let out = bare(&["schema"]);
        let doc = out.success();
        assert_eq!(doc["name"], "planner");
        assert_eq!(doc["version"], env!("CARGO_PKG_VERSION"));
        let parsed = walk();
        let described = schema_commands(&doc);
        assert_eq!(
            parsed.keys().collect::<Vec<_>>(),
            described.keys().collect::<Vec<_>>(),
            "command paths"
        );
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
        let expected: BTreeMap<&str, u64> = [
            ("USAGE", 2),
            ("INSECURE_URL", 2),
            ("TOKEN_MISSING", 3),
            ("NETWORK", 7),
            ("CONFIG_UNREADABLE", 8),
            ("CONFIG_PERMISSIONS", 8),
            ("IO_ERROR", 8),
            ("SERVER_URL_MISSING", 8),
        ]
        .into_iter()
        .collect();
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
        let out = sandbox.run_with(&["schema"], &[("PLANNER_TOKEN", TOKEN)], None);
        out.success();
        assert!(!out.stdout.contains(TOKEN));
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

    /// `config set-server` and `config set-token`: JSON outputs, the token read from stdin and
    /// never printed (cli.md, Configuration and credentials).
    #[test]
    fn config_commands_save_values_and_never_print_the_token() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let out = sandbox.run(&["config", "set-server", "https://planner.example.org"]);
        assert_eq!(
            out.success(),
            json!({ "server_url": "https://planner.example.org/" })
        );
        let out = sandbox.run_with(&["config", "set-token"], &[], Some(&format!("  {TOKEN}\n")));
        assert_eq!(out.success(), json!({}));
        assert!(!out.stdout.contains(TOKEN) && !out.stderr.contains(TOKEN));
        let text = std::fs::read_to_string(sandbox.config_path()).expect("config");
        assert!(text.contains(&format!("token = \"{TOKEN}\"")), "{text}");
        assert!(text.contains("server_url = \"https://planner.example.org/\""));
        // Empty stdin, or a token with a space: usage error, nothing echoed.
        sandbox
            .run_with(&["config", "set-token"], &[], Some(""))
            .local(2, "USAGE");
        let out = sandbox.run_with(&["config", "set-token"], &[], Some("plnr_a b-secret-part"));
        out.local(2, "USAGE");
        assert!(!out.stderr.contains("secret-part"), "{out:#?}");
    }

    /// Exit 8 `SERVER_URL_MISSING`, exit 3 `TOKEN_MISSING`, exit 7 `NETWORK` (cli.md,
    /// Configuration and credentials, Missing values; Exit codes).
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
        sandbox.run(&["project", "list"]).local(3, "TOKEN_MISSING");
        let out = sandbox.run_with(&["project", "list"], &[("PLANNER_TOKEN", TOKEN)], None);
        out.local(7, "NETWORK");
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
                    &[("PLANNER_SERVER_URL", url), ("PLANNER_TOKEN", TOKEN)],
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
                    &[("PLANNER_SERVER_URL", url), ("PLANNER_TOKEN", TOKEN)],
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
        std::fs::write(sandbox.config_path(), format!("token = {TOKEN}\n")).expect("write");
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
        sandbox.configure(&closed_url(), TOKEN);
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
        sandbox.configure(&closed_url(), TOKEN);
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
        sandbox.configure(&server.url(), TOKEN);
        Some((sandbox, server))
    }

    /// Exit 0: the body unchanged on stdout; the request carries the token and the
    /// `DEVICE-ID` (FR-CLI-004, FR-AUTH-014) and asks `/api/v1`.
    #[test]
    fn success_prints_the_body_unchanged_and_sends_credentials() {
        let body = r#"{"items":[{"name":"p","role":"owner"}],"next":null}"#;
        let Some((sandbox, server)) = against(Canned::new("200 OK", "application/json", body))
        else {
            return;
        };
        let device = sandbox.device_id();
        let out = sandbox.run(&["project", "list", "--limit", "5"]);
        out.success();
        assert_eq!(out.stdout, format!("{body}\n"));
        let received = server.received();
        assert_eq!(received.len(), 1);
        let request = &received[0];
        assert_eq!(
            request.request_line,
            "GET /api/v1/projects?limit=5&order=asc HTTP/1.1"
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
            ("401 Unauthorized", "TOKEN_INVALID", 3),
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
            out.refused(exit, code);
            assert_eq!(out.stderr, format!("{body}\n"), "{status}: unchanged");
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

    /// The token is redacted from a server problem that echoes it.
    #[test]
    fn token_echoed_by_the_server_is_redacted() {
        let body = json!({
            "title": "Unauthorized",
            "status": 401,
            "detail": format!("token {TOKEN} is not known"),
            "code": "TOKEN_INVALID",
        });
        let Some((sandbox, _server)) = against(Canned::new(
            "401 Unauthorized",
            "application/problem+json",
            &body.to_string(),
        )) else {
            return;
        };
        let out = sandbox.run(&["project", "list"]);
        let problem = out.refused(3, "TOKEN_INVALID");
        assert!(!out.stderr.contains(TOKEN), "{out:#?}");
        assert_eq!(problem["detail"], "token [REDACTED] is not known");
    }

    /// `PLANNER_SERVER_URL` and `PLANNER_TOKEN` replace the file's values (cli.md, Overrides);
    /// an empty variable counts as unset.
    #[test]
    fn environment_overrides_replace_the_file() {
        let Some(sandbox) = Sandbox::new() else {
            return;
        };
        let server = FakeServer::start(Canned::new("200 OK", "application/json", "{}"));
        sandbox.configure(&closed_url(), UNKNOWN_TOKEN);
        sandbox
            .run_with(
                &["project", "list"],
                &[
                    ("PLANNER_SERVER_URL", &server.url()),
                    ("PLANNER_TOKEN", TOKEN),
                ],
                None,
            )
            .success();
        let received = server.received();
        assert_eq!(
            received[0].header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        // Empty variables: the file's values (the closed port) apply.
        sandbox
            .run_with(
                &["project", "list"],
                &[("PLANNER_SERVER_URL", ""), ("PLANNER_TOKEN", "")],
                None,
            )
            .local(7, "NETWORK");
        assert_eq!(server.received().len(), 1);
    }
}

#[cfg(target_os = "linux")]
mod e2e {
    use planner_testkit::fixtures::GrantLevel;

    use super::*;
    use crate::support::server::{PROJECT, TestServer};

    /// Against the real server: device binding (FR-AUTH-010), overrides, and the exit codes a
    /// server produces (2, 3, 4, 5, 6), each with stdout empty and one problem on stderr.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one server for the whole server contract"
    )]
    fn contract_against_the_server() {
        let mut server = TestServer::start();
        let url = server.url();
        let owner = server.owner_id;

        let sandbox = Sandbox::new().expect("sandbox");
        let device = sandbox.device_id();
        let token = server.insert_token(owner, &device, GrantLevel::ReadWrite);
        sandbox.configure(&url, &token.secret);

        // Exit 0: one JSON value on stdout.
        let page = sandbox.run(&["project", "list"]).success();
        assert_eq!(page["items"][0]["name"], PROJECT, "{page}");

        // FR-AUTH-010: the token used from another device is refused.
        let other = Sandbox::new().expect("sandbox");
        let other_device = other.device_id();
        assert_ne!(other_device, device);
        other.configure(&url, &token.secret);
        let out = other.run(&["project", "list"]);
        out.refused(3, "DEVICE_MISMATCH");
        assert!(!out.stderr.contains(&token.secret));

        // A token bound to the other device works there, not here.
        let other_token = server.insert_token(owner, &other_device, GrantLevel::Read);
        other
            .run_with(
                &["project", "list"],
                &[("PLANNER_TOKEN", &other_token.secret)],
                None,
            )
            .success();
        sandbox
            .run_with(
                &["project", "list"],
                &[("PLANNER_TOKEN", &other_token.secret)],
                None,
            )
            .refused(3, "DEVICE_MISMATCH");

        // PLANNER_TOKEN: an unknown token in the file, the right one in the environment.
        let overridden = Sandbox::new().expect("sandbox");
        let overridden_device = overridden.device_id();
        let overridden_token =
            server.insert_token(owner, &overridden_device, GrantLevel::ReadWrite);
        overridden.configure(&url, UNKNOWN_TOKEN);
        overridden
            .run(&["project", "list"])
            .refused(3, "TOKEN_INVALID");
        overridden
            .run_with(
                &["project", "list"],
                &[("PLANNER_TOKEN", &overridden_token.secret)],
                None,
            )
            .success();
        // PLANNER_SERVER_URL: a closed port in the file, the server in the environment; and
        // the policy applies to the variable.
        overridden.configure(&closed_url(), &overridden_token.secret);
        overridden.run(&["project", "list"]).local(7, "NETWORK");
        overridden
            .run_with(&["project", "list"], &[("PLANNER_SERVER_URL", &url)], None)
            .success();
        let insecure = url.replace("127.0.0.1", "planner.example.org");
        overridden
            .run_with(
                &["project", "list"],
                &[("PLANNER_SERVER_URL", &insecure)],
                None,
            )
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
        // Exit 4: a read-only token writing.
        let reader = Sandbox::new().expect("sandbox");
        let reader_device = reader.device_id();
        let read_token = server.insert_token(owner, &reader_device, GrantLevel::Read);
        reader.configure(&url, &read_token.secret);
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
        // Exit 3: an unknown token.
        sandbox
            .run_with(
                &["project", "list"],
                &[("PLANNER_TOKEN", UNKNOWN_TOKEN)],
                None,
            )
            .refused(3, "TOKEN_INVALID");
        drop(server);
    }
}
