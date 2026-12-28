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
//!   identifier of the same name, a comment or a string literal does not;
//! * the barriers between the layers that the crate edges cannot show (CLAUDE.md, Layers): the
//!   tags of a Work Item and the refusals of each shared rule have one file, the business units
//!   share only internal components, the business layer holds no storage name, the data layer
//!   and the domain read no clock, the server calls the data layer only to build it, and the
//!   applications ask the domain for no rule of the kinds of Work Items and build none of its
//!   values.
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
    lex(text).0
}

/// The string literals of Rust source, raw and byte strings included, without their quotes and
/// as written, escapes included; those of comments are not literals.
fn literals(text: &str) -> Vec<String> {
    lex(text).1
}

/// The tokens and the string literals of Rust source ([`tokens`], [`literals`]).
fn lex(text: &str) -> (Vec<Token>, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut strings = Vec::new();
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
            let raw: String = chars[i..end].iter().collect();
            strings.push(
                raw.trim_start_matches(['b', 'r'])
                    .trim_matches(['#', '"'])
                    .to_owned(),
            );
            i = end;
        } else if c == '"' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            strings.push(chars[start..i.min(chars.len())].iter().collect());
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
    (out, strings)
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

/// The source files of `src/` of the crate `name`, each with its path from `src/` and its text
/// without the unit tests, which every file keeps at its end.
fn production_sources(name: &str) -> Vec<(String, String)> {
    let src = workspace_root().join("crates").join(name).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(!files.is_empty(), "{name} has sources");
    let mut sources: Vec<(String, String)> = files
        .iter()
        .map(|file| {
            let path = file.strip_prefix(&src).expect("a file of src/");
            let text = fs::read_to_string(file).expect("read source file");
            let path = path.to_string_lossy().replace('\\', "/");
            (path, without_tests(&text).to_owned())
        })
        .collect();
    sources.sort();
    sources
}

/// `text` up to its unit tests.
fn without_tests(text: &str) -> &str {
    text.split("\n#[cfg(test)]\nmod ").next().unwrap_or(text)
}

/// Refusal codes of a rule that several operations share, with the one file of
/// `planner-business/src` that raises them, so that the rule is written once.
const REFUSAL_DOORS: [(&str, &[&str]); 2] = [
    (
        "internal/assignment.rs",
        &[
            "SprKindNotAllowed",
            "RelKindNotAllowed",
            "SprAssignmentFrozen",
            "RelAssignmentFrozen",
        ],
    ),
    (
        "internal/last_holders.rs",
        &["AccLastOwner", "AccLastAdmin"],
    ),
];

/// The codes of `codes` that `text` names.
fn codes_named(text: &str, codes: &[&'static str]) -> BTreeSet<&'static str> {
    let toks = tokens(text);
    codes
        .iter()
        .copied()
        .filter(|code| toks.contains(&Token::Ident((*code).to_owned())))
        .collect()
}

/// CLAUDE.md, Layers: each rule is written once. Which Work Item may join or leave a Sprint or a
/// Release (FR-SPR-011, FR-SPR-020, FR-REL-007, FR-REL-015), and who may not be the last to leave
/// (FR-ACC-014, FR-ACC-016, FR-IDN-018, FR-IDN-020), are each decided in one file.
#[test]
fn the_refusals_of_a_shared_rule_are_raised_in_one_file() {
    let sources = production_sources("planner-business");
    let mut violations = Vec::new();
    for (door, codes) in REFUSAL_DOORS {
        for (path, text) in &sources {
            let named = codes_named(text, codes);
            if path == door {
                assert_eq!(named.len(), codes.len(), "{door} raises {named:?}");
            } else {
                violations.extend(
                    named
                        .iter()
                        .map(|code| format!("{code} in {path}, not {door}")),
                );
            }
        }
    }
    assert!(
        violations.is_empty(),
        "a shared rule decided in a second place:\n  {}",
        violations.join("\n  ")
    );
}

/// The functions of the domain that say what a kind of Work Item admits (BR-WI-014, FR-SPR-011,
/// FR-REL-007).
const KIND_RULES: [&str; 8] = [
    "may_have_parent_of",
    "may_have_parent",
    "allowed_parent_kinds",
    "common_parent_kinds",
    "allowed_child_kinds",
    "longest_parent_chain",
    "may_join_sprint",
    "may_join_release",
];

/// The rules of [`KIND_RULES`] that `text`, a Rust source or a template, calls.
fn kind_rules_called(text: &str) -> Vec<&'static str> {
    let name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    KIND_RULES
        .into_iter()
        .filter(|rule| {
            text.match_indices(rule).any(|(at, _)| {
                !text[..at].ends_with(name) && text[at + rule.len()..].starts_with('(')
            })
        })
        .collect()
}

/// CLAUDE.md, Layers; layered-architecture.md LA29: an application decides nothing. Neither its
/// code nor its templates ask the domain what a kind admits: the business layer says it in what it
/// returns.
#[test]
fn the_applications_ask_no_rule_of_the_kinds() {
    let mut sources = production_sources("planner-web");
    let templates = workspace_root().join("crates/planner-web/templates");
    let mut folders = vec![templates];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("read the templates") {
            let path = entry.expect("a template").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let text = fs::read_to_string(&path).expect("read a template");
                sources.push((path.to_string_lossy().into_owned(), text));
            }
        }
    }
    assert!(
        sources
            .iter()
            .any(|(path, _)| path.ends_with("wi_bulk.html"))
    );
    let violations: Vec<String> = sources
        .iter()
        .flat_map(|(path, text)| {
            kind_rules_called(text)
                .into_iter()
                .map(move |rule| format!("{rule} in {path}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "a rule of the kinds asked by an application (LA29):\n  {}",
        violations.join("\n  ")
    );
}

/// The values that `text` builds from a text or a number with a type it takes from
/// `planner-domain`.
fn domain_values_built(text: &str) -> Vec<String> {
    let toks = tokens(text);
    let mut types = BTreeSet::new();
    for (i, w) in toks.windows(2).enumerate() {
        if matches!(w, [Token::Ident(root), Token::PathSep] if root == "planner_domain") {
            path_tree(&toks, i + 2, &mut types);
        }
    }
    toks.windows(4)
        .filter_map(|w| match w {
            [
                Token::Ident(ty),
                Token::PathSep,
                Token::Ident(function),
                Token::Punct('('),
            ] if types.contains(ty)
                && (function == "new"
                    || function == "from_literal"
                    || function.starts_with("parse")) =>
            {
                Some(format!("{ty}::{function}"))
            }
            _ => None,
        })
        .collect()
}

/// CLAUDE.md, Layers; layered-architecture.md LA10, LA21: only the business layer builds the types
/// of the domain from input; an application passes the input on, and reads them in the outputs.
#[test]
fn the_applications_build_no_domain_value() {
    let violations: Vec<String> = production_sources("planner-web")
        .iter()
        .flat_map(|(path, text)| {
            domain_values_built(text)
                .into_iter()
                .map(move |value| format!("{value} in planner-web/src/{path}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "a domain value built by an application (LA10, LA21):\n  {}",
        violations.join("\n  ")
    );
}

/// The modules of the crate root that `text` reaches through `root::`, `root` being one of
/// `roots`: the first segment of a path, or each first segment of a use tree.
fn root_modules(text: &str, roots: &[&[&str]]) -> BTreeSet<String> {
    let toks = tokens(text);
    let mut found = BTreeSet::new();
    for root in roots {
        let prefix: Vec<Token> = root
            .iter()
            .flat_map(|segment| [Token::Ident((*segment).to_owned()), Token::PathSep])
            .collect();
        for start in 0..toks.len() {
            if !toks[start..].starts_with(&prefix) || start > 0 && toks[start - 1] == Token::PathSep
            {
                continue;
            }
            let rest = &toks[start + prefix.len()..];
            match rest.first() {
                Some(Token::Ident(module)) => {
                    found.insert(module.clone());
                }
                Some(Token::Punct('{')) => {
                    let mut depth = 0_usize;
                    let mut first = true;
                    for tok in rest {
                        match tok {
                            Token::Punct('{') => depth += 1,
                            Token::Punct('}') => depth -= 1,
                            Token::Punct(',') if depth == 1 => first = true,
                            Token::Ident(module) if depth == 1 && first => {
                                found.insert(module.clone());
                                first = false;
                            }
                            _ => {}
                        }
                        if depth == 0 {
                            break;
                        }
                    }
                }
                Some(Token::Punct('*')) => {
                    found.insert("*".to_owned());
                }
                _ => {}
            }
        }
    }
    found
}

/// layered-architecture.md LA14: a unit does not use another unit, nor an internal component a
/// unit; what several units share is an internal component.
#[test]
fn the_business_units_share_only_internal_components() {
    let mut violations = Vec::new();
    for (path, text) in production_sources("planner-business") {
        let roots: &[&[&str]] = if path.contains('/') {
            &[&["crate"], &["super", "super"]]
        } else {
            &[&["crate"], &["super"]]
        };
        violations.extend(
            root_modules(&text, roots)
                .into_iter()
                .filter(|module| module != "internal" && module != "super")
                .map(|module| format!("crate::{module} in {path}")),
        );
    }
    assert!(
        violations.is_empty(),
        "a unit used outside its own file (LA14):\n  {}",
        violations.join("\n  ")
    );
}

/// The storage names of `text`: a literal that names a constraint (`uq_…`, `fk_…`, `ck_…`) or
/// builds the name of a project database (`planner_{…}`).
fn storage_names(text: &str) -> Vec<String> {
    literals(text)
        .into_iter()
        .filter(|literal| {
            literal.contains("planner_{")
                || literal
                    .split(|c: char| !is_ident_continue(c))
                    .any(|word| ["uq_", "fk_", "ck_"].iter().any(|p| word.starts_with(p)))
        })
        .collect()
}

/// layered-architecture.md LA12, LA13: the names of the constraints reach the business layer only
/// through the generated mapping, and that of a database through the data layer.
#[test]
fn the_business_layer_holds_no_storage_name() {
    let violations: Vec<String> = production_sources("planner-business")
        .iter()
        .flat_map(|(path, text)| {
            storage_names(text)
                .into_iter()
                .map(move |name| format!("{name:?} in {path}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "storage names in the business layer:\n  {}",
        violations.join("\n  ")
    );
}

/// The readings of a clock in `text`: a call of `<Type>::now…`, or an SQL function that gives the
/// server's instant.
fn clock_readings(text: &str) -> Vec<String> {
    let toks = tokens(text);
    let calls = toks.windows(4).filter_map(|w| match w {
        [
            Token::Ident(ty),
            Token::PathSep,
            Token::Ident(name),
            Token::Punct('('),
        ] if name == "now" || name.starts_with("now_") => Some(format!("{ty}::{name}")),
        _ => None,
    });
    let sql = literals(text).into_iter().filter(|literal| {
        let upper = literal.to_uppercase();
        [
            "NOW(",
            "SYSDATE(",
            "CURDATE(",
            "CURTIME(",
            "UTC_TIMESTAMP",
            "UTC_DATE",
            "UTC_TIME",
            "CURRENT_TIMESTAMP",
            "CURRENT_DATE",
            "CURRENT_TIME",
            "UNIX_TIMESTAMP(",
        ]
        .iter()
        .any(|function| upper.contains(function))
    });
    calls.chain(sql).collect()
}

/// layered-architecture.md R6: the clock is a business concern. The data layer is given every
/// instant it writes or compares, and the domain types read none.
#[test]
fn the_data_layer_and_the_domain_read_no_clock() {
    let mut violations = Vec::new();
    for name in [
        "planner-domain",
        "planner-data",
        "planner-data-mariadb",
        "planner-data-fs",
    ] {
        for (path, text) in production_sources(name) {
            violations.extend(
                clock_readings(&text)
                    .into_iter()
                    .map(|reading| format!("{reading} in {name}/src/{path}")),
            );
        }
    }
    assert!(
        violations.is_empty(),
        "a clock read below the business layer (R6):\n  {}",
        violations.join("\n  ")
    );
}

/// The crates of the data layer, as the sources name them.
const DATA_ROOTS: [&str; 3] = ["planner_data", "planner_data_mariadb", "planner_data_fs"];

/// The index after an optional `&`, `mut`, `Arc<` or `Arc::new(` at `toks[i]`.
fn after_wrapper(toks: &[Token], mut i: usize) -> usize {
    loop {
        i += match &toks[i.min(toks.len())..] {
            [Token::Punct('&'), ..] => 1,
            [Token::Ident(kw), ..] if kw == "mut" => 1,
            [Token::Ident(arc), Token::Punct('<'), ..] if arc == "Arc" => 2,
            [
                Token::Ident(arc),
                Token::PathSep,
                Token::Ident(new),
                Token::Punct('('),
                ..,
            ] if arc == "Arc" && new == "new" => 4,
            _ => return i,
        };
    }
}

/// The calls of `text` on the data layer other than to build a part of it: a function of a data
/// type or module besides `new` and `lazy_pool`, and a method besides `clone` of a value whose
/// type, or whose construction, names a data type.
fn data_calls(text: &str) -> BTreeSet<String> {
    let toks = tokens(text);
    let mut names = BTreeSet::new();
    for (i, tok) in toks.iter().enumerate() {
        if let Token::Ident(root) = tok
            && DATA_ROOTS.contains(&root.as_str())
            && toks.get(i + 1) == Some(&Token::PathSep)
        {
            // What the path or the use tree brings into scope: its last segments, not the modules
            // on the way (`config` of `planner_data_mariadb::config::MariaDbConfig`).
            let end = path_tree(&toks, i + 2, &mut BTreeSet::new());
            for at in i + 2..end {
                if let Token::Ident(name) = &toks[at]
                    && toks.get(at + 1) != Some(&Token::PathSep)
                {
                    names.insert(name.clone());
                }
            }
            names.insert(root.clone());
        }
    }
    let is_data =
        |i: usize| matches!(toks.get(i), Some(Token::Ident(name)) if names.contains(name));
    let mut values = BTreeSet::new();
    let mut found = BTreeSet::new();
    for (i, tok) in toks.iter().enumerate() {
        let Token::Ident(ident) = tok else { continue };
        match toks.get(i + 1) {
            // `value: Type`, a field or a parameter; `let value = Type::new(…)`.
            Some(Token::Punct(':' | '=')) if is_data(after_wrapper(&toks, i + 2)) => {
                values.insert(ident.clone());
            }
            _ => {}
        }
        // `Type::function(`, from the first segment of the path.
        if is_data(i) && (i == 0 || toks[i - 1] != Token::PathSep) {
            let mut end = i;
            while toks.get(end + 1) == Some(&Token::PathSep)
                && matches!(toks.get(end + 2), Some(Token::Ident(_)))
            {
                end += 2;
            }
            if let (Token::Ident(function), Some(Token::Punct('('))) =
                (&toks[end], toks.get(end + 1))
                && function.starts_with(char::is_lowercase)
                && !["new", "lazy_pool"].contains(&function.as_str())
            {
                found.insert(format!("{ident}…{function}()"));
            }
        }
    }
    for w in toks.windows(4) {
        if let [
            Token::Ident(value),
            Token::Punct('.'),
            Token::Ident(method),
            Token::Punct('('),
        ] = w
            && values.contains(value)
            && method != "clone"
        {
            found.insert(format!("{value}.{method}()"));
        }
    }
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA20: the application uses the business layer only.
/// The container names the data layer, and only to build it.
#[test]
fn the_server_only_builds_the_data_layer() {
    let mut violations = Vec::new();
    for (path, text) in production_sources("planner-server") {
        if path == "container.rs" {
            violations.extend(
                data_calls(&text)
                    .into_iter()
                    .map(|call| format!("{call} in {path}")),
            );
        } else {
            let toks = tokens(&text);
            violations.extend(toks.windows(2).filter_map(|w| match w {
                [Token::Ident(root), Token::PathSep] if DATA_ROOTS.contains(&root.as_str()) => {
                    Some(format!("{root}:: in {path}"))
                }
                _ => None,
            }));
        }
    }
    assert!(
        violations.is_empty(),
        "the data layer used by the server (LA20):\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn the_searches_of_the_barriers_find_every_form() {
    let codes = ["AccLastOwner"];
    assert_eq!(codes_named("Err(Code::AccLastOwner)", &codes).len(), 1);
    assert_eq!(
        codes_named("// AccLastOwner\n\"AccLastOwner\"", &codes).len(),
        0
    );

    assert_eq!(
        kind_rules_called("{% if kind.may_join_sprint() %}"),
        ["may_join_sprint"]
    );
    assert_eq!(
        kind_rules_called("WorkItemKind::allowed_child_kinds(kind)"),
        ["allowed_child_kinds"]
    );
    assert_eq!(
        kind_rules_called("problem.allowed_parent_kinds = x; xmay_join_sprint()"),
        Vec::<&str>::new()
    );

    let head = "use planner_domain::{enums::WorkItemKind, values::ProjectName};\n";
    let built = |body: &str| domain_values_built(&format!("{head}{body}"));
    assert_eq!(built("ProjectName::new(p)"), ["ProjectName::new"]);
    assert_eq!(
        built("WorkItemKind::from_literal(text)"),
        ["WorkItemKind::from_literal"]
    );
    assert_eq!(
        domain_values_built("planner_domain::values::Title::new(t)"),
        ["Title::new"]
    );
    assert_eq!(
        built("// ProjectName::new(p)\nWeb::new(p); LinkRole::from_literal(t); name.as_str()"),
        Vec::<String>::new()
    );

    let modules = |text: &str| -> Vec<String> {
        root_modules(text, &[&["crate"], &["super"]])
            .into_iter()
            .collect()
    };
    assert_eq!(modules("use crate::boards::x;"), ["boards"]);
    assert_eq!(
        modules("Err(crate::access::user_deactivated())"),
        ["access"]
    );
    assert_eq!(
        modules("use crate::{internal::{calls, unit::Deps}, views as v, tags::*};"),
        ["internal", "tags", "views"]
    );
    assert_eq!(modules("use super::bulk;"), ["bulk"]);
    assert_eq!(
        modules("// crate::boards\nlet s = \"crate::tags\";"),
        Vec::<String>::new()
    );

    for text in [
        r#"DataError::UniqueViolation { constraint: "uq_users_idp_subject" }"#,
        r##"let s = r#"refused by fk_work_items_sprint"#;"##,
        r#"format!("planner_{}", project)"#,
        r#"format!("planner_{project}")"#,
    ] {
        assert_eq!(storage_names(text).len(), 1, "{text}");
    }
    for text in [
        r#""planner::migration" "check_x" "truck_1""#,
        "// \"uq_users_idp_subject\"\nlet a = b;",
    ] {
        assert_eq!(storage_names(text), Vec::<String>::new(), "{text}");
    }

    for text in [
        "file.set_modified(SystemTime::now())",
        "time::OffsetDateTime::now_utc()",
        r#"query("UPDATE t SET at = now(3)")"#,
        r#"query("SELECT utc_timestamp")"#,
    ] {
        assert_eq!(clock_readings(text).len(), 1, "{text}");
    }
    assert_eq!(
        clock_readings("// SystemTime::now()\nlet known = is_known(now);"),
        Vec::<String>::new()
    );

    let head = "use planner_data_mariadb::{pool::{RuntimePool, lazy_pool}, backend::DataSource};\n";
    let calls = |body: &str| data_calls(&format!("{head}{body}")).len();
    for body in [
        "struct C { pool: RuntimePool } fn f(c: C) { self.pool.close() }",
        "fn f(pool: &RuntimePool) { pool.close() }",
        "let pool = lazy_pool(&db); pool.close();",
        "let source = Arc::new(DataSource::new(pool.clone())); source.ping();",
        "planner_data_mariadb::pool::open_pool(&db);",
        "DataSource::ping(&source);",
    ] {
        assert_eq!(calls(body), 1, "{body}");
    }
    assert_eq!(
        calls("struct W { origin: pool.origin.clone() } origin.as_str();"),
        0
    );
    assert_eq!(
        calls("let pool = lazy_pool(&db); let s = Arc::new(DataSource::new(pool.clone())); f(s);"),
        0
    );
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
