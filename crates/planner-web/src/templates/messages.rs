//! The catalogue of field-error messages of the WEBSITE error fragment (web-api.md WEBSITE
//! routes, Refusals).
//!
//! `BusinessError` and the `/api/v1` problem details carry no message member: for a
//! `VALIDATION_FAILED` refusal the presentation layer derives the text of each refused field
//! from the field error's `code` and `requirement` through this catalogue. A field error with
//! no entry is shown by its `code` and `requirement` alone.

/// One catalogue entry: the text shown for a field error with `code` and, when set,
/// `requirement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FieldMessage {
    /// The field error's `code` (web-api.md Errors).
    code: &'static str,
    /// The field error's `requirement`; `None` matches any requirement of `code`.
    requirement: Option<&'static str>,
    /// The text shown in the error fragment.
    text: &'static str,
}

/// The catalogue entries, an entry with a `requirement` before the generic entry of its
/// `code`.
///
/// Empty until the field-error `code` vocabulary of web-api.md Errors is specified: no entry
/// is invented ahead of it.
const FIELD_MESSAGES: &[FieldMessage] = &[];

/// The text of a field error with `code` and `requirement`: the entry for both, else the
/// generic entry of `code`; `None` when the catalogue has neither.
#[must_use]
pub fn field_message(code: &str, requirement: Option<&str>) -> Option<&'static str> {
    lookup(FIELD_MESSAGES, code, requirement)
}

/// [`field_message`] over `entries`.
fn lookup(entries: &[FieldMessage], code: &str, requirement: Option<&str>) -> Option<&'static str> {
    entries
        .iter()
        .find(|entry| {
            entry.code == code
                && entry
                    .requirement
                    .is_none_or(|wanted| requirement == Some(wanted))
        })
        .map(|entry| entry.text)
}

#[cfg(test)]
mod tests {
    use super::{FieldMessage, field_message, lookup};

    const ENTRIES: &[FieldMessage] = &[
        FieldMessage {
            code: "C",
            requirement: Some("FR-X-001"),
            text: "specific",
        },
        FieldMessage {
            code: "C",
            requirement: None,
            text: "generic",
        },
    ];

    #[test]
    fn the_entry_for_code_and_requirement_wins() {
        assert_eq!(lookup(ENTRIES, "C", Some("FR-X-001")), Some("specific"));
    }

    #[test]
    fn the_generic_entry_serves_any_other_requirement() {
        assert_eq!(lookup(ENTRIES, "C", Some("FR-X-002")), Some("generic"));
        assert_eq!(lookup(ENTRIES, "C", None), Some("generic"));
    }

    #[test]
    fn an_unknown_code_has_no_text() {
        assert_eq!(lookup(ENTRIES, "D", Some("FR-X-001")), None);
        assert_eq!(field_message("D", None), None);
    }
}
