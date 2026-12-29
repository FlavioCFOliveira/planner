//! `SprintRepository`: `planner_<project>`.`sprints` (R C U D).
//!
//! Dates are compared and computed by the business layer (R6): no SQL here reads the server
//! clock.

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{ISprintRepository, SprintCounts, SprintFilter};
use planner_domain::entities::{NewSprint, Sprint};
use planner_domain::enums::SprintState;
use planner_domain::ids::SprintId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200, ProjectName};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::sprints as base;
use crate::repositories::base::{project_database, total};

const TABLE: &str = "sprints";

/// The MariaDB `ISprintRepository` (LA2).
#[derive(Debug, Clone)]
pub struct SprintRepository {
    pool: RuntimePool,
}

impl SprintRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<Sprint, DataError> {
    Ok(Sprint::restore(
        SprintId::new(row.id),
        Name200::new(&row.name).map_err(mapping::corrupt)?,
        row.goal
            .as_deref()
            .map(LongText::new)
            .transpose()
            .map_err(mapping::corrupt)?,
        mapping::date(row.startdt),
        mapping::date(row.enddt),
        SprintState::from_literal(&row.state)
            .ok_or_else(|| mapping::unknown_literal(TABLE, "state", &row.state))?,
    ))
}

const fn key(id: SprintId) -> base::Key {
    base::Key { id: id.get() }
}

fn row(sprint: &Sprint) -> base::RowRef<'_> {
    base::RowRef {
        id: sprint.id.get(),
        name: sprint.name().as_str(),
        goal: sprint.goal().map(LongText::as_str),
        startdt: sprint.startdt().get(),
        enddt: sprint.enddt().get(),
        state: sprint.state().as_str(),
    }
}

fn new_row(new: &NewSprint) -> base::NewRef<'_> {
    base::NewRef {
        name: new.name().as_str(),
        goal: new.goal().map(LongText::as_str),
        startdt: UtcDate::get(new.startdt()),
        enddt: UtcDate::get(new.enddt()),
        state: new.state().as_str(),
    }
}

/// The base filter of `filter`, `pattern` being the pattern of its search.
fn filter<'a>(filter: &SprintFilter, pattern: Option<&'a str>) -> base::Filter<'a> {
    base::Filter {
        state: filter.state.map(SprintState::as_str),
        id: match filter.search {
            Some(NameSearch::Id(id)) => Some(id.get()),
            _ => None,
        },
        name: pattern,
        nothing: matches!(filter.search, Some(NameSearch::Nothing)),
    }
}

impl IRepository for SprintRepository {
    type Scope = ProjectName;
    type Id = SprintId;
    type Entity = Sprint;
    type Filter = SprintFilter;
}

impl IReadRepository<MariaDb> for SprintRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &SprintId,
    ) -> Result<Option<Sprint>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &SprintId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &SprintFilter,
        page: &PageRequest,
    ) -> Result<Page<Sprint>, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        let rows = base::list(
            tx,
            &self.pool,
            scope,
            &self::filter(filter, pattern.as_deref()),
            page,
        )
        .await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &SprintFilter,
    ) -> Result<Vec<Sprint>, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        base::list_all(
            tx,
            &self.pool,
            scope,
            &self::filter(filter, pattern.as_deref()),
        )
        .await?
        .iter()
        .map(entity)
        .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &SprintId,
        mode: LockMode,
    ) -> Result<Option<Sprint>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &SprintFilter,
        mode: LockMode,
    ) -> Result<Vec<Sprint>, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        base::list_locked(tx, scope, &self::filter(filter, pattern.as_deref()), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for SprintRepository {
    type New = NewSprint;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewSprint,
    ) -> Result<SprintId, DataError> {
        let id = base::create(tx, &self.pool, scope, &new_row(new)).await?;
        Ok(SprintId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for SprintRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Sprint,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for SprintRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &SprintId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl ISprintRepository<MariaDb> for SprintRepository {
    async fn get_active(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Option<Sprint>, DataError> {
        let db = project_database(project);
        // `active_marker` is 1 exactly when `state = 'active'`, and `uq_sprints_one_active`
        // indexes it: at most one row.
        let row = run!(
            sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
                "SELECT t.`id`, t.`name`, t.`goal`, t.`startdt`, t.`enddt`, t.`state` \
                 FROM {db}.`sprints` AS t WHERE t.`active_marker` = 1"
            ))),
            fetch_optional,
            tx,
            self.pool
        )?;
        row.as_ref().map(entity).transpose()
    }

    async fn lock_active(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        mode: LockMode,
    ) -> Result<Option<SprintId>, DataError> {
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // `uq_sprints_one_active` (`active_marker`): at most one row; with none, the read locks
        // the gap where an activation would insert its entry (FR-SPR-008).
        let id: Option<u16> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT t.`id` FROM {db}.`sprints` AS t FORCE INDEX (`uq_sprints_one_active`) \
             WHERE t.`active_marker` = 1 {lock}"
        )))
        .fetch_optional(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)?;
        Ok(id.map(SprintId::new))
    }

    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &SprintFilter,
    ) -> Result<SprintCounts, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        let mut counts = SprintCounts::default();
        for (literal, count) in base::count_by_state(tx, &self.pool, project, &filter).await? {
            let state = SprintState::from_literal(&literal)
                .ok_or_else(|| mapping::unknown_literal(TABLE, "state", &literal))?;
            let of_state = match state {
                SprintState::Planned => &mut counts.planned,
                SprintState::Active => &mut counts.active,
                SprintState::Closed => &mut counts.closed,
            };
            *of_state = total(count)?;
        }
        Ok(counts)
    }
}
