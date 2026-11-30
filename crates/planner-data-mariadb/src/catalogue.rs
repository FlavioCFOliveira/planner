//! Migration catalogues of the central and project databases (database-schema.md Catalogue;
//! D15, D19, D20, D21, D23, D26, D27).
//!
//! Each catalogue is an append-only list of [`CatalogueMigration`]s numbered 1, 2, 3… A migration is a
//! list of [`Step`]s, each one transaction of the migrator (D20): one atomic DDL statement, one
//! `GRANT`, or data statements. `schema_version` and `schema_migrations` are not catalogue steps:
//! the migrator bootstrap creates them (D26).
//!
//! # Templates
//!
//! Step text is a template. Placeholders are replaced when a step is rendered for one database
//! ([`Step::render`]):
//!
//! * [`PROJECT_PLACEHOLDER`] (`{project}`): the project name, in `` `planner_{project}` `` (DA2);
//! * [`RUNTIME_USER_PLACEHOLDER`] and [`RUNTIME_HOST_PLACEHOLDER`]: the runtime account
//!   `'{runtime_user}'@'{runtime_host}'` of GRANT and REVOKE (database-schema.md Privileges).
//!
//! Every other `{` is literal text (for example the `{0,49}` of a `REGEXP`).
//!
//! # Checksum
//!
//! [`CatalogueMigration::checksum`] is the SHA-256 of the template text, before substitution, so it is the
//! same on every installation and for every project (D27). The hashed byte sequence is, for each
//! step in order: its kind tag (`DDL`, `GRANT` or `DML`), the guard of a DDL step, then each
//! statement template, every element followed by a `0x00` byte, and the step followed by a `0x1E`
//! byte. Templates never contain either byte.

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::fmt::Write as _;

use planner_data::migrator::{MigrationChecksum, SchemaTarget, StepKind};
use planner_domain::values::ProjectName;
use sha2::{Digest, Sha256};

/// The central schema version this binary expects (D23): the number of the last migration of
/// [`CENTRAL_CATALOGUE`].
pub const CENTRAL_SCHEMA_VERSION: u16 = 1;

/// Placeholder of the project name in project-catalogue templates.
pub const PROJECT_PLACEHOLDER: &str = "{project}";

/// Placeholder of the runtime account user name (`PLANNER_DB_RUNTIME_USER`, D27).
pub const RUNTIME_USER_PLACEHOLDER: &str = "{runtime_user}";

/// Placeholder of the runtime account host (`PLANNER_DB_RUNTIME_HOST`, D27, operations.md O9).
pub const RUNTIME_HOST_PLACEHOLDER: &str = "{runtime_host}";

/// One catalogue migration (database-schema.md Catalogue).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CatalogueMigration {
    /// Migration number: 1, 2, 3… without gaps.
    pub number: u16,
    /// Catalogue name, e.g. `initial`.
    pub name: &'static str,
    /// Application version (`SemVer`) of the release that introduced it.
    pub app_version: &'static str,
    /// The steps, in execution order.
    pub steps: &'static [Step],
}

impl CatalogueMigration {
    /// The SHA-256 of the steps' template text (D27; byte sequence in the module documentation).
    #[must_use]
    pub fn checksum(&self) -> MigrationChecksum {
        let mut hasher = Sha256::new();
        for step in self.steps {
            step.hash_template(&mut hasher);
        }
        MigrationChecksum(hasher.finalize().into())
    }

    /// [`Self::checksum`] as 64 lowercase hexadecimal digits (`schema_migrations.checksum`).
    #[must_use]
    pub fn checksum_hex(&self) -> String {
        let mut hex = String::with_capacity(64);
        for byte in self.checksum().0 {
            // Writing to a `String` cannot fail.
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }
}

/// A condition checked in `information_schema` before a DDL statement that has no
/// `IF [NOT] EXISTS` form, such as `ADD CONSTRAINT` (database-schema.md Steps and transactions,
/// [S24]). The statement runs only when the condition holds; otherwise the step is a no-op.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DdlGuard {
    /// No constraint named `constraint` exists on `table` of the target database.
    ConstraintAbsent {
        /// Table name, unqualified.
        table: &'static str,
        /// Constraint name.
        constraint: &'static str,
    },
}

impl DdlGuard {
    /// The query that counts the objects the guard looks for, with three parameters in order:
    /// the target database name, then the guard's two names. The guard holds when it returns 0.
    #[must_use]
    pub const fn count_query(&self) -> &'static str {
        match self {
            Self::ConstraintAbsent { .. } => {
                "SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS \
                 WHERE CONSTRAINT_SCHEMA = ? AND TABLE_NAME = ? AND CONSTRAINT_NAME = ?"
            }
        }
    }

    /// The two names bound after the database name in [`Self::count_query`].
    #[must_use]
    pub const fn names(&self) -> (&'static str, &'static str) {
        match self {
            Self::ConstraintAbsent { table, constraint } => (table, constraint),
        }
    }
}

/// One migration step (D20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// Exactly one atomic, idempotent DDL statement ([S62]).
    Ddl {
        /// The statement template.
        statement: &'static str,
        /// The `information_schema` condition for a statement without `IF [NOT] EXISTS`.
        guard: Option<DdlGuard>,
    },
    /// One `GRANT` to the runtime account (D19): `GRANT <privileges> ON <object> TO
    /// '{runtime_user}'@'{runtime_host}'`. Idempotent: granting a privilege already held changes
    /// nothing.
    Grant {
        /// Privilege list, e.g. `SELECT, INSERT`.
        privileges: &'static str,
        /// Fully qualified table (DA2), e.g. `` `planner`.`users` ``.
        object: &'static str,
    },
    /// Data statements, run with the `schema_version` update in one transaction. None of them
    /// may commit implicitly ([S13]).
    Dml {
        /// The statement templates, in order.
        statements: &'static [&'static str],
    },
}

impl Step {
    /// The step kind.
    #[must_use]
    pub const fn kind(&self) -> StepKind {
        match self {
            Self::Ddl { .. } => StepKind::Ddl,
            Self::Grant { .. } => StepKind::Grant,
            Self::Dml { .. } => StepKind::Dml,
        }
    }

    /// The statement templates of the step, before substitution.
    #[must_use]
    pub fn templates(&self) -> Vec<Cow<'static, str>> {
        match self {
            Self::Ddl { statement, .. } => vec![Cow::Borrowed(*statement)],
            Self::Grant { privileges, object } => vec![Cow::Owned(format!(
                "GRANT {privileges} ON {object} TO \
                 '{RUNTIME_USER_PLACEHOLDER}'@'{RUNTIME_HOST_PLACEHOLDER}'"
            ))],
            Self::Dml { statements } => statements.iter().copied().map(Cow::Borrowed).collect(),
        }
    }

    /// The statements of the step for `context`, placeholders substituted, in execution order.
    pub fn render(&self, context: &RenderContext<'_>) -> Result<Vec<String>, TemplateError> {
        self.templates()
            .iter()
            .map(|template| context.substitute(template))
            .collect()
    }

    fn hash_template(&self, hasher: &mut Sha256) {
        let tag: &[u8] = match self {
            Self::Ddl { .. } => b"DDL",
            Self::Grant { .. } => b"GRANT",
            Self::Dml { .. } => b"DML",
        };
        hash_element(hasher, tag);
        if let Self::Ddl {
            guard: Some(guard), ..
        } = self
        {
            match guard {
                DdlGuard::ConstraintAbsent { table, constraint } => {
                    hash_element(hasher, b"constraint_absent");
                    hash_element(hasher, table.as_bytes());
                    hash_element(hasher, constraint.as_bytes());
                }
            }
        }
        for template in self.templates() {
            hash_element(hasher, template.as_bytes());
        }
        hasher.update([0x1E]);
    }
}

fn hash_element(hasher: &mut Sha256, element: &[u8]) {
    hasher.update(element);
    hasher.update([0x00]);
}

/// A template that cannot be rendered.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TemplateError {
    /// The runtime user or host contains a character that cannot appear inside the quoted
    /// account name of a GRANT or REVOKE: `'`, `\` or a control character.
    InvalidAccountPart {
        /// `runtime_user` or `runtime_host`.
        part: &'static str,
    },
    /// A template names the project, but the target is the central database.
    ProjectPlaceholderInCentral,
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAccountPart { part } => write!(
                f,
                "{part} contains a quote, a backslash or a control character"
            ),
            Self::ProjectPlaceholderInCentral => {
                f.write_str("a project template was rendered for the central database")
            }
        }
    }
}

impl Error for TemplateError {}

/// The values substituted into templates: the target database and the runtime account of
/// `MariaDbConfig` (`runtime.user`, `runtime_host`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderContext<'a> {
    project: Option<&'a ProjectName>,
    runtime_user: &'a str,
    runtime_host: &'a str,
}

impl<'a> RenderContext<'a> {
    /// A context for `target`, refusing a runtime user or host that cannot be embedded in a
    /// quoted account name (`'`, `\`, control characters): the values come from configuration
    /// and are written into the statement text, because `GRANT` takes no parameters.
    pub fn new(
        target: &'a SchemaTarget,
        runtime_user: &'a str,
        runtime_host: &'a str,
    ) -> Result<Self, TemplateError> {
        check_account_part(runtime_user, "runtime_user")?;
        check_account_part(runtime_host, "runtime_host")?;
        let project = match target {
            SchemaTarget::Central => None,
            SchemaTarget::Project(project) => Some(project),
        };
        Ok(Self {
            project,
            runtime_user,
            runtime_host,
        })
    }

    /// Replaces the placeholders of `template` in one pass, so a substituted value is never
    /// scanned again.
    fn substitute(&self, template: &str) -> Result<String, TemplateError> {
        let mut out = String::with_capacity(template.len() + 64);
        let mut rest = template;
        while let Some(index) = rest.find('{') {
            out.push_str(&rest[..index]);
            let tail = &rest[index..];
            if let Some(after) = tail.strip_prefix(PROJECT_PLACEHOLDER) {
                let project = self
                    .project
                    .ok_or(TemplateError::ProjectPlaceholderInCentral)?;
                // A validated `ProjectName` is `[a-z][a-z0-9_]{0,49}`: safe inside backquotes
                // (DA2).
                out.push_str(project.as_str());
                rest = after;
            } else if let Some(after) = tail.strip_prefix(RUNTIME_USER_PLACEHOLDER) {
                out.push_str(self.runtime_user);
                rest = after;
            } else if let Some(after) = tail.strip_prefix(RUNTIME_HOST_PLACEHOLDER) {
                out.push_str(self.runtime_host);
                rest = after;
            } else {
                out.push('{');
                rest = &tail[1..];
            }
        }
        out.push_str(rest);
        Ok(out)
    }
}

fn check_account_part(value: &str, part: &'static str) -> Result<(), TemplateError> {
    if value
        .chars()
        .any(|c| c == '\'' || c == '\\' || c.is_control())
    {
        Err(TemplateError::InvalidAccountPart { part })
    } else {
        Ok(())
    }
}

/// The central catalogue (database `planner`).
pub static CENTRAL_CATALOGUE: &[CatalogueMigration] = &[CatalogueMigration {
    number: 1,
    name: "initial",
    app_version: "0.1.0",
    steps: CENTRAL_MIGRATION_1,
}];

/// Migration 1 of the central catalogue: the initial schema (database-schema.md Central database
/// `planner`).
const CENTRAL_MIGRATION_1: &[Step] = &[
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`users` (
  id       MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  idp_subject    VARCHAR(255) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  name           VARCHAR(64) NULL,
  email          VARCHAR(64) NULL,
  displayname    VARCHAR(200) NULL,
  photo_key      BINARY(16) NULL,
  is_admin       TINYINT UNSIGNED NOT NULL DEFAULT 0,
  is_deactivated TINYINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_users_idp_subject (idp_subject),
  CONSTRAINT ck_users_idp_subject
    CHECK (idp_subject <> '' AND idp_subject NOT REGEXP '(?-i)[^ -~]|^ | $'),
  CONSTRAINT ck_users_displayname    CHECK (displayname IS NULL OR displayname <> ''),
  CONSTRAINT ck_users_is_admin       CHECK (is_admin IN (0,1)),
  CONSTRAINT ck_users_is_deactivated CHECK (is_deactivated IN (0,1))
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`projects` (
  id    SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name  VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  state ENUM('provisioning','active','deleting') NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_projects_name (name),
  CONSTRAINT ck_projects_name CHECK (name REGEXP '(?-i)(?s)^[a-z][a-z0-9_]{0,49}(?!.)')
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`project_roles` (
  id   MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  project_id SMALLINT UNSIGNED NOT NULL,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  role       ENUM('owner','member','viewer') NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_project_roles (project_id, user_id),
  KEY ix_project_roles_user (user_id),
  CONSTRAINT fk_project_roles_project FOREIGN KEY (project_id) REFERENCES `planner`.`projects` (id) ON DELETE CASCADE,
  CONSTRAINT fk_project_roles_user    FOREIGN KEY (user_id)    REFERENCES `planner`.`users` (id)    ON DELETE RESTRICT
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`tokens` (
  id    MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  secret_hash BINARY(32) NOT NULL,
  deviceid    CHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  issueddt    DATETIME    NOT NULL,
  expiresdt   DATETIME    NOT NULL,
  revoked     TINYINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_tokens_secret_hash (secret_hash),
  KEY ix_tokens_user (user_id),
  CONSTRAINT fk_tokens_user FOREIGN KEY (user_id) REFERENCES `planner`.`users` (id) ON DELETE RESTRICT,
  CONSTRAINT ck_tokens_deviceid CHECK (deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_tokens_expiry   CHECK (expiresdt > issueddt),
  CONSTRAINT ck_tokens_revoked  CHECK (revoked IN (0,1))
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`token_grants` (
  token_id MEDIUMINT UNSIGNED NOT NULL,
  project_id SMALLINT UNSIGNED NOT NULL,
  level      ENUM('read','read+write') NOT NULL,
  PRIMARY KEY (token_id, project_id),
  KEY ix_token_grants_project (project_id),
  CONSTRAINT fk_token_grants_token   FOREIGN KEY (token_id)   REFERENCES `planner`.`tokens` (id)   ON DELETE CASCADE,
  CONSTRAINT fk_token_grants_project FOREIGN KEY (project_id) REFERENCES `planner`.`projects` (id) ON DELETE CASCADE
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`sessions` (
  id_hash    BINARY(32)         NOT NULL,
  user_id    MEDIUMINT UNSIGNED NOT NULL,
  csrf_token BINARY(32)         NOT NULL,
  createddt  DATETIME           NOT NULL,
  lastseendt DATETIME           NOT NULL,
  PRIMARY KEY (id_hash),
  KEY ix_sessions_user (user_id),
  KEY ix_sessions_lastseen (lastseendt),
  KEY ix_sessions_created (createddt),
  CONSTRAINT fk_sessions_user FOREIGN KEY (user_id) REFERENCES `planner`.`users` (id) ON DELETE RESTRICT,
  CONSTRAINT ck_sessions_seen CHECK (lastseendt >= createddt)
) ENGINE=InnoDB"),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`audit_log` (
  id  MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  createddt DATETIME    NOT NULL,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  deviceid  VARCHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  action    ENUM('create','modify','delete') NOT NULL,
  entity    ENUM('project','user','role','token') NOT NULL,
  entityid MEDIUMINT UNSIGNED NOT NULL,
  PRIMARY KEY (id),
  KEY ix_audit_log_entity (entity, entityid),
  KEY ix_audit_log_createddt (createddt),
  CONSTRAINT ck_audit_log_deviceid
    CHECK (deviceid = 'GUI' OR deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)')
) ENGINE=InnoDB"),
    // Runtime grants (D19, database-schema.md Privileges); nothing on `schema_migrations`.
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`users`"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`projects`"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`project_roles`"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`tokens`"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`token_grants`"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`sessions`"),
    grant(SELECT_INSERT, "`planner`.`audit_log`"),
    grant(SELECT, "`planner`.`schema_version`"),
];

/// A DDL step without guard.
const fn ddl(statement: &'static str) -> Step {
    Step::Ddl {
        statement,
        guard: None,
    }
}

/// Runtime privileges on a table the runtime account reads and writes.
const SELECT_INSERT_UPDATE_DELETE: &str = "SELECT, INSERT, UPDATE, DELETE";
/// Runtime privileges on an `audit_log` table: append-only (FR-AUD-006).
const SELECT_INSERT: &str = "SELECT, INSERT";
/// Runtime privileges on a `schema_version` table.
const SELECT: &str = "SELECT";

/// A runtime GRANT step.
const fn grant(privileges: &'static str, object: &'static str) -> Step {
    Step::Grant { privileges, object }
}
