//! The integration tests of the MariaDB data layer, one module per subject (testing.md, Test
//! binaries). The tests of `schema.rs` are a binary of their own: they share one database set.

mod schema_support;
mod support_repo;

mod auto_increment;
mod deadlocks;
mod guard;
mod lock_order;
mod migration_assignee;
mod migration_audit_filter;
mod migration_list_totals;
mod migration_ms_dates;
mod migration_wip_limit;
mod migrator;
mod privileges;
mod provisioner;
mod repo_audit_log;
mod repo_blockings;
mod repo_board_cards;
mod repo_board_columns;
mod repo_boards;
mod repo_comments;
mod repo_filters_and_sets;
mod repo_pagination;
mod repo_project_audit_log;
mod repo_project_roles;
mod repo_project_settings;
mod repo_projects;
mod repo_releases;
mod repo_runtime_pool;
mod repo_sessions;
mod repo_sprints;
mod repo_tags;
mod repo_tokens;
mod repo_users;
mod repo_work_item_query;
mod repo_work_item_tags;
mod repo_work_items;
mod validation_schema;
