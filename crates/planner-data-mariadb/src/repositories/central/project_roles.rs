//! `ProjectRoleRepository`: `planner`.`project_roles` (R C U D).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IProjectRoleRepository, ProjectRoleFilter};
use planner_domain::entities::{NewProjectRole, ProjectRole};
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, ProjectRoleId, UserId};

use super::Tx;
use super::mapping::{self, known, stored};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::pool::RuntimePool;
use crate::repositories::base::central::project_roles::{self as base, Key, NewRef, Row, RowRef};
use crate::validation::{self, Value, central::PROJECT_ROLES};

/// The MariaDB repository of `planner`.`project_roles`.
#[derive(Debug, Clone)]
pub struct ProjectRoleRepository {
    pool: RuntimePool,
}

impl ProjectRoleRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
fn key(id: ProjectRoleId) -> Key {
    Key { id: id.get() }
}

/// The role id of a stored `MEDIUMINT` value.
fn role_id(id: u32) -> Result<ProjectRoleId, DataError> {
    stored(PROJECT_ROLES.table, "id", ProjectRoleId::new(id))
}

/// The user id of a stored `user_id`.
fn user_id(id: u32) -> Result<UserId, DataError> {
    stored(PROJECT_ROLES.table, "user_id", UserId::new(id))
}

/// The project role stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<ProjectRole, DataError> {
    Ok(ProjectRole::restore(
        role_id(row.id)?,
        ProjectId::new(row.project_id),
        user_id(row.user_id)?,
        known(PROJECT_ROLES.table, "role", Role::from_db_str(&row.role))?,
    ))
}

/// The base filter of `filter`.
fn filter(filter: &ProjectRoleFilter) -> base::Filter {
    base::Filter {
        project: filter.project.map(ProjectId::get),
        user: filter.user.map(UserId::get),
    }
}

/// Checks the (`project_id`, `user_id`) parameters of a lookup by `uq_project_roles` (LA19).
fn check_project_user(project: ProjectId, user: UserId) -> Result<(), DataError> {
    validation::check(
        &PROJECT_ROLES,
        "project_id",
        Value::Unsigned(project.get().into()),
    )?;
    validation::check(
        &PROJECT_ROLES,
        "user_id",
        Value::Unsigned(user.get().into()),
    )
}

impl IRepository for ProjectRoleRepository {
    type Scope = CentralScope;
    type Id = ProjectRoleId;
    type Entity = ProjectRole;
    type Filter = ProjectRoleFilter;
}

impl IReadRepository<MariaDb> for ProjectRoleRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &ProjectRoleId,
    ) -> Result<Option<ProjectRole>, DataError> {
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
        id: &ProjectRoleId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &ProjectRoleFilter,
        page: &PageRequest,
    ) -> Result<Page<ProjectRole>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &ProjectRoleFilter,
    ) -> Result<Vec<ProjectRole>, DataError> {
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
        id: &ProjectRoleId,
        mode: LockMode,
    ) -> Result<Option<ProjectRole>, DataError> {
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
        filter: &ProjectRoleFilter,
        mode: LockMode,
    ) -> Result<Vec<ProjectRole>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for ProjectRoleRepository {
    type New = NewProjectRole;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewProjectRole,
    ) -> Result<ProjectRoleId, DataError> {
        let row = NewRef {
            project_id: new.project().get(),
            user_id: new.user().get(),
            role: new.role().as_db_str(),
        };
        role_id(base::create(tx, &self.pool, &row).await?)
    }
}

impl IUpdateRepository<MariaDb> for ProjectRoleRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &ProjectRole,
    ) -> Result<bool, DataError> {
        let row = RowRef {
            id: entity.id.get(),
            project_id: entity.project().get(),
            user_id: entity.user().get(),
            role: entity.role.as_db_str(),
        };
        base::update(tx, &self.pool, &row).await
    }
}

impl IDeleteRepository<MariaDb> for ProjectRoleRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &ProjectRoleId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, key(*id)).await
    }
}

impl IProjectRoleRepository<MariaDb> for ProjectRoleRepository {
    async fn find_by_project_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
        user: UserId,
    ) -> Result<Option<ProjectRole>, DataError> {
        check_project_user(project, user)?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`project_id`, t.`user_id` AS `user_id: u32`, t.`role` \
             FROM `planner`.`project_roles` AS t \
             WHERE t.`project_id` = ? AND t.`user_id` = ?",
            project.get(),
            user.get()
        );
        run!(query, tx, self.pool, fetch_optional)?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn lock_by_project_user(
        &self,
        tx: &mut Tx<'_>,
        project: ProjectId,
        user: UserId,
        mode: LockMode,
    ) -> Result<Option<ProjectRole>, DataError> {
        check_project_user(project, user)?;
        // `FORCE INDEX` pins the locking read to `uq_project_roles`, so a missing row locks the
        // gap of that index and blocks a concurrent insert of the same pair [S48]; a read
        // through `ix_project_roles_user` would lock other gaps.
        let row = match mode {
            LockMode::Exclusive => {
                sqlx::query_as!(
                    Row,
                    "SELECT t.`id` AS `id: u32`, t.`project_id`, t.`user_id` AS `user_id: u32`, t.`role` \
                     FROM `planner`.`project_roles` AS t FORCE INDEX (`uq_project_roles`) \
                     WHERE t.`project_id` = ? AND t.`user_id` = ? FOR UPDATE",
                    project.get(),
                    user.get()
                )
                .fetch_optional(&mut **tx)
                .await
            }
            LockMode::Shared => {
                sqlx::query_as!(
                    Row,
                    "SELECT t.`id` AS `id: u32`, t.`project_id`, t.`user_id` AS `user_id: u32`, t.`role` \
                     FROM `planner`.`project_roles` AS t FORCE INDEX (`uq_project_roles`) \
                     WHERE t.`project_id` = ? AND t.`user_id` = ? LOCK IN SHARE MODE",
                    project.get(),
                    user.get()
                )
                .fetch_optional(&mut **tx)
                .await
            }
        }
        .map_err(map_error)?;
        row.as_ref().map(entity).transpose()
    }

    async fn list_owners(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
    ) -> Result<Vec<UserId>, DataError> {
        validation::check(
            &PROJECT_ROLES,
            "project_id",
            Value::Unsigned(project.get().into()),
        )?;
        let query = sqlx::query_scalar!(
            "SELECT t.`user_id` AS `user_id: u32` FROM `planner`.`project_roles` AS t \
             WHERE t.`project_id` = ? AND t.`role` = 'owner' ORDER BY t.`user_id` ASC",
            project.get()
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(user_id)
            .collect()
    }

    async fn list_owned_projects(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<Vec<ProjectId>, DataError> {
        validation::check(
            &PROJECT_ROLES,
            "user_id",
            Value::Unsigned(user.get().into()),
        )?;
        let query = sqlx::query_scalar!(
            "SELECT t.`project_id` FROM `planner`.`project_roles` AS t \
             WHERE t.`user_id` = ? AND t.`role` = 'owner' ORDER BY t.`project_id` ASC",
            user.get()
        );
        Ok(run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(ProjectId::new)
            .collect())
    }

    async fn delete_all_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<u64, DataError> {
        validation::check(
            &PROJECT_ROLES,
            "user_id",
            Value::Unsigned(user.get().into()),
        )?;
        let query = sqlx::query!(
            "DELETE FROM `planner`.`project_roles` WHERE `user_id` = ?",
            user.get()
        );
        Ok(run!(query, tx, self.pool, execute)?.rows_affected())
    }
}
