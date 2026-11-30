//! `ReleaseRepository`: `planner_<project>`.`releases` (R C U D).
//!
//! Dates are compared and computed by the business layer (R6): no SQL here reads the server
//! clock.

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::repositories::{IReleaseRepository, ReleaseFilter};
use planner_domain::entities::{NewRelease, Release};
use planner_domain::ids::ReleaseId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200, ProjectName};

use super::mapping::{self, Tx};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::releases as base;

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
        _filter: &ReleaseFilter,
        page: &PageRequest<ReleaseId>,
    ) -> Result<Page<Release, ReleaseId>, DataError> {
        let page = mapping::page_request(page, |id| key(*id));
        let rows = base::list(tx, &self.pool, scope, &base::Filter, &page).await?;
        mapping::page(rows, |row| entity(&row), |k| Ok(ReleaseId::new(k.id)))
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
        _filter: &ReleaseFilter,
        mode: LockMode,
    ) -> Result<Vec<Release>, DataError> {
        base::list_locked(tx, scope, &base::Filter, mode)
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
    async fn list_all(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<Release>, DataError> {
        // Pages of the largest `limit` until a short one: one page for any real project
        // (`releases.id` is `SMALLINT UNSIGNED`).
        let mut items = Vec::new();
        let mut page = PageRequest {
            after: None,
            limit: u16::MAX,
            order: Order::Asc,
        };
        loop {
            let rows =
                base::list(tx.as_deref_mut(), &self.pool, project, &base::Filter, &page).await?;
            for row in &rows.items {
                items.push(entity(row)?);
            }
            match rows.next {
                Some(next) => page.after = Some(next),
                None => return Ok(items),
            }
        }
    }
}
