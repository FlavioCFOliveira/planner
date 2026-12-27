//! Architecture test of `docs/technical-spec/layered-architecture.md#dependency-rules`
//! (LA17, LA20, LA24).
//!
//! * every edge between planner crates, read from `cargo metadata --format-version 1` [S63],
//!   must be allowed: normal and build edges by the table, dev edges by the table plus the
//!   dev-dependency exceptions;
//! * a `pub struct` of an implementation crate (`planner-data-mariadb`, `planner-data-fs`,
//!   `planner-business`) must not be named in another crate's sources, except `planner-server`.
//!   A name counts when it is reached through the implementation crate (a path or `use` tree
//!   rooted at the crate, its Cargo rename or an alias of it, or a glob import of it); a bare
//!   identifier of the same name, a comment or a string literal does not.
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
    /// Dependency name → its Cargo rename, the identifier the sources use instead.
    renames: BTreeMap<String, String>,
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
            let renames = p["dependencies"]
                .as_array()
                .expect("dependencies")
                .iter()
                .filter_map(|d| {
                    let dep = d["name"].as_str()?;
                    let rename = d["rename"].as_str()?;
                    dep.starts_with("planner-")
                        .then(|| (dep.to_owned(), rename.replace('-', "_")))
                })
                .collect();
            Package {
                name,
                dir,
                deps,
                renames,
            }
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

/// A token of the light Rust lexer used by [`implementation_names_used`]: comments, string and
/// character literals and numbers are dropped, so only code is matched.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    PathSep,
    Punct(char),
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The end (exclusive) of a raw string literal whose `r` is at `i`, if one starts there.
fn raw_string_end(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while chars.get(j) == Some(&'#') {
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    let hashes = j - i - 1;
    let mut k = j + 1;
    while k < chars.len() {
        if chars[k] == '"' && (1..=hashes).all(|h| chars.get(k + h) == Some(&'#')) {
            return Some(k + 1 + hashes);
        }
        k += 1;
    }
    Some(chars.len())
}

/// Tokenises Rust source, skipping whitespace, comments (nested block comments included),
/// string, byte-string, raw-string and character literals, and numeric literals.
fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0usize;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if let Some(end) = (c == 'r')
            .then(|| raw_string_end(&chars, i))
            .flatten()
            .or_else(|| {
                (c == 'b' && next == Some('r'))
                    .then(|| raw_string_end(&chars, i + 1))
                    .flatten()
            })
        {
            i = end;
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c == '\'' {
            if next == Some('\\') {
                i += 2;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if chars.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                // A lifetime or a label: its name is lexed as an identifier, which is harmless.
                i += 1;
            }
        } else if is_ident_start(c) {
            let start = i;
            while i < chars.len() && is_ident_continue(chars[i]) {
                i += 1;
            }
            out.push(Token::Ident(chars[start..i].iter().collect()));
        } else if c.is_ascii_digit() {
            while i < chars.len() && is_ident_continue(chars[i]) {
                i += 1;
            }
        } else if c == ':' && next == Some(':') {
            out.push(Token::PathSep);
            i += 2;
        } else {
            out.push(Token::Punct(c));
            i += 1;
        }
    }
    out
}

/// Collects every identifier of the path or use tree that starts at `toks[i]` (just after a
/// `root::`), `*` for a glob; returns the index after the tree.
fn path_tree(toks: &[Token], mut i: usize, out: &mut BTreeSet<String>) -> usize {
    match toks.get(i) {
        Some(Token::Ident(segment)) => {
            out.insert(segment.clone());
            i += 1;
            match toks.get(i) {
                Some(Token::PathSep) => path_tree(toks, i + 1, out),
                Some(Token::Ident(kw)) if kw == "as" => i + 2,
                _ => i,
            }
        }
        Some(Token::Punct('*')) => {
            out.insert("*".to_owned());
            i + 1
        }
        Some(Token::Punct('{')) => {
            i += 1;
            loop {
                match toks.get(i) {
                    None => return i,
                    Some(Token::Punct('}')) => return i + 1,
                    Some(Token::Punct(',')) => i += 1,
                    Some(_) => {
                        let after = path_tree(toks, i, out);
                        i = if after == i { i + 1 } else { after };
                    }
                }
            }
        }
        _ => i,
    }
}

/// The names of `names` that `text` really uses from the crate whose identifier roots are
/// `roots` (its crate name and any Cargo rename): through a path that starts with a root
/// (`planner_business::units::Clock`, `use planner_business::{Clock, units::X}`), or through
/// an alias of a root (`use planner_business as pb;`, `extern crate planner_business as pb;`).
/// A glob import of the crate is reported as `*`. A bare identifier is not a use: it may be
/// another crate's item of the same name (`governor::clock::Clock`) or a comment.
fn implementation_names_used(
    text: &str,
    roots: &BTreeSet<String>,
    names: &BTreeSet<String>,
) -> BTreeSet<String> {
    let toks = tokens(text);
    let mut roots = roots.clone();
    loop {
        let aliases: Vec<String> = toks
            .windows(3)
            .filter_map(|w| match w {
                [Token::Ident(root), Token::Ident(kw), Token::Ident(alias)]
                    if kw == "as" && roots.contains(root) && alias != "_" =>
                {
                    Some(alias.clone())
                }
                _ => None,
            })
            .filter(|alias| !roots.contains(alias))
            .collect();
        if aliases.is_empty() {
            break;
        }
        roots.extend(aliases);
    }
    let mut used = BTreeSet::new();
    for (i, tok) in toks.iter().enumerate() {
        if let Token::Ident(root) = tok
            && roots.contains(root)
            && toks.get(i + 1) == Some(&Token::PathSep)
        {
            path_tree(&toks, i + 2, &mut used);
        }
    }
    used.retain(|n| n == "*" || names.contains(n));
    used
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
            let mut roots = BTreeSet::from([owner.name.replace('-', "_")]);
            roots.extend(other.renames.get(&owner.name).cloned());
            let mut files = Vec::new();
            rust_files(&other.dir.join("src"), &mut files);
            rust_files(&other.dir.join("tests"), &mut files);
            for file in files {
                let text = fs::read_to_string(&file).expect("read source file");
                for name in implementation_names_used(&text, &roots, &names) {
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

/// The one file of `planner-business` that writes the tags of a Work Item (BR-TAG-003).
const TAG_DOOR: &str = "internal/tag_names.rs";

/// The writes of `text` that only [`TAG_DOOR`] may make: `create` or `delete` of `work_item_tags`
/// and `update` of `tags`, through the plumbing module (`tags::update`, imported by name, by a
/// glob or with the module renamed) or the repository (`repositories.tags().update`).
fn tag_writes(text: &str) -> BTreeSet<String> {
    let toks = tokens(text);
    let mut found = BTreeSet::new();
    for (i, tok) in toks.iter().enumerate() {
        let Token::Ident(table) = tok else { continue };
        let writes: &[&str] = match table.as_str() {
            "work_item_tags" => &["create", "delete", "*"],
            "tags" => &["update", "*"],
            _ => continue,
        };
        let mut names = BTreeSet::new();
        match &toks[i + 1..] {
            [Token::PathSep, ..] => {
                path_tree(&toks, i + 2, &mut names);
            }
            [
                Token::Punct('('),
                Token::Punct(')'),
                Token::Punct('.'),
                Token::Ident(name),
                ..,
            ]
            | [Token::Punct('.'), Token::Ident(name), ..] => {
                names.insert(name.clone());
            }
            [Token::Ident(kw), Token::Ident(_), ..] if kw == "as" => {
                names.insert("*".to_owned());
            }
            _ => {}
        }
        found.extend(
            names
                .iter()
                .filter(|name| writes.contains(&name.as_str()))
                .map(|name| format!("{table}::{name}")),
        );
    }
    found
}

/// data-integrity-and-concurrency.md, One tag of each name: every write that can give a Work Item
/// two tags of one name goes through one file, which checks the rule.
#[test]
fn the_tags_of_a_work_item_are_written_in_one_file() {
    let src = workspace_root().join("crates/planner-business/src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut door = BTreeSet::new();
    let mut violations = Vec::new();
    for file in files {
        let writes = tag_writes(&fs::read_to_string(&file).expect("read source file"));
        if file == src.join(TAG_DOOR) {
            door = writes;
        } else {
            violations.extend(
                writes
                    .iter()
                    .map(|write| format!("{write} in {}", file.display())),
            );
        }
    }
    assert!(
        violations.is_empty(),
        "tags written outside {TAG_DOOR} (BR-TAG-003):\n  {}",
        violations.join("\n  ")
    );
    let all = [
        "tags::update",
        "work_item_tags::create",
        "work_item_tags::delete",
    ];
    assert!(door.iter().eq(all), "{door:?}");
}

#[test]
fn a_write_of_tags_is_found_however_it_is_written() {
    for text in [
        "work_item_tags::create::<B, P::WorkItemTags>(r, tx, name, &row)",
        "work_item_tags :: delete(r)",
        "use plumbing::project::work_item_tags::{list, create};",
        "use plumbing::project::{tags as t, work_items};",
        "use plumbing::project::tags::*;",
        "repositories.work_item_tags().delete(tx, name, &key)",
        "self.work_item_tags.create(tx, name, &row)",
        "tags::update::<B, P::Tags>(r, tx, name, &tag)",
    ] {
        assert_eq!(tag_writes(text).len(), 1, "{text}");
    }
    for text in [
        "work_item_tags::list_locked(r); tags::create(r); tags::delete(r); tags::get(r)",
        "// work_item_tags::create\nlet s = \"tags::update\";",
        "use plumbing::project::{tags, work_item_tags};",
        "repositories.tags().get(tx); work_items::update(r)",
    ] {
        assert_eq!(tag_writes(text), BTreeSet::new(), "{text}");
    }
}

#[test]
fn only_paths_from_the_implementation_crate_are_uses() {
    let roots = BTreeSet::from(["planner_business".to_owned()]);
    let names: BTreeSet<String> = ["Clock", "Fields", "PhotoStore"].map(str::to_owned).into();
    let used = |text: &str| -> Vec<String> {
        implementation_names_used(text, &roots, &names)
            .into_iter()
            .collect()
    };
    let none: Vec<String> = Vec::new();
    // Not uses: bare identifiers, other crates' items, comments, literals, longer names.
    assert_eq!(used("trait Clock {} fn f(c: impl Clock) {}"), none);
    assert_eq!(used("use governor::clock::{Clock, DefaultClock};"), none);
    assert_eq!(
        used("// planner_business::Clock\n/* use planner_business::Clock; */"),
        none
    );
    assert_eq!(
        used(r##"let s = "planner_business::Clock"; let r = r#"planner_business::Clock"#;"##),
        none
    );
    assert_eq!(
        used("use planner_business_contracts::Clock; struct PhotoStoreConfig;"),
        none
    );
    assert_eq!(used("use planner_business as _;"), none);
    // Uses: imports, qualified paths, nested trees, aliases, globs.
    assert_eq!(used("use planner_business::Clock;"), ["Clock"]);
    assert_eq!(
        used("use planner_business::{units::{Clock, X}, Fields as F};"),
        ["Clock", "Fields"]
    );
    assert_eq!(
        used("let c = ::planner_business::units::Clock::<u8>::new();"),
        ["Clock"]
    );
    assert_eq!(
        used("use planner_business as pb;\nfn f(_: pb::PhotoStore) {}"),
        ["PhotoStore"]
    );
    assert_eq!(
        used("extern crate planner_business as pb; use pb::Clock;"),
        ["Clock"]
    );
    assert_eq!(used("use planner_business::units::*;"), ["*"]);
}
