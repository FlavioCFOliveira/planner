//! `ProjectAuditLogRepository`: `planner_<project>`.`audit_log` (R C). No update or delete
//! exists (FR-AUD-006, LA5).

use planner_data::capabilities::{ICreateRepository, IReadRepository, IRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IProjectAuditLogRepository, ProjectAuditLogFilter};
use planner_domain::entities::{AuditEntry, NewAuditEntry};
use planner_domain::enums::{AuditAction, ProjectAuditEntity};
use planner_domain::ids::{AuditEntryId, UserId};
use planner_domain::values::{DeviceId, ProjectName};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::audit_changes;
use crate::repositories::base::project::audit_log as base;
use crate::repositories::base::project_database;

const TABLE: &str = "audit_log";

/// Rows per `INSERT` of `create_many`: 7 parameters per row stay far below the 65,535
/// placeholders of one prepared statement. An operation's entries fit one statement.
const CHUNK: usize = 1_000;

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
    let entity = ProjectAuditEntity::from_db_str(&row.entity)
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
        AuditAction::from_db_str(&row.action)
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
        action: new.action().as_db_str(),
        entity: new.entity().as_db_str(),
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
        let rows = base::list(tx, &self.pool, scope, &base::Filter, page).await?;
        mapping::page(rows, |row| entity(&row))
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
}
