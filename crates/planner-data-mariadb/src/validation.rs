//! Input validation against the MariaDB schema (layered-architecture.md Data validation, LA19,
//! LA22, R7).
//!
//! One static [`TableRules`] per table of database-schema.md mirrors each column's nullability,
//! type, length (in the unit the column counts), numeric range, `ENUM` members and row-local
//! `CHECK`, and names the rules between columns of the same row. The repositories call
//! [`check`] / [`check_row`], the same-row functions and [`check_limit`] before any statement; a
//! failure is `DataError::InvalidInput { table, column, rule }` and no statement is issued.
//! Uniqueness, foreign keys and multi-row rules are left to the database.
//!
//! The tables are public so that the schema integration test can compare them with
//! `information_schema`.

use planner_data::error::DataError;
use planner_domain::time::{UtcDate, UtcDateTime};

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
    /// `DATETIME` (whole seconds, D6): 1000-01-01 00:00:00 – 9999-12-31 23:59:59.
    DateTime,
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
            Self::DateTime => "datetime",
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
            | Self::DateTime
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
            | Self::DateTime
            | Self::Enum(_) => None,
        }
    }
}

/// A row-local text format of a `CHECK` (D13: every `REGEXP` is case-sensitive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// `ck_users_idp_subject`: `<> ''` and `NOT REGEXP '(?-i)[^ -~]|^ | $'` (characters
    /// 0x20–0x7E, no space at either end).
    IdpSubject,
    /// `ck_projects_name`: `^[a-z][a-z0-9_]{0,49}$`.
    ProjectName,
    /// `ck_tokens_deviceid`: `^[A-Za-z0-9]{24}$`.
    CliDeviceId,
    /// `ck_audit_log_deviceid`: `= 'GUI'` or `^[A-Za-z0-9]{24}$`.
    AuditDeviceId,
    /// `ck_tags_name`: `^[a-z0-9_-]{1,50}$`.
    TagName,
    /// `ck_tags_value`: `= ''` or `^[a-z0-9_-]{1,50}$`.
    TagValue,
}

impl Pattern {
    /// Whether `text` matches the format. The anchors match the whole text: a trailing newline,
    /// which PCRE's `$` would tolerate, is refused.
    #[must_use]
    pub fn matches(self, text: &str) -> bool {
        match self {
            Self::IdpSubject => {
                !text.is_empty()
                    && text.bytes().all(|b| (b' '..=b'~').contains(&b))
                    && !text.starts_with(' ')
                    && !text.ends_with(' ')
            }
            Self::ProjectName => {
                let mut bytes = text.bytes();
                bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                    && text.len() <= 50
                    && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            }
            Self::CliDeviceId => is_cli_device_id(text),
            Self::AuditDeviceId => text == "GUI" || is_cli_device_id(text),
            Self::TagName => is_tag_token(text),
            Self::TagValue => text.is_empty() || is_tag_token(text),
        }
    }
}

/// `^[A-Za-z0-9]{24}$`.
fn is_cli_device_id(text: &str) -> bool {
    text.len() == 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `^[a-z0-9_-]{1,50}$`.
fn is_tag_token(text: &str) -> bool {
    (1..=50).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// The condition of a row-local `CHECK` on one column (D14: NULL passes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckKind {
    /// `col <> ''`.
    NotEmpty,
    /// `col IS NULL OR col <> ''`.
    NullOrNotEmpty,
    /// `col IN (0,1)` (D12).
    Boolean,
    /// `col = 1`.
    EqualsOne,
    /// `col = '<literal>'`.
    Equals(&'static str),
    /// A text format.
    Pattern(Pattern),
}

/// A named row-local `CHECK` on one column.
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
    /// The row-local `CHECK` on this column alone, if any.
    pub check: Option<ColumnCheck>,
}

/// The storage rules of one table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableRules {
    /// Table name.
    pub table: &'static str,
    /// Every column, in declaration order.
    pub columns: &'static [ColumnRule],
    /// The `CHECK`s between columns of the same row, each enforced by a function of this module.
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
    Date(UtcDate),
    /// A `DATETIME` value.
    DateTime(UtcDateTime),
}

/// Checks `value` against column `column` of `table`.
///
/// # Errors
///
/// `DataError::InvalidInput` naming the table, the column and the broken rule: a constraint
/// name for a `CHECK`, otherwise one of the `RULE_*` constants.
pub fn check(
    table: &'static TableRules,
    column: &'static str,
    value: Value<'_>,
) -> Result<(), DataError> {
    let refuse = |rule: &'static str| invalid(table, column, rule);
    let Some(rule) = table.column(column) else {
        return Err(refuse(RULE_UNKNOWN_COLUMN));
    };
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
            if !in_date_range(date.get().year()) {
                return Err(refuse(RULE_DATE_RANGE));
            }
        }
        (ColumnType::DateTime, Value::DateTime(datetime)) => {
            if !in_date_range(datetime.get().year()) {
                return Err(refuse(RULE_DATE_RANGE));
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

/// `ck_sprints_dates`: `enddt >= startdt`.
///
/// # Errors
///
/// `InvalidInput` on `sprints.enddt` when `end` is before `start`.
pub fn sprints_dates(start: UtcDate, end: UtcDate) -> Result<(), DataError> {
    ensure(end >= start, &SPRINTS, "enddt", "ck_sprints_dates")
}

/// `ck_tokens_expiry`: `expiresdt > issueddt`.
///
/// # Errors
///
/// `InvalidInput` on `tokens.expiresdt` when `expires` is not after `issued`.
pub fn tokens_expiry(issued: UtcDateTime, expires: UtcDateTime) -> Result<(), DataError> {
    ensure(expires > issued, &TOKENS, "expiresdt", "ck_tokens_expiry")
}

/// `ck_sessions_seen`: `lastseendt >= createddt`.
///
/// # Errors
///
/// `InvalidInput` on `sessions.lastseendt` when `lastseen` is before `created`.
pub fn sessions_seen(created: UtcDateTime, lastseen: UtcDateTime) -> Result<(), DataError> {
    ensure(
        lastseen >= created,
        &SESSIONS,
        "lastseendt",
        "ck_sessions_seen",
    )
}

/// `ck_work_items_parent_pair`: `parent_kind` is set exactly when `parent_id` is set.
///
/// # Errors
///
/// `InvalidInput` on `work_items.parent_kind` when only one of the two is set.
pub fn work_items_parent_pair(
    parent_id: Option<u32>,
    parent_kind: Option<&str>,
) -> Result<(), DataError> {
    ensure(
        parent_id.is_none() == parent_kind.is_none(),
        &WORK_ITEMS,
        "parent_kind",
        "ck_work_items_parent_pair",
    )
}

/// `ck_work_items_hierarchy` (BR-WI-014, BR-WI-016): no parent, or feature under epic, user
/// story under feature, task under user story, defect, refactoring or spike.
///
/// # Errors
///
/// `InvalidInput` on `work_items.parent_kind` for any other pair.
pub fn work_items_hierarchy(kind: &str, parent_kind: Option<&str>) -> Result<(), DataError> {
    let allowed = match parent_kind {
        None => true,
        Some(parent) => matches!(
            (kind, parent),
            ("feature", "epic")
                | ("userstory", "feature")
                | ("task", "userstory" | "defect" | "refactoring" | "spike")
        ),
    };
    ensure(
        allowed,
        &WORK_ITEMS,
        "parent_kind",
        "ck_work_items_hierarchy",
    )
}

/// `ck_work_items_sprint_kind`: `sprint_id IS NULL OR kind NOT IN ('epic','feature')`.
///
/// # Errors
///
/// `InvalidInput` on `work_items.sprint_id` when an epic or feature is assigned to a Sprint.
pub fn work_items_sprint_kind(kind: &str, sprint_id: Option<u16>) -> Result<(), DataError> {
    ensure(
        sprint_id.is_none() || !matches!(kind, "epic" | "feature"),
        &WORK_ITEMS,
        "sprint_id",
        "ck_work_items_sprint_kind",
    )
}

/// `ck_work_items_release_kind`: `release_id IS NULL OR kind <> 'issue'`.
///
/// # Errors
///
/// `InvalidInput` on `work_items.release_id` when an issue is assigned to a Release.
pub fn work_items_release_kind(kind: &str, release_id: Option<u16>) -> Result<(), DataError> {
    ensure(
        release_id.is_none() || kind != "issue",
        &WORK_ITEMS,
        "release_id",
        "ck_work_items_release_kind",
    )
}

/// `ck_board_columns_tag`: `(kind = 'tag') = (tag_id IS NOT NULL)`.
///
/// # Errors
///
/// `InvalidInput` on `board_columns.tag_id` when `tag_id` is not set exactly for `tag`.
pub fn board_columns_tag(kind: &str, tag_id: Option<u16>) -> Result<(), DataError> {
    ensure(
        (kind == "tag") == tag_id.is_some(),
        &BOARD_COLUMNS,
        "tag_id",
        "ck_board_columns_tag",
    )
}

/// `ck_board_columns_position`: `(kind = 'tag') = (position IS NOT NULL)`.
///
/// # Errors
///
/// `InvalidInput` on `board_columns.position` when `position` is not set exactly for `tag`.
pub fn board_columns_position(kind: &str, position: Option<u8>) -> Result<(), DataError> {
    ensure(
        (kind == "tag") == position.is_some(),
        &BOARD_COLUMNS,
        "position",
        "ck_board_columns_position",
    )
}

/// `ck_blockings_not_self`: `blocker_id <> blocked_id`. (`ck_blockings_blocker_is_issue` is the
/// row-local check of `blocker_kind`, applied by [`check`].)
///
/// # Errors
///
/// `InvalidInput` on `blockings.blocked_id` when `blocker_id` equals `target_id`
/// (the `blocked_id` value).
pub fn blockings_not_self(blocker_id: u32, target_id: u32) -> Result<(), DataError> {
    ensure(
        blocker_id != target_id,
        &BLOCKINGS,
        "blocked_id",
        "ck_blockings_not_self",
    )
}

/// `Ok` when `holds`, otherwise `InvalidInput` on `table.column` naming `rule`.
fn ensure(
    holds: bool,
    table: &'static TableRules,
    column: &'static str,
    rule: &'static str,
) -> Result<(), DataError> {
    if holds {
        Ok(())
    } else {
        Err(invalid(table, column, rule))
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

/// Whether `year` is within the `DATE` / `DATETIME` range.
fn in_date_range(year: i32) -> bool {
    (1000..=9999).contains(&year)
}

/// Whether a non-NULL `value` passes `kind`.
fn passes(kind: CheckKind, value: Value<'_>) -> bool {
    match (kind, value) {
        (CheckKind::NotEmpty | CheckKind::NullOrNotEmpty, Value::Text(text)) => !text.is_empty(),
        (CheckKind::Boolean, Value::Unsigned(n)) => n <= 1,
        (CheckKind::EqualsOne, Value::Unsigned(n)) => n == 1,
        (CheckKind::Equals(literal), Value::Text(text)) => text == literal,
        (CheckKind::Pattern(pattern), Value::Text(text)) => pattern.matches(text),
        // NULL passes every CHECK (D14); any other pairing is a defect of the tables.
        (_, Value::Null) => true,
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Rule tables (database-schema.md)
// ---------------------------------------------------------------------------------------------

/// A plain column: no generated value, no row-local check.
const fn col(name: &'static str, ty: ColumnType, nullable: bool) -> ColumnRule {
    ColumnRule {
        name,
        ty,
        nullable,
        generated: false,
        check: None,
    }
}

/// A column with a row-local check.
const fn col_ck(
    name: &'static str,
    ty: ColumnType,
    nullable: bool,
    constraint: &'static str,
    kind: CheckKind,
) -> ColumnRule {
    ColumnRule {
        name,
        ty,
        nullable,
        generated: false,
        check: Some(ColumnCheck { constraint, kind }),
    }
}

/// A `PERSISTENT` generated column.
const fn generated(name: &'static str, ty: ColumnType) -> ColumnRule {
    ColumnRule {
        name,
        ty,
        nullable: true,
        generated: true,
        check: None,
    }
}

use ColumnType::{
    Binary, Char, Date, DateTime, Enum, IntUnsigned, MediumIntUnsigned, MediumText,
    SmallIntUnsigned, Text, TinyIntUnsigned, Varchar,
};

/// Members of the Work Item kind `ENUM` (`work_items.kind`, `parent_kind`,
/// `blockings.blocker_kind`).
pub const WORK_ITEM_KINDS: &[&str] = &[
    "epic",
    "feature",
    "userstory",
    "task",
    "defect",
    "refactoring",
    "spike",
    "issue",
];

/// Members of `audit_log.action` (both databases).
pub const AUDIT_ACTIONS: &[&str] = &["create", "modify", "delete"];

/// `schema_version` (central and project databases).
pub static SCHEMA_VERSION: TableRules = TableRules {
    table: "schema_version",
    columns: &[
        col_ck(
            "id",
            TinyIntUnsigned,
            false,
            "ck_schema_version_single",
            CheckKind::EqualsOne,
        ),
        col("version", SmallIntUnsigned, false),
        col("step", SmallIntUnsigned, false),
        col("applieddt", DateTime, false),
    ],
    row_checks: &[],
};

/// `schema_migrations` (central and project databases).
pub static SCHEMA_MIGRATIONS: TableRules = TableRules {
    table: "schema_migrations",
    columns: &[
        col("version", SmallIntUnsigned, false),
        col("name", Varchar(100), false),
        col("app_version", Varchar(32), false),
        col("checksum", Char(64), false),
        col("kind", Enum(&["migration", "baseline"]), false),
        col("status", Enum(&["running", "applied", "failed"]), false),
        col("attempts", SmallIntUnsigned, false),
        col("startdt", DateTime, false),
        col("finishdt", DateTime, true),
        col("last_error", Text, true),
    ],
    row_checks: &[],
};

/// `planner`.`users`.
pub static USERS: TableRules = TableRules {
    table: "users",
    columns: &[
        col("id", MediumIntUnsigned, false),
        col_ck(
            "idp_subject",
            Varchar(255),
            false,
            "ck_users_idp_subject",
            CheckKind::Pattern(Pattern::IdpSubject),
        ),
        col("name", Varchar(64), true),
        col("email", Varchar(64), true),
        col_ck(
            "displayname",
            Varchar(200),
            true,
            "ck_users_displayname",
            CheckKind::NullOrNotEmpty,
        ),
        col("photo_key", Binary(16), true),
        col_ck(
            "is_admin",
            TinyIntUnsigned,
            false,
            "ck_users_is_admin",
            CheckKind::Boolean,
        ),
        col_ck(
            "is_deactivated",
            TinyIntUnsigned,
            false,
            "ck_users_is_deactivated",
            CheckKind::Boolean,
        ),
    ],
    row_checks: &[],
};

/// `planner`.`projects`.
pub static PROJECTS: TableRules = TableRules {
    table: "projects",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col_ck(
            "name",
            Varchar(50),
            false,
            "ck_projects_name",
            CheckKind::Pattern(Pattern::ProjectName),
        ),
        col(
            "state",
            Enum(&["provisioning", "active", "deleting"]),
            false,
        ),
    ],
    row_checks: &[],
};

/// `planner`.`project_roles`.
pub static PROJECT_ROLES: TableRules = TableRules {
    table: "project_roles",
    columns: &[
        col("id", MediumIntUnsigned, false),
        col("project_id", SmallIntUnsigned, false),
        col("user_id", MediumIntUnsigned, false),
        col("role", Enum(&["owner", "member", "viewer"]), false),
    ],
    row_checks: &[],
};

/// `planner`.`tokens`.
pub static TOKENS: TableRules = TableRules {
    table: "tokens",
    columns: &[
        col("id", MediumIntUnsigned, false),
        col("user_id", MediumIntUnsigned, false),
        col("secret_hash", Binary(32), false),
        col_ck(
            "deviceid",
            Char(24),
            false,
            "ck_tokens_deviceid",
            CheckKind::Pattern(Pattern::CliDeviceId),
        ),
        col("issueddt", DateTime, false),
        col("expiresdt", DateTime, false),
        col_ck(
            "revoked",
            TinyIntUnsigned,
            false,
            "ck_tokens_revoked",
            CheckKind::Boolean,
        ),
    ],
    row_checks: &["ck_tokens_expiry"],
};

/// `planner`.`token_grants`.
pub static TOKEN_GRANTS: TableRules = TableRules {
    table: "token_grants",
    columns: &[
        col("token_id", MediumIntUnsigned, false),
        col("project_id", SmallIntUnsigned, false),
        col("level", Enum(&["read", "read+write"]), false),
    ],
    row_checks: &[],
};

/// `planner`.`sessions`.
pub static SESSIONS: TableRules = TableRules {
    table: "sessions",
    columns: &[
        col("id_hash", Binary(32), false),
        col("user_id", MediumIntUnsigned, false),
        col("csrf_token", Binary(32), false),
        col("createddt", DateTime, false),
        col("lastseendt", DateTime, false),
    ],
    row_checks: &["ck_sessions_seen"],
};

/// `planner`.`audit_log`.
pub static CENTRAL_AUDIT_LOG: TableRules = TableRules {
    table: "audit_log",
    columns: &[
        col("id", MediumIntUnsigned, false),
        col("createddt", DateTime, false),
        col("user_id", MediumIntUnsigned, false),
        col_ck(
            "deviceid",
            Varchar(24),
            false,
            "ck_audit_log_deviceid",
            CheckKind::Pattern(Pattern::AuditDeviceId),
        ),
        col("action", Enum(AUDIT_ACTIONS), false),
        col("entity", Enum(&["project", "user", "role", "token"]), false),
        col("entityid", MediumIntUnsigned, false),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`project_settings`.
pub static PROJECT_SETTINGS: TableRules = TableRules {
    table: "project_settings",
    columns: &[
        col_ck(
            "id",
            TinyIntUnsigned,
            false,
            "ck_project_settings_single",
            CheckKind::EqualsOne,
        ),
        col_ck(
            "description",
            MediumText,
            true,
            "ck_project_settings_description",
            CheckKind::NullOrNotEmpty,
        ),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`sprints`.
pub static SPRINTS: TableRules = TableRules {
    table: "sprints",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col_ck(
            "name",
            Varchar(200),
            false,
            "ck_sprints_name",
            CheckKind::NotEmpty,
        ),
        col_ck(
            "goal",
            MediumText,
            true,
            "ck_sprints_goal",
            CheckKind::NullOrNotEmpty,
        ),
        col("startdt", Date, false),
        col("enddt", Date, false),
        col("state", Enum(&["planned", "active", "closed"]), false),
        generated("active_marker", TinyIntUnsigned),
    ],
    row_checks: &["ck_sprints_dates"],
};

/// `planner_<project>`.`releases`.
pub static RELEASES: TableRules = TableRules {
    table: "releases",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col_ck(
            "name",
            Varchar(200),
            false,
            "ck_releases_name",
            CheckKind::NotEmpty,
        ),
        col_ck(
            "description",
            MediumText,
            true,
            "ck_releases_description",
            CheckKind::NullOrNotEmpty,
        ),
        col("plandt", Date, true),
        col("releaseddt", Date, true),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`work_items`.
pub static WORK_ITEMS: TableRules = TableRules {
    table: "work_items",
    columns: &[
        col("id", MediumIntUnsigned, false),
        col("kind", Enum(WORK_ITEM_KINDS), false),
        col_ck(
            "title",
            Varchar(200),
            false,
            "ck_work_items_title",
            CheckKind::NotEmpty,
        ),
        col_ck(
            "description",
            MediumText,
            false,
            "ck_work_items_description",
            CheckKind::NotEmpty,
        ),
        col("parent_id", MediumIntUnsigned, true),
        col("parent_kind", Enum(WORK_ITEM_KINDS), true),
        col("planstart", Date, true),
        col("planend", Date, true),
        col("starteddt", DateTime, true),
        col("closeddt", DateTime, true),
        col("sprint_id", SmallIntUnsigned, true),
        col("release_id", SmallIntUnsigned, true),
    ],
    row_checks: &[
        "ck_work_items_parent_pair",
        "ck_work_items_hierarchy",
        "ck_work_items_sprint_kind",
        "ck_work_items_release_kind",
    ],
};

/// `planner_<project>`.`blockings`.
pub static BLOCKINGS: TableRules = TableRules {
    table: "blockings",
    columns: &[
        col("blocker_id", MediumIntUnsigned, false),
        col_ck(
            "blocker_kind",
            Enum(WORK_ITEM_KINDS),
            false,
            "ck_blockings_blocker_is_issue",
            CheckKind::Equals("issue"),
        ),
        col("blocked_id", MediumIntUnsigned, false),
    ],
    row_checks: &["ck_blockings_not_self"],
};

/// `planner_<project>`.`tags`.
pub static TAGS: TableRules = TableRules {
    table: "tags",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col_ck(
            "name",
            Varchar(50),
            false,
            "ck_tags_name",
            CheckKind::Pattern(Pattern::TagName),
        ),
        col_ck(
            "value",
            Varchar(50),
            false,
            "ck_tags_value",
            CheckKind::Pattern(Pattern::TagValue),
        ),
        col("color", MediumIntUnsigned, true),
        col_ck(
            "description",
            MediumText,
            true,
            "ck_tags_description",
            CheckKind::NullOrNotEmpty,
        ),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`work_item_tags`.
pub static WORK_ITEM_TAGS: TableRules = TableRules {
    table: "work_item_tags",
    columns: &[
        col("work_item_id", MediumIntUnsigned, false),
        col("tag_id", SmallIntUnsigned, false),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`comments`.
pub static COMMENTS: TableRules = TableRules {
    table: "comments",
    columns: &[
        col("id", IntUnsigned, false),
        col("work_item_id", MediumIntUnsigned, false),
        col(
            "kind",
            Enum(&[
                "HYPOTHESIS",
                "TEST",
                "FINDING",
                "DECISION",
                "PROGRESS",
                "UPDATE",
                "NOTE",
                "QUESTION",
                "FOLLOW-UP",
                "BLOCKER",
                "HANDOFF",
                "ASSUMPTION",
                "RISK",
                "REVIEW",
                "DEBT",
            ]),
            false,
        ),
        col_ck(
            "text",
            MediumText,
            false,
            "ck_comments_text",
            CheckKind::NotEmpty,
        ),
        col("author_id", MediumIntUnsigned, false),
        col("createddt", DateTime, false),
        col("editeddt", DateTime, true),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`boards`.
pub static BOARDS: TableRules = TableRules {
    table: "boards",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col_ck(
            "name",
            Varchar(200),
            false,
            "ck_boards_name",
            CheckKind::NotEmpty,
        ),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`board_columns`.
pub static BOARD_COLUMNS: TableRules = TableRules {
    table: "board_columns",
    columns: &[
        col("id", SmallIntUnsigned, false),
        col("board_id", SmallIntUnsigned, false),
        col("kind", Enum(&["open", "tag", "closed"]), false),
        col("tag_id", SmallIntUnsigned, true),
        col("position", TinyIntUnsigned, true),
        generated("fixed_kind", TinyIntUnsigned),
    ],
    row_checks: &["ck_board_columns_tag", "ck_board_columns_position"],
};

/// `planner_<project>`.`board_cards`.
pub static BOARD_CARDS: TableRules = TableRules {
    table: "board_cards",
    columns: &[
        col("column_id", SmallIntUnsigned, false),
        col("work_item_id", MediumIntUnsigned, false),
        col("position", IntUnsigned, false),
    ],
    row_checks: &[],
};

/// `planner_<project>`.`audit_log`.
pub static PROJECT_AUDIT_LOG: TableRules = TableRules {
    table: "audit_log",
    columns: &[
        col("id", IntUnsigned, false),
        col("createddt", DateTime, false),
        col("user_id", MediumIntUnsigned, false),
        col_ck(
            "deviceid",
            Varchar(24),
            false,
            "ck_audit_log_deviceid",
            CheckKind::Pattern(Pattern::AuditDeviceId),
        ),
        col("action", Enum(AUDIT_ACTIONS), false),
        col(
            "entity",
            Enum(&[
                "workitem", "comment", "tag", "board", "sprint", "release", "project",
            ]),
            false,
        ),
        col("entityid", IntUnsigned, false),
    ],
    row_checks: &[],
};

/// Every table of the central database `planner`.
pub static CENTRAL_TABLES: &[&TableRules] = &[
    &SCHEMA_VERSION,
    &SCHEMA_MIGRATIONS,
    &USERS,
    &PROJECTS,
    &PROJECT_ROLES,
    &TOKENS,
    &TOKEN_GRANTS,
    &SESSIONS,
    &CENTRAL_AUDIT_LOG,
];

/// Every table of a project database `planner_<project>`.
pub static PROJECT_TABLES: &[&TableRules] = &[
    &SCHEMA_VERSION,
    &SCHEMA_MIGRATIONS,
    &PROJECT_SETTINGS,
    &SPRINTS,
    &RELEASES,
    &WORK_ITEMS,
    &BLOCKINGS,
    &TAGS,
    &WORK_ITEM_TAGS,
    &COMMENTS,
    &BOARDS,
    &BOARD_COLUMNS,
    &BOARD_CARDS,
    &PROJECT_AUDIT_LOG,
];
