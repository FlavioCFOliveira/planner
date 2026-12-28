//! The lists of values and the limits that a client shows in its help (layered-architecture.md
//! LA36; cli.md, Local validation). A client shows them and enforces none: the server refuses a
//! value outside them.
//!
//! They repeat what the business layer decides, which this crate cannot name:
//! `planner-server/tests/limits.rs` compares each one with it.

/// The kinds of a Work Item (FR-WI-001).
pub const WORK_ITEM_KINDS: [&str; 8] = [
    "epic",
    "feature",
    "userstory",
    "task",
    "defect",
    "refactoring",
    "spike",
    "issue",
];

/// The states of a Work Item, as the filter names them (FR-VIEW-042).
pub const WORK_ITEM_STATES: [&str; 2] = ["open", "closed"];

/// The types of a comment (FR-CMT-003).
pub const COMMENT_KINDS: [&str; 15] = [
    "HYPOTHESIS",
    "TEST",
    "FINDING",
    "DECISION",
    "PROGRESS",
    "UPDATE",
    "NOTE",
    "QUESTION",
    "FOLLOW-UP",
    "BLOCKER",
    "HANDOFF",
    "ASSUMPTION",
    "RISK",
    "REVIEW",
    "DEBT",
];

/// The project roles (FR-ACC-002).
pub const ROLES: [&str; 3] = ["owner", "member", "viewer"];

/// The orders of a list, the default first (web-api.md W3).
pub const ORDERS: [&str; 2] = ["asc", "desc"];

/// The sides of the neighbour card of a move (FR-KBN-026).
pub const CARD_SIDES: [&str; 2] = ["before", "after"];

/// The ends of a column in a reorder (FR-KBN-043).
pub const COLUMN_ENDS: [&str; 2] = ["start", "end"];

/// The elements of a page when the request gives no `limit` (FR-PLT-024).
pub const PAGE_LIMIT_DEFAULT: u16 = 50;

/// The largest `limit` (FR-PLT-024).
pub const PAGE_LIMIT_MAX: u16 = 200;

/// The largest WIP limit; the smallest is 1 (FR-KBN-036).
pub const WIP_LIMIT_MAX: u16 = 65_535;

/// The most tag columns of a board (FR-KBN-024).
pub const BOARD_TAG_COLUMNS_MAX: usize = 50;

/// The most characters of a title (FR-WI-025).
pub const TITLE_MAX: usize = 200;

/// The most characters of the name and of the value of a tag (FR-TAG-014).
pub const TAG_TEXT_MAX: usize = 50;

/// The fewest characters of a user search term (FR-ACC-020).
pub const SEARCH_TERM_MIN: usize = 2;

/// The most tokens of a filter (FR-VIEW-044).
pub const FILTER_TOKENS_MAX: usize = 20;

/// The most values of a filter token (FR-VIEW-044).
pub const FILTER_VALUES_MAX: usize = 50;

/// The most Work Items of a bulk edit, a bulk assignment or a bulk unassignment (FR-VIEW-098).
pub const BULK_ITEMS_MAX: u32 = 100;

/// The minutes a login code, and so a pending login, stays valid (FR-AUTH-052, FR-AUTH-066).
pub const LOGIN_MINUTES: u32 = 10;
