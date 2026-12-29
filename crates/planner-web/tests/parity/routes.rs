//! The routes of both applications, read from the source of `planner-web`.
//!
//! Every file under `src/` is read, not a list of modules, so a route in a new file is found. What
//! this reader cannot read (a path that is not a literal, a route without a method, another way of
//! registering one) fails the test instead of being skipped.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::Path;

/// A method and a path whose parameters have no name (`/projects/{}/tags/{}`): the applications
/// name some differently.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Route {
    pub path: String,
    pub method: String,
}

impl fmt::Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.path)
    }
}

/// The [`Route`] of `method` and `path`.
pub fn key(method: &str, path: &str) -> Route {
    let mut unnamed = String::new();
    let mut in_name = false;
    for c in path.chars() {
        in_name = in_name && c != '}';
        if !in_name {
            unnamed.push(c);
        }
        in_name = in_name || c == '{';
    }
    Route {
        path: unnamed,
        method: method.to_owned(),
    }
}

/// The routes of the WEBSITE.
pub fn website() -> BTreeSet<Route> {
    read("website")
}

/// The routes of the WEB API, relative to `/api/v1`.
pub fn web_api() -> BTreeSet<Route> {
    read("api")
}

/// Where the routes of neither application are registered: `/health`, `/ready` and `/static`.
const INFRASTRUCTURE: &str = "router.rs";

/// The one path the source builds, and the path it builds, relative to `/api/v1`.
const BUILT_PATH: (&str, &str) = (r#"&format!("{PREFIX}{TOKEN_PATH}")"#, r#""/oauth/token""#);

/// Ways of registering a route that [`routes_in`] does not read.
const UNREADABLE: [&str; 6] = [
    "route_service",
    "nest_service",
    ".fallback",
    "::route(",
    "MethodFilter",
    ".method_not_allowed_fallback",
];

/// The routes registered in the files of `src/<application>/`.
fn read(application: &str) -> BTreeSet<Route> {
    // `planner-server/tests/integration/parity.rs`, level 2, compiles this file too.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../planner-web/src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut found = BTreeSet::new();
    for file in files {
        let name = file.strip_prefix(&src).expect("under src").to_owned();
        let text = production_code(&fs::read_to_string(&file).expect("a source file"))
            .replace(BUILT_PATH.0, BUILT_PATH.1);
        for unreadable in UNREADABLE {
            assert!(
                !text.contains(unreadable),
                "{}: `{unreadable}` hides routes from the parity test",
                name.display()
            );
        }
        // `/api/v1`, already known to `web_api`.
        assert!(
            !text.contains(".nest(") || name == Path::new("api.rs"),
            "{}: `.nest(` hides the paths of its routes from the parity test",
            name.display()
        );
        let routes = routes_in(&text, &name);
        let owner = name.iter().next().expect("a first component");
        assert!(
            routes.is_empty()
                || ["api", "website", INFRASTRUCTURE]
                    .iter()
                    .any(|o| owner == *o),
            "{}: routes registered outside `api/` and `website/`",
            name.display()
        );
        if owner == application {
            found.extend(routes);
        }
    }
    assert!(!found.is_empty(), "no route found under src/{application}");
    found
}

/// The `.rs` files under `dir`.
fn rust_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(dir).expect("a source directory") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// `source` without its comment lines and its test module, which ends each file.
fn production_code(source: &str) -> String {
    source
        .lines()
        .take_while(|line| *line != "#[cfg(test)]")
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The routes registered with `.route("<path>", <method>(…)…)` in `text`.
fn routes_in(text: &str, file: &Path) -> Vec<Route> {
    let mut found = Vec::new();
    for call in text.split(".route(").skip(1) {
        let call = &call[..end_of_call(call)];
        let (path, methods) = call
            .trim_start()
            .strip_prefix('"')
            .and_then(|rest| rest.split_once('"'))
            .unwrap_or_else(|| panic!("{}: the path is no literal: {call}", file.display()));
        let words: Vec<&str> = methods
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        let before = found.len();
        for method in ["get", "post", "put", "patch", "delete"] {
            if words.contains(&method) {
                found.push(key(&method.to_ascii_uppercase(), path));
            }
        }
        assert!(
            found.len() > before,
            "{}: no method read for {path}",
            file.display()
        );
    }
    found
}

/// The place of the parenthesis that closes the call whose arguments start `text`.
fn end_of_call(text: &str) -> usize {
    let mut depth = 1_i32;
    text.char_indices()
        .find(|(_, c)| {
            depth += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            depth == 0
        })
        .map_or(text.len(), |(at, _)| at)
}
