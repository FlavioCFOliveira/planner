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

use crate::migrator::PROJECT_DATABASE_PREFIX;

/// The central schema version this binary expects (D23): the number of the last migration of
/// [`CENTRAL_CATALOGUE`].
pub const CENTRAL_SCHEMA_VERSION: u16 = 4;

/// The project schema version this binary expects (D23): the number of the last migration of
/// [`PROJECT_CATALOGUE`].
pub const PROJECT_SCHEMA_VERSION: u16 = 6;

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
/// \[S24\]). The statement runs only when the condition holds; otherwise the step is a no-op.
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
    /// Exactly one atomic, idempotent DDL statement (\[S62\]).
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
    /// One `REVOKE` from the runtime account: `REVOKE <privileges> ON <object> FROM
    /// '{runtime_user}'@'{runtime_host}'`. A table-level grant stays in `mysql.tables_priv`
    /// after its table is dropped, so a migration that drops a table revokes its grant
    /// explicitly. Idempotent: the executor ignores [`REVOKE_MISSING_GRANT_ERROR`] (the grant
    /// is already gone) and no other error (database-schema.md, Step kinds; U, 2026-12-04).
    Revoke {
        /// Privilege list, e.g. `SELECT, INSERT`.
        privileges: &'static str,
        /// Fully qualified table (DA2).
        object: &'static str,
    },
    /// Data statements, run with the `schema_version` update in one transaction. None of them
    /// may commit implicitly (\[S13\]).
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
            Self::Revoke { .. } => StepKind::Revoke,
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
            Self::Revoke { privileges, object } => {
                vec![Cow::Owned(revoke_template(privileges, object))]
            }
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
            Self::Revoke { .. } => b"REVOKE",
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
        let project = match target {
            SchemaTarget::Central => None,
            SchemaTarget::Project(project) => Some(project),
        };
        Self::with_project(project, runtime_user, runtime_host)
    }

    fn with_project(
        project: Option<&'a ProjectName>,
        runtime_user: &'a str,
        runtime_host: &'a str,
    ) -> Result<Self, TemplateError> {
        check_account_part(runtime_user, "runtime_user")?;
        check_account_part(runtime_host, "runtime_host")?;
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
pub static CENTRAL_CATALOGUE: &[CatalogueMigration] = &[
    CatalogueMigration {
        number: 1,
        name: "initial",
        app_version: "0.1.0",
        steps: CENTRAL_MIGRATION_1,
    },
    CatalogueMigration {
        number: 2,
        name: "cli_login",
        app_version: "0.1.0",
        steps: CENTRAL_MIGRATION_2,
    },
    CatalogueMigration {
        number: 3,
        name: "ms_dates_audit_changes",
        app_version: "0.1.0",
        steps: CENTRAL_MIGRATION_3,
    },
    CatalogueMigration {
        number: 4,
        name: "audit_filter",
        app_version: "0.3.0",
        steps: CENTRAL_MIGRATION_4,
    },
];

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

/// Migration 2 of the central catalogue, `cli_login` (database-schema.md Central migration 2,
/// D29): from tokens with per-project grants to the CLI login model, with `tokens.kind`, the
/// access credential and its expiry, `refresheddt`, and the tables `refresh_credentials` and
/// `auth_codes`. Every token issued with grants is revoked (step 1), without audit entry.
const CENTRAL_MIGRATION_2: &[Step] = &[
    Step::Dml {
        statements: &["UPDATE `planner`.`tokens` SET revoked = 1 WHERE revoked = 0"],
    },
    // The grant of migration 1 on `token_grants` would outlive the table in
    // `mysql.tables_priv` (TOQ-048, verified on MariaDB 11.8): revoked before the DROP.
    revoke(SELECT_INSERT_UPDATE_DELETE, "`planner`.`token_grants`"),
    ddl(r"DROP TABLE IF EXISTS `planner`.`token_grants`"),
    ddl(
        r"ALTER TABLE `planner`.`tokens` RENAME COLUMN IF EXISTS secret_hash TO access_hash, DROP INDEX IF EXISTS uq_tokens_secret_hash, ADD UNIQUE KEY IF NOT EXISTS uq_tokens_access_hash (access_hash)",
    ),
    ddl(
        r"ALTER TABLE `planner`.`tokens` ADD COLUMN IF NOT EXISTS kind ENUM('login','setup-token') NULL AFTER user_id, ADD COLUMN IF NOT EXISTS access_expiresdt DATETIME NULL AFTER access_hash, ADD COLUMN IF NOT EXISTS refresheddt DATETIME NULL AFTER issueddt",
    ),
    Step::Dml {
        statements: &[
            "UPDATE `planner`.`tokens` SET kind = 'login', refresheddt = issueddt, \
             access_expiresdt = issueddt WHERE kind IS NULL",
        ],
    },
    ddl(
        r"ALTER TABLE `planner`.`tokens` MODIFY kind ENUM('login','setup-token') NOT NULL, MODIFY access_expiresdt DATETIME NOT NULL, MODIFY refresheddt DATETIME NOT NULL",
    ),
    Step::Ddl {
        statement: r"ALTER TABLE `planner`.`tokens` ADD CONSTRAINT ck_tokens_refreshed CHECK (refresheddt >= issueddt)",
        guard: Some(DdlGuard::ConstraintAbsent {
            table: "tokens",
            constraint: "ck_tokens_refreshed",
        }),
    },
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner`.`refresh_credentials` (
  id          INT UNSIGNED       NOT NULL AUTO_INCREMENT,
  token_id    MEDIUMINT UNSIGNED NOT NULL,
  secret_hash BINARY(32)         NOT NULL,
  issueddt    DATETIME           NOT NULL,
  replaced    TINYINT UNSIGNED   NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_refresh_credentials_hash (secret_hash),
  KEY ix_refresh_credentials_token (token_id),
  CONSTRAINT fk_refresh_credentials_token FOREIGN KEY (token_id) REFERENCES `planner`.`tokens` (id) ON DELETE RESTRICT,
  CONSTRAINT ck_refresh_credentials_replaced CHECK (replaced IN (0,1))
) ENGINE=InnoDB",
    ),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner`.`refresh_credentials`",
    ),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner`.`auth_codes` (
  code_hash      BINARY(32)         NOT NULL,
  user_id        MEDIUMINT UNSIGNED NOT NULL,
  kind           ENUM('login','setup-token') NOT NULL,
  deviceid       CHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  code_challenge CHAR(43) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  redirect_port  SMALLINT UNSIGNED  NULL,
  createddt      DATETIME           NOT NULL,
  expiresdt      DATETIME           NOT NULL,
  used           TINYINT UNSIGNED   NOT NULL DEFAULT 0,
  token_id       MEDIUMINT UNSIGNED NULL,
  PRIMARY KEY (code_hash),
  KEY ix_auth_codes_user (user_id),
  KEY ix_auth_codes_token (token_id),
  KEY ix_auth_codes_expires (expiresdt),
  CONSTRAINT fk_auth_codes_user FOREIGN KEY (user_id) REFERENCES `planner`.`users` (id) ON DELETE RESTRICT,
  CONSTRAINT fk_auth_codes_token FOREIGN KEY (token_id) REFERENCES `planner`.`tokens` (id) ON DELETE RESTRICT,
  CONSTRAINT ck_auth_codes_deviceid  CHECK (deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_auth_codes_challenge CHECK (code_challenge REGEXP '(?-i)(?s)^[A-Za-z0-9_-]{43}(?!.)'),
  CONSTRAINT ck_auth_codes_port      CHECK (redirect_port IS NULL OR redirect_port > 0),
  CONSTRAINT ck_auth_codes_expiry    CHECK (expiresdt > createddt),
  CONSTRAINT ck_auth_codes_used      CHECK (used IN (0,1)),
  CONSTRAINT ck_auth_codes_token     CHECK ((used = 0 AND token_id IS NULL) OR (used = 1 AND token_id IS NOT NULL))
) ENGINE=InnoDB"),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner`.`auth_codes`"),
];

/// Migration 4 of the central catalogue, `audit_filter` (database-schema.md Central migration 4,
/// D36): the indexes of the filter of the audit log, by action, by user and by date, the last
/// in place of `ix_audit_log_createddt`, its prefix. One atomic `ALTER TABLE` whose clauses carry
/// `IF NOT EXISTS` or `IF EXISTS`, so a re-run is a no-op (D20). An index needs
/// no GRANT.
const CENTRAL_MIGRATION_4: &[Step] = &[ddl(
    r"ALTER TABLE `planner`.`audit_log` ADD INDEX IF NOT EXISTS ix_audit_log_action (action), ADD INDEX IF NOT EXISTS ix_audit_log_user (user_id, action, createddt), ADD INDEX IF NOT EXISTS ix_audit_log_date (createddt, action), DROP INDEX IF EXISTS ix_audit_log_createddt",
)];

/// Migration 3 of the central catalogue, `ms_dates_audit_changes` (database-schema.md Central
/// migration 3, D30, D31): `audit_log.createddt` gains milliseconds and the entry its
/// `changes`. Every step is one atomic `ALTER TABLE`; no GRANT step, the runtime account's
/// table-level `SELECT, INSERT` on `audit_log` covers the new column (TOQ-054, proved by the
/// migration test).
const CENTRAL_MIGRATION_3: &[Step] = &[
    ddl(
        r"ALTER TABLE `planner`.`audit_log` MODIFY createddt DATETIME(3) NOT NULL, ADD COLUMN IF NOT EXISTS changes MEDIUMTEXT NULL AFTER entityid",
    ),
    Step::Ddl {
        statement: r"ALTER TABLE `planner`.`audit_log` ADD CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))",
        guard: Some(DdlGuard::ConstraintAbsent {
            table: "audit_log",
            constraint: "ck_audit_log_changes",
        }),
    },
];

/// The project catalogue (every database `planner_<project>`).
pub static PROJECT_CATALOGUE: &[CatalogueMigration] = &[
    CatalogueMigration {
        number: 1,
        name: "initial",
        app_version: "0.1.0",
        steps: PROJECT_MIGRATION_1,
    },
    CatalogueMigration {
        number: 2,
        name: "ms_dates_audit_changes",
        app_version: "0.1.0",
        steps: PROJECT_MIGRATION_2,
    },
    CatalogueMigration {
        number: 3,
        name: "work_item_assignee",
        app_version: "0.2.0",
        steps: PROJECT_MIGRATION_3,
    },
    CatalogueMigration {
        number: 4,
        name: "board_wip_limit",
        app_version: "0.2.0",
        steps: PROJECT_MIGRATION_4,
    },
    CatalogueMigration {
        number: 5,
        name: "list_totals",
        app_version: "0.2.1",
        steps: PROJECT_MIGRATION_5,
    },
    CatalogueMigration {
        number: 6,
        name: "audit_filter",
        app_version: "0.3.0",
        steps: PROJECT_MIGRATION_6,
    },
];

/// Migration 6 of the project catalogue, `audit_filter` (database-schema.md Project migration 6,
/// D36, D37): the indexes of the filter of the audit log, by action, by user and by date, the last in
/// place of `ix_audit_log_createddt`, its prefix, and the stored
/// count of its oldest entries by action. Step 3 counts the entries up to the stored `upto_id`,
/// which may be before the end of the log, and is idempotent: a second run counts the same entries.
/// The columns default to 0 because provisioning repeats every migration over a database that it
/// left half made, and the `INSERT` of migration 5 names none of them. No GRANT step: the runtime
/// account's table-level grant on `audit_checkpoint` covers the new columns. Provisioning replays it
/// after migration 5, over an empty log.
const PROJECT_MIGRATION_6: &[Step] = &[
    ddl(
        r"ALTER TABLE `planner_{project}`.`audit_log` ADD INDEX IF NOT EXISTS ix_audit_log_action (action), ADD INDEX IF NOT EXISTS ix_audit_log_user (user_id, action, createddt), ADD INDEX IF NOT EXISTS ix_audit_log_date (createddt, action), DROP INDEX IF EXISTS ix_audit_log_createddt",
    ),
    ddl(
        r"ALTER TABLE `planner_{project}`.`audit_checkpoint` ADD COLUMN IF NOT EXISTS create_entries INT UNSIGNED NOT NULL DEFAULT 0, ADD COLUMN IF NOT EXISTS modify_entries INT UNSIGNED NOT NULL DEFAULT 0, ADD COLUMN IF NOT EXISTS delete_entries INT UNSIGNED NOT NULL DEFAULT 0",
    ),
    Step::Dml {
        statements: &[
            r"UPDATE `planner_{project}`.`audit_checkpoint` AS c JOIN (SELECT COUNT(IF(a.action = 'create', 1, NULL)) AS create_entries, COUNT(IF(a.action = 'modify', 1, NULL)) AS modify_entries, COUNT(IF(a.action = 'delete', 1, NULL)) AS delete_entries FROM `planner_{project}`.`audit_log` AS a WHERE a.id <= (SELECT p.upto_id FROM `planner_{project}`.`audit_checkpoint` AS p WHERE p.id = 1)) AS n SET c.create_entries = n.create_entries, c.modify_entries = n.modify_entries, c.delete_entries = n.delete_entries WHERE c.id = 1",
        ],
    },
    Step::Ddl {
        statement: r"ALTER TABLE `planner_{project}`.`audit_checkpoint` ADD CONSTRAINT ck_audit_checkpoint_actions CHECK (create_entries + modify_entries + delete_entries = entries)",
        guard: Some(DdlGuard::ConstraintAbsent {
            table: "audit_checkpoint",
            constraint: "ck_audit_checkpoint_actions",
        }),
    },
];

/// Migration 5 of the project catalogue, `list_totals` (database-schema.md Project migration 5,
/// D34, D35): the stored count of the oldest audit entries and the index of the open and the closed
/// Work Items. The row of `audit_checkpoint` counts the log as it is: a migration runs before any
/// request is served, so no entry is being written. No step changes anything when it runs again
/// (D20): provisioning repeats them all over a database that it left half made. Provisioning replays it after migration 4, over an
/// empty log.
const PROJECT_MIGRATION_5: &[Step] = &[
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`audit_checkpoint` (
  id      TINYINT UNSIGNED NOT NULL PRIMARY KEY,
  upto_id INT UNSIGNED NOT NULL,
  entries INT UNSIGNED NOT NULL,
  CONSTRAINT ck_audit_checkpoint_single CHECK (id = 1),
  CONSTRAINT ck_audit_checkpoint_entries CHECK (entries <= upto_id)
) ENGINE=InnoDB",
    ),
    grant(SELECT_UPDATE, "`planner_{project}`.`audit_checkpoint`"),
    Step::Dml {
        statements: &[
            r"INSERT INTO `planner_{project}`.`audit_checkpoint` (id, upto_id, entries) SELECT 1, COALESCE(MAX(id), 0), COUNT(*) FROM `planner_{project}`.`audit_log` ON DUPLICATE KEY UPDATE id = 1",
        ],
    },
    ddl(
        r"ALTER TABLE `planner_{project}`.`work_items` ADD INDEX IF NOT EXISTS ix_work_items_state (closeddt, kind)",
    ),
];

/// Migration 4 of the project catalogue, `board_wip_limit` (database-schema.md Project
/// migration 4, D33): the optional WIP limit of a tag column (FR-KBN-036) and its CHECK. Two
/// atomic `ALTER TABLE`: the column carries `IF NOT EXISTS` and the constraint its guard, so a
/// re-run is a no-op (D20). No GRANT step: the runtime account's table-level grant on
/// `board_columns` covers the new column. Provisioning replays it after migration 3.
const PROJECT_MIGRATION_4: &[Step] = &[
    ddl(
        r"ALTER TABLE `planner_{project}`.`board_columns` ADD COLUMN IF NOT EXISTS wip_limit SMALLINT UNSIGNED NULL AFTER position",
    ),
    Step::Ddl {
        statement: r"ALTER TABLE `planner_{project}`.`board_columns` ADD CONSTRAINT ck_board_columns_wip CHECK (wip_limit IS NULL OR (kind = 'tag' AND wip_limit >= 1))",
        guard: Some(DdlGuard::ConstraintAbsent {
            table: "board_columns",
            constraint: "ck_board_columns_wip",
        }),
    },
];

/// Migration 3 of the project catalogue, `work_item_assignee` (database-schema.md Project
/// migration 3, D32): the Work Item's optional assignee, a logical reference to `users` (D10),
/// and its index. Both clauses carry `IF NOT EXISTS`, so a re-run is a no-op (D20). No GRANT
/// step: the runtime account's table-level grant on `work_items` covers the new column.
/// Provisioning replays it after migration 2.
const PROJECT_MIGRATION_3: &[Step] = &[ddl(
    r"ALTER TABLE `planner_{project}`.`work_items` ADD COLUMN IF NOT EXISTS assignee_id MEDIUMINT UNSIGNED NULL AFTER release_id, ADD INDEX IF NOT EXISTS ix_work_items_assignee (assignee_id)",
)];

/// Migration 2 of the project catalogue, `ms_dates_audit_changes` (database-schema.md Project
/// migration 2, D30, D31): the Work Item state dates and the audit `createddt` gain
/// milliseconds, and the entry its `changes`. Provisioning replays it after migration 1.
const PROJECT_MIGRATION_2: &[Step] = &[
    ddl(
        r"ALTER TABLE `planner_{project}`.`work_items` MODIFY starteddt DATETIME(3) NULL, MODIFY closeddt DATETIME(3) NULL",
    ),
    ddl(
        r"ALTER TABLE `planner_{project}`.`audit_log` MODIFY createddt DATETIME(3) NOT NULL, ADD COLUMN IF NOT EXISTS changes MEDIUMTEXT NULL AFTER entityid",
    ),
    Step::Ddl {
        statement: r"ALTER TABLE `planner_{project}`.`audit_log` ADD CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))",
        guard: Some(DdlGuard::ConstraintAbsent {
            table: "audit_log",
            constraint: "ck_audit_log_changes",
        }),
    },
];

/// Migration 1 of the project catalogue: the initial schema and the `project_settings` row
/// (database-schema.md Project database `planner_<project>`), tables in creation order.
const PROJECT_MIGRATION_1: &[Step] = &[
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`project_settings` (
  id          TINYINT UNSIGNED NOT NULL PRIMARY KEY,
  description MEDIUMTEXT NULL,
  CONSTRAINT ck_project_settings_single CHECK (id = 1),
  CONSTRAINT ck_project_settings_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB",
    ),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`sprints` (
  id            SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name          VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  goal          MEDIUMTEXT NULL,
  startdt       DATE NOT NULL,
  enddt         DATE NOT NULL,
  state         ENUM('planned','active','closed') NOT NULL DEFAULT 'planned',
  active_marker TINYINT UNSIGNED AS (IF(state = 'active', 1, NULL)) PERSISTENT,
  PRIMARY KEY (id),
  UNIQUE KEY uq_sprints_name (name),
  UNIQUE KEY uq_sprints_one_active (active_marker),
  CONSTRAINT ck_sprints_name  CHECK (name <> ''),
  CONSTRAINT ck_sprints_goal  CHECK (goal IS NULL OR goal <> ''),
  CONSTRAINT ck_sprints_dates CHECK (enddt >= startdt)
) ENGINE=InnoDB"),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`releases` (
  id          SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name        VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  description MEDIUMTEXT NULL,
  plandt      DATE NULL,
  releaseddt  DATE NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_releases_name (name),
  CONSTRAINT ck_releases_name CHECK (name <> ''),
  CONSTRAINT ck_releases_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB",
    ),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`work_items` (
  id    MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  kind        ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue') NOT NULL,
  title       VARCHAR(200) NOT NULL,
  description MEDIUMTEXT NOT NULL,
  parent_id MEDIUMINT UNSIGNED NULL,
  parent_kind ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue') NULL,
  planstart   DATE NULL,
  planend     DATE NULL,
  starteddt   DATETIME    NULL,
  closeddt    DATETIME    NULL,
  sprint_id   SMALLINT UNSIGNED NULL,
  release_id  SMALLINT UNSIGNED NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_work_items_id_kind (id, kind),
  KEY ix_work_items_parent  (parent_id, parent_kind, closeddt),
  KEY ix_work_items_sprint  (sprint_id, closeddt),
  KEY ix_work_items_release (release_id, closeddt),
  CONSTRAINT fk_work_items_parent FOREIGN KEY (parent_id, parent_kind)
    REFERENCES `planner_{project}`.`work_items` (id, kind) ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT fk_work_items_sprint  FOREIGN KEY (sprint_id)  REFERENCES `planner_{project}`.`sprints` (id)
    ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT fk_work_items_release FOREIGN KEY (release_id) REFERENCES `planner_{project}`.`releases` (id)
    ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT ck_work_items_title       CHECK (title <> ''),
  CONSTRAINT ck_work_items_description CHECK (description <> ''),
  CONSTRAINT ck_work_items_parent_pair
    CHECK ((parent_id IS NULL) = (parent_kind IS NULL)),
  CONSTRAINT ck_work_items_hierarchy CHECK (
       parent_kind IS NULL
    OR (kind = 'feature'   AND parent_kind = 'epic')
    OR (kind = 'userstory' AND parent_kind = 'feature')
    OR (kind = 'task'      AND parent_kind IN ('userstory','defect','refactoring','spike'))),
  CONSTRAINT ck_work_items_sprint_kind  CHECK (sprint_id  IS NULL OR kind NOT IN ('epic','feature')),
  CONSTRAINT ck_work_items_release_kind CHECK (release_id IS NULL OR kind <> 'issue')
) ENGINE=InnoDB",
    ),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`blockings` (
  blocker_id MEDIUMINT UNSIGNED NOT NULL,
  blocker_kind ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue')
               NOT NULL DEFAULT 'issue',
  blocked_id MEDIUMINT UNSIGNED NOT NULL,
  PRIMARY KEY (blocker_id, blocked_id),
  KEY ix_blockings_blocker (blocker_id, blocker_kind),
  KEY ix_blockings_blocked (blocked_id),
  CONSTRAINT fk_blockings_blocker FOREIGN KEY (blocker_id, blocker_kind)
    REFERENCES `planner_{project}`.`work_items` (id, kind) ON DELETE CASCADE ON UPDATE RESTRICT,
  CONSTRAINT fk_blockings_blocked FOREIGN KEY (blocked_id)
    REFERENCES `planner_{project}`.`work_items` (id) ON DELETE CASCADE ON UPDATE RESTRICT,
  CONSTRAINT ck_blockings_blocker_is_issue CHECK (blocker_kind = 'issue'),
  CONSTRAINT ck_blockings_not_self         CHECK (blocker_id <> blocked_id)
) ENGINE=InnoDB",
    ),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`tags` (
  id     SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name        VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  value       VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL DEFAULT '',
  color       MEDIUMINT UNSIGNED NULL,
  description MEDIUMTEXT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_tags_name_value (name, value),
  CONSTRAINT ck_tags_name  CHECK (name REGEXP '(?-i)(?s)^[a-z0-9_-]{1,50}(?!.)'),
  CONSTRAINT ck_tags_value CHECK (value = '' OR value REGEXP '(?-i)(?s)^[a-z0-9_-]{1,50}(?!.)'),
  CONSTRAINT ck_tags_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB"),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`work_item_tags` (
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  tag_id  SMALLINT UNSIGNED NOT NULL,
  PRIMARY KEY (work_item_id, tag_id),
  KEY ix_work_item_tags_tag (tag_id),
  CONSTRAINT fk_work_item_tags_wi  FOREIGN KEY (work_item_id) REFERENCES `planner_{project}`.`work_items` (id) ON DELETE CASCADE,
  CONSTRAINT fk_work_item_tags_tag FOREIGN KEY (tag_id)       REFERENCES `planner_{project}`.`tags` (id)       ON DELETE CASCADE
) ENGINE=InnoDB",
    ),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`comments` (
  id           INT UNSIGNED NOT NULL AUTO_INCREMENT,
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  kind         ENUM('HYPOTHESIS','TEST','FINDING','DECISION','PROGRESS','UPDATE','NOTE','QUESTION',
                    'FOLLOW-UP','BLOCKER','HANDOFF','ASSUMPTION','RISK','REVIEW','DEBT') NOT NULL,
  text         MEDIUMTEXT NOT NULL,
  author_id MEDIUMINT UNSIGNED NOT NULL,
  createddt    DATETIME    NOT NULL,
  editeddt     DATETIME    NULL,
  PRIMARY KEY (id),
  KEY ix_comments_work_item (work_item_id),
  CONSTRAINT fk_comments_work_item FOREIGN KEY (work_item_id) REFERENCES `planner_{project}`.`work_items` (id) ON DELETE CASCADE,
  CONSTRAINT ck_comments_text CHECK (text <> '')
) ENGINE=InnoDB",
    ),
    ddl(r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`boards` (
  id   SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_boards_name (name),
  CONSTRAINT ck_boards_name CHECK (name <> '')
) ENGINE=InnoDB"),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`board_columns` (
  id         SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  board_id   SMALLINT UNSIGNED NOT NULL,
  kind       ENUM('open','tag','closed') NOT NULL,
  tag_id SMALLINT UNSIGNED NULL,
  position    TINYINT UNSIGNED NULL,
  fixed_kind TINYINT UNSIGNED AS (IF(kind <> 'tag', kind + 0, NULL)) PERSISTENT,
  PRIMARY KEY (id),
  UNIQUE KEY uq_board_columns_tag   (board_id, tag_id),
  UNIQUE KEY uq_board_columns_fixed (board_id, fixed_kind),
  KEY ix_board_columns_tag (tag_id),
  CONSTRAINT fk_board_columns_board FOREIGN KEY (board_id) REFERENCES `planner_{project}`.`boards` (id) ON DELETE CASCADE,
  CONSTRAINT fk_board_columns_tag   FOREIGN KEY (tag_id)   REFERENCES `planner_{project}`.`tags` (id)   ON DELETE CASCADE,
  CONSTRAINT ck_board_columns_tag      CHECK ((kind = 'tag') = (tag_id IS NOT NULL)),
  CONSTRAINT ck_board_columns_position CHECK ((kind = 'tag') = (position IS NOT NULL))
) ENGINE=InnoDB",
    ),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`board_cards` (
  column_id    SMALLINT UNSIGNED NOT NULL,
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  position     INT UNSIGNED NOT NULL,
  PRIMARY KEY (column_id, work_item_id),
  KEY ix_board_cards_order (column_id, position),
  KEY ix_board_cards_work_item (work_item_id),
  CONSTRAINT fk_board_cards_column    FOREIGN KEY (column_id)    REFERENCES `planner_{project}`.`board_columns` (id) ON DELETE CASCADE,
  CONSTRAINT fk_board_cards_work_item FOREIGN KEY (work_item_id) REFERENCES `planner_{project}`.`work_items` (id)    ON DELETE CASCADE
) ENGINE=InnoDB",
    ),
    ddl(
        r"CREATE TABLE IF NOT EXISTS `planner_{project}`.`audit_log` (
  id        INT UNSIGNED NOT NULL AUTO_INCREMENT,
  createddt DATETIME    NOT NULL,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  deviceid  VARCHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  action    ENUM('create','modify','delete') NOT NULL,
  entity    ENUM('workitem','comment','tag','board','sprint','release','project') NOT NULL,
  entityid  INT UNSIGNED NOT NULL,
  PRIMARY KEY (id),
  KEY ix_audit_log_entity (entity, entityid),
  KEY ix_audit_log_createddt (createddt),
  CONSTRAINT ck_audit_log_deviceid
    CHECK (deviceid = 'GUI' OR deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)')
) ENGINE=InnoDB",
    ),
    // The default row (database-schema.md Catalogue); a re-run leaves an existing row unchanged.
    Step::Dml {
        statements: &[
            "INSERT INTO `planner_{project}`.`project_settings` (id) VALUES (1) \
                       ON DUPLICATE KEY UPDATE id = id",
        ],
    },
    // Runtime grants (database-schema.md Privileges); nothing on `schema_migrations`.
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`project_settings`",
    ),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner_{project}`.`sprints`"),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`releases`",
    ),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`work_items`",
    ),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`blockings`",
    ),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner_{project}`.`tags`"),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`work_item_tags`",
    ),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`comments`",
    ),
    grant(SELECT_INSERT_UPDATE_DELETE, "`planner_{project}`.`boards`"),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`board_columns`",
    ),
    grant(
        SELECT_INSERT_UPDATE_DELETE,
        "`planner_{project}`.`board_cards`",
    ),
    grant(SELECT_INSERT, "`planner_{project}`.`audit_log`"),
    grant(SELECT, "`planner_{project}`.`schema_version`"),
];

/// `CREATE DATABASE IF NOT EXISTS` of the project database, with the D3 defaults
/// (database-schema.md Project database; D11).
///
/// The name is embedded only from a validated [`ProjectName`] (DA2): at most 50 characters
/// (FR-PRJ-005), so `planner_<name>` stays within the 58 characters of D11.
#[must_use]
pub fn create_database_statement(project: &ProjectName) -> String {
    format!(
        "CREATE DATABASE IF NOT EXISTS `{PROJECT_DATABASE_PREFIX}{}` CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin",
        project.as_str()
    )
}

/// The MariaDB error a `REVOKE` returns when the account holds no grant on the table
/// (`ER_NONEXISTING_TABLE_GRANT`). `ProjectProvisioner` ignores it, so revoking is idempotent.
pub const REVOKE_MISSING_GRANT_ERROR: u16 = 1147;

/// The exact inverse of every runtime GRANT step of [`PROJECT_CATALOGUE`] on the database of
/// `project`, in reverse order: one `REVOKE <privileges> ON <table> FROM
/// '<runtime_user>'@'<runtime_host>'` per GRANT, for `ProjectProvisioner` (database-schema.md
/// Privileges: table grants survive `DROP DATABASE`). A statement that fails with
/// [`REVOKE_MISSING_GRANT_ERROR`] is to be ignored.
///
/// The project name is embedded only from a validated [`ProjectName`] (DA2).
pub fn revoke_statements(
    project: &ProjectName,
    runtime_user: &str,
    runtime_host: &str,
) -> Result<Vec<String>, TemplateError> {
    let context = RenderContext::with_project(Some(project), runtime_user, runtime_host)?;
    PROJECT_CATALOGUE
        .iter()
        .rev()
        .flat_map(|migration| migration.steps.iter().rev())
        .filter_map(|step| match step {
            Step::Grant { privileges, object } => Some(revoke_template(privileges, object)),
            Step::Ddl { .. } | Step::Revoke { .. } | Step::Dml { .. } => None,
        })
        .map(|template| context.substitute(&template))
        .collect()
}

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
/// Runtime privileges on `audit_checkpoint`, whose one row the migration writes (D34).
const SELECT_UPDATE: &str = "SELECT, UPDATE";
/// Runtime privileges on a `schema_version` table.
const SELECT: &str = "SELECT";

/// A runtime GRANT step.
const fn grant(privileges: &'static str, object: &'static str) -> Step {
    Step::Grant { privileges, object }
}

/// A runtime REVOKE step.
const fn revoke(privileges: &'static str, object: &'static str) -> Step {
    Step::Revoke { privileges, object }
}

/// `REVOKE <privileges> ON <object> FROM '{runtime_user}'@'{runtime_host}'`, placeholders
/// not substituted.
fn revoke_template(privileges: &str, object: &str) -> String {
    format!(
        "REVOKE {privileges} ON {object} FROM \
         '{RUNTIME_USER_PLACEHOLDER}'@'{RUNTIME_HOST_PLACEHOLDER}'"
    )
}

#[cfg(test)]
mod tests {
    //! Catalogue integrity (D23) and the step lint of testing.md Migrations (D20, \[S62\], \[S13\]).

    use super::*;

    /// Leading keywords of the DDL statements MariaDB documents as atomic since 10.6.1 \[S62\].
    /// `DROP TABLE` and `DROP VIEW` are atomic for one object only, checked separately.
    const ATOMIC_DDL: [&str; 8] = [
        "CREATE TABLE",
        "ALTER TABLE",
        "RENAME TABLE",
        "DROP TABLE",
        "CREATE TRIGGER",
        "DROP TRIGGER",
        "CREATE VIEW",
        "DROP VIEW",
    ];

    /// Leading keywords a DML step may use: plain data statements, none of which commits
    /// implicitly \[S13\].
    const DML_KEYWORDS: [&str; 5] = ["INSERT", "UPDATE", "DELETE", "REPLACE", "SELECT"];

    /// `sql` with string literals, quoted identifiers and comments replaced by a space, so
    /// keywords and `;` can be searched without false matches.
    fn code_only(sql: &str) -> String {
        let mut out = String::with_capacity(sql.len());
        let mut chars = sql.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\'' | '"' | '`' => {
                    // A doubled quote inside the literal is an escaped quote; it is skipped as
                    // the end of one literal and the start of the next.
                    for inner in chars.by_ref() {
                        if inner == c {
                            break;
                        }
                    }
                    out.push(' ');
                }
                '-' if chars.peek() == Some(&'-') => {
                    for inner in chars.by_ref() {
                        if inner == '\n' {
                            break;
                        }
                    }
                    out.push(' ');
                }
                '#' => {
                    for inner in chars.by_ref() {
                        if inner == '\n' {
                            break;
                        }
                    }
                    out.push(' ');
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    let mut previous = ' ';
                    for inner in chars.by_ref() {
                        if previous == '*' && inner == '/' {
                            break;
                        }
                        previous = inner;
                    }
                    out.push(' ');
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// The upper-case words of `sql` outside literals and comments, separated by one space.
    fn words(sql: &str) -> String {
        code_only(sql)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_uppercase()
    }

    /// Why `statement` is not a valid DDL step statement, or `None`.
    fn ddl_violation(statement: &str) -> Option<String> {
        if code_only(statement).contains(';') {
            return Some("more than one statement (a `;` outside literals)".to_owned());
        }
        let words = words(statement);
        if words.starts_with("CREATE OR REPLACE") {
            return Some("CREATE OR REPLACE is not atomic".to_owned());
        }
        let Some(keyword) = ATOMIC_DDL
            .iter()
            .find(|keyword| words == **keyword || words.starts_with(&format!("{keyword} ")))
        else {
            return Some(format!("not an atomic DDL statement: {words:.40}"));
        };
        if (*keyword == "DROP TABLE" || *keyword == "DROP VIEW") && words.contains(',') {
            return Some(format!("{keyword} of more than one object"));
        }
        None
    }

    /// Why `statement` cannot be part of a DML step, or `None`.
    fn dml_violation(statement: &str) -> Option<String> {
        if code_only(statement).contains(';') {
            return Some("more than one statement (a `;` outside literals)".to_owned());
        }
        let words = words(statement);
        let first = words.split(' ').next().unwrap_or_default();
        if DML_KEYWORDS.contains(&first) {
            None
        } else {
            Some(format!("may commit implicitly or is not DML: {first}"))
        }
    }

    fn catalogues() -> [(&'static str, &'static [CatalogueMigration], u16); 2] {
        [
            ("central", CENTRAL_CATALOGUE, CENTRAL_SCHEMA_VERSION),
            ("project", PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION),
        ]
    }

    #[test]
    fn expected_versions_equal_the_last_migration_numbers() {
        for (name, catalogue, expected) in catalogues() {
            let last = catalogue.last().map(|migration| migration.number);
            assert_eq!(last, Some(expected), "{name} catalogue");
        }
    }

    #[test]
    fn migration_numbers_are_one_to_n_without_gaps() {
        for (name, catalogue, _) in catalogues() {
            let numbers: Vec<u16> = catalogue.iter().map(|migration| migration.number).collect();
            let expected: Vec<u16> = (1..=u16::try_from(catalogue.len()).expect("fits")).collect();
            assert_eq!(numbers, expected, "{name} catalogue");
        }
    }

    #[test]
    fn every_migration_has_steps_a_name_and_an_app_version() {
        for (name, catalogue, _) in catalogues() {
            for migration in catalogue {
                assert!(!migration.steps.is_empty(), "{name} {}", migration.number);
                assert!(!migration.name.is_empty(), "{name} {}", migration.number);
                let parts: Vec<&str> = migration.app_version.split('.').collect();
                assert!(
                    parts.len() == 3 && parts.iter().all(|part| part.parse::<u32>().is_ok()),
                    "{name} {}: app_version {} is not SemVer",
                    migration.number,
                    migration.app_version
                );
            }
        }
    }

    #[test]
    fn every_ddl_step_is_one_atomic_statement() {
        for (name, catalogue, _) in catalogues() {
            for migration in catalogue {
                for (index, step) in migration.steps.iter().enumerate() {
                    if let Step::Ddl { statement, .. } = step {
                        assert_eq!(
                            ddl_violation(statement),
                            None,
                            "{name} migration {} step {index}",
                            migration.number
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn no_dml_step_commits_implicitly() {
        for (name, catalogue, _) in catalogues() {
            for migration in catalogue {
                for (index, step) in migration.steps.iter().enumerate() {
                    if let Step::Dml { statements } = step {
                        assert!(!statements.is_empty(), "{name} {index}: empty DML step");
                        for statement in *statements {
                            assert_eq!(
                                dml_violation(statement),
                                None,
                                "{name} migration {} step {index}",
                                migration.number
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_grant_step_renders_to_one_grant_statement() {
        let project = ProjectName::new("lint").expect("valid name");
        let target = SchemaTarget::Project(project);
        for (name, catalogue, _) in catalogues() {
            let target = if name == "central" {
                &SchemaTarget::Central
            } else {
                &target
            };
            let context = RenderContext::new(target, "rt", "%").expect("valid account");
            for migration in catalogue {
                for step in migration.steps {
                    if let Step::Grant { .. } = step {
                        let statements = step.render(&context).expect("renders");
                        assert_eq!(statements.len(), 1);
                        assert!(statements[0].starts_with("GRANT "), "{}", statements[0]);
                        assert!(!code_only(&statements[0]).contains(';'));
                    }
                }
            }
        }
    }

    #[test]
    fn every_revoke_step_renders_to_one_revoke_statement() {
        let context = RenderContext::new(&SchemaTarget::Central, "rt", "%").expect("valid");
        let mut seen = 0;
        for (_, catalogue, _) in catalogues() {
            for migration in catalogue {
                for step in migration.steps {
                    if let Step::Revoke { .. } = step {
                        let statements = step.render(&context).expect("renders");
                        assert_eq!(statements.len(), 1);
                        assert!(statements[0].starts_with("REVOKE "), "{}", statements[0]);
                        assert!(
                            statements[0].ends_with(" FROM 'rt'@'%'"),
                            "{}",
                            statements[0]
                        );
                        assert_eq!(step.kind(), StepKind::Revoke);
                        seen += 1;
                    }
                }
            }
        }
        assert_eq!(
            seen, 1,
            "central migration 2 revokes the grant on token_grants"
        );
    }

    #[test]
    fn the_lint_rejects_its_counter_examples() {
        for bad in [
            "CREATE TABLE a (id INT); CREATE TABLE b (id INT)",
            "CREATE TABLE a (id INT);",
            "CREATE INDEX ix ON a (id)",
            "CREATE OR REPLACE TABLE a (id INT)",
            "DROP TABLE a, b",
            "DROP VIEW IF EXISTS v1, v2",
            "TRUNCATE TABLE a",
            "INSERT INTO a VALUES (1)",
            "GRANT SELECT ON a TO 'u'@'h'",
        ] {
            assert!(ddl_violation(bad).is_some(), "accepted as DDL: {bad}");
        }
        for good in [
            "CREATE TABLE IF NOT EXISTS a (c VARCHAR(5) CHECK (c <> ';'))",
            "ALTER TABLE a ADD INDEX ix (c) -- trailing comment; with a semicolon",
            "DROP TABLE IF EXISTS a",
            "create table a (id int)",
        ] {
            assert_eq!(ddl_violation(good), None, "{good}");
        }
        for bad in [
            "CREATE TABLE a (id INT)",
            "TRUNCATE TABLE a",
            "COMMIT",
            "BEGIN",
            "START TRANSACTION",
            "LOCK TABLES a WRITE",
            "GRANT SELECT ON a TO 'u'@'h'",
            "INSERT INTO a VALUES (1); DROP TABLE a",
            "SET autocommit = 1",
        ] {
            assert!(dml_violation(bad).is_some(), "accepted as DML: {bad}");
        }
        for good in [
            "INSERT INTO a (id, c) VALUES (1, 'x;y') ON DUPLICATE KEY UPDATE id = id",
            "UPDATE a SET c = 'commit' WHERE id = 1",
            "delete from a where id = 1",
        ] {
            assert_eq!(dml_violation(good), None, "{good}");
        }
    }

    #[test]
    fn the_checksum_covers_the_template_not_the_runtime_account() {
        // D27: the same checksum for every runtime account name and host, while the rendered
        // GRANT statements differ.
        for (name, catalogue, _) in catalogues() {
            let project = ProjectName::new("sum").expect("valid name");
            let target = if name == "central" {
                SchemaTarget::Central
            } else {
                SchemaTarget::Project(project)
            };
            let first = RenderContext::new(&target, "planner_runtime", "%").expect("valid");
            let second = RenderContext::new(&target, "other_runtime", "10.0.0.5").expect("valid");
            // Every catalogue grants the runtime account; a migration that only alters
            // existing tables (central 3, project 2) needs no GRANT step (database-schema.md,
            // Both migrations, Step kinds).
            assert!(
                catalogue
                    .iter()
                    .any(|m| m.steps.iter().any(|s| matches!(s, Step::Grant { .. }))),
                "{name}: no GRANT step"
            );
            for migration in catalogue {
                let before = migration.checksum();
                let grants: Vec<&Step> = migration
                    .steps
                    .iter()
                    .filter(|step| matches!(step, Step::Grant { .. }))
                    .collect();
                for step in grants {
                    assert_ne!(
                        step.render(&first).expect("renders"),
                        step.render(&second).expect("renders")
                    );
                    assert!(
                        step.templates()[0].contains("'{runtime_user}'@'{runtime_host}'"),
                        "{:?}",
                        step.templates()
                    );
                }
                assert_eq!(migration.checksum(), before);
                assert_eq!(migration.checksum_hex().len(), 64);
            }
        }
    }

    #[test]
    fn the_checksum_changes_with_the_template_text() {
        const CHANGED: &[Step] = &[grant(SELECT, "`planner`.`users`")];
        const ORIGINAL: &[Step] = &[grant(SELECT_INSERT, "`planner`.`users`")];
        let migration = |steps| CatalogueMigration {
            number: 1,
            name: "x",
            app_version: "0.1.0",
            steps,
        };
        assert_ne!(
            migration(CHANGED).checksum(),
            migration(ORIGINAL).checksum()
        );
        assert_eq!(
            migration(ORIGINAL).checksum(),
            migration(ORIGINAL).checksum()
        );
        // Name and application version are not part of the checksum (D27: the steps' text).
        let renamed = CatalogueMigration {
            name: "y",
            app_version: "9.9.9",
            ..migration(ORIGINAL)
        };
        assert_eq!(renamed.checksum(), migration(ORIGINAL).checksum());
    }
}
