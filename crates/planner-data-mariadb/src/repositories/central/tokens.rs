//! `TokenRepository`: `planner`.`tokens` (R C U). A token is read with its grants; `create`
//! and `update` write only the `tokens` row.

use std::collections::HashMap;
use std::fmt::Write as _;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{ITokenRepository, TokenFilter};
use planner_domain::entities::{NewToken, Token, TokenGrant};
use planner_domain::ids::{TokenId, UserId};
use planner_domain::values::{CliDeviceId, TokenSecretHash};

use super::mapping::{self, bytes, datetime, flag, stored};
use super::{Tx, token_grants};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::pool::RuntimePool;
use crate::repositories::base::central::token_grants::Row as GrantRow;
use crate::repositories::base::central::tokens::{self as base, Key, NewRef, Row, RowRef};
use crate::validation::{self, Value, central::TOKENS};

/// The MariaDB repository of `planner`.`tokens`.
#[derive(Debug, Clone)]
pub struct TokenRepository {
    pool: RuntimePool,
}

impl TokenRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
fn key(id: TokenId) -> Key {
    Key { id: id.get() }
}

/// The token id of a stored `MEDIUMINT` value.
fn token_id(id: u32) -> Result<TokenId, DataError> {
    stored(TOKENS.table, "id", TokenId::new(id))
}

/// The token stored in `row`, with its `grants` (LA8, DM4).
fn entity(row: &Row, grants: Vec<TokenGrant>) -> Result<Token, DataError> {
    let t = TOKENS.table;
    Ok(Token::restore(
        token_id(row.id)?,
        stored(t, "user_id", UserId::new(row.user_id))?,
        TokenSecretHash::new(bytes(t, "secret_hash", &row.secret_hash)?),
        stored(t, "deviceid", CliDeviceId::new(&row.deviceid))?,
        datetime(t, "issueddt", row.issueddt)?,
        datetime(t, "expiresdt", row.expiresdt)?,
        flag(t, "revoked", row.revoked)?,
        grants,
    ))
}

/// The base filter of `filter`.
fn filter(filter: &TokenFilter) -> base::Filter {
    base::Filter {
        user: filter.user.map(UserId::get),
    }
}

/// The grants of the tokens `ids`, by token, each in ascending project id. One statement for
/// any number of tokens: `query!` takes a fixed SQL text (DA3), so the ids travel as one JSON
/// array parameter read by `JSON_TABLE`.
async fn grants_of_many(
    tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    ids: &[u32],
) -> Result<HashMap<u32, Vec<TokenGrant>>, DataError> {
    let mut grants: HashMap<u32, Vec<TokenGrant>> = HashMap::new();
    if ids.is_empty() {
        return Ok(grants);
    }
    let mut json = String::with_capacity(ids.len() * 9 + 2);
    json.push('[');
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        // Writing to a `String` cannot fail.
        let _ = write!(json, "{id}");
    }
    json.push(']');
    let query = sqlx::query_as!(
        GrantRow,
        "SELECT g.`token_id` AS `token_id: u32`, g.`project_id`, g.`level` FROM `planner`.`token_grants` AS g \
         WHERE g.`token_id` IN (SELECT j.`id` FROM JSON_TABLE(?, '$[*]' \
           COLUMNS (`id` MEDIUMINT UNSIGNED PATH '$' ERROR ON EMPTY ERROR ON ERROR)) AS j) \
         ORDER BY g.`token_id` ASC, g.`project_id` ASC",
        json
    );
    for row in run!(query, tx, pool, fetch_all)? {
        grants
            .entry(row.token_id)
            .or_default()
            .push(token_grants::entity(&row)?);
    }
    Ok(grants)
}

/// The tokens stored in `rows`, each with its grants read in `tx` (or autocommit).
async fn entities(
    tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    rows: &[Row],
) -> Result<Vec<Token>, DataError> {
    let ids: Vec<u32> = rows.iter().map(|row| row.id).collect();
    let mut grants = grants_of_many(tx, pool, &ids).await?;
    rows.iter()
        .map(|row| entity(row, grants.remove(&row.id).unwrap_or_default()))
        .collect()
}

/// The token stored in `row`, if any, with its grants.
async fn optional_entity(
    tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    row: Option<Row>,
) -> Result<Option<Token>, DataError> {
    match row {
        Some(row) => {
            let grants = token_grants::by_token(tx, pool, row.id).await?;
            entity(&row, grants).map(Some)
        }
        None => Ok(None),
    }
}

/// Revokes the tokens of `user` not yet revoked, in `tx`, and returns their ids in ascending
/// order. The locking read covers exactly the rows and the `ix_tokens_user` gaps the `UPDATE`
/// locks, so the ids returned are those it changes.
async fn revoke_all(tx: &mut Tx<'_>, user: u32) -> Result<Vec<TokenId>, DataError> {
    let ids = sqlx::query_scalar!(
        "SELECT t.`id` AS `id: u32` FROM `planner`.`tokens` AS t \
         WHERE t.`user_id` = ? AND t.`revoked` = 0 ORDER BY t.`id` ASC FOR UPDATE",
        user
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(map_error)?;
    if !ids.is_empty() {
        sqlx::query!(
            "UPDATE `planner`.`tokens` SET `revoked` = 1 WHERE `user_id` = ? AND `revoked` = 0",
            user
        )
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    }
    ids.into_iter().map(token_id).collect()
}

impl TokenRepository {
    /// The token `id` with its grants, both read in `tx`.
    async fn get_in(&self, tx: &mut Tx<'_>, id: TokenId) -> Result<Option<Token>, DataError> {
        let row = base::get(Some(&mut *tx), &self.pool, key(id)).await?;
        optional_entity(Some(tx), &self.pool, row).await
    }

    /// The token whose `secret_hash` is `hash` (already validated), with its grants, both read
    /// in `tx`.
    async fn find_in(&self, tx: &mut Tx<'_>, hash: &[u8]) -> Result<Option<Token>, DataError> {
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`user_id` AS `user_id: u32`, t.`secret_hash`, t.`deviceid`, t.`issueddt`, \
             t.`expiresdt`, t.`revoked` FROM `planner`.`tokens` AS t \
             WHERE t.`secret_hash` = ?",
            hash
        );
        let row = query.fetch_optional(&mut **tx).await.map_err(map_error)?;
        optional_entity(Some(tx), &self.pool, row).await
    }

    /// A page of tokens with their grants, all read in `tx`.
    async fn list_in(
        &self,
        tx: &mut Tx<'_>,
        filter: &TokenFilter,
        page: &PageRequest<TokenId>,
    ) -> Result<Page<Token, TokenId>, DataError> {
        let request = mapping::request(page, |id| key(*id));
        let rows = base::list(Some(&mut *tx), &self.pool, &self::filter(filter), &request).await?;
        Ok(Page {
            items: entities(Some(tx), &self.pool, &rows.items).await?,
            next: rows.next.map(|k| token_id(k.id)).transpose()?,
        })
    }
}

impl IRepository for TokenRepository {
    type Scope = CentralScope;
    type Id = TokenId;
    type Entity = Token;
    type Filter = TokenFilter;
}

impl IReadRepository<MariaDb> for TokenRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &TokenId,
    ) -> Result<Option<Token>, DataError> {
        // Without a caller transaction, the token and its grants are read in one read-only
        // transaction, so the two reads see the same snapshot.
        if let Some(tx) = tx {
            self.get_in(tx, *id).await
        } else {
            let mut ro = self.pool.begin_read_only().await?;
            let token = self.get_in(&mut ro, *id).await?;
            ro.commit().await.map_err(map_error)?;
            Ok(token)
        }
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &TokenId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &TokenFilter,
        page: &PageRequest<TokenId>,
    ) -> Result<Page<Token, TokenId>, DataError> {
        // As `get`: one read-only transaction when the caller has none. The page is checked
        // first, so a refused `limit` issues no statement (LA19, R1).
        validation::check_limit(&TOKENS, page.limit)?;
        if let Some(tx) = tx {
            self.list_in(tx, filter, page).await
        } else {
            let mut ro = self.pool.begin_read_only().await?;
            let tokens = self.list_in(&mut ro, filter, page).await?;
            ro.commit().await.map_err(map_error)?;
            Ok(tokens)
        }
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &TokenId,
        mode: LockMode,
    ) -> Result<Option<Token>, DataError> {
        // The grants are fixed at issue (FR-AUTH-007), so they are read without a lock.
        let row = base::get_locked(tx, key(*id), mode).await?;
        optional_entity(Some(tx), &self.pool, row).await
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        filter: &TokenFilter,
        mode: LockMode,
    ) -> Result<Vec<Token>, DataError> {
        let rows = base::list_locked(tx, &self::filter(filter), mode).await?;
        entities(Some(tx), &self.pool, &rows).await
    }
}

impl ICreateRepository<MariaDb> for TokenRepository {
    type New = NewToken;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewToken,
    ) -> Result<TokenId, DataError> {
        let row = NewRef {
            user_id: new.user().get(),
            secret_hash: new.secret_hash().as_bytes(),
            deviceid: new.deviceid().as_str(),
            issueddt: new.issueddt().get(),
            expiresdt: new.expiresdt().get(),
            revoked: u8::from(new.revoked()),
        };
        token_id(base::create(tx, &self.pool, &row).await?)
    }
}

impl IUpdateRepository<MariaDb> for TokenRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &Token,
    ) -> Result<bool, DataError> {
        let row = RowRef {
            id: entity.id.get(),
            user_id: entity.user().get(),
            secret_hash: entity.secret_hash().as_bytes(),
            deviceid: entity.deviceid().as_str(),
            issueddt: entity.issueddt().get(),
            expiresdt: entity.expiresdt().get(),
            revoked: u8::from(entity.revoked()),
        };
        base::update(tx, &self.pool, &row).await
    }
}

impl ITokenRepository<MariaDb> for TokenRepository {
    async fn find_by_secret_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        secret_hash: &TokenSecretHash,
    ) -> Result<Option<Token>, DataError> {
        let hash = secret_hash.as_bytes().as_slice();
        validation::check(&TOKENS, "secret_hash", Value::Bytes(hash))?;
        // As `get`: the token and its grants in one read-only transaction when the caller has
        // none; the hash is checked first, so a refused input issues no statement (LA19).
        if let Some(tx) = tx {
            self.find_in(tx, hash).await
        } else {
            let mut ro = self.pool.begin_read_only().await?;
            let token = self.find_in(&mut ro, hash).await?;
            ro.commit().await.map_err(map_error)?;
            Ok(token)
        }
    }

    async fn revoke_all_of_user(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
    ) -> Result<Vec<TokenId>, DataError> {
        validation::check(&TOKENS, "user_id", Value::Unsigned(user.get().into()))?;
        revoke_all(tx, user.get()).await
    }
}
