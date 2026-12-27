//! `ProjectSettingsRepository`: `planner_<project>`.`project_settings` (R U).
//!
//! The table has the single row `id = 1` (`ck_project_settings_single`), written by
//! provisioning; `Id` is `()`, which names that row. `get_locked` with
//! [`LockMode::Exclusive`] on it is the per-project serialisation point of link insertion
//! (FR-WI-023, data-integrity-and-concurrency.md Rule enforcement).

use planner_data::capabilities::{IReadRepository, IRepository, IUpdateRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IProjectSettingsRepository, ProjectSettingsFilter};
use planner_domain::entities::ProjectSettings;
use planner_domain::values::{LongText, ProjectName};

use super::mapping::{self, Tx};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::project_settings as base;

/// The key of the single row.
const KEY: base::Key = base::Key { id: 1 };

/// The MariaDB `IProjectSettingsRepository` (LA2).
#[derive(Debug, Clone)]
pub struct ProjectSettingsRepository {
    pool: RuntimePool,
}

impl ProjectSettingsRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<ProjectSettings, DataError> {
    Ok(ProjectSettings {
        desc: row
            .description
            .as_deref()
            .map(LongText::new)
            .transpose()
            .map_err(mapping::corrupt)?,
    })
}

impl IRepository for ProjectSettingsRepository {
    type Scope = ProjectName;
    type Id = ();
    type Entity = ProjectSettings;
    type Filter = ProjectSettingsFilter;
}

impl IReadRepository<MariaDb> for ProjectSettingsRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _id: &(),
    ) -> Result<Option<ProjectSettings>, DataError> {
        base::get(tx, &self.pool, scope, KEY)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _id: &(),
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, KEY).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &ProjectSettingsFilter,
        page: &PageRequest,
    ) -> Result<Page<ProjectSettings>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &base::Filter, page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &ProjectSettingsFilter,
    ) -> Result<Vec<ProjectSettings>, DataError> {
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
        _id: &(),
        mode: LockMode,
    ) -> Result<Option<ProjectSettings>, DataError> {
        base::get_locked(tx, scope, KEY, mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        _filter: &ProjectSettingsFilter,
        mode: LockMode,
    ) -> Result<Vec<ProjectSettings>, DataError> {
        base::list_locked(tx, scope, &base::Filter, mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl IUpdateRepository<MariaDb> for ProjectSettingsRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &ProjectSettings,
    ) -> Result<bool, DataError> {
        let row = base::RowRef {
            id: KEY.id,
            description: entity.desc.as_ref().map(LongText::as_str),
        };
        base::update(tx, &self.pool, scope, &row).await
    }
}

impl IProjectSettingsRepository<MariaDb> for ProjectSettingsRepository {}
