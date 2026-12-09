//! planner domain model: the types of `docs/technical-spec/domain-model.md` (business layer, LA21).
//!
//! No I/O. Constructors enforce the **T** invariants.
#![forbid(unsafe_code)]

pub mod entities;
pub mod enums;
pub mod ids;
pub mod time;
pub mod values;
