//! planner test support (test-only, LA24): never a normal dependency of any crate.
//!
//! Holds the MariaDB 11.8 container of testing.md T5 and the fresh database set with the three
//! accounts (testing.md › Integration tests), and in-memory fakes of every `planner-data`
//! interface for business-layer tests, fakes of every `planner-business-contracts` interface for
//! presentation-layer tests, and a controlled clock (testing.md › Layer tests).

pub mod clock;
pub mod fakes;
pub mod mariadb;
pub mod services;

pub use clock::ControlledClock;
pub use mariadb::{Account, DbSet, TestMariaDb, start_mariadb};
