//! What a refusal names besides the rule (FR-PLT-010, FR-PLT-034; architecture.md Error messages,
//! Data named): the one place that turns the data of a [`BusinessError`] into text, for the alert,
//! the message of a field, the lines of a bulk edit and the error page.
//!
//! The data is that of the extension members of the WEB API ([`crate::error`]), shown as the
//! business layer gives it: nothing is read or worked out here. The `match` of [`of_extension`] has
//! no wildcard and the names of a field are taken apart without `..`, so data added to a refusal
//! does not compile until it has its text here.
//!
//! [`BusinessError`]: planner_business_contracts::error::BusinessError

use std::fmt;
use std::slice;

use planner_business_contracts::dto::BoardColumnSummary;
use planner_business_contracts::error::{DateRange, ErrorExtension, FieldError};
use planner_domain::enums::{Role, WorkItemKind};

/// One kind of thing that a refusal names, written `<label>: <values>.`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
    /// What the values are.
    pub label: &'static str,
    /// The values.
    pub values: Values<'a>,
}

/// The values of a [`Named`], written with commas between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Values<'a> {
    /// Work Items, as `#<id>`.
    WorkItems(&'a [u32]),
    /// A Sprint, as `#<id>`.
    Sprint(u32),
    /// A Release, as `#<id>`.
    Release(u32),
    /// Users, as `#<id>`.
    Users(&'a [u32]),
    /// Kinds of Work Items; `none` for no kind.
    Kinds(&'a [WorkItemKind]),
    /// A role; `none` for a user without one.
    Role(Option<Role>),
    /// Texts as they are.
    Texts(&'a [String]),
    /// The columns of a board: the written form of the tag, or `open` or `closed`.
    Columns(&'a [BoardColumnSummary]),
    /// A field of the filter and its value.
    Filter(&'static str, &'a str),
    /// A value as given.
    Given(&'a str),
    /// A number.
    Number(u32),
    /// The first and the last date accepted.
    Dates(DateRange),
}

/// `values` with `, ` between them, each written by `write`.
fn joined<T>(
    f: &mut fmt::Formatter<'_>,
    values: &[T],
    write: impl Fn(&mut fmt::Formatter<'_>, &T) -> fmt::Result,
) -> fmt::Result {
    for (at, value) in values.iter().enumerate() {
        if at > 0 {
            f.write_str(", ")?;
        }
        write(f, value)?;
    }
    Ok(())
}

impl fmt::Display for Values<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkItems(ids) | Self::Users(ids) => joined(f, ids, |f, id| write!(f, "#{id}")),
            Self::Sprint(id) | Self::Release(id) => write!(f, "#{id}"),
            Self::Kinds([]) | Self::Role(None) => f.write_str("none"),
            Self::Kinds(kinds) => joined(f, kinds, |f, kind| f.write_str(kind.as_str())),
            Self::Role(Some(role)) => f.write_str(role.as_str()),
            Self::Texts(texts) => joined(f, texts, |f, text| f.write_str(text)),
            Self::Columns(columns) => joined(f, columns, |f, column| match &column.tag {
                None => f.write_str(column.kind.as_str()),
                Some(tag) => {
                    f.write_str(tag.name.as_str())?;
                    tag.value
                        .as_ref()
                        .map_or(Ok(()), |value| write!(f, "::{}", value.as_str()))
                }
            }),
            Self::Filter(field, value) => write!(f, "{field} \"{value}\""),
            Self::Given(value) => f.write_str(value),
            Self::Number(number) => write!(f, "{number}"),
            Self::Dates(DateRange { from, to }) => {
                write!(f, "{} to {}", from.format(), to.format())
            }
        }
    }
}

impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}.", self.label, self.values)
    }
}

/// What a refusal names: up to two kinds of things.
pub type Names<'a> = [Option<Named<'a>>; 2];

/// What `extension` names.
#[must_use]
pub fn of_extension(extension: &ErrorExtension) -> Names<'_> {
    let named = |label, values| Some(Named { label, values });
    let one = |label, values| [named(label, values), None];
    let items = |label, ids| one(label, Values::WorkItems(ids));
    match extension {
        ErrorExtension::Columns(columns) => {
            one("Columns that hold this card", Values::Columns(columns))
        }
        ErrorExtension::ParentNotAllowed {
            child_kind,
            allowed_parent_kinds,
        } => [
            named("Its kind", Values::Kinds(slice::from_ref(child_kind))),
            named(
                "Kinds allowed as parent",
                Values::Kinds(allowed_parent_kinds),
            ),
        ],
        ErrorExtension::OpenChildren(ids) => items("Open children", ids),
        ErrorExtension::BlockingIssues(ids) => items("Open Issues", ids),
        ErrorExtension::MatchingUsers(ids) => {
            one("Users with this e-mail address", Values::Users(ids))
        }
        ErrorExtension::OpenItems(ids) => items("Open Work Items", ids),
        ErrorExtension::ActiveSprint(id) => one("Active Sprint", Values::Sprint(*id)),
        ErrorExtension::Parent(id) => items("Parent", slice::from_ref(id)),
        ErrorExtension::ClosedItems(ids) => items("Closed Work Items", ids),
        ErrorExtension::Frozen {
            closed_sprint,
            released_release,
        } => [closed(*closed_sprint), released(*released_release)],
        ErrorExtension::ClosedSprint(id) => [closed(*id), None],
        ErrorExtension::ReleasedRelease(id) => [released(*id), None],
        ErrorExtension::AssignedItems(ids) => items("Assigned Work Items", ids),
        ErrorExtension::CurrentRole(role) => one("Current role", Values::Role(Some(*role))),
        ErrorExtension::RoleRefusal {
            caller_role,
            required_role,
        } => [
            named("Your role", Values::Role(*caller_role)),
            named("Role needed", Values::Role(Some(*required_role))),
        ],
        ErrorExtension::UserId(id) => one("User", Values::Users(slice::from_ref(id))),
        ErrorExtension::FilterValue { field, value } => {
            one("In the filter", Values::Filter(field, value))
        }
        ErrorExtension::MissingReference { field, given } => one(
            match *field {
                "sprint" => "Sprint",
                "release" => "Release",
                "parent" => "Parent",
                _ => NO_SUCH_TAG,
            },
            Values::Texts(given),
        ),
        ErrorExtension::MissingTags(tags) => one(NO_SUCH_TAG, Values::Texts(tags)),
        ErrorExtension::ConflictingTags(tags) => {
            one("Tags with the same name", Values::Texts(tags))
        }
        ErrorExtension::ConflictingItems(ids) => items("Work Items", ids),
    }
}

/// What the tags that do not exist are, by id or by written form (FR-TAG-021).
const NO_SUCH_TAG: &str = "Tags that this project does not have";

/// The closed Sprint of the Work Item, when it is in one.
fn closed(id: Option<u32>) -> Option<Named<'static>> {
    id.map(|id| Named {
        label: "Closed Sprint",
        values: Values::Sprint(id),
    })
}

/// The released Release of the Work Item, when it is in one.
fn released(id: Option<u32>) -> Option<Named<'static>> {
    id.map(|id| Named {
        label: "Released Release",
        values: Values::Release(id),
    })
}

/// What a field error names besides its field; `message` is the text
/// it follows, which may state the limit itself.
#[must_use]
pub fn of_field<'a>(error: &'a FieldError, message: &str) -> [Option<Named<'a>>; 5] {
    // Without `..`: a member added to the entry needs its text here.
    let FieldError {
        field: _,
        code: _,
        requirement: _,
        value,
        work_items,
        duplicates,
        limit,
        accepted,
    } = error;
    [
        value
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| ("Value", Values::Given(v))),
        work_items
            .as_deref()
            .map(|ids| ("Work Items", Values::WorkItems(ids))),
        duplicates
            .as_deref()
            .map(|ids| ("Work Items", Values::WorkItems(ids))),
        limit
            .filter(|limit| !message.contains(&limit.to_string()))
            .map(|limit| ("Limit", Values::Number(limit))),
        accepted
            .filter(|dates| {
                ![dates.from, dates.to]
                    .iter()
                    .all(|date| message.contains(&date.format()))
            })
            .map(|dates| ("Dates accepted", Values::Dates(dates))),
    ]
    .map(|named| named.map(|(label, values)| Named { label, values }))
}

/// `message` followed by the sentences of `names`.
#[must_use]
pub fn sentence<'a>(message: &str, names: impl IntoIterator<Item = Option<Named<'a>>>) -> String {
    use fmt::Write as _;
    let mut text = message.to_owned();
    for named in names.into_iter().flatten() {
        // Writing to a `String` does not fail.
        let _ = write!(text, " {named}");
    }
    text
}

#[cfg(test)]
mod tests {
    use planner_business_contracts::error::FieldCode;
    use planner_domain::entities::Tag;
    use planner_domain::enums::BoardColumnKind;
    use planner_domain::ids::{BoardColumnId, TagId};
    use planner_domain::values::{TagName, TagValue};

    use super::*;

    /// The sentences that follow a message for `extension`.
    fn text(extension: &ErrorExtension) -> String {
        sentence("", of_extension(extension))
            .trim_start()
            .to_owned()
    }

    /// The value `given` of `field` of a bulk edit, which names nothing.
    fn missing(field: &'static str, given: &str) -> ErrorExtension {
        ErrorExtension::MissingReference {
            field,
            given: vec![given.to_owned()],
        }
    }

    /// A column of kind `kind`, with the tag `priority::<value>` when there is a value.
    fn column(kind: BoardColumnKind, value: Option<&str>) -> BoardColumnSummary {
        BoardColumnSummary {
            id: BoardColumnId::new(2),
            kind,
            tag: value.map(|value| Tag {
                id: TagId::new(4),
                name: TagName::new("priority").expect("name"),
                value: Some(TagValue::new(value).expect("value")),
                color: None,
                desc: None,
            }),
            wip_limit: None,
            wip_exceeded: false,
        }
    }

    /// FR-PLT-010: the text of every extension.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one table, one row per extension")]
    fn every_extension_has_its_text() {
        use ErrorExtension as E;
        for (extension, expected) in [
            (
                E::Columns(vec![
                    column(BoardColumnKind::Open, None),
                    column(BoardColumnKind::Tag(TagId::new(4)), Some("low")),
                ]),
                "Columns that hold this card: open, priority::low.",
            ),
            (
                E::ParentNotAllowed {
                    child_kind: WorkItemKind::Task,
                    allowed_parent_kinds: vec![WorkItemKind::UserStory, WorkItemKind::Task],
                },
                "Its kind: task. Kinds allowed as parent: userstory, task.",
            ),
            (
                E::ParentNotAllowed {
                    child_kind: WorkItemKind::Epic,
                    allowed_parent_kinds: Vec::new(),
                },
                "Its kind: epic. Kinds allowed as parent: none.",
            ),
            (E::OpenChildren(vec![4, 5]), "Open children: #4, #5."),
            (E::BlockingIssues(vec![6]), "Open Issues: #6."),
            (
                E::MatchingUsers(vec![4, 9]),
                "Users with this e-mail address: #4, #9.",
            ),
            (E::OpenItems(vec![1, 2]), "Open Work Items: #1, #2."),
            (E::ActiveSprint(2), "Active Sprint: #2."),
            (E::Parent(7), "Parent: #7."),
            (E::ClosedItems(vec![8]), "Closed Work Items: #8."),
            (
                E::Frozen {
                    closed_sprint: Some(1),
                    released_release: Some(3),
                },
                "Closed Sprint: #1. Released Release: #3.",
            ),
            (
                E::Frozen {
                    closed_sprint: None,
                    released_release: Some(3),
                },
                "Released Release: #3.",
            ),
            (E::ClosedSprint(Some(1)), "Closed Sprint: #1."),
            (E::ClosedSprint(None), ""),
            (E::ReleasedRelease(Some(3)), "Released Release: #3."),
            (E::AssignedItems(vec![4]), "Assigned Work Items: #4."),
            (E::CurrentRole(Role::Viewer), "Current role: viewer."),
            (
                E::RoleRefusal {
                    caller_role: Some(Role::Viewer),
                    required_role: Role::Member,
                },
                "Your role: viewer. Role needed: member.",
            ),
            (
                E::RoleRefusal {
                    caller_role: None,
                    required_role: Role::Owner,
                },
                "Your role: none. Role needed: owner.",
            ),
            (E::UserId(35), "User: #35."),
            (
                E::FilterValue {
                    field: "tag",
                    value: "nope".to_owned(),
                },
                "In the filter: tag \"nope\".",
            ),
            (missing("sprint", "9"), "Sprint: 9."),
            (missing("release", "9"), "Release: 9."),
            (missing("parent", "9"), "Parent: 9."),
            (
                missing("add_tags", "nope"),
                "Tags that this project does not have: nope.",
            ),
            (
                E::MissingTags(vec!["7".to_owned(), "nope".to_owned()]),
                "Tags that this project does not have: 7, nope.",
            ),
            (
                E::ConflictingTags(vec!["p::1".to_owned(), "p::2".to_owned()]),
                "Tags with the same name: p::1, p::2.",
            ),
            (E::ConflictingItems(vec![7, 9]), "Work Items: #7, #9."),
        ] {
            assert_eq!(text(&extension), expected, "{extension:?}");
        }
    }

    /// FR-KBN-025, FR-VIEW-036, FR-VIEW-044: a field names its value, cards and limit, the limit
    /// once.
    #[test]
    fn a_field_names_its_data() {
        let error = |code| FieldError::new("x", code, "FR-X-001");
        for (error, message, expected) in [
            (error(FieldCode::Required), "M.", "M."),
            (error(FieldCode::Malformed).with_value(" "), "M.", "M."),
            (
                error(FieldCode::Malformed).with_value("newest"),
                "M.",
                "M. Value: newest.",
            ),
            (
                error(FieldCode::NotInColumn).with_work_items([12, 3]),
                "M.",
                "M. Work Items: #3, #12.",
            ),
            (
                error(FieldCode::Repeated).with_duplicates([11]),
                "M.",
                "M. Work Items: #11.",
            ),
            (
                error(FieldCode::LimitExceeded).with_limit(20),
                "M.",
                "M. Limit: 20.",
            ),
            (
                error(FieldCode::LimitExceeded).with_limit(100),
                "At most 100 Work Items.",
                "At most 100 Work Items.",
            ),
            (
                error(FieldCode::OutOfRange).with_accepted(DateRange::ACCEPTED),
                "M.",
                "M. Dates accepted: 1000-01-01 to 9999-12-31.",
            ),
            (
                error(FieldCode::OutOfRange).with_accepted(DateRange::ACCEPTED),
                "From 1000-01-01 to 9999-12-31.",
                "From 1000-01-01 to 9999-12-31.",
            ),
        ] {
            assert_eq!(sentence(message, of_field(&error, message)), expected);
        }
    }
}
