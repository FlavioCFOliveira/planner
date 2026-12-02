//! planner test support (test-only, LA24): never a normal dependency of any crate.
//!
//! Holds the MariaDB 11.8 container of testing.md T5 and the fresh database set with the three
//! accounts (testing.md › Integration tests), and in-memory fakes of every `planner-data`
//! interface for business-layer tests, fakes of every `planner-business-contracts` interface for
//! presentation-layer tests, a controlled clock (testing.md › Layer tests), row fixtures
//! (users, sessions, tokens) for tests that run a real server (testing.md T10, T11), and the
//! Keycloak 26.8.2 container of the OIDC tests (testing.md › Integration tests, OIDC).

pub mod clock;
pub mod fakes;
pub mod fixtures;
pub mod keycloak;
pub mod mariadb;
pub mod services;

pub use clock::ControlledClock;
pub use keycloak::{TestKeycloak, start_keycloak};
pub use mariadb::{Account, DbSet, TestMariaDb, start_mariadb};
