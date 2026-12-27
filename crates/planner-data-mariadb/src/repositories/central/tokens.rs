//! `TokenRepository`: `planner`.`tokens` (R C U). A token carries no grant (D29); `create`
//! and `update` write only the `tokens` row.

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::repositories::{ITokenRepository, TokenFilter};
use planner_domain::entities::{NewToken, Token};
use planner_domain::enums::TokenKind;
use planner_domain::ids::{TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, CredentialHash};

use super::Tx;
use super::mapping::{self, bytes, datetime, flag, known, stored};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::pool::RuntimePool;
use crate::repositories::base::central::tokens::{self as base, Key, NewRef, Row, RowRef};
use crate::repositories::base::{in_snapshot, known_total, total};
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

/// The token stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<Token, DataError> {
    let t = TOKENS.table;
    Ok(Token::restore(
        token_id(row.id)?,
        stored(t, "user_id", UserId::new(row.user_id))?,
        known(t, "kind", TokenKind::from_db_str(&row.kind))?,
        stored(t, "deviceid", CliDeviceId::new(&row.deviceid))?,
        CredentialHash::new(bytes(t, "access_hash", &row.access_hash)?),
        datetime(t, "access_expiresdt", row.access_expiresdt)?,
        datetime(t, "issueddt", row.issueddt)?,
        datetime(t, "refresheddt", row.refresheddt)?,
        datetime(t, "expiresdt", row.expiresdt)?,
        flag(t, "revoked", row.revoked)?,
    ))
}

/// The tokens stored in `rows`.
fn entities(rows: &[Row]) -> Result<Vec<Token>, DataError> {
    rows.iter().map(entity).collect()
}

/// The row of `token`, to write.
fn row_ref(token: &Token) -> RowRef<'_> {
    RowRef {
        id: token.id.get(),
        user_id: token.user().get(),
        kind: token.kind().as_db_str(),
        access_hash: token.access_hash().as_bytes(),
        access_expiresdt: token.access_expiresdt().get(),
        deviceid: token.deviceid().as_str(),
        issueddt: token.issueddt().get(),
        refresheddt: token.refresheddt().get(),
        expiresdt: token.expiresdt().get(),
        revoked: u8::from(token.revoked()),
    }
}

/// The base filter of `filter`.
fn filter(filter: &TokenFilter) -> base::Filter {
    base::Filter {
        user: filter.user.map(UserId::get),
    }
}

/// Revokes the tokens of `user` not yet revoked, in `tx`, and returns their ids and devices in
/// ascending id. The locking read covers exactly the rows and the `ix_tokens_user` gaps the
/// `UPDATE` locks, so the tokens returned are those it changes.
async fn revoke_all(tx: &mut Tx<'_>, user: u32) -> Result<Vec<(TokenId, CliDeviceId)>, DataError> {
    let rows = sqlx::query!(
        "SELECT t.`id` AS `id: u32`, t.`deviceid` FROM `planner`.`tokens` AS t \
         WHERE t.`user_id` = ? AND t.`revoked` = 0 ORDER BY t.`id` ASC FOR UPDATE",
        user
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(map_error)?;
    if !rows.is_empty() {
        sqlx::query!(
            "UPDATE `planner`.`tokens` SET `revoked` = 1 WHERE `user_id` = ? AND `revoked` = 0",
            user
        )
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    }
    rows.into_iter()
        .map(|row| {
            Ok((
                token_id(row.id)?,
                stored(TOKENS.table, "deviceid", CliDeviceId::new(&row.deviceid))?,
            ))
        })
        .collect()
}

/// The statements of `list_active_of_user` (R1): the interval, then the count unless the interval
/// gives the total.
async fn active_of_user(
    tx: &mut Tx<'_>,
    user: UserId,
    now: UtcDateTime,
    page: &PageRequest,
) -> Result<Page<Token>, DataError> {
    let rows = match page.order {
        Order::Asc => {
            sqlx::query_as!(
                Row,
                "SELECT t.`id` AS `id: u32`, t.`user_id` AS `user_id: u32`, t.`kind`, \
                 t.`access_hash`, t.`access_expiresdt`, t.`deviceid`, t.`issueddt`, \
                 t.`refresheddt`, t.`expiresdt`, t.`revoked` FROM `planner`.`tokens` AS t \
                 WHERE t.`user_id` = ? AND t.`revoked` = 0 AND t.`expiresdt` > ? \
                 ORDER BY t.`id` ASC LIMIT ? OFFSET ?",
                user.get(),
                now.get(),
                page.limit,
                page.offset
            )
            .fetch_all(&mut **tx)
            .await
        }
        Order::Desc => {
            sqlx::query_as!(
                Row,
                "SELECT t.`id` AS `id: u32`, t.`user_id` AS `user_id: u32`, t.`kind`, \
                 t.`access_hash`, t.`access_expiresdt`, t.`deviceid`, t.`issueddt`, \
                 t.`refresheddt`, t.`expiresdt`, t.`revoked` FROM `planner`.`tokens` AS t \
                 WHERE t.`user_id` = ? AND t.`revoked` = 0 AND t.`expiresdt` > ? \
                 ORDER BY t.`id` DESC LIMIT ? OFFSET ?",
                user.get(),
                now.get(),
                page.limit,
                page.offset
            )
            .fetch_all(&mut **tx)
            .await
        }
    }
    .map_err(map_error)?;
    let count = if let Some(count) = known_total(page, rows.len()) {
        count
    } else {
        sqlx::query_scalar!(
            "SELECT CAST(COUNT(*) AS UNSIGNED) AS `total!: u64` FROM `planner`.`tokens` AS t \
             WHERE t.`user_id` = ? AND t.`revoked` = 0 AND t.`expiresdt` > ?",
            user.get(),
            now.get()
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(map_error)?
    };
    Ok(Page {
        items: entities(&rows)?,
        total: total(count)?,
    })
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
        id: &TokenId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &TokenFilter,
        page: &PageRequest,
    ) -> Result<Page<Token>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &TokenFilter,
    ) -> Result<Vec<Token>, DataError> {
        entities(&base::list_all(tx, &self.pool, &self::filter(filter)).await?)
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &TokenId,
        mode: LockMode,
    ) -> Result<Option<Token>, DataError> {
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
        filter: &TokenFilter,
        mode: LockMode,
    ) -> Result<Vec<Token>, DataError> {
        entities(&base::list_locked(tx, &self::filter(filter), mode).await?)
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
            kind: new.kind().as_db_str(),
            access_hash: new.access_hash().as_bytes(),
            access_expiresdt: new.access_expiresdt().get(),
            deviceid: new.deviceid().as_str(),
            issueddt: new.issueddt().get(),
            refresheddt: new.refresheddt().get(),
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
        base::update(tx, &self.pool, &row_ref(entity)).await
    }
}

impl ITokenRepository<MariaDb> for TokenRepository {
    async fn find_by_access_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        access_hash: &CredentialHash,
    ) -> Result<Option<Token>, DataError> {
        let hash = access_hash.as_bytes().as_slice();
        validation::check(&TOKENS, "access_hash", Value::Bytes(hash))?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`user_id` AS `user_id: u32`, t.`kind`, \
             t.`access_hash`, t.`access_expiresdt`, t.`deviceid`, t.`issueddt`, \
             t.`refresheddt`, t.`expiresdt`, t.`revoked` FROM `planner`.`tokens` AS t \
             WHERE t.`access_hash` = ?",
            hash
        );
        run!(query, tx, self.pool, fetch_optional)?
            .as_ref()
            .map(entity)
            .transpose()
    }

    async fn list_active_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
        now: UtcDateTime,
        page: &PageRequest,
    ) -> Result<Page<Token>, DataError> {
        validation::check_limit(&TOKENS, page.limit)?;
        validation::check(&TOKENS, "user_id", Value::Unsigned(user.get().into()))?;
        validation::check(&TOKENS, "expiresdt", Value::DateTime(now.get()))?;
        in_snapshot!(tx, self.pool, |tx| {
            active_of_user(tx, user, now, page).await
        })
    }

    async fn lock_active_logins_on_device(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
        deviceid: &CliDeviceId,
        now: UtcDateTime,
    ) -> Result<Vec<Token>, DataError> {
        validation::check(&TOKENS, "user_id", Value::Unsigned(user.get().into()))?;
        validation::check(&TOKENS, "deviceid", Value::Text(deviceid.as_str()))?;
        validation::check(&TOKENS, "expiresdt", Value::DateTime(now.get()))?;
        let rows = sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`user_id` AS `user_id: u32`, t.`kind`, \
             t.`access_hash`, t.`access_expiresdt`, t.`deviceid`, t.`issueddt`, \
             t.`refresheddt`, t.`expiresdt`, t.`revoked` FROM `planner`.`tokens` AS t \
             WHERE t.`user_id` = ? AND t.`kind` = 'login' AND t.`deviceid` = ? \
             AND t.`revoked` = 0 AND t.`expiresdt` > ? ORDER BY t.`id` ASC FOR UPDATE",
            user.get(),
            deviceid.as_str(),
            now.get()
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(map_error)?;
        entities(&rows)
    }

    async fn revoke_all_of_user(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
    ) -> Result<Vec<(TokenId, CliDeviceId)>, DataError> {
        validation::check(&TOKENS, "user_id", Value::Unsigned(user.get().into()))?;
        revoke_all(tx, user.get()).await
    }
}
