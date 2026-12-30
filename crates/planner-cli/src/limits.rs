//! The lists and the limits that the help and `planner schema` show (cli.md, Local validation;
//! layered-architecture.md LA36). They come from `planner-api-types` and the CLI enforces none:
//! the server refuses a value outside them.

use std::sync::LazyLock;

use clap::builder::{PossibleValue, StringValueParser, StyledStr, TypedValueParser};
use planner_api_types::limits;

/// A value of a list, as given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice(pub String);

/// A parser that shows the values of a list and accepts any other.
#[derive(Debug, Clone, Copy)]
pub struct Listed {
    values: &'static [&'static str],
    describe: fn(&str) -> &'static str,
}

/// The parser of an option that takes one of `values`, each described by `describe` (an empty text
/// for none).
pub const fn listed(values: &'static [&'static str], describe: fn(&str) -> &'static str) -> Listed {
    Listed { values, describe }
}

impl TypedValueParser for Listed {
    type Value = Choice;

    fn parse_ref(
        &self,
        command: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<Choice, clap::Error> {
        StringValueParser::new()
            .parse_ref(command, arg, value)
            .map(Choice)
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        Some(Box::new(self.values.iter().map(|value| {
            let shown = PossibleValue::new(*value);
            match (self.describe)(value) {
                "" => shown,
                text => shown.help(text),
            }
        })))
    }
}

/// The parser of a Work Item kind.
pub const KIND: Listed = listed(&limits::WORK_ITEM_KINDS, |kind| match kind {
    "epic" => {
        "Epic: a large business initiative that cannot be delivered within one Sprint; broken down \
         into Features (BR-WI-001)"
    }
    "feature" => {
        "Feature: a software component that delivers clear value to the end user, usually within one \
         Release (BR-WI-002)"
    }
    "userstory" => {
        "User Story: a user need from that user's point of view: who, what and why (BR-WI-003)"
    }
    "task" => {
        "Task: the technical breakdown of a User Story, Defect, Refactoring or Spike: the actual \
         work (BR-WI-004)"
    }
    "defect" => {
        "Defect: a problem or failure that makes the software behave differently from what is \
         expected (BR-WI-005)"
    }
    "refactoring" => {
        "Refactoring: internal work on code quality, performance or architecture without visible \
         behaviour change: technical debt (BR-WI-006)"
    }
    "spike" => {
        "Spike: research or a prototype, needed before the real work can be estimated (BR-WI-007)"
    }
    "issue" => "Issue: a Work Item that blocks the progress of the team's work (BR-WI-008)",
    _ => "",
});

/// The parser of a Work Item state.
pub const STATE: Listed = listed(&limits::WORK_ITEM_STATES, |state| match state {
    "open" => "Open Work Items: closeddt is null",
    "closed" => "Closed Work Items: closeddt is set",
    _ => "",
});

/// The parser of a Sprint state.
pub const SPRINT_STATE: Listed = listed(&limits::SPRINT_STATES, |state| match state {
    "planned" => "Planned Sprints: not started yet",
    "active" => "The active Sprint: at most one per project",
    "closed" => "Closed Sprints",
    _ => "",
});

/// The parser of a Release state.
pub const RELEASE_STATE: Listed = listed(&limits::RELEASE_STATES, |state| match state {
    "unreleased" => "Unreleased Releases: releaseddt is null",
    "released" => "Released Releases: releaseddt is set",
    _ => "",
});

/// The parser of a tag type.
pub const TAG_TYPE: Listed = listed(&limits::TAG_TYPES, |tag_type| match tag_type {
    "simple" => "Simple tags: value is null; the written form is `name`",
    "scoped" => "Scoped tags: value is set; the written form is `name::value`",
    _ => "",
});

/// The parser of the action of an audit entry.
pub const ACTION: Listed = listed(&limits::AUDIT_ACTIONS, |action| match action {
    "create" => "Entries of an object created",
    "modify" => "Entries of an object modified: the ones that carry changes",
    "delete" => "Entries of an object deleted",
    _ => "",
});

/// The parser of a project role.
pub const ROLE: Listed = listed(&limits::ROLES, |role| match role {
    "owner" => "Everything a member can, and also changes the project's settings (FR-ACC-003)",
    "member" => {
        "Uses the project: Work Items, comments, tags, Sprints, Releases, card moves (FR-ACC-004)"
    }
    "viewer" => "Consults everything in the project and modifies nothing (FR-ACC-005)",
    _ => "",
});

/// The parser of the order of a list.
pub const ORDER: Listed = listed(&limits::ORDERS, |order| match order {
    "asc" => "Ascending",
    "desc" => "Descending; `--offset` then counts from the end of the ascending list",
    _ => "",
});

/// The parser of the side of the `--anchor` of a card move.
pub const CARD_SIDE: Listed = listed(&limits::CARD_SIDES, |side| match side {
    "before" => "Immediately before the anchor card",
    "after" => "Immediately after the anchor card",
    _ => "",
});

/// The parser of the side of the `--anchor` of a column move.
pub const COLUMN_SIDE: Listed = listed(&limits::CARD_SIDES, |side| match side {
    "before" => "Immediately before the anchor column",
    "after" => "Immediately after the anchor column",
    _ => "",
});

/// The parser of the end of a column in a reorder.
pub const COLUMN_END: Listed = listed(&limits::COLUMN_ENDS, |end| match end {
    "start" => "First in the column",
    "end" => "Last in the column",
    _ => "",
});

/// The parser of a comment type.
pub const COMMENT_KIND: Listed = listed(&limits::COMMENT_KINDS, |kind| match kind {
    "HYPOTHESIS" => {
        "Something to verify or evaluate: a probable explanation or an unvalidated approach; always \
         requires a decision"
    }
    "TEST" => "Result of tests that were run: what happened and how",
    "FINDING" => "A fact observed or discovered during the work, backed by evidence",
    "DECISION" => "A choice that was made, with the alternatives considered and the justification",
    "PROGRESS" => "Concrete progress on the Work Item: what has been done since the last entry",
    "UPDATE" => {
        "A change to the Work Item's scope, requirements, priority or context; not work done"
    }
    "NOTE" => "Free context or reference information (links, observations) that fits no other type",
    "QUESTION" => "An open question that needs an answer for the work to proceed correctly",
    "FOLLOW-UP" => {
        "Work identified for later, outside the current scope; may become a new Work Item"
    }
    "BLOCKER" => "Something currently preventing progress on this Work Item, and why",
    "HANDOFF" => "Handing the Work Item over to another person: current state, context, next steps",
    "ASSUMPTION" => "A premise accepted as true without verification so the work can proceed",
    "RISK" => "A problem that has not happened yet but may, with its impact and mitigation",
    "REVIEW" => "Result of a review of the work: what was reviewed, observations, verdict",
    "DEBT" => "Existing technical debt identified while working; may become a Refactoring",
    _ => "",
});

/// The names that a text of the help or of `planner schema` writes in braces, each with its text.
static NAMES: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    vec![
        ("{work-item-kinds}", limits::WORK_ITEM_KINDS.join("|")),
        ("{comment-kinds}", limits::COMMENT_KINDS.join("|")),
        ("{roles}", limits::ROLES.join("|")),
        (
            "{page-limit-default}",
            limits::PAGE_LIMIT_DEFAULT.to_string(),
        ),
        ("{page-limit-max}", limits::PAGE_LIMIT_MAX.to_string()),
        (
            "{card-limit-default}",
            limits::CARD_LIMIT_DEFAULT.to_string(),
        ),
        ("{date-first}", limits::DATE_FIRST.to_owned()),
        ("{date-last}", limits::DATE_LAST.to_owned()),
        ("{wip-limit-max}", limits::WIP_LIMIT_MAX.to_string()),
        (
            "{board-tag-columns-max}",
            limits::BOARD_TAG_COLUMNS_MAX.to_string(),
        ),
        ("{title-max}", limits::TITLE_MAX.to_string()),
        ("{tag-text-max}", limits::TAG_TEXT_MAX.to_string()),
        ("{search-term-min}", limits::SEARCH_TERM_MIN.to_string()),
        ("{filter-tokens-max}", limits::FILTER_TOKENS_MAX.to_string()),
        ("{filter-values-max}", limits::FILTER_VALUES_MAX.to_string()),
        ("{bulk-items-max}", limits::BULK_ITEMS_MAX.to_string()),
        ("{login-minutes}", limits::LOGIN_MINUTES.to_string()),
        (
            "{user-search-results}",
            limits::USER_SEARCH_RESULTS.to_string(),
        ),
        ("{refresh-days}", limits::REFRESH_DAYS.to_string()),
        ("{photo-mib}", limits::PHOTO_MIB.to_string()),
        ("{filter-special-values}", special_values().join(", ")),
    ]
});

/// Every special value of the filter, once.
fn special_values() -> Vec<&'static str> {
    let mut found = Vec::new();
    for value in limits::FILTER_SPECIAL_VALUES
        .iter()
        .flat_map(|(_, _, values)| *values)
    {
        if !found.contains(value) {
            found.push(*value);
        }
    }
    found
}

/// `text` with the lists and the limits it names in braces written out.
#[must_use]
pub fn fill(text: &str) -> String {
    NAMES.iter().fold(text.to_owned(), |text, (name, value)| {
        text.replace(name, value)
    })
}

/// `value` with every text of it filled ([`fill`]).
pub fn fill_json(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(text) if text.contains('{') => *text = fill(text),
        serde_json::Value::Array(items) => items.iter_mut().for_each(fill_json),
        serde_json::Value::Object(members) => members.values_mut().for_each(fill_json),
        _ => {}
    }
}

/// `command` and its subcommands with their help filled ([`fill`]).
#[must_use]
pub fn fill_help(mut command: clap::Command) -> clap::Command {
    let filled = |text: Option<&StyledStr>| {
        text.map(ToString::to_string)
            .filter(|text| text.contains('{'))
            .map(|text| fill(&text))
    };
    if let Some(about) = filled(command.get_about()) {
        command = command.about(about);
    }
    if let Some(about) = filled(command.get_long_about()) {
        command = command.long_about(about);
    }
    let subcommands: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .collect();
    for name in subcommands {
        command = command.mut_subcommand(name, fill_help);
    }
    command.mut_args(|mut arg| {
        if let Some(help) = filled(arg.get_help()) {
            arg = arg.help(help);
        }
        if let Some(help) = filled(arg.get_long_help()) {
            arg = arg.long_help(help);
        }
        arg
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value of a list has its description in the help.
    #[test]
    fn every_listed_value_is_described() {
        for list in [
            KIND,
            STATE,
            SPRINT_STATE,
            RELEASE_STATE,
            TAG_TYPE,
            ROLE,
            ORDER,
            CARD_SIDE,
            COLUMN_SIDE,
            COLUMN_END,
            COMMENT_KIND,
        ] {
            for value in list.values {
                assert_ne!((list.describe)(value), "", "{value}");
            }
        }
    }

    #[test]
    fn a_text_gets_the_limits_it_names() {
        assert_eq!(fill("1 to {page-limit-max}; {other}"), "1 to 1000; {other}");
    }
}
