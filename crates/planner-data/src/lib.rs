//! planner data layer interfaces: backend, data source, capability traits, repositories,
//! photo store, provisioner, migrator, instance guard, `DataError` and pagination.

pub mod backend;
pub mod capabilities;
pub mod error;
pub mod guard;
pub mod migrator;
pub mod page;
pub mod photo_store;
pub mod provisioner;
pub mod repositories;
pub mod source;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_domain as _;
