//! The Work Item filter of the Work Item list and the board reads (FR-VIEW-035…046,
//! FR-KBN-034, FR-KBN-063; business-outputs.md Work Item filter; web-api.md W21, Work Item
//! filter).
//!
//! [`parse`] turns the decoded query pairs into tokens by the key and value rules and the
//! refusal steps 1–5 of web-api.md (Work Item filter, Refusals), the deprecated aliases
//! included (FR-VIEW-046); [`resolve`] runs steps 6 and 7 with plain reads after the read permission
//! check and gives the [`AppliedFilter`], in canonical order, and its [`WorkItemQuery`]. In mode
//! `Request` the first failing step refuses, every entry of that step together; in mode
//! `Remembered` a failing token is dropped and the others kept (FR-KBN-063).
//!
//! [`PlanningFilter`] reads the filter of the Sprint, the Release, the tag, the member and the
//! administration lists and of the audit logs by the same keys and steps (FR-SPR-039, FR-REL-031,
//! FR-TAG-022, FR-ACC-028, FR-PRJ-025, FR-IDN-035, FR-AUD-024).

use std::cmp::Ordering;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AppliedFilter, AppliedToken, EmptyPlanningList, FilterField, FilterInput, FilterMode, FilterOp,
    FilterValue, FilterView, ReleaseOption, SpecialValue, SprintOption, UserRef, WorkItemState,
};
use planner_business_contracts::error::{BusinessError, ErrorExtension, FieldCode, FieldError};
use planner_data::backend::IDataBackend;
use planner_data::query::{Condition, NameSearch, Search, WorkItemQuery};
use planner_domain::entities::Tag;
use planner_domain::enums::{ILiteralEnum, ReleaseState, WorkItemKind};
use planner_domain::ids::{ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::time::UtcDate;
use planner_domain::values::{ProjectName, TagName, TagValue};

use crate::internal::calls;
use crate::internal::designators::user_of_email;
use crate::internal::input::{is_digits, one_date, trimmed, whole};
use crate::internal::outputs::{user_label, user_ref};
use crate::internal::plumbing::central::users;
use crate::internal::plumbing::project::{releases, sprints, work_items};
use crate::internal::refusal::{no_user_detail, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;

/// At most 20 tokens in a filter (FR-VIEW-044).
pub const MAX_TOKENS: usize = 20;
/// At most 50 values in one token (FR-VIEW-044).
pub const MAX_VALUES: usize = 50;

/// The key of the free text (FR-VIEW-041).
const SEARCH: &str = "search";

/// What a key designates (web-api.md Work Item filter, Keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// A field under an operator.
    Token(FilterField, FilterOp),
    /// The free text.
    Search,
}

/// The key `key`, exact and lower case: `<field>`, `not[<field>]`, `or[<field>]` or `search`;
/// `None` for any other key, `search` inside brackets included.
fn key(key: &str) -> Option<Key> {
    if key == SEARCH {
        return Some(Key::Search);
    }
    let (op, name) = operator(key);
    FilterField::from_name(name).map(|field| Key::Token(field, op))
}

/// The operator of `key` and the name that it is applied to.
fn operator(key: &str) -> (FilterOp, &str) {
    let inside = |prefix| {
        key.strip_prefix(prefix)
            .and_then(|key: &str| key.strip_suffix(']'))
    };
    if let Some(name) = inside("not[") {
        (FilterOp::IsNot, name)
    } else if let Some(name) = inside("or[") {
        (FilterOp::IsOneOf, name)
    } else {
        (FilterOp::Is, key)
    }
}

/// The fields of `view`, in table order (FR-VIEW-042).
#[must_use]
pub fn fields_of(view: FilterView) -> Vec<FilterField> {
    FilterField::ALL
        .into_iter()
        .filter(|f| view == FilterView::List || *f != FilterField::State)
        .collect()
}

/// Whether `special` may be given with `op`, and is suggested with it (FR-VIEW-039,
/// FR-VIEW-047); `None` and `Any` also need to be the sole value of their `=` key, checked by
/// [`parse`].
#[must_use]
pub const fn special_allows(special: SpecialValue, op: FilterOp) -> bool {
    match special {
        SpecialValue::None | SpecialValue::Any => matches!(op, FilterOp::Is),
        SpecialValue::Me => true,
        SpecialValue::Current | SpecialValue::Unreleased | SpecialValue::Released => {
            matches!(op, FilterOp::Is | FilterOp::IsNot)
        }
    }
}

/// The special value `value` of `field`, when `field` takes it (FR-VIEW-039).
fn special_of(field: FilterField, value: &str) -> Option<SpecialValue> {
    SpecialValue::from_literal(value).filter(|s| field.special_values().contains(s))
}

/// The tag written exactly `text`: `name` or `name::value` (BR-TAG-002); `None` when `text`
/// has no such form.
#[must_use]
pub fn written_form(text: &str) -> Option<(TagName, Option<TagValue>)> {
    let (name, value) = match text.split_once("::") {
        Some((name, value)) => (name, Some(value)),
        None => (text, None),
    };
    let tag_name = TagName::new(name).ok().filter(|n| n.as_str() == name)?;
    let tag_value = match value {
        None => None,
        Some(value) => Some(TagValue::new(value).ok().filter(|v| v.as_str() == value)?),
    };
    Some((tag_name, tag_value))
}

/// A value of a parsed token, before resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Raw {
    /// A special value the field takes.
    Special(SpecialValue),
    /// The digits of an id: a user, a Sprint, a Release or a Work Item.
    Digits(String),
    /// A tag written form.
    Tag(String, TagName, Option<TagValue>),
    /// A Work Item type.
    Kind(WorkItemKind),
    /// A state.
    State(WorkItemState),
    /// The `email` of a user (FR-VIEW-040), given by a caller by token.
    Email(String),
}

/// A parsed token: one key's values, de-duplicated, in first-occurrence order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    field: FilterField,
    op: FilterOp,
    values: Vec<Raw>,
}

/// A filter after the refusal steps 1–5 (business-outputs.md Work Item filter, Parse).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    tokens: Vec<Token>,
    search: Option<String>,
    mode: FilterMode,
}

/// The values of one key, in first-occurrence order, without repeats.
#[derive(Debug)]
struct Group {
    key: String,
    values: Vec<String>,
}

/// Groups `pairs` by key in first-occurrence order, a value given twice under one key counting
/// once, after reading the deprecated aliases (FR-VIEW-046): `assignee=none` and, from a caller by
/// token (`by_token`), `no_assignee=true` are `assignee=None`, `no_assignee=false` is no element.
/// The WEBSITE has no parameter `no_assignee`: it is a key like any other, which names no field
/// (FR-VIEW-036). Returns the groups, the refused `no_assignee` values, and whether
/// `no_assignee=true` was given.
fn group(pairs: &[(String, String)], by_token: bool) -> (Vec<Group>, Vec<String>, bool) {
    let mut groups: Vec<Group> = Vec::new();
    let mut refused_alias = Vec::new();
    let mut alias_none = false;
    for (key, value) in pairs {
        let (key, value) = match (key.as_str(), value.as_str()) {
            ("no_assignee", "true") if by_token => {
                alias_none = true;
                ("assignee", SpecialValue::None.as_str())
            }
            ("no_assignee", "false") if by_token => continue,
            ("no_assignee", other) if by_token => {
                if !refused_alias.iter().any(|v: &String| v == other) {
                    refused_alias.push(other.to_owned());
                }
                continue;
            }
            ("assignee", "none") => ("assignee", SpecialValue::None.as_str()),
            (key, value) => (key, value),
        };
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => {
                if !group.values.iter().any(|v| v == value) {
                    group.values.push(value.to_owned());
                }
            }
            None => groups.push(Group {
                key: key.to_owned(),
                values: vec![value.to_owned()],
            }),
        }
    }
    (groups, refused_alias, alias_none)
}

/// The refusals of one step, or nothing.
#[derive(Debug, Default)]
struct Step {
    errors: Vec<FieldError>,
}

impl Step {
    fn push(&mut self, error: FieldError) {
        self.errors.push(error);
    }

    /// `Err` with every entry of the step, in mode `Request`; `Ok` otherwise.
    fn finish(self, mode: FilterMode) -> Result<(), BusinessError> {
        if self.errors.is_empty() || mode == FilterMode::Remembered {
            Ok(())
        } else {
            Err(BusinessError::validation(
                "The filter is invalid.",
                self.errors,
            ))
        }
    }
}

/// A classified key with its values, between the steps.
#[derive(Debug)]
struct Classified {
    key: String,
    field: FilterField,
    op: FilterOp,
    values: Vec<String>,
}

/// Whether the values of a token of `field` with `op` are separate tokens: each value of `tag`
/// with `=` is a condition of its own (FR-VIEW-037, FR-VIEW-044).
const fn values_are_tokens(field: FilterField, op: FilterOp) -> bool {
    matches!((field, op), (FilterField::Tag, FilterOp::Is))
}

/// Parses `input` for `view` (refusal steps 1–5 of web-api.md Work Item filter). A `caller` by
/// token may name a user by `email` (FR-CLI-018) and give `no_assignee` (FR-VIEW-046), a session
/// may not (FR-IDN-026, FR-VIEW-036).
///
/// # Errors
///
/// In mode `Request`, `VALIDATION_FAILED` with every entry of the first failing step:
/// `UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `MALFORMED`, `SINGLE_VALUE` or `LIMIT_EXCEEDED`. In
/// mode `Remembered`, never.
#[expect(
    clippy::too_many_lines,
    reason = "the five refusal steps in their order (web-api.md Work Item filter, Refusals)"
)]
pub fn parse(
    input: &FilterInput,
    view: FilterView,
    mode: FilterMode,
    caller: &Caller,
) -> Result<Parsed, BusinessError> {
    let (groups, refused_alias, alias_none) = group(&input.pairs, !caller.is_session());

    // Step 1: keys that name no field of the view.
    let mut step = Step::default();
    let mut classified: Vec<Classified> = Vec::new();
    let mut searches: Vec<String> = Vec::new();
    for group in groups {
        match key(&group.key) {
            Some(Key::Search) => searches = group.values,
            Some(Key::Token(FilterField::State, _)) if view == FilterView::Board => {
                step.push(FieldError::new(
                    group.key,
                    FieldCode::UnknownField,
                    "FR-VIEW-042",
                ));
            }
            Some(Key::Token(field, op)) => classified.push(Classified {
                key: op.key(field),
                field,
                op,
                values: group.values,
            }),
            None => step.push(FieldError::new(
                group.key,
                FieldCode::UnknownField,
                "FR-VIEW-036",
            )),
        }
    }
    step.finish(mode)?;

    // Step 2: operators the field does not take; special values with an operator they do not
    // take, or `None` / `Any` not the sole value of their `=` key.
    let mut step = Step::default();
    classified.retain_mut(|c| {
        if !c.field.operators().contains(&c.op) {
            step.push(FieldError::new(
                c.key.clone(),
                FieldCode::OperatorNotAllowed,
                "FR-VIEW-036",
            ));
            return false;
        }
        let several = c.values.len() > 1;
        let alias_conflict = alias_none && c.field == FilterField::Assignee && c.op == FilterOp::Is;
        let mut refused = Vec::new();
        for value in &c.values {
            let Some(special) = special_of(c.field, value) else {
                continue;
            };
            // `no_assignee=true` with another `assignee` value is SINGLE_VALUE (step 4).
            let not_sole = special.stands_alone() && several && !alias_conflict;
            if !special_allows(special, c.op) || not_sole {
                refused.push(value.clone());
            }
        }
        if refused.is_empty() {
            return true;
        }
        for value in &refused {
            step.push(
                FieldError::new(c.key.clone(), FieldCode::OperatorNotAllowed, "FR-VIEW-039")
                    .with_value(value.clone()),
            );
        }
        if values_are_tokens(c.field, c.op) {
            c.values.retain(|v| !refused.contains(v));
            !c.values.is_empty()
        } else {
            false
        }
    });
    step.finish(mode)?;

    // Step 3: values of no form of their field.
    let mut step = Step::default();
    for value in &refused_alias {
        step.push(
            FieldError::new("no_assignee", FieldCode::Malformed, "FR-VIEW-046")
                .with_value(value.clone()),
        );
    }
    let mut tokens: Vec<(String, Token)> = Vec::new();
    for c in classified {
        let mut values = Vec::with_capacity(c.values.len());
        let mut malformed = Vec::new();
        for value in &c.values {
            match raw_value(c.field, value, caller) {
                Ok(raw) => values.push(raw),
                Err(requirement) => malformed.push((value.clone(), requirement)),
            }
        }
        for (value, requirement) in &malformed {
            step.push(
                FieldError::new(c.key.clone(), FieldCode::Malformed, requirement)
                    .with_value(value.clone()),
            );
        }
        let keep = malformed.is_empty() || (values_are_tokens(c.field, c.op) && !values.is_empty());
        if keep {
            tokens.push((
                c.key,
                Token {
                    field: c.field,
                    op: c.op,
                    values,
                },
            ));
        }
    }
    step.finish(mode)?;

    // Step 4: more than one value where the filter allows one.
    let mut step = Step::default();
    tokens.retain(|(key, token)| {
        if token.field.takes_one(token.op) && token.values.len() > 1 {
            let requirement = match token.field {
                FilterField::State => "FR-VIEW-042",
                FilterField::Assignee if alias_none => "FR-VIEW-046",
                _ => "FR-VIEW-038",
            };
            step.push(FieldError::new(
                key.clone(),
                FieldCode::SingleValue,
                requirement,
            ));
            false
        } else {
            true
        }
    });
    let search = one_search(&searches, "FR-VIEW-041", &mut step);
    step.finish(mode)?;

    // Step 5: more than 20 tokens, or more than 50 values under one key.
    let mut step = Step::default();
    tokens.retain(|(key, token)| {
        if token.values.len() > MAX_VALUES {
            step.push(
                FieldError::new(key.clone(), FieldCode::LimitExceeded, "FR-VIEW-044")
                    .with_limit(limit_u32(MAX_VALUES)),
            );
            false
        } else {
            true
        }
    });
    tokens.sort_by_key(|(_, t)| (t.field, t.op));
    let counted: usize = tokens
        .iter()
        .map(|(_, t)| {
            if values_are_tokens(t.field, t.op) {
                t.values.len()
            } else {
                1
            }
        })
        .sum::<usize>()
        + usize::from(search.is_some());
    let mut search = search;
    if counted > MAX_TOKENS {
        step.push(
            FieldError::new("filter", FieldCode::LimitExceeded, "FR-VIEW-044")
                .with_limit(limit_u32(MAX_TOKENS)),
        );
        // Mode `Remembered`: the first 20 tokens in canonical order are kept.
        let mut room = MAX_TOKENS;
        tokens.retain_mut(|(_, t)| {
            if values_are_tokens(t.field, t.op) {
                t.values.truncate(room);
                room -= t.values.len();
                !t.values.is_empty()
            } else if room > 0 {
                room -= 1;
                true
            } else {
                false
            }
        });
        if room == 0 {
            search = None;
        }
    }
    step.finish(mode)?;

    Ok(Parsed {
        tokens: tokens.into_iter().map(|(_, t)| t).collect(),
        search,
        mode,
    })
}

/// The free text of a filter that gives `searches`, trimmed, `None` when empty (FR-VIEW-041); more
/// than one is refused in `step`, citing `requirement`, and drops them all in mode `Remembered`
/// (FR-KBN-063).
fn one_search(searches: &[String], requirement: &'static str, step: &mut Step) -> Option<String> {
    match searches {
        [] => None,
        [one] => trimmed(Some(one)).map(str::to_owned),
        _ => {
            step.push(FieldError::new(SEARCH, FieldCode::SingleValue, requirement));
            None
        }
    }
}

/// The filter of a list with one field and a free text, `S` being the type of the field: the state of
/// a Sprint, of a Release or of a user, the type of a tag, the role of a member, or the action of an
/// audit entry (BR-SPR-004, BR-REL-003, BR-IDN-002, BR-TAG-004, BR-ACC-004, BR-AUD-003). A list with
/// a free text alone has [`NoField`] (BR-PRJ-002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanningFilter<S> {
    /// The value of the field to keep.
    pub value: Option<S>,
    /// The free text, trimmed and not empty.
    pub search: Option<String>,
    /// The first date to keep, always `None` for a list without dates.
    pub from: Option<UtcDate>,
    /// The last date to keep, always `None` for a list without dates.
    pub to: Option<UtcDate>,
}

/// The keys of the interval of dates of an audit log.
const FROM: &str = "from";
const TO: &str = "to";

/// The field of a list that has none: no value exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoField {}

impl ILiteralEnum for NoField {
    const LITERALS: &'static [&'static str] = &[];

    fn from_literal(_: &str) -> Option<Self> {
        None
    }
}

impl PlanningFilter<NoField> {
    /// Reads `input` as [`PlanningFilter::parse`] for a list that takes a free text and no field
    /// (FR-PRJ-025).
    ///
    /// # Errors
    ///
    /// `VALIDATION_FAILED` with every entry of the first failing step, each citing `requirement`:
    /// `UNKNOWN_FIELD` for any key but `search`, or `SINGLE_VALUE`.
    pub fn parse_search(
        input: &FilterInput,
        requirement: &'static str,
    ) -> Result<Self, BusinessError> {
        Self::read(input, None, false, requirement)
    }
}

impl<S: ILiteralEnum> PlanningFilter<S> {
    /// Reads `input` by the keys, the steps and the codes of the Work Item filter ([`parse`]), with
    /// `field` as its only field and `=` as its only operator (FR-SPR-039, FR-REL-031, FR-TAG-022,
    /// FR-ACC-028, FR-IDN-035, FR-AUD-024).
    ///
    /// # Errors
    ///
    /// `VALIDATION_FAILED` with every entry of the first failing step, each citing `requirement`:
    /// `UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `MALFORMED`, whose detail states the values
    /// accepted, or `SINGLE_VALUE`.
    pub fn parse(
        input: &FilterInput,
        field: &'static str,
        requirement: &'static str,
    ) -> Result<Self, BusinessError> {
        Self::read(input, Some(field), false, requirement)
    }

    /// Reads `input` as [`PlanningFilter::parse`] for a list that also takes an interval of dates:
    /// `from` and `to`, each a UTC date `YYYY-MM-DD`, both included (BR-AUD-003).
    ///
    /// # Errors
    ///
    /// As [`PlanningFilter::parse`], and for `from` and `to`, naming the value: `MALFORMED`, an empty
    /// one included; `OUT_OF_RANGE` citing FR-PLT-037 with the dates accepted; or, on both,
    /// `END_BEFORE_START` when `from` is later than `to` (FR-AUD-024).
    pub fn parse_dated(
        input: &FilterInput,
        field: &'static str,
        requirement: &'static str,
    ) -> Result<Self, BusinessError> {
        Self::read(input, Some(field), true, requirement)
    }

    /// The reading of [`PlanningFilter::parse`], `field` being `None` for a list without one
    /// and `dates` whether it takes [`FROM`] and [`TO`].
    fn read(
        input: &FilterInput,
        field: Option<&'static str>,
        dates: bool,
        requirement: &'static str,
    ) -> Result<Self, BusinessError> {
        // `no_assignee` is an alias of the Work Item filter: here it is a key like any other.
        let (groups, _, _) = group(&input.pairs, false);

        let mut step = Step::default();
        let mut operators = Step::default();
        let mut given = Vec::new();
        let mut searches = Vec::new();
        let (mut froms, mut tos) = (Vec::new(), Vec::new());
        for group in groups {
            match operator(&group.key) {
                (FilterOp::Is, SEARCH) => searches = group.values,
                (FilterOp::Is, name) if Some(name) == field => given = group.values,
                (FilterOp::Is, FROM) if dates => froms = group.values,
                (FilterOp::Is, TO) if dates => tos = group.values,
                (_, name) if Some(name) == field || (dates && [FROM, TO].contains(&name)) => {
                    operators.push(FieldError::new(
                        group.key,
                        FieldCode::OperatorNotAllowed,
                        requirement,
                    ));
                }
                _ => step.push(FieldError::new(
                    group.key,
                    FieldCode::UnknownField,
                    requirement,
                )),
            }
        }
        step.finish(FilterMode::Request)?;
        operators.finish(FilterMode::Request)?;

        // Without a field nothing is given for it, so its name is never written.
        let field = field.unwrap_or_default();
        let mut read = Vec::with_capacity(given.len());
        let mut malformed = Vec::new();
        for text in given {
            match S::from_literal(&text) {
                Some(value) => read.push(value),
                None => malformed.push(
                    FieldError::new(field, FieldCode::Malformed, requirement).with_value(text),
                ),
            }
        }
        let mut accepted = Vec::new();
        if !malformed.is_empty() {
            accepted.push(format!("{field} is one of {}", S::LITERALS.join(", ")));
        }
        let from = filter_dates(FROM, &froms, requirement, &mut malformed);
        let to = filter_dates(TO, &tos, requirement, &mut malformed);
        for name in [FROM, TO] {
            if malformed.iter().any(|error| error.field == name) {
                accepted.push(format!("{name} is a date YYYY-MM-DD"));
            }
        }
        if !malformed.is_empty() {
            return Err(BusinessError::validation(
                format!("The filter is invalid: {}.", accepted.join("; ")),
                malformed,
            ));
        }

        let mut step = Step::default();
        for (field, dates) in [(FROM, &from), (TO, &to)] {
            if dates.len() > 1 {
                step.push(FieldError::new(field, FieldCode::SingleValue, requirement));
            }
        }
        if read.len() > 1 {
            step.push(FieldError::new(field, FieldCode::SingleValue, requirement));
        }
        let search = one_search(&searches, requirement, &mut step);
        step.finish(FilterMode::Request)?;

        let (from, to) = (from.first().copied(), to.first().copied());
        if let (Some(from), Some(to)) = (from, to)
            && to < from
        {
            let refuse = |field, date: UtcDate| {
                FieldError::new(field, FieldCode::EndBeforeStart, requirement)
                    .with_value(date.format())
            };
            return Err(BusinessError::validation(
                "The filter is invalid: from is not later than to.",
                vec![refuse(FROM, from), refuse(TO, to)],
            ));
        }
        Ok(Self {
            value: read.pop(),
            search,
            from,
            to,
        })
    }

    /// Why a page of the list under this filter is empty, `all` being the entities under it
    /// without the value of its field.
    #[must_use]
    pub const fn why_empty(&self, all: u32) -> EmptyPlanningList {
        let dated = self.from.is_some() || self.to.is_some();
        if self.value.is_none() && self.search.is_none() && !dated && all == 0 {
            EmptyPlanningList::Project
        } else {
            EmptyPlanningList::Filter
        }
    }

    /// The free text as a search, an id being made by `id` from its number, `None` for a number
    /// beyond the id range (BR-SPR-004, BR-REL-003, BR-TAG-004, BR-ACC-004, BR-PRJ-002, BR-IDN-002,
    /// BR-AUD-003).
    #[must_use]
    pub fn name_search<N: TryFrom<u64>, I>(
        &self,
        id: impl FnOnce(N) -> Option<I>,
    ) -> Option<NameSearch<I>> {
        self.search.as_deref().map(|text| match id_digits(text) {
            None => NameSearch::Name(text.to_owned()),
            Some(digits) => whole(digits)
                .and_then(id)
                .map_or(NameSearch::Nothing, NameSearch::Id),
        })
    }
}

/// The dates given for `field`, an empty one being none; those refused are pushed to `refused`,
/// each naming its value.
fn filter_dates(
    field: &'static str,
    values: &[String],
    requirement: &'static str,
    refused: &mut Vec<FieldError>,
) -> Vec<UtcDate> {
    let mut dates = Vec::with_capacity(values.len());
    for value in values {
        let date = one_date(field, value, requirement).and_then(|date| {
            date.ok_or_else(|| FieldError::new(field, FieldCode::Malformed, requirement).into())
        });
        match date {
            Ok(date) => dates.push(date),
            Err(error) => refused.push(error.with_value(value.clone())),
        }
    }
    dates.dedup();
    dates
}

/// The digits of the free text `text`, already trimmed, when it is `#` followed only by digits: it
/// then selects by id (FR-VIEW-041).
fn id_digits(text: &str) -> Option<&str> {
    text.strip_prefix('#').filter(|digits| is_digits(digits))
}

/// A limit of FR-VIEW-044 as the `limit` member carries it.
fn limit_u32(limit: usize) -> u32 {
    u32::try_from(limit).unwrap_or(u32::MAX)
}

/// The parsed value `value` of `field`, or the requirement of its `MALFORMED` refusal
/// (step 3; FR-VIEW-036, FR-CLI-018 for an empty `assignee`).
fn raw_value(field: FilterField, value: &str, caller: &Caller) -> Result<Raw, &'static str> {
    if let Some(special) = special_of(field, value) {
        return Ok(Raw::Special(special));
    }
    let digits = is_digits(value);
    match field {
        FilterField::Assignee if value.trim().is_empty() => Err("FR-CLI-018"),
        FilterField::Assignee
        | FilterField::Sprint
        | FilterField::Release
        | FilterField::Parent
            if digits =>
        {
            Ok(Raw::Digits(value.to_owned()))
        }
        FilterField::Assignee if !caller.is_session() => Ok(Raw::Email(value.to_owned())),
        FilterField::Tag => written_form(value)
            .map(|(name, tag_value)| Raw::Tag(value.to_owned(), name, tag_value))
            .ok_or("FR-VIEW-036"),
        FilterField::Kind => WorkItemKind::from_literal(value)
            .map(Raw::Kind)
            .ok_or("FR-VIEW-036"),
        FilterField::State => WorkItemState::from_literal(value)
            .map(Raw::State)
            .ok_or("FR-VIEW-036"),
        _ => Err("FR-VIEW-036"),
    }
}

/// A filter resolved for the caller: as applied, in canonical order, and as the data layer's
/// query (business-outputs.md Work Item filter, Resolve, Output, Query).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The filter as applied.
    pub applied: AppliedFilter,
    /// The query of the data layer.
    pub query: WorkItemQuery,
}

/// `NOT_FOUND` naming the filter value `value` of `field`, of no entity (FR-VIEW-045).
fn no_entity(field: FilterField, value: &str, detail: &str) -> BusinessError {
    not_found(detail)
        .with_requirement("FR-VIEW-045")
        .with_extension(ErrorExtension::FilterValue {
            field: field.as_str(),
            value: value.to_owned(),
        })
}

/// The position of `value` in the short list `of`, as a sort key.
fn position<T: PartialEq>(of: &[T], value: &T) -> u32 {
    of.iter()
        .position(|v| v == value)
        .map_or(0, |at| u32::try_from(at).unwrap_or(u32::MAX))
}

/// A resolved value: as applied, and its query form.
#[derive(Debug, Clone)]
enum Value {
    Special(SpecialValue),
    User(UserRef),
    Tag(Tag),
    Sprint(SprintOption),
    Release(ReleaseOption),
    Kind(WorkItemKind),
    WorkItem(WorkItemId),
    State(WorkItemState),
}

impl Value {
    /// The canonical order of two values of `field`: special values first, in the order of the
    /// Values table, then ids ascending, tags by written form in byte order, kinds in FR-WI-001
    /// order.
    fn canonical_cmp(&self, other: &Self, field: FilterField) -> Ordering {
        if let (Self::Tag(a), Self::Tag(b)) = (self, other) {
            return a.cmp_written(b);
        }
        let key = |value: &Self| match value {
            Self::Special(special) => (0, position(field.special_values(), special)),
            Self::User(user) => (1, user.id.get()),
            Self::Tag(_) => (1, 0),
            Self::Sprint(sprint) => (1, u32::from(sprint.id.get())),
            Self::Release(release) => (1, u32::from(release.id.get())),
            Self::Kind(kind) => (1, position(&WorkItemKind::ALL, kind)),
            Self::WorkItem(id) => (1, id.get()),
            Self::State(state) => (1, u32::from(*state == WorkItemState::Closed)),
        };
        key(self).cmp(&key(other))
    }

    fn applied(self) -> FilterValue {
        match self {
            Self::Special(special) => FilterValue::Special(special),
            Self::User(user) => FilterValue::User(user),
            Self::Tag(tag) => FilterValue::Tag(tag),
            Self::Sprint(sprint) => FilterValue::Sprint(sprint),
            Self::Release(release) => FilterValue::Release(release),
            Self::Kind(kind) => FilterValue::Kind(kind),
            Self::WorkItem(id) => FilterValue::WorkItem(id),
            Self::State(state) => FilterValue::State(state),
        }
    }
}

/// Resolves `parsed` (refusal steps 6 and 7) with plain reads, in `tx` when given, after the read
/// permission check: `Me` is `caller`; `Current` the `active` Sprint, kept as such in the
/// output; a tag written form its tag; an id its entity, a user whatever their role or state
/// (FR-VIEW-039, FR-VIEW-040, FR-VIEW-045).
///
/// # Errors
///
/// In mode `Request`, `NOT_FOUND` with requirement FR-VIEW-045 and `filter_value` for the first
/// value, in canonical order, that designates no entity; then the refusal of the first `email` that
/// is not that of one active user ([`user_of_email`]); in mode `Remembered`, the token is
/// dropped instead. A data failure in both modes.
#[expect(
    clippy::too_many_lines,
    reason = "one resolution per field of the Filter tokens table (FR-VIEW-040)"
)]
pub async fn resolve<B, R, P>(
    mut tx: Option<&mut B::Tx<'_>>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
    caller: UserId,
    parsed: Parsed,
) -> Result<Resolved, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let mode = parsed.mode;
    let mut resolved: Vec<(FilterField, FilterOp, Vec<Value>)> = Vec::new();
    let mut active: Option<Option<SprintId>> = None;
    // Read once, for the first `email`.
    let mut emails: Option<Vec<(UserId, String)>> = None;
    let mut no_user = None;
    for token in parsed.tokens {
        let mut values = Vec::with_capacity(token.values.len());
        let mut dropped = false;
        for raw in token.values {
            let found: Option<Value> = match raw {
                Raw::Special(special) => Some(Value::Special(special)),
                Raw::Kind(kind) => Some(Value::Kind(kind)),
                Raw::State(state) => Some(Value::State(state)),
                Raw::Email(email) => {
                    if emails.is_none() {
                        emails = Some(
                            calls::active_emails::<B, R::Users>(central.users(), tx.as_deref_mut())
                                .await?,
                        );
                    }
                    match user_of_email(emails.as_deref().unwrap_or_default(), &email) {
                        Ok(id) => {
                            users::get::<B, R::Users>(central.users(), tx.as_deref_mut(), &id)
                                .await?
                                .map(|user| Value::User(user_ref(&user)))
                        }
                        // Step 7, after step 6 has judged every other value.
                        Err(refusal) => {
                            no_user.get_or_insert(refusal);
                            None
                        }
                    }
                }
                Raw::Digits(digits) => {
                    let value = match token.field {
                        FilterField::Assignee => {
                            match whole(&digits).and_then(|n| UserId::new(n).ok()) {
                                Some(id) => users::get::<B, R::Users>(
                                    central.users(),
                                    tx.as_deref_mut(),
                                    &id,
                                )
                                .await?
                                .map(|user| Value::User(user_ref(&user))),
                                None => None,
                            }
                        }
                        FilterField::Sprint => match whole(&digits) {
                            Some(id) => sprints::get::<B, P::Sprints>(
                                repositories.sprints(),
                                tx.as_deref_mut(),
                                name,
                                &SprintId::new(id),
                            )
                            .await?
                            .map(|s| {
                                Value::Sprint(SprintOption {
                                    id: s.id,
                                    name: s.name().clone(),
                                })
                            }),
                            None => None,
                        },
                        FilterField::Release => match whole(&digits) {
                            Some(id) => releases::get::<B, P::Releases>(
                                repositories.releases(),
                                tx.as_deref_mut(),
                                name,
                                &ReleaseId::new(id),
                            )
                            .await?
                            .map(|r| {
                                Value::Release(ReleaseOption {
                                    id: r.id,
                                    name: r.name().clone(),
                                })
                            }),
                            None => None,
                        },
                        _ => match whole(&digits).and_then(|n| WorkItemId::new(n).ok()) {
                            Some(id) => work_items::exists::<B, P::WorkItems>(
                                repositories.work_items(),
                                tx.as_deref_mut(),
                                name,
                                &id,
                            )
                            .await?
                            .then_some(Value::WorkItem(id)),
                            None => None,
                        },
                    };
                    if value.is_none() && mode == FilterMode::Request {
                        let detail = match token.field {
                            FilterField::Assignee => no_user_detail(&digits),
                            FilterField::Sprint => {
                                format!("No Sprint of this project has id {digits}.")
                            }
                            FilterField::Release => {
                                format!("No Release of this project has id {digits}.")
                            }
                            _ => format!("No Work Item of this project has id {digits}."),
                        };
                        return Err(no_entity(token.field, &digits, &detail).into());
                    }
                    value
                }
                Raw::Tag(written, tag_name, tag_value) => {
                    let tag = calls::tag_by_written_form::<B, P::Tags>(
                        repositories.tags(),
                        tx.as_deref_mut(),
                        name,
                        (&tag_name, tag_value.as_ref()),
                    )
                    .await?;
                    if tag.is_none() && mode == FilterMode::Request {
                        let detail = format!("No tag of this project is written {written}.");
                        return Err(no_entity(token.field, &written, &detail).into());
                    }
                    tag.map(Value::Tag)
                }
            };
            match found {
                Some(value) => values.push(value),
                None => dropped = true,
            }
        }
        // Mode `Remembered`: a stale value drops its token; each value of `tag` `=` is a token.
        if dropped && !values_are_tokens(token.field, token.op) {
            continue;
        }
        if values.is_empty() {
            continue;
        }
        if token.field == FilterField::Sprint
            && values
                .iter()
                .any(|v| matches!(v, Value::Special(SpecialValue::Current)))
            && active.is_none()
        {
            let sprint = calls::active_sprint::<B, P::Sprints>(
                repositories.sprints(),
                tx.as_deref_mut(),
                name,
            )
            .await?;
            active = Some(sprint.map(|s| s.id));
        }
        values.sort_by(|a, b| a.canonical_cmp(b, token.field));
        // A user given both by `id` and by `email`, or an `id` with leading zeros.
        values.dedup_by(|a, b| a.canonical_cmp(b, token.field).is_eq());
        resolved.push((token.field, token.op, values));
    }
    if let Some(refusal) = no_user.filter(|_| mode == FilterMode::Request) {
        return Err(refusal.into());
    }
    let active = active.flatten();
    let mut query = WorkItemQuery::default();
    let mut tokens = Vec::with_capacity(resolved.len());
    for (field, op, values) in resolved {
        query
            .conditions
            .extend(conditions(field, op, &values, caller, active));
        tokens.push(AppliedToken {
            field,
            op,
            values: values.into_iter().map(Value::applied).collect(),
        });
    }
    // A `#<digits>` beyond the id range selects nothing (web-api.md Work Item filter, Values).
    query.search = parsed
        .search
        .as_deref()
        .map(|text| search(text, &mut query));
    Ok(Resolved {
        applied: AppliedFilter {
            tokens,
            search: parsed.search,
        },
        query,
    })
}

/// The search of the free text `text`, already trimmed (FR-VIEW-041): `#` followed only by
/// digits is the Work Item of that id, or nothing when the digits name no possible id (a
/// `Never` condition is then added to `query`); any other text is the title search.
pub fn search(text: &str, query: &mut WorkItemQuery) -> Search {
    match id_digits(text) {
        Some(digits) => {
            if let Some(id) = whole(digits).and_then(|n| WorkItemId::new(n).ok()) {
                Search::Id(id)
            } else {
                query.conditions.push(Condition::Never);
                Search::Title(text.to_owned())
            }
        }
        None => Search::Title(text.to_owned()),
    }
}

/// The user ids of `values`, `Me` being `caller`.
fn user_ids(values: &[Value], caller: UserId) -> Vec<UserId> {
    let mut ids: Vec<UserId> = values
        .iter()
        .filter_map(|v| match v {
            Value::User(user) => Some(user.id),
            Value::Special(SpecialValue::Me) => Some(caller),
            _ => None,
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The query conditions of one applied token (business-outputs.md Work Item filter, Query).
fn conditions(
    field: FilterField,
    op: FilterOp,
    values: &[Value],
    caller: UserId,
    active: Option<SprintId>,
) -> Vec<Condition> {
    let special = |s: SpecialValue| {
        values
            .iter()
            .any(|v| matches!(v, Value::Special(x) if *x == s))
    };
    match (field, op) {
        (FilterField::Assignee, FilterOp::Is) => {
            if special(SpecialValue::None) {
                vec![Condition::AssigneeNone]
            } else if special(SpecialValue::Any) {
                vec![Condition::AssigneeAny]
            } else {
                user_ids(values, caller)
                    .into_iter()
                    .map(Condition::AssigneeIs)
                    .collect()
            }
        }
        (FilterField::Assignee, FilterOp::IsNot) => {
            vec![Condition::AssigneeNotIn(user_ids(values, caller))]
        }
        (FilterField::Assignee, FilterOp::IsOneOf) => {
            vec![Condition::AssigneeIn(user_ids(values, caller))]
        }
        (FilterField::Tag, FilterOp::Is) => values
            .iter()
            .filter_map(|v| match v {
                Value::Special(SpecialValue::None) => Some(Condition::TagNone),
                Value::Special(SpecialValue::Any) => Some(Condition::TagAny),
                Value::Tag(tag) => Some(Condition::TagHas(tag.id)),
                _ => None,
            })
            .collect(),
        (FilterField::Tag, op) => {
            let ids = values
                .iter()
                .filter_map(|v| match v {
                    Value::Tag(tag) => Some(tag.id),
                    _ => None,
                })
                .collect();
            if op == FilterOp::IsNot {
                vec![Condition::TagNoneOf(ids)]
            } else {
                vec![Condition::TagAnyOf(ids)]
            }
        }
        (FilterField::Sprint, op) => sprint_conditions(op, values, active),
        (FilterField::Release, op) => release_conditions(op, values),
        (FilterField::Kind, op) => {
            let kinds: Vec<WorkItemKind> = values
                .iter()
                .filter_map(|v| match v {
                    Value::Kind(kind) => Some(*kind),
                    _ => None,
                })
                .collect();
            if op == FilterOp::IsNot {
                vec![Condition::KindNotIn(kinds)]
            } else {
                vec![Condition::KindIn(kinds)]
            }
        }
        (FilterField::Parent, op) => values
            .iter()
            .filter_map(|v| match (v, op) {
                (Value::Special(SpecialValue::None), _) => Some(Condition::ParentNone),
                (Value::Special(SpecialValue::Any), _) => Some(Condition::ParentAny),
                (Value::WorkItem(id), FilterOp::Is) => Some(Condition::ParentIs(*id)),
                (Value::WorkItem(id), _) => Some(Condition::ParentNot(*id)),
                _ => None,
            })
            .collect(),
        (FilterField::State, _) => values
            .iter()
            .filter_map(|v| match v {
                Value::State(WorkItemState::Open) => Some(Condition::Open),
                Value::State(WorkItemState::Closed) => Some(Condition::Closed),
                _ => None,
            })
            .collect(),
    }
}

/// The conditions of a `sprint` token (FR-VIEW-037, FR-VIEW-039): `Current` is the `active`
/// Sprint, or nothing for `=` and no condition for `!=` when none is active.
fn sprint_conditions(op: FilterOp, values: &[Value], active: Option<SprintId>) -> Vec<Condition> {
    values
        .iter()
        .filter_map(|v| match (v, op) {
            (Value::Special(SpecialValue::None), _) => Some(Condition::SprintNone),
            (Value::Special(SpecialValue::Any), _) => Some(Condition::SprintAny),
            (Value::Special(SpecialValue::Current), FilterOp::Is) => {
                Some(active.map_or(Condition::Never, Condition::SprintIs))
            }
            // No active Sprint: `!=` `Current` drops out (FR-VIEW-039).
            (Value::Special(SpecialValue::Current), _) => active.map(Condition::SprintNot),
            (Value::Sprint(sprint), FilterOp::Is) => Some(Condition::SprintIs(sprint.id)),
            (Value::Sprint(sprint), _) => Some(Condition::SprintNot(sprint.id)),
            _ => None,
        })
        .collect()
}

/// The conditions of a `release` token (FR-VIEW-037, FR-VIEW-039): `Released` and
/// `Unreleased` test the state of the Work Item's Release.
fn release_conditions(op: FilterOp, values: &[Value]) -> Vec<Condition> {
    values
        .iter()
        .filter_map(|v| match (v, op) {
            (Value::Special(SpecialValue::None), _) => Some(Condition::ReleaseNone),
            (Value::Special(SpecialValue::Any), _) => Some(Condition::ReleaseAny),
            (Value::Special(SpecialValue::Released), FilterOp::Is) => {
                Some(Condition::ReleaseStateIs(ReleaseState::Released))
            }
            (Value::Special(SpecialValue::Unreleased), FilterOp::Is) => {
                Some(Condition::ReleaseStateIs(ReleaseState::Unreleased))
            }
            (Value::Special(SpecialValue::Released), _) => {
                Some(Condition::ReleaseStateNot(ReleaseState::Released))
            }
            (Value::Special(SpecialValue::Unreleased), _) => {
                Some(Condition::ReleaseStateNot(ReleaseState::Unreleased))
            }
            (Value::Release(release), FilterOp::Is) => Some(Condition::ReleaseIs(release.id)),
            (Value::Release(release), _) => Some(Condition::ReleaseNot(release.id)),
            _ => None,
        })
        .collect()
}

/// The search of a list of choices by their [`label`], the suggestions of the filter bar, the tags
/// and the boards alike: a label is found when it contains the text [`trimmed`], ignoring letter
/// case; every label is, without a search (FR-VIEW-047, FR-KBN-054, FR-KBN-076, FR-VIEW-095).
#[derive(Debug, Default)]
pub struct LabelSearch(Option<String>);

impl LabelSearch {
    /// The search for `text`.
    pub fn new(text: Option<&str>) -> Self {
        Self(trimmed(text).map(str::to_lowercase))
    }

    /// Whether the search finds `label`.
    #[must_use]
    pub fn finds(&self, label: &str) -> bool {
        self.0
            .as_deref()
            .is_none_or(|text| label.to_lowercase().contains(text))
    }
}

/// The label of a value as the filter bar shows it and the suggestions match it: a user by
/// the name to display (`User #<id>` without one), a tag by its written form, a Sprint or
/// Release by name, a Work Item by `#<id>`, a kind or state by its literal, a special value by
/// its literal (FR-VIEW-047).
#[must_use]
pub fn label(value: &FilterValue) -> String {
    match value {
        FilterValue::Special(special) => special.as_str().to_owned(),
        FilterValue::User(user) => user_label(user),
        FilterValue::Tag(tag) => tag.written(),
        FilterValue::Sprint(sprint) => sprint.name.as_str().to_owned(),
        FilterValue::Release(release) => release.name.as_str().to_owned(),
        FilterValue::Kind(kind) => kind.as_str().to_owned(),
        FilterValue::WorkItem(id) => format!("#{}", id.get()),
        FilterValue::State(state) => state.as_str().to_owned(),
    }
}
