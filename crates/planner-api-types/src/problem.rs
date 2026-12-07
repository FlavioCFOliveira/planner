//! Problem details of the WEB API errors: RFC 9457 with the extension members `code` and
//! `requirement` (web-api.md W2, Errors).
//!
//! Served as `application/problem+json`. `type` is omitted, which means `about:blank`
//! (RFC 9457 §3.1). `requirement` is present when a requirement applies; `errors` only on a
//! `VALIDATION_FAILED` refusal. Clients ignore extension members they do not know
//! (RFC 9457 §3.2).

use serde::{Deserialize, Serialize};

/// A problem details object (web-api.md Errors).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// The HTTP reason phrase of `status`.
    pub title: String,
    /// The HTTP status code.
    pub status: u16,
    /// One human sentence.
    pub detail: String,
    /// The stable, machine-readable code (web-api.md W2).
    pub code: String,
    /// The requirement the refusal enforces, when one applies (web-api.md W2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    /// The request id (operations.md, Observability).
    pub request_id: String,
    /// The refused fields of a `VALIDATION_FAILED` refusal (web-api.md Field-error codes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ProblemFieldError>,
    /// The failing Work Items of `SPR_BULK_REFUSED` and `REL_BULK_REFUSED`, in the order of
    /// their first occurrence (web-api.md Bulk assignment).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<ProblemBulkFailure>,
    /// The columns holding the card of `KBN_SOURCE_AMBIGUOUS`, in board order (web-api.md Card
    /// move).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<crate::dto::BoardColumn>,
}

/// One failing Work Item of a refused bulk assignment: `{"wiid", "code", "requirement"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemBulkFailure {
    /// The `wiid` as given.
    pub wiid: u32,
    /// The first failing reason.
    pub code: String,
    /// The requirement of the reason.
    pub requirement: String,
}

/// One refused field: `{"field", "code", "requirement"}` (web-api.md Errors, Field-error
/// codes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemFieldError {
    /// The refused input member, by its functional name.
    pub field: String,
    /// The field-error code (`REQUIRED`, `TOO_LONG`, `MALFORMED`, `OUT_OF_RANGE`, …).
    pub code: String,
    /// The requirement of the field's rule; always set.
    pub requirement: String,
    /// The refused input as given, where the requirement says the refusal names it
    /// (FR-VIEW-030).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_is_omitted_and_optional_members_are_absent() {
        let problem = Problem {
            title: "Not Found".to_owned(),
            status: 404,
            detail: "No such project.".to_owned(),
            code: "NOT_FOUND".to_owned(),
            requirement: None,
            request_id: "r1".to_owned(),
            errors: Vec::new(),
            failures: Vec::new(),
            columns: Vec::new(),
        };
        assert_eq!(
            serde_json::to_string(&problem).unwrap(),
            r#"{"title":"Not Found","status":404,"detail":"No such project.","code":"NOT_FOUND","request_id":"r1"}"#
        );
    }

    #[test]
    fn validation_problem_carries_its_errors() {
        let problem = Problem {
            title: "Bad Request".to_owned(),
            status: 400,
            detail: "The page size is too large.".to_owned(),
            code: "VALIDATION_FAILED".to_owned(),
            requirement: None,
            request_id: "r2".to_owned(),
            errors: vec![ProblemFieldError {
                field: "limit".to_owned(),
                code: "OUT_OF_RANGE".to_owned(),
                requirement: "W3".to_owned(),
                value: None,
            }],
            failures: Vec::new(),
            columns: Vec::new(),
        };
        let json = serde_json::to_string(&problem).unwrap();
        assert!(json.ends_with(
            r#""errors":[{"field":"limit","code":"OUT_OF_RANGE","requirement":"W3"}]}"#
        ));
        assert_eq!(serde_json::from_str::<Problem>(&json).unwrap(), problem);
    }
}
