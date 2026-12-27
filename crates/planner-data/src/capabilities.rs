//! Generic capability traits: read, create, update, delete (LA5).
//!
//! Every `I<Table>Repository` inherits the capabilities its table allows and adds its specific
//! methods; a forbidden operation does not exist on the trait (LA5). Every method takes
//! `tx: Option<&mut B::Tx<'_>>`: `Some` runs it in that transaction, `None` in autocommit on a
//! pooled connection. Locking reads take `&mut B::Tx<'_>`, since a lock outside a transaction is
//! meaningless (LA4, L1).

use crate::backend::IDataBackend;
use crate::error::DataError;
use crate::page::{LockMode, Page, PageRequest};

/// The scope of a repository whose table is in the central database `planner` (LA7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CentralScope;

/// The associated types every repository declares.
pub trait IRepository {
    /// [`CentralScope`] for tables of `planner`; `ProjectName` for tables of
    /// `planner_<project>` (LA7).
    type Scope;
    /// Primary key; a key struct for composite keys (R3).
    type Id;
    /// The domain type of a row (LA8).
    type Entity;
    /// The conditions of `list` and `list_locked` (R2).
    type Filter;
}

/// Read capability.
pub trait IReadRepository<B: IDataBackend>: IRepository {
    /// The row with this id, if any.
    fn get(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        id: &Self::Id,
    ) -> impl Future<Output = Result<Option<Self::Entity>, DataError>> + Send;

    /// Whether a row has this id.
    fn exists(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        id: &Self::Id,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// A page of the rows matching `filter`, in primary-key order (`page.order`), and their
    /// total, both read in one snapshot: that of `tx`, or of a read-only transaction of their
    /// own (R1). Refuses `limit` = 0 (LA19).
    fn list(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        filter: &Self::Filter,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<Self::Entity>, DataError>> + Send;

    /// Every row matching `filter`, in ascending primary key, unpaged, in one statement (R8):
    /// the server's own whole-table reads.
    fn list_all(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        filter: &Self::Filter,
    ) -> impl Future<Output = Result<Vec<Self::Entity>, DataError>> + Send;

    /// The row with this id, read with a `mode` lock (L1, R5).
    fn get_locked(
        &self,
        tx: &mut B::Tx<'_>,
        scope: &Self::Scope,
        id: &Self::Id,
        mode: LockMode,
    ) -> impl Future<Output = Result<Option<Self::Entity>, DataError>> + Send;

    /// Every row matching `filter`, read with a `mode` lock, in ascending primary key (L1, L3,
    /// R5).
    fn list_locked(
        &self,
        tx: &mut B::Tx<'_>,
        scope: &Self::Scope,
        filter: &Self::Filter,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<Self::Entity>, DataError>> + Send;
}

/// Create capability.
pub trait ICreateRepository<B: IDataBackend>: IRepository {
    /// The `New<Entity>` built by the domain constructor, or the entity itself where the business
    /// layer supplies the key; it carries the system columns computed by the business layer (R6,
    /// DM3).
    type New;

    /// Inserts a row after validating `new` (R7) and returns its id (R6).
    fn create(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        new: &Self::New,
    ) -> impl Future<Output = Result<Self::Id, DataError>> + Send;
}

/// Update capability. There is no patch type: every change goes through the domain methods
/// (LA27).
pub trait IUpdateRepository<B: IDataBackend>: IRepository {
    /// Writes the mutable columns of the row identified by the entity's id from `entity`, after
    /// validating the whole row (R6, R7). Columns that no domain method changes are not written.
    /// Returns false when no row has this id.
    fn update(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        entity: &Self::Entity,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;
}

/// Delete capability.
pub trait IDeleteRepository<B: IDataBackend>: IRepository {
    /// Deletes the row with this id. Returns false when no row has this id.
    fn delete(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        scope: &Self::Scope,
        id: &Self::Id,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;
}
