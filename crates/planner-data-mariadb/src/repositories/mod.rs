//! Every `<Table>Repository` of the MariaDB backend.
//!
//! The central repositories use the compile-time checked central SQL (DA3), so they are left
//! out under the cfg `planner_no_central_sql`, set only for the schema tooling that builds the
//! schema those queries are checked against (build.rs).

pub(crate) mod audit_changes;
pub(crate) mod audit_counts;
pub(crate) mod base;
#[cfg(not(planner_no_central_sql))]
pub mod central;
pub mod project;
