//! Mapping of driver errors to `DataError` (layered-architecture.md Errors, LA13).
//!
//! 1062 → `UniqueViolation`, 1451/1452 → `ForeignKeyViolation`, 4025 → `CheckViolation`,
//! 1213/1020/1205 → `Retryable`, pool acquire timeout → `PoolExhausted` (DA7), every other error,
//! including 1264 (out-of-range value), → `Other` (database-schema.md S26). The constraint name
//! is parsed from the server message and returned as the `&'static str` of database-schema.md.

use planner_data::error::DataError;
use sqlx::mysql::MySqlDatabaseError;

/// `ER_DUP_ENTRY`: duplicate key.
const ER_DUP_ENTRY: u16 = 1062;
/// `ER_ROW_IS_REFERENCED_2`: a parent row is still referenced.
const ER_ROW_IS_REFERENCED_2: u16 = 1451;
/// `ER_NO_REFERENCED_ROW_2`: the referenced parent row does not exist.
const ER_NO_REFERENCED_ROW_2: u16 = 1452;
/// `ER_CONSTRAINT_FAILED`: a `CHECK` constraint failed.
const ER_CONSTRAINT_FAILED: u16 = 4025;
/// `ER_LOCK_DEADLOCK`.
const ER_LOCK_DEADLOCK: u16 = 1213;
/// `ER_CHECKREAD`: record changed since last read (snapshot isolation conflict).
const ER_CHECKREAD: u16 = 1020;
/// `ER_LOCK_WAIT_TIMEOUT`.
const ER_LOCK_WAIT_TIMEOUT: u16 = 1205;

/// The name MariaDB gives every primary key, reported by 1062 on a primary-key duplicate.
/// database-schema.md names no primary key, so this is the constraint of such a violation.
pub(crate) const PRIMARY_KEY: &str = "PRIMARY";

/// Every `UNIQUE` key name of database-schema.md, plus [`PRIMARY_KEY`].
pub(crate) const UNIQUE_CONSTRAINTS: &[&str] = &[
    PRIMARY_KEY,
    "uq_users_idp_subject",
    "uq_projects_name",
    "uq_project_roles",
    "uq_tokens_secret_hash",
    "uq_sprints_name",
    "uq_sprints_one_active",
    "uq_releases_name",
    "uq_work_items_id_kind",
    "uq_tags_name_value",
    "uq_boards_name",
    "uq_board_columns_tag",
    "uq_board_columns_fixed",
];

/// Every `FOREIGN KEY` constraint name of database-schema.md.
pub(crate) const FOREIGN_KEY_CONSTRAINTS: &[&str] = &[
    "fk_project_roles_project",
    "fk_project_roles_user",
    "fk_tokens_user",
    "fk_token_grants_token",
    "fk_token_grants_project",
    "fk_sessions_user",
    "fk_work_items_parent",
    "fk_work_items_sprint",
    "fk_work_items_release",
    "fk_blockings_blocker",
    "fk_blockings_blocked",
    "fk_work_item_tags_wi",
    "fk_work_item_tags_tag",
    "fk_comments_work_item",
    "fk_board_columns_board",
    "fk_board_columns_tag",
    "fk_board_cards_column",
    "fk_board_cards_work_item",
];

/// Every `CHECK` constraint name of database-schema.md.
pub(crate) const CHECK_CONSTRAINTS: &[&str] = &[
    "ck_schema_version_single",
    "ck_users_idp_subject",
    "ck_users_displayname",
    "ck_users_is_admin",
    "ck_users_is_deactivated",
    "ck_projects_name",
    "ck_tokens_deviceid",
    "ck_tokens_expiry",
    "ck_tokens_revoked",
    "ck_sessions_seen",
    "ck_audit_log_deviceid",
    "ck_project_settings_single",
    "ck_project_settings_description",
    "ck_sprints_name",
    "ck_sprints_goal",
    "ck_sprints_dates",
    "ck_releases_name",
    "ck_releases_description",
    "ck_work_items_title",
    "ck_work_items_description",
    "ck_work_items_parent_pair",
    "ck_work_items_hierarchy",
    "ck_work_items_sprint_kind",
    "ck_work_items_release_kind",
    "ck_blockings_blocker_is_issue",
    "ck_blockings_not_self",
    "ck_tags_name",
    "ck_tags_value",
    "ck_tags_description",
    "ck_comments_text",
    "ck_boards_name",
    "ck_board_columns_tag",
    "ck_board_columns_position",
];

/// Maps a driver error to `DataError`.
///
/// A constraint violation whose name cannot be parsed from the message, or is not a constraint
/// of database-schema.md, becomes `Other` with the driver error kept as source: it cannot be
/// attributed to a requirement.
pub(crate) fn map_error(error: sqlx::Error) -> DataError {
    match &error {
        sqlx::Error::PoolTimedOut => DataError::PoolExhausted,
        sqlx::Error::Database(db) => match db.try_downcast_ref::<MySqlDatabaseError>() {
            Some(mysql) => {
                map_number(mysql.number(), mysql.message()).unwrap_or_else(|| other(error))
            }
            None => other(error),
        },
        _ => other(error),
    }
}

/// The `DataError` of a server error number and message; `None` for `Other`.
fn map_number(number: u16, message: &str) -> Option<DataError> {
    match number {
        ER_DUP_ENTRY => duplicate_key_name(message)
            .and_then(|name| known(UNIQUE_CONSTRAINTS, name))
            .map(|constraint| DataError::UniqueViolation { constraint }),
        ER_ROW_IS_REFERENCED_2 | ER_NO_REFERENCED_ROW_2 => backquoted_constraint_name(message)
            .and_then(|name| known(FOREIGN_KEY_CONSTRAINTS, name))
            .map(|constraint| DataError::ForeignKeyViolation { constraint }),
        ER_CONSTRAINT_FAILED => backquoted_constraint_name(message)
            .and_then(|name| known(CHECK_CONSTRAINTS, name))
            .map(|constraint| DataError::CheckViolation { constraint }),
        ER_LOCK_DEADLOCK | ER_CHECKREAD | ER_LOCK_WAIT_TIMEOUT => Some(DataError::Retryable),
        _ => None,
    }
}

/// `Other` keeping the driver error as source.
fn other(error: sqlx::Error) -> DataError {
    DataError::Other(Box::new(error))
}

/// The `&'static str` of `name` in `names`.
fn known(names: &'static [&'static str], name: &str) -> Option<&'static str> {
    names.iter().copied().find(|candidate| *candidate == name)
}

/// The key name of a 1062 message: `Duplicate entry '<value>' for key '<key>'`. The last
/// ` for key '` is used, since the value may contain that text; a `<table>.` prefix, which
/// MySQL adds and MariaDB does not, is dropped (key names contain no dot).
fn duplicate_key_name(message: &str) -> Option<&str> {
    let (_, rest) = message.rsplit_once(" for key '")?;
    let key = rest.strip_suffix('\'')?;
    Some(key.rsplit_once('.').map_or(key, |(_, name)| name))
}

/// The constraint name of a 1451/1452 message, whose parenthesis holds the child table followed
/// by ``CONSTRAINT `<name>` FOREIGN KEY …``, or of a 4025 message,
/// ``CONSTRAINT `<name>` failed for `<db>`.`<table>` ``: the text between the backquotes that
/// follow `CONSTRAINT`.
fn backquoted_constraint_name(message: &str) -> Option<&str> {
    let (_, rest) = message.split_once("CONSTRAINT `")?;
    let (name, _) = rest.split_once('`')?;
    Some(name)
}
