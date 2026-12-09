//! `WorkItemRepository`: `planner_<project>`.`work_items` (R C U D) and its locking reads
//! (data-integrity-and-concurrency.md Rule enforcement).

use planner_data::backend::IDataBackend;
use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{
    IWorkItemRepository, WorkItemFilter, WorkItemOutline, WorkItemState,
};
use planner_domain::entities::{NewWorkItem, ParentRef, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{LongText, ProjectName, Title};
use sqlx::AssertSqlSafe;

use super::mapping::{self, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::work_items as base;
use crate::repositories::base::project_database;
use crate::validation::{self, Value};

const TABLE: &str = "work_items";

/// The transaction of the backend, named through the trait so that its lifetime binds as in
/// the trait declarations.
type Tx<'c> = <MariaDb as IDataBackend>::Tx<'c>;

/// The MariaDB `IWorkItemRepository` (LA2).
#[derive(Debug, Clone)]
pub struct WorkItemRepository {
    pool: RuntimePool,
}

impl WorkItemRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The work item id of a stored `MEDIUMINT UNSIGNED` value.
pub(super) fn work_item_id(id: u32) -> Result<WorkItemId, DataError> {
    WorkItemId::new(id).map_err(mapping::corrupt)
}

/// A stored `kind` literal.
fn kind(column: &str, literal: &str) -> Result<WorkItemKind, DataError> {
    WorkItemKind::from_db_str(literal)
        .ok_or_else(|| mapping::unknown_literal(TABLE, column, literal))
}

/// The Work Item stored in `row` (LA8, DM4).
pub(super) fn entity(row: &base::Row) -> Result<WorkItem, DataError> {
    let parent = match (row.parent_id, row.parent_kind.as_deref()) {
        (Some(id), Some(parent_kind)) => Some(ParentRef {
            id: work_item_id(id)?,
            kind: kind("parent_kind", parent_kind)?,
        }),
        (None, None) => None,
        _ => {
            return Err(mapping::inconsistent(
                TABLE,
                "parent_id and parent_kind (ck_work_items_parent_pair)",
            ));
        }
    };
    Ok(WorkItem::restore(
        work_item_id(row.id)?,
        kind("kind", &row.kind)?,
        Title::new(&row.title).map_err(mapping::corrupt)?,
        LongText::new(&row.description).map_err(mapping::corrupt)?,
        parent,
        row.planstart.map(mapping::date),
        row.planend.map(mapping::date),
        row.starteddt
            .map(|v| mapping::datetime_ms(TABLE, v))
            .transpose()?,
        row.closeddt
            .map(|v| mapping::datetime_ms(TABLE, v))
            .transpose()?,
        row.sprint_id.map(SprintId::new),
        row.release_id.map(ReleaseId::new),
        row.assignee_id.map(user_id).transpose()?,
    ))
}

/// The user id of a stored `assignee_id` (`MEDIUMINT UNSIGNED`; D10, D32).
fn user_id(id: u32) -> Result<UserId, DataError> {
    UserId::new(id).map_err(mapping::corrupt)
}

/// A row of the outline query: `id`, `kind`, `parent_id`, `closed`, `title` (NULL when closed).
type OutlineRow = (u32, String, Option<u32>, bool, Option<String>);

fn outline(row: &OutlineRow) -> Result<WorkItemOutline, DataError> {
    let (id, kind_literal, parent, closed, title) = row;
    let title = match (closed, title) {
        (false, Some(title)) => Some(Title::new(title).map_err(mapping::corrupt)?),
        (true, None) => None,
        _ => return Err(mapping::inconsistent(TABLE, "outline title of an open row")),
    };
    Ok(WorkItemOutline {
        id: work_item_id(*id)?,
        kind: kind("kind", kind_literal)?,
        parent: parent.map(work_item_id).transpose()?,
        closed: *closed,
        title,
    })
}

const fn key(id: WorkItemId) -> base::Key {
    base::Key { id: id.get() }
}

/// The column forms of a [`WorkItemFilter`]: the kind literals comma-separated (for
/// `FIND_IN_SET`; no literal holds a comma) and the title's `LIKE` pattern (web-api.md Work Item
/// list filters).
struct FilterParams {
    kinds: Option<String>,
    title: Option<String>,
}

impl FilterParams {
    fn of(filter: &WorkItemFilter) -> Self {
        let kinds = (!filter.kinds.is_empty()).then(|| {
            filter
                .kinds
                .iter()
                .map(|k| k.as_db_str())
                .collect::<Vec<_>>()
                .join(",")
        });
        Self {
            kinds,
            title: filter.title.as_deref().map(crate::like_pattern),
        }
    }

    fn base<'a>(&'a self, filter: &WorkItemFilter) -> base::Filter<'a> {
        base::Filter {
            sprint: filter.sprint.map(SprintId::get),
            release: filter.release.map(ReleaseId::get),
            parent: filter.parent.map(WorkItemId::get),
            kinds: self.kinds.as_deref(),
            title: self.title.as_deref(),
            open_only: filter.state == Some(WorkItemState::Open),
            closed_only: filter.state == Some(WorkItemState::Closed),
            assignee: filter.assignee.map(UserId::get),
            no_assignee: filter.no_assignee,
        }
    }
}

fn row(item: &WorkItem) -> base::RowRef<'_> {
    let parent = item.parent();
    base::RowRef {
        id: item.id.get(),
        kind: item.kind().as_db_str(),
        title: item.title.as_str(),
        description: item.desc.as_str(),
        parent_id: parent.map(|p| p.id.get()),
        parent_kind: parent.map(|p| p.kind.as_db_str()),
        planstart: item.planstart.map(UtcDate::get),
        planend: item.planend.map(UtcDate::get),
        starteddt: item.starteddt.map(UtcDateTimeMs::get),
        closeddt: item.closeddt().map(UtcDateTimeMs::get),
        sprint_id: item.sprint().map(SprintId::get),
        release_id: item.release().map(ReleaseId::get),
        assignee_id: item.assignee().map(UserId::get),
    }
}

fn new_row(new: &NewWorkItem) -> base::NewRef<'_> {
    let parent = new.parent();
    base::NewRef {
        kind: new.kind().as_db_str(),
        title: new.title().as_str(),
        description: new.desc().as_str(),
        parent_id: parent.map(|p| p.id.get()),
        parent_kind: parent.map(|p| p.kind.as_db_str()),
        planstart: new.planstart().map(UtcDate::get),
        planend: new.planend().map(UtcDate::get),
        starteddt: new.starteddt().map(UtcDateTimeMs::get),
        closeddt: new.closeddt().map(UtcDateTimeMs::get),
        sprint_id: new.sprint().map(SprintId::get),
        release_id: new.release().map(ReleaseId::get),
        assignee_id: new.assignee().map(UserId::get),
    }
}

/// Checks a parameter of a specific method against its column (R7, LA19).
fn check(column: &'static str, value: u64) -> Result<(), DataError> {
    validation::check(
        &validation::project::WORK_ITEMS,
        column,
        Value::Unsigned(value),
    )
}

/// The ids of the open Work Items matching `condition` (one `?`, bound to `value`), locked
/// with `mode`, in ascending id (R5).
async fn lock_open_ids(
    tx: &mut Tx<'_>,
    project: &ProjectName,
    condition: &str,
    value: u32,
    mode: LockMode,
) -> Result<Vec<WorkItemId>, DataError> {
    let db = project_database(project);
    let lock = mapping::lock_clause(mode);
    let ids: Vec<u32> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT t.`id` FROM {db}.`work_items` AS t \
         WHERE {condition} AND t.`closeddt` IS NULL ORDER BY t.`id` ASC {lock}"
    )))
    .bind(value)
    .fetch_all(&mut **tx)
    .await
    .map_err(crate::error_map::map_error)?;
    ids.into_iter().map(work_item_id).collect()
}

impl IRepository for WorkItemRepository {
    type Scope = ProjectName;
    type Id = WorkItemId;
    type Entity = WorkItem;
    type Filter = WorkItemFilter;
}

impl IReadRepository<MariaDb> for WorkItemRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemId,
    ) -> Result<Option<WorkItem>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &WorkItemFilter,
        page: &PageRequest<WorkItemId>,
    ) -> Result<Page<WorkItem, WorkItemId>, DataError> {
        let page = mapping::page_request(page, |id| key(*id));
        let params = FilterParams::of(filter);
        let rows = base::list(tx, &self.pool, scope, &params.base(filter), &page).await?;
        mapping::page(rows, |row| entity(&row), |k| work_item_id(k.id))
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &WorkItemId,
        mode: LockMode,
    ) -> Result<Option<WorkItem>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &WorkItemFilter,
        mode: LockMode,
    ) -> Result<Vec<WorkItem>, DataError> {
        let params = FilterParams::of(filter);
        base::list_locked(tx, scope, &params.base(filter), mode)
            .await?
            .into_iter()
            .map(|row| entity(&row))
            .collect()
    }
}

impl ICreateRepository<MariaDb> for WorkItemRepository {
    type New = NewWorkItem;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewWorkItem,
    ) -> Result<WorkItemId, DataError> {
        let id = base::create(tx, &self.pool, scope, &new_row(new)).await?;
        work_item_id(id)
    }
}

impl IUpdateRepository<MariaDb> for WorkItemRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &WorkItem,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for WorkItemRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IWorkItemRepository<MariaDb> for WorkItemRepository {
    async fn lock_open_children(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        parent: WorkItemId,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        check("parent_id", u64::from(parent.get()))?;
        // `ix_work_items_parent` (parent_id, parent_kind, closeddt): the range is the parent's.
        lock_open_ids(tx, project, "t.`parent_id` = ?", parent.get(), mode).await
    }

    async fn lock_open_of_sprint(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        sprint: SprintId,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        // `ix_work_items_sprint` (sprint_id, closeddt).
        lock_open_ids(
            tx,
            project,
            "t.`sprint_id` = ?",
            u32::from(sprint.get()),
            mode,
        )
        .await
    }

    async fn lock_open_of_release(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        release: ReleaseId,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        // `ix_work_items_release` (release_id, closeddt).
        lock_open_ids(
            tx,
            project,
            "t.`release_id` = ?",
            u32::from(release.get()),
            mode,
        )
        .await
    }

    async fn list_all(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &WorkItemFilter,
    ) -> Result<Vec<WorkItem>, DataError> {
        // The generated keyset `list` carries the filter SQL; pages of the largest `limit` are
        // read until a short one. A project holds about 10,000 Work Items (NFR), one page.
        let params = FilterParams::of(filter);
        let filter = params.base(filter);
        let mut items = Vec::new();
        let mut page = PageRequest {
            after: None,
            limit: u16::MAX,
            order: planner_data::page::Order::Asc,
        };
        loop {
            let rows = base::list(tx.as_deref_mut(), &self.pool, project, &filter, &page).await?;
            for row in rows.items {
                items.push(entity(&row)?);
            }
            match rows.next {
                Some(next) => page.after = Some(next),
                None => return Ok(items),
            }
        }
    }

    async fn list_outline(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<WorkItemOutline>, DataError> {
        // One primary-key scan (layered-architecture.md Work Item outline): no `description`,
        // no title of a closed row, no Issue.
        let db = project_database(project);
        let rows: Vec<OutlineRow> = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT `id`, `kind`, `parent_id`, `closeddt` IS NOT NULL AS `closed`, \
                 IF(`closeddt` IS NULL, `title`, NULL) AS `title` \
                 FROM {db}.`work_items` WHERE `kind` <> 'issue' ORDER BY `id`"
            ))),
            fetch_all,
            tx,
            self.pool
        )?;
        rows.iter().map(outline).collect()
    }

    async fn list_assignees(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<UserId>, DataError> {
        // `ix_work_items_assignee` (assignee_id): the distinct non-NULL values, in index order.
        let db = project_database(project);
        let ids: Vec<u32> = run!(
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT DISTINCT `assignee_id` FROM {db}.`work_items` \
                 WHERE `assignee_id` IS NOT NULL ORDER BY `assignee_id`"
            ))),
            fetch_all,
            tx,
            self.pool
        )?;
        ids.into_iter().map(user_id).collect()
    }

    async fn clear_parent_of_children(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        parent: WorkItemId,
    ) -> Result<(), DataError> {
        check("parent_id", u64::from(parent.get()))?;
        let db = project_database(project);
        run!(
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {db}.`work_items` SET `parent_id` = NULL, `parent_kind` = NULL \
                 WHERE `parent_id` = ?"
            )))
            .bind(parent.get()),
            execute,
            tx,
            self.pool
        )?;
        Ok(())
    }
}
