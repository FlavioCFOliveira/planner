//! The per-table CRUD plumbing, generated at build time by tpl (architecture.md Code generation
//! CG5, CG7): for every table with a repository, the capability operations its Caps allow, each
//! calling the repository and tagging a `DataError` with the table so the transaction runner
//! maps a constraint violation by the table of the repository called (layered-architecture.md
//! Errors). Units call them inside [`crate::internal::tx_runner::TxRunner::run`], after the
//! permission check, and record their audit entries with the audit writer; business rules stay
//! hand-written in the units.

/// The tables of the central database `planner`.
#[allow(
    clippy::manual_async_fn,
    reason = "each future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub mod central {
    include!(concat!(env!("OUT_DIR"), "/tpl/central/plumbing.rs"));
}

/// The tables of a project database `planner_<project>`.
#[allow(
    clippy::manual_async_fn,
    reason = "each future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub mod project {
    include!(concat!(env!("OUT_DIR"), "/tpl/project/plumbing.rs"));
}
