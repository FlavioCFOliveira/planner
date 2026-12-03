//! The catalogue of field-error messages of the WEBSITE error fragment (architecture.md Error
//! display, Field messages; web-api.md WEBSITE routes, Refusals).
//!
//! `BusinessError` and the `/api/v1` problem details carry no message member: for a
//! `VALIDATION_FAILED` refusal the presentation layer derives the text of each refused field
//! from the field error's `code`, `field` and `requirement` through this catalogue. Lookup order:
//! (`code`, `field`, `requirement`), then (`code`, `field`), then (`code`). Every code of the
//! closed set of web-api.md Field-error codes has a generic entry; an unknown code reads
//! [`UNKNOWN_CODE`] (A18).

/// The message of a field error whose `code` is not in the closed set (A18).
pub const UNKNOWN_CODE: &str = "This value was refused.";

/// One catalogue entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FieldMessage {
    /// The field error's `code` (web-api.md Errors).
    code: &'static str,
    /// The refused field; `None` for the generic entry of `code`.
    field: Option<&'static str>,
    /// The field error's `requirement`; `None` matches any requirement.
    requirement: Option<&'static str>,
    /// The message shown.
    text: &'static str,
}

/// An entry for `code` on any field.
const fn generic(code: &'static str, text: &'static str) -> FieldMessage {
    FieldMessage {
        code,
        field: None,
        requirement: None,
        text,
    }
}

/// An entry for `code` on `field`, whatever the requirement.
const fn on(code: &'static str, field: &'static str, text: &'static str) -> FieldMessage {
    FieldMessage {
        code,
        field: Some(field),
        requirement: None,
        text,
    }
}

/// An entry for `code` on `field` citing `requirement`.
const fn cited(
    code: &'static str,
    field: &'static str,
    requirement: &'static str,
    text: &'static str,
) -> FieldMessage {
    FieldMessage {
        code,
        field: Some(field),
        requirement: Some(requirement),
        text,
    }
}

const DATE: &str = "Enter a date as YYYY-MM-DD.";
const FROM_LIST: &str = "Choose a value from the list.";
const WHOLE_NUMBER: &str = "Enter a whole number.";
const AT_MOST_200: &str = "Use at most 200 characters.";
const AT_MOST_64: &str = "Use at most 64 characters.";
const LONG_TEXT: &str = "The text is too long: the limit is 16,777,215 bytes.";
const TAG_TEXT: &str = "Use 1 to 50 characters: lower-case letters, digits, _ or -.";
const EXPIRY: &str = "Enter a whole number of days from 1 to 365.";
const DROP_POSITION: &str = "The drop position is incomplete.";

/// The rows of architecture.md Field messages, one entry per field and requirement.
const FIELD_MESSAGES: &[FieldMessage] = &[
    generic("REQUIRED", "Enter a value."),
    on("REQUIRED", "kind", "Choose a kind."),
    on("REQUIRED", "role", "Choose a role."),
    on("REQUIRED", "user", "Choose a user."),
    on("REQUIRED", "owners", "Choose at least one owner."),
    cited(
        "REQUIRED",
        "project",
        "DM6",
        "Choose a permission for at least one project.",
    ),
    on("REQUIRED", "anchor", DROP_POSITION),
    on("REQUIRED", "place", DROP_POSITION),
    generic("TOO_LONG", "The value is too long."),
    on("TOO_LONG", "title", AT_MOST_200),
    cited("TOO_LONG", "name", "FR-SPR-024", AT_MOST_200),
    cited("TOO_LONG", "name", "FR-REL-021", AT_MOST_200),
    cited("TOO_LONG", "name", "FR-KBN-022", AT_MOST_200),
    on("TOO_LONG", "displayname", AT_MOST_200),
    cited("TOO_LONG", "name", "FR-IDN-022", AT_MOST_64),
    on("TOO_LONG", "email", AT_MOST_64),
    on("TOO_LONG", "desc", LONG_TEXT),
    on("TOO_LONG", "goal", LONG_TEXT),
    on("TOO_LONG", "text", LONG_TEXT),
    on("TOO_LONG", "photo", "Choose a file of at most 2 MiB."),
    generic("TOO_SHORT", "Enter at least 2 characters."),
    generic("MALFORMED", "Check the format of this value."),
    cited("MALFORMED", "name", "FR-TAG-012", TAG_TEXT),
    cited("MALFORMED", "name", "FR-TAG-014", TAG_TEXT),
    cited("MALFORMED", "value", "FR-TAG-012", TAG_TEXT),
    cited("MALFORMED", "value", "FR-TAG-014", TAG_TEXT),
    cited(
        "MALFORMED",
        "name",
        "FR-PRJ-005",
        "Start with a lower-case letter, then use up to 49 lower-case letters, digits or _.",
    ),
    on(
        "MALFORMED",
        "deviceid",
        "Enter exactly 24 letters or digits.",
    ),
    on("MALFORMED", "email", "Enter a valid e-mail address."),
    on("MALFORMED", "color", "Choose a colour."),
    on("MALFORMED", "planstart", DATE),
    on("MALFORMED", "planend", DATE),
    on("MALFORMED", "startdt", DATE),
    on("MALFORMED", "enddt", DATE),
    on("MALFORMED", "plandt", DATE),
    on("MALFORMED", "releaseddt", DATE),
    on(
        "MALFORMED",
        "starteddt",
        "Enter a UTC date and time as YYYY-MM-DDTHH:MM:SS.",
    ),
    on("MALFORMED", "kind", FROM_LIST),
    on("MALFORMED", "role", FROM_LIST),
    on("MALFORMED", "level", FROM_LIST),
    on("MALFORMED", "order", FROM_LIST),
    on("MALFORMED", "place", FROM_LIST),
    on("MALFORMED", "sprint", FROM_LIST),
    on("MALFORMED", "release", FROM_LIST),
    on("MALFORMED", "user", FROM_LIST),
    on("MALFORMED", "owners", FROM_LIST),
    on("MALFORMED", "tags", FROM_LIST),
    on("MALFORMED", "parent", WHOLE_NUMBER),
    on("MALFORMED", "wiid", WHOLE_NUMBER),
    on("MALFORMED", "from", WHOLE_NUMBER),
    on("MALFORMED", "to", WHOLE_NUMBER),
    on("MALFORMED", "anchor", WHOLE_NUMBER),
    on("MALFORMED", "expiry", EXPIRY),
    on("OUT_OF_RANGE", "expiry", EXPIRY),
    generic("OUT_OF_RANGE", "The value is outside the allowed range."),
    on("OUT_OF_RANGE", "limit", "Use a page size of at most 200."),
    on(
        "OUT_OF_RANGE",
        "tags",
        "A column position is outside the board.",
    ),
    generic(
        "END_BEFORE_START",
        "The end date must be on or after the start date.",
    ),
    generic("REPEATED", "An entry is given more than once."),
    on("REPEATED", "owners", "An owner is chosen more than once."),
    on("REPEATED", "project", "A project is listed more than once."),
    on("REPEATED", "wiid", "A card is named more than once."),
    generic(
        "NOT_A_PERMUTATION",
        "Name each tag column of the board exactly once.",
    ),
    generic("NOT_IN_COLUMN", "A card named is not in this column."),
    generic("NOT_SETTABLE", "This value cannot be set here."),
    on(
        "NOT_SETTABLE",
        "releaseddt",
        "The release date is set only by releasing the Release.",
    ),
];

/// The message of a field error with `code` on `field` citing `requirement` (A18 lookup
/// order); [`UNKNOWN_CODE`] when the catalogue has no entry for `code`.
#[must_use]
pub fn field_message(code: &str, field: &str, requirement: Option<&str>) -> &'static str {
    lookup(FIELD_MESSAGES, code, field, requirement).unwrap_or(UNKNOWN_CODE)
}

/// [`field_message`] over `entries`, `None` without an entry for `code`.
fn lookup(
    entries: &[FieldMessage],
    code: &str,
    field: &str,
    requirement: Option<&str>,
) -> Option<&'static str> {
    let find = |field: Option<&str>, requirement: Option<&str>| {
        entries
            .iter()
            .find(|e| e.code == code && e.field == field && e.requirement == requirement)
            .map(|e| e.text)
    };
    requirement
        .and_then(|requirement| find(Some(field), Some(requirement)))
        .or_else(|| find(Some(field), None))
        .or_else(|| find(None, None))
}

#[cfg(test)]
mod tests {
    use planner_business_contracts::error::FieldCode;

    use super::{FIELD_MESSAGES, UNKNOWN_CODE, field_message};

    /// The generic message of `code`; the exhaustive `match` fails to compile when a code is
    /// added to the closed set without a catalogue decision (testing.md, Error display).
    fn generic_of(code: FieldCode) -> &'static str {
        match code {
            FieldCode::Required => "Enter a value.",
            FieldCode::TooLong => "The value is too long.",
            FieldCode::TooShort => "Enter at least 2 characters.",
            FieldCode::Malformed => "Check the format of this value.",
            FieldCode::OutOfRange => "The value is outside the allowed range.",
            FieldCode::EndBeforeStart => "The end date must be on or after the start date.",
            FieldCode::Repeated => "An entry is given more than once.",
            FieldCode::NotAPermutation => "Name each tag column of the board exactly once.",
            FieldCode::NotInColumn => "A card named is not in this column.",
            FieldCode::NotSettable => "This value cannot be set here.",
        }
    }

    #[test]
    fn every_code_has_a_generic_entry() {
        for code in FieldCode::ALL {
            let entry = FIELD_MESSAGES
                .iter()
                .find(|e| e.code == code.as_str() && e.field.is_none());
            assert_eq!(entry.map(|e| e.text), Some(generic_of(*code)), "{code}");
            assert_eq!(
                field_message(code.as_str(), "zz-other", Some("FR-X-001")),
                generic_of(*code)
            );
        }
    }

    #[test]
    fn an_unknown_code_reads_the_fallback() {
        assert_eq!(field_message("FIELD_CODE", "name", None), UNKNOWN_CODE);
        assert_eq!(UNKNOWN_CODE, "This value was refused.");
    }

    #[test]
    fn no_entry_is_listed_twice() {
        for (i, a) in FIELD_MESSAGES.iter().enumerate() {
            for b in &FIELD_MESSAGES[i + 1..] {
                assert!(
                    (a.code, a.field, a.requirement) != (b.code, b.field, b.requirement),
                    "{a:?}"
                );
            }
        }
    }

    /// One case per row of architecture.md Field messages: (`code`, `field`, `requirement`)
    /// and the message the lookup returns.
    const ROWS: &[(&str, &str, Option<&str>, &str)] = &[
        ("REQUIRED", "title", Some("FR-PLT-006"), "Enter a value."),
        ("REQUIRED", "kind", Some("FR-WI-005"), "Choose a kind."),
        ("REQUIRED", "role", Some("FR-ACC-009"), "Choose a role."),
        ("REQUIRED", "user", Some("FR-ACC-009"), "Choose a user."),
        (
            "REQUIRED",
            "owners",
            Some("FR-ACC-015"),
            "Choose at least one owner.",
        ),
        (
            "REQUIRED",
            "project",
            Some("DM6"),
            "Choose a permission for at least one project.",
        ),
        ("REQUIRED", "project", Some("FR-AUTH-006"), "Enter a value."),
        (
            "REQUIRED",
            "anchor",
            Some("FR-KBN-026"),
            "The drop position is incomplete.",
        ),
        (
            "REQUIRED",
            "place",
            Some("FR-KBN-026"),
            "The drop position is incomplete.",
        ),
        (
            "TOO_LONG",
            "goal",
            None,
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        ("TOO_LONG", "zz", None, "The value is too long."),
        (
            "TOO_LONG",
            "title",
            Some("FR-WI-025"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-SPR-024"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-REL-021"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-KBN-022"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "displayname",
            Some("FR-IDN-022"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-IDN-022"),
            "Use at most 64 characters.",
        ),
        (
            "TOO_LONG",
            "email",
            Some("FR-IDN-022"),
            "Use at most 64 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-TAG-014"),
            "The value is too long.",
        ),
        (
            "TOO_LONG",
            "desc",
            Some("FR-WI-025"),
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        (
            "TOO_LONG",
            "text",
            Some("FR-CMT-012"),
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        (
            "TOO_LONG",
            "photo",
            Some("FR-IDN-009"),
            "Choose a file of at most 2 MiB.",
        ),
        (
            "TOO_SHORT",
            "q",
            Some("FR-ACC-020"),
            "Enter at least 2 characters.",
        ),
        ("MALFORMED", "zz", None, "Check the format of this value."),
        (
            "MALFORMED",
            "name",
            Some("FR-TAG-012"),
            "Use 1 to 50 characters: lower-case letters, digits, _ or -.",
        ),
        (
            "MALFORMED",
            "value",
            Some("FR-TAG-014"),
            "Use 1 to 50 characters: lower-case letters, digits, _ or -.",
        ),
        (
            "MALFORMED",
            "name",
            Some("FR-PRJ-005"),
            "Start with a lower-case letter, then use up to 49 lower-case letters, digits or _.",
        ),
        (
            "MALFORMED",
            "name",
            Some("FR-X-001"),
            "Check the format of this value.",
        ),
        (
            "MALFORMED",
            "deviceid",
            Some("FR-AUTH-023"),
            "Enter exactly 24 letters or digits.",
        ),
        (
            "MALFORMED",
            "email",
            Some("FR-IDN-022"),
            "Enter a valid e-mail address.",
        ),
        ("MALFORMED", "color", Some("FR-TAG-013"), "Choose a colour."),
        (
            "MALFORMED",
            "planstart",
            None,
            "Enter a date as YYYY-MM-DD.",
        ),
        ("MALFORMED", "planend", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "startdt", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "enddt", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "plandt", None, "Enter a date as YYYY-MM-DD."),
        (
            "MALFORMED",
            "releaseddt",
            None,
            "Enter a date as YYYY-MM-DD.",
        ),
        (
            "MALFORMED",
            "starteddt",
            None,
            "Enter a UTC date and time as YYYY-MM-DDTHH:MM:SS.",
        ),
        ("MALFORMED", "kind", None, "Choose a value from the list."),
        ("MALFORMED", "role", None, "Choose a value from the list."),
        ("MALFORMED", "level", None, "Choose a value from the list."),
        ("MALFORMED", "order", None, "Choose a value from the list."),
        ("MALFORMED", "place", None, "Choose a value from the list."),
        (
            "MALFORMED",
            "sprint",
            Some("FR-SPR-010"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "release",
            Some("FR-REL-006"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "user",
            Some("FR-ACC-009"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "owners",
            Some("FR-ACC-015"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "tags",
            Some("FR-KBN-003"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "parent",
            Some("FR-WI-015"),
            "Enter a whole number.",
        ),
        ("MALFORMED", "wiid", None, "Enter a whole number."),
        ("MALFORMED", "from", None, "Enter a whole number."),
        ("MALFORMED", "to", None, "Enter a whole number."),
        ("MALFORMED", "anchor", None, "Enter a whole number."),
        (
            "MALFORMED",
            "expiry",
            None,
            "Enter a whole number of days from 1 to 365.",
        ),
        (
            "OUT_OF_RANGE",
            "expiry",
            None,
            "Enter a whole number of days from 1 to 365.",
        ),
        (
            "OUT_OF_RANGE",
            "zz",
            None,
            "The value is outside the allowed range.",
        ),
        (
            "OUT_OF_RANGE",
            "limit",
            Some("W3"),
            "Use a page size of at most 200.",
        ),
        (
            "OUT_OF_RANGE",
            "tags",
            Some("FR-KBN-023"),
            "A column position is outside the board.",
        ),
        (
            "END_BEFORE_START",
            "enddt",
            Some("FR-SPR-017"),
            "The end date must be on or after the start date.",
        ),
        ("REPEATED", "zz", None, "An entry is given more than once."),
        (
            "REPEATED",
            "owners",
            None,
            "An owner is chosen more than once.",
        ),
        (
            "REPEATED",
            "project",
            Some("FR-AUTH-006"),
            "A project is listed more than once.",
        ),
        (
            "REPEATED",
            "wiid",
            Some("FR-KBN-025"),
            "A card is named more than once.",
        ),
        (
            "NOT_A_PERMUTATION",
            "tags",
            Some("FR-KBN-023"),
            "Name each tag column of the board exactly once.",
        ),
        (
            "NOT_IN_COLUMN",
            "wiid",
            Some("FR-KBN-025"),
            "A card named is not in this column.",
        ),
        ("NOT_SETTABLE", "zz", None, "This value cannot be set here."),
        (
            "NOT_SETTABLE",
            "releaseddt",
            Some("DM6"),
            "The release date is set only by releasing the Release.",
        ),
    ];

    #[test]
    fn every_row_of_the_message_table_resolves() {
        for (code, field, requirement, text) in ROWS {
            assert_eq!(
                field_message(code, field, *requirement),
                *text,
                "{code} {field} {requirement:?}"
            );
        }
    }

    #[test]
    fn no_message_shows_a_code() {
        for entry in FIELD_MESSAGES {
            for code in FieldCode::ALL {
                assert!(!entry.text.contains(code.as_str()), "{entry:?}");
            }
        }
    }
}
