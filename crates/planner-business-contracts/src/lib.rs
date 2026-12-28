//! planner business contracts: every `I<Unit>Service`, `IServices`, DTOs, `Caller` and
//! `BusinessError` (layered-architecture.md#contracts). No backend parameter appears here.

pub mod caller;
pub mod dto;
pub mod error;
pub mod services;
pub mod url;
