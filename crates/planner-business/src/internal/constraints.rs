//! The `DataError` constraint mapping, generated at build time by tpl from the committed schema
//! dumps (architecture.md Code generation CG5, CG7; layered-architecture.md Errors; web-api.md
//! Status mapping, Business-rule codes).
//!
//! * `UniqueViolation` (1062): the code of the constraint where web-api.md names one, keyed by
//!   the table of the repository called, `PRIMARY` included (`work_item_tags` →
//!   `TAG_ALREADY_APPLIED`, `blockings` → `WI_LINK_EXISTS`); otherwise `DUPLICATE`.
//! * `ForeignKeyViolation` with `Referenced` (1451): the code of the foreign key
//!   (`SPR_HAS_ITEMS`, `REL_HAS_ITEMS`), otherwise `IN_USE`; with `Missing` (1452):
//!   `REFERENCE_NOT_FOUND`.
//! * `CheckViolation` (4025): `INTERNAL` (LA22).
//!
//! The codes per constraint come from `.tpl/templates/_model.jinja` (CG8).

use planner_business_contracts::error::Code;

/// The refusal a constraint violation maps to: its code and, for a business-rule code, the
/// requirement it enforces (web-api.md W2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapped {
    /// The code.
    pub code: Code,
    /// The requirement; `None` for the generic codes.
    pub requirement: Option<&'static str>,
    /// Whether the violation is no refusal: another operation did the same at the same time, and
    /// the one that lost runs again and finds it done (L4).
    pub rerun: bool,
}

impl Mapped {
    /// A duplicate key with no code of its own.
    pub const DUPLICATE: Self = Self {
        code: Code::Duplicate,
        requirement: None,
        rerun: false,
    };

    /// A duplicate key of the same thing done twice at once ([`Mapped::rerun`]).
    pub const RERUN: Self = Self {
        rerun: true,
        ..Self::DUPLICATE
    };

    /// A row still referenced, with no code of its own.
    pub const IN_USE: Self = Self {
        code: Code::InUse,
        requirement: None,
        rerun: false,
    };

    /// A referenced row missing.
    pub const REFERENCE_NOT_FOUND: Self = Self {
        code: Code::ReferenceNotFound,
        requirement: None,
        rerun: false,
    };

    /// The business-rule `code` of a constraint enforcing `requirement`.
    #[must_use]
    pub const fn rule(code: Code, requirement: &'static str) -> Self {
        Self {
            code,
            requirement: Some(requirement),
            rerun: false,
        }
    }
}

/// The central database `planner`.
#[allow(
    clippy::match_same_arms,
    reason = "generated: one arm per constraint of the dump, so each mapping reads on its own"
)]
pub mod central {
    include!(concat!(env!("OUT_DIR"), "/tpl/central/constraints.rs"));
}

/// A project database `planner_<project>`.
#[allow(
    clippy::match_same_arms,
    reason = "generated: one arm per constraint of the dump, so each mapping reads on its own"
)]
pub mod project {
    include!(concat!(env!("OUT_DIR"), "/tpl/project/constraints.rs"));
}

/// A table of either database: the key of the mapping (the table of the repository called).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Table {
    /// A table of `planner`.
    Central(central::Table),
    /// A table of a `planner_<project>`.
    Project(project::Table),
}

impl Table {
    /// The table name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Central(t) => t.name(),
            Self::Project(t) => t.name(),
        }
    }

    /// What a row of the table is, in the words of a text the client reads.
    #[must_use]
    pub const fn entity(self) -> &'static str {
        use {central::Table as C, project::Table as P};
        match self {
            Self::Central(C::Users) => "user",
            Self::Central(C::Projects) => "project",
            Self::Central(C::ProjectRoles) => "project role",
            Self::Central(C::Tokens) => "token",
            Self::Central(C::RefreshCredentials) => "refresh credential",
            Self::Central(C::AuthCodes) => "login code",
            Self::Central(C::Sessions) => "session",
            Self::Central(C::AuditLog) | Self::Project(P::AuditLog) => "audit entry",
            Self::Central(C::SchemaVersion) | Self::Project(P::SchemaVersion) => "schema version",
            Self::Central(C::SchemaMigrations) | Self::Project(P::SchemaMigrations) => "migration",
            Self::Project(P::AuditCheckpoint) => "count of the audit log",
            Self::Project(P::ProjectSettings) => "project configuration",
            Self::Project(P::Sprints) => "Sprint",
            Self::Project(P::Releases) => "Release",
            Self::Project(P::WorkItems) => "Work Item",
            Self::Project(P::Blockings) => "blocking link",
            Self::Project(P::Tags) => "tag",
            Self::Project(P::WorkItemTags) => "tag of a Work Item",
            Self::Project(P::Comments) => "comment",
            Self::Project(P::Boards) => "board",
            Self::Project(P::BoardColumns) => "board column",
            Self::Project(P::BoardCards) => "board card",
        }
    }

    /// The database kind: `central` or `project`.
    #[must_use]
    pub const fn database(self) -> &'static str {
        match self {
            Self::Central(_) => "central",
            Self::Project(_) => "project",
        }
    }

    /// The refusal of a `UNIQUE` / `PRIMARY` violation of `constraint` on this table;
    /// `None` for a constraint the table does not have.
    #[must_use]
    pub fn unique(self, constraint: &str) -> Option<Mapped> {
        match self {
            Self::Central(t) => t.unique(constraint),
            Self::Project(t) => t.unique(constraint),
        }
    }

    /// Whether a `UNIQUE` violation of `constraint` on this table runs the operation again
    /// ([`Mapped::rerun`]).
    #[must_use]
    pub fn reruns(self, constraint: &str) -> bool {
        self.unique(constraint).is_some_and(|mapped| mapped.rerun)
    }

    /// The refusal of a `FOREIGN KEY` violation of `constraint` in this table's database:
    /// `referenced` for a row still referenced (1451), otherwise a missing referenced row
    /// (1452). `None` for an unknown constraint.
    #[must_use]
    pub fn foreign_key(self, constraint: &str, referenced: bool) -> Option<Mapped> {
        let (known, referenced_code) = match self {
            Self::Central(_) => (
                central::is_foreign_key(constraint),
                central::foreign_key_referenced(constraint),
            ),
            Self::Project(_) => (
                project::is_foreign_key(constraint),
                project::foreign_key_referenced(constraint),
            ),
        };
        if referenced {
            referenced_code
        } else {
            known.then_some(Mapped::REFERENCE_NOT_FOUND)
        }
    }

    /// Whether `constraint` is a `CHECK` of this table's database (LA22: `INTERNAL`).
    #[must_use]
    pub fn is_check(self, constraint: &str) -> bool {
        match self {
            Self::Central(_) => central::is_check(constraint),
            Self::Project(_) => project::is_check(constraint),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::Value;

    use super::{Table, central, project};

    /// The tables of the committed dump `.tpl/context/<db>.json`.
    fn dump_tables(db: &str) -> Vec<Value> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.tpl/context")
            .join(format!("{db}.json"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let dump: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()));
        dump["data"]["database"]["tables"]
            .as_array()
            .unwrap_or_else(|| panic!("{} has no data.database.tables", path.display()))
            .clone()
    }

    /// The `name` of every element of `table[key]` that passes `keep`.
    fn names<'a>(table: &'a Value, key: &str, keep: fn(&Value) -> bool) -> Vec<&'a str> {
        table[key].as_array().map_or_default(|items| {
            items
                .iter()
                .filter(|i| keep(i))
                .filter_map(|i| i["name"].as_str())
                .collect()
        })
    }

    /// Every constraint of the dump of `db` without a mapping, as `db.table.constraint (kind)`.
    fn unmapped(db: &str, table_of: fn(&str) -> Option<Table>) -> Vec<String> {
        let mut missing = Vec::new();
        for table in dump_tables(db) {
            let name = table["name"].as_str().expect("a table has a name");
            let Some(mapped) = table_of(name) else {
                missing.push(format!("{db}.{name} (table)"));
                continue;
            };
            for c in names(&table, "indexes", |i| i["unique"] == Value::Bool(true)) {
                if mapped.unique(c).is_none() {
                    missing.push(format!("{db}.{name}.{c} (unique)"));
                }
            }
            for c in names(&table, "foreign_keys", |_| true) {
                if mapped.foreign_key(c, true).is_none() || mapped.foreign_key(c, false).is_none() {
                    missing.push(format!("{db}.{name}.{c} (foreign key)"));
                }
            }
            for c in names(&table, "check_constraints", |_| true) {
                if !mapped.is_check(c) {
                    missing.push(format!("{db}.{name}.{c} (check)"));
                }
            }
        }
        missing
    }

    /// Every code the mapping of `db` returns, as `db.table.constraint (code)` when the code has
    /// no `detail` of its own (W16, web-api.md Constraint refusal details).
    fn without_detail(db: &str, table_of: fn(&str) -> Option<Table>) -> Vec<String> {
        let mut missing = Vec::new();
        for table in dump_tables(db) {
            let name = table["name"].as_str().expect("a table has a name");
            let Some(mapped) = table_of(name) else {
                continue;
            };
            let unique = names(&table, "indexes", |i| i["unique"] == Value::Bool(true))
                .into_iter()
                .map(|c| (c, mapped.unique(c)));
            let foreign = names(&table, "foreign_keys", |_| true)
                .into_iter()
                .flat_map(|c| {
                    [
                        (c, mapped.foreign_key(c, true)),
                        (c, mapped.foreign_key(c, false)),
                    ]
                });
            for (c, code) in unique.chain(foreign) {
                if let Some(code) = code.map(|m| m.code)
                    && crate::internal::tx_runner::constraint_detail(code).is_none()
                {
                    missing.push(format!("{db}.{name}.{c} ({code})"));
                }
            }
        }
        missing
    }

    /// W16, FR-PLT-010: no constraint refusal falls back to a shared text.
    #[test]
    fn every_code_of_the_mapping_has_its_own_detail() {
        let mut missing = without_detail("central", |n| {
            central::Table::from_name(n).map(Table::Central)
        });
        missing.extend(without_detail("project", |n| {
            project::Table::from_name(n).map(Table::Project)
        }));
        assert!(missing.is_empty(), "codes without a detail: {missing:#?}");
    }

    /// L4, FR-IDN-004: two first logins of one `sub` at once are the only case.
    #[test]
    fn only_the_uniqueness_of_the_sub_runs_the_operation_again() {
        let users = Table::Central(central::Table::Users);
        assert!(users.reruns("uq_users_idp_subject"));
        assert!(!users.reruns("PRIMARY") && !users.reruns("uq_other"));
        for table in central::Table::ALL.iter().copied().map(Table::Central) {
            assert!(table == users || !table.reruns("uq_users_idp_subject"));
        }
    }

    #[test]
    fn every_constraint_of_the_dumps_has_a_mapping() {
        let mut missing = unmapped("central", |n| {
            central::Table::from_name(n).map(Table::Central)
        });
        missing.extend(unmapped("project", |n| {
            project::Table::from_name(n).map(Table::Project)
        }));
        assert!(
            missing.is_empty(),
            "constraints without a mapping: {missing:#?}"
        );
    }
}
