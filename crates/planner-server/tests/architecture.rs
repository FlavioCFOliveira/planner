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
//!   and the domain read no clock, the server calls the data layer only to build it, the
//!   applications ask the domain for no rule of the kinds of Work Items and build none of its
//!   values, nor a refusal of the business layer, nor a right from another, their templates test no
//!   state or kind, only the address writer holds the vocabulary of the filter, and the clients, the
//!   CLI and `planner.js`, refuse no value and hold no list or limit of their own;
//! * every place where `planner.js`, a template or the code behind the templates compares, chooses,
//!   orders or calculates was reviewed (`architecture/presentation.rs`).
//!
//! External-crate bans are enforced by `cargo deny check bans` (`deny.toml`); TOQ-028 confirmed
//! that cargo-deny 0.22.0 accepts workspace members as `wrappers`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

#[path = "architecture/presentation.rs"]
mod presentation;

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

/// The functions of `tables` that `text` calls by their path, `table::function`.
fn table_calls(text: &str, tables: &[&str]) -> BTreeSet<String> {
    tokens(text)
        .windows(3)
        .filter_map(|window| match window {
            [Token::Ident(table), Token::PathSep, Token::Ident(function)]
                if tables.contains(&table.as_str()) =>
            {
                Some(format!("{table}::{function}"))
            }
            _ => None,
        })
        .collect()
}

/// data-integrity-and-concurrency.md L3: the columns and the cards of the boards are the last rows an
/// operation on a Work Item locks, the columns first, in ascending id. One file locks them, in that
/// order, so no operation can take one of them earlier.
#[test]
fn the_columns_and_the_cards_are_locked_in_one_file() {
    const DOOR: &str = "internal/cards.rs";
    let locks = |text: &str| {
        let mut calls = table_calls(text, &["board_columns", "board_cards"]);
        calls.retain(|call| call.ends_with("_locked"));
        calls
    };
    let violations: Vec<String> = production_sources("planner-business")
        .iter()
        .filter(|(path, _)| path != DOOR)
        .flat_map(|(path, text)| {
            locks(text)
                .into_iter()
                .map(move |c| format!("{c} in {path}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "columns or cards locked outside {DOOR} (L3):\n  {}",
        violations.join("\n  ")
    );
    assert_eq!(
        locks("board_cards::get_locked::<B, C>(r); board_cards::list_all(r)"),
        BTreeSet::from(["board_cards::get_locked".to_owned()])
    );
}

/// Writes that need a lock on more than the rows they write, with the function that takes it.
const LOCKED_WRITES: [(&str, &[&str]); 2] = [
    // L11: the boards, their columns, the edit of a tag's name or value and the deletion of a tag, alone
    // in the project.
    (
        "check_write_alone",
        &[
            "boards::create",
            "boards::update",
            "boards::delete",
            "board_columns::create",
            "board_columns::update",
            "board_columns::delete",
            "tags::delete",
            "tag_names::update_tag",
        ],
    ),
    // L12: the links, and the Work Items at their ends.
    (
        "lock_relations",
        &[
            "blockings::create",
            "blockings::delete",
            "work_items::delete",
        ],
    ),
];

/// data-integrity-and-concurrency.md L11, L12: a file that makes one of these writes takes their lock.
#[test]
fn a_write_that_needs_a_wider_lock_takes_it() {
    let tables = [
        "boards",
        "board_columns",
        "tags",
        "tag_names",
        "blockings",
        "work_items",
    ];
    let sources = production_sources("planner-business");
    for (lock, writes) in LOCKED_WRITES {
        let mut made = BTreeSet::new();
        for (path, text) in &sources {
            let mut calls = table_calls(text, &tables);
            calls.retain(|call| writes.contains(&call.as_str()));
            assert!(
                calls.is_empty() || tokens(text).contains(&Token::Ident(lock.to_owned())),
                "{path} makes {calls:?} without {lock}"
            );
            made.extend(calls);
        }
        assert_eq!(made.len(), writes.len(), "{lock}: only {made:?} are made");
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
const REFUSAL_DOORS: [(&str, &[&str]); 3] = [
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
    ("internal/refusal.rs", &["WiParentNotAllowed"]),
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
/// (FR-ACC-014, FR-ACC-016, FR-IDN-018, FR-IDN-020), are each decided in one file; what the refusal
/// of a parent names (FR-WI-016) is built in one.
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
    sources.extend(templates());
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

const REFUSALS: &str = "refusals built by planner-web";
const RIGHTS: &str = "rights computed by planner-web";
const CONDITIONS: &str = "states and kinds tested by a template";
const COMBINED: &str = "rights combined with a fact by planner-web";
const NUMBERS: &str = "numbers typed in the messages of planner-web";
const FILTER_WORDS: &str = "words of the filter in planner-web";
const CLI_RULES: &str = "rules in planner-cli";
const CLI_NUMBERS: &str = "numbers and filter values typed in planner-cli";
const SCRIPT_RULES: &str = "rules in planner.js";

/// Fails with what `check` found besides its `exceptions`, and with an exception that it no longer
/// finds.
fn judge(check: &str, found: &BTreeSet<String>, exceptions: &[&str]) {
    let known: BTreeSet<&str> = exceptions.iter().copied().collect();
    let mut problems: Vec<String> = found
        .iter()
        .filter(|finding| !known.contains(finding.as_str()))
        .map(|finding| format!("NEW: {finding}"))
        .collect();
    problems.extend(
        known
            .iter()
            .filter(|finding| !found.contains(**finding))
            .map(|finding| format!("no longer found, take it out of its list: {finding}")),
    );
    assert!(
        problems.is_empty(),
        "{check} (CLAUDE.md, Layers):\n  {}",
        problems.join("\n  ")
    );
}

/// The templates of `planner-web`, each with its path from `templates/` and its text without its
/// comments.
fn templates() -> Vec<(String, String)> {
    let root = workspace_root().join("crates/planner-web/templates");
    let mut found = Vec::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("read the templates") {
            let path = entry.expect("a template").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let text = fs::read_to_string(&path).expect("read a template");
            let name = path.strip_prefix(&root).expect("a file of templates/");
            found.push((
                name.to_string_lossy().replace('\\', "/"),
                between(&text, "{#", "#}").1,
            ));
        }
    }
    assert!(found.len() > 50, "the templates of planner-web");
    found.sort();
    found
}

/// The parts of `text` between `open` and `close`, and the text without them.
fn between(text: &str, open: &str, close: &str) -> (Vec<String>, String) {
    let mut parts = Vec::new();
    let mut outside = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(open) {
        outside.push_str(before);
        let (part, after) = after.split_once(close).unwrap_or((after, ""));
        parts.push(part.to_owned());
        rest = after;
    }
    outside.push_str(rest);
    (parts, outside)
}

/// The refusals of the business layer that `text` builds: the `Code` of a `BusinessError::new`,
/// or the name of another constructor.
fn refusals_built(text: &str) -> Vec<String> {
    let toks = tokens(text);
    let mut found = Vec::new();
    for (i, w) in toks.windows(4).enumerate() {
        let [
            Token::Ident(ty),
            Token::PathSep,
            Token::Ident(function),
            Token::Punct('('),
        ] = w
        else {
            continue;
        };
        if ty != "BusinessError" {
            continue;
        }
        let code = toks[i + 4..].windows(3).take(12).find_map(|w| match w {
            [Token::Ident(ty), Token::PathSep, Token::Ident(code)] if ty == "Code" => {
                Some(code.clone())
            }
            _ => None,
        });
        found.push(match code {
            Some(code) if function == "new" => code,
            _ => function.clone(),
        });
    }
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA13, LA23: an application renders the refusals of
/// the business layer and raises those of its own protocol (`PresentationCode`). The two it builds
/// besides are no refusal of a value: a section that the address names and does not exist, and a
/// defect of the page itself.
#[test]
fn the_applications_build_no_refusal_of_the_business_layer() {
    let found = production_sources("planner-web")
        .iter()
        .flat_map(|(path, text)| {
            refusals_built(text)
                .into_iter()
                .map(move |refusal| format!("{refusal} in {path}"))
        })
        .collect();
    judge(
        REFUSALS,
        &found,
        &[
            "NotFound in website/boards.rs",
            "Internal in website/extract.rs",
        ],
    );
}

/// The rights (`can_…`) that `text` gives a value other than a right of the same name, taken as it
/// is from an output of the business layer; `fn can_…` too.
fn rights_computed(text: &str) -> Vec<String> {
    let toks = tokens(text);
    let mut found = Vec::new();
    for (i, tok) in toks.iter().enumerate() {
        let Token::Ident(right) = tok else { continue };
        if !right.starts_with("can_") {
            continue;
        }
        if i > 0 && toks[i - 1] == Token::Ident("fn".to_owned()) {
            found.push(format!("fn {right}"));
            continue;
        }
        let given = match (toks.get(i + 1), toks.get(i + 2)) {
            // `==` and `=>` are no assignment.
            (Some(Token::Punct('=')), Some(Token::Punct('=' | '>'))) => continue,
            (Some(Token::Punct('=' | ':')), Some(_)) => &toks[i + 2..],
            _ => continue,
        };
        let value: Vec<&Token> = given
            .iter()
            .take_while(|tok| !matches!(tok, Token::Punct(',' | ';' | '}' | ')')))
            .collect();
        let is_type = value.last() == Some(&&Token::Ident("bool".to_owned()));
        let is_same = value.last() == Some(&&Token::Ident(right.clone()))
            && value
                .iter()
                .all(|tok| matches!(tok, Token::Ident(_) | Token::Punct('.')));
        if !is_type && !is_same {
            found.push(right.clone());
        }
    }
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA29: an application computes no right. It shows a
/// control when the business layer says that the user may use it.
#[test]
fn the_applications_compute_no_right() {
    let mut found = BTreeSet::new();
    for (path, text) in production_sources("planner-web") {
        found.extend(
            rights_computed(&text)
                .into_iter()
                .map(|right| format!("{right} in {path}")),
        );
    }
    for (path, text) in templates() {
        for tag in between(&text, "{%", "%}").0 {
            if tag.trim_start_matches(['-', '+', ' ']).starts_with("let ") {
                let tag = tag.trim_end_matches(['-', '+', ' ']);
                found.extend(
                    rights_computed(tag)
                        .into_iter()
                        .map(|right| format!("{right} in {path}")),
                );
            }
        }
    }
    judge(RIGHTS, &found, &[]);
}

/// The conditions of `template` that test the state or the kind of something: they compare a
/// literal of the domain (`as_str() ==`), or read a kind, a state or a closing date.
fn states_tested(template: &str) -> Vec<String> {
    let mut found = Vec::new();
    for tag in between(template, "{%", "%}").0 {
        let tag = tag.trim_matches(['-', '+', '~', ' ', '\n']);
        let Some(condition) = ["if ", "else if ", "elif ", "match "]
            .iter()
            .find_map(|word| tag.strip_prefix(word))
        else {
            continue;
        };
        found.extend(
            condition
                .split("&&")
                .flat_map(|part| part.split("||"))
                .map(|part| part.trim().trim_start_matches('!'))
                .filter(|part| {
                    let compares = part.contains("==") || part.contains("!=");
                    (part.contains("as_str()") && compares)
                        || [
                            ".kind()",
                            ".state()",
                            "closeddt()",
                            "releaseddt()",
                            "WorkItemKind::",
                        ]
                        .iter()
                        .any(|read| part.contains(read))
                })
                .map(str::to_owned),
        );
    }
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA29: a template decides nothing from a state or a
/// kind; the business layer gives the fact. The exceptions only choose how a value is shown.
#[test]
fn no_template_tests_a_state_or_a_kind() {
    let found = templates()
        .iter()
        .flat_map(|(path, text)| {
            states_tested(text)
                .into_iter()
                .map(move |condition| format!("{condition} in {path}"))
        })
        .collect();
    judge(
        CONDITIONS,
        &found,
        &[
            // The colour of a badge, and a word beside a title.
            "view.sprint.state().as_str() == \"active\" in fragments/sprint.html",
            "view.sprint.state().as_str() == \"closed\" in fragments/sprint.html",
            "row.item.closeddt().is_some() in fragments/wi_row_body.html",
            "view.release.releaseddt().is_some() in fragments/release.html",
            // The date, where there is one.
            "item.closeddt().is_some() in fragments/wi_panel_main.html",
            "item.closeddt().is_some() in macros.html",
            "detail.item.closeddt().is_some() in wi_detail.html",
            // The heading of the consent page, by the kind of token asked for.
            "view.kind.as_str() == \"setup-token\" in oauth_consent.html",
        ],
    );
}

/// Whether `part`, a part of a condition of a template, asks for something that an object of the data
/// has or has not: `let Some(…) = a.b`, `a.b.is_some()`, `a.b.is_none()`. A variable of the page and
/// a method of its own (`self.…`) are no fact of the data.
fn asks_for_a_fact(part: &str) -> bool {
    let part = part.trim().trim_start_matches('!');
    let path = part
        .strip_prefix("let ")
        .and_then(|rest| rest.split_once('='))
        .filter(|(pattern, _)| pattern.contains("Some(") || pattern.contains("None"))
        .map(|(_, path)| path)
        .or_else(|| part.strip_suffix(".is_some()"))
        .or_else(|| part.strip_suffix(".is_none()"))
        .map(|path| path.trim().trim_start_matches('&'));
    path.is_some_and(|path| path.contains('.') && !path.starts_with("self."))
}

/// The rights of the caller on the project (`project.can_…`) that `template` combines with a fact of
/// one object, in one condition or in one inside the other: together they are a right on that object,
/// which the business layer gives.
fn rights_combined(template: &str) -> Vec<String> {
    let is_right = |part: &str| part.contains("project.can_");
    // Each open condition: whether it, or its other branch, asks for a right and for a fact.
    let mut open: Vec<(bool, bool, String)> = Vec::new();
    let mut found = Vec::new();
    for tag in between(template, "{%", "%}").0 {
        let tag = tag.trim_matches(['-', '+', '~', ' ', '\n']);
        if tag.starts_with("endif") || tag.starts_with("endmatch") {
            open.pop();
            continue;
        }
        let other = ["else if ", "elif "]
            .iter()
            .find_map(|word| tag.strip_prefix(word));
        let Some(condition) = other.or_else(|| {
            tag.strip_prefix("if ")
                .or_else(|| tag.strip_prefix("match "))
        }) else {
            continue;
        };
        if other.is_some() {
            open.pop();
        }
        let parts: Vec<&str> = condition
            .split("&&")
            .flat_map(|part| part.split("||"))
            .collect();
        let right = parts.iter().any(|part| is_right(part));
        let fact = parts.iter().any(|part| asks_for_a_fact(part))
            || (tag.starts_with("match ")
                && condition.contains('.')
                && !condition.contains("self."));
        if right && fact {
            found.push(condition.to_owned());
        }
        found.extend(
            open.iter()
                .filter(|(outer_right, outer_fact, _)| {
                    (right && *outer_fact) || (fact && *outer_right)
                })
                .map(|(_, _, outer)| format!("{condition} inside {outer}")),
        );
        open.push((right, fact, condition.to_owned()));
    }
    found
}

/// The rights (`can_…`) that the Rust source `text` joins to something else with `&&` or `||`.
fn rights_joined(text: &str) -> Vec<String> {
    let toks = tokens(text);
    let joins = |at: usize| {
        matches!(
            (toks.get(at), toks.get(at + 1)),
            (Some(Token::Punct('&')), Some(Token::Punct('&')))
                | (Some(Token::Punct('|')), Some(Token::Punct('|')))
        )
    };
    toks.iter()
        .enumerate()
        .filter_map(|(at, tok)| match tok {
            Token::Ident(right) if right.starts_with("can_") => Some((at, right)),
            _ => None,
        })
        .filter(|(at, _)| {
            // The start of the path that the right ends, with a `!` before it.
            let start = (0..*at)
                .rev()
                .find(|i| !matches!(toks[*i], Token::Ident(_) | Token::Punct('.' | '!')))
                .unwrap_or(0);
            joins(at + 1) || (start > 0 && joins(start - 1))
        })
        .map(|(_, right)| right.clone())
        .collect()
}

/// CLAUDE.md, Layers; layered-architecture.md LA29: a right on one object, such as a column of a
/// board, is the business layer's: no application makes it of the right on the project and of what
/// the object is.
#[test]
fn the_applications_combine_no_right_with_a_fact() {
    let mut found = BTreeSet::new();
    for (path, text) in templates() {
        found.extend(
            rights_combined(&text)
                .into_iter()
                .map(|condition| format!("{condition} in {path}")),
        );
    }
    for (path, text) in production_sources("planner-web") {
        found.extend(
            rights_joined(&text)
                .into_iter()
                .map(|right| format!("{right} in {path}")),
        );
    }
    judge(COMBINED, &found, &[]);
}

/// The sentences of `text`, its literals with a space, that hold a number above 1, which is then the
/// value of a rule: 0 and 1 are where a count starts.
fn numbers_typed(text: &str) -> Vec<String> {
    literals(text)
        .into_iter()
        .filter(|literal| literal.contains(' '))
        .filter(|literal| {
            literal
                .split(|c: char| !(c.is_ascii_digit() || c == ',' || c == '_'))
                .map(|word| word.replace([',', '_'], ""))
                .any(|word| word.parse::<u64>().is_ok_and(|number| number > 1))
        })
        .collect()
}

/// layered-architecture.md LA36: a message that names a limit is built from the constant of the
/// business layer.
#[test]
fn the_messages_of_the_website_hold_no_number_typed_by_hand() {
    let found = production_sources("planner-web")
        .iter()
        .filter(|(path, _)| path == "templates/messages.rs")
        .flat_map(|(_, text)| numbers_typed(text))
        .collect();
    judge(NUMBERS, &found, &[]);
}

/// The special values of the Work Item filter (FR-VIEW-036 to FR-VIEW-040).
const SPECIAL_VALUES: [&str; 6] = ["None", "Any", "Me", "Current", "Unreleased", "Released"];

/// The words of the filter that `text` holds: a literal that is a special value or a key with an
/// operator, or a special value of the domain by its name.
fn filter_words(text: &str) -> Vec<String> {
    let mut found: Vec<String> = literals(text)
        .into_iter()
        .filter(|literal| {
            SPECIAL_VALUES.contains(&literal.as_str())
                || ["not[", "or[", "not%5B", "or%5B"]
                    .iter()
                    .any(|operator| literal.contains(operator))
        })
        .map(|literal| format!("{literal:?}"))
        .collect();
    let toks = tokens(text);
    found.extend(toks.windows(3).filter_map(|w| match w {
        [Token::Ident(ty), Token::PathSep, Token::Ident(value)]
            if ty == "SpecialValue" && value.starts_with(char::is_uppercase) =>
        {
            Some(format!("SpecialValue::{value}"))
        }
        _ => None,
    }));
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA10: the business layer reads the filter. An
/// application passes the pairs on; it writes an address from the applied filter, with the keys and
/// values of the business layer.
#[test]
fn the_applications_hold_no_word_of_the_filter() {
    let found = production_sources("planner-web")
        .iter()
        .flat_map(|(path, text)| {
            filter_words(text)
                .into_iter()
                .map(move |word| format!("{word} in {path}"))
        })
        .collect();
    judge(FILTER_WORDS, &found, &[]);
}

/// The rules of values in `text`, a source of the CLI: an argument whose parser can refuse a value,
/// a list of values or a limit typed by hand, and the separator of a tag. A
/// `value_parser` that is a constant is a list of `planner-api-types`.
fn client_rules(text: &str) -> BTreeSet<&'static str> {
    let toks = tokens(text);
    let mut found = BTreeSet::new();
    for w in toks.windows(3) {
        match w {
            [Token::Ident(name), Token::Punct('='), value] if name == "value_parser" => {
                let is_constant = matches!(value, Token::Ident(parser)
                    if parser.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
                if !is_constant {
                    found.insert("a parser of values");
                }
            }
            [Token::Ident(name), ..] if name == "ValueEnum" => {
                found.insert("a list of values");
            }
            _ => {}
        }
    }
    if literals(text).iter().any(|literal| literal == "::") {
        found.insert("the written form of a tag");
    }
    // The help is written in comments too.
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ':');
    if text
        .split(|c: char| !is_part(c) && c != ',')
        .map(|word| word.trim_matches([',', '.', ':']).replace([',', '_'], ""))
        .any(|word| ["50", "100", "200", "500", "1000", "65535"].contains(&word.as_str()))
    {
        found.insert("a limit typed by hand");
    }
    found
}

/// CLAUDE.md, Layers; layered-architecture.md LA18: the CLI asks and shows. Its commands send each
/// value as given, and the server refuses it.
#[test]
fn the_commands_of_the_cli_hold_no_rule_of_a_value() {
    let found = production_sources("planner-cli")
        .iter()
        .filter(|(path, _)| path.starts_with("cmd/"))
        .flat_map(|(path, text)| {
            client_rules(text)
                .into_iter()
                .map(move |rule| format!("{rule} in {path}"))
        })
        .collect();
    judge(
        CLI_RULES,
        &found,
        &[
            // The comment of a type, which no help shows.
            "a limit typed by hand in cmd/args.rs",
            // 100, a title of `100%` and how many options the test tries: no limit, and no help.
            "a limit typed by hand in cmd/parity_tests.rs",
        ],
    );
}

/// The lists that `text` makes a parser of, each by the start of its first argument: the calls of
/// `listed` besides its definition.
fn lists_shown(text: &str) -> Vec<String> {
    let toks = tokens(text);
    toks.iter()
        .enumerate()
        .filter(|(at, tok)| {
            **tok == Token::Ident("listed".to_owned())
                && (*at == 0 || toks[at - 1] != Token::Ident("fn".to_owned()))
                && toks.get(at + 1) == Some(&Token::Punct('('))
        })
        .map(|(at, _)| match &toks[at + 2..] {
            [
                Token::Punct('&'),
                Token::Ident(module),
                Token::PathSep,
                Token::Ident(list),
                ..,
            ] => {
                format!("{module}::{list}")
            }
            _ => "a list typed by hand".to_owned(),
        })
        .collect()
}

/// layered-architecture.md LA36: every list that the CLI shows is one of `planner-api-types`, which
/// `limits.rs` compares with the business layer.
#[test]
fn the_lists_of_the_cli_come_from_the_api_types() {
    let shown: Vec<String> = production_sources("planner-cli")
        .iter()
        .flat_map(|(_, text)| lists_shown(text))
        .collect();
    assert!(shown.len() >= 7, "the lists of the CLI: {shown:?}");
    let others: Vec<&String> = shown
        .iter()
        .filter(|list| !list.starts_with("limits::"))
        .collect();
    assert!(others.is_empty(), "lists that the CLI holds: {others:?}");
}

/// The numbers of `text` that a word makes the value of a rule: `first 20`, `30 days`, `2 MiB`.
fn measures_typed(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let is_number = |word: &str| {
        let word = word.trim_matches(|c: char| c.is_ascii_punctuation());
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ',' | '_'))
    };
    let is_one_of = |word: &str, list: &[&str]| {
        list.contains(&word.trim_matches(|c: char| c.is_ascii_punctuation()))
    };
    words
        .windows(2)
        .filter(|pair| {
            (is_number(pair[0])
                && is_one_of(pair[1], &["day", "days", "MiB", "matches", "results"]))
                || (is_number(pair[1]) && is_one_of(pair[0], &["first", "most"]))
        })
        .map(|pair| pair.join(" "))
        .collect()
}

/// layered-architecture.md LA36: the numbers of the help and of `planner schema`, and the special
/// values of a filter option, come from `planner-api-types`. The help of a command is written in
/// comments, those of `cmd/`; elsewhere a text shown is a literal.
#[test]
fn the_cli_types_no_number_and_no_value_of_the_filter() {
    let mut found = BTreeSet::new();
    for (path, text) in production_sources("planner-cli") {
        let shown = if path.starts_with("cmd/") {
            text.clone()
        } else {
            literals(&text).join("\n")
        };
        found.extend(
            measures_typed(&shown)
                .into_iter()
                .map(|measure| format!("{measure} in {path}")),
        );
        found.extend(
            literals(&text)
                .into_iter()
                .filter(|literal| SPECIAL_VALUES.contains(&literal.as_str()))
                .map(|word| format!("{word:?} in {path}")),
        );
    }
    judge(CLI_NUMBERS, &found, &[]);
}

/// The words of the domain in the script `text`, quoted alone as the script compares them; and the
/// addresses of the WEB API, which the script does not use. `open` and `active`, names of classes
/// and attributes of the page too, are left out.
fn script_rules(text: &str) -> BTreeSet<String> {
    let code: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    let code = code.join("\n");
    let words = [
        "epic",
        "feature",
        "userstory",
        "task",
        "defect",
        "refactoring",
        "spike",
        "issue",
        "closed",
        "planned",
        "released",
        "owner",
        "member",
        "viewer",
        "::",
    ];
    let mut found: BTreeSet<String> = words
        .into_iter()
        .chain(SPECIAL_VALUES)
        .filter(|word| {
            ['"', '\'', '`']
                .iter()
                .any(|quote| code.contains(&format!("{quote}{word}{quote}")))
        })
        .map(|word| format!("{word:?}"))
        .collect();
    found.extend(
        ["/api/", "/oauth/"]
            .into_iter()
            .filter(|address| code.contains(address))
            .map(str::to_owned),
    );
    found
}

/// CLAUDE.md, Layers: the script in the browser holds no business rule and uses the WEBSITE only.
/// What a search of its text can show is that it names no kind, role, state or special value, does
/// not split a tag, and calls no address of the WEB API; not that it computes no result.
#[test]
fn the_script_of_the_website_names_no_value_of_the_domain() {
    let path = workspace_root().join("crates/planner-web/assets/js/planner.js");
    let text = fs::read_to_string(path).expect("read planner.js");
    judge(SCRIPT_RULES, &script_rules(&text), &[]);
}

#[test]
fn the_searches_of_the_applications_and_the_clients_find_every_form() {
    let none: Vec<String> = Vec::new();

    assert_eq!(
        refusals_built("web.refused()(BusinessError::new(ErrorKind::NotFound, Code::NotFound, x))"),
        ["NotFound"]
    );
    assert_eq!(
        refusals_built("BusinessError::validation(DETAIL, errors)"),
        ["validation"]
    );
    assert_eq!(
        refusals_built("// BusinessError::new(x)\nfn f(e: BusinessError) { e.code() }"),
        none
    );

    for text in [
        "Column { can_move: project.can_write, x }",
        "let can_edit = context.can_write && item.is_open();",
        "view.can_close = !view.can_close;",
        "fn can_add(&self) -> bool { true }",
    ] {
        assert_eq!(rights_computed(text).len(), 1, "{text}");
    }
    for text in [
        "Cards { can_move: cards.can_move, page }",
        "struct S { pub can_move: bool, pub can_block: &'a bool }",
        "let can_move = board.can_move;",
        "if view.can_edit == view.can_close {}",
        "// can_move: project.can_write\nlet s = \"can_move: x\";",
    ] {
        assert_eq!(rights_computed(text), none, "{text}");
    }

    for text in [
        "{%- if row.item.kind() == WorkItemKind::Issue %}",
        "{% if a.can_x && column.kind.as_str() != \"closed\" +%}",
        "{%- else if view.item.closeddt().is_none() -%}",
        "{% match item.state() %}",
    ] {
        assert_eq!(states_tested(text).len(), 1, "{text}");
    }
    for text in [
        "{% if view.can_close %}{{ item.kind().as_str() }}{% endif %}",
        "{% if section == \"boards\" %}",
        "{% let kind = item.kind() %}",
    ] {
        assert_eq!(states_tested(text), none, "{text}");
    }
    assert_eq!(between("a{# x #}b{# y #}", "{#", "#}").1, "ab");

    for text in [
        "value == \"None\"",
        "format!(\"not[{field}]\")",
        "matches!(v, SpecialValue::Any)",
    ] {
        assert_eq!(filter_words(text).len(), 1, "{text}");
    }
    assert_eq!(
        filter_words("let x = None; // \"Any\"\nf(\"none\"); SpecialValue::as_str(v)"),
        none
    );

    for text in [
        "#[arg(long, value_parser = designators::tag)] x: T",
        "#[arg(value_parser = [\"a\", \"b\"])] x: T",
        "#[derive(Debug, ValueEnum)] enum Kind {}",
        "text.split_once(\"::\")",
        "/// Title, 1 to 200 characters.\ntitle: String",
        "const MAX: u32 = 65_535;",
        "\"a whole number up to 65,535\"",
        "/// The first 100 of them.\nfirst: u8",
        "let limit = 500;",
        "\"--limit is 1 to 1,000\"",
    ] {
        assert_eq!(client_rules(text).len(), 1, "{text}");
    }
    assert!(client_rules("#[arg(long, value_parser = CARD_SIDE)] x: T").is_empty());
    assert!(client_rules("/// FR-VIEW-050, up to {page-limit-max}, 1.50 or 2005").is_empty());

    assert_eq!(
        lists_shown(
            "const fn listed(x: X) {} const A: L = listed(&limits::ROLES, f); listed(&[\"a\"], f)"
        ),
        ["limits::ROLES", "a list typed by hand"]
    );

    for text in [
        "if (k === \"issue\") x();",
        "t.split('::')",
        "fetch(\"/api/v1/me\")",
    ] {
        assert_eq!(script_rules(text).len(), 1, "{text}");
    }
    assert!(script_rules("// \"issue\"\nc.classList.add(\"active\"); x(\"an issue\");").is_empty());
}

#[test]
fn the_searches_of_rights_and_numbers_find_every_form() {
    let none: Vec<String> = Vec::new();
    for text in [
        "{%- if project.can_manage_settings && column.tag.is_some() %}",
        "{% if !column.tag.is_none() && project.can_manage_settings +%}",
        "{% if project.can_write %}<b>{% if let Some(t) = column.tag %}{% endif %}{% endif %}",
        "{% if let Some(t) = column.tag %}<b>{%- if project.can_write %}{% endif %}{% endif %}",
        "{% if a.b.is_none() %}{% else %}{% if project.can_write %}{% endif %}{% endif %}",
    ] {
        assert_eq!(rights_combined(text).len(), 1, "{text}");
    }
    for text in [
        "{% if column.can_configure && column.tag.is_some() %}{% endif %}",
        "{% if project.can_write %}{% endif %}{% if let Some(t) = column.tag %}{% endif %}",
        "{% if let Some(why) = self.empty() %}{% if project.can_write %}{% endif %}{% endif %}",
        "{% if project.can_write || project.can_manage_settings %}{% endif %}",
    ] {
        assert_eq!(rights_combined(text), none, "{text}");
    }
    for text in [
        "if self.project.can_write && self.column.tag.is_some() {}",
        "let x = column.tag.is_some() && !project.can_write;",
        "return a || b.can_x;",
    ] {
        assert_eq!(rights_joined(text).len(), 1, "{text}");
    }
    for text in ["if p.can_write { a && b }", "S { can_x: a.can_x, y: &b }"] {
        assert_eq!(rights_joined(text), none, "{text}");
    }
    assert_eq!(
        numbers_typed("f(\"at most 50 columns\"); g(\"from 1 to {}\"); h(\"FR-KBN-024\"); // 20 x"),
        ["at most 50 columns"]
    );
    assert_eq!(
        measures_typed("the first 20 matches, 30 days; over 2 MiB. {n} days, exit 5"),
        ["first 20", "20 matches,", "30 days;", "2 MiB."]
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

/// The words of the sentences of `text` that are a number above 1, or a range of numbers: a limit
/// typed by hand. An id of a requirement is no number, and the reason of a lint no sentence.
fn limits_typed(text: &str) -> Vec<String> {
    let number = |word: &str| word.replace([',', '_'], "").parse::<u64>().ok();
    let reasons: BTreeSet<String> = text
        .split("reason = \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_owned))
        .collect();
    literals(text)
        .into_iter()
        .filter(|literal| literal.contains(' ') && !reasons.contains(literal))
        .filter(|literal| {
            // `step 2` names a step of a document.
            literal
                .replace("step ", "step-")
                .split_whitespace()
                .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
                .any(|word| {
                    let mut ends = word.split(['-', '\u{2013}']).map(number);
                    ends.clone().all(|end| end.is_some())
                        && ends.any(|end| end.is_some_and(|end| end > 1))
                })
        })
        .collect()
}

/// Whether `text` writes an address of a project with the text of a request's address, `p` or
/// `project`, in place of the name that the business layer gives.
fn echoed_addresses(text: &str) -> usize {
    let text: String = text.split_whitespace().collect();
    ["format!(\"", "format_args!(\""]
        .iter()
        .flat_map(|open| text.split(open).skip(1))
        .filter(|rest| {
            ["/projects/{p}", "/projects/{project}"]
                .iter()
                .any(|echo| rest.starts_with(echo))
        })
        .count()
}

/// CLAUDE.md, Layers: each rule written once, in the business layer (#301).
#[test]
fn the_rules_corrected_by_the_second_audit_stay_in_their_layer() {
    let mut found = BTreeSet::new();
    for name in [
        "planner-domain",
        "planner-business-contracts",
        "planner-business",
    ] {
        for (path, text) in production_sources(name) {
            found.extend(
                limits_typed(&text)
                    .into_iter()
                    .map(|sentence| format!("a limit typed in {name}/src/{path}: {sentence}")),
            );
        }
    }
    for (path, text) in production_sources("planner-business") {
        if path != "internal/filter.rs" && text.contains("strip_prefix('#')") {
            found.insert(format!("`#<id>` read in planner-business/src/{path}"));
        }
    }
    for (path, text) in production_sources("planner-server") {
        for value in domain_values_built(&text) {
            found.insert(format!("{value} in planner-server/src/{path}"));
        }
    }
    for (path, text) in production_sources("planner-web") {
        if echoed_addresses(&text) > 0 {
            found.insert(format!("the text of an address in planner-web/src/{path}"));
        }
        if tokens(&text).contains(&Token::Ident("may_block".to_owned()))
            && text.contains("may_block()")
        {
            found.insert(format!("may_block asked in planner-web/src/{path}"));
        }
        if text.contains("LOGIN_MAX_AGE") {
            found.insert(format!("the life of a login in planner-web/src/{path}"));
        }
    }
    for (path, text) in production_sources("planner-data-mariadb") {
        for sql in literals(&text) {
            if sql.contains("COALESCE(displayname") && !sql.contains("ORDER BY") {
                found.insert(format!(
                    "the name to display in planner-data-mariadb/src/{path}"
                ));
            }
            let selected = sql.split(" FROM ").next().unwrap_or(&sql);
            if selected.contains("COALESCE(displayname") && selected.starts_with("SELECT") {
                found.insert(format!(
                    "the name to display in planner-data-mariadb/src/{path}"
                ));
            }
        }
    }
    judge("rules outside their one place", &found, &[]);
}

#[test]
fn the_searches_of_the_second_audit_find_every_form() {
    for text in [
        "f(\"A board has at most 50 tag columns.\")",
        "f(\"1-255 printable characters\")",
        "f(\"at most 16,777,215 bytes\")",
    ] {
        assert_eq!(limits_typed(text).len(), 1, "{text}");
    }
    for text in [
        "f(\"broken (FR-WI-005, FR-WI-025)\")",
        "f(\"at most {MAX} columns\")",
        "#[expect(x, reason = \"see 100013 there\")]",
        "f(\"1 Work Item\")",
        "f(\"operations.md Deployment step 2, then\")",
    ] {
        assert_eq!(limits_typed(text), Vec::<String>::new(), "{text}");
    }
    assert_eq!(
        echoed_addresses(
            "redirect_to(&format!(\n \"/projects/{p}/boards\")); format_args!(\"/projects/{project}/x\")"
        ),
        2
    );
    assert_eq!(
        echoed_addresses(".route(\"/projects/{p}/tags\", x) format!(\"/projects/{}{rest}\", name)"),
        0
    );
}

/// The comparisons of an expiry in `text`: `<`, `>`, `<=` or `>=` beside a value whose name ends in
/// `expiresdt`, a field or its getter.
fn expiries_compared(text: &str) -> usize {
    let toks = tokens(text);
    let compares = |i: usize| {
        matches!(toks.get(i), Some(Token::Punct('<' | '>')))
            || (matches!(toks.get(i), Some(Token::Punct('=')))
                && i.checked_sub(1)
                    .is_some_and(|before| matches!(toks[before], Token::Punct('<' | '>'))))
    };
    let is_expiry =
        |token: &Token| matches!(token, Token::Ident(name) if name.ends_with("expiresdt"));
    (0..toks.len())
        .filter(|i| is_expiry(&toks[*i]))
        .filter(|&i| {
            let mut after = i + 1;
            if matches!(toks.get(after), Some(Token::Punct('('))) {
                after += 2;
            }
            // Back over the path to the value: `self.`, `token.`.
            let mut first = i;
            while first >= 2
                && matches!(toks[first - 1], Token::Punct('.'))
                && matches!(toks[first - 2], Token::Ident(_))
            {
                first -= 2;
            }
            compares(after) || first.checked_sub(1).is_some_and(compares)
        })
        .count()
}

/// How often `text` has each of `forms`, its layout and its comments left out.
fn forms_in(text: &str, forms: &[&str]) -> usize {
    let code: String = text
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .flat_map(str::split_whitespace)
        .collect();
    forms.iter().map(|form| code.matches(form).count()).sum()
}

/// What tells, from the stored fields, that a Sprint is closed or that a Release is released.
const FROZEN_STATES: [&str; 3] = [
    "SprintState::",
    "releaseddt().is_some()",
    "releaseddt().is_none()",
];

/// The texts of the refusals that every unit takes from `internal/refusal.rs`.
const SHARED_REFUSALS: [&str; 5] = [
    "The project does not exist.",
    "The caller's level or role does not permit this operation.",
    "Internal error.",
    "No user has user id",
    "The Release is released.",
];

/// CLAUDE.md, Layers: each rule written once (#302). When something expires (FR-AUTH-002,
/// FR-AUTH-026, FR-AUTH-052), which kind blocks (FR-WI-009), what a closed Sprint or a released
/// Release allows (FR-SPR-007, FR-SPR-022, FR-SPR-023, FR-REL-019, FR-REL-020), the text of a shared
/// refusal, and the name of a user without one (FR-IDN-030).
#[test]
fn the_rules_corrected_by_the_audit_of_the_rules_are_written_once() {
    let mut found = BTreeSet::new();
    for (path, text) in production_sources("planner-business") {
        if expiries_compared(&text) > 0 {
            found.insert(format!("an expiry compared in planner-business/src/{path}"));
        }
        // The tree of the Overview page leaves the Issues out for another rule, FR-VIEW-021.
        if path != "views.rs" && forms_in(&text, &["WorkItemKind::Issue"]) > 0 {
            found.insert(format!(
                "the kind that blocks in planner-business/src/{path}"
            ));
        }
        // The Gantt chart draws a Release that has a date to show.
        if path != "views.rs" && forms_in(&text, &FROZEN_STATES) > 0 {
            found.insert(format!("a frozen state in planner-business/src/{path}"));
        }
        if path != "internal/refusal.rs" {
            for literal in literals(&text) {
                if SHARED_REFUSALS
                    .iter()
                    .any(|shared| literal.starts_with(shared))
                {
                    found.insert(format!("{literal:?} in planner-business/src/{path}"));
                }
            }
        }
    }
    let entities = production_sources("planner-domain")
        .into_iter()
        .find(|(path, _)| path == "entities.rs")
        .map(|(_, text)| text)
        .expect("the entities");
    // `Token::is_expired`, `Token::is_access_expired` and `AuthCode::is_expired`.
    assert_eq!(expiries_compared(&entities), 3, "the expiries compared");
    let closed = forms_in(&entities, &["(self.state,SprintState::Closed)"]);
    let released = forms_in(
        &entities,
        &["self.releaseddt.is_some()", "self.releaseddt.is_none()"],
    );
    assert_eq!((closed, released), (1, 1), "is_closed and is_released");
    let shown = production_sources("planner-web")
        .into_iter()
        .chain(templates());
    for (path, text) in shown {
        if path != "templates/filters.rs" && forms_in(&text, &["User#"]) > 0 {
            found.insert(format!(
                "the name of a user without one in planner-web, {path}"
            ));
        }
    }
    judge("rules outside their one place", &found, &[]);
}

#[test]
fn the_searches_of_the_audit_of_the_rules_find_every_form() {
    for text in [
        "if token.expiresdt() <= now {}",
        "if t.access_expiresdt() < now {}",
        "at >= self.expiresdt",
        "now < code.expiresdt()",
    ] {
        assert_eq!(expiries_compared(text), 1, "{text}");
    }
    for text in [
        "expiresdt: token.expiresdt(),",
        "let left = token.access_expiresdt().get() - now;",
        "let expiresdt = after(at, REFRESH_LIFETIME)?;",
        "// token.expiresdt() <= now",
    ] {
        assert_eq!(expiries_compared(text), 0, "{text}");
    }
    assert_eq!(
        forms_in(
            "s.state()\n == SprintState::Closed || r\n .releaseddt()\n .is_some()",
            &FROZEN_STATES
        ),
        2
    );
    assert_eq!(forms_in("// SprintState::Closed", &FROZEN_STATES), 0);
}
