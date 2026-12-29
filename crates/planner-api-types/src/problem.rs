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
    /// What the refusal names (web-api.md Errors, W16).
    #[serde(flatten)]
    pub data: ProblemData,
    /// What a bulk edit did before the failure that ended it: present only on that failure, never
    /// on a refusal (web-api.md Bulk edit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk_progress: Option<Box<crate::dto::BulkProgress>>,
}

/// The data that a refusal names, each member on its own refusals only (web-api.md Errors, W16):
/// members of a [`Problem`], and of each Work Item refused in a bulk edit
/// ([`crate::dto::BulkRefusal`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemData {
    /// The refused fields of a `VALIDATION_FAILED` refusal (web-api.md Field-error codes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ProblemFieldError>,
    /// The columns holding the card of `KBN_SOURCE_AMBIGUOUS`, in board order (web-api.md Card
    /// move): present on that problem, `[]` included, and absent from every other (`None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<crate::dto::BoardColumn>>,
    /// The child's kind of `WI_PARENT_NOT_ALLOWED` (FR-WI-016).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_kind: Option<String>,
    /// The kinds allowed as the child's parent of `WI_PARENT_NOT_ALLOWED`, in FR-WI-001 order;
    /// present and empty for a kind that never has a parent (FR-WI-016, BR-WI-016).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_parent_kinds: Option<Vec<String>>,
    /// The ids of the open children of `CLS_OPEN_CHILDREN`, ascending (FR-CLS-001).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_children: Option<Vec<u32>>,
    /// The ids of the open Issues blocking the Work Item of `CLS_BLOCKED_BY_OPEN_ISSUE`,
    /// ascending (FR-CLS-001).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking_issues: Option<Vec<u32>>,
    /// The user ids of the active users an ambiguous `email` matches, ascending, of
    /// `ACC_USER_AMBIGUOUS` (FR-CLI-020).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matching_users: Option<Vec<u32>>,
    /// The ids of the open Work Items assigned to the Sprint or Release of `SPR_OPEN_ITEMS` and
    /// `REL_OPEN_ITEMS`, ascending (FR-SPR-009, FR-REL-005).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_items: Option<Vec<u32>>,
    /// The id of the active Sprint of `SPR_ALREADY_ACTIVE` (FR-SPR-008).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_sprint: Option<u32>,
    /// The id of the closed parent of `CLS_PARENT_CLOSED` (FR-CLS-002) and
    /// `CLS_NEW_PARENT_CLOSED` (FR-CLS-005).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    /// The ids of the closed Work Items the Issue blocks of `CLS_BLOCKS_CLOSED_ITEM`, ascending
    /// (FR-CLS-003).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_items: Option<Vec<u32>>,
    /// The id of the closed Sprint of `CLS_REOPEN_FROZEN` (FR-CLS-006) and `WI_DELETE_FROZEN`
    /// (FR-WI-024): on those problems always present, `null` when the Sprint is not closed
    /// (`Some(None)`); absent elsewhere (`None`). On `SPR_ASSIGNMENT_FROZEN` (FR-SPR-020): the
    /// Work Item's current Sprint when it is closed, `null` for an assignment to a closed Sprint
    /// (web-api.md Errors).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::dto::present"
    )]
    pub closed_sprint: Option<Option<u32>>,
    /// The id of the released Release of `CLS_REOPEN_FROZEN` (FR-CLS-006) and
    /// `WI_DELETE_FROZEN` (FR-WI-024), and of `REL_ASSIGNMENT_FROZEN` (FR-REL-015), as
    /// `closed_sprint`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::dto::present"
    )]
    pub released_release: Option<Option<u32>>,
    /// The ids of every Work Item assigned to the Sprint or Release of `SPR_HAS_ITEMS` and
    /// `REL_HAS_ITEMS`, open and closed, ascending (FR-SPR-021, FR-REL-016).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_items: Option<Vec<u32>>,
    /// The role the user already holds in the project of `ACC_ALREADY_MEMBER`: `owner`,
    /// `member` or `viewer` (FR-ACC-025).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_role: Option<String>,
    /// The caller's role in the project of `FORBIDDEN` with requirement FR-ACC-024: `viewer`,
    /// `member` or `owner`, `null` when the caller holds none (`Some(None)`); absent from every
    /// other problem (`None`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::dto::present"
    )]
    pub caller_role: Option<Option<String>>,
    /// The least role that permits the operation, of `FORBIDDEN` with requirement FR-ACC-024.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_role: Option<String>,
    /// The user id given, which designates no user, of `NOT_FOUND` with requirement FR-ACC-023.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u32>,
    /// The filter field and the value as given, which designates no entity, of `NOT_FOUND`
    /// with requirement FR-VIEW-045 (web-api.md Work Item filter).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_value: Option<ProblemFilterValue>,
    /// The field of a bulk edit (`sprint`, `release` or `parent`) and the value as given, which
    /// designates nothing in the project, of `REFERENCE_NOT_FOUND` with requirement FR-VIEW-102.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_reference: Option<ProblemFilterValue>,
    /// The tags given, by id or by written form, that the project does not have, as given, of
    /// `NOT_FOUND` with requirement FR-TAG-021, or FR-WI-039 for a creation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_tags: Option<Vec<String>>,
    /// The written forms of the tags to apply that have the `name` of another one, in byte order,
    /// of `TAG_NAME_CONFLICT` with requirement FR-TAG-017.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicting_tags: Option<Vec<String>>,
    /// The ids of every Work Item that would have two tags of the new `name`, open and closed,
    /// ascending, of `TAG_NAME_CONFLICT` with requirement FR-TAG-018.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicting_items: Option<Vec<u32>>,
}

/// `filter_value` and `missing_reference`: `{"field", "value"}` (web-api.md Errors, FR-VIEW-045,
/// FR-VIEW-102).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemFilterValue {
    /// The field: `assignee`, `tag`, `sprint`, `release` or `parent`.
    pub field: String,
    /// The value as given.
    pub value: String,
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
    /// (FR-VIEW-036, FR-PLT-024).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The Work Items a `NOT_IN_COLUMN` entry names, ascending (FR-KBN-025, FR-KBN-031).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_items: Option<Vec<u32>>,
    /// The Work Items a `REPEATED` entry of a reorder (FR-KBN-025) or of a bulk edit (FR-VIEW-102)
    /// names more than once, ascending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicates: Option<Vec<u32>>,
    /// The limit a `LIMIT_EXCEEDED` entry exceeds: 20 or 50 of the filter (FR-VIEW-044), 100 Work
    /// Items of a bulk edit (FR-VIEW-098).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// The dates accepted, on an `OUT_OF_RANGE` entry of a date or a date-time (FR-PLT-037).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<ProblemDateRange>,
}

/// `accepted`: `{"from", "to"}`, two dates `YYYY-MM-DD`, both accepted (web-api.md Errors,
/// FR-PLT-037).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemDateRange {
    /// The first date accepted.
    pub from: String,
    /// The last date accepted.
    pub to: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A problem that names `data`, its texts empty.
    fn problem(status: u16, code: &str, data: ProblemData) -> Problem {
        Problem {
            title: String::new(),
            status,
            detail: String::new(),
            code: code.to_owned(),
            requirement: None,
            request_id: String::new(),
            data,
            bulk_progress: None,
        }
    }

    /// web-api.md Errors (W16), members of 2026-12-09: `closed_sprint` and `released_release`
    /// both present on `CLS_REOPEN_FROZEN`, `null` for the one that does not apply (FR-CLS-006);
    /// `caller_role` `null` for a caller without a role (FR-ACC-024); each survives a round trip,
    /// and an absent member stays absent.
    #[test]
    fn present_members_may_be_null_and_absent_ones_stay_absent() {
        let frozen = problem(
            409,
            "CLS_REOPEN_FROZEN",
            ProblemData {
                closed_sprint: Some(Some(2)),
                released_release: Some(None),
                ..ProblemData::default()
            },
        );
        let json = serde_json::to_value(&frozen).unwrap();
        assert_eq!(json["closed_sprint"], 2);
        assert!(json["released_release"].is_null());
        assert!(json.as_object().unwrap().contains_key("released_release"));
        assert!(json.get("caller_role").is_none());
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), frozen);
        let role = Problem {
            requirement: Some("FR-ACC-024".to_owned()),
            ..problem(
                403,
                "FORBIDDEN",
                ProblemData {
                    caller_role: Some(None),
                    required_role: Some("member".to_owned()),
                    ..ProblemData::default()
                },
            )
        };
        let json = serde_json::to_value(&role).unwrap();
        assert!(json.as_object().unwrap().contains_key("caller_role"));
        assert!(json["caller_role"].is_null());
        assert_eq!(json["required_role"], "member");
        for absent in ["closed_sprint", "released_release", "user_id", "open_items"] {
            assert!(json.get(absent).is_none(), "{absent}");
        }
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), role);
    }

    /// web-api.md Errors: `work_items` on `NOT_IN_COLUMN` and `duplicates` on `REPEATED`
    /// entries (FR-KBN-025, FR-KBN-031), absent from other entries.
    #[test]
    fn field_entries_carry_work_items_and_duplicates() {
        let entry = |code: &str, work_items, duplicates| ProblemFieldError {
            field: "wiid".to_owned(),
            code: code.to_owned(),
            requirement: "FR-KBN-025".to_owned(),
            value: None,
            work_items,
            duplicates,
            limit: None,
            accepted: None,
        };
        let problem = problem(
            400,
            "VALIDATION_FAILED",
            ProblemData {
                errors: vec![
                    entry("NOT_IN_COLUMN", Some(vec![7, 8]), None),
                    entry("REPEATED", None, Some(vec![3])),
                ],
                ..ProblemData::default()
            },
        );
        let json = serde_json::to_value(&problem).unwrap();
        assert_eq!(
            json["errors"],
            serde_json::json!([
                {"field": "wiid", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-025", "work_items": [7, 8]},
                {"field": "wiid", "code": "REPEATED", "requirement": "FR-KBN-025", "duplicates": [3]}
            ])
        );
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), problem);
    }

    /// web-api.md Errors (W16): an extension member is present on its problem, an empty array
    /// included (`allowed_parent_kinds` of a kind with no parent), and absent elsewhere.
    #[test]
    fn extension_members_are_present_even_empty_and_absent_otherwise() {
        let problem = Problem {
            title: "Conflict".to_owned(),
            status: 409,
            detail: "x".to_owned(),
            code: "WI_PARENT_NOT_ALLOWED".to_owned(),
            requirement: Some("FR-WI-016".to_owned()),
            request_id: "r".to_owned(),
            data: ProblemData {
                child_kind: Some("defect".to_owned()),
                allowed_parent_kinds: Some(Vec::new()),
                ..ProblemData::default()
            },
            bulk_progress: None,
        };
        let json = serde_json::to_value(&problem).unwrap();
        assert_eq!(json["child_kind"], "defect");
        assert_eq!(json["allowed_parent_kinds"], serde_json::json!([]));
        for absent in ["open_children", "blocking_issues", "matching_users"] {
            assert!(json.get(absent).is_none(), "{absent}");
        }
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), problem);
    }

    #[test]
    fn type_is_omitted_and_optional_members_are_absent() {
        let problem = Problem {
            title: "Not Found".to_owned(),
            status: 404,
            detail: "No such project.".to_owned(),
            code: "NOT_FOUND".to_owned(),
            requirement: None,
            request_id: "r1".to_owned(),
            data: ProblemData::default(),
            bulk_progress: None,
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
            bulk_progress: None,
            data: ProblemData {
                errors: vec![ProblemFieldError {
                    field: "limit".to_owned(),
                    code: "OUT_OF_RANGE".to_owned(),
                    requirement: "FR-PLT-024".to_owned(),
                    value: Some("1001".to_owned()),
                    work_items: None,
                    duplicates: None,
                    limit: None,
                    accepted: None,
                }],
                ..ProblemData::default()
            },
        };
        let json = serde_json::to_string(&problem).unwrap();
        assert!(json.ends_with(
            r#""errors":[{"field":"limit","code":"OUT_OF_RANGE","requirement":"FR-PLT-024","value":"1001"}]}"#
        ));
        assert_eq!(serde_json::from_str::<Problem>(&json).unwrap(), problem);
    }
    /// testing.md, Unit (P, 2026-12-09): `columns` is serialised as `[]` when empty on its problem
    /// and is absent from every other problem.
    #[test]
    fn columns_are_present_even_empty_and_absent_elsewhere() {
        let ambiguous = problem(
            409,
            "KBN_SOURCE_AMBIGUOUS",
            ProblemData {
                columns: Some(Vec::new()),
                ..ProblemData::default()
            },
        );
        let json = serde_json::to_value(&ambiguous).unwrap();
        assert_eq!(json["columns"], serde_json::json!([]));
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), ambiguous);
        let other = problem(404, "NOT_FOUND", ProblemData::default());
        let other = serde_json::to_value(other).unwrap();
        assert!(other.get("columns").is_none());
        assert!(other.get("bulk_progress").is_none());
    }

    /// web-api.md, Bulk edit: the result of a bulk edit, with a Work Item refused with the data of
    /// its refusal beside its id, and the progress of one that failed, round-trip.
    #[test]
    fn the_result_and_the_progress_of_a_bulk_edit_round_trip() {
        use crate::dto::{BulkItems, BulkProgress, BulkRefusal, BulkResult};
        let items = BulkItems {
            changed: vec![4],
            unchanged: vec![5],
            replaced_tags: Vec::new(),
            refused: vec![BulkRefusal {
                id: 6,
                code: "SPR_ASSIGNMENT_FROZEN".to_owned(),
                requirement: Some("FR-SPR-020".to_owned()),
                detail: "x".to_owned(),
                data: ProblemData {
                    closed_sprint: Some(None),
                    ..ProblemData::default()
                },
            }],
        };
        let result = BulkResult {
            outcome: "some".to_owned(),
            items: items.clone(),
        };
        let json = serde_json::to_string(&result).unwrap();
        assert_eq!(
            json,
            r#"{"outcome":"some","changed":[4],"unchanged":[5],"replaced_tags":[],"refused":[{"id":6,"code":"SPR_ASSIGNMENT_FROZEN","requirement":"FR-SPR-020","detail":"x","closed_sprint":null}]}"#
        );
        assert_eq!(serde_json::from_str::<BulkResult>(&json).unwrap(), result);
        let failed = Problem {
            bulk_progress: Some(Box::new(BulkProgress {
                items,
                failed: 7,
                not_reached: vec![8],
            })),
            ..problem(500, "INTERNAL", ProblemData::default())
        };
        let json = serde_json::to_value(&failed).unwrap();
        assert_eq!(json["bulk_progress"]["failed"], 7);
        assert_eq!(json["bulk_progress"]["changed"], serde_json::json!([4]));
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), failed);
    }

    /// testing.md, Unit (P, 2026-12-09): every extension member of web-api.md Errors
    /// round-trips.
    #[test]
    fn every_extension_member_round_trips() {
        let problem = Problem {
            title: "Conflict".to_owned(),
            status: 409,
            detail: "x".to_owned(),
            code: "X".to_owned(),
            requirement: Some("FR-X".to_owned()),
            request_id: "r".to_owned(),
            bulk_progress: None,
            data: ProblemData {
                errors: vec![ProblemFieldError {
                    field: "wiid".to_owned(),
                    code: "NOT_IN_COLUMN".to_owned(),
                    requirement: "FR-KBN-031".to_owned(),
                    value: Some("v".to_owned()),
                    work_items: Some(vec![1]),
                    duplicates: Some(vec![2]),
                    limit: None,
                    accepted: Some(ProblemDateRange {
                        from: "1000-01-01".to_owned(),
                        to: "9999-12-31".to_owned(),
                    }),
                }],
                columns: Some(vec![crate::dto::BoardColumn {
                    id: 1,
                    kind: "open".to_owned(),
                    tag: None,
                    wip_limit: None,
                    wip_exceeded: false,
                }]),
                child_kind: Some("task".to_owned()),
                allowed_parent_kinds: Some(vec!["userstory".to_owned()]),
                open_children: Some(vec![1, 2]),
                blocking_issues: Some(vec![3]),
                matching_users: Some(vec![4, 9]),
                open_items: Some(vec![5]),
                active_sprint: Some(6),
                parent: Some(7),
                closed_items: Some(vec![8]),
                closed_sprint: Some(Some(2)),
                released_release: Some(None),
                assigned_items: Some(vec![4, 5]),
                current_role: Some("viewer".to_owned()),
                caller_role: Some(Some("member".to_owned())),
                required_role: Some("owner".to_owned()),
                user_id: Some(35),
                filter_value: None,
                missing_reference: Some(ProblemFilterValue {
                    field: "sprint".to_owned(),
                    value: "9".to_owned(),
                }),
                missing_tags: None,
                conflicting_tags: Some(vec!["prioridade".to_owned()]),
                conflicting_items: Some(vec![7, 9]),
            },
        };
        let json = serde_json::to_value(&problem).unwrap();
        assert_eq!(json["assigned_items"], serde_json::json!([4, 5]));
        assert_eq!(json["current_role"], "viewer");
        assert_eq!(serde_json::from_value::<Problem>(json).unwrap(), problem);
    }
}
