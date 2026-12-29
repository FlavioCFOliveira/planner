//! `WorkItemRepository`: `planner_<project>`.`work_items` (R C U D) and its locking reads
//! (data-integrity-and-concurrency.md Rule enforcement).

use planner_data::backend::IDataBackend;
use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{
    AssignedTo, AssignedWorkItem, ChildProgress, DatedWorkItem, IWorkItemRepository, OpenWorkItem,
    WorkItemCount, WorkItemFilter,
};
use planner_domain::entities::{NewWorkItem, ParentRef, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{LongText, ProjectName, Title};
use sqlx::AssertSqlSafe;
use sqlx::types::time::{Date, PrimitiveDateTime};

use super::mapping::{self, run};
use super::work_item_query::{self, bind_all};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::work_items as base;
use crate::repositories::base::{in_snapshot, known_total, project_database};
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
    WorkItemKind::from_literal(literal)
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

/// A row of the counts query: `kind`, `closed`, `sprint_id`, `assigned`, the count.
type CountRow = (String, bool, Option<u16>, bool, u64);

fn counted(
    (literal, closed, sprint, assigned, number): &CountRow,
) -> Result<WorkItemCount, DataError> {
    Ok(WorkItemCount {
        kind: kind("kind", literal)?,
        closed: *closed,
        sprint: sprint.map(SprintId::new),
        assigned: *assigned,
        count: count(*number)?,
    })
}

/// A row of the assigned Work Items query: `id`, `kind`, `title`, `closed`, `assignee_id`.
type AssignedRow = (u32, String, String, bool, Option<u32>);

fn assigned(row: &AssignedRow) -> Result<AssignedWorkItem, DataError> {
    let (id, kind_literal, title, closed, assignee) = row;
    Ok(AssignedWorkItem {
        id: work_item_id(*id)?,
        kind: kind("kind", kind_literal)?,
        title: Title::new(title).map_err(mapping::corrupt)?,
        closed: *closed,
        assignee: assignee.map(user_id).transpose()?,
    })
}

/// A row of the open Work Items query: `id`, `planend`, `sprint_id`.
type OpenRow = (u32, Option<Date>, Option<u16>);

fn open(&(id, planend, sprint): &OpenRow) -> Result<OpenWorkItem, DataError> {
    Ok(OpenWorkItem {
        id: work_item_id(id)?,
        planend: planend.map(mapping::date),
        sprint: sprint.map(SprintId::new),
    })
}

/// A row of the dated Work Items query: `id`, `title`, `planstart`, `planend`, `starteddt`,
/// `closeddt`.
type DatedRow = (
    u32,
    String,
    Option<Date>,
    Option<Date>,
    Option<PrimitiveDateTime>,
    Option<PrimitiveDateTime>,
);

fn dated(row: &DatedRow) -> Result<DatedWorkItem, DataError> {
    let (id, title, planstart, planend, starteddt, closeddt) = row;
    let instant = |value: &Option<PrimitiveDateTime>| {
        value.map(|v| mapping::datetime_ms(TABLE, v)).transpose()
    };
    Ok(DatedWorkItem {
        id: work_item_id(*id)?,
        title: Title::new(title).map_err(mapping::corrupt)?,
        planstart: planstart.map(mapping::date),
        planend: planend.map(mapping::date),
        starteddt: instant(starteddt)?,
        closeddt: instant(closeddt)?,
    })
}

const fn key(id: WorkItemId) -> base::Key {
    base::Key { id: id.get() }
}

/// The generated conditions of a [`WorkItemFilter`] (R2).
fn filter(filter: &WorkItemFilter) -> base::Filter {
    base::Filter {
        sprint: filter.sprint.map(SprintId::get),
        release: filter.release.map(ReleaseId::get),
        parent: filter.parent.map(WorkItemId::get),
    }
}

/// The columns of a `work_items` row read through the alias `w`, in the order of `base::Row`
/// (layered-architecture.md Work Item query).
pub(super) const COLUMNS: &str = "w.`id`, w.`kind`, w.`title`, w.`description`, w.`parent_id`, \
     w.`parent_kind`, w.`planstart`, w.`planend`, w.`starteddt`, w.`closeddt`, w.`sprint_id`, \
     w.`release_id`, w.`assignee_id`";

/// `(?, ?, …)` of `count` marks.
pub(super) fn marks(count: usize) -> String {
    vec!["?"; count].join(", ")
}

fn row(item: &WorkItem) -> base::RowRef<'_> {
    let parent = item.parent();
    base::RowRef {
        id: item.id.get(),
        kind: item.kind().as_str(),
        title: item.title.as_str(),
        description: item.desc.as_str(),
        parent_id: parent.map(|p| p.id.get()),
        parent_kind: parent.map(|p| p.kind.as_str()),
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
        kind: new.kind().as_str(),
        title: new.title().as_str(),
        description: new.desc().as_str(),
        parent_id: parent.map(|p| p.id.get()),
        parent_kind: parent.map(|p| p.kind.as_str()),
        planstart: new.planstart().map(UtcDate::get),
        planend: new.planend().map(UtcDate::get),
        starteddt: new.starteddt().map(UtcDateTimeMs::get),
        closeddt: new.closeddt().map(UtcDateTimeMs::get),
        sprint_id: new.sprint().map(SprintId::get),
        release_id: new.release().map(ReleaseId::get),
        assignee_id: new.assignee().map(UserId::get),
    }
}

/// A stored count, which a project's 10,000 Work Items (NFR-PERF-005) keep far below `u32`.
pub(super) fn count(value: u64) -> Result<u32, DataError> {
    u32::try_from(value).map_err(mapping::corrupt)
}

/// The count of the Work Items of `{db}` under `conditions`, the rendering of `query`.
///
/// `ix_work_items_state` is named when the state is asked for with nothing else but the kind, which it
/// covers (D35). The optimiser picks it by itself, but only at the first execution of a prepared
/// statement: when a connection executes the statement of the page and this one again, as each request
/// does, MariaDB 11.8 no longer takes the index as covering and reads the whole table (rmp #304).
fn count_sql(db: &str, query: &WorkItemQuery, conditions: &work_item_query::Rendered) -> String {
    let by_state = query.search.is_none()
        && query
            .conditions
            .iter()
            .any(|c| matches!(c, Condition::Open | Condition::Closed))
        && query.conditions.iter().all(|c| {
            matches!(
                c,
                Condition::Open
                    | Condition::Closed
                    | Condition::KindIn(_)
                    | Condition::KindNotIn(_)
            )
        });
    let index = if by_state {
        " FORCE INDEX (`ix_work_items_state`)"
    } else {
        ""
    };
    format!(
        "SELECT CAST(COUNT(*) AS UNSIGNED) FROM {db}.`work_items` AS w{index} WHERE TRUE{}",
        conditions.sql
    )
}

/// Checks a parameter of a specific method against its column (R7, LA19).
fn check(column: &'static str, value: u64) -> Result<(), DataError> {
    validation::check(
        &validation::project::WORK_ITEMS,
        column,
        Value::Unsigned(value),
    )
}

/// The ids of the Work Items matching `condition` (one `?`, bound to `value`), locked with `mode`, in
/// ascending id (R5). `index` covers the statement, so with S only its entries are locked, no row
/// (L3); forced, because the order by id would let the optimiser read the primary key instead.
async fn lock_ids(
    tx: &mut Tx<'_>,
    project: &ProjectName,
    (index, condition): (&str, &str),
    value: u32,
    mode: LockMode,
) -> Result<Vec<WorkItemId>, DataError> {
    let db = project_database(project);
    let lock = mapping::lock_clause(mode);
    let ids: Vec<u32> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT t.`id` FROM {db}.`work_items` AS t FORCE INDEX ({index}) \
         WHERE {condition} ORDER BY t.`id` ASC {lock}"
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
        page: &PageRequest,
    ) -> Result<Page<WorkItem>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &WorkItemFilter,
    ) -> Result<Vec<WorkItem>, DataError> {
        base::list_all(tx, &self.pool, scope, &self::filter(filter))
            .await?
            .into_iter()
            .map(|row| entity(&row))
            .collect()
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
        base::list_locked(tx, scope, &self::filter(filter), mode)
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
        lock_ids(
            tx,
            project,
            (
                "ix_work_items_parent",
                "t.`parent_id` = ? AND t.`closeddt` IS NULL",
            ),
            parent.get(),
            mode,
        )
        .await
    }

    async fn lock_open_of_sprint(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        sprint: SprintId,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        // `ix_work_items_sprint` (sprint_id, closeddt).
        lock_ids(
            tx,
            project,
            (
                "ix_work_items_sprint",
                "t.`sprint_id` = ? AND t.`closeddt` IS NULL",
            ),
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
        lock_ids(
            tx,
            project,
            (
                "ix_work_items_release",
                "t.`release_id` = ? AND t.`closeddt` IS NULL",
            ),
            u32::from(release.get()),
            mode,
        )
        .await
    }

    async fn lock_ids_assigned(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        to: AssignedTo,
        mode: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        let (place, id) = match to {
            AssignedTo::Sprint(id) => (("ix_work_items_sprint", "t.`sprint_id` = ?"), id.get()),
            AssignedTo::Release(id) => (("ix_work_items_release", "t.`release_id` = ?"), id.get()),
        };
        lock_ids(tx, project, place, u32::from(id), mode).await
    }

    async fn list_counts(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<WorkItemCount>, DataError> {
        // One scan of the table: every Work Item counts, and no index holds the four columns.
        let db = project_database(project);
        let rows: Vec<CountRow> = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT `kind`, `closeddt` IS NOT NULL AS `closed`, `sprint_id`, \
                 `assignee_id` IS NOT NULL AS `assigned`, CAST(COUNT(*) AS UNSIGNED) \
                 FROM {db}.`work_items` GROUP BY `kind`, `closed`, `sprint_id`, `assigned`"
            ))),
            fetch_all,
            tx,
            self.pool
        )?;
        rows.iter().map(counted).collect()
    }

    async fn list_assigned(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        to: AssignedTo,
    ) -> Result<Vec<AssignedWorkItem>, DataError> {
        // `ix_work_items_sprint` (sprint_id, closeddt) or `ix_work_items_release` (release_id,
        // closeddt): the rows of one id, without `description`, then the order by id.
        let (column, id) = match to {
            AssignedTo::Sprint(id) => ("sprint_id", id.get()),
            AssignedTo::Release(id) => ("release_id", id.get()),
        };
        let db = project_database(project);
        let rows: Vec<AssignedRow> = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT `id`, `kind`, `title`, `closeddt` IS NOT NULL AS `closed`, `assignee_id` \
                 FROM {db}.`work_items` WHERE `{column}` = ? ORDER BY `id`"
            )))
            .bind(id),
            fetch_all,
            tx,
            self.pool
        )?;
        rows.iter().map(assigned).collect()
    }

    async fn list_open_of_assignee(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        assignee: UserId,
    ) -> Result<Vec<OpenWorkItem>, DataError> {
        check("assignee_id", u64::from(assignee.get()))?;
        // `ix_work_items_assignee` (assignee_id): the rows of one user, then the state of each; the
        // index holds the primary key, so they come in the order by id.
        let db = project_database(project);
        let rows: Vec<OpenRow> = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT `id`, `planend`, `sprint_id` FROM {db}.`work_items` \
                 WHERE `assignee_id` = ? AND `closeddt` IS NULL ORDER BY `id`"
            )))
            .bind(assignee.get()),
            fetch_all,
            tx,
            self.pool
        )?;
        rows.iter().map(open).collect()
    }

    async fn list_view(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
        page: &PageRequest,
    ) -> Result<Page<WorkItem>, DataError> {
        validation::check_limit(&validation::project::WORK_ITEMS, page.limit)?;
        let db = project_database(project);
        let conditions = work_item_query::render(query, &db)?;
        let order = match page.order {
            Order::Asc => "ASC",
            Order::Desc => "DESC",
        };
        in_snapshot!(tx, self.pool, |tx| {
            // The primary key, or the index the optimiser picks for the conditions, then the
            // order by id (web-api.md Index coverage).
            let sql = format!(
                "SELECT {COLUMNS} FROM {db}.`work_items` AS w WHERE TRUE{} \
                 ORDER BY w.`id` {order} LIMIT ? OFFSET ?",
                conditions.sql
            );
            let statement = bind_all!(
                sqlx::query_as::<_, base::Row>(AssertSqlSafe(sql)),
                &conditions.binds
            );
            let rows = statement
                .bind(page.limit)
                .bind(page.offset)
                .fetch_all(&mut **tx)
                .await
                .map_err(crate::error_map::map_error)?;
            let total = if let Some(total) = known_total(page, rows.len()) {
                total
            } else {
                bind_all!(
                    sqlx::query_scalar::<_, u64>(AssertSqlSafe(count_sql(&db, query, &conditions))),
                    &conditions.binds
                )
                .fetch_one(&mut **tx)
                .await
                .map_err(crate::error_map::map_error)?
            };
            Ok(Page {
                items: rows.iter().map(entity).collect::<Result<_, _>>()?,
                total: count(total)?,
            })
        })
    }

    async fn count_view(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
    ) -> Result<u32, DataError> {
        let db = project_database(project);
        let conditions = work_item_query::render(query, &db)?;
        let statement = bind_all!(
            sqlx::query_scalar::<_, u64>(AssertSqlSafe(count_sql(&db, query, &conditions))),
            &conditions.binds
        );
        count(run!(statement, fetch_one, tx, self.pool)?)
    }

    async fn list_dated(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &WorkItemFilter,
    ) -> Result<Vec<DatedWorkItem>, DataError> {
        // One scan of the primary key, or the range of a Sprint or a Release, without
        // `description`, the one wide column.
        let filter = self::filter(filter);
        let db = project_database(project);
        let mut conditions = String::new();
        for (column, given) in [
            ("sprint_id", filter.sprint.is_some()),
            ("release_id", filter.release.is_some()),
            ("parent_id", filter.parent.is_some()),
        ] {
            if given {
                conditions.push_str(" AND `");
                conditions.push_str(column);
                conditions.push_str("` = ?");
            }
        }
        let mut query = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT `id`, `title`, `planstart`, `planend`, `starteddt`, `closeddt` \
             FROM {db}.`work_items` WHERE (`planstart` IS NOT NULL OR `planend` IS NOT NULL \
             OR `starteddt` IS NOT NULL OR `closeddt` IS NOT NULL){conditions} ORDER BY `id`"
        )));
        for id in [
            filter.sprint.map(u32::from),
            filter.release.map(u32::from),
            filter.parent,
        ]
        .into_iter()
        .flatten()
        {
            query = query.bind(id);
        }
        let rows: Vec<DatedRow> = run!(query, fetch_all, tx, self.pool)?;
        rows.iter().map(dated).collect()
    }

    async fn child_progress(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        parents: &[WorkItemId],
    ) -> Result<Vec<ChildProgress>, DataError> {
        if parents.is_empty() {
            return Ok(Vec::new());
        }
        for parent in parents {
            check("parent_id", u64::from(parent.get()))?;
        }
        let db = project_database(project);
        let marks = marks(parents.len());
        // `ix_work_items_parent` (parent_id, parent_kind, closeddt): one range per parent.
        let mut statement = sqlx::query_as::<_, (u32, u64, u64)>(AssertSqlSafe(format!(
            "SELECT `parent_id`, CAST(COUNT(*) AS UNSIGNED), \
             CAST(COALESCE(SUM(`closeddt` IS NOT NULL), 0) AS UNSIGNED) \
             FROM {db}.`work_items` WHERE `parent_id` IN ({marks}) \
             GROUP BY `parent_id` ORDER BY `parent_id`"
        )));
        for parent in parents {
            statement = statement.bind(parent.get());
        }
        let rows = run!(statement, fetch_all, tx, self.pool)?;
        rows.into_iter()
            .map(|(parent, total, closed)| {
                Ok(ChildProgress {
                    parent: work_item_id(parent)?,
                    total: count(total)?,
                    closed: count(closed)?,
                })
            })
            .collect()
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

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[WorkItemId],
    ) -> Result<Vec<WorkItem>, DataError> {
        let select = format!(
            "SELECT {COLUMNS} FROM {}.`work_items` AS w",
            project_database(project)
        );
        let ids = ids.iter().map(|id| id.get()).collect();
        let rows: Vec<base::Row> = mapping::rows_by_ids(tx, &self.pool, &select, ids).await?;
        rows.iter().map(entity).collect()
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
                "UPDATE {db}.`work_items` FORCE INDEX (`ix_work_items_parent`) SET `parent_id` = NULL, `parent_kind` = NULL \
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
