//! Generation of `planner schema` from the clap definition (C3, NFR-USE-001).
//!
//! docs/technical-spec/cli.md, Help and schema: one JSON document describing every command,
//! its arguments (name, type, required, default, allowed values, repeatable), its output shape
//! and the problem `code` values it can return. The arguments are read from the parser's own
//! definition (`Cli::command()`), so they cannot drift from it; each noun module declares the
//! output shape and the codes specific to each verb ([`Meta`]), keyed by the command path.

use std::any::TypeId;
use std::path::PathBuf;

use clap::{Arg, ArgAction, Command, CommandFactory};
use serde_json::{Map, Value, json};

use crate::Cli;
use crate::cmd;
use crate::output::ErrorCode;

/// What a command declares for `planner schema` beyond its clap definition.
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// The verb (last element of the command path).
    pub verb: &'static str,
    /// The output shape on success: a name of the schema's `shapes` table, `Page<Shape>` for
    /// `{"items": [Shape], "next": …}`, or `{}`.
    pub output: &'static str,
    /// The problem `code` values specific to this command, beyond the common ones.
    pub codes: &'static [&'static str],
}

/// Whether a command calls the WEB API or works locally: selects its common codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Api,
    Local,
}

impl Scope {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Local => "local",
        }
    }
}

/// The declarations of every noun, keyed by the first element of the command path.
const NOUNS: &[(&str, Scope, &[Meta])] = &[
    ("project", Scope::Api, cmd::project::META),
    ("member", Scope::Api, cmd::member::META),
    ("wi", Scope::Api, cmd::wi::META),
    ("comment", Scope::Api, cmd::comment::META),
    ("tag", Scope::Api, cmd::tag::META),
    ("sprint", Scope::Api, cmd::sprint::META),
    ("release", Scope::Api, cmd::release::META),
    ("board", Scope::Api, cmd::board::META),
    ("gantt", Scope::Api, cmd::gantt::META),
    ("audit", Scope::Api, cmd::audit::META),
    ("user", Scope::Api, cmd::user::META),
    ("device-id", Scope::Local, cmd::device_id::META),
    ("config", Scope::Local, cmd::config::META),
];

/// `planner schema`, a command without verbs.
const SCHEMA: Meta = Meta {
    verb: "schema",
    output: "Schema",
    codes: &[],
};

/// The problem codes the server can return for any `/api/v1` request (web-api.md, Status
/// mapping).
const COMMON_API_CODES: &[&str] = &[
    "INVALID_REQUEST",
    "VALIDATION_FAILED",
    "TOKEN_MISSING",
    "TOKEN_INVALID",
    "TOKEN_EXPIRED",
    "TOKEN_REVOKED",
    "DEVICE_MISMATCH",
    "FORBIDDEN",
    "HTTPS_REQUIRED",
    "NOT_FOUND",
    "REQUEST_TIMEOUT",
    "PAYLOAD_TOO_LARGE",
    "RATE_LIMITED",
    "PROCESSING_TIMEOUT",
    "RETRY_EXHAUSTED",
    "POOL_EXHAUSTED",
    "INTERNAL",
];

/// The `errors[].code` values of a `VALIDATION_FAILED` problem (web-api.md, Field-error
/// codes).
const FIELD_CODES: &[&str] = &[
    "REQUIRED",
    "TOO_LONG",
    "TOO_SHORT",
    "MALFORMED",
    "OUT_OF_RANGE",
    "END_BEFORE_START",
    "REPEATED",
    "NOT_A_PERMUTATION",
    "NOT_IN_COLUMN",
    "NOT_SETTABLE",
];

/// The `Meta` of the command at `path`, with the scope of its noun.
fn meta(path: &[&str]) -> Option<(Scope, &'static Meta)> {
    match path {
        ["schema"] => Some((Scope::Local, &SCHEMA)),
        [noun, verb] => NOUNS
            .iter()
            .find(|(n, _, _)| n == noun)
            .and_then(|(_, scope, metas)| {
                metas.iter().find(|m| m.verb == *verb).map(|m| (*scope, m))
            }),
        _ => None,
    }
}

/// The whole `planner schema` document.
#[must_use]
pub fn document() -> Value {
    let mut root = Cli::command();
    root.build();
    let mut commands = Vec::new();
    collect(&root, &mut Vec::new(), &mut commands);
    json!({
        "name": "planner",
        "version": env!("CARGO_PKG_VERSION"),
        "conventions": conventions(),
        "exit_codes": exit_codes(),
        "local_codes": local_codes(),
        "common_codes": {
            "api": COMMON_API_CODES,
            "local": local_code_names(),
        },
        "field_codes": FIELD_CODES,
        "shapes": shapes(),
        "commands": commands,
    })
}

/// Appends the description of every leaf command under `command` (whose path is `path`).
fn collect<'a>(command: &'a Command, path: &mut Vec<&'a str>, out: &mut Vec<Value>) {
    for sub in visible_subcommands(command) {
        path.push(sub.get_name());
        if sub.has_subcommands() {
            collect(sub, path, out);
        } else {
            out.push(describe(sub, path));
        }
        path.pop();
    }
}

/// The subcommands of `command` other than clap's generated `help`.
fn visible_subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    command
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help" && !sub.is_hide_set())
}

/// The arguments of `command` other than clap's generated `--help` and `--version`.
fn visible_arguments(command: &Command) -> impl Iterator<Item = &Arg> {
    command.get_arguments().filter(|arg| {
        let id = arg.get_id().as_str();
        id != "help" && id != "version" && !arg.is_hide_set()
    })
}

/// One leaf command.
fn describe(command: &Command, path: &[&str]) -> Value {
    let found = meta(path);
    debug_assert!(found.is_some(), "no schema Meta for {path:?}");
    let (scope, meta) = found.map_or((Scope::Api, None), |(s, m)| (s, Some(m)));
    let arguments: Vec<Value> = visible_arguments(command)
        .map(|arg| argument(command, arg))
        .collect();
    json!({
        "path": path,
        "purpose": command.get_about().map(ToString::to_string),
        "arguments": arguments,
        "groups": groups(command),
        "output": meta.map(|m| m.output),
        "codes": meta.map_or(&[][..], |m| m.codes),
        "common_codes": scope.as_str(),
    })
}

/// The command-line name of an argument: `--long` for an option, the id for a positional.
fn arg_name(arg: &Arg) -> String {
    arg.get_long().map_or_else(
        || arg.get_id().as_str().to_owned(),
        |long| format!("--{long}"),
    )
}

/// One argument.
fn argument(command: &Command, arg: &Arg) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(arg_name(arg)));
    out.insert("positional".into(), json!(arg.is_positional()));
    let (kind, range) = value_type(arg);
    out.insert("type".into(), json!(kind));
    if let Some((min, max)) = range {
        out.insert("minimum".into(), json!(min));
        out.insert("maximum".into(), json!(max));
    }
    if let Some(name) = arg.get_value_names().and_then(<[_]>::first)
        && kind != "flag"
    {
        out.insert("value_name".into(), json!(name.as_str()));
        if let Some(format) = format_of(name.as_str()) {
            out.insert("format".into(), json!(format));
        }
    }
    out.insert("required".into(), json!(arg.is_required_set()));
    out.insert("default".into(), default_of(arg, kind));
    out.insert(
        "repeatable".into(),
        json!(matches!(arg.get_action(), ArgAction::Append)),
    );
    if kind == "enum" {
        let values: Vec<Value> = arg
            .get_possible_values()
            .iter()
            .filter(|v| !v.is_hide_set())
            .map(|v| {
                json!({
                    "value": v.get_name(),
                    "description": v.get_help().map(ToString::to_string),
                })
            })
            .collect();
        out.insert("values".into(), json!(values));
    }
    out.insert(
        "description".into(),
        json!(arg.get_help().map(ToString::to_string)),
    );
    let conflicts: Vec<String> = command
        .get_arg_conflicts_with(arg)
        .into_iter()
        .map(arg_name)
        .collect();
    if !conflicts.is_empty() {
        out.insert("conflicts_with".into(), json!(conflicts));
    }
    Value::Object(out)
}

/// The text format a value name stands for, by the convention of the noun modules.
fn format_of(value_name: &str) -> Option<&'static str> {
    match value_name {
        "DATE" => Some("YYYY-MM-DD"),
        "DATETIME" => Some("YYYY-MM-DDTHH:MM:SSZ"),
        "COLOR" => Some("#RRGGBB"),
        _ => None,
    }
}

/// The default value: a number for an integer, `null` for a flag (absent means off) or when
/// there is none.
fn default_of(arg: &Arg, kind: &str) -> Value {
    if kind == "flag" {
        return Value::Null;
    }
    let Some(default) = arg.get_default_values().first() else {
        return Value::Null;
    };
    let text = default.to_string_lossy();
    if kind == "integer" {
        text.parse::<u64>()
            .map_or_else(|_| json!(text), |n| json!(n))
    } else {
        json!(text)
    }
}

/// The schema type of an argument's value, and the range of an integer.
fn value_type(arg: &Arg) -> (&'static str, Option<(u64, u64)>) {
    if matches!(arg.get_action(), ArgAction::SetTrue) {
        return ("flag", None);
    }
    if !arg.get_possible_values().is_empty() {
        return ("enum", None);
    }
    let id = arg.get_value_parser().type_id();
    if id == TypeId::of::<u16>() {
        ("integer", Some((0, u64::from(u16::MAX))))
    } else if id == TypeId::of::<u32>() {
        ("integer", Some((0, u64::from(u32::MAX))))
    } else if id == TypeId::of::<String>() {
        ("string", None)
    } else if id == TypeId::of::<PathBuf>() {
        ("path", None)
    } else {
        debug_assert!(false, "unknown value type of {}", arg.get_id());
        ("string", None)
    }
}

/// The argument groups that constrain the command: exactly one of (`required`) or at most one
/// of their arguments. The groups clap derives for every flattened struct constrain nothing
/// and are left out.
fn groups(command: &Command) -> Vec<Value> {
    command
        .get_groups()
        .filter_map(|group| {
            let mut group = group.clone();
            if group.is_multiple() {
                return None;
            }
            let args: Vec<String> = group
                .get_args()
                .filter_map(|id| command.get_arguments().find(|a| a.get_id() == id))
                .map(arg_name)
                .collect();
            let rule = if group.is_required_set() {
                "exactly_one"
            } else {
                "at_most_one"
            };
            Some(json!({ "rule": rule, "arguments": args }))
        })
        .collect()
}

/// How to read the document and the CLI's output.
fn conventions() -> Value {
    json!({
        "invocation": "planner <noun> <verb> [arguments]; planner schema; planner --version",
        "stdout": "on success, exactly one JSON value: the API response body unchanged ({} for an empty body)",
        "stderr": "on failure, exactly one JSON problem object {title, status, detail, code, ...}; a server problem is passed unchanged, a local one has a code of local_codes and status = the exit code",
        "codes": "a command can return its own codes plus the common_codes of its scope (api: the server codes and the local codes; local: the local codes)",
        "pagination": "a Page<T> is {items: [T], next}; pass next as --after for the following page; next is null on the last page",
        "patch": "on update commands an omitted option leaves the field unchanged; --clear-<field> sets it to null",
        "text_files": "--<field>-file <PATH> reads the text from a file; - reads stdin",
        "dates": "dates YYYY-MM-DD and date-times YYYY-MM-DDTHH:MM:SSZ, UTC",
        "users": "users are designated by their numeric user id",
        "credentials": "PLANNER_SERVER_URL and PLANNER_TOKEN override the configuration file",
    })
}

/// The exit codes (cli.md, Exit codes).
fn exit_codes() -> Value {
    json!([
        { "code": 0, "meaning": "success (2xx)" },
        { "code": 2, "meaning": "usage: invalid arguments or server URL, or the server refused the input (400, 413, 422, other 4xx)" },
        { "code": 3, "meaning": "authentication: 401, or no token configured" },
        { "code": 4, "meaning": "permission: 403" },
        { "code": 5, "meaning": "not found: 404" },
        { "code": 6, "meaning": "business rule or conflict: 409" },
        { "code": 7, "meaning": "network or server: connection failure, timeout, 408, 429, 5xx, 1xx, 3xx" },
        { "code": 8, "meaning": "local failure: configuration unreadable, invalid or too open, no server URL, local I/O error" },
    ])
}

/// The codes of local problems, with their exit codes.
fn local_codes() -> Vec<Value> {
    ErrorCode::ALL
        .iter()
        .map(|code| {
            json!({
                "code": code.as_str(),
                "title": code.title(),
                "exit": code.exit().code(),
            })
        })
        .collect()
}

fn local_code_names() -> Vec<&'static str> {
    ErrorCode::ALL.iter().map(|code| code.as_str()).collect()
}

/// The output shapes: field name → type. `T|null` is nullable; `[T]` is an array; a
/// capitalised type is another shape.
fn shapes() -> Value {
    json!({
        "User": { "id": "integer", "display": "string|null" },
        "ProjectItem": { "name": "string", "role": "owner|member|viewer|null" },
        "Project": { "name": "string", "desc": "string|null" },
        "Member": { "user": "User", "role": "owner|member|viewer" },
        "UserSearchResult": { "items": "[User]", "more": "boolean" },
        "WorkItem": {
            "id": "integer",
            "kind": "epic|feature|userstory|task|defect|refactoring|spike|issue",
            "title": "string",
            "desc": "string",
            "parent": "integer|null",
            "planstart": "date|null",
            "planend": "date|null",
            "starteddt": "datetime|null",
            "closeddt": "datetime|null (null while open)",
            "sprint": "integer|null",
            "release": "integer|null",
        },
        "WorkItemDetail": {
            "(WorkItem)": "every member of WorkItem",
            "tags": "[Tag]",
            "blocked_by": "[integer] (ids of the Issues blocking it)",
            "blocks": "[integer] (ids it blocks; empty unless an Issue)",
        },
        "Comment": {
            "id": "integer",
            "wiid": "integer",
            "kind": "comment type (see comment add --kind)",
            "text": "string",
            "author": "User",
            "createddt": "datetime",
            "editeddt": "datetime|null",
        },
        "Tag": {
            "id": "integer",
            "name": "string",
            "value": "string|null",
            "color": "#RRGGBB|null",
            "desc": "string|null",
        },
        "Sprint": {
            "id": "integer",
            "name": "string",
            "goal": "string|null",
            "startdt": "date",
            "enddt": "date",
            "state": "planned|active|closed",
        },
        "Release": {
            "id": "integer",
            "name": "string",
            "desc": "string|null",
            "plandt": "date|null",
            "releaseddt": "date|null (null while unreleased)",
        },
        "BoardColumn": { "id": "integer", "kind": "open|tag|closed", "tag": "integer|null" },
        "Board": { "id": "integer", "name": "string", "columns": "[BoardColumn]" },
        "Card": { "(WorkItem)": "every member of WorkItem", "tags": "[Tag]" },
        "BoardViewColumn": {
            "id": "integer",
            "kind": "open|tag|closed",
            "tag": "Tag|null",
            "cards": "Page<Card> (next: the Work Item id to pass to board cards --after)",
        },
        "BoardView": { "id": "integer", "name": "string", "columns": "[BoardViewColumn]" },
        "Gantt": {
            "axis": "{start: date, days: integer, month_labels: [{day: integer, date: date}]}|null",
            "rows": "[{wiid, title, plan: Span|null, plan_marker: integer|null, history: {span: Span, open: boolean}|null, close_marker: integer|null}]",
            "sprints": "[{id, name, span: Span}]",
            "releases": "[{id, name, planned: integer|null, released: integer|null}]",
            "(Span)": "{from: integer, to: integer, inverted: boolean}; integers are day offsets from axis.start",
        },
        "AuditEntry": {
            "id": "integer",
            "createddt": "datetime",
            "user": "User",
            "deviceid": "string (GUI for the WEBSITE)",
            "action": "create|modify|delete",
            "entity": "string",
            "entityid": "integer",
        },
        "PhotoPath": { "path": "string" },
        "DeviceId": { "device_id": "string" },
        "ServerUrl": { "server_url": "string" },
        "Schema": { "(this document)": "object" },
        "Page<ProjectItem>": { "items": "[ProjectItem]", "next": "string|null (a project name)" },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves() -> Vec<Vec<String>> {
        let mut root = Cli::command();
        root.build();
        let mut out = Vec::new();
        let mut path = Vec::new();
        collect(&root, &mut path, &mut out);
        out.iter()
            .map(|c| {
                c["path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn every_leaf_command_has_meta() {
        for path in leaves() {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            assert!(meta(&path).is_some(), "no Meta for {path:?}");
        }
    }

    #[test]
    fn every_meta_names_a_leaf_command() {
        let leaves = leaves();
        let mut declared: Vec<Vec<String>> = NOUNS
            .iter()
            .flat_map(|(noun, _, metas)| {
                metas
                    .iter()
                    .map(|m| vec![(*noun).to_owned(), m.verb.to_owned()])
            })
            .collect();
        declared.push(vec!["schema".to_owned()]);
        for path in &declared {
            assert!(leaves.contains(path), "Meta without a command: {path:?}");
        }
        assert_eq!(declared.len(), leaves.len());
    }

    #[test]
    fn every_output_names_a_shape() {
        let shapes = shapes();
        for (_, _, metas) in NOUNS {
            for m in *metas {
                let name = m
                    .output
                    .strip_prefix("Page<")
                    .and_then(|s| s.strip_suffix('>'))
                    .unwrap_or(m.output);
                assert!(
                    m.output == "{}"
                        || shapes.get(m.output).is_some()
                        || shapes.get(name).is_some(),
                    "unknown output shape {}",
                    m.output
                );
            }
        }
    }

    #[test]
    fn document_lists_every_leaf_with_known_types() {
        let doc = document();
        let commands = doc["commands"].as_array().unwrap();
        assert_eq!(commands.len(), leaves().len());
        for command in commands {
            for arg in command["arguments"].as_array().unwrap() {
                assert!(arg["type"].is_string(), "{arg}");
            }
            assert!(command["purpose"].is_string(), "{command}");
        }
    }
}
