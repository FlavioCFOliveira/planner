//! The integration tests of the server, one module per subject (testing.md, Test binaries): each
//! binary builds the whole server again, so they share one. The tests that need a process of their own
//! are in `races` and `architecture.rs`.

#[path = "../../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../../src/listener.rs"]
#[allow(dead_code)]
mod listener;
#[path = "../rules_support/mod.rs"]
mod rules_support;
#[path = "../support/mod.rs"]
mod support;

mod board_read;
mod help;
mod limits;
mod oidc_sessions;
mod ops;
mod pagination;
mod parity;
mod rules_access;
mod rules_assignee;
mod rules_board_filter;
mod rules_bulk_edit;
mod rules_f207;
mod rules_spr_rel;
mod rules_tag_names;
mod rules_tags_boards;
mod rules_wi;
mod smoke;
