//! `ProjectAuditLogRepository`: `planner_<project>`.`audit_log` (R C). No update or delete
//! exists (FR-AUD-006, LA5).

use std::fmt::Write as _;

use planner_data::capabilities::{ICreateRepository, IReadRepository, IRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::{
    ActionCounts, ActivityFilter, ActivityKey, ActivityPage, AuditPage, IProjectAuditLogRepository,
    ProjectAuditLogFilter, WorkItemEnds,
};
use planner_domain::entities::{AuditEntry, NewAuditEntry};
use planner_domain::enums::{AuditAction, ProjectAuditEntity};
use planner_domain::ids::{AuditEntryId, CommentId, UserId, WorkItemId};
use planner_domain::values::{DeviceId, ProjectName};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::audit_changes;
use crate::repositories::audit_counts;
use crate::repositories::base::project::audit_log as base;
use crate::repositories::base::{in_snapshot, project_database, total};
use crate::validation;

const TABLE: &str = "audit_log";

/// Rows per `INSERT` of `create_many`: 7 parameters per row stay far below the 65,535
/// placeholders of one prepared statement. An operation's entries fit one statement.
const CHUNK: usize = 1_000;

/// The columns of an `audit_log` row, those of `base::Row`.
const COLUMNS: &str =
    "`id`, `createddt`, `user_id`, `deviceid`, `action`, `entity`, `entityid`, `changes`";

/// The entries of one Work Item in the activity union: one `?`, its id. `part` 0 puts an entry
/// before a comment of the same `second`; the milliseconds are taken off by arithmetic, so that
/// no `sql_mode` rounds them (D30).
fn activity_entries(db: &str) -> String {
    format!(
        "SELECT CAST(0 AS UNSIGNED) AS `part`, a.`id` AS `id`, \
         a.`createddt` - INTERVAL MICROSECOND(a.`createddt`) MICROSECOND AS `second` \
         FROM {db}.`audit_log` AS a WHERE a.`entity` = 'workitem' AND a.`entityid` = ?"
    )
}

/// The comments of one Work Item in the activity union, as [`activity_entries`].
fn activity_comments(db: &str) -> String {
    format!(
        "SELECT CAST(1 AS UNSIGNED) AS `part`, c.`id` AS `id`, c.`createddt` AS `second` \
         FROM {db}.`comments` AS c WHERE c.`work_item_id` = ?"
    )
}

/// The condition of the free text `search` of the log, for the index that serves it (D36):
/// `ix_audit_log_entity` with every entity named, or `ix_audit_log_user`. The values are numbers,
/// written in the text; a list of users can be longer than the 65,535 parameters of a statement.
fn found_by(search: &AuditSearch) -> String {
    match search {
        AuditSearch::Object(id) => format!(
            "a.`entity` IN ('{}') AND a.`entityid` = {}",
            ProjectAuditEntity::LITERALS.join("', '"),
            id
        ),
        AuditSearch::Users(users) if !users.is_empty() => {
            let mut condition = String::from("a.`user_id` IN (");
            for (i, user) in users.iter().enumerate() {
                if i > 0 {
                    condition.push(',');
                }
                // Writing to a `String` cannot fail.
                let _ = write!(condition, "{}", user.get());
            }
            condition.push(')');
            condition
        }
        AuditSearch::Users(_) | AuditSearch::Nothing => "FALSE".to_owned(),
    }
}

/// The condition of the dates of `query`, both included, `None` without any (D36). `createddt` holds
/// milliseconds, so a day ends at its last one.
fn dated(query: &AuditQuery) -> Option<String> {
    let from = query
        .from
        .map(|date| format!("a.`createddt` >= '{} 00:00:00'", date.format()));
    let to = query
        .to
        .map(|date| format!("a.`createddt` <= '{} 23:59:59.999'", date.format()));
    match (from, to) {
        (Some(from), Some(to)) => Some(format!("{from} AND {to}")),
        (from, to) => from.or(to),
    }
}

/// The index that holds every column of the conditions of a `query` with dates (D36); `None` without
/// dates, and for the entries of one object, which are few.
fn dated_index(query: &AuditQuery) -> Option<&'static str> {
    query.from.or(query.to)?;
    match query.search {
        None => Some("ix_audit_log_date"),
        Some(AuditSearch::Users(_)) => Some("ix_audit_log_user"),
        Some(AuditSearch::Object(_) | AuditSearch::Nothing) => None,
    }
}

/// The number of entries of each action, among those that `condition` selects.
async fn counts_by_action(
    tx: &mut Tx<'_>,
    db: &str,
    condition: &str,
) -> Result<ActionCounts, DataError> {
    let rows: Vec<(String, u64)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT a.`action`, CAST(COUNT(*) AS UNSIGNED) FROM {db}.`audit_log` AS a \
         WHERE {condition} GROUP BY a.`action`"
    )))
    .persistent(false)
    .fetch_all(&mut **tx)
    .await
    .map_err(crate::error_map::map_error)?;
    let mut counts = ActionCounts::default();
    for (literal, entries) in rows {
        let action = AuditAction::from_literal(&literal)
            .ok_or_else(|| mapping::unknown_literal(TABLE, "action", &literal))?;
        audit_counts::add(&mut counts, action, entries)?;
    }
    Ok(counts)
}

/// The number of entries of each action of the whole log, and how many of them were read: the
/// stored counts, and the entries after them, which the primary key gives, on one snapshot. An
/// entry is never deleted, so the sums are exact (D34, D37).
async fn counts_of_all(tx: &mut Tx<'_>, db: &str) -> Result<(ActionCounts, u32), DataError> {
    let (upto, create, modify, delete): (u32, u32, u32, u32) = sqlx::query_as(AssertSqlSafe(
        format!(
            "SELECT `upto_id`, `create_entries`, `modify_entries`, `delete_entries` FROM {db}.`audit_checkpoint` \
             WHERE `id` = 1"
        ),
    ))
    .fetch_one(&mut **tx)
    .await
    .map_err(crate::error_map::map_error)?;
    let after = counts_by_action(tx, db, &format!("a.`id` > {upto}")).await?;
    let mut counts = ActionCounts {
        create,
        modify,
        delete,
    };
    for (action, entries) in [
        (AuditAction::Create, after.create),
        (AuditAction::Modify, after.modify),
        (AuditAction::Delete, after.delete),
    ] {
        audit_counts::add(&mut counts, action, entries.into())?;
    }
    Ok((counts, audit_counts::under(after, None)?))
}

/// The MariaDB `IProjectAuditLogRepository` (LA2).
#[derive(Debug, Clone)]
pub struct ProjectAuditLogRepository {
    pool: RuntimePool,
}

impl ProjectAuditLogRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The entry stored in `row` (LA8, DM4); `changes` NULL is `None` (TOQ-051).
fn entity(row: &base::Row) -> Result<AuditEntry<ProjectAuditEntity>, DataError> {
    let entity = ProjectAuditEntity::from_literal(&row.entity)
        .ok_or_else(|| mapping::unknown_literal(TABLE, "entity", &row.entity))?;
    let changes = row
        .changes
        .as_deref()
        .map(|text| audit_changes::from_json(TABLE, entity, text))
        .transpose()?;
    Ok(AuditEntry::restore(
        AuditEntryId::new(row.id),
        mapping::datetime_ms(TABLE, row.createddt)?,
        UserId::new(row.user_id).map_err(mapping::corrupt)?,
        DeviceId::new(&row.deviceid).map_err(mapping::corrupt)?,
        AuditAction::from_literal(&row.action)
            .ok_or_else(|| mapping::unknown_literal(TABLE, "action", &row.action))?,
        entity,
        row.entityid,
        changes,
    ))
}

const fn key(id: AuditEntryId) -> base::Key {
    base::Key { id: id.get() }
}

/// The row of `new`, to insert, its `changes` given as their JSON text.
fn new_row<'a>(
    new: &'a NewAuditEntry<ProjectAuditEntity>,
    changes: Option<&'a str>,
) -> base::NewRef<'a> {
    base::NewRef {
        createddt: new.createddt().get(),
        user_id: new.user().get(),
        deviceid: new.deviceid().as_str(),
        action: new.action().as_str(),
        entity: new.entity().as_str(),
        entityid: new.entityid(),
        changes,
    }
}

/// The JSON text of the `changes` of `new` (D31).
fn changes_json(new: &NewAuditEntry<ProjectAuditEntity>) -> Option<String> {
    new.changes().map(audit_changes::to_json)
}

impl IRepository for ProjectAuditLogRepository {
    type Scope = ProjectName;
    type Id = AuditEntryId;
    type Entity = AuditEntry<ProjectAuditEntity>;
    type Filter = ProjectAuditLogFilter;
}

impl IReadRepository<MariaDb> for ProjectAuditLogRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &AuditEntryId,
    ) -> Result<Option<AuditEntry<ProjectAuditEntity>>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &AuditEntryId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &ProjectAuditLogFilter,
        page: &PageRequest,
    ) -> Result<Page<AuditEntry<ProjectAuditEntity>>, DataError> {
        Ok(self
            .page(tx, scope, &AuditQuery::default(), page)
            .await?
            .page)
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &ProjectAuditLogFilter,
    ) -> Result<Vec<AuditEntry<ProjectAuditEntity>>, DataError> {
        base::list_all(tx, &self.pool, scope, &base::Filter)
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &AuditEntryId,
        mode: LockMode,
    ) -> Result<Option<AuditEntry<ProjectAuditEntity>>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        _filter: &ProjectAuditLogFilter,
        mode: LockMode,
    ) -> Result<Vec<AuditEntry<ProjectAuditEntity>>, DataError> {
        base::list_locked(tx, scope, &base::Filter, mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for ProjectAuditLogRepository {
    type New = NewAuditEntry<ProjectAuditEntity>;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewAuditEntry<ProjectAuditEntity>,
    ) -> Result<AuditEntryId, DataError> {
        let changes = changes_json(new);
        let id = base::create(tx, &self.pool, scope, &new_row(new, changes.as_deref())).await?;
        Ok(AuditEntryId::new(id))
    }
}

impl IProjectAuditLogRepository<MariaDb> for ProjectAuditLogRepository {
    async fn create_many(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        entries: &[NewAuditEntry<ProjectAuditEntity>],
    ) -> Result<(), DataError> {
        let changes: Vec<Option<String>> = entries.iter().map(changes_json).collect();
        let rows: Vec<base::NewRef<'_>> = entries
            .iter()
            .zip(&changes)
            .map(|(new, changes)| new_row(new, changes.as_deref()))
            .collect();
        // Every row is validated before the first statement (R7), so a refusal inserts nothing.
        rows.iter().try_for_each(base::NewRef::validate)?;
        let db = project_database(project);
        // One multi-row `INSERT` (L5); project SQL is built at runtime (DA3), so the `VALUES`
        // list has one group per entry, inserted (and numbered) in slice order.
        for chunk in rows.chunks(CHUNK) {
            let values = vec!["(?, ?, ?, ?, ?, ?, ?)"; chunk.len()].join(", ");
            let mut query = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO {db}.`audit_log` \
                 (`createddt`, `user_id`, `deviceid`, `action`, `entity`, `entityid`, `changes`) \
                 VALUES {values}"
            )));
            for row in chunk {
                query = query
                    .bind(row.createddt)
                    .bind(row.user_id)
                    .bind(row.deviceid)
                    .bind(row.action)
                    .bind(row.entity)
                    .bind(row.entityid)
                    .bind(row.changes);
            }
            run!(query, execute, tx.as_deref_mut(), self.pool, insert "audit_log")?;
        }
        Ok(())
    }

    async fn page(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> Result<AuditPage<ProjectAuditEntity>, DataError> {
        validation::check_limit(&validation::project::AUDIT_LOG, page.limit)?;
        let db = project_database(project);
        let order = match page.order {
            Order::Asc => "ASC",
            Order::Desc => "DESC",
        };
        let found: Vec<String> = [query.search.as_ref().map(found_by), dated(query)]
            .into_iter()
            .flatten()
            .collect();
        let of_action = query
            .action
            .map(|action| format!("a.`action` = '{}'", action.as_str()));
        let conditions: Vec<&str> = found
            .iter()
            .chain(of_action.as_ref())
            .map(String::as_str)
            .collect();
        let condition = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {} ", conditions.join(" AND "))
        };
        let statement = match dated_index(query) {
            None => format!(
                "SELECT {COLUMNS} FROM {db}.`audit_log` AS a {condition}\
                 ORDER BY `id` {order} LIMIT ? OFFSET ?"
            ),
            // The ids come from the index alone, and only then the rows. Without the index named,
            // the optimiser reads the primary key from one end of the log to the dates asked for.
            Some(index) => format!(
                "SELECT {COLUMNS} FROM (SELECT a.`id` AS `k` \
                 FROM {db}.`audit_log` AS a FORCE INDEX (`{index}`) {condition}\
                 ORDER BY a.`id` {order} LIMIT ? OFFSET ?) AS p \
                 JOIN {db}.`audit_log` ON `id` = p.`k` ORDER BY `id` {order}"
            ),
        };
        in_snapshot!(tx, self.pool, |tx| {
            // A text with a list of users or dates is prepared each time: it is almost never the
            // same.
            let rows: Vec<base::Row> = sqlx::query_as(AssertSqlSafe(statement))
                .persistent(found.is_empty())
                .bind(page.limit)
                .bind(page.offset)
                .fetch_all(&mut **tx)
                .await
                .map_err(crate::error_map::map_error)?;
            let (counts, counted) = if found.is_empty() {
                counts_of_all(tx, &db).await?
            } else {
                (counts_by_action(tx, &db, &found.join(" AND ")).await?, 0)
            };
            Ok(AuditPage {
                page: Page {
                    items: rows.iter().map(entity).collect::<Result<_, _>>()?,
                    total: audit_counts::under(counts, query.action)?,
                },
                counts,
                counted,
            })
        })
    }

    async fn last_id(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Option<AuditEntryId>, DataError> {
        let db = project_database(project);
        let last: Option<u32> = run!(
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT MAX(`id`) FROM {db}.`audit_log`"
            ))),
            fetch_one,
            tx,
            self.pool
        )?;
        Ok(last.map(AuditEntryId::new))
    }

    async fn store_count(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        upto: AuditEntryId,
    ) -> Result<bool, DataError> {
        let db = project_database(project);
        let from: u32 = run!(
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT `upto_id` FROM {db}.`audit_checkpoint` WHERE `id` = 1"
            ))),
            fetch_one,
            tx.as_deref_mut(),
            self.pool
        )?;
        if upto.get() <= from {
            return Ok(false);
        }
        // Counted before the `UPDATE`, which would lock the entries it read.
        let (create, modify, delete): (u64, u64, u64) = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT CAST(COUNT(IF(`action` = 'create', 1, NULL)) AS UNSIGNED), \
                 CAST(COUNT(IF(`action` = 'modify', 1, NULL)) AS UNSIGNED), \
                 CAST(COUNT(IF(`action` = 'delete', 1, NULL)) AS UNSIGNED) \
                 FROM {db}.`audit_log` WHERE `id` > ? AND `id` <= ?"
            )))
            .bind(from)
            .bind(upto.get()),
            fetch_one,
            tx.as_deref_mut(),
            self.pool
        )?;
        // Only from the point the count started at, so that two calls at once do not add twice.
        let done = run!(
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {db}.`audit_checkpoint` SET `upto_id` = ?, `entries` = `entries` + ?, \
                 `create_entries` = `create_entries` + ?, `modify_entries` = `modify_entries` + ?, `delete_entries` = `delete_entries` + ? \
                 WHERE `id` = 1 AND `upto_id` = ?"
            )))
            .bind(upto.get())
            .bind(create + modify + delete)
            .bind(create)
            .bind(modify)
            .bind(delete)
            .bind(from),
            execute,
            tx,
            self.pool
        )?;
        Ok(done.rows_affected() > 0)
    }

    async fn list_work_item_activity(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
        filter: ActivityFilter,
        page: &PageRequest,
    ) -> Result<ActivityPage, DataError> {
        validation::check_limit(&validation::project::AUDIT_LOG, page.limit)?;
        let db = project_database(project);
        let (parts, marks) = match filter {
            ActivityFilter::All => (
                format!(
                    "{} UNION ALL {}",
                    activity_entries(&db),
                    activity_comments(&db)
                ),
                2,
            ),
            ActivityFilter::Entries => (activity_entries(&db), 1),
            ActivityFilter::Comments => (activity_comments(&db), 1),
        };
        let order = match page.order {
            Order::Asc => "ASC",
            Order::Desc => "DESC",
        };
        in_snapshot!(tx, self.pool, |tx| {
            // `ix_audit_log_entity` (entity, entityid) and `ix_comments_work_item`
            // (work_item_id): the rows of one Work Item, then a sort of keys and dates only.
            let mut query = sqlx::query_as::<_, (u64, u32)>(AssertSqlSafe(format!(
                "SELECT x.`part`, x.`id` FROM ({parts}) AS x ORDER BY x.`second` {order}, \
                 x.`part` {order}, x.`id` {order} LIMIT ? OFFSET ?"
            )));
            for _ in 0..marks {
                query = query.bind(wiid.get());
            }
            let rows = query
                .bind(page.limit)
                .bind(page.offset)
                .fetch_all(&mut **tx)
                .await
                .map_err(crate::error_map::map_error)?;
            // Both counts are read from the indexes alone.
            let (entries, comments) = sqlx::query_as::<_, (u64, u64)>(AssertSqlSafe(format!(
                "SELECT (SELECT CAST(COUNT(*) AS UNSIGNED) FROM {db}.`audit_log` \
                 WHERE `entity` = 'workitem' AND `entityid` = ?), \
                 (SELECT CAST(COUNT(*) AS UNSIGNED) FROM {db}.`comments` \
                 WHERE `work_item_id` = ?)"
            )))
            .bind(wiid.get())
            .bind(wiid.get())
            .fetch_one(&mut **tx)
            .await
            .map_err(crate::error_map::map_error)?;
            Ok(ActivityPage {
                items: rows
                    .into_iter()
                    .map(|(part, id)| match part {
                        0 => ActivityKey::Entry(AuditEntryId::new(id)),
                        _ => ActivityKey::Comment(CommentId::new(id)),
                    })
                    .collect(),
                comments: total(comments)?,
                entries: total(entries)?,
            })
        })
    }

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[AuditEntryId],
    ) -> Result<Vec<AuditEntry<ProjectAuditEntity>>, DataError> {
        let select = format!(
            "SELECT {COLUMNS} FROM {}.`audit_log`",
            project_database(project)
        );
        let ids = ids.iter().map(|id| id.get()).collect();
        let rows: Vec<base::Row> = mapping::rows_by_ids(tx, &self.pool, &select, ids).await?;
        rows.iter().map(entity).collect()
    }

    async fn work_item_ends(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> Result<WorkItemEnds, DataError> {
        // `ix_audit_log_entity` (entity, entityid): the entries of one Work Item. Forced, since
        // for the newest one the optimiser prefers `ix_audit_log_date` read backwards,
        // which walks the log of the whole project down to the Work Item's last change. An entry never
        // changes and the `create` entry is the first, so two statements need no snapshot.
        let db = project_database(project);
        let mut ends = [None, None];
        for (end, rest) in ends.iter_mut().zip([
            "AND `action` = 'create' ORDER BY `id` ASC",
            "ORDER BY `createddt` DESC, `id` DESC",
        ]) {
            let query = sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
                "SELECT {COLUMNS} FROM {db}.`audit_log` FORCE INDEX (`ix_audit_log_entity`) \
                 WHERE `entity` = 'workitem' AND `entityid` = ? {rest} LIMIT 1"
            )))
            .bind(wiid.get());
            let row = run!(query, fetch_optional, tx.as_deref_mut(), self.pool)?;
            *end = row.map(|row| entity(&row)).transpose()?;
        }
        let [created, newest] = ends;
        Ok(WorkItemEnds { created, newest })
    }
}
