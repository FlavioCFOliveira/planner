//! planner business layer implementation: every `<Unit>Service`, the internal components and
//! the `Services<B, P>` registry, generic over `B: IDataBackend` and `P: IPhotoStore`.

pub mod access;
pub mod audit;
pub mod authentication;
pub mod boards;
pub mod comments;
pub mod identity;
pub mod maintenance;
pub mod projects;
pub mod releases;
pub mod sprints;
pub mod tags;
pub mod views;
pub mod work_items;

pub mod internal;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_business_contracts as _;
use planner_data as _;
use planner_domain as _;
