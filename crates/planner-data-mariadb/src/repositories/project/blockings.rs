//! `BlockingRepository`: `planner_<project>`.`blockings` (R C D), its locking read of open
//! blockers and the reachability query of FR-WI-023.

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{BlockingFilter, IBlockingRepository};
use planner_domain::entities::{Blocking, BlockingKey};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::WorkItemId;
use planner_domain::values::ProjectName;
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx};
use super::work_items::work_item_id;
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::blockings as base;
use crate::repositories::base::project_database;
use crate::validation::{self, Value};

/// The MariaDB `IBlockingRepository` (LA2).
#[derive(Debug, Clone)]
pub struct BlockingRepository {
    pool: RuntimePool,
}

impl BlockingRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<Blocking, DataError> {
    Ok(Blocking::restore(
        work_item_id(row.blocker_id)?,
        work_item_id(row.blocked_id)?,
    ))
}

const fn key(key: BlockingKey) -> base::Key {
    base::Key {
        blocker_id: key.blocker.get(),
        blocked_id: key.blocked.get(),
    }
}

fn filter(filter: &BlockingFilter) -> base::Filter {
    base::Filter {
        involving: filter.involving.map(WorkItemId::get),
    }
}

/// Checks a parameter of a specific method against its column (R7, LA19).
fn check(column: &'static str, id: WorkItemId) -> Result<(), DataError> {
    validation::check(
        &validation::project::BLOCKINGS,
        column,
        Value::Unsigned(u64::from(id.get())),
    )
}

impl IRepository for BlockingRepository {
    type Scope = ProjectName;
    type Id = BlockingKey;
    type Entity = Blocking;
    type Filter = BlockingFilter;
}

impl IReadRepository<MariaDb> for BlockingRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BlockingKey,
    ) -> Result<Option<Blocking>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BlockingKey,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &BlockingFilter,
        page: &PageRequest,
    ) -> Result<Page<Blocking>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &BlockingFilter,
    ) -> Result<Vec<Blocking>, DataError> {
        base::list_all(tx, &self.pool, scope, &self::filter(filter))
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &BlockingKey,
        mode: LockMode,
    ) -> Result<Option<Blocking>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &BlockingFilter,
        mode: LockMode,
    ) -> Result<Vec<Blocking>, DataError> {
        base::list_locked(tx, scope, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for BlockingRepository {
    type New = Blocking;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &Blocking,
    ) -> Result<BlockingKey, DataError> {
        // Only Issues block (FR-WI-009): `blocker_kind` is always `issue`, and the composite
        // foreign key `fk_blockings_blocker` checks it against the blocker's row.
        let row = base::RowRef {
            blocker_id: new.blocker().get(),
            blocker_kind: WorkItemKind::Issue.as_str(),
            blocked_id: new.blocked().get(),
        };
        base::create(tx, &self.pool, scope, &row).await?;
        Ok(new.key())
    }
}

impl IDeleteRepository<MariaDb> for BlockingRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BlockingKey,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IBlockingRepository<MariaDb> for BlockingRepository {
    async fn lock_open_blockers(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        blocked: WorkItemId,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        check("blocked_id", blocked)?;
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // `ix_blockings_blocked`, then the blockers' `work_items` rows by primary key; the
        // locking read locks the rows it reads in both tables (data-integrity-and-concurrency.md
        // Rule enforcement, BR-CLS-002).
        let ids: Vec<u32> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT STRAIGHT_JOIN w.`id` FROM {db}.`blockings` AS b \
             FORCE INDEX (ix_blockings_blocked) \
             JOIN {db}.`work_items` AS w FORCE INDEX (PRIMARY) ON w.`id` = b.`blocker_id` \
             WHERE b.`blocked_id` = ? AND w.`closeddt` IS NULL ORDER BY b.`blocker_id` ASC {lock}"
        )))
        .bind(blocked.get())
        .fetch_all(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)?;
        ids.into_iter().map(work_item_id).collect()
    }

    async fn lock_links_of(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        wiid: WorkItemId,
        mode: LockMode,
    ) -> Result<Vec<Blocking>, DataError> {
        check("blocker_id", wiid)?;
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // Two index ranges, each locked by its own member (L8): the primary key prefix
        // `blocker_id` (the `blocks` set) and `ix_blockings_blocked` (the `blocked_by` set). An
        // `OR` over both columns could make the server scan, and lock, the whole table. A link
        // is in one range only, except none: `ck_blockings_not_self` forbids a self link.
        let mut rows = sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
            "(SELECT b.`blocker_id`, b.`blocker_kind`, b.`blocked_id` FROM {db}.`blockings` AS b \
              FORCE INDEX (PRIMARY) WHERE b.`blocker_id` = ? {lock}) \
             UNION ALL \
             (SELECT b.`blocker_id`, b.`blocker_kind`, b.`blocked_id` FROM {db}.`blockings` AS b \
              FORCE INDEX (ix_blockings_blocked) WHERE b.`blocked_id` = ? {lock})"
        )))
        .bind(wiid.get())
        .bind(wiid.get())
        .fetch_all(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)?;
        rows.sort_by_key(|row| (row.blocker_id, row.blocked_id));
        rows.iter().map(entity).collect()
    }

    async fn lock_is_reachable(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        from: WorkItemId,
        to: WorkItemId,
        mode: LockMode,
    ) -> Result<bool, DataError> {
        check("blocker_id", from)?;
        check("blocked_id", to)?;
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // Paths of one or more links from blocker to blocked. `UNION` (distinct) visits each
        // Work Item once, so the recursion ends on any graph; the primary key
        // (blocker_id, blocked_id) serves each step. The locking clause is on each member of
        // the `UNION`: one on the outer `SELECT` would apply to the derived table `reach` only,
        // and its base-table reads would stay consistent reads of the snapshot (local test on
        // MariaDB 11.8.9, 2026-12-02). Each step is then a locking read of the latest version
        // (L7, [S95]).
        let found: Option<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
            "WITH RECURSIVE reach (id) AS ( \
               (SELECT b.`blocked_id` FROM {db}.`blockings` AS b WHERE b.`blocker_id` = ? {lock}) \
               UNION \
               (SELECT b.`blocked_id` FROM {db}.`blockings` AS b \
                JOIN reach AS r ON b.`blocker_id` = r.id {lock}) \
             ) SELECT 1 FROM reach WHERE id = ? LIMIT 1"
        )))
        .bind(from.get())
        .bind(to.get())
        .fetch_optional(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)?;
        Ok(found.is_some())
    }

    async fn open_blocker_counts(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        blocked: &[WorkItemId],
    ) -> Result<Vec<(WorkItemId, u32)>, DataError> {
        if blocked.is_empty() {
            return Ok(Vec::new());
        }
        for wiid in blocked {
            validation::check(
                &validation::project::BLOCKINGS,
                "blocked_id",
                Value::Unsigned(u64::from(wiid.get())),
            )?;
        }
        let db = project_database(project);
        let marks = super::work_items::marks(blocked.len());
        // `ix_blockings_blocked` (blocked_id): one range per Work Item, then the blocker's
        // primary key for its `closeddt`; every blocker is an Issue (FR-WI-009).
        let mut statement = sqlx::query_as::<_, (u32, u64)>(AssertSqlSafe(format!(
            "SELECT b.`blocked_id`, CAST(COUNT(*) AS UNSIGNED) FROM {db}.`blockings` AS b \
             JOIN {db}.`work_items` AS w ON w.`id` = b.`blocker_id` \
             WHERE b.`blocked_id` IN ({marks}) AND w.`closeddt` IS NULL \
             GROUP BY b.`blocked_id` ORDER BY b.`blocked_id`"
        )));
        for wiid in blocked {
            statement = statement.bind(wiid.get());
        }
        let rows = mapping::run!(statement, fetch_all, tx, self.pool)?;
        rows.into_iter()
            .map(|(wiid, count)| Ok((work_item_id(wiid)?, super::work_items::count(count)?)))
            .collect()
    }

    async fn count_open_blocked(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<u32, DataError> {
        let db = project_database(project);
        // The links, then both ends by primary key for their `closeddt`; every blocker is an
        // Issue (FR-WI-009).
        let statement = sqlx::query_scalar::<_, u64>(AssertSqlSafe(format!(
            "SELECT CAST(COUNT(DISTINCT b.`blocked_id`) AS UNSIGNED) FROM {db}.`blockings` AS b \
             JOIN {db}.`work_items` AS i ON i.`id` = b.`blocker_id` \
             JOIN {db}.`work_items` AS w ON w.`id` = b.`blocked_id` \
             WHERE i.`closeddt` IS NULL AND w.`closeddt` IS NULL"
        )));
        super::work_items::count(mapping::run!(statement, fetch_one, tx, self.pool)?)
    }
}
