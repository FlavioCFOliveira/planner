//! `WorkItemTagRepository`: `planner_<project>`.`work_item_tags` (R C D).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IWorkItemTagRepository, WorkItemTagFilter};
use planner_domain::entities::{Tag, WorkItemTag, WorkItemTagKey};
use planner_domain::ids::{TagId, WorkItemId};
use planner_domain::values::ProjectName;
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use super::tags;
use super::work_items::work_item_id;
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::tags as tag_base;
use crate::repositories::base::project::work_item_tags as base;
use crate::repositories::base::project_database;
use crate::validation::{self, Value};

/// The MariaDB `IWorkItemTagRepository` (LA2).
#[derive(Debug, Clone)]
pub struct WorkItemTagRepository {
    pool: RuntimePool,
}

impl WorkItemTagRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<WorkItemTag, DataError> {
    Ok(WorkItemTag::restore(
        work_item_id(row.work_item_id)?,
        TagId::new(row.tag_id),
    ))
}

const fn key(key: WorkItemTagKey) -> base::Key {
    base::Key {
        work_item_id: key.wiid.get(),
        tag_id: key.tag.get(),
    }
}

fn filter(filter: &WorkItemTagFilter) -> base::Filter {
    base::Filter {
        wiid: filter.wiid.map(WorkItemId::get),
        tag: filter.tag.map(TagId::get),
    }
}

/// Checks a parameter of a specific method against its column (R7, LA19).
fn check(column: &'static str, value: u64) -> Result<(), DataError> {
    validation::check(
        &validation::project::WORK_ITEM_TAGS,
        column,
        Value::Unsigned(value),
    )
}

impl IRepository for WorkItemTagRepository {
    type Scope = ProjectName;
    type Id = WorkItemTagKey;
    type Entity = WorkItemTag;
    type Filter = WorkItemTagFilter;
}

impl IReadRepository<MariaDb> for WorkItemTagRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemTagKey,
    ) -> Result<Option<WorkItemTag>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemTagKey,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &WorkItemTagFilter,
        page: &PageRequest,
    ) -> Result<Page<WorkItemTag>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &WorkItemTagFilter,
    ) -> Result<Vec<WorkItemTag>, DataError> {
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
        id: &WorkItemTagKey,
        mode: LockMode,
    ) -> Result<Option<WorkItemTag>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &WorkItemTagFilter,
        mode: LockMode,
    ) -> Result<Vec<WorkItemTag>, DataError> {
        base::list_locked(tx, scope, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for WorkItemTagRepository {
    type New = WorkItemTag;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &WorkItemTag,
    ) -> Result<WorkItemTagKey, DataError> {
        let row = base::RowRef {
            work_item_id: new.wiid().get(),
            tag_id: new.tag().get(),
        };
        base::create(tx, &self.pool, scope, &row).await?;
        Ok(new.key())
    }
}

impl IDeleteRepository<MariaDb> for WorkItemTagRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemTagKey,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IWorkItemTagRepository<MariaDb> for WorkItemTagRepository {
    async fn list_work_items_of_tag(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> Result<Vec<WorkItemId>, DataError> {
        check("tag_id", u64::from(tag.get()))?;
        let db = project_database(project);
        // `ix_work_item_tags_tag` (tag_id), whose entries follow the primary key.
        let ids: Vec<u32> = run!(
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT t.`work_item_id` FROM {db}.`work_item_tags` AS t \
                 WHERE t.`tag_id` = ? ORDER BY t.`work_item_id` ASC"
            )))
            .bind(tag.get()),
            fetch_all,
            tx,
            self.pool
        )?;
        ids.into_iter().map(work_item_id).collect()
    }

    async fn list_tags_of_work_item(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> Result<Vec<TagId>, DataError> {
        check("work_item_id", u64::from(wiid.get()))?;
        let db = project_database(project);
        // The primary key (work_item_id, tag_id).
        let ids: Vec<u16> = run!(
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT t.`tag_id` FROM {db}.`work_item_tags` AS t \
                 WHERE t.`work_item_id` = ? ORDER BY t.`tag_id` ASC"
            )))
            .bind(wiid.get()),
            fetch_all,
            tx,
            self.pool
        )?;
        Ok(ids.into_iter().map(TagId::new).collect())
    }

    async fn lock_tags_of_work_items(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        wiids: &[WorkItemId],
        mode: LockMode,
    ) -> Result<Vec<WorkItemTag>, DataError> {
        if wiids.is_empty() {
            return Ok(Vec::new());
        }
        for wiid in wiids {
            check("work_item_id", u64::from(wiid.get()))?;
        }
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // The primary key (work_item_id, tag_id), forced (L3): one range per Work Item, its records,
        // and at REPEATABLE READ its gaps, locked until the commit (L8).
        let marks = vec!["?"; wiids.len()].join(", ");
        let mut query = sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
            "SELECT t.`work_item_id`, t.`tag_id` FROM {db}.`work_item_tags` AS t \
             FORCE INDEX (PRIMARY) WHERE t.`work_item_id` IN ({marks}) \
             ORDER BY t.`work_item_id` ASC, t.`tag_id` ASC {lock}"
        )));
        for wiid in wiids {
            query = query.bind(wiid.get());
        }
        let rows = query
            .fetch_all(&mut **tx)
            .await
            .map_err(crate::error_map::map_error)?;
        rows.iter().map(entity).collect()
    }

    async fn list_tags_of_work_items(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiids: &[WorkItemId],
    ) -> Result<Vec<(WorkItemId, Tag)>, DataError> {
        if wiids.is_empty() {
            return Ok(Vec::new());
        }
        for wiid in wiids {
            check("work_item_id", u64::from(wiid.get()))?;
        }
        let db = project_database(project);
        // `work_item_tags` and `tags` joined on the primary key of `tags`: one statement for a
        // whole card page (business-outputs.md Board read). The column names of the two tables
        // do not collide, so one row decodes as a `tags` row and a `work_item_id`.
        //
        // No `ORDER BY` (rmp #211): with a few tags, the optimizer drives the join from `tags`
        // or from the covering `ix_work_item_tags_tag` with a join buffer, whatever the join
        // order written, so a sort by `(work_item_id, tag_id)` went through a temporary table,
        // put on disk by the `MEDIUMTEXT` description: one on-disk temporary table per card
        // page. The rows are put in that order here instead, in place: at most a page of Work
        // Items times their tags.
        let marks = vec!["?"; wiids.len()].join(", ");
        let mut query = sqlx::query(AssertSqlSafe(format!(
            "SELECT wt.`work_item_id`, t.`id`, t.`name`, t.`value`, t.`color`, t.`description` \
             FROM {db}.`work_item_tags` AS wt JOIN {db}.`tags` AS t ON t.`id` = wt.`tag_id` \
             WHERE wt.`work_item_id` IN ({marks})"
        )));
        for wiid in wiids {
            query = query.bind(wiid.get());
        }
        let rows = run!(query, fetch_all, tx, self.pool)?;
        let mut found = rows
            .iter()
            .map(|row| {
                let wiid: u32 =
                    sqlx::Row::try_get(row, "work_item_id").map_err(crate::error_map::map_error)?;
                let tag =
                    <tag_base::Row as sqlx::FromRow<'_, sqlx::mysql::MySqlRow>>::from_row(row)
                        .map_err(crate::error_map::map_error)?;
                Ok((work_item_id(wiid)?, tags::entity(&tag)?))
            })
            .collect::<Result<Vec<_>, DataError>>()?;
        // `(work_item_id, tag_id)` is the primary key of `work_item_tags`: no two rows tie.
        found.sort_unstable_by_key(|(wiid, tag)| (*wiid, tag.id));
        Ok(found)
    }
}
