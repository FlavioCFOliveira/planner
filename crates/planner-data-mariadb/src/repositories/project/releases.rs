//! `ReleaseRepository`: `planner_<project>`.`releases` (R C U D).
//!
//! Dates are compared and computed by the business layer (R6): no SQL here reads the server
//! clock.

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{IReleaseRepository, ReleaseCounts, ReleaseFilter};
use planner_domain::entities::{NewRelease, Release};
use planner_domain::enums::ReleaseState;
use planner_domain::ids::ReleaseId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200, ProjectName};

use super::mapping::{self, Tx};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::releases as base;
use crate::repositories::base::total;

/// The MariaDB `IReleaseRepository` (LA2).
#[derive(Debug, Clone)]
pub struct ReleaseRepository {
    pool: RuntimePool,
}

impl ReleaseRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<Release, DataError> {
    Ok(Release::restore(
        ReleaseId::new(row.id),
        Name200::new(&row.name).map_err(mapping::corrupt)?,
        row.description
            .as_deref()
            .map(LongText::new)
            .transpose()
            .map_err(mapping::corrupt)?,
        row.plandt.map(mapping::date),
        row.releaseddt.map(mapping::date),
    ))
}

const fn key(id: ReleaseId) -> base::Key {
    base::Key { id: id.get() }
}

fn row(release: &Release) -> base::RowRef<'_> {
    base::RowRef {
        id: release.id.get(),
        name: release.name().as_str(),
        description: release.desc().map(LongText::as_str),
        plandt: release.plandt().map(UtcDate::get),
        releaseddt: release.releaseddt().map(UtcDate::get),
    }
}

fn new_row(new: &NewRelease) -> base::NewRef<'_> {
    base::NewRef {
        name: new.name().as_str(),
        description: new.desc().map(LongText::as_str),
        plandt: new.plandt().map(UtcDate::get),
        releaseddt: new.releaseddt().map(UtcDate::get),
    }
}

/// The base filter of `filter`, `pattern` being the pattern of its search.
fn filter<'a>(filter: &ReleaseFilter, pattern: Option<&'a str>) -> base::Filter<'a> {
    base::Filter {
        released: filter.state.is_some_and(ReleaseState::has_releaseddt),
        unreleased: filter.state.is_some_and(|state| !state.has_releaseddt()),
        id: match filter.search {
            Some(NameSearch::Id(id)) => Some(id.get()),
            _ => None,
        },
        name: pattern,
        nothing: matches!(filter.search, Some(NameSearch::Nothing)),
    }
}

impl IRepository for ReleaseRepository {
    type Scope = ProjectName;
    type Id = ReleaseId;
    type Entity = Release;
    type Filter = ReleaseFilter;
}

impl IReadRepository<MariaDb> for ReleaseRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &ReleaseId,
    ) -> Result<Option<Release>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &ReleaseId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &ReleaseFilter,
        page: &PageRequest,
    ) -> Result<Page<Release>, DataError> {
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
        filter: &ReleaseFilter,
    ) -> Result<Vec<Release>, DataError> {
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
        id: &ReleaseId,
        mode: LockMode,
    ) -> Result<Option<Release>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &ReleaseFilter,
        mode: LockMode,
    ) -> Result<Vec<Release>, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        base::list_locked(tx, scope, &self::filter(filter, pattern.as_deref()), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for ReleaseRepository {
    type New = NewRelease;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewRelease,
    ) -> Result<ReleaseId, DataError> {
        let id = base::create(tx, &self.pool, scope, &new_row(new)).await?;
        Ok(ReleaseId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for ReleaseRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Release,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for ReleaseRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &ReleaseId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IReleaseRepository<MariaDb> for ReleaseRepository {
    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &ReleaseFilter,
    ) -> Result<ReleaseCounts, DataError> {
        let pattern = mapping::name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        let mut counts = ReleaseCounts::default();
        for (has_releaseddt, count) in
            base::count_by_state(tx, &self.pool, project, &filter).await?
        {
            let of_state = if has_releaseddt {
                &mut counts.released
            } else {
                &mut counts.unreleased
            };
            *of_state = total(count)?;
        }
        Ok(counts)
    }
}
