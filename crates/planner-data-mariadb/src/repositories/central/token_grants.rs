//! `TokenGrantRepository`: `planner`.`token_grants` (R C).

use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository, IRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{ITokenGrantRepository, TokenGrantFilter};
use planner_domain::entities::{NewTokenGrant, TokenGrant, TokenGrantKey};
use planner_domain::enums::TokenLevel;
use planner_domain::ids::{ProjectId, TokenId};

use super::Tx;
use super::mapping::{self, known, stored};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::central::token_grants::{self as base, Key, Row, RowRef};
use crate::validation::{self, Value, central::TOKEN_GRANTS};

/// The MariaDB repository of `planner`.`token_grants`.
#[derive(Debug, Clone)]
pub struct TokenGrantRepository {
    pool: RuntimePool,
}

impl TokenGrantRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `key`.
fn key(key: TokenGrantKey) -> Key {
    Key {
        token_id: key.token.get(),
        project_id: key.project.get(),
    }
}

/// The token id of a stored `token_id`.
pub(super) fn token_id(id: u32) -> Result<TokenId, DataError> {
    stored(TOKEN_GRANTS.table, "token_id", TokenId::new(id))
}

/// The grant stored in `row` (LA8, DM4); its token is `row.token_id`.
pub(super) fn entity(row: &Row) -> Result<TokenGrant, DataError> {
    Ok(TokenGrant {
        project: ProjectId::new(row.project_id),
        level: known(
            TOKEN_GRANTS.table,
            "level",
            TokenLevel::from_db_str(&row.level),
        )?,
    })
}

/// The grants of the token `token`, in ascending project id.
pub(super) async fn by_token(
    tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    token: u32,
) -> Result<Vec<TokenGrant>, DataError> {
    let query = sqlx::query_as!(
        Row,
        "SELECT g.`token_id` AS `token_id: u32`, g.`project_id`, g.`level` FROM `planner`.`token_grants` AS g \
         WHERE g.`token_id` = ? ORDER BY g.`project_id` ASC",
        token
    );
    run!(query, tx, pool, fetch_all)?
        .iter()
        .map(entity)
        .collect()
}

/// The domain key of a row key.
fn domain_key(key: Key) -> Result<TokenGrantKey, DataError> {
    Ok(TokenGrantKey {
        token: token_id(key.token_id)?,
        project: ProjectId::new(key.project_id),
    })
}

/// The base filter of `filter`.
fn filter(filter: &TokenGrantFilter) -> base::Filter {
    base::Filter {
        token: filter.token.get(),
    }
}

impl IRepository for TokenGrantRepository {
    type Scope = CentralScope;
    type Id = TokenGrantKey;
    type Entity = TokenGrant;
    type Filter = TokenGrantFilter;
}

impl IReadRepository<MariaDb> for TokenGrantRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &TokenGrantKey,
    ) -> Result<Option<TokenGrant>, DataError> {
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
        id: &TokenGrantKey,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &TokenGrantFilter,
        page: &PageRequest<TokenGrantKey>,
    ) -> Result<Page<TokenGrant, TokenGrantKey>, DataError> {
        let request = mapping::request(page, |id| key(*id));
        let rows = base::list(tx, &self.pool, &self::filter(filter), &request).await?;
        mapping::page(rows, |row| entity(&row), domain_key)
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &TokenGrantKey,
        mode: LockMode,
    ) -> Result<Option<TokenGrant>, DataError> {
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
        filter: &TokenGrantFilter,
        mode: LockMode,
    ) -> Result<Vec<TokenGrant>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for TokenGrantRepository {
    type New = NewTokenGrant;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewTokenGrant,
    ) -> Result<TokenGrantKey, DataError> {
        let row = RowRef {
            token_id: new.token().get(),
            project_id: new.project().get(),
            level: new.level().as_db_str(),
        };
        base::create(tx, &self.pool, &row).await?;
        Ok(TokenGrantKey {
            token: new.token(),
            project: new.project(),
        })
    }
}

impl ITokenGrantRepository<MariaDb> for TokenGrantRepository {
    async fn list_by_token(
        &self,
        tx: Option<&mut Tx<'_>>,
        token: TokenId,
    ) -> Result<Vec<TokenGrant>, DataError> {
        validation::check(
            &TOKEN_GRANTS,
            "token_id",
            Value::Unsigned(token.get().into()),
        )?;
        by_token(tx, &self.pool, token.get()).await
    }

    async fn list_tokens_on_project(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
    ) -> Result<Vec<TokenId>, DataError> {
        validation::check(
            &TOKEN_GRANTS,
            "project_id",
            Value::Unsigned(project.get().into()),
        )?;
        let query = sqlx::query_scalar!(
            "SELECT g.`token_id` AS `token_id: u32` \
             FROM `planner`.`token_grants` AS g \
             WHERE g.`project_id` = ? ORDER BY g.`token_id` ASC",
            project.get()
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(token_id)
            .collect()
    }

    async fn lock_tokens_on_project(
        &self,
        tx: &mut Tx<'_>,
        project: ProjectId,
        mode: LockMode,
    ) -> Result<Vec<TokenId>, DataError> {
        validation::check(
            &TOKEN_GRANTS,
            "project_id",
            Value::Unsigned(project.get().into()),
        )?;
        // `ix_token_grants_project`, whose entries carry the primary key; the locking read reads
        // the latest version of the grants, not the transaction's snapshot (L7, [S95]).
        let ids = match mode {
            LockMode::Exclusive => {
                sqlx::query_scalar!(
                    "SELECT g.`token_id` AS `token_id: u32` \
                     FROM `planner`.`token_grants` AS g \
                     WHERE g.`project_id` = ? ORDER BY g.`token_id` ASC FOR UPDATE",
                    project.get()
                )
                .fetch_all(&mut **tx)
                .await
            }
            LockMode::Shared => {
                sqlx::query_scalar!(
                    "SELECT g.`token_id` AS `token_id: u32` \
                     FROM `planner`.`token_grants` AS g \
                     WHERE g.`project_id` = ? ORDER BY g.`token_id` ASC LOCK IN SHARE MODE",
                    project.get()
                )
                .fetch_all(&mut **tx)
                .await
            }
        }
        .map_err(crate::error_map::map_error)?;
        ids.into_iter().map(token_id).collect()
    }
}
