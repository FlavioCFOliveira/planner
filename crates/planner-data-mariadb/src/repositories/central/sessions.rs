//! `SessionRepository`: `planner`.`sessions` (R C U D).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{ISessionRepository, SessionFilter};
use planner_domain::entities::Session;
use planner_domain::ids::UserId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::SessionIdHash;

use super::mapping::{self, bytes, datetime, stored};
use super::{Tx, reborrow};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::central::sessions::{self as base, Key, Row, RowRef};
use crate::validation::{self, Value, central::SESSIONS};

/// The MariaDB repository of `planner`.`sessions`.
#[derive(Debug, Clone)]
pub struct SessionRepository {
    pool: RuntimePool,
}

impl SessionRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
fn key(id: &SessionIdHash) -> Key {
    Key {
        id_hash: id.as_bytes().to_vec(),
    }
}

/// The session id of a stored `id_hash`.
fn id_hash(value: &[u8]) -> Result<SessionIdHash, DataError> {
    bytes(SESSIONS.table, "id_hash", value).map(SessionIdHash::new)
}

/// The session stored in `row` (LA8, DM4).
fn entity(row: &Row) -> Result<Session, DataError> {
    let t = SESSIONS.table;
    Ok(Session::restore(
        id_hash(&row.id_hash)?,
        stored(t, "user_id", UserId::new(row.user_id))?,
        bytes(t, "csrf_token", &row.csrf_token)?,
        datetime(t, "createddt", row.createddt)?,
        datetime(t, "lastseendt", row.lastseendt)?,
    ))
}

/// The row of `session`, to write.
fn row_ref(session: &Session) -> RowRef<'_> {
    RowRef {
        id_hash: session.id_hash().as_bytes(),
        user_id: session.user().get(),
        csrf_token: session.csrf_token(),
        createddt: session.createddt().get(),
        lastseendt: session.lastseendt().get(),
    }
}

/// The base filter of `filter`.
fn filter(filter: &SessionFilter) -> base::Filter {
    base::Filter {
        user: filter.user.map(UserId::get),
    }
}

impl IRepository for SessionRepository {
    type Scope = CentralScope;
    type Id = SessionIdHash;
    type Entity = Session;
    type Filter = SessionFilter;
}

impl IReadRepository<MariaDb> for SessionRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &SessionIdHash,
    ) -> Result<Option<Session>, DataError> {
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
        id: &SessionIdHash,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, &key(id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &SessionFilter,
        page: &PageRequest,
    ) -> Result<Page<Session>, DataError> {
        let rows = base::list(tx, &self.pool, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        filter: &SessionFilter,
    ) -> Result<Vec<Session>, DataError> {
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
        id: &SessionIdHash,
        mode: LockMode,
    ) -> Result<Option<Session>, DataError> {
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
        filter: &SessionFilter,
        mode: LockMode,
    ) -> Result<Vec<Session>, DataError> {
        base::list_locked(tx, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for SessionRepository {
    type New = Session;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &Session,
    ) -> Result<SessionIdHash, DataError> {
        base::create(tx, &self.pool, &row_ref(new)).await?;
        Ok(*new.id_hash())
    }
}

impl IUpdateRepository<MariaDb> for SessionRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &Session,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, &row_ref(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for SessionRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &SessionIdHash,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, &key(id)).await
    }
}

impl ISessionRepository<MariaDb> for SessionRepository {
    async fn touch(
        &self,
        tx: Option<&mut Tx<'_>>,
        id: &SessionIdHash,
        lastseendt: UtcDateTime,
    ) -> Result<bool, DataError> {
        let hash = id.as_bytes().as_slice();
        validation::check(&SESSIONS, "id_hash", Value::Bytes(hash))?;
        validation::check(&SESSIONS, "lastseendt", Value::DateTime(lastseendt.get()))?;
        // `ck_sessions_seen` is guarded in the statement (layered-architecture.md Repository
        // catalogue): a session created after `lastseendt` is not matched, so the touch is
        // refused (false) instead of failing on the CHECK. sqlx sets CLIENT_FOUND_ROWS by default
        // (`MySqlConnectOptions::found_rows`), so `rows_affected` counts matched rows and a touch
        // with the unchanged value still returns true.
        let query = sqlx::query!(
            "UPDATE `planner`.`sessions` SET `lastseendt` = ? \
             WHERE `id_hash` = ? AND `createddt` <= ?",
            lastseendt.get(),
            hash,
            lastseendt.get()
        );
        Ok(run!(query, tx, self.pool, execute)?.rows_affected() > 0)
    }

    async fn delete_all_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<u64, DataError> {
        validation::check(&SESSIONS, "user_id", Value::Unsigned(user.get().into()))?;
        let query = sqlx::query!(
            "DELETE FROM `planner`.`sessions` WHERE `user_id` = ?",
            user.get()
        );
        Ok(run!(query, tx, self.pool, execute)?.rows_affected())
    }

    async fn delete_expired(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        idle_before: UtcDateTime,
        created_before: UtcDateTime,
    ) -> Result<u64, DataError> {
        validation::check(&SESSIONS, "lastseendt", Value::DateTime(idle_before.get()))?;
        validation::check(
            &SESSIONS,
            "createddt",
            Value::DateTime(created_before.get()),
        )?;
        // Two statements, one per timeout, so that each uses its index (database-schema.md
        // `sessions`: `ix_sessions_lastseen`, `ix_sessions_created`).
        let idle = sqlx::query!(
            "DELETE FROM `planner`.`sessions` WHERE `lastseendt` < ?",
            idle_before.get()
        );
        let idle = run!(idle, reborrow(&mut tx), self.pool, execute)?.rows_affected();
        let old = sqlx::query!(
            "DELETE FROM `planner`.`sessions` WHERE `createddt` < ?",
            created_before.get()
        );
        let old = run!(old, tx, self.pool, execute)?.rows_affected();
        Ok(idle + old)
    }
}
