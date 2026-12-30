//! The lists of values and the limits that a client shows in its help (layered-architecture.md
//! LA36; cli.md, Local validation). A client shows them and enforces none: the server refuses a
//! value outside them.
//!
//! They repeat what the business layer decides, which this crate cannot name:
//! `planner-server/tests/integration/limits.rs` compares each one with it.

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

/// The states of a Sprint, as the Sprint list filters by them (BR-SPR-004).
pub const SPRINT_STATES: [&str; 3] = ["planned", "active", "closed"];

/// The states of a Release, as the Release list filters by them: without and with a `releaseddt`
/// (BR-REL-003).
pub const RELEASE_STATES: [&str; 2] = ["unreleased", "released"];

/// The types of a tag, as the tag list filters by them: without and with a `value` (BR-TAG-004).
pub const TAG_TYPES: [&str; 2] = ["simple", "scoped"];

/// The actions of an audit entry, as the audit list filters by them (BR-AUD-003).
pub const AUDIT_ACTIONS: [&str; 3] = ["create", "modify", "delete"];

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
pub const PAGE_LIMIT_DEFAULT: u16 = 100;

/// The cards of a board column when the request gives no `limit`, and the first ones of a board
/// (FR-PLT-033).
pub const CARD_LIMIT_DEFAULT: u16 = 50;

/// The largest `limit` (FR-PLT-024).
pub const PAGE_LIMIT_MAX: u16 = 1_000;

/// The first date that a field accepts, in UTC (FR-PLT-037).
pub const DATE_FIRST: &str = "1000-01-01";

/// The last date that a field accepts, in UTC (FR-PLT-037).
pub const DATE_LAST: &str = "9999-12-31";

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

/// The special values of a field of the filter under an operator (FR-VIEW-039, FR-VIEW-042): the
/// field, the operator as its suggestions name it (`eq`, `not`, `or`), and the values, exact. A
/// field and an operator that are not here take none.
pub const FILTER_SPECIAL_VALUES: [(&str, &str, &[&str]); 9] = [
    ("assignee", "eq", &["None", "Any", "Me"]),
    ("assignee", "not", &["Me"]),
    ("assignee", "or", &["Me"]),
    ("tag", "eq", &["None", "Any"]),
    ("sprint", "eq", &["None", "Any", "Current"]),
    ("sprint", "not", &["Current"]),
    ("release", "eq", &["None", "Any", "Unreleased", "Released"]),
    ("release", "not", &["Unreleased", "Released"]),
    ("parent", "eq", &["None", "Any"]),
];

/// The special value of no assignee, one of those above.
pub const FILTER_NO_ASSIGNEE: &str = "None";

/// The special values that `field` takes under the operator `op` ([`FILTER_SPECIAL_VALUES`]).
#[must_use]
pub fn filter_special_values(field: &str, op: &str) -> &'static [&'static str] {
    FILTER_SPECIAL_VALUES
        .iter()
        .find(|(f, o, _)| *f == field && *o == op)
        .map_or(&[], |(_, _, values)| values)
}

/// The characters of a `DEVICE-ID`, no more and no fewer (FR-AUTH-013).
pub const DEVICE_ID_LEN: usize = 24;

/// The characters of a credential after its prefix (security.md SE4).
pub const CREDENTIAL_BODY_LEN: usize = 43;

/// The most results of a user search (FR-ACC-020).
pub const USER_SEARCH_RESULTS: u16 = 20;

/// The days without use after which a login token expires (FR-AUTH-026).
pub const REFRESH_DAYS: u32 = 30;

/// The most mebibytes of a photo file (FR-IDN-006).
pub const PHOTO_MIB: usize = 2;

/// The most Work Items of a bulk edit, a bulk assignment or a bulk unassignment (FR-VIEW-098).
pub const BULK_ITEMS_MAX: u32 = 100;

/// The minutes a login code, and so a pending login, stays valid (FR-AUTH-052, FR-AUTH-066).
pub const LOGIN_MINUTES: u32 = 10;
