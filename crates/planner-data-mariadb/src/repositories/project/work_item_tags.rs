//! `WorkItemTagRepository`: `planner_<project>`.`work_item_tags` (R C D).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IWorkItemTagRepository, WorkItemTagFilter};
use planner_domain::entities::{WorkItemTag, WorkItemTagKey};
use planner_domain::ids::{TagId, WorkItemId};
use planner_domain::values::ProjectName;
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use super::work_items::work_item_id;
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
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

fn domain_key(key: base::Key) -> Result<WorkItemTagKey, DataError> {
    Ok(WorkItemTagKey {
        wiid: work_item_id(key.work_item_id)?,
        tag: TagId::new(key.tag_id),
    })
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
        page: &PageRequest<WorkItemTagKey>,
    ) -> Result<Page<WorkItemTag, WorkItemTagKey>, DataError> {
        let page = mapping::page_request(page, |k| key(*k));
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), &page).await?;
        mapping::page(rows, |row| entity(&row), domain_key)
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
}
