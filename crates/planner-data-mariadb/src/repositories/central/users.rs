//! `UserRepository`: `planner`.`users` (R C U).

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{
    IUserRepository, UserCounts, UserFilter, UserFound, UserListFilter, UserSearch,
};
use planner_domain::entities::{NewUser, User};
use planner_domain::enums::UserState;
use planner_domain::ids::UserId;
use planner_domain::values::{IdpSubject, Name200, PhotoKey};

use super::Tx;
use super::mapping::{self, bytes, flag, stored};
use crate::backend::MariaDb;
use crate::error_map::map_error;
use crate::like_pattern;
use crate::pool::RuntimePool;
use crate::repositories::base::central::users::{self as base, Key, NewRef, Row, RowRef};
use crate::repositories::base::{in_snapshot, known_total, name_pattern, total};
use crate::validation::{self, Value, central::USERS};

/// The MariaDB repository of `planner`.`users`.
#[derive(Debug, Clone)]
pub struct UserRepository {
    pool: RuntimePool,
}

impl UserRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The row key of `id`.
fn key(id: UserId) -> Key {
    Key { id: id.get() }
}

/// The user id of a stored `MEDIUMINT` value.
fn user_id(id: u32) -> Result<UserId, DataError> {
    stored(USERS.table, "id", UserId::new(id))
}

/// The user stored in `row` (LA8, DM4).
fn entity(row: Row) -> Result<User, DataError> {
    let t = USERS.table;
    Ok(User::restore(
        user_id(row.id)?,
        stored(t, "idp_subject", IdpSubject::new(&row.idp_subject))?,
        row.name,
        row.email,
        row.displayname
            .as_deref()
            .map(|name| stored(t, "displayname", Name200::new(name)))
            .transpose()?,
        row.photo_key
            .as_deref()
            .map(|key| bytes(t, "photo_key", key).map(PhotoKey::new))
            .transpose()?,
        flag(t, "is_admin", row.is_admin)?,
        flag(t, "is_deactivated", row.is_deactivated)?,
    ))
}

/// The row of `user`, to write.
fn row_ref(user: &User) -> RowRef<'_> {
    RowRef {
        id: user.id.get(),
        idp_subject: user.idp().as_str(),
        name: user.name(),
        email: user.email(),
        displayname: user.displayname.as_ref().map(Name200::as_str),
        photo_key: user.photo.as_ref().map(|key| key.as_bytes().as_slice()),
        is_admin: u8::from(user.is_admin()),
        is_deactivated: u8::from(user.is_deactivated()),
    }
}

/// The values that the conditions of a [`UserListFilter`] bind.
#[derive(Debug, Clone, Copy)]
struct ListBinds<'a> {
    deactivated: Option<bool>,
    id: Option<u32>,
    pattern: Option<&'a str>,
    nothing: bool,
}

impl<'a> ListBinds<'a> {
    /// The values of `filter`, `pattern` being the pattern of its search.
    ///
    /// # Errors
    ///
    /// `DataError::InvalidValue` for an id that its column cannot hold (LA19).
    fn new(filter: &UserListFilter, pattern: Option<&'a str>) -> Result<Self, DataError> {
        let id = match filter.search {
            Some(NameSearch::Id(id)) => Some(id.get()),
            _ => None,
        };
        if let Some(id) = id {
            validation::check(&USERS, "id", Value::Unsigned(id.into()))?;
        }
        Ok(Self {
            deactivated: filter.state.map(UserState::is_deactivated),
            id,
            pattern,
            nothing: matches!(filter.search, Some(NameSearch::Nothing)),
        })
    }
}

/// The statements of `list_by_display_name` (R1): the interval, then the count unless the interval
/// gives the total. The text searched and the order are those of the member list
/// (`ProjectRoleRepository::list_members`; FR-IDN-035, BR-IDN-002).
async fn listed(
    tx: &mut Tx<'_>,
    binds: ListBinds<'_>,
    nameless_prefix: &str,
    page: &PageRequest,
) -> Result<Page<User>, DataError> {
    let ListBinds {
        deactivated,
        id,
        pattern,
        nothing,
    } = binds;
    macro_rules! interval {
        ($order:tt) => {
            sqlx::query_as!(
                Row,
                "SELECT t.`id` AS `id: u32`, t.`idp_subject`, t.`name`, t.`email`, t.`displayname`, \
                 t.`photo_key`, t.`is_admin`, t.`is_deactivated` FROM `planner`.`users` AS t \
                 WHERE (? IS NULL OR t.`is_deactivated` = ?) AND (? IS NULL OR t.`id` = ?) \
                 AND (? IS NULL OR COALESCE(t.`displayname`, t.`name`) COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
                 OR t.`email` COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!') AND NOT ? \
                 ORDER BY COALESCE(t.`displayname`, t.`name`, CONCAT(?, t.`id`)) COLLATE utf8mb4_uca1400_ai_ci "
                    + $order,
                deactivated,
                deactivated,
                id,
                id,
                pattern,
                pattern,
                pattern,
                nothing,
                nameless_prefix,
                page.limit,
                page.offset
            )
            .fetch_all(&mut **tx)
            .await
        };
    }
    let rows = match page.order {
        Order::Asc => interval!("ASC, t.`id` ASC LIMIT ? OFFSET ?"),
        Order::Desc => interval!("DESC, t.`id` DESC LIMIT ? OFFSET ?"),
    }
    .map_err(map_error)?;
    let count = if let Some(count) = known_total(page, rows.len()) {
        count
    } else {
        sqlx::query_scalar!(
            "SELECT CAST(COUNT(*) AS UNSIGNED) AS `total!: u64` FROM `planner`.`users` AS t \
             WHERE (? IS NULL OR t.`is_deactivated` = ?) AND (? IS NULL OR t.`id` = ?) \
             AND (? IS NULL OR COALESCE(t.`displayname`, t.`name`) COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
             OR t.`email` COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!') AND NOT ?",
            deactivated,
            deactivated,
            id,
            id,
            pattern,
            pattern,
            pattern,
            nothing
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(map_error)?
    };
    Ok(Page {
        items: rows.into_iter().map(entity).collect::<Result<_, _>>()?,
        total: total(count)?,
    })
}

impl IRepository for UserRepository {
    type Scope = CentralScope;
    type Id = UserId;
    type Entity = User;
    type Filter = UserFilter;
}

impl IReadRepository<MariaDb> for UserRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &UserId,
    ) -> Result<Option<User>, DataError> {
        base::get(tx, &self.pool, key(*id))
            .await?
            .map(entity)
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        id: &UserId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        _filter: &UserFilter,
        page: &PageRequest,
    ) -> Result<Page<User>, DataError> {
        let rows = base::list(tx, &self.pool, &base::Filter, page).await?;
        mapping::page(rows, entity)
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        _filter: &UserFilter,
    ) -> Result<Vec<User>, DataError> {
        base::list_all(tx, &self.pool, &base::Filter)
            .await?
            .into_iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        id: &UserId,
        mode: LockMode,
    ) -> Result<Option<User>, DataError> {
        base::get_locked(tx, key(*id), mode)
            .await?
            .map(entity)
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _scope: &CentralScope,
        _filter: &UserFilter,
        mode: LockMode,
    ) -> Result<Vec<User>, DataError> {
        base::list_locked(tx, &base::Filter, mode)
            .await?
            .into_iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for UserRepository {
    type New = NewUser;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        new: &NewUser,
    ) -> Result<UserId, DataError> {
        let photo = new.photo();
        let row = NewRef {
            idp_subject: new.idp().as_str(),
            name: new.name(),
            email: new.email(),
            displayname: new.displayname().map(Name200::as_str),
            photo_key: photo.as_ref().map(|key| key.as_bytes().as_slice()),
            is_admin: u8::from(new.is_admin()),
            is_deactivated: u8::from(new.is_deactivated()),
        };
        user_id(base::create(tx, &self.pool, &row).await?)
    }
}

impl IUpdateRepository<MariaDb> for UserRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _scope: &CentralScope,
        entity: &User,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, &row_ref(entity)).await
    }
}

impl IUserRepository<MariaDb> for UserRepository {
    async fn find_by_idp_subject(
        &self,
        tx: Option<&mut Tx<'_>>,
        subject: &IdpSubject,
    ) -> Result<Option<User>, DataError> {
        validation::check(&USERS, "idp_subject", Value::Text(subject.as_str()))?;
        let query = sqlx::query_as!(
            Row,
            "SELECT t.`id` AS `id: u32`, t.`idp_subject`, t.`name`, t.`email`, t.`displayname`, \
             t.`photo_key`, t.`is_admin`, t.`is_deactivated` \
             FROM `planner`.`users` AS t WHERE t.`idp_subject` = ?",
            subject.as_str()
        );
        run!(query, tx, self.pool, fetch_optional)?
            .map(entity)
            .transpose()
    }

    async fn lock_admins(&self, tx: &mut Tx<'_>, mode: LockMode) -> Result<Vec<User>, DataError> {
        // `users` has no index on `is_admin`: the locking read scans the primary key, so it
        // locks every row it reads and the gaps between them, including an empty result's
        // (data-integrity-and-concurrency.md Rule enforcement, [S48]).
        let rows = match mode {
            LockMode::Exclusive => {
                sqlx::query_as!(
                    Row,
                    "SELECT t.`id` AS `id: u32`, t.`idp_subject`, t.`name`, t.`email`, t.`displayname`, \
                     t.`photo_key`, t.`is_admin`, t.`is_deactivated` \
                     FROM `planner`.`users` AS t WHERE t.`is_admin` = 1 \
                     ORDER BY t.`id` ASC FOR UPDATE"
                )
                .fetch_all(&mut **tx)
                .await
            }
            LockMode::Shared => {
                sqlx::query_as!(
                    Row,
                    "SELECT t.`id` AS `id: u32`, t.`idp_subject`, t.`name`, t.`email`, t.`displayname`, \
                     t.`photo_key`, t.`is_admin`, t.`is_deactivated` \
                     FROM `planner`.`users` AS t WHERE t.`is_admin` = 1 \
                     ORDER BY t.`id` ASC LOCK IN SHARE MODE"
                )
                .fetch_all(&mut **tx)
                .await
            }
        }
        .map_err(map_error)?;
        rows.into_iter().map(entity).collect()
    }

    async fn search_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        search: &UserSearch<'_>,
    ) -> Result<Vec<UserFound>, DataError> {
        validation::check_limit(&USERS, search.limit)?;
        let pattern = like_pattern(search.term);
        // The SQL of web-api.md User search; who may be found, the LIMIT and the text that orders
        // a user with neither `displayname` nor `name` are the caller's, and so is the choice of
        // the name to display: both come as stored (FR-IDN-021; [S89]). `idp_subject` and
        // `email` are never selected (FR-IDN-027).
        let query = sqlx::query!(
            "SELECT id AS `id: u32`, name, displayname \
             FROM `planner`.`users` \
             WHERE (is_deactivated = 0 OR NOT ?) \
               AND (   name        COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
                    OR displayname COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
                    OR email       COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!') \
             ORDER BY COALESCE(displayname, name, CONCAT(?, id)) COLLATE utf8mb4_uca1400_ai_ci, id \
             LIMIT ?",
            search.active_only,
            pattern,
            pattern,
            pattern,
            search.nameless_prefix,
            search.limit
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(|row| {
                Ok(UserFound {
                    id: user_id(row.id)?,
                    name: row.name,
                    displayname: row.displayname,
                })
            })
            .collect()
    }

    async fn list_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &UserListFilter,
        nameless_prefix: &str,
        page: &PageRequest,
    ) -> Result<Page<User>, DataError> {
        validation::check_limit(&USERS, page.limit)?;
        let pattern = name_pattern(filter.search.as_ref());
        let binds = ListBinds::new(filter, pattern.as_deref())?;
        in_snapshot!(tx, self.pool, |tx| listed(tx, binds, nameless_prefix, page)
            .await)
    }

    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &UserListFilter,
    ) -> Result<UserCounts, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let ListBinds {
            deactivated,
            id,
            pattern,
            nothing,
        } = ListBinds::new(filter, pattern.as_deref())?;
        // The conditions of `listed`.
        let query = sqlx::query!(
            "SELECT CAST(COUNT(IF(t.`is_deactivated` = 0, 1, NULL)) AS UNSIGNED) AS `active!: u64`, \
             CAST(COUNT(IF(t.`is_deactivated` = 1, 1, NULL)) AS UNSIGNED) AS `deactivated!: u64` \
             FROM `planner`.`users` AS t \
             WHERE (? IS NULL OR t.`is_deactivated` = ?) AND (? IS NULL OR t.`id` = ?) \
             AND (? IS NULL OR COALESCE(t.`displayname`, t.`name`) COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
             OR t.`email` COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!') AND NOT ?",
            deactivated,
            deactivated,
            id,
            id,
            pattern,
            pattern,
            pattern,
            nothing
        );
        let counts = run!(query, tx, self.pool, fetch_one)?;
        Ok(UserCounts {
            active: total(counts.active)?,
            deactivated: total(counts.deactivated)?,
        })
    }

    async fn ids_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        text: &str,
    ) -> Result<Vec<UserId>, DataError> {
        let query = sqlx::query_scalar!(
            "SELECT t.`id` AS `id: u32` FROM `planner`.`users` AS t \
             WHERE COALESCE(t.`displayname`, t.`name`) COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!' \
             ORDER BY t.`id` ASC",
            like_pattern(text)
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(user_id)
            .collect()
    }

    async fn list_active_emails(
        &self,
        tx: Option<&mut Tx<'_>>,
    ) -> Result<Vec<(UserId, String)>, DataError> {
        // The SQL of web-api.md Member designation, step 2; a scan of `users`, as the user
        // search (web-api.md Index coverage).
        let query = sqlx::query!(
            "SELECT id AS `id: u32`, email AS `email!` FROM `planner`.`users` \
             WHERE is_deactivated = 0 AND email IS NOT NULL ORDER BY id ASC"
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(|row| Ok((user_id(row.id)?, row.email)))
            .collect()
    }

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        ids: &[UserId],
    ) -> Result<Vec<User>, DataError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // Each is then one lookup by primary key.
        let list = mapping::ids_json(ids.iter().map(|id| id.get()));
        let query = sqlx::query_as!(
            Row,
            "SELECT DISTINCT t.`id` AS `id: u32`, t.`idp_subject`, t.`name`, t.`email`, \
             t.`displayname`, t.`photo_key`, t.`is_admin`, t.`is_deactivated` \
             FROM JSON_TABLE(?, '$[*]' COLUMNS (`id` INT UNSIGNED PATH '$')) AS l \
             JOIN `planner`.`users` AS t ON t.`id` = l.`id` ORDER BY t.`id`",
            list
        );
        run!(query, tx, self.pool, fetch_all)?
            .into_iter()
            .map(entity)
            .collect()
    }

    async fn list_photo_keys(&self, tx: Option<&mut Tx<'_>>) -> Result<Vec<PhotoKey>, DataError> {
        let query = sqlx::query_scalar!(
            "SELECT t.`photo_key` AS `photo_key!` FROM `planner`.`users` AS t \
             WHERE t.`photo_key` IS NOT NULL ORDER BY t.`id` ASC"
        );
        run!(query, tx, self.pool, fetch_all)?
            .iter()
            .map(|key| bytes(USERS.table, "photo_key", key).map(PhotoKey::new))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::like_pattern;

    #[test]
    fn like_pattern_escapes_the_like_metacharacters_with_bang() {
        assert_eq!(like_pattern("ana"), "%ana%");
        assert_eq!(like_pattern("a_b%c!d"), "%a!_b!%c!!d%");
        assert_eq!(like_pattern("José"), "%José%");
        assert_eq!(like_pattern(r"a\b"), r"%a\b%");
    }
}
