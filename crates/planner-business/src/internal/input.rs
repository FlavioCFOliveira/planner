//! Parsing of the primitive input DTOs into domain values (LA10, LA22; web-api.md Field-error
//! codes, Pagination).
//!
//! A refused field becomes a [`FieldError`] carrying the field's functional name, its code and
//! the requirement of the field's rule; the operation gathers the field errors of one input and
//! refuses them together with one `VALIDATION_FAILED` ([`Fields::finish`]).

use std::borrow::Cow;

use planner_business_contracts::dto::PageInput;
use planner_business_contracts::error::{BusinessError, FieldCode, FieldError};
use planner_data::page::{Order, PageRequest};
use planner_domain::ids::UserId;
use planner_domain::values::{ProjectName, ValueError, ValueRule};

use crate::internal::refusal::{project_not_found, user_not_found};

/// The default page size (web-api.md Pagination).
pub const DEFAULT_LIMIT: u16 = 50;

/// The largest page size (web-api.md Pagination).
pub const MAX_LIMIT: u16 = 200;

/// The field-error code of a refused value (web-api.md Field-error codes).
#[must_use]
pub const fn field_code(rule: ValueRule) -> FieldCode {
    match rule {
        ValueRule::Missing => FieldCode::Required,
        ValueRule::TooLong => FieldCode::TooLong,
        ValueRule::Malformed => FieldCode::Malformed,
        ValueRule::OutOfRange => FieldCode::OutOfRange,
    }
}

/// The field errors of one input, gathered before the operation refuses them together.
#[derive(Debug, Default)]
#[must_use = "the gathered field errors are refused only through `finish`"]
pub struct Fields {
    errors: Vec<FieldError>,
}

impl Fields {
    /// No field error yet.
    pub const fn new() -> Self {
        Self { errors: Vec::new() }
    }

    /// Records a refusal of `field` with `code` and `requirement`.
    pub fn refuse(
        &mut self,
        field: impl Into<Cow<'static, str>>,
        code: FieldCode,
        requirement: &'static str,
    ) {
        self.errors.push(FieldError::new(field, code, requirement));
    }

    /// Records the refusal of a value object constructor on `field`. `requirement` is the
    /// requirement of the field's rule, cited where the value type serves several fields
    /// (web-api.md Field-error codes); a value empty after trimming cites FR-PLT-006.
    pub fn value_error(
        &mut self,
        field: &'static str,
        error: ValueError,
        requirement: &'static str,
    ) {
        let requirement = match error.rule() {
            ValueRule::Missing => "FR-PLT-006",
            _ => requirement,
        };
        self.refuse(field, field_code(error.rule()), requirement);
    }

    /// The value of `result`, or `None` after recording its refusal on `field`.
    pub fn check<T>(
        &mut self,
        field: &'static str,
        result: Result<T, ValueError>,
        requirement: &'static str,
    ) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.value_error(field, error, requirement);
                None
            }
        }
    }

    /// Records `REQUIRED` on `field` when `value` is absent (web-api.md Field-error codes).
    pub fn required<'v>(
        &mut self,
        field: &'static str,
        value: Option<&'v str>,
        requirement: &'static str,
    ) -> Option<&'v str> {
        if value.is_none() {
            self.refuse(field, FieldCode::Required, requirement);
        }
        value
    }

    /// Whether no field was refused.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// `Ok` when no field was refused, otherwise one `VALIDATION_FAILED` with every refused
    /// field (LA22; web-api.md Errors).
    pub fn finish(self) -> Result<(), BusinessError> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(BusinessError::validation(
                "One or more fields are invalid.",
                self.errors,
            ))
        }
    }
}

/// A one-field `VALIDATION_FAILED` refusal.
#[must_use]
pub fn invalid_field(
    field: impl Into<Cow<'static, str>>,
    code: FieldCode,
    requirement: &'static str,
) -> BusinessError {
    let mut fields = Fields::new();
    fields.refuse(field, code, requirement);
    BusinessError::validation("One or more fields are invalid.", fields.errors)
}

/// The page request of `page` with its cursor converted by `key` (web-api.md Pagination, W3):
/// `limit` defaults to 50 and above 200 is refused (`limit`, `OUT_OF_RANGE`, W3); 0 is refused
/// the same way, as a number outside the allowed range; `order` is `asc` (default) or `desc`,
/// anything else `MALFORMED` (W3). A cursor that `key` refuses is `OUT_OF_RANGE` on `after`.
pub fn page_request<A: Copy, K>(
    page: &PageInput<A>,
    key: impl FnOnce(A) -> Option<K>,
) -> Result<PageRequest<K>, BusinessError> {
    let limit = match page.limit {
        None => Ok(DEFAULT_LIMIT),
        Some(limit) => u16::try_from(limit)
            .ok()
            .filter(|l| (1..=MAX_LIMIT).contains(l))
            .ok_or(()),
    };
    let order = match page.order.as_deref().map(str::trim) {
        None | Some("asc") => Ok(Order::Asc),
        Some("desc") => Ok(Order::Desc),
        Some(_) => Err(()),
    };
    let after = match page.after.map(key) {
        None => Ok(None),
        Some(Some(after)) => Ok(Some(after)),
        Some(None) => Err(()),
    };
    match (limit, order, after) {
        (Ok(limit), Ok(order), Ok(after)) => Ok(PageRequest {
            after,
            limit,
            order,
        }),
        (limit, order, after) => {
            let mut fields = Fields::new();
            if limit.is_err() {
                fields.refuse("limit", FieldCode::OutOfRange, "W3");
            }
            if order.is_err() {
                fields.refuse("order", FieldCode::Malformed, "W3");
            }
            if after.is_err() {
                fields.refuse("after", FieldCode::OutOfRange, "W3");
            }
            Err(BusinessError::validation(
                "One or more fields are invalid.",
                fields.errors,
            ))
        }
    }
}

/// The trimmed text of an optional input member, `None` when absent or empty after trimming
/// (FR-PLT-006).
#[must_use]
pub fn trimmed(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// The project named by a path parameter; a name that is not a valid `ProjectName` names no
/// project, so it is refused as the absent project, `NOT_FOUND` (web-api.md Status mapping).
pub fn project_path(name: &str) -> Result<ProjectName, BusinessError> {
    ProjectName::new(name).map_err(|_| project_not_found())
}

/// The user named by a path parameter; an id beyond the `users` id range names no profile, so
/// it is refused as the absent user, `NOT_FOUND`.
pub fn user_path(id: u32) -> Result<UserId, BusinessError> {
    UserId::new(id).map_err(|_| user_not_found())
}
