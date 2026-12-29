//! The two equal projects: their rows, what a request changed in them, and the starting state put
//! back after each case.
//!
//! The tables and their columns are read from `information_schema`, so a table added later is
//! compared too.

use std::collections::{BTreeMap, BTreeSet};

use planner_testkit::clock::now;

use super::outcome::Application;
use crate::rules_support::Env;
use crate::support::RootSql;

/// The copy of the starting state.
const COPY: &str = "planner_parity_start";

/// A table of a project database.
struct Table {
    name: String,
    /// Its columns, without the generated ones.
    columns: Vec<String>,
    /// The next id of the starting state, for a table that numbers its rows.
    next_id: Option<i64>,
}

/// The rows of a project: `<table> <row as JSON>`.
type Rows = BTreeSet<String>;

/// What a request changed: the rows gone and the rows that are new.
pub struct Change {
    pub gone: Vec<String>,
    pub new: Vec<String>,
}

/// The two projects.
pub struct Projects {
    root: RootSql,
    tables: Vec<Table>,
    /// `projects.id` of each application's project.
    ids: BTreeMap<Application, i64>,
    /// The rows of the starting state, equal in both.
    start: Rows,
    /// The rows of each project as they are.
    current: BTreeMap<Application, Rows>,
    /// Yesterday, `YYYY-MM-DD HH:MM:SS`: a later instant was set by the clock, since no case gives
    /// a date-time that recent.
    since: String,
    /// The last entry read of the central audit log, which both projects share.
    last_central_entry: i64,
}

/// The database of the project of `application`.
fn database(application: Application) -> String {
    format!("planner_{}", application.project())
}

/// `columns` as a list of names.
fn quoted(columns: &[String]) -> String {
    let columns: Vec<String> = columns.iter().map(|c| format!("`{c}`")).collect();
    columns.join(", ")
}

/// An expression that gives a row with `columns` as JSON text.
fn as_json(columns: &[String]) -> String {
    let members: Vec<String> = columns.iter().map(|c| format!("'{c}', `{c}`")).collect();
    format!(
        "CONVERT(JSON_OBJECT({}) USING utf8mb4) COLLATE utf8mb4_bin",
        members.join(", ")
    )
}

impl Projects {
    /// Copies the project of the WEBSITE, as it is, into that of the WEB API.
    pub async fn new(env: &Env) -> Self {
        let mut root = env.server.root().await;
        let source = database(Application::Website);
        let names = root
            .rows(&format!(
                "SELECT TABLE_NAME FROM information_schema.TABLES \
                 WHERE TABLE_SCHEMA = '{source}' AND TABLE_TYPE = 'BASE TABLE' \
                 AND TABLE_NAME NOT LIKE 'schema\\_%' ORDER BY TABLE_NAME"
            ))
            .await;
        root.execute(&format!("CREATE DATABASE `{COPY}`")).await;
        let mut tables = Vec::new();
        for name in names.into_iter().flatten().flatten() {
            let columns = root
                .rows(&format!(
                    "SELECT COLUMN_NAME, EXTRA FROM information_schema.COLUMNS \
                     WHERE TABLE_SCHEMA = '{source}' AND TABLE_NAME = '{name}' \
                     AND GENERATION_EXPRESSION IS NULL ORDER BY ORDINAL_POSITION"
                ))
                .await;
            let numbers_rows = columns
                .iter()
                .any(|column| column[1].as_deref() == Some("auto_increment"));
            let columns: Vec<String> = columns
                .into_iter()
                .map(|column| column[0].clone().expect("a column name"))
                .collect();
            root.execute(&format!(
                "CREATE TABLE `{COPY}`.`{name}` AS SELECT {} FROM `{source}`.`{name}`",
                quoted(&columns)
            ))
            .await;
            let next_id = if numbers_rows {
                let last = format!("SELECT CAST(MAX(id) AS SIGNED) FROM `{COPY}`.`{name}`");
                Some(root.count(&last).await + 1)
            } else {
                None
            };
            tables.push(Table {
                name,
                columns,
                next_id,
            });
        }
        assert!(tables.len() > 10, "the tables of a project database");

        let mut ids = BTreeMap::new();
        for application in [Application::Website, Application::WebApi] {
            let project = application.project();
            let id = root
                .count(&format!(
                    "SELECT CAST(id AS SIGNED) FROM planner.projects WHERE name = '{project}'"
                ))
                .await;
            ids.insert(application, id);
        }
        root.execute(&format!(
            "CREATE TABLE `{COPY}`.members AS SELECT user_id, role FROM planner.project_roles \
             WHERE project_id = {}",
            ids[&Application::Website]
        ))
        .await;
        let mut projects = Self {
            root,
            tables,
            ids,
            start: Rows::new(),
            current: BTreeMap::new(),
            since: yesterday(),
            last_central_entry: 0,
        };
        projects.central_entries().await;
        projects.start = projects.read(Application::Website).await;
        let every: BTreeSet<String> = projects.tables.iter().map(|t| t.name.clone()).collect();
        projects.restore(Application::WebApi, &every, true).await;
        let copied = projects.read(Application::WebApi).await;
        assert_eq!(copied, projects.start, "the two projects are equal");
        for application in [Application::Website, Application::WebApi] {
            projects.current.insert(application, copied.clone());
        }
        projects
    }

    /// The rows of the project of `application`.
    async fn read(&mut self, application: Application) -> Rows {
        let database = database(application);
        let mut parts: Vec<String> = self
            .tables
            .iter()
            .map(|table| {
                format!(
                    "SELECT '{}', {} FROM `{database}`.`{}`",
                    table.name,
                    as_json(&table.columns),
                    table.name
                )
            })
            .collect();
        parts.push(format!(
            "SELECT 'members', {} FROM planner.project_roles WHERE project_id = {}",
            as_json(&["user_id".to_owned(), "role".to_owned()]),
            self.ids[&application]
        ));
        self.root
            .rows(&parts.join(" UNION ALL "))
            .await
            .into_iter()
            .map(|row| {
                let text: Vec<String> = row.into_iter().map(Option::unwrap_or_default).collect();
                text.join(" ")
            })
            .collect()
    }

    /// The entries of the central audit log since the last call, all written for one project; the id of the project, or of a role in it, is left out.
    async fn central_entries(&mut self) -> Vec<String> {
        let columns = [
            "createddt",
            "user_id",
            "deviceid",
            "action",
            "entity",
            "entityid",
            "changes",
        ];
        let entries = self
            .root
            .rows(&format!(
                "SELECT CAST(id AS CHAR), {} FROM planner.audit_log WHERE id > {} ORDER BY id",
                as_json(&columns.map(str::to_owned)),
                self.last_central_entry
            ))
            .await;
        let mut found = Vec::new();
        for entry in entries {
            let [Some(id), Some(row)] = &entry[..] else {
                panic!("an id and a row: {entry:?}");
            };
            self.last_central_entry = id.parse().expect("an id");
            // The id of a role is that of a row which both projects number together.
            let named = match row.split_once("\"entityid\": ") {
                Some((before, after)) if !row.contains("\"entity\": \"user\"") => {
                    let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
                    format!("{before}\"entityid\": (its own){after}")
                }
                _ => row.clone(),
            };
            found.push(self.without_instants(&format!("central audit_log {named}")));
        }
        found
    }

    /// Takes the rows as they are for the state that the next request starts from.
    pub async fn refresh(&mut self) {
        for application in [Application::Website, Application::WebApi] {
            let rows = self.read(application).await;
            self.current.insert(application, rows);
        }
        self.central_entries().await;
    }

    /// What changed in the project of `application` since it was last read. The instants that the
    /// clock gave during the test read `now`.
    pub async fn change(&mut self, application: Application) -> Change {
        let after = self.read(application).await;
        let before = self.current.insert(application, after.clone());
        let before = before.expect("the rows were read before");
        // The one row of a project's database that names the project itself.
        let project = format!(
            "\"entity\": \"project\", \"entityid\": {}",
            self.ids[&application]
        );
        let only_in = |these: &Rows, those: &Rows| -> Vec<String> {
            let mut rows: Vec<String> = these
                .difference(those)
                .map(|row| self.without_instants(&row.replace(&project, "(project)")))
                .collect();
            rows.sort();
            rows
        };
        let gone = only_in(&before, &after);
        let mut new = only_in(&after, &before);
        new.extend(self.central_entries().await);
        Change { gone, new }
    }

    /// `row` with each date-time from [`Self::since`] on as `now`.
    fn without_instants(&self, row: &str) -> String {
        const PATTERN: &[u8] = b"dddd-dd-dd?dd:dd:dd";
        let bytes = row.as_bytes();
        let mut text = String::new();
        let mut kept = 0;
        let mut at = 0;
        while at + PATTERN.len() <= bytes.len() {
            let found = &bytes[at..at + PATTERN.len()];
            let is_instant = found
                .iter()
                .zip(PATTERN)
                .all(|(byte, pattern)| match pattern {
                    b'd' => byte.is_ascii_digit(),
                    b'?' => matches!(byte, b' ' | b'T'),
                    other => byte == other,
                });
            if !is_instant || row[at..at + PATTERN.len()].replace('T', " ") < self.since {
                at += 1;
                continue;
            }
            text.push_str(&row[kept..at]);
            text.push_str("now");
            at += PATTERN.len();
            // The milliseconds and the `Z`.
            if bytes.get(at) == Some(&b'.') {
                at += 1;
                while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
            }
            at += usize::from(bytes.get(at) == Some(&b'Z'));
            kept = at;
        }
        text.push_str(&row[kept..]);
        text
    }

    /// Makes the database fail every update of the Work Item `wiid`, in both projects.
    pub async fn fail_updates_of(&mut self, wiid: u32) {
        for application in [Application::Website, Application::WebApi] {
            let database = database(application);
            self.root
                .execute(&format!(
                    "CREATE TRIGGER `{database}`.parity_failure \
                     BEFORE UPDATE ON `{database}`.work_items FOR EACH ROW \
                     BEGIN IF NEW.id = {wiid} THEN SIGNAL SQLSTATE '45000'; END IF; END"
                ))
                .await;
        }
    }

    /// Ends [`Self::fail_updates_of`].
    pub async fn stop_failing(&mut self) {
        for application in [Application::Website, Application::WebApi] {
            let database = database(application);
            self.root
                .execute(&format!("DROP TRIGGER `{database}`.parity_failure"))
                .await;
        }
    }

    /// Puts both projects back in the starting state.
    pub async fn put_back(&mut self) {
        for application in [Application::Website, Application::WebApi] {
            let changed: BTreeSet<String> = self.current[&application]
                .symmetric_difference(&self.start)
                .filter_map(|row| row.split(' ').next().map(str::to_owned))
                .collect();
            if !changed.is_empty() {
                self.restore(application, &changed, false).await;
                self.current.insert(application, self.start.clone());
            }
        }
    }

    /// Writes the rows of the starting state into the tables `names` of the project of
    /// `application`, and its members when they are named or `members` says so.
    async fn restore(&mut self, application: Application, names: &BTreeSet<String>, members: bool) {
        let database = database(application);
        let mut statements = vec!["SET FOREIGN_KEY_CHECKS = 0".to_owned()];
        for table in self.tables.iter().filter(|t| names.contains(&t.name)) {
            let (name, columns) = (&table.name, quoted(&table.columns));
            statements.push(format!("DELETE FROM `{database}`.`{name}`"));
            statements.push(format!(
                "INSERT INTO `{database}`.`{name}` ({columns}) SELECT {columns} FROM `{COPY}`.`{name}`"
            ));
            if let Some(next) = table.next_id {
                statements.push(format!(
                    "ALTER TABLE `{database}`.`{name}` AUTO_INCREMENT = {next}"
                ));
            }
        }
        if members || names.contains("members") {
            let id = self.ids[&application];
            statements.push(format!(
                "DELETE FROM planner.project_roles WHERE project_id = {id}"
            ));
            statements.push(format!(
                "INSERT INTO planner.project_roles (project_id, user_id, role) \
                 SELECT {id}, user_id, role FROM `{COPY}`.members"
            ));
        }
        statements.push("SET FOREIGN_KEY_CHECKS = 1".to_owned());
        self.root.execute(&statements.join("; ")).await;
    }

    /// Ends the comparison.
    pub async fn close(self) {
        self.root.close().await;
    }
}

/// The start of the day before, UTC.
fn yesterday() -> String {
    let day = now().get().date();
    let day = day.previous_day().expect("a day before");
    format!("{day} 00:00:00")
}
