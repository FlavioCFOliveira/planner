//! planner business contracts: every `I<Unit>Service`, `IServices`, DTOs, `Caller` and
//! `BusinessError` (layered-architecture.md#contracts). No backend parameter appears here.

pub mod caller;
pub mod dto;
pub mod error;
pub mod services;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_domain as _;
