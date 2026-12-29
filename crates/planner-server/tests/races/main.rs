//! The tests that run operations at the same time, one module per kind (testing.md, Test binaries). A
//! binary of their own: they count transactions with a subscriber of the whole process ([`race_support::TxCounter`]).

#[path = "../../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../../src/listener.rs"]
#[allow(dead_code)]
mod listener;
#[path = "../race_support/mod.rs"]
mod race_support;
#[allow(
    unused_imports,
    reason = "the harness re-exports what the tests of `integration` use"
)]
#[path = "../support/mod.rs"]
mod support;

mod concurrency;
mod contention;
mod deadlocks;
