//! The read capability shared by every fake repository: `get`, `exists`, paged `list`
//! (R1), `list_all` (R8) and the locking reads (R5) as plain reads.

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

/// At most `limit` of `rows` after skipping `offset`; an `offset` beyond the address space is
/// beyond any list.
pub(crate) fn interval<T>(rows: Vec<T>, offset: u64, limit: u16) -> Vec<T> {
    rows.into_iter()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(usize::from(limit))
        .collect()
}

/// The page of `rows`, the whole list in ascending key (R1; web-api.md Pagination).
pub(crate) fn page_of<T>(mut rows: Vec<T>, page: &PageRequest) -> Page<T> {
    let total = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    if page.order == Order::Desc {
        rows.reverse();
    }
    Page {
        items: interval(rows, page.offset, page.limit),
        total,
    }
}

/// A page of the rows meeting `filter`, and their total (R1; web-api.md Pagination).
pub(crate) fn list<V: View>(
    state: &State,
    scope: &V::Scope,
    filter: &V::Filter,
    page: &PageRequest,
) -> Result<Page<V::Entity>, DataError> {
    check_limit(V::TABLE, page.limit)?;
    let rows = filtered::<V>(state, scope, filter)?
        .into_iter()
        .map(|(_, entity)| entity)
        .collect();
    Ok(page_of(rows, page))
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
                page: &planner_data::page::PageRequest,
            ) -> Result<planner_data::page::Page<Self::Entity>, planner_data::error::DataError>
            {
                self.faults.check()?;
                self.data.read(tx, |state| {
                    $crate::fakes::view::list::<Self>(state, scope, filter, page)
                })
            }

            async fn list_all(
                &self,
                tx: Option<&mut $crate::fakes::Tx<'_>>,
                scope: &Self::Scope,
                filter: &Self::Filter,
            ) -> Result<Vec<Self::Entity>, planner_data::error::DataError> {
                self.faults.check()?;
                self.data.read(tx, |state| {
                    Ok($crate::fakes::view::filtered::<Self>(state, scope, filter)?
                        .into_iter()
                        .map(|(_, entity)| entity)
                        .collect())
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
