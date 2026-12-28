//! `RefreshCredentialRepository`: `planner`.`refresh_credentials` (R C U D; D29). Every refresh
//! credential of a `login` token, current and replaced (security.md, Refresh).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{IRefreshCredentialRepository, RefreshCredentialFilter};
use planner_domain::entities::{NewRefreshCredential, RefreshCredential};
use planner_domain::ids::{RefreshCredentialId, TokenId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::CredentialHash;

use super::Tx;
use super::mapping::{self, bytes, datetime, flag, stored};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::central::refresh_credentials::{
    self as base, Key, NewRef, Row, RowRef,
};
use crate::validation::{self, Value, central::REFRESH_CREDENTIALS};

/// The MariaDB repository of `planner`.`refresh_credentials`.
#[derive(Debug, Clone)]
pub struct RefreshCredentialRepository {
    pool: RuntimePool,
}

impl RefreshCredentialRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
const fn key(id: RefreshCredentialId) -> Key {
    Key { id: id.get() }
}

/// The refresh credential stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<RefreshCredential, DataError> {
    let t = REFRESH_CREDENTIALS.table;
    Ok(RefreshCredential::restore(
        RefreshCredentialId::new(row.id),
        stored(t, "token_id", TokenId::new(row.token_id))?,
        CredentialHash::new(bytes(t, "secret_hash", &row.secret_hash)?),
        datetime(t, "issueddt", row.issueddt)?,
        flag(t, "replaced", row.replaced)?,
    ))
}

/// The row of `credential`, to write.
fn row_ref(credential: &RefreshCredential) -> RowRef<'_> {
    RowRef {
        id: credential.id.get(),
        token_id: credential.token().get(),
        secret_hash: credential.secret_hash().as_bytes(),
        issueddt: credential.issueddt().get(),
        replaced: u8::from(credential.replaced()),
    }
}

/// The base filter of `filter`.
fn filter(filter: &RefreshCredentialFilter) -> base::Filter {
    base::Filter {
        token: filter.token.map(TokenId::get),
    }
}

impl IRepository for RefreshCredentialRepository {
    type Scope = CentralScope;
    type Id = RefreshCredentialId;
    type Entity = RefreshCredential;
    type Filter = RefreshCredentialFilter;
}

impl IReadRepository<MariaDb> for RefreshCredentialRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &RefreshCredentialId,
    ) -> Result<Option<RefreshCredential>, DataError> {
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
        id: &RefreshCredentialId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &RefreshCredentialFilter,
        page: &PageRequest,
    ) -> Result<Page<RefreshCredential>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &RefreshCredentialFilter,
    ) -> Result<Vec<RefreshCredential>, DataError> {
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
        id: &RefreshCredentialId,
        mode: LockMode,
    ) -> Result<Option<RefreshCredential>, DataError> {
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
        filter: &RefreshCredentialFilter,
        mode: LockMode,
    ) -> Result<Vec<RefreshCredential>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for RefreshCredentialRepository {
    type New = NewRefreshCredential;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewRefreshCredential,
    ) -> Result<RefreshCredentialId, DataError> {
        let row = NewRef {
            token_id: new.token().get(),
            secret_hash: new.secret_hash().as_bytes(),
            issueddt: new.issueddt().get(),
            replaced: u8::from(new.replaced()),
        };
        Ok(RefreshCredentialId::new(
            base::create(tx, &self.pool, &row).await?,
        ))
    }
}

impl IUpdateRepository<MariaDb> for RefreshCredentialRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &RefreshCredential,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, &row_ref(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for RefreshCredentialRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &RefreshCredentialId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, key(*id)).await
    }
}

impl IRefreshCredentialRepository<MariaDb> for RefreshCredentialRepository {
    async fn find_by_secret_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        secret_hash: &CredentialHash,
    ) -> Result<Option<RefreshCredential>, DataError> {
        let hash = secret_hash.as_bytes().as_slice();
        validation::check(&REFRESH_CREDENTIALS, "secret_hash", Value::Bytes(hash))?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id`, t.`token_id` AS `token_id: u32`, t.`secret_hash`, t.`issueddt`, \
             t.`replaced` FROM `planner`.`refresh_credentials` AS t WHERE t.`secret_hash` = ?",
            hash
        );
        run!(query, tx, self.pool, fetch_optional)?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn delete_replaced_until(
        &self,
        tx: Option<&mut Tx<'_>>,
        issued_until: UtcDateTime,
    ) -> Result<u64, DataError> {
        validation::check(
            &REFRESH_CREDENTIALS,
            "issueddt",
            Value::DateTime(issued_until.get()),
        )?;
        let query = sqlx::query!(
            "DELETE FROM `planner`.`refresh_credentials` WHERE `replaced` = 1 AND `issueddt` <= ?",
            issued_until.get()
        );
        Ok(run!(query, tx, self.pool, execute)?.rows_affected())
    }
}
