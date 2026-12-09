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
use planner_domain::time::{MsParseError, UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{ProjectName, ValueError, ValueRule, optional_text};
use time::{Date, Month, PrimitiveDateTime, Time};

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

    /// Records `error`, an entry built with its own data (web-api.md Errors: `work_items`,
    /// `duplicates`).
    pub fn push(&mut self, error: FieldError) {
        self.errors.push(error);
    }

    /// Records a refusal on `field` naming the refused `value` (web-api.md Errors; FR-VIEW-030).
    pub fn refuse_value(
        &mut self,
        field: impl Into<Cow<'static, str>>,
        code: FieldCode,
        requirement: &'static str,
        value: &str,
    ) {
        self.errors
            .push(FieldError::new(field, code, requirement).with_value(value));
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

    /// The value of a required text member: `REQUIRED` citing `required` when absent, then
    /// the constructor `new` on the text, a refusal citing `rule`, the requirement of the
    /// field's rule (empty after trimming: `REQUIRED` citing FR-PLT-006).
    pub fn text<T>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        new: impl FnOnce(&str) -> Result<T, ValueError>,
        required: &'static str,
        rule: &'static str,
    ) -> Option<T> {
        let value = self.required(field, value, required)?;
        self.check(field, new(value), rule)
    }

    /// The value of an optional text member of a creation: absent or empty after trimming is
    /// `None` (FR-PLT-006), otherwise the constructor `new`.
    pub fn optional<T>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        new: impl FnOnce(&str) -> Result<T, ValueError>,
        requirement: &'static str,
    ) -> Option<T> {
        let value = value?;
        self.check(field, optional_text(value, new), requirement)
            .flatten()
    }

    /// The change of an optional text member of a `PATCH`: omitted is `None` (unchanged);
    /// `null`, or text empty after trimming, is `Some(None)` (cleared, FR-PLT-006); otherwise
    /// the constructor `new`. A refused value is recorded and returns `None`.
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch<T>(
        &mut self,
        field: &'static str,
        value: Option<&Option<String>>,
        new: impl FnOnce(&str) -> Result<T, ValueError>,
        requirement: &'static str,
    ) -> Option<Option<T>> {
        match value? {
            None => Some(None),
            Some(text) => self.check(field, optional_text(text, new), requirement),
        }
    }

    /// A date member `YYYY-MM-DD` (web-api.md Representation): absent or empty after trimming
    /// is `None`; another form is `MALFORMED` citing `requirement`.
    pub fn date(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDate> {
        let text = trimmed(value)?;
        let date = parse_date(text);
        if date.is_none() {
            self.refuse(field, FieldCode::Malformed, requirement);
        }
        date
    }

    /// A required date member: `REQUIRED` citing `required` when absent (FR-PLT-006 when empty
    /// after trimming), otherwise [`Fields::date`] citing `format`.
    pub fn required_date(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        required: &'static str,
        format: &'static str,
    ) -> Option<UtcDate> {
        match trimmed(value) {
            None => {
                let requirement = if value.is_some() {
                    "FR-PLT-006"
                } else {
                    required
                };
                self.refuse(field, FieldCode::Required, requirement);
                None
            }
            Some(text) => self.date(field, Some(text), format),
        }
    }

    /// A date-time member `YYYY-MM-DDTHH:MM:SS`, optionally followed by `Z`, in UTC (web-api.md
    /// Representation, WEBSITE routes): absent or empty after trimming is `None`; another form,
    /// another offset or a fraction is `MALFORMED` citing `requirement`.
    pub fn date_time(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDateTime> {
        let text = trimmed(value)?;
        let at = parse_date_time(text);
        if at.is_none() {
            self.refuse(field, FieldCode::Malformed, requirement);
        }
        at
    }

    /// A millisecond date-time member, `starteddt` (web-api.md Representation, Date-time
    /// FR-PLT-009): `YYYY-MM-DDTHH:MM:SS`, optionally `.` and 1 to 3 digits, optionally `Z`;
    /// absent or empty after trimming is `None`. Four or more fractional digits or another
    /// offset are `MALFORMED` citing FR-WI-026, so no value is truncated; any other form is
    /// `MALFORMED` citing `requirement`.
    pub fn date_time_ms(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDateTimeMs> {
        let text = trimmed(value)?;
        let parsed = match text.strip_suffix('Z') {
            Some(body) => UtcDateTimeMs::parse_local(body),
            None => UtcDateTimeMs::parse(text).or_else(|e| match e {
                MsParseError::Precision => Err(e),
                MsParseError::Malformed => UtcDateTimeMs::parse_local(text),
            }),
        };
        match parsed {
            Ok(at) => Some(at),
            Err(MsParseError::Precision) => {
                self.refuse(field, FieldCode::Malformed, "FR-WI-026");
                None
            }
            Err(MsParseError::Malformed) => {
                self.refuse(field, FieldCode::Malformed, requirement);
                None
            }
        }
    }

    /// The change of an optional millisecond date-time member of a `PATCH` ([`Fields::patch`]
    /// semantics, [`Fields::date_time_ms`] forms).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch_date_time_ms(
        &mut self,
        field: &'static str,
        value: Option<&Option<String>>,
        requirement: &'static str,
    ) -> Option<Option<UtcDateTimeMs>> {
        match value? {
            None => Some(None),
            Some(text) => match trimmed(Some(text)) {
                None => Some(None),
                Some(text) => self.date_time_ms(field, Some(text), requirement).map(Some),
            },
        }
    }

    /// The change of an optional date member of a `PATCH` ([`Fields::patch`] semantics).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch_date(
        &mut self,
        field: &'static str,
        value: Option<&Option<String>>,
        requirement: &'static str,
    ) -> Option<Option<UtcDate>> {
        match value? {
            None => Some(None),
            Some(text) => match trimmed(Some(text)) {
                None => Some(None),
                Some(text) => self.date(field, Some(text), requirement).map(Some),
            },
        }
    }

    /// The change of an optional date-time member of a `PATCH` ([`Fields::patch`] semantics).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch_date_time(
        &mut self,
        field: &'static str,
        value: Option<&Option<String>>,
        requirement: &'static str,
    ) -> Option<Option<UtcDateTime>> {
        match value? {
            None => Some(None),
            Some(text) => match trimmed(Some(text)) {
                None => Some(None),
                Some(text) => self.date_time(field, Some(text), requirement).map(Some),
            },
        }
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
    let after = match page.after.map(key) {
        None => Ok(None),
        Some(Some(after)) => Ok(Some(after)),
        Some(None) => Err(()),
    };
    checked_page(
        page.limit,
        page.order.as_deref(),
        after,
        FieldCode::OutOfRange,
    )
}

/// The page request of the project listing, whose cursor is a project name (web-api.md
/// Project listing): `limit` and `order` as [`page_request`]; an `after` that is not a valid
/// project name (FR-PRJ-005) is refused with `VALIDATION_FAILED`, field `after`, `MALFORMED`,
/// requirement W3. It need not name an existing project.
pub fn name_page_request(
    page: &PageInput<String>,
) -> Result<PageRequest<ProjectName>, BusinessError> {
    let after = page
        .after
        .as_deref()
        .map(ProjectName::new)
        .transpose()
        .map_err(|_| ());
    checked_page(
        page.limit,
        page.order.as_deref(),
        after,
        FieldCode::Malformed,
    )
}

/// The page request of the parsed parts of a page input, or the `VALIDATION_FAILED` refusal
/// of every part that failed: `limit` (`OUT_OF_RANGE`), `order` (`MALFORMED`) and `after`
/// (`after_code`), each with requirement W3.
fn checked_page<K>(
    limit: Option<u32>,
    order: Option<&str>,
    after: Result<Option<K>, ()>,
    after_code: FieldCode,
) -> Result<PageRequest<K>, BusinessError> {
    let limit = match limit {
        None => Ok(DEFAULT_LIMIT),
        Some(limit) => u16::try_from(limit)
            .ok()
            .filter(|l| (1..=MAX_LIMIT).contains(l))
            .ok_or(()),
    };
    let order = match order.map(str::trim) {
        None | Some("asc") => Ok(Order::Asc),
        Some("desc") => Ok(Order::Desc),
        Some(_) => Err(()),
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
                fields.refuse("after", after_code, "W3");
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

/// The decimal number of the ASCII digits `text`, or `None` when one is not a digit.
fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A date `YYYY-MM-DD` (RFC 3339 `full-date`), or `None` for any other text or an impossible
/// calendar date.
#[must_use]
pub fn parse_date(text: &str) -> Option<UtcDate> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = i32::try_from(digits(text.get(0..4)?)?).ok()?;
    let month = Month::try_from(u8::try_from(digits(text.get(5..7)?)?).ok()?).ok()?;
    let day = u8::try_from(digits(text.get(8..10)?)?).ok()?;
    Date::from_calendar_date(year, month, day)
        .ok()
        .map(UtcDate::new)
}

/// A UTC date-time `YYYY-MM-DDTHH:MM:SS`, optionally followed by `Z`, whole seconds; `None`
/// for any other text, another offset or a fraction (web-api.md Representation).
#[must_use]
pub fn parse_date_time(text: &str) -> Option<UtcDateTime> {
    let text = text.strip_suffix('Z').unwrap_or(text);
    let bytes = text.as_bytes();
    if bytes.len() != 19
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let date = parse_date(text.get(0..10)?)?;
    let hour = u8::try_from(digits(text.get(11..13)?)?).ok()?;
    let minute = u8::try_from(digits(text.get(14..16)?)?).ok()?;
    let second = u8::try_from(digits(text.get(17..19)?)?).ok()?;
    let time = Time::from_hms(hour, minute, second).ok()?;
    UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date.get(), time))
}
