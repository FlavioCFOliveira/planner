//! Renders the business-layer bases with tpl at build time (architecture.md Code generation
//! CG5, CG7): the `DataError` constraint mapping and the per-table CRUD plumbing, from the
//! committed schema dumps `.tpl/context/{central,project}.json`, into `OUT_DIR/tpl/<db>/`. The
//! crate includes the output with `include!`; nothing generated is committed.
//!
//! The build fails unless `tpl version` prints exactly `tpl 0.1.3`, and on any failed render,
//! with tpl's error.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;

/// The only tpl release the templates are rendered with (CG1).
const TPL_VERSION: &str = "tpl 0.1.3";

/// The schema dumps, by the name templates receive as `vars.db`.
const DATABASES: [&str; 2] = ["central", "project"];

/// Templates rendered once per table with a repository, each into `<db>/<dir>/<table>.rs`.
const PER_TABLE: [(&str, &str); 1] = [("business/plumbing", "plumbing")];

/// Templates rendered once per database, each into `<db>/<file>`.
const PER_DATABASE: [(&str, &str); 2] = [
    ("business/constraints", "constraints.rs"),
    ("business/plumbing_index", "plumbing.rs"),
];

/// The template listing the tables with a repository of a database, one name per line.
const TABLES: &str = "business/tables";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let manifest_dir = env_path("CARGO_MANIFEST_DIR")?;
    let out_dir = env_path("OUT_DIR")?.join("tpl");
    let tpl_dir = manifest_dir.join("../../.tpl");
    let tpl_dir = tpl_dir
        .canonicalize()
        .map_err(|e| format!("cannot open the tpl project {}: {e}", tpl_dir.display()))?;

    println!("cargo::rerun-if-changed=build.rs");
    println!(
        "cargo::rerun-if-changed={}",
        tpl_dir.join("templates").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        tpl_dir.join("context").display()
    );

    check_version()?;

    let tpl = Tpl { dir: &tpl_dir };
    for db in DATABASES {
        let context = tpl_dir.join("context").join(format!("{db}.json"));
        let tables = tpl.render(TABLES, &context, db, None)?;
        let tables: Vec<&str> = tables
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let db_dir = out_dir.join(db);

        // One render per table and template; each is an independent tpl process.
        thread::scope(|scope| {
            let jobs: Vec<_> = tables
                .iter()
                .flat_map(|table| PER_TABLE.iter().map(move |job| (*table, *job)))
                .map(|(table, (template, dir))| {
                    let (tpl, context, db_dir) = (&tpl, &context, &db_dir);
                    scope.spawn(move || {
                        let text = tpl.render(template, context, db, Some(table))?;
                        write(&db_dir.join(dir).join(format!("{table}.rs")), &text)
                    })
                })
                .collect();
            jobs.into_iter().try_for_each(|job| {
                job.join()
                    .map_err(|_| "a render thread panicked".to_owned())?
            })
        })?;

        for (template, file) in PER_DATABASE {
            let text = tpl.render(template, &context, db, None)?;
            write(&db_dir.join(file), &text)?;
        }
    }
    Ok(())
}

/// The path in environment variable `name`, which Cargo sets for build scripts.
fn env_path(name: &str) -> Result<PathBuf, String> {
    env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| format!("Cargo did not set {name}"))
}

/// Fails unless `tpl version` prints exactly [`TPL_VERSION`] (CG5).
fn check_version() -> Result<(), String> {
    let hint = "install release v0.1.3 as described in CONTRIBUTING.md (section tpl)";
    let output = Command::new("tpl").arg("version").output().map_err(|e| {
        format!("{TPL_VERSION} is required on PATH to build planner-business, but `tpl` could not be run ({e}); {hint}")
    })?;
    let found = String::from_utf8_lossy(&output.stdout);
    let found = found.trim();
    if output.status.success() && found == TPL_VERSION {
        Ok(())
    } else {
        Err(format!(
            "{TPL_VERSION} is required on PATH to build planner-business, but `tpl version` printed `{found}` ({}); {hint}",
            output.status
        ))
    }
}

/// The tpl project `.tpl/` of the workspace.
struct Tpl<'a> {
    dir: &'a Path,
}

impl Tpl<'_> {
    /// Renders `template` with `context` (no database, no cache: `--context`), `vars.db` set
    /// to `db`, and `table` bound when given. Returns stdout; a failed render returns tpl's
    /// error.
    fn render(
        &self,
        template: &str,
        context: &Path,
        db: &str,
        table: Option<&str>,
    ) -> Result<String, String> {
        let mut command = Command::new("tpl");
        command
            .arg("--tpl-dir")
            .arg(self.dir)
            .args(["render", template, "--context"])
            .arg(context)
            .args(["--set", &format!("db={db}")]);
        if let Some(table) = table {
            command.args(["--table", table]);
        }
        let output = command
            .output()
            .map_err(|e| format!("cannot run tpl render {template}: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "tpl render {template} --context {} --set db={db}{} failed ({}):\n{}",
                context.display(),
                table.map_or_default(|t| format!(" --table {t}")),
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        String::from_utf8(output.stdout)
            .map_err(|e| format!("tpl render {template} printed invalid UTF-8: {e}"))
    }
}

/// Writes `text` to `path`, creating its directory, unless the file already holds it (so an
/// unchanged render does not touch the file).
fn write(path: &Path, text: &str) -> Result<(), String> {
    if fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}
