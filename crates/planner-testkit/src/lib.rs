//! planner test support (test-only, LA24): never a normal dependency of any crate.
//!
//! Holds the MariaDB 11.8 container of testing.md T5. Fakes, fixtures, accounts and the
//! database set arrive in later sprints.

pub mod mariadb;

pub use mariadb::{TestMariaDb, start_mariadb};
