//! planner file-system data layer: the photo store (LA11).

pub mod photo_store;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_data as _;
use planner_domain as _;
