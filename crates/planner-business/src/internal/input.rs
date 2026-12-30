//! Parsing of the primitive input DTOs into domain values (LA10, LA22; web-api.md Field-error
//! codes, Pagination).
//!
//! A refused field becomes a [`FieldError`] carrying the field's functional name, its code and
//! the requirement of the field's rule; the operation gathers the field errors of one input and
//! refuses them together with one `VALIDATION_FAILED` ([`Fields::finish`]).

use std::borrow::Cow;
use std::ops::RangeInclusive;

use planner_business_contracts::dto::{
    CardPageInput, DEFAULT_CARD_LIMIT, DEFAULT_PAGE_LIMIT, ListOrder, MAX_PAGE_LIMIT, PageInput,
};
use planner_business_contracts::error::{BusinessError, DateRange, FieldCode, FieldError};
use planner_data::page::{Order, PageRequest};
use planner_domain::ids::{UserId, WorkItemId};
use planner_domain::time::{MsParseError, UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{ProjectName, ValueError, ValueRule, WipLimit, optional_text};

use crate::internal::refusal::{project_not_found, user_not_found, work_item_not_found};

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

    /// The text of a member of a `PATCH` that cannot be cleared: omitted is `None` (unchanged);
    /// `null` is `REQUIRED`, as a text empty after trimming, citing FR-PLT-006 (FR-PLT-038).
    pub fn not_cleared<'v>(
        &mut self,
        field: &'static str,
        value: Option<&'v Option<String>>,
    ) -> Option<&'v str> {
        self.required(field, value?.as_deref(), "FR-PLT-006")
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

    /// An optional number member (FR-PLT-036; web-api.md Field numbers): absent or empty after
    /// trimming is `None`; anything else that is not the digits of a `T` is `MALFORMED` citing
    /// `requirement`.
    pub fn number<T: TryFrom<u64>>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<T> {
        let number = whole(trimmed(value)?);
        if number.is_none() {
            self.refuse(field, FieldCode::Malformed, requirement);
        }
        number
    }

    /// A required number member: `REQUIRED` when absent or empty, otherwise [`Fields::number`].
    pub fn required_number<T: TryFrom<u64>>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<T> {
        if trimmed(value).is_none() {
            self.refuse(field, FieldCode::Required, requirement);
        }
        self.number(field, value, requirement)
    }

    /// The change of an optional number member of a `PATCH` ([`Fields::patch`] semantics,
    /// [`Fields::number`] forms).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch_number<T: TryFrom<u64>>(
        &mut self,
        field: &'static str,
        value: Option<&Option<String>>,
        requirement: &'static str,
    ) -> Option<Option<T>> {
        match trimmed(value?.as_deref()) {
            None => Some(None),
            Some(text) => self.number(field, Some(text), requirement).map(Some),
        }
    }

    /// The numbers of a list member, in order: one that is not the digits of a `T`, an empty one
    /// included, is `MALFORMED` citing `requirement`, once for the list.
    pub fn numbers<T: TryFrom<u64>>(
        &mut self,
        field: &'static str,
        values: &[String],
        requirement: &'static str,
    ) -> Vec<T> {
        let numbers: Vec<T> = values.iter().filter_map(|v| whole(v.trim())).collect();
        if numbers.len() < values.len() {
            self.refuse(field, FieldCode::Malformed, requirement);
        }
        numbers
    }

    /// A date member `YYYY-MM-DD` (web-api.md Representation): absent or empty after trimming
    /// is `None`; another form is `MALFORMED` citing `requirement`, and a date that no field
    /// accepts is `OUT_OF_RANGE`, stating those accepted (FR-PLT-037).
    pub fn date(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDate> {
        match one_date(field, value?, requirement) {
            Ok(date) => date,
            Err(error) => {
                self.push(*error);
                None
            }
        }
    }

    /// The value of `result`, or `None` after recording why the date was refused
    /// ([`date_error`]).
    fn accepted<T>(
        &mut self,
        field: &'static str,
        result: Result<T, DateRefusal<&'static str>>,
    ) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(refusal) => {
                self.push(date_error(field, &refusal));
                None
            }
        }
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
    /// another offset or a fraction is `MALFORMED` citing `requirement`; the date is one of those
    /// accepted, as in [`Fields::date`].
    pub fn date_time(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDateTime> {
        let parse = |text: &str| parse_date_time(text).ok_or(requirement);
        let at = accepted_date(trimmed(value)?, parse, |at| at.date());
        self.accepted(field, at)
    }

    /// A millisecond date-time member, `starteddt` (web-api.md Representation, Date-time
    /// FR-PLT-009): `YYYY-MM-DDTHH:MM:SS`, optionally `.` and 1 to 3 digits, optionally `Z`;
    /// `YYYY-MM-DDTHH:MM` is the whole minute (FR-WI-012); absent or empty after trimming is `None`.
    /// Four or more fractional digits or another offset are `MALFORMED` citing FR-WI-026, so no
    /// value is truncated; any other form is `MALFORMED` citing `requirement`. The date, in UTC,
    /// is one of those accepted, as in [`Fields::date`].
    pub fn date_time_ms(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        requirement: &'static str,
    ) -> Option<UtcDateTimeMs> {
        let parse = |text: &str| {
            match text.strip_suffix('Z') {
                Some(body) => UtcDateTimeMs::parse_local(body),
                None => UtcDateTimeMs::parse(text).or_else(|e| match e {
                    MsParseError::Precision => Err(e),
                    MsParseError::Malformed => UtcDateTimeMs::parse_local(text),
                }),
            }
            .map_err(|e| match e {
                MsParseError::Precision => "FR-WI-026",
                MsParseError::Malformed => requirement,
            })
        };
        let at = accepted_date(trimmed(value)?, parse, |at| at.date());
        self.accepted(field, at)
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

/// Why the text of a date or a date-time is refused.
enum DateRefusal<E> {
    /// It is outside the dates accepted (FR-PLT-037).
    NotAccepted,
    /// It is not of its form.
    Form(E),
}

/// What `parse` reads in `text`, when its UTC date, `date`, is one of those accepted (FR-PLT-037).
/// The forms have years of four digits, so a year with more, which a date control of a browser can
/// send, is after the last date accepted when the rest is of the form.
fn accepted_date<T, E>(
    text: &str,
    parse: impl Fn(&str) -> Result<T, E>,
    date: impl Fn(&T) -> UtcDate,
) -> Result<T, DateRefusal<E>> {
    match parse(text) {
        Ok(value) if date(&value).is_accepted() => Ok(value),
        Ok(_) => Err(DateRefusal::NotAccepted),
        Err(error) => {
            let later = text
                .split_once('-')
                .filter(|(year, _)| is_digits(year) && year.trim_start_matches('0').len() > 4)
                // Any year of four digits will do; this one has a 29 February.
                .is_some_and(|(_, rest)| parse(&format!("2000-{rest}")).is_ok());
            Err(if later {
                DateRefusal::NotAccepted
            } else {
                DateRefusal::Form(error)
            })
        }
    }
}

/// The entry of a refused date of `field`: outside those accepted, which it states (FR-PLT-037), or
/// not of its form, citing the requirement given.
fn date_error(field: &'static str, refusal: &DateRefusal<&'static str>) -> FieldError {
    match *refusal {
        DateRefusal::NotAccepted => FieldError::new(field, FieldCode::OutOfRange, "FR-PLT-037")
            .with_accepted(DateRange::ACCEPTED),
        DateRefusal::Form(requirement) => FieldError::new(field, FieldCode::Malformed, requirement),
    }
}

/// The date `value` of `field`, read as [`Fields::date`] states.
///
/// # Errors
///
/// The entry of its refusal (`date_error`).
pub fn one_date(
    field: &'static str,
    value: &str,
    requirement: &'static str,
) -> Result<Option<UtcDate>, Box<FieldError>> {
    let Some(text) = trimmed(Some(value)) else {
        return Ok(None);
    };
    let parse = |text: &str| UtcDate::parse(text).ok_or(requirement);
    accepted_date(text, parse, |date| *date)
        .map(Some)
        .map_err(|refusal| Box::new(date_error(field, &refusal)))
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

/// The page of a list that a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageAsked {
    /// What the data layer reads, the defaults included.
    pub request: PageRequest,
    /// The order given, for the output (`ResultPage::order`).
    pub given: Option<ListOrder>,
}

impl std::ops::Deref for PageAsked {
    type Target = PageRequest;

    fn deref(&self) -> &PageRequest {
        &self.request
    }
}

/// The order that `text` names, the spaces around it aside; `None` for any other text.
#[must_use]
pub fn list_order(text: &str) -> Option<ListOrder> {
    let text = text.trim();
    [ListOrder::Asc, ListOrder::Desc]
        .into_iter()
        .find(|order| order.as_param() == text)
}

/// The number that `text` writes for the page parameter `field`, `default` when it is not given; one
/// that is not within `range` is refused with its value (FR-PLT-024).
fn page_parameter(
    fields: &mut Fields,
    (field, text): (&'static str, Option<&str>),
    default: u64,
    range: RangeInclusive<u64>,
) -> u64 {
    let Some(text) = text else { return default };
    let read = Whole::read(text).ok_or(FieldCode::Malformed);
    match read.and_then(|number| number.within(range)) {
        Ok(number) => number,
        Err(code) => {
            fields.refuse_value(field, code, "FR-PLT-024", text);
            default
        }
    }
}

/// The `limit` that `text` writes, a whole number from 1 to [`MAX_PAGE_LIMIT`]; `default` when it is
/// not given.
fn limit_parameter(fields: &mut Fields, text: Option<&str>, default: u16) -> u16 {
    let limit = page_parameter(
        fields,
        ("limit", text),
        u64::from(default),
        1..=u64::from(MAX_PAGE_LIMIT),
    );
    // Within the range above.
    u16::try_from(limit).unwrap_or(MAX_PAGE_LIMIT)
}

/// The `limit` given for a list, checked as [`page_request`] checks it; `None` when none is given.
///
/// # Errors
///
/// `VALIDATION_FAILED` as [`page_request`].
pub fn page_limit(text: Option<&str>) -> Result<Option<u16>, BusinessError> {
    let mut fields = Fields::new();
    let limit = limit_parameter(&mut fields, text, DEFAULT_PAGE_LIMIT);
    fields.finish()?;
    Ok(text.map(|_| limit))
}

/// The page request of `page`, for every list but the cards of a column (web-api.md Pagination):
/// `limit` a whole number from 1 to [`MAX_PAGE_LIMIT`], [`DEFAULT_PAGE_LIMIT`] when absent; `offset`
/// a whole number of at least 0, 0 when absent, read as 2⁶⁴ − 1 beyond it, so that it gives the
/// empty page of FR-PLT-025; `page`, the pages of `limit` items to skip before it; `order` `asc`
/// (default) or `desc`.
///
/// # Errors
///
/// One `VALIDATION_FAILED` with every refused parameter: `limit` and `offset` as `MALFORMED` or
/// `OUT_OF_RANGE` with their `value` (FR-PLT-024), `order` as `MALFORMED` (W3).
pub fn page_request(page: &PageInput) -> Result<PageAsked, BusinessError> {
    request_with_default(page, DEFAULT_PAGE_LIMIT)
}

/// The page request of the cards of a column (web-api.md Board column pages): as [`page_request`],
/// with [`DEFAULT_CARD_LIMIT`] when no `limit` is given and no order (FR-PLT-033).
///
/// # Errors
///
/// As [`page_request`].
pub fn card_page_request(input: &CardPageInput) -> Result<PageAsked, BusinessError> {
    let page = PageInput {
        limit: input.limit.clone(),
        offset: input.offset.clone(),
        ..PageInput::default()
    };
    request_with_default(&page, DEFAULT_CARD_LIMIT)
}

/// The page request of `page`, with `default` items when it gives no `limit`.
fn request_with_default(page: &PageInput, default: u16) -> Result<PageAsked, BusinessError> {
    let mut fields = Fields::new();
    let limit = limit_parameter(&mut fields, page.limit.as_deref(), default);
    let offset = page_parameter(
        &mut fields,
        ("offset", page.offset.as_deref()),
        0,
        0..=u64::MAX,
    );
    let before = page.page.map_or(0, |page| {
        u64::from(page.saturating_sub(1)) * u64::from(limit)
    });
    let given = page.order.as_deref().and_then(list_order);
    if page.order.is_some() && given.is_none() {
        fields.refuse("order", FieldCode::Malformed, "W3");
    }
    fields.finish()?;
    Ok(PageAsked {
        request: PageRequest {
            offset: before.saturating_add(offset),
            limit,
            order: match given {
                None | Some(ListOrder::Asc) => Order::Asc,
                Some(ListOrder::Desc) => Order::Desc,
            },
        },
        given,
    })
}

/// A whole number written in digits: the one form in which a field takes a number (FR-PLT-036).
/// No space, no `+`, no fraction and no exponent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Whole {
    /// Written with a `-`.
    minus: bool,
    /// The number without its sign; `None` beyond 64 bits.
    magnitude: Option<u64>,
}

impl Whole {
    /// The number that `text` writes: an optional `-` and ASCII digits.
    fn read(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('-');
        let minus = digits.is_some();
        let digits = digits.unwrap_or(text);
        // Digits only, so parsing fails on overflow alone.
        is_digits(digits).then(|| Self {
            minus,
            magnitude: digits.parse().ok(),
        })
    }

    /// The number, read as 2⁶⁴ − 1 beyond it, when it is in `range`; else `OUT_OF_RANGE`.
    fn within(self, range: RangeInclusive<u64>) -> Result<u64, FieldCode> {
        let number = self.magnitude.unwrap_or(u64::MAX);
        let negative = self.minus && number != 0;
        (!negative && range.contains(&number))
            .then_some(number)
            .ok_or(FieldCode::OutOfRange)
    }
}

/// The WIP limit that `text`, trimmed and not empty, writes (FR-KBN-036, D33): `MALFORMED` when it
/// is no whole number, `OUT_OF_RANGE` outside 1 to [`WipLimit::MAX`]. A number that a signed
/// 64-bit integer does not hold is `MALFORMED`: read from JSON it has an exponent, and the refusal
/// is the same on every interface (FR-PLT-034).
pub fn wip_limit(text: &str) -> Result<WipLimit, FieldCode> {
    let number = Whole::read(text)
        .filter(|n| n.magnitude.is_some_and(|m| i64::try_from(m).is_ok()))
        .ok_or(FieldCode::Malformed)?
        .within(1..=u64::from(WipLimit::MAX))?;
    u16::try_from(number)
        .ok()
        .and_then(|limit| WipLimit::new(limit).ok())
        .ok_or(FieldCode::OutOfRange)
}

/// Whether `text` is only digits, and not empty.
#[must_use]
pub fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The number of type `T` that `text`, only digits, writes: no sign, no space, no fraction.
#[must_use]
pub fn whole<T: TryFrom<u64>>(text: &str) -> Option<T> {
    let number = Whole::read(text).filter(|number| !number.minus)?;
    T::try_from(number.magnitude?).ok()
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

/// The Work Item named by a path parameter; an id beyond the `work_items` id range names no
/// Work Item, `NOT_FOUND`.
pub fn work_item_path(id: u32) -> Result<WorkItemId, BusinessError> {
    WorkItemId::new(id).map_err(|_| work_item_not_found())
}

/// A UTC date-time `YYYY-MM-DDTHH:MM:SS`, optionally followed by `Z`, whole seconds; `None`
/// for any other text, another offset or a fraction (web-api.md Representation).
#[must_use]
pub fn parse_date_time(text: &str) -> Option<UtcDateTime> {
    UtcDateTime::parse_local(text.strip_suffix('Z').unwrap_or(text))
}
