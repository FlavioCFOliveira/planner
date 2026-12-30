//! `CentralAuditLogRepository`: `planner`.`audit_log` (R C). The table is append-only
//! (FR-AUD-006, LA5): this repository has no method that changes or removes an entry.

use std::fmt::Write as _;

use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository, IRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::{
    ActionCounts, AuditPage, CentralAuditLogFilter, ICentralAuditLogRepository,
};
use planner_domain::entities::{AuditEntry, NewAuditEntry};
use planner_domain::enums::{AuditAction, PlatformAuditEntity};
use planner_domain::ids::{AuditEntryId, UserId};
use planner_domain::time::UtcDate;
use planner_domain::values::DeviceId;
use sqlx::types::time::{PrimitiveDateTime, Time};

use super::Tx;
use super::mapping::{self, datetime_ms, known, stored};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::pool::RuntimePool;
use crate::repositories::audit_changes;
use crate::repositories::audit_counts;
use crate::repositories::base::central::audit_log::{self as base, Key, NewRef, Row};
use crate::repositories::base::in_snapshot;
use crate::validation::{self, Value, central::AUDIT_LOG};

/// The MariaDB repository of `planner`.`audit_log`.
#[derive(Debug, Clone)]
pub struct CentralAuditLogRepository {
    pool: RuntimePool,
}

impl CentralAuditLogRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`, after checking it against the `MEDIUMINT UNSIGNED` range of the central
/// `id`: `AuditEntryId` also serves the `INT` ids of the project logs (LA19).
fn key(id: AuditEntryId) -> Result<Key, DataError> {
    validation::check(&AUDIT_LOG, "id", Value::Unsigned(id.get().into()))?;
    Ok(Key { id: id.get() })
}

/// The entry stored in `row` (LA8, DM4); `changes` NULL is `None` (TOQ-051).
fn entity(row: &Row) -> Result<AuditEntry<PlatformAuditEntity>, DataError> {
    let t = AUDIT_LOG.table;
    let entity = known(t, "entity", PlatformAuditEntity::from_literal(&row.entity))?;
    let changes = row
        .changes
        .as_deref()
        .map(|text| audit_changes::from_json(t, entity, text))
        .transpose()?;
    Ok(AuditEntry::restore(
        AuditEntryId::new(row.id),
        datetime_ms(t, "createddt", row.createddt)?,
        stored(t, "user_id", UserId::new(row.user_id))?,
        stored(t, "deviceid", DeviceId::new(&row.deviceid))?,
        known(t, "action", AuditAction::from_literal(&row.action))?,
        entity,
        row.entityid,
        changes,
    ))
}

/// The row of `new`, to insert, its `changes` given as their JSON text.
fn new_ref<'a>(
    new: &'a NewAuditEntry<PlatformAuditEntity>,
    changes: Option<&'a str>,
) -> NewRef<'a> {
    NewRef {
        createddt: new.createddt().get(),
        user_id: new.user().get(),
        deviceid: new.deviceid().as_str(),
        action: new.action().as_str(),
        entity: new.entity().as_str(),
        entityid: new.entityid(),
        changes,
    }
}

/// The JSON text of the `changes` of `new`.
fn changes_json(new: &NewAuditEntry<PlatformAuditEntity>) -> Option<String> {
    new.changes().map(audit_changes::to_json)
}

/// Appends `value` to `json` as a JSON string.
fn push_json_string(json: &mut String, value: &str) {
    json.push('"');
    for c in value.chars() {
        match c {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            // Writing to a `String` cannot fail.
            c if c < ' ' => {
                let _ = write!(json, "\\u{:04x}", u32::from(c));
            }
            c => json.push(c),
        }
    }
    json.push('"');
}

/// Appends `value` to `json` as the JSON string `"YYYY-MM-DD HH:MM:SS.mmm"`, the literal form of
/// a `DATETIME(3)` (the values hold milliseconds, D30, and years 1000–9999, checked before).
fn push_json_datetime(json: &mut String, value: PrimitiveDateTime) {
    // Writing to a `String` cannot fail.
    let _ = write!(
        json,
        "\"{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}\"",
        value.year(),
        u8::from(value.month()),
        value.day(),
        value.hour(),
        value.minute(),
        value.second(),
        value.millisecond()
    );
}

/// The JSON array of `rows` read by the `JSON_TABLE` of `create_many`.
fn rows_json(rows: &[NewRef<'_>]) -> String {
    let mut json = String::with_capacity(rows.len() * 128 + 2);
    json.push('[');
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push_str("{\"createddt\":");
        push_json_datetime(&mut json, row.createddt);
        // Writing to a `String` cannot fail.
        let _ = write!(json, ",\"user_id\":{},\"deviceid\":", row.user_id);
        push_json_string(&mut json, row.deviceid);
        json.push_str(",\"action\":");
        push_json_string(&mut json, row.action);
        json.push_str(",\"entity\":");
        push_json_string(&mut json, row.entity);
        let _ = write!(json, ",\"entityid\":{}", row.entityid);
        // An absent `changes` is left out, which `JSON_TABLE` reads as NULL (NULL ON EMPTY);
        // present, the array travels as a JSON string and is stored as written.
        if let Some(changes) = row.changes {
            json.push_str(",\"changes\":");
            push_json_string(&mut json, changes);
        }
        json.push('}');
    }
    json.push(']');
    json
}

/// The first and the last instant of the dates of `query`, both included: an end that it leaves open is
/// the first or the last date that a column stores.
fn interval_of(query: &AuditQuery) -> (PrimitiveDateTime, PrimitiveDateTime) {
    let from = query.from.unwrap_or(UtcDate::MIN).get();
    let to = query.to.unwrap_or(UtcDate::MAX).get();
    (
        PrimitiveDateTime::new(from, Time::MIDNIGHT),
        PrimitiveDateTime::new(to, Time::MAX.truncate_to_millisecond()),
    )
}

/// The rows of an interval of the log: `$condition`, whose values are `$bind`, in `$order`.
macro_rules! interval {
    ($tx:expr, $page:expr, $condition:tt, $order:tt $(, $bind:expr)*) => {
        sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`createddt`, t.`user_id` AS `user_id: u32`, t.`deviceid`, \
             t.`action`, t.`entity`, t.`entityid` AS `entityid: u32`, t.`changes` \
             FROM `planner`.`audit_log` AS t "
                + $condition
                + $order,
            $($bind,)*
            $page.limit,
            $page.offset
        )
        .fetch_all(&mut **$tx)
        .await
        .map_err(map_error)?
    };
}

/// [`interval`] in the order that the page asks for.
macro_rules! ordered {
    ($tx:expr, $page:expr, $condition:tt $(, $bind:expr)*) => {
        match $page.order {
            Order::Asc => {
                interval!($tx, $page, $condition, " ORDER BY t.`id` ASC LIMIT ? OFFSET ?" $(, $bind)*)
            }
            Order::Desc => {
                interval!($tx, $page, $condition, " ORDER BY t.`id` DESC LIMIT ? OFFSET ?" $(, $bind)*)
            }
        }
    };
}

/// The number of entries of each action under `$condition`, whose values are `$bind`.
macro_rules! counted {
    ($tx:expr, $condition:tt $(, $bind:expr)*) => {
        sqlx::query!(
            "SELECT t.`action`, CAST(COUNT(*) AS UNSIGNED) AS `entries!: u64` \
             FROM `planner`.`audit_log` AS t "
                + $condition
                + " GROUP BY t.`action`",
            $($bind),*
        )
        .fetch_all(&mut **$tx)
        .await
        .map_err(map_error)?
        .into_iter()
        .map(|row| (row.action, row.entries))
        .collect::<Vec<_>>()
    };
}

/// The statements of `page` (R1): the interval, then the counts by action, which give its total.
/// Each kind of condition has its own text, which names the columns of the index that serves it:
/// the primary key without one, `ix_audit_log_action`, `ix_audit_log_entity` with every entity
/// named, `ix_audit_log_user` and `ix_audit_log_date` (D36).
async fn queried(
    tx: &mut Tx<'_>,
    query: &AuditQuery,
    page: &PageRequest,
) -> Result<AuditPage<PlatformAuditEntity>, DataError> {
    let action = query.action.map(AuditAction::as_str);
    let (from, to) = interval_of(query);
    let (rows, counts) = match (&query.search, action) {
        (Some(AuditSearch::Nothing), _) => (Vec::new(), Vec::new()),
        (Some(AuditSearch::Users(users)), _) if users.is_empty() => (Vec::new(), Vec::new()),
        (Some(AuditSearch::Object(id)), action) => (
            ordered!(
                tx,
                page,
                "WHERE t.`entity` IN ('project', 'user', 'role', 'token') AND t.`entityid` = ? \
                 AND t.`createddt` BETWEEN ? AND ? AND (? IS NULL OR t.`action` = ?)",
                id,
                from,
                to,
                action,
                action
            ),
            counted!(
                tx,
                "WHERE t.`entity` IN ('project', 'user', 'role', 'token') AND t.`entityid` = ? \
                 AND t.`createddt` BETWEEN ? AND ?",
                id,
                from,
                to
            ),
        ),
        (Some(AuditSearch::Users(users)), action) => {
            let list = mapping::ids_json(users.iter().map(|id| id.get()));
            (
                ordered!(
                    tx,
                    page,
                    "WHERE t.`user_id` IN \
                     (SELECT l.`id` FROM JSON_TABLE(?, '$[*]' COLUMNS (`id` INT UNSIGNED PATH '$')) AS l) \
                     AND t.`createddt` BETWEEN ? AND ? AND (? IS NULL OR t.`action` = ?)",
                    list,
                    from,
                    to,
                    action,
                    action
                ),
                counted!(
                    tx,
                    "WHERE t.`user_id` IN \
                     (SELECT l.`id` FROM JSON_TABLE(?, '$[*]' COLUMNS (`id` INT UNSIGNED PATH '$')) AS l) \
                     AND t.`createddt` BETWEEN ? AND ?",
                    list,
                    from,
                    to
                ),
            )
        }
        (None, action) if query.from.or(query.to).is_some() => (
            ordered!(
                tx,
                page,
                "WHERE t.`createddt` BETWEEN ? AND ? AND (? IS NULL OR t.`action` = ?)",
                from,
                to,
                action,
                action
            ),
            counted!(tx, "WHERE t.`createddt` BETWEEN ? AND ?", from, to),
        ),
        (None, Some(action)) => (
            ordered!(tx, page, "WHERE t.`action` = ?", action),
            counted!(tx, ""),
        ),
        (None, None) => (ordered!(tx, page, ""), counted!(tx, "")),
    };
    let mut by_action = ActionCounts::default();
    for (literal, entries) in counts {
        let action = known(
            AUDIT_LOG.table,
            "action",
            AuditAction::from_literal(&literal),
        )?;
        audit_counts::add(&mut by_action, action, entries)?;
    }
    Ok(AuditPage {
        page: Page {
            items: rows.iter().map(entity).collect::<Result<_, _>>()?,
            total: audit_counts::under(by_action, query.action)?,
        },
        counts: by_action,
        counted: 0,
    })
}

impl IRepository for CentralAuditLogRepository {
    type Scope = CentralScope;
    type Id = AuditEntryId;
    type Entity = AuditEntry<PlatformAuditEntity>;
    type Filter = CentralAuditLogFilter;
}

impl IReadRepository<MariaDb> for CentralAuditLogRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &AuditEntryId,
    ) -> Result<Option<AuditEntry<PlatformAuditEntity>>, DataError> {
        base::get(tx, &self.pool, key(*id)?)
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &AuditEntryId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)?).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        _filter: &CentralAuditLogFilter,
        page: &PageRequest,
    ) -> Result<Page<AuditEntry<PlatformAuditEntity>>, DataError> {
        let rows = base::list(tx, &self.pool, &base::Filter, page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        _filter: &CentralAuditLogFilter,
    ) -> Result<Vec<AuditEntry<PlatformAuditEntity>>, DataError> {
        base::list_all(tx, &self.pool, &base::Filter)
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &AuditEntryId,
        mode: LockMode,
    ) -> Result<Option<AuditEntry<PlatformAuditEntity>>, DataError> {
        base::get_locked(tx, key(*id)?, mode)
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        _filter: &CentralAuditLogFilter,
        mode: LockMode,
    ) -> Result<Vec<AuditEntry<PlatformAuditEntity>>, DataError> {
        base::list_locked(tx, &base::Filter, mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for CentralAuditLogRepository {
    type New = NewAuditEntry<PlatformAuditEntity>;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewAuditEntry<PlatformAuditEntity>,
    ) -> Result<AuditEntryId, DataError> {
        let changes = changes_json(new);
        base::create(tx, &self.pool, &new_ref(new, changes.as_deref()))
            .await
            .map(AuditEntryId::new)
    }
}

impl ICentralAuditLogRepository<MariaDb> for CentralAuditLogRepository {
    async fn create_many(
        &self,
        tx: Option<&mut Tx<'_>>,
        entries: &[NewAuditEntry<PlatformAuditEntity>],
    ) -> Result<(), DataError> {
        if entries.is_empty() {
            return Ok(());
        }
        let changes: Vec<Option<String>> = entries.iter().map(changes_json).collect();
        let rows: Vec<NewRef<'_>> = entries
            .iter()
            .zip(&changes)
            .map(|(new, changes)| new_ref(new, changes.as_deref()))
            .collect();
        // Every row is validated before the statement (R7), so a refusal inserts nothing.
        rows.iter().try_for_each(NewRef::validate)?;
        // One multi-row `INSERT` (L5): `query!` needs a fixed SQL text (DA3), so the rows travel
        // as one JSON array parameter read by `JSON_TABLE`, in array order (`n`), which is the
        // order of the ids they receive. The target columns still enforce their types, `ENUM`s
        // and CHECKs.
        let json = rows_json(&rows);
        let query = sqlx::query!(
            "INSERT INTO `planner`.`audit_log` \
             (`createddt`, `user_id`, `deviceid`, `action`, `entity`, `entityid`, `changes`) \
             SELECT j.`createddt`, j.`user_id`, j.`deviceid`, j.`action`, j.`entity`, \
                    j.`entityid`, j.`changes` \
             FROM JSON_TABLE(?, '$[*]' COLUMNS ( \
               `n` FOR ORDINALITY, \
               `createddt` DATETIME(3) PATH '$.createddt' ERROR ON EMPTY ERROR ON ERROR, \
               `user_id` MEDIUMINT UNSIGNED PATH '$.user_id' ERROR ON EMPTY ERROR ON ERROR, \
               `deviceid` VARCHAR(255) PATH '$.deviceid' ERROR ON EMPTY ERROR ON ERROR, \
               `action` VARCHAR(255) PATH '$.action' ERROR ON EMPTY ERROR ON ERROR, \
               `entity` VARCHAR(255) PATH '$.entity' ERROR ON EMPTY ERROR ON ERROR, \
               `entityid` MEDIUMINT UNSIGNED PATH '$.entityid' ERROR ON EMPTY ERROR ON ERROR, \
               `changes` MEDIUMTEXT PATH '$.changes' NULL ON EMPTY ERROR ON ERROR \
             )) AS j \
             ORDER BY j.`n`",
            json
        );
        run!(query, tx, self.pool, execute, insert "audit_log")?;
        Ok(())
    }

    async fn page(
        &self,
        tx: Option<&mut Tx<'_>>,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> Result<AuditPage<PlatformAuditEntity>, DataError> {
        validation::check_limit(&AUDIT_LOG, page.limit)?;
        in_snapshot!(tx, self.pool, |tx| queried(tx, query, page).await)
    }
}

#[cfg(test)]
mod tests {
    use super::{push_json_datetime, push_json_string};
    use sqlx::types::time::{Date, PrimitiveDateTime, Time};

    #[test]
    fn json_strings_are_escaped() {
        let mut json = String::new();
        push_json_string(&mut json, "a\"b\\c\u{1}d");
        assert_eq!(json, r#""a\"b\\c\u0001d""#);
    }

    #[test]
    fn json_datetimes_use_the_datetime_literal_form() {
        let mut json = String::new();
        // Day 63 of 2026 is 4 March.
        let date = Date::from_ordinal_date(2026, 63);
        let time = Time::from_hms_milli(5, 6, 7, 89);
        assert!(date.is_ok() && time.is_ok());
        if let (Ok(date), Ok(time)) = (date, time) {
            push_json_datetime(&mut json, PrimitiveDateTime::new(date, time));
        }
        assert_eq!(json, "\"2026-03-04 05:06:07.089\"");
    }
}
