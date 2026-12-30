//! `ProjectRepository`: `planner`.`projects` (R C U D).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{IProjectRepository, ProjectFilter, ProjectListFilter};
use planner_domain::entities::{NewProject, Project};
use planner_domain::enums::ProjectState;
use planner_domain::ids::ProjectId;
use planner_domain::values::ProjectName;

use super::Tx;
use super::mapping::{self, known, stored};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::pool::RuntimePool;
use crate::repositories::base::central::projects::{self as base, Key, NewRef, Row, RowRef};
use crate::repositories::base::{in_snapshot, known_total, name_pattern, total};
use crate::validation::{self, Value, central::PROJECTS};

/// The MariaDB repository of `planner`.`projects`.
#[derive(Debug, Clone)]
pub struct ProjectRepository {
    pool: RuntimePool,
}

impl ProjectRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
fn key(id: ProjectId) -> Key {
    Key { id: id.get() }
}

/// The project stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<Project, DataError> {
    let t = PROJECTS.table;
    Ok(Project::restore(
        ProjectId::new(row.id),
        stored(t, "name", ProjectName::new(&row.name))?,
        known(t, "state", ProjectState::from_literal(&row.state))?,
    ))
}

/// The base filter of `filter`.
fn filter(filter: &ProjectFilter) -> base::Filter<'static> {
    base::Filter {
        state: filter.state.map(ProjectState::as_str),
    }
}

/// The statements of `list_by_name` (R1): the interval, in the order of `uq_projects_name`, whose
/// collation is that of the code points, then the count unless the interval gives the total. The
/// text is searched as in the other lists by name (FR-VIEW-041, BR-PRJ-002).
async fn listed(
    tx: &mut Tx<'_>,
    filter: &ProjectListFilter,
    page: &PageRequest,
) -> Result<Page<Project>, DataError> {
    let state = filter.state.map(ProjectState::as_str);
    let id = match filter.search {
        Some(NameSearch::Id(id)) => Some(id.get()),
        _ => None,
    };
    let nothing = matches!(filter.search, Some(NameSearch::Nothing));
    let pattern = name_pattern(filter.search.as_ref());
    let pattern = pattern.as_deref();
    macro_rules! interval {
        ($order:tt) => {
            sqlx::query_as!(
                Row,
                "SELECT t.`id`, t.`name`, t.`state` FROM `planner`.`projects` AS t \
                 WHERE (? IS NULL OR t.`state` = ?) AND (? IS NULL OR t.`id` = ?) \
                 AND (? IS NULL OR CONVERT(t.`name` USING utf8mb4) COLLATE utf8mb4_uca1400_nopad_as_ci LIKE ? ESCAPE '!') \
                 AND NOT ? ORDER BY t.`name` "
                    + $order,
                state,
                state,
                id,
                id,
                pattern,
                pattern,
                nothing,
                page.limit,
                page.offset
            )
            .fetch_all(&mut **tx)
            .await
        };
    }
    let rows = match page.order {
        Order::Asc => interval!("ASC LIMIT ? OFFSET ?"),
        Order::Desc => interval!("DESC LIMIT ? OFFSET ?"),
    }
    .map_err(map_error)?;
    let count = if let Some(count) = known_total(page, rows.len()) {
        count
    } else {
        sqlx::query_scalar!(
            "SELECT CAST(COUNT(*) AS UNSIGNED) AS `total!: u64` FROM `planner`.`projects` AS t \
             WHERE (? IS NULL OR t.`state` = ?) AND (? IS NULL OR t.`id` = ?) \
             AND (? IS NULL OR CONVERT(t.`name` USING utf8mb4) COLLATE utf8mb4_uca1400_nopad_as_ci LIKE ? ESCAPE '!') \
             AND NOT ?",
            state,
            state,
            id,
            id,
            pattern,
            pattern,
            nothing
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(map_error)?
    };
    Ok(Page {
        items: rows.iter().map(entity).collect::<Result<_, _>>()?,
        total: total(count)?,
    })
}

impl IRepository for ProjectRepository {
    type Scope = CentralScope;
    type Id = ProjectId;
    type Entity = Project;
    type Filter = ProjectFilter;
}

impl IReadRepository<MariaDb> for ProjectRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &ProjectId,
    ) -> Result<Option<Project>, DataError> {
        base::get(tx, &self.pool, key(*id))
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &ProjectId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &ProjectFilter,
        page: &PageRequest,
    ) -> Result<Page<Project>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &ProjectFilter,
    ) -> Result<Vec<Project>, DataError> {
        base::list_all(tx, &self.pool, &self::filter(filter))
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &ProjectId,
        mode: LockMode,
    ) -> Result<Option<Project>, DataError> {
        base::get_locked(tx, key(*id), mode)
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        filter: &ProjectFilter,
        mode: LockMode,
    ) -> Result<Vec<Project>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for ProjectRepository {
    type New = NewProject;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewProject,
    ) -> Result<ProjectId, DataError> {
        let row = NewRef {
            name: new.name().as_str(),
            state: new.state().as_str(),
        };
        base::create(tx, &self.pool, &row).await.map(ProjectId::new)
    }
}

impl IUpdateRepository<MariaDb> for ProjectRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &Project,
    ) -> Result<bool, DataError> {
        let row = RowRef {
            id: entity.id.get(),
            name: entity.name().as_str(),
            state: entity.state().as_str(),
        };
        base::update(tx, &self.pool, &row).await
    }
}

impl IDeleteRepository<MariaDb> for ProjectRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &ProjectId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, key(*id)).await
    }
}

impl IProjectRepository<MariaDb> for ProjectRepository {
    async fn find_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        name: &ProjectName,
    ) -> Result<Option<Project>, DataError> {
        validation::check(&PROJECTS, "name", Value::Text(name.as_str()))?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id`, t.`name`, t.`state` FROM `planner`.`projects` AS t \
             WHERE t.`name` = ?",
            name.as_str()
        );
        run!(query, tx, self.pool, fetch_optional)?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn lock_if_free(&self, tx: &mut Tx<'_>, id: ProjectId) -> Result<bool, DataError> {
        let found = sqlx::query_scalar!(
            "SELECT t.`id` FROM `planner`.`projects` AS t WHERE t.`id` = ? FOR UPDATE NOWAIT",
            id.get()
        )
        .fetch_optional(&mut **tx)
        .await;
        match found {
            Ok(row) => Ok(row.is_some()),
            Err(error) if crate::error_map::is_lock_not_free(&error) => Ok(false),
            Err(error) => Err(map_error(error)),
        }
    }

    async fn list_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &ProjectListFilter,
        page: &PageRequest,
    ) -> Result<Page<Project>, DataError> {
        validation::check_limit(&PROJECTS, page.limit)?;
        in_snapshot!(tx, self.pool, |tx| listed(tx, filter, page).await)
    }

    async fn list_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        state: ProjectState,
    ) -> Result<Vec<Project>, DataError> {
        validation::check(&PROJECTS, "state", Value::Text(state.as_str()))?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id`, t.`name`, t.`state` FROM `planner`.`projects` AS t \
             WHERE t.`state` = ? ORDER BY t.`id` ASC",
            state.as_str()
        );
        run!(query, tx, self.pool, fetch_all)?
            .iter()
            .map(entity)
            .collect()
    }
}
