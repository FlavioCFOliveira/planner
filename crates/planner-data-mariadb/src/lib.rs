//! planner MariaDB data layer: the `MariaDb` backend, repositories, provisioner, migrator,
//! instance guard and pool. The only production crate that depends on `sqlx` (LA25).

pub mod backend;
pub mod catalogue;
pub mod config;
pub mod error_map;
pub mod guard;
pub mod migrator;
pub mod pool;
pub mod provisioner;
pub mod repositories;
pub mod validation;

// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_data as _;
use planner_domain as _;
use sqlx as _;

/// Escapes `text` for `LIKE … ESCAPE '!'` and wraps it in `%…%`: the pattern of a
/// "contains" search (web-api.md User search, Work Item list filters).
pub(crate) fn like_pattern(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for c in text.chars() {
        if matches!(c, '!' | '%' | '_') {
            pattern.push('!');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}
