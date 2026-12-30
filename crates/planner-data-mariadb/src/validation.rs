//! Input validation against the MariaDB schema (layered-architecture.md Data validation, LA19,
//! LA22, R7).
//!
//! The rules are generated at build time by tpl from the committed schema dumps (architecture.md
//! Code generation CG5, CG6): one static [`TableRules`] per table, in [`central`] and
//! [`project`], mirrors each column's nullability, type, length (in the unit the column counts),
//! numeric range, `ENUM` members and the row `CHECK`s of the generated shapes (`IN (0,1)`,
//! `<> ''`, `IS NULL OR … <> ''`). Every other `CHECK` is a row check enforced by the
//! hand-written function named after the constraint in `central_checks` or
//! `project_checks` (CG9); the generated code calls it, so a missing one does not compile.
//!
//! The generated `validate` of each row struct calls [`check_column`] and [`row_check`] before
//! any statement; [`check`], [`check_row`] and [`check_limit`] serve the hand-written specific
//! methods. A failure is `DataError::InvalidInput { table, column, rule }` and no statement is
//! issued. Uniqueness, foreign keys and multi-row rules are left to the database.
//!
//! The rules are generated from the committed schema dumps (architecture.md CG6); they are
//! public so that the schema integration test can match the live tables and `CHECK`s by name
//! ([`CENTRAL_TABLES`], [`PROJECT_TABLES`]); the dump check (CG4) covers the rest.

use planner_data::error::DataError;
use sqlx::types::time::{Date, PrimitiveDateTime};

/// Rule: a `NOT NULL` column received NULL.
pub const RULE_NOT_NULL: &str = "NOT NULL";
/// Rule: the value's kind does not fit the column type.
pub const RULE_TYPE: &str = "column type";
/// Rule: the value is longer than the column holds.
pub const RULE_MAX_LENGTH: &str = "maximum length";
/// Rule: the number is outside the range of the column type.
pub const RULE_RANGE: &str = "numeric range";
/// Rule: the date or date-time is outside the `DATE` / `DATETIME` range (years 1000–9999).
pub const RULE_DATE_RANGE: &str = "date range";
/// Rule: the date-time has a fraction finer than the column's fractional-second precision, which
/// the server would truncate (database-schema.md D6, D30).
pub const RULE_FRACTION: &str = "fractional-second precision";
/// Rule: the text is not a member of the column's `ENUM`.
pub const RULE_ENUM: &str = "ENUM member";
/// Rule: a generated column is never written.
pub const RULE_GENERATED: &str = "generated column";
/// Rule: the column is not a column of the table (a defect of the caller).
pub const RULE_UNKNOWN_COLUMN: &str = "unknown column";
/// Rule: a page `limit` must be at least 1 (R1).
pub const RULE_LIMIT: &str = "limit >= 1";

/// Pseudo-column named by a refused page `limit`.
pub const LIMIT_COLUMN: &str = "limit";

/// The unit a column's maximum length counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LengthUnit {
    /// Characters (code points): `VARCHAR`, `CHAR`.
    Characters,
    /// Bytes: `TEXT`, `MEDIUMTEXT` (length prefix counts bytes), `BINARY`.
    Bytes,
}

/// A column type of database-schema.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnType {
    /// `TINYINT UNSIGNED`: 0–255.
    TinyIntUnsigned,
    /// `SMALLINT UNSIGNED`: 0–65,535.
    SmallIntUnsigned,
    /// `MEDIUMINT UNSIGNED`: 0–16,777,215.
    MediumIntUnsigned,
    /// `INT UNSIGNED`: 0–4,294,967,295.
    IntUnsigned,
    /// `VARCHAR(n)`: at most `n` characters.
    Varchar(u32),
    /// `CHAR(n)`: at most `n` characters.
    Char(u32),
    /// `TEXT`: at most 65,535 bytes.
    Text,
    /// `MEDIUMTEXT`: at most 16,777,215 bytes (D7).
    MediumText,
    /// `BINARY(n)`: at most `n` bytes.
    Binary(u32),
    /// `DATE`: 1000-01-01 – 9999-12-31.
    Date,
    /// `DATETIME(p)` with `p` fractional-second digits: 0 is whole seconds (D6), 3 milliseconds
    /// (D30); 1000-01-01 00:00:00 – 9999-12-31 23:59:59.
    DateTime(u8),
    /// `ENUM(...)` with these members, in declaration order.
    Enum(&'static [&'static str]),
}

impl ColumnType {
    /// The `information_schema.COLUMNS.DATA_TYPE` of this type.
    #[must_use]
    pub const fn data_type(self) -> &'static str {
        match self {
            Self::TinyIntUnsigned => "tinyint",
            Self::SmallIntUnsigned => "smallint",
            Self::MediumIntUnsigned => "mediumint",
            Self::IntUnsigned => "int",
            Self::Varchar(_) => "varchar",
            Self::Char(_) => "char",
            Self::Text => "text",
            Self::MediumText => "mediumtext",
            Self::Binary(_) => "binary",
            Self::Date => "date",
            Self::DateTime(_) => "datetime",
            Self::Enum(_) => "enum",
        }
    }

    /// The maximum length and its unit, for the string and binary types.
    #[must_use]
    pub const fn max_length(self) -> Option<(u32, LengthUnit)> {
        match self {
            Self::Varchar(n) | Self::Char(n) => Some((n, LengthUnit::Characters)),
            Self::Text => Some((65_535, LengthUnit::Bytes)),
            Self::MediumText => Some((16_777_215, LengthUnit::Bytes)),
            Self::Binary(n) => Some((n, LengthUnit::Bytes)),
            Self::TinyIntUnsigned
            | Self::SmallIntUnsigned
            | Self::MediumIntUnsigned
            | Self::IntUnsigned
            | Self::Date
            | Self::DateTime(_)
            | Self::Enum(_) => None,
        }
    }

    /// The maximum value, for the unsigned integer types (the minimum is 0, D12).
    #[must_use]
    pub const fn max_value(self) -> Option<u64> {
        match self {
            Self::TinyIntUnsigned => Some(255),
            Self::SmallIntUnsigned => Some(65_535),
            Self::MediumIntUnsigned => Some(16_777_215),
            Self::IntUnsigned => Some(4_294_967_295),
            Self::Varchar(_)
            | Self::Char(_)
            | Self::Text
            | Self::MediumText
            | Self::Binary(_)
            | Self::Date
            | Self::DateTime(_)
            | Self::Enum(_) => None,
        }
    }
}

/// The condition of a generated row `CHECK` on one column (CG9; D14: NULL passes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckKind {
    /// `col <> ''`.
    NotEmpty,
    /// `col IS NULL OR col <> ''`.
    NullOrNotEmpty,
    /// `col IN (0,1)` (D12).
    Boolean,
}

/// A named generated `CHECK` on one column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColumnCheck {
    /// Constraint name as in database-schema.md.
    pub constraint: &'static str,
    /// Its condition.
    pub kind: CheckKind,
}

/// The storage rules of one column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColumnRule {
    /// Column name.
    pub name: &'static str,
    /// Column type.
    pub ty: ColumnType,
    /// Whether the column accepts NULL.
    pub nullable: bool,
    /// Whether the column is a `PERSISTENT` generated column, never written.
    pub generated: bool,
    /// The generated `CHECK` on this column alone, if any.
    pub check: Option<ColumnCheck>,
}

/// The storage rules of one table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableRules {
    /// Table name.
    pub table: &'static str,
    /// Every column, in declaration order.
    pub columns: &'static [ColumnRule],
    /// The other `CHECK`s of the table, each enforced by the hand-written function of the same
    /// name in `central_checks` or `project_checks` (CG9).
    pub row_checks: &'static [&'static str],
}

impl TableRules {
    /// The rule of column `name`, if the table has it.
    #[must_use]
    pub fn column(&self, name: &str) -> Option<&'static ColumnRule> {
        self.columns.iter().find(|c| c.name == name)
    }
}

/// A value about to be written or used as a statement parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'a> {
    /// SQL NULL.
    Null,
    /// Text: string and `ENUM` columns (the `ENUM` literal).
    Text(&'a str),
    /// Bytes: `BINARY` columns.
    Bytes(&'a [u8]),
    /// An unsigned integer: integer columns.
    Unsigned(u64),
    /// A `DATE` value.
    Date(Date),
    /// A `DATETIME` value.
    DateTime(PrimitiveDateTime),
}

/// Checks `value` against column `column` of `table`.
///
/// # Errors
///
/// `DataError::InvalidInput` naming the table, the column and the broken rule: a constraint
/// name for a `CHECK`, otherwise one of the `RULE_*` constants ([`RULE_UNKNOWN_COLUMN`] when
/// the table has no such column).
pub fn check(
    table: &'static TableRules,
    column: &'static str,
    value: Value<'_>,
) -> Result<(), DataError> {
    match table.column(column) {
        Some(rule) => check_column(table, rule, value),
        None => Err(invalid(table, column, RULE_UNKNOWN_COLUMN)),
    }
}

/// Checks `value` against `rule`, a column of `table`.
///
/// # Errors
///
/// As [`check`].
pub fn check_column(
    table: &'static TableRules,
    rule: &'static ColumnRule,
    value: Value<'_>,
) -> Result<(), DataError> {
    let refuse = |broken: &'static str| invalid(table, rule.name, broken);
    if rule.generated {
        return Err(refuse(RULE_GENERATED));
    }
    match (rule.ty, value) {
        (_, Value::Null) => {
            return if rule.nullable {
                Ok(())
            } else {
                Err(refuse(RULE_NOT_NULL))
            };
        }
        (ColumnType::Enum(members), Value::Text(text)) => {
            if !members.contains(&text) {
                return Err(refuse(RULE_ENUM));
            }
        }
        (
            ty @ (ColumnType::Varchar(_)
            | ColumnType::Char(_)
            | ColumnType::Text
            | ColumnType::MediumText),
            Value::Text(text),
        ) => check_length(ty, text.chars().count(), text.len()).map_err(refuse)?,
        (ty @ ColumnType::Binary(_), Value::Bytes(bytes)) => {
            check_length(ty, bytes.len(), bytes.len()).map_err(refuse)?;
        }
        (
            ty @ (ColumnType::TinyIntUnsigned
            | ColumnType::SmallIntUnsigned
            | ColumnType::MediumIntUnsigned
            | ColumnType::IntUnsigned),
            Value::Unsigned(n),
        ) => {
            if ty.max_value().is_some_and(|max| n > max) {
                return Err(refuse(RULE_RANGE));
            }
        }
        (ColumnType::Date, Value::Date(date)) => {
            if !in_date_range(date.year()) {
                return Err(refuse(RULE_DATE_RANGE));
            }
        }
        (ColumnType::DateTime(precision), Value::DateTime(datetime)) => {
            if !in_date_range(datetime.year()) {
                return Err(refuse(RULE_DATE_RANGE));
            }
            if !fits_precision(datetime.nanosecond(), precision) {
                return Err(refuse(RULE_FRACTION));
            }
        }
        _ => return Err(refuse(RULE_TYPE)),
    }
    match rule.check {
        Some(check) if !passes(check.kind, value) => Err(refuse(check.constraint)),
        _ => Ok(()),
    }
}

/// Checks every `(column, value)` of a row of `table`, in order; the first failure is returned.
///
/// # Errors
///
/// As [`check`].
pub fn check_row(
    table: &'static TableRules,
    values: &[(&'static str, Value<'_>)],
) -> Result<(), DataError> {
    values
        .iter()
        .try_for_each(|&(column, value)| check(table, column, value))
}

/// The outcome of the row check `constraint` of `table` (CG9): `outcome` is the result of its
/// hand-written function, whose error names the column the refusal is reported on.
///
/// # Errors
///
/// `DataError::InvalidInput` on that column, with `constraint` as the rule.
pub fn row_check(
    table: &'static TableRules,
    constraint: &'static str,
    outcome: Result<(), &'static str>,
) -> Result<(), DataError> {
    outcome.map_err(|column| invalid(table, column, constraint))
}

/// Checks a page `limit` of a `list` on `table` (R1): at least 1.
///
/// # Errors
///
/// `DataError::InvalidInput` with column [`LIMIT_COLUMN`] and rule [`RULE_LIMIT`] when `limit`
/// is 0.
pub fn check_limit(table: &'static TableRules, limit: u16) -> Result<(), DataError> {
    if limit == 0 {
        Err(invalid(table, LIMIT_COLUMN, RULE_LIMIT))
    } else {
        Ok(())
    }
}

/// The `InvalidInput` of `table.column` and `rule`.
fn invalid(table: &'static TableRules, column: &'static str, rule: &'static str) -> DataError {
    DataError::InvalidInput {
        table: table.table,
        column,
        rule,
    }
}

/// The length check of a string or binary type, given the value's characters and bytes.
fn check_length(ty: ColumnType, chars: usize, bytes: usize) -> Result<(), &'static str> {
    match ty.max_length() {
        Some((max, unit)) => {
            let len = match unit {
                LengthUnit::Characters => chars,
                LengthUnit::Bytes => bytes,
            };
            // `u32` always fits `usize` on the supported (32- and 64-bit) targets.
            if len > max as usize {
                Err(RULE_MAX_LENGTH)
            } else {
                Ok(())
            }
        }
        None => Ok(()),
    }
}

/// Whether `year` is within the `DATE` / `DATETIME` range: the guard of this storage. The rule of
/// the dates that a field accepts is the business layer's (FR-PLT-037); a test compares both.
fn in_date_range(year: i32) -> bool {
    (1000..=9999).contains(&year)
}

/// Whether a fraction of `nanosecond` nanoseconds has no digit beyond `precision` fractional
/// digits, so the server stores it without truncation (D6).
fn fits_precision(nanosecond: u32, precision: u8) -> bool {
    match precision {
        0..=8 => nanosecond.is_multiple_of(10u32.pow(9 - u32::from(precision))),
        _ => true,
    }
}

/// Whether a non-NULL `value` passes `kind`.
fn passes(kind: CheckKind, value: Value<'_>) -> bool {
    match (kind, value) {
        (CheckKind::NotEmpty | CheckKind::NullOrNotEmpty, Value::Text(text)) => !text.is_empty(),
        (CheckKind::Boolean, Value::Unsigned(n)) => n <= 1,
        // NULL passes every CHECK (D14); any other pairing is a defect of the rules.
        (_, Value::Null) => true,
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Generated rules (architecture.md CG5, CG6)
// ---------------------------------------------------------------------------------------------

/// The rules of the central database `planner`, one static per table named after it in upper
/// case (`USERS`, `AUDIT_LOG`, …), and `TABLES`.
pub mod central {
    include!(concat!(env!("OUT_DIR"), "/tpl/central/rules.rs"));
}

/// The rules of a project database `planner_<project>`, one static per table named after it in
/// upper case (`WORK_ITEMS`, `AUDIT_LOG`, …), and `TABLES`.
pub mod project {
    include!(concat!(env!("OUT_DIR"), "/tpl/project/rules.rs"));
}

/// Every table of the central database `planner`.
pub use central::TABLES as CENTRAL_TABLES;
/// Every table of a project database `planner_<project>`.
pub use project::TABLES as PROJECT_TABLES;

// ---------------------------------------------------------------------------------------------
// Hand-written row checks (architecture.md CG9)
// ---------------------------------------------------------------------------------------------
//
// One function per `CHECK` the templates do not generate, named after the constraint. It takes
// the table's generated `CheckRow` and returns `Err(column)`, the column the refusal is
// reported on, when the row breaks the constraint. NULL passes (D14). Every `REGEXP` is
// case-sensitive (D13) and matches the whole value, a trailing newline included (D28).

/// `Ok` when `holds`, otherwise `Err(column)`.
fn holds(holds: bool, column: &'static str) -> Result<(), &'static str> {
    if holds { Ok(()) } else { Err(column) }
}

/// `(?-i)(?s)^[A-Za-z0-9]{24}(?!.)`.
fn is_cli_device_id(text: &str) -> bool {
    text.len() == 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `(?-i)(?s)^[a-z0-9_-]{1,50}(?!.)`.
fn is_tag_token(text: &str) -> bool {
    (1..=50).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Row checks of the central database `planner`. Left out with the central repository bases
/// under the cfg `planner_no_central_sql` (build.rs).
#[cfg(not(planner_no_central_sql))]
#[allow(
    dead_code,
    reason = "called by the generated `validate`, used by the repositories (tasks #32–#34)"
)]
pub(crate) mod central_checks {
    use super::{holds, is_cli_device_id};
    use crate::repositories::base::central::{
        audit_log, auth_codes, projects, schema_version, sessions, tokens, users,
    };

    /// `ck_auth_codes_deviceid`: `deviceid REGEXP '^[A-Za-z0-9]{24}$'`.
    pub(crate) fn ck_auth_codes_deviceid(
        row: &auth_codes::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(is_cli_device_id(row.deviceid), "deviceid")
    }

    /// `ck_auth_codes_challenge`: `code_challenge REGEXP '^[A-Za-z0-9_-]{43}$'`.
    pub(crate) fn ck_auth_codes_challenge(
        row: &auth_codes::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(
            row.code_challenge.len() == 43
                && row
                    .code_challenge
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "code_challenge",
        )
    }

    /// `ck_auth_codes_port`: `redirect_port IS NULL OR redirect_port > 0`.
    pub(crate) fn ck_auth_codes_port(row: &auth_codes::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            row.redirect_port.is_none_or(|port| port > 0),
            "redirect_port",
        )
    }

    /// `ck_auth_codes_expiry`: `expiresdt > createddt`.
    pub(crate) fn ck_auth_codes_expiry(row: &auth_codes::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.expiresdt > row.createddt, "expiresdt")
    }

    /// `ck_auth_codes_token`: `(used = 0 AND token_id IS NULL) OR (used = 1 AND token_id IS
    /// NOT NULL)`.
    pub(crate) fn ck_auth_codes_token(row: &auth_codes::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            (row.used == 0 && row.token_id.is_none()) || (row.used == 1 && row.token_id.is_some()),
            "token_id",
        )
    }

    /// `ck_audit_log_deviceid`: `deviceid = 'GUI' OR deviceid REGEXP '^[A-Za-z0-9]{24}$'`.
    pub(crate) fn ck_audit_log_deviceid(row: &audit_log::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            row.deviceid == "GUI" || is_cli_device_id(row.deviceid),
            "deviceid",
        )
    }

    /// `ck_audit_log_changes`: `changes IS NULL OR JSON_VALID(changes)` (D31).
    pub(crate) fn ck_audit_log_changes(row: &audit_log::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            row.changes
                .is_none_or(crate::repositories::audit_changes::is_valid_json),
            "changes",
        )
    }

    /// `ck_projects_name`: `name REGEXP '^[a-z][a-z0-9_]{0,49}$'`.
    pub(crate) fn ck_projects_name(row: &projects::CheckRow<'_>) -> Result<(), &'static str> {
        let mut bytes = row.name.bytes();
        holds(
            bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && row.name.len() <= 50
                && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "name",
        )
    }

    /// `ck_schema_version_single`: `id = 1`.
    pub(crate) fn ck_schema_version_single(
        row: &schema_version::CheckRow,
    ) -> Result<(), &'static str> {
        holds(row.id == 1, "id")
    }

    /// `ck_sessions_seen`: `lastseendt >= createddt`.
    pub(crate) fn ck_sessions_seen(row: &sessions::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.lastseendt >= row.createddt, "lastseendt")
    }

    /// `ck_tokens_deviceid`: `deviceid REGEXP '^[A-Za-z0-9]{24}$'`.
    pub(crate) fn ck_tokens_deviceid(row: &tokens::CheckRow<'_>) -> Result<(), &'static str> {
        holds(is_cli_device_id(row.deviceid), "deviceid")
    }

    /// `ck_tokens_expiry`: `expiresdt > issueddt`.
    pub(crate) fn ck_tokens_expiry(row: &tokens::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.expiresdt > row.issueddt, "expiresdt")
    }

    /// `ck_tokens_refreshed`: `refresheddt >= issueddt`.
    pub(crate) fn ck_tokens_refreshed(row: &tokens::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.refresheddt >= row.issueddt, "refresheddt")
    }

    /// `ck_users_idp_subject`: `idp_subject <> '' AND idp_subject NOT REGEXP
    /// '(?-i)[^ -~]|^ | $'`: characters 0x20–0x7E, no space at either end.
    pub(crate) fn ck_users_idp_subject(row: &users::CheckRow<'_>) -> Result<(), &'static str> {
        let text = row.idp_subject;
        holds(
            !text.is_empty()
                && text.bytes().all(|b| (b' '..=b'~').contains(&b))
                && !text.starts_with(' ')
                && !text.ends_with(' '),
            "idp_subject",
        )
    }
}

/// Row checks of a project database `planner_<project>`.
#[allow(
    dead_code,
    reason = "called by the generated `validate`, used by the repositories (tasks #34–#39)"
)]
pub(crate) mod project_checks {
    use super::{holds, is_cli_device_id, is_tag_token};
    use crate::repositories::base::project::{
        audit_checkpoint, audit_log, blockings, board_columns, project_settings, schema_version,
        sprints, tags, work_items,
    };

    /// `ck_audit_checkpoint_single`: `id = 1`.
    pub(crate) fn ck_audit_checkpoint_single(
        row: &audit_checkpoint::CheckRow,
    ) -> Result<(), &'static str> {
        holds(row.id == 1, "id")
    }

    /// `ck_audit_checkpoint_entries`: `entries <= upto_id` (D34).
    pub(crate) fn ck_audit_checkpoint_entries(
        row: &audit_checkpoint::CheckRow,
    ) -> Result<(), &'static str> {
        holds(row.entries <= row.upto_id, "entries")
    }

    /// `ck_audit_checkpoint_actions`: `create_entries + modify_entries + delete_entries = entries` (D37).
    pub(crate) fn ck_audit_checkpoint_actions(
        row: &audit_checkpoint::CheckRow,
    ) -> Result<(), &'static str> {
        let actions = u64::from(row.create_entries)
            + u64::from(row.modify_entries)
            + u64::from(row.delete_entries);
        holds(actions == u64::from(row.entries), "entries")
    }

    /// `ck_audit_log_deviceid`: `deviceid = 'GUI' OR deviceid REGEXP '^[A-Za-z0-9]{24}$'`.
    pub(crate) fn ck_audit_log_deviceid(row: &audit_log::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            row.deviceid == "GUI" || is_cli_device_id(row.deviceid),
            "deviceid",
        )
    }

    /// `ck_audit_log_changes`: `changes IS NULL OR JSON_VALID(changes)` (D31).
    pub(crate) fn ck_audit_log_changes(row: &audit_log::CheckRow<'_>) -> Result<(), &'static str> {
        holds(
            row.changes
                .is_none_or(crate::repositories::audit_changes::is_valid_json),
            "changes",
        )
    }

    /// `ck_blockings_blocker_is_issue`: `blocker_kind = 'issue'`.
    pub(crate) fn ck_blockings_blocker_is_issue(
        row: &blockings::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(row.blocker_kind == "issue", "blocker_kind")
    }

    /// `ck_blockings_not_self`: `blocker_id <> blocked_id`.
    pub(crate) fn ck_blockings_not_self(row: &blockings::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.blocker_id != row.blocked_id, "blocked_id")
    }

    /// `ck_board_columns_position`: `(kind = 'tag') = (position IS NOT NULL)`.
    pub(crate) fn ck_board_columns_position(
        row: &board_columns::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds((row.kind == "tag") == row.position.is_some(), "position")
    }

    /// `ck_board_columns_tag`: `(kind = 'tag') = (tag_id IS NOT NULL)`.
    pub(crate) fn ck_board_columns_tag(
        row: &board_columns::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds((row.kind == "tag") == row.tag_id.is_some(), "tag_id")
    }

    /// `ck_board_columns_wip`: `wip_limit IS NULL OR (kind = 'tag' AND wip_limit >= 1)` (D33).
    pub(crate) fn ck_board_columns_wip(
        row: &board_columns::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(
            row.wip_limit
                .is_none_or(|limit| row.kind == "tag" && limit >= 1),
            "wip_limit",
        )
    }

    /// `ck_project_settings_single`: `id = 1`.
    pub(crate) fn ck_project_settings_single(
        row: &project_settings::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(row.id == 1, "id")
    }

    /// `ck_schema_version_single`: `id = 1`.
    pub(crate) fn ck_schema_version_single(
        row: &schema_version::CheckRow,
    ) -> Result<(), &'static str> {
        holds(row.id == 1, "id")
    }

    /// `ck_sprints_dates`: `enddt >= startdt`.
    pub(crate) fn ck_sprints_dates(row: &sprints::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.enddt >= row.startdt, "enddt")
    }

    /// `ck_tags_name`: `name REGEXP '^[a-z0-9_-]{1,50}$'`.
    pub(crate) fn ck_tags_name(row: &tags::CheckRow<'_>) -> Result<(), &'static str> {
        holds(is_tag_token(row.name), "name")
    }

    /// `ck_tags_value`: `value = '' OR value REGEXP '^[a-z0-9_-]{1,50}$'`.
    pub(crate) fn ck_tags_value(row: &tags::CheckRow<'_>) -> Result<(), &'static str> {
        holds(row.value.is_empty() || is_tag_token(row.value), "value")
    }

    /// `ck_work_items_hierarchy` (BR-WI-014, BR-WI-016): no parent, or feature under epic, user
    /// story under feature, task under user story, defect, refactoring or spike.
    pub(crate) fn ck_work_items_hierarchy(
        row: &work_items::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        let allowed = match row.parent_kind {
            None => true,
            Some(parent) => matches!(
                (row.kind, parent),
                ("feature", "epic")
                    | ("userstory", "feature")
                    | ("task", "userstory" | "defect" | "refactoring" | "spike")
            ),
        };
        holds(allowed, "parent_kind")
    }

    /// `ck_work_items_parent_pair`: `(parent_id IS NULL) = (parent_kind IS NULL)`.
    pub(crate) fn ck_work_items_parent_pair(
        row: &work_items::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(
            row.parent_id.is_none() == row.parent_kind.is_none(),
            "parent_kind",
        )
    }

    /// `ck_work_items_release_kind`: `release_id IS NULL OR kind <> 'issue'`.
    pub(crate) fn ck_work_items_release_kind(
        row: &work_items::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(
            row.release_id.is_none() || row.kind != "issue",
            "release_id",
        )
    }

    /// `ck_work_items_sprint_kind`: `sprint_id IS NULL OR kind NOT IN ('epic','feature')`.
    pub(crate) fn ck_work_items_sprint_kind(
        row: &work_items::CheckRow<'_>,
    ) -> Result<(), &'static str> {
        holds(
            row.sprint_id.is_none() || !matches!(row.kind, "epic" | "feature"),
            "sprint_id",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::base::central::{schema_version, users};
    use crate::repositories::base::project::{blockings, board_columns, tags, work_items};

    /// FR-PLT-037, LA19: the guard of the storage and the rule of the business layer admit the same
    /// years, whole.
    #[test]
    fn the_storage_holds_the_dates_that_the_business_layer_accepts() {
        use planner_domain::time::UtcDate;
        for year in 0..=9999 {
            for day in ["01-01", "12-31"] {
                let date = UtcDate::parse(&format!("{year:04}-{day}")).expect("a date");
                assert_eq!(in_date_range(year), date.is_accepted(), "{year}-{day}");
            }
        }
        assert!(!in_date_range(UtcDate::MAX.get().year() + 1));
    }

    /// `result` as text: "ok" or the error, for comparisons.
    fn outcome(result: Result<(), DataError>) -> String {
        result.map_or_else(|e| format!("{e:?}"), |()| "ok".to_owned())
    }

    /// The text of the `InvalidInput` of `table.column` and `rule`.
    fn refused(table: &'static str, column: &'static str, rule: &'static str) -> String {
        format!(
            "{:?}",
            DataError::InvalidInput {
                table,
                column,
                rule
            }
        )
    }

    fn user<'a>() -> users::NewRef<'a> {
        users::NewRef {
            idp_subject: "sub-1",
            name: None,
            email: None,
            displayname: None,
            photo_key: None,
            is_admin: 0,
            is_deactivated: 0,
        }
    }

    fn task<'a>() -> work_items::NewRef<'a> {
        work_items::NewRef {
            kind: "task",
            title: "Write the tests",
            description: "d",
            parent_id: None,
            parent_kind: None,
            planstart: None,
            planend: None,
            starteddt: None,
            closeddt: None,
            sprint_id: None,
            release_id: None,
            assignee_id: None,
        }
    }

    /// 2026-12-07 09:00:00 with `nanos` nanoseconds.
    fn at_nanos(nanos: u32) -> PrimitiveDateTime {
        let date = Date::from_ordinal_date(2026, 341).expect("date");
        PrimitiveDateTime::new(
            date,
            sqlx::types::time::Time::from_hms_nano(9, 0, 0, nanos).expect("time"),
        )
    }

    #[test]
    fn d30_datetime_columns_carry_their_precision_and_refuse_a_finer_fraction() {
        let ty = |t: &'static TableRules, c| t.column(c).map(|r| r.ty);
        assert_eq!(
            ty(&project::WORK_ITEMS, "starteddt"),
            Some(ColumnType::DateTime(3))
        );
        assert_eq!(
            ty(&project::WORK_ITEMS, "closeddt"),
            Some(ColumnType::DateTime(3))
        );
        assert_eq!(
            ty(&project::AUDIT_LOG, "createddt"),
            Some(ColumnType::DateTime(3))
        );
        assert_eq!(
            ty(&central::AUDIT_LOG, "createddt"),
            Some(ColumnType::DateTime(3))
        );
        assert_eq!(
            ty(&project::COMMENTS, "createddt"),
            Some(ColumnType::DateTime(0))
        );
        let checked = |t, c, nanos| outcome(check(t, c, Value::DateTime(at_nanos(nanos))));
        assert_eq!(
            checked(&project::WORK_ITEMS, "starteddt", 250_000_000),
            "ok"
        );
        assert_eq!(
            checked(&project::WORK_ITEMS, "starteddt", 250_000_100),
            refused("work_items", "starteddt", RULE_FRACTION),
            "below the millisecond for DATETIME(3)"
        );
        assert_eq!(checked(&project::COMMENTS, "createddt", 0), "ok");
        assert_eq!(
            checked(&project::COMMENTS, "createddt", 1_000_000),
            refused("comments", "createddt", RULE_FRACTION),
            "any fraction for DATETIME"
        );
    }

    #[test]
    fn d31_changes_that_are_not_json_are_refused_before_the_check() {
        use crate::repositories::base::project::audit_log;
        let row = |changes| audit_log::NewRef {
            createddt: at_nanos(0),
            user_id: 1,
            deviceid: "GUI",
            action: "modify",
            entity: "workitem",
            entityid: 1,
            changes,
        };
        assert_eq!(outcome(row(None).validate()), "ok");
        assert_eq!(outcome(row(Some(r#"[{"field":"desc"}]"#)).validate()), "ok");
        assert_eq!(
            outcome(row(Some("[{")).validate()),
            refused("audit_log", "changes", "ck_audit_log_changes")
        );
    }

    #[test]
    fn every_table_of_both_dumps_has_rules() {
        let names: Vec<_> = CENTRAL_TABLES.iter().map(|t| t.table).collect();
        assert_eq!(
            names,
            [
                "audit_log",
                "auth_codes",
                "project_roles",
                "projects",
                "refresh_credentials",
                "schema_migrations",
                "schema_version",
                "sessions",
                "tokens",
                "users",
            ]
        );
        assert_eq!(PROJECT_TABLES.len(), 15);
    }

    #[test]
    fn column_rules_follow_the_dumps() {
        let rule = |t: &'static TableRules, c| t.column(c).map(|r| (r.ty, r.nullable, r.generated));
        assert_eq!(
            rule(&central::USERS, "idp_subject"),
            Some((ColumnType::Varchar(255), false, false))
        );
        assert_eq!(
            rule(&central::USERS, "photo_key"),
            Some((ColumnType::Binary(16), true, false))
        );
        assert_eq!(
            rule(&central::SCHEMA_MIGRATIONS, "last_error"),
            Some((ColumnType::Text, true, false))
        );
        assert_eq!(
            rule(&project::WORK_ITEMS, "description"),
            Some((ColumnType::MediumText, false, false))
        );
        assert_eq!(
            rule(&project::SPRINTS, "active_marker"),
            Some((ColumnType::TinyIntUnsigned, true, true))
        );
        assert_eq!(
            project::AUDIT_LOG.column("entity").map(|r| r.ty),
            Some(ColumnType::Enum(&[
                "workitem", "comment", "tag", "board", "sprint", "release", "project"
            ]))
        );
    }

    #[test]
    fn simple_checks_are_column_rules_and_the_others_row_checks() {
        let check = |t: &'static TableRules, c| t.column(c).and_then(|r| r.check);
        assert_eq!(
            check(&central::USERS, "is_admin"),
            Some(ColumnCheck {
                constraint: "ck_users_is_admin",
                kind: CheckKind::Boolean
            })
        );
        assert_eq!(
            check(&central::USERS, "displayname").map(|c| c.kind),
            Some(CheckKind::NullOrNotEmpty)
        );
        assert_eq!(
            check(&project::WORK_ITEMS, "title").map(|c| c.kind),
            Some(CheckKind::NotEmpty)
        );
        assert_eq!(central::USERS.row_checks, ["ck_users_idp_subject"]);
        assert_eq!(
            central::TOKENS.row_checks,
            [
                "ck_tokens_deviceid",
                "ck_tokens_expiry",
                "ck_tokens_refreshed"
            ]
        );
        assert_eq!(
            project::WORK_ITEMS.row_checks,
            [
                "ck_work_items_hierarchy",
                "ck_work_items_parent_pair",
                "ck_work_items_release_kind",
                "ck_work_items_sprint_kind",
            ]
        );
    }

    #[test]
    fn a_valid_row_passes() {
        assert_eq!(outcome(user().validate()), "ok");
        assert_eq!(outcome(task().validate()), "ok");
    }

    #[test]
    fn column_rules_refuse_with_table_column_and_rule() {
        let long = "x".repeat(65);
        let cases = [
            (
                users::NewRef {
                    name: Some(&long),
                    ..user()
                },
                refused("users", "name", RULE_MAX_LENGTH),
            ),
            (
                users::NewRef {
                    is_admin: 2,
                    ..user()
                },
                refused("users", "is_admin", "ck_users_is_admin"),
            ),
            (
                users::NewRef {
                    displayname: Some(""),
                    ..user()
                },
                refused("users", "displayname", "ck_users_displayname"),
            ),
            (
                users::NewRef {
                    photo_key: Some(&[0; 17]),
                    ..user()
                },
                refused("users", "photo_key", RULE_MAX_LENGTH),
            ),
        ];
        for (row, expected) in cases {
            assert_eq!(outcome(row.validate()), expected, "{row:?}");
        }
        // 64 multibyte characters fit VARCHAR(64), which counts characters.
        let accents = "é".repeat(64);
        assert_eq!(
            outcome(
                users::NewRef {
                    name: Some(&accents),
                    ..user()
                }
                .validate()
            ),
            "ok"
        );
    }

    #[test]
    fn the_key_is_checked_on_update() {
        let row = users::RowRef {
            id: 16_777_216,
            idp_subject: "sub-1",
            name: None,
            email: None,
            displayname: None,
            photo_key: None,
            is_admin: 0,
            is_deactivated: 0,
        };
        assert_eq!(outcome(row.validate()), refused("users", "id", RULE_RANGE));
        assert_eq!(
            outcome(
                users::RowRef {
                    id: 16_777_215,
                    ..row
                }
                .validate()
            ),
            "ok"
        );
    }

    #[test]
    fn enum_members_are_checked() {
        let row = work_items::NewRef {
            kind: "story",
            ..task()
        };
        assert_eq!(
            outcome(row.validate()),
            refused("work_items", "kind", RULE_ENUM)
        );
    }

    #[test]
    fn row_checks_refuse_on_their_column() {
        let cases = [
            (
                work_items::NewRef {
                    parent_id: Some(1),
                    ..task()
                },
                refused("work_items", "parent_kind", "ck_work_items_parent_pair"),
            ),
            (
                work_items::NewRef {
                    parent_id: Some(1),
                    parent_kind: Some("epic"),
                    ..task()
                },
                refused("work_items", "parent_kind", "ck_work_items_hierarchy"),
            ),
            (
                work_items::NewRef {
                    kind: "epic",
                    sprint_id: Some(1),
                    ..task()
                },
                refused("work_items", "sprint_id", "ck_work_items_sprint_kind"),
            ),
            (
                work_items::NewRef {
                    kind: "issue",
                    release_id: Some(1),
                    ..task()
                },
                refused("work_items", "release_id", "ck_work_items_release_kind"),
            ),
        ];
        for (row, expected) in cases {
            assert_eq!(outcome(row.validate()), expected, "{row:?}");
        }
        let link = blockings::RowRef {
            blocker_id: 3,
            blocker_kind: "task",
            blocked_id: 4,
        };
        assert_eq!(
            outcome(link.validate()),
            refused("blockings", "blocker_kind", "ck_blockings_blocker_is_issue")
        );
        let column = board_columns::NewRef {
            board_id: 1,
            kind: "open",
            tag_id: None,
            position: Some(1),
            wip_limit: None,
        };
        assert_eq!(
            outcome(column.validate()),
            refused("board_columns", "position", "ck_board_columns_position")
        );
        let version = schema_version::RowRef {
            id: 2,
            version: 1,
            step: 0,
            applieddt: Date::from_ordinal_date(2026, 1).unwrap().midnight(),
        };
        assert_eq!(
            outcome(version.validate()),
            refused("schema_version", "id", "ck_schema_version_single")
        );
        assert_eq!(
            outcome(
                schema_version::RowRef {
                    applieddt: PrimitiveDateTime::MIN,
                    ..version
                }
                .validate()
            ),
            refused("schema_version", "applieddt", RULE_DATE_RANGE)
        );
    }

    #[test]
    fn patterns_match_the_whole_value() {
        let user_with = |idp_subject| users::NewRef {
            idp_subject,
            ..user()
        };
        for bad in ["", " sub", "sub ", "sub\n", "s\u{e9}"] {
            assert_eq!(
                outcome(user_with(bad).validate()),
                refused("users", "idp_subject", "ck_users_idp_subject"),
                "{bad:?}"
            );
        }
        let tag = |name, value| tags::NewRef {
            name,
            value,
            color: None,
            description: None,
        };
        assert_eq!(outcome(tag("front-end_2", "").validate()), "ok");
        assert_eq!(
            outcome(tag("Front", "").validate()),
            refused("tags", "name", "ck_tags_name")
        );
        assert_eq!(
            outcome(tag("front", "v1\n").validate()),
            refused("tags", "value", "ck_tags_value")
        );
    }

    #[test]
    fn limit_zero_is_refused() {
        assert_eq!(
            outcome(check_limit(&project::WORK_ITEMS, 0)),
            refused("work_items", LIMIT_COLUMN, RULE_LIMIT)
        );
        assert_eq!(outcome(check_limit(&project::WORK_ITEMS, 1)), "ok");
    }

    #[test]
    fn check_by_name_refuses_unknown_and_generated_columns() {
        assert_eq!(
            outcome(check(&project::SPRINTS, "nope", Value::Null)),
            refused("sprints", "nope", RULE_UNKNOWN_COLUMN)
        );
        assert_eq!(
            outcome(check(
                &project::SPRINTS,
                "active_marker",
                Value::Unsigned(1)
            )),
            refused("sprints", "active_marker", RULE_GENERATED)
        );
        assert_eq!(
            outcome(check_row(
                &project::SPRINTS,
                &[("name", Value::Text("S1")), ("goal", Value::Text(""))]
            )),
            refused("sprints", "goal", "ck_sprints_goal")
        );
    }
}
