//! The read capability shared by every fake repository: `get`, `exists`, keyset `list` (R1),
//! and the locking reads (R5) as plain reads.

use planner_data::capabilities::IRepository;
use planner_data::error::DataError;
use planner_data::page::{Order, Page, PageRequest};

use super::state::State;

/// The rows of a table as `(key, entity)` pairs.
pub(crate) type Rows<V> = Vec<(<V as View>::Key, <V as IRepository>::Entity)>;

/// How a fake repository reads its table.
pub(crate) trait View: IRepository {
    /// The primary key in its storage order.
    type Key: Ord + Clone;

    /// Table name used in `InvalidInput`.
    const TABLE: &'static str;

    /// The storage key of `id`.
    fn key(id: &Self::Id) -> Self::Key;

    /// The id of the storage key `key`.
    fn id(key: &Self::Key) -> Self::Id;

    /// Every row of the table in `scope`, as entities, in ascending key.
    fn rows(state: &State, scope: &Self::Scope) -> Result<Rows<Self>, DataError>
    where
        Self: Sized;

    /// Whether `entity` meets `filter` (R2).
    fn matches(
        state: &State,
        scope: &Self::Scope,
        entity: &Self::Entity,
        filter: &Self::Filter,
    ) -> bool;
}

/// `InvalidInput` of a page `limit` = 0 (LA19), with the names of the MariaDB implementation.
pub(crate) fn check_limit(table: &'static str, limit: u16) -> Result<(), DataError> {
    if limit == 0 {
        Err(DataError::InvalidInput {
            table,
            column: "limit",
            rule: "limit >= 1",
        })
    } else {
        Ok(())
    }
}

/// The row with `id`, if any.
pub(crate) fn get<V: View>(
    state: &State,
    scope: &V::Scope,
    id: &V::Id,
) -> Result<Option<V::Entity>, DataError> {
    let key = V::key(id);
    Ok(V::rows(state, scope)?
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, entity)| entity))
}

/// The rows meeting `filter`, in ascending key.
pub(crate) fn filtered<V: View>(
    state: &State,
    scope: &V::Scope,
    filter: &V::Filter,
) -> Result<Rows<V>, DataError> {
    Ok(V::rows(state, scope)?
        .into_iter()
        .filter(|(_, entity)| V::matches(state, scope, entity, filter))
        .collect())
}

/// A keyset page of the rows meeting `filter` (R1; web-api.md Pagination): at most `limit`
/// rows after `after` in `order`; `next` is the key of the last row of a full page.
pub(crate) fn list<V: View>(
    state: &State,
    scope: &V::Scope,
    filter: &V::Filter,
    page: &PageRequest<V::Id>,
) -> Result<Page<V::Entity, V::Id>, DataError> {
    check_limit(V::TABLE, page.limit)?;
    let mut rows = filtered::<V>(state, scope, filter)?;
    if page.order == Order::Desc {
        rows.reverse();
    }
    let after = page.after.as_ref().map(V::key);
    let limit = usize::from(page.limit);
    let selected: Rows<V> = rows
        .into_iter()
        .filter(|(key, _)| match (&after, page.order) {
            (None, _) => true,
            (Some(after), Order::Asc) => key > after,
            (Some(after), Order::Desc) => key < after,
        })
        .take(limit)
        .collect();
    let next = if selected.len() == limit {
        selected.last().map(|(key, _)| V::id(key))
    } else {
        None
    };
    Ok(Page {
        items: selected.into_iter().map(|(_, entity)| entity).collect(),
        next,
    })
}

/// Implements `IReadRepository<FakeBackend>` for a fake repository through its [`View`].
/// Locking reads are plain reads: the fakes model no lock.
macro_rules! impl_read {
    ($name:ident) => {
        impl planner_data::capabilities::IReadRepository<$crate::fakes::FakeBackend> for $name {
            async fn get(
                &self,
                tx: Option<&mut $crate::fakes::Tx<'_>>,
                scope: &Self::Scope,
                id: &Self::Id,
            ) -> Result<Option<Self::Entity>, planner_data::error::DataError> {
                self.faults.check()?;
                self.data.read(tx, |state| {
                    $crate::fakes::view::get::<Self>(state, scope, id)
                })
            }

            async fn exists(
                &self,
                tx: Option<&mut $crate::fakes::Tx<'_>>,
                scope: &Self::Scope,
                id: &Self::Id,
            ) -> Result<bool, planner_data::error::DataError> {
                self.faults.check()?;
                self.data.read(tx, |state| {
                    Ok($crate::fakes::view::get::<Self>(state, scope, id)?.is_some())
                })
            }

            async fn list(
                &self,
                tx: Option<&mut $crate::fakes::Tx<'_>>,
                scope: &Self::Scope,
                filter: &Self::Filter,
                page: &planner_data::page::PageRequest<Self::Id>,
            ) -> Result<
                planner_data::page::Page<Self::Entity, Self::Id>,
                planner_data::error::DataError,
            > {
                self.faults.check()?;
                self.data.read(tx, |state| {
                    $crate::fakes::view::list::<Self>(state, scope, filter, page)
                })
            }

            async fn get_locked(
                &self,
                tx: &mut $crate::fakes::Tx<'_>,
                scope: &Self::Scope,
                id: &Self::Id,
                _mode: planner_data::page::LockMode,
            ) -> Result<Option<Self::Entity>, planner_data::error::DataError> {
                self.faults.check()?;
                self.data.read(Some(tx), |state| {
                    $crate::fakes::view::get::<Self>(state, scope, id)
                })
            }

            async fn list_locked(
                &self,
                tx: &mut $crate::fakes::Tx<'_>,
                scope: &Self::Scope,
                filter: &Self::Filter,
                _mode: planner_data::page::LockMode,
            ) -> Result<Vec<Self::Entity>, planner_data::error::DataError> {
                self.faults.check()?;
                self.data.read(Some(tx), |state| {
                    Ok($crate::fakes::view::filtered::<Self>(state, scope, filter)?
                        .into_iter()
                        .map(|(_, entity)| entity)
                        .collect())
                })
            }
        }
    };
}
pub(crate) use impl_read;
