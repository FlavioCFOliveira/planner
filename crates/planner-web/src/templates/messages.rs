//! The catalogue of field-error messages of the WEBSITE error fragment (web-api.md WEBSITE
//! routes, Refusals).
//!
//! `BusinessError` and the `/api/v1` problem details carry no message member: for a
//! `VALIDATION_FAILED` refusal the presentation layer derives the text of each refused field
//! from the field error's `code` and `requirement` through this catalogue, which holds the
//! closed set of web-api.md Errors, Field-error codes. A field error with no entry, an unknown
//! code, is shown by its `code` and `requirement` alone.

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
/// `code`: one generic entry per field-error code of web-api.md Errors, Field-error codes
/// (U, 2026-12-01). The requirement id, which the fragment shows after the text, completes it.
const FIELD_MESSAGES: &[FieldMessage] = &[
    generic("REQUIRED", "A value is required."),
    generic("TOO_LONG", "The value is too long."),
    generic("TOO_SHORT", "Enter at least 2 characters."),
    generic("MALFORMED", "The value is not in the expected format."),
    generic("OUT_OF_RANGE", "The value is outside the allowed range."),
    generic(
        "END_BEFORE_START",
        "The end date is earlier than the start date.",
    ),
    generic("REPEATED", "An entry is given more than once."),
    generic(
        "NOT_A_PERMUTATION",
        "The order must name each tag column of the board exactly once.",
    ),
    generic("NOT_IN_COLUMN", "A card named is not in this column."),
];

/// A catalogue entry for `code` whatever its requirement.
const fn generic(code: &'static str, text: &'static str) -> FieldMessage {
    FieldMessage {
        code,
        requirement: None,
        text,
    }
}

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

    /// One test per field-error code of web-api.md Errors, Field-error codes.
    macro_rules! code_texts {
        ($($test:ident: $code:literal, $requirement:literal => $text:literal;)+) => {$(
            #[test]
            fn $test() {
                assert_eq!(field_message($code, Some($requirement)), Some($text));
                assert_eq!(field_message($code, None), Some($text));
            }
        )+};
    }

    code_texts! {
        required: "REQUIRED", "FR-PLT-006" => "A value is required.";
        too_long: "TOO_LONG", "FR-SPR-024" => "The value is too long.";
        too_short: "TOO_SHORT", "FR-ACC-020" => "Enter at least 2 characters.";
        malformed: "MALFORMED", "FR-TAG-015" => "The value is not in the expected format.";
        out_of_range: "OUT_OF_RANGE", "FR-KBN-023" => "The value is outside the allowed range.";
        end_before_start: "END_BEFORE_START", "FR-SPR-017" => "The end date is earlier than the start date.";
        repeated: "REPEATED", "FR-AUTH-006" => "An entry is given more than once.";
        not_a_permutation: "NOT_A_PERMUTATION", "FR-KBN-023" => "The order must name each tag column of the board exactly once.";
        not_in_column: "NOT_IN_COLUMN", "FR-KBN-025" => "A card named is not in this column.";
    }

    #[test]
    fn the_catalogue_holds_exactly_the_nine_codes() {
        let codes: Vec<&str> = super::FIELD_MESSAGES.iter().map(|e| e.code).collect();
        assert_eq!(
            codes,
            [
                "REQUIRED",
                "TOO_LONG",
                "TOO_SHORT",
                "MALFORMED",
                "OUT_OF_RANGE",
                "END_BEFORE_START",
                "REPEATED",
                "NOT_A_PERMUTATION",
                "NOT_IN_COLUMN",
            ]
        );
    }

    #[test]
    fn an_unknown_code_has_no_text() {
        assert_eq!(lookup(ENTRIES, "D", Some("FR-X-001")), None);
        assert_eq!(field_message("D", None), None);
    }
}
