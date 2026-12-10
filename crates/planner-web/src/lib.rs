//! planner presentation layer: the `/api/v1` and WEBSITE routers, the HTTP protocol mechanisms,
//! templates and static assets, generic over `S: IServices`.

pub mod api;
pub mod assets;
pub mod error;
pub mod filter;
pub mod http;
pub mod router;
pub mod templates;
pub mod website;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_api_types as _;
use planner_business_contracts as _;
use planner_domain as _;
