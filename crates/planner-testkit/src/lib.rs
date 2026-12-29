//! planner test support (test-only, LA24): never a normal dependency of any crate.
//!
//! Holds the database sets of testing.md T5, on the MariaDB server of the development environment
//! (testing.md › Integration tests), in-memory fakes of every `planner-data`
//! interface for business-layer tests, fakes of every `planner-business-contracts` interface for
//! presentation-layer tests, a controlled clock (testing.md › Layer tests), row fixtures
//! (users, sessions, tokens) for tests that run a real server (testing.md T10, T11), and the
//! identity provider and accounts of the OIDC tests (testing.md › Integration tests, OIDC).

pub mod clock;
mod dev_env;
pub mod fakes;
pub mod fixtures;
pub mod idp;
pub mod mariadb;
pub mod services;
pub mod set_name;
mod slots;
pub mod tap;

pub use clock::ControlledClock;
pub use mariadb::{Account, Conn, DbSet, SetOptions, TestMariaDb};
pub use set_name::SetName;
