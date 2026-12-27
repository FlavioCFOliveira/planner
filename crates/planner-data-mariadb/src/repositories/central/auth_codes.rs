//! `AuthCodeRepository`: `planner`.`auth_codes` (R C U D; D29). A login code is keyed by its
//! SHA-256, supplied by the business layer (DM3; security.md, Consent, Code exchange).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{AuthCodeFilter, IAuthCodeRepository};
use planner_domain::entities::{AuthCode, NewAuthCode};
use planner_domain::enums::TokenKind;
use planner_domain::ids::{TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, CredentialHash, PkceChallenge, RedirectTarget};

use super::Tx;
use super::mapping::{self, bytes, datetime, flag, known, stored};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::central::auth_codes::{self as base, Key, Row, RowRef};
use crate::validation::{self, Value, central::AUTH_CODES};

/// The MariaDB repository of `planner`.`auth_codes`.
#[derive(Debug, Clone)]
pub struct AuthCodeRepository {
    pool: RuntimePool,
}

impl AuthCodeRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `hash`.
fn key(hash: &CredentialHash) -> Key {
    Key {
        code_hash: hash.as_bytes().to_vec(),
    }
}

/// The code hash of a stored `code_hash`.
fn code_hash(value: &[u8]) -> Result<CredentialHash, DataError> {
    bytes(AUTH_CODES.table, "code_hash", value).map(CredentialHash::new)
}

/// The login code stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<AuthCode, DataError> {
    let t = AUTH_CODES.table;
    Ok(AuthCode::restore(
        code_hash(&row.code_hash)?,
        stored(t, "user_id", UserId::new(row.user_id))?,
        known(t, "kind", TokenKind::from_db_str(&row.kind))?,
        stored(t, "deviceid", CliDeviceId::new(&row.deviceid))?,
        stored(t, "code_challenge", PkceChallenge::new(&row.code_challenge))?,
        known(
            t,
            "redirect_port",
            RedirectTarget::from_port(row.redirect_port),
        )?,
        datetime(t, "createddt", row.createddt)?,
        datetime(t, "expiresdt", row.expiresdt)?,
        flag(t, "used", row.used)?,
        row.token_id
            .map(|id| stored(t, "token_id", TokenId::new(id)))
            .transpose()?,
    ))
}

/// The row of `code`, to write.
fn row_ref(code: &AuthCode) -> RowRef<'_> {
    RowRef {
        code_hash: code.code_hash().as_bytes(),
        user_id: code.user().get(),
        kind: code.kind().as_db_str(),
        deviceid: code.deviceid().as_str(),
        code_challenge: code.challenge().as_str(),
        redirect_port: code.redirect().port(),
        createddt: code.createddt().get(),
        expiresdt: code.expiresdt().get(),
        used: u8::from(code.used()),
        token_id: code.token().map(TokenId::get),
    }
}

/// The base filter of `filter`.
fn filter(filter: &AuthCodeFilter) -> base::Filter {
    base::Filter {
        user: filter.user.map(UserId::get),
    }
}

impl IRepository for AuthCodeRepository {
    type Scope = CentralScope;
    type Id = CredentialHash;
    type Entity = AuthCode;
    type Filter = AuthCodeFilter;
}

impl IReadRepository<MariaDb> for AuthCodeRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &CredentialHash,
    ) -> Result<Option<AuthCode>, DataError> {
        base::get(tx, &self.pool, &key(id))
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &CredentialHash,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, &key(id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &AuthCodeFilter,
        page: &PageRequest,
    ) -> Result<Page<AuthCode>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &AuthCodeFilter,
    ) -> Result<Vec<AuthCode>, DataError> {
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
        id: &CredentialHash,
        mode: LockMode,
    ) -> Result<Option<AuthCode>, DataError> {
        base::get_locked(tx, &key(id), mode)
            .await?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        filter: &AuthCodeFilter,
        mode: LockMode,
    ) -> Result<Vec<AuthCode>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for AuthCodeRepository {
    type New = NewAuthCode;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewAuthCode,
    ) -> Result<CredentialHash, DataError> {
        let row = RowRef {
            code_hash: new.code_hash().as_bytes(),
            user_id: new.user().get(),
            kind: new.kind().as_db_str(),
            deviceid: new.deviceid().as_str(),
            code_challenge: new.challenge().as_str(),
            redirect_port: new.redirect().port(),
            createddt: new.createddt().get(),
            expiresdt: new.expiresdt().get(),
            used: 0,
            token_id: None,
        };
        base::create(tx, &self.pool, &row).await?;
        Ok(*new.code_hash())
    }
}

impl IUpdateRepository<MariaDb> for AuthCodeRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &AuthCode,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, &row_ref(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for AuthCodeRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &CredentialHash,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, &key(id)).await
    }
}

impl IAuthCodeRepository<MariaDb> for AuthCodeRepository {
    async fn delete_expired(
        &self,
        tx: Option<&mut Tx<'_>>,
        now: UtcDateTime,
    ) -> Result<u64, DataError> {
        validation::check(&AUTH_CODES, "expiresdt", Value::DateTime(now.get()))?;
        // `ix_auth_codes_expires` serves the purge (database-schema.md, Index coverage).
        let query = sqlx::query!(
            "DELETE FROM `planner`.`auth_codes` WHERE `expiresdt` <= ?",
            now.get()
        );
        Ok(run!(query, tx, self.pool, execute)?.rows_affected())
    }
}
