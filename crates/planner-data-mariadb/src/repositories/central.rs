//! Repositories of the central database `planner`.
//!
//! Each `<Table>Repository` implements its `I<Table>Repository` of `planner-data` for the
//! [`MariaDb`](crate::backend::MariaDb) backend on top of the generated base of its table
//! (`repositories::base`): the capability operations come from the base, and only the
//! row-to-domain mapping and the specific methods (R4) are written here, with the `query!`
//! family (DA3) on fully qualified names (DA2).

/// Runs `$query` with `$method` (`fetch_one`, `fetch_all`, `execute`, …) in the transaction
/// `$tx` when it is `Some`, otherwise on a pooled connection of `$pool` (LA4), and maps the
/// driver error (LA13).
///
/// With `insert $table`, the statement is an `INSERT` into `$table`, whose exhausted
/// `AUTO_INCREMENT` counter maps to `IdSpaceExhausted` (D2).
macro_rules! run {
    ($query:expr, $tx:expr, $pool:expr, $method:ident) => {
        match $tx {
            Some(tx) => $query.$method(&mut **tx).await,
            None => $query.$method($pool.inner()).await,
        }
        .map_err(crate::error_map::map_error)
    };
    ($query:expr, $tx:expr, $pool:expr, $method:ident, insert $table:expr) => {
        match $tx {
            Some(tx) => $query.$method(&mut **tx).await,
            None => $query.$method($pool.inner()).await,
        }
        .map_err(|error| crate::error_map::map_insert_error($table, error))
    };
}

mod audit_log;
mod auth_codes;
mod mapping;
mod project_roles;
mod projects;
mod refresh_credentials;
mod sessions;
mod tokens;
mod users;

/// The transaction of the backend, named through `IDataBackend` so that the lifetimes of the
/// implementations match those of the trait declarations (`B::Tx<'_>`).
type Tx<'c> = <crate::backend::MariaDb as planner_data::backend::IDataBackend>::Tx<'c>;

/// `tx` reborrowed for one more statement of the same method.
fn reborrow<'a, 'c>(tx: &'a mut Option<&mut Tx<'c>>) -> Option<&'a mut Tx<'c>> {
    tx.as_mut().map(|tx| &mut **tx)
}

pub use audit_log::CentralAuditLogRepository;
pub use auth_codes::AuthCodeRepository;
pub use project_roles::ProjectRoleRepository;
pub use projects::ProjectRepository;
pub use refresh_credentials::RefreshCredentialRepository;
pub use sessions::SessionRepository;
pub use tokens::TokenRepository;
pub use users::UserRepository;
