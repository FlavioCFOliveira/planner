//! Architecture test of `docs/technical-spec/layered-architecture.md#dependency-rules`
//! (LA17, LA20, LA24).
//!
//! * every edge between planner crates, read from `cargo metadata --format-version 1` [S63],
//!   must be allowed: normal and build edges by the table, dev edges by the table plus the
//!   dev-dependency exceptions;
//! * a `pub struct` of an implementation crate (`planner-data-mariadb`, `planner-data-fs`,
//!   `planner-business`) must not be named in another crate's sources, except `planner-server`.
//!
//! External-crate bans are enforced by `cargo deny check bans` (`deny.toml`); TOQ-028 confirmed
//! that cargo-deny 0.22.0 accepts workspace members as `wrappers`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The server crates: every planner crate except the CLI and the test-only `planner-testkit`.
const SERVER_CRATES: [&str; 9] = [
    "planner-domain",
    "planner-business-contracts",
    "planner-business",
    "planner-data",
    "planner-data-mariadb",
    "planner-data-fs",
    "planner-web",
    "planner-api-types",
    "planner-server",
];

/// Implementation crates whose `pub struct` types only `planner-server` may name (LA20).
const IMPLEMENTATION_CRATES: [&str; 3] = [
    "planner-data-mariadb",
    "planner-data-fs",
    "planner-business",
];

/// "May depend on (planner crates)" column of the dependency-rules table.
fn allowed_table() -> BTreeMap<&'static str, Vec<&'static str>> {
    BTreeMap::from([
        ("planner-domain", vec![]),
        ("planner-business-contracts", vec!["planner-domain"]),
        (
            "planner-business",
            vec![
                "planner-domain",
                "planner-business-contracts",
                "planner-data",
            ],
        ),
        ("planner-data", vec!["planner-domain"]),
        (
            "planner-data-mariadb",
            vec!["planner-domain", "planner-data"],
        ),
        ("planner-data-fs", vec!["planner-domain", "planner-data"]),
        (
            "planner-web",
            vec![
                "planner-domain",
                "planner-business-contracts",
                "planner-api-types",
            ],
        ),
        ("planner-api-types", vec![]),
        (
            "planner-server",
            SERVER_CRATES
                .iter()
                .copied()
                .filter(|c| *c != "planner-server")
                .collect(),
        ),
        ("planner-cli", vec!["planner-api-types"]),
        (
            "planner-testkit",
            vec![
                "planner-domain",
                "planner-data",
                "planner-business-contracts",
            ],
        ),
    ])
}

/// Whether the edge `from` → `to` of the given cargo `kind` is allowed.
fn edge_allowed(from: &str, to: &str, kind: Option<&str>) -> bool {
    let table = allowed_table();
    let in_table = table.get(from).is_some_and(|deps| deps.contains(&to));
    match kind {
        Some("dev") => {
            in_table
                // Every server crate MAY take planner-testkit as a dev-dependency.
                || (SERVER_CRATES.contains(&from) && to == "planner-testkit")
                // planner-cli MAY take planner-testkit, and no other planner crate.
                || (from == "planner-cli" && to == "planner-testkit")
                // planner-server MAY take any planner crate as a dev-dependency.
                || (from == "planner-server" && to != "planner-server")
        }
        // Normal (`null`) and build edges are checked against the table only.
        _ => in_table,
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root above crates/planner-server")
        .to_path_buf()
}

fn metadata() -> Value {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(workspace_root().join("Cargo.toml"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("cargo metadata JSON")
}

/// A workspace package and its dependencies on planner crates.
struct Package {
    name: String,
    dir: PathBuf,
    /// (dependency name, cargo `kind`: `None` normal, `Some("dev")`, `Some("build")`).
    deps: Vec<(String, Option<String>)>,
}

/// Every workspace package.
fn planner_packages() -> Vec<Package> {
    let meta = metadata();
    let members: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .expect("workspace_members")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    meta["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .filter(|p| members.contains(p["id"].as_str().unwrap_or_default()))
        .map(|p| {
            let name = p["name"].as_str().expect("package name").to_owned();
            let dir = Path::new(p["manifest_path"].as_str().expect("manifest_path"))
                .parent()
                .expect("manifest directory")
                .to_path_buf();
            let deps = p["dependencies"]
                .as_array()
                .expect("dependencies")
                .iter()
                .filter_map(|d| {
                    let dep = d["name"].as_str()?;
                    dep.starts_with("planner-")
                        .then(|| (dep.to_owned(), d["kind"].as_str().map(str::to_owned)))
                })
                .collect();
            Package { name, dir, deps }
        })
        .collect()
}

#[test]
fn planner_crate_edges_follow_the_dependency_rules() {
    let packages = planner_packages();
    let table = allowed_table();
    let mut violations = Vec::new();
    for Package { name, deps, .. } in &packages {
        assert!(
            table.contains_key(name.as_str()),
            "workspace crate `{name}` is not in the dependency-rules table"
        );
        for (dep, kind) in deps {
            if !edge_allowed(name, dep, kind.as_deref()) {
                violations.push(format!(
                    "{name} -> {dep} ({} dependency)",
                    kind.as_deref().unwrap_or("normal")
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "edges forbidden by layered-architecture.md#dependency-rules:\n  {}",
        violations.join("\n  ")
    );
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Names declared as `pub struct <Name>` in the crate's `src`.
fn pub_structs(crate_dir: &Path) -> BTreeSet<String> {
    let mut files = Vec::new();
    rust_files(&crate_dir.join("src"), &mut files);
    let mut names = BTreeSet::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("read source file");
        for line in text.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("pub struct ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    names.insert(name);
                }
            }
        }
    }
    names
}

/// Whether `ident` appears in `text` as a whole identifier.
fn names_identifier(text: &str, ident: &str) -> bool {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(ident).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + ident.len()..].chars().next();
        !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
    })
}

#[test]
fn implementation_types_are_named_only_in_their_crate_and_planner_server() {
    let packages = planner_packages();
    let mut violations = Vec::new();
    for owner in packages
        .iter()
        .filter(|p| IMPLEMENTATION_CRATES.contains(&p.name.as_str()))
    {
        let names = pub_structs(&owner.dir);
        for other in packages
            .iter()
            .filter(|p| p.name != owner.name && p.name != "planner-server")
        {
            let mut files = Vec::new();
            rust_files(&other.dir.join("src"), &mut files);
            rust_files(&other.dir.join("tests"), &mut files);
            for file in files {
                let text = fs::read_to_string(&file).expect("read source file");
                for name in names.iter().filter(|n| names_identifier(&text, n)) {
                    violations.push(format!(
                        "{}::{name} named in {}",
                        owner.name,
                        file.display()
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "implementation types named outside their crate and planner-server (LA20):\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn identifier_matching_ignores_longer_identifiers() {
    assert!(names_identifier("let s: PhotoStore = x;", "PhotoStore"));
    assert!(!names_identifier("trait IPhotoStore {}", "PhotoStore"));
    assert!(!names_identifier("PhotoStoreConfig", "PhotoStore"));
}
