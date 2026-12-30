//! The address form of the Work Item filter (FR-VIEW-048; web-api.md W21, Work Item filter):
//! the split of decoded query pairs into the filter the business layer parses and the page
//! parameters (LA10), the decoding of a stored query string (the `<Q>` of the remembered-board
//! cookie, security.md), and the one canonical serialiser of an [`AppliedFilter`], shared by
//! the WEBSITE addresses, the page links, the column load URLs, the switcher links and the
//! remembered-board cookie. Request query strings are decoded by
//! `axum_extra::extract::Query` [S154].

use std::fmt::{self, Write as _};

use planner_business_contracts::dto::{
    AppliedFilter, FilterField, FilterInput, FilterOp, FilterValue, WorkItemState,
};
use planner_domain::entities::Tag;
use planner_domain::time::UtcDate;

use crate::templates::filters::DateText;

/// The page parameters of the Work Item list on `/api/v1`: every other key of a filtered read is
/// a filter element (web-api.md Work Item filter, Keys).
pub const API_LIST_KEYS: &[&str] = &["limit", "offset", "order"];

/// The page parameters of a column's cards on `/api/v1`, which have one order.
pub const API_CARD_KEYS: &[&str] = &["limit", "offset"];

/// The page parameters of the lists of the WEBSITE that have a filter.
pub const WEB_LIST_KEYS: &[&str] = &["page", "limit", "order"];

/// The page parameters of a column's cards on the WEBSITE.
pub const WEB_CARD_KEYS: &[&str] = &["offset"];

/// The value of an ASCII hexadecimal digit.
const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `text` decoded as an `application/x-www-form-urlencoded` name or value [S167]: `+` is a
/// space, `%HH` the byte `HH` (hex digits in either case), any other `%` kept as is, then the
/// bytes decoded as UTF-8 with replacement.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let high = bytes.get(i + 1).copied().and_then(hex);
                let low = bytes.get(i + 2).copied().and_then(hex);
                if let (Some(high), Some(low)) = (high, low) {
                    out.push(high * 16 + low);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The `(name, value)` pairs of the query string `query`, decoded, in order [S167]: split on
/// `&`, each sequence split at its first `=` (none: an empty value); empty sequences skipped.
/// For a query string the presentation layer stored itself, such as the canonical filter of
/// the remembered-board cookie.
#[must_use]
pub fn query_pairs(query: Option<&str>) -> Vec<(String, String)> {
    query
        .unwrap_or_default()
        .split('&')
        .filter(|sequence| !sequence.is_empty())
        .map(|sequence| {
            let (name, value) = sequence.split_once('=').unwrap_or((sequence, ""));
            (decode(name), decode(value))
        })
        .collect()
}

/// The page parameters of a filtered read, as given, each at most once; `None` when absent or
/// not a page parameter of the route.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageParams {
    /// `limit`.
    pub limit: Option<String>,
    /// `offset`.
    pub offset: Option<String>,
    /// `order`.
    pub order: Option<String>,
    /// `page`.
    pub page: Option<String>,
}

/// Splits `pairs` into the filter and the page parameters `keys` of the route (web-api.md Work
/// Item filter, Keys): every other pair is a filter element, which the business layer refuses
/// when it names no field.
///
/// # Errors
///
/// The name of a page parameter given more than once.
pub fn split(
    pairs: Vec<(String, String)>,
    keys: &[&'static str],
) -> Result<(FilterInput, PageParams), &'static str> {
    let mut page = PageParams::default();
    let mut filter = Vec::with_capacity(pairs.len());
    for (name, value) in pairs {
        let slot = match keys.iter().find(|key| **key == name) {
            Some(&"limit") => (&mut page.limit, "limit"),
            Some(&"offset") => (&mut page.offset, "offset"),
            Some(&"order") => (&mut page.order, "order"),
            Some(&"page") => (&mut page.page, "page"),
            _ => {
                filter.push((name, value));
                continue;
            }
        };
        if slot.0.replace(value).is_some() {
            return Err(slot.1);
        }
    }
    Ok((FilterInput { pairs: filter }, page))
}

/// Whether `byte` is written as is in a canonical value: `A–Z a–z 0–9 - . _ ~ :` (web-api.md
/// Work Item filter, Canonical form).
const fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b':')
}

/// Upper-case hexadecimal digits.
const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// A [`fmt::Write`] that percent-encodes what is written to it for a canonical value: every
/// UTF-8 byte outside [`unreserved`] as `%HH`, upper-case hex, so a [`fmt::Display`] value is
/// encoded while it is written, without an intermediate `String` (testing.md T9).
struct Encoding<'a, W: fmt::Write>(&'a mut W);

impl<W: fmt::Write> fmt::Write for Encoding<'_, W> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if unreserved(byte) {
                self.0.write_char(char::from(byte))?;
            } else {
                self.0.write_char('%')?;
                self.0.write_char(char::from(HEX[usize::from(byte >> 4)]))?;
                self.0
                    .write_char(char::from(HEX[usize::from(byte & 0x0F)]))?;
            }
        }
        Ok(())
    }
}

/// `text` percent-encoded for a canonical value, as a [`fmt::Display`].
#[derive(Debug, Clone, Copy)]
pub struct Encoded<'a>(pub &'a str);

impl fmt::Display for Encoded<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Encoding(f).write_str(self.0)
    }
}

/// `text` percent-encoded for a canonical value: every UTF-8 byte outside
/// [`unreserved`] as `%HH`, upper-case hex; a space is `%20`.
#[must_use]
pub fn encode_value(text: &str) -> String {
    Encoded(text).to_string()
}

/// The text of a filter value in an address, as a [`fmt::Display`]: a special value in its
/// literal case, a user by its `id` (never an `email`), a tag by its written form, a Sprint,
/// Release or Work Item by `id`, a kind or a state by its literal (web-api.md Work Item
/// filter, Canonical form).
#[derive(Debug, Clone, Copy)]
pub struct ValueText<'a>(pub &'a FilterValue);

impl fmt::Display for ValueText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            FilterValue::Special(special) => f.write_str(special.as_str()),
            FilterValue::User(user) => write!(f, "{}", user.id.get()),
            FilterValue::Tag(tag) => tag.written_form().fmt(f),
            FilterValue::Sprint(sprint) => write!(f, "{}", sprint.id.get()),
            FilterValue::Release(release) => write!(f, "{}", release.id.get()),
            FilterValue::Kind(kind) => f.write_str(kind.as_str()),
            FilterValue::WorkItem(id) => write!(f, "{}", id.get()),
            FilterValue::State(state) => f.write_str(state.as_str()),
        }
    }
}

/// The text of `value` in an address (see [`ValueText`]), for a template.
#[must_use]
pub const fn text(value: &FilterValue) -> ValueText<'_> {
    ValueText(value)
}

/// The text of a filter value in an address (see [`ValueText`]).
#[must_use]
pub fn value_text(value: &FilterValue) -> String {
    ValueText(value).to_string()
}

/// A field of the filter of a list: one of the Work Item filter, or the one field of another list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListField {
    /// A field of the Work Item filter. The Sprints and the Releases have its `state`.
    WorkItem(FilterField),
    /// `type`, of the tags (BR-TAG-004).
    Type,
    /// `role`, of the members (BR-ACC-004).
    Role,
    /// `action`, of the audit logs (BR-AUD-003).
    Action,
    /// `from`, the first day of an audit log (BR-AUD-003).
    From,
    /// `to`, the last day of an audit log (BR-AUD-003).
    To,
}

impl ListField {
    /// The state of a Sprint, of a Release or of a user (BR-SPR-004, BR-REL-003, BR-IDN-002).
    pub const STATE: Self = Self::WorkItem(FilterField::State);

    /// The name of the field in an address.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WorkItem(field) => field.as_str(),
            Self::Type => "type",
            Self::Role => "role",
            Self::Action => "action",
            Self::From => "from",
            Self::To => "to",
        }
    }
}

/// The key of a token: `<field>`, `not[<field>]` or `or[<field>]`; with `encoded`, the
/// brackets as `%5B` and `%5D`, as an address carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// The field.
    pub field: ListField,
    /// The operator.
    pub op: FilterOp,
    /// The brackets percent-encoded.
    pub encoded: bool,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, close) = if self.encoded {
            ("%5B", "%5D")
        } else {
            ("[", "]")
        };
        match self.op {
            FilterOp::Is => f.write_str(self.field.as_str()),
            FilterOp::IsNot => write!(f, "not{open}{}{close}", self.field.as_str()),
            FilterOp::IsOneOf => write!(f, "or{open}{}{close}", self.field.as_str()),
        }
    }
}

/// The unencoded key of `field` under `op` (the name of a hidden input), for a template.
#[must_use]
pub const fn key(field: &ListField, op: &FilterOp) -> Key {
    Key {
        field: *field,
        op: *op,
        encoded: false,
    }
}

/// A change of an applied filter on its way to the address (the remove link of a pill, the
/// link of a tag pill on a card).
#[derive(Debug, Clone, Copy)]
enum Edit<'a> {
    /// None.
    Keep,
    /// The value `.1` of the token `.0` left out; a token left without values is dropped.
    Without(usize, usize),
    /// The free text left out.
    WithoutSearch,
    /// The token `tag` `=` this tag added, unless the filter already holds it (FR-KBN-041).
    WithTag(&'a Tag),
    /// The token `state` replaced by `state` `=` this state, or left out for `None`
    /// (FR-VIEW-052).
    WithState(Option<WorkItemState>),
}

/// One pair of a canonical query, before encoding.
#[derive(Debug, Clone, Copy)]
enum PairValue<'a> {
    /// A value of an applied token.
    Value(&'a FilterValue),
    /// The tag of [`Edit::WithTag`].
    Tag(&'a Tag),
    /// The state of [`Edit::WithState`].
    State(WorkItemState),
    /// The free text.
    Search(&'a str),
}

impl fmt::Display for PairValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(value) => ValueText(value).fmt(f),
            Self::Tag(tag) => tag.written_form().fmt(f),
            Self::State(state) => f.write_str(state.as_str()),
            Self::Search(text) => f.write_str(text),
        }
    }
}

/// The key of the free text.
const SEARCH_KEY: &str = "search";

/// The canonical query string of an applied filter, possibly edited, without `?`, as a
/// [`fmt::Display`] (FR-VIEW-048; web-api.md Work Item filter, Canonical form): the tokens in
/// the order the business layer returns them (fields in the order `assignee`, `tag`, `sprint`,
/// `release`, `kind`, `parent`, `state`; within a field `=`, `!=`, `||`), one pair per value
/// in canonical value order, then `search`. Empty for no filter, so the address of an
/// unfiltered board carries no filter key (FR-KBN-062). Written straight into the output, so a
/// render allocates nothing for it (testing.md T9).
#[derive(Debug, Clone, Copy)]
pub struct Canonical<'a> {
    filter: &'a AppliedFilter,
    edit: Edit<'a>,
}

impl<'a> Canonical<'a> {
    /// Calls `emit` with each pair `(key, value)` in canonical order, stopping at its first
    /// error.
    fn visit<E>(
        &self,
        mut emit: impl FnMut(Option<Key>, PairValue<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        let key = |field, op| {
            Some(Key {
                field: ListField::WorkItem(field),
                op,
                encoded: true,
            })
        };
        // The business layer gives the place of an added tag.
        let (added, place) = match self.edit {
            Edit::WithTag(tag) => (Some(tag), self.filter.place_of_tag(tag)),
            _ => (None, None),
        };
        let add_at = |at: (usize, usize), emit: &mut dyn FnMut(_, _) -> Result<(), E>| match added {
            Some(tag) if place == Some(at) => {
                emit(key(FilterField::Tag, FilterOp::Is), PairValue::Tag(tag))
            }
            _ => Ok(()),
        };
        for (t, token) in self.filter.tokens.iter().enumerate() {
            if matches!(self.edit, Edit::WithState(_)) && token.field == FilterField::State {
                continue;
            }
            for (v, value) in token.values.iter().enumerate() {
                if matches!(self.edit, Edit::Without(et, ev) if et == t && ev == v) {
                    continue;
                }
                add_at((t, v), &mut emit)?;
                emit(key(token.field, token.op), PairValue::Value(value))?;
            }
            add_at((t, token.values.len()), &mut emit)?;
        }
        add_at((self.filter.tokens.len(), 0), &mut emit)?;
        // `state` is the last field of the canonical order.
        if let Edit::WithState(Some(state)) = self.edit {
            emit(
                key(FilterField::State, FilterOp::Is),
                PairValue::State(state),
            )?;
        }
        if !matches!(self.edit, Edit::WithoutSearch)
            && let Some(search) = &self.filter.search
        {
            emit(None, PairValue::Search(search))?;
        }
        Ok(())
    }

    /// True when the query has no pair.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.visit(|_, _| Err(())).is_ok()
    }
}

impl fmt::Display for Canonical<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        self.visit(|key, value| {
            if !first {
                f.write_char('&')?;
            }
            first = false;
            match key {
                Some(key) => key.fmt(f)?,
                None => f.write_str(SEARCH_KEY)?,
            }
            f.write_char('=')?;
            write!(Encoding(&mut *f), "{value}")
        })
    }
}

/// The canonical query of `filter` (see [`Canonical`]).
#[must_use]
pub const fn canonical(filter: &AppliedFilter) -> Canonical<'_> {
    Canonical {
        filter,
        edit: Edit::Keep,
    }
}

/// The canonical query of `filter` without the value `value` of its token `token`; a token left
/// without values is dropped (the remove link of a filter token, FR-VIEW-047).
#[must_use]
pub const fn canonical_without(
    filter: &AppliedFilter,
    token: usize,
    value: usize,
) -> Canonical<'_> {
    Canonical {
        filter,
        edit: Edit::Without(token, value),
    }
}

/// The canonical query of `filter` with the token `tag` `=` `tag` added, every other token and
/// the free text kept; unchanged when the filter already holds it (FR-KBN-041).
#[must_use]
pub const fn canonical_with_tag<'a>(filter: &'a AppliedFilter, tag: &'a Tag) -> Canonical<'a> {
    Canonical {
        filter,
        edit: Edit::WithTag(tag),
    }
}

/// The canonical query of `filter` with its `state` token replaced by `state` `=` `state`, or
/// left out for `None`, every other token and the free text kept (the state selector of the Work
/// Item list, FR-VIEW-052).
#[must_use]
pub const fn canonical_with_state(
    filter: &AppliedFilter,
    state: Option<WorkItemState>,
) -> Canonical<'_> {
    Canonical {
        filter,
        edit: Edit::WithState(state),
    }
}

/// The canonical query string of `filter`, without `?` (see [`Canonical`]).
#[must_use]
pub fn canonical_query(filter: &AppliedFilter) -> String {
    canonical(filter).to_string()
}

/// A WEBSITE address in canonical form (FR-VIEW-048), as a [`fmt::Display`]: `path` followed
/// by `?query`, or `path` alone when `query` is empty.
#[derive(Debug, Clone, Copy)]
pub struct Address<'a, P> {
    /// The path.
    pub path: P,
    /// The canonical query.
    pub query: Canonical<'a>,
}

impl<P: fmt::Display> fmt::Display for Address<'_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.path.fmt(f)?;
        if !self.query.is_empty() {
            write!(f, "?{}", self.query)?;
        }
        Ok(())
    }
}

/// `path` followed by `?query`, or `path` alone when `query` is empty: a WEBSITE address in
/// canonical form (FR-VIEW-048).
#[must_use]
pub fn address(path: &str, query: &str) -> String {
    if query.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{query}")
    }
}

/// The canonical query string of `filter` with the token `tag` `=` `tag` added (see
/// [`canonical_with_tag`]).
#[must_use]
pub fn with_tag(filter: &AppliedFilter, tag: &Tag) -> String {
    canonical_with_tag(filter, tag).to_string()
}

/// The canonical query string of `filter` without the value `value` of its token `token` (see
/// [`canonical_without`]).
#[must_use]
pub fn without_value(filter: &AppliedFilter, token: usize, value: usize) -> String {
    canonical_without(filter, token, value).to_string()
}

/// The canonical query string of `filter` without its free text.
#[must_use]
pub fn without_search(filter: &AppliedFilter) -> String {
    Canonical {
        filter,
        edit: Edit::WithoutSearch,
    }
    .to_string()
}

/// A query string as a template writes it: a canonical query or a stored one.
pub trait QueryText: fmt::Display + Copy {
    /// True when there is no pair.
    fn is_empty(&self) -> bool;
}

impl QueryText for Canonical<'_> {
    fn is_empty(&self) -> bool {
        Canonical::is_empty(self)
    }
}

impl QueryText for &str {
    fn is_empty(&self) -> bool {
        str::is_empty(self)
    }
}

/// The pair that every address of the list of boards carries: an address without a query opens the
/// remembered board (FR-KBN-061).
pub const ALL_BOARDS: (&str, &str) = ("all", "1");

/// The canonical query of a list other than that of the Work Items, without `?` (FR-SPR-044,
/// FR-REL-032, FR-TAG-023, FR-ACC-029, FR-PRJ-026, FR-IDN-036, FR-AUD-024, FR-PRJ-033, FR-KBN-086;
/// web-api.md, the filter of each list): the pair of every address of the list, the field, `from`,
/// `to`, then `search`, each when the list or its filter has it, written as [`Canonical`] writes them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListQuery<'a> {
    /// The pair that every address of the list carries, whatever the filter ([`ALL_BOARDS`]).
    pub always: Option<(&'static str, &'static str)>,
    /// The field applied and the literal of the domain that it is given.
    pub value: Option<(ListField, &'static str)>,
    /// The first day applied.
    pub from: Option<UtcDate>,
    /// The last day applied.
    pub to: Option<UtcDate>,
    /// The free text applied.
    pub search: Option<&'a str>,
}

impl<'a> ListQuery<'a> {
    /// The query of a list whose filter is the field `field`, given `value`, and the free text
    /// `search`.
    #[must_use]
    pub const fn of(
        field: ListField,
        value: Option<&'static str>,
        search: Option<&'a str>,
    ) -> Self {
        Self {
            value: match value {
                Some(value) => Some((field, value)),
                None => None,
            },
            ..Self::text(search)
        }
    }

    /// The query of a list whose filter is the free text `search` alone.
    #[must_use]
    pub const fn text(search: Option<&'a str>) -> Self {
        Self {
            always: None,
            value: None,
            from: None,
            to: None,
            search,
        }
    }

    /// The query without filter.
    #[must_use]
    pub const fn cleared(self) -> Self {
        Self {
            always: self.always,
            ..Self::text(None)
        }
    }
}

impl fmt::Display for ListQuery<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        let mut pair = |f: &mut fmt::Formatter<'_>, name: &str, value: &dyn fmt::Display| {
            if !first {
                f.write_char('&')?;
            }
            first = false;
            write!(f, "{name}={value}")
        };
        if let Some((name, value)) = self.always {
            pair(f, name, &value)?;
        }
        if let Some((field, value)) = self.value {
            pair(f, field.as_str(), &Encoded(value))?;
        }
        if let Some(from) = self.from {
            pair(f, ListField::From.as_str(), &DateText::of(from))?;
        }
        if let Some(to) = self.to {
            pair(f, ListField::To.as_str(), &DateText::of(to))?;
        }
        if let Some(search) = self.search {
            pair(f, SEARCH_KEY, &Encoded(search))?;
        }
        Ok(())
    }
}

impl QueryText for ListQuery<'_> {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    //! The canonical serialiser (testing.md, Unit tests; web-api.md Work Item filter,
    //! Canonical form; FR-VIEW-048, FR-KBN-041).

    use planner_business_contracts::dto::{AppliedToken, SpecialValue, SprintOption, UserRef};
    use planner_domain::enums::WorkItemKind;
    use planner_domain::ids::{SprintId, TagId, UserId};
    use planner_domain::values::{Name200, TagName, TagValue};

    use super::*;

    fn tag(id: u16, name: &str, value: Option<&str>) -> Tag {
        Tag {
            id: TagId::new(id),
            name: TagName::new(name).unwrap(),
            value: value.map(|v| TagValue::new(v).unwrap()),
            color: None,
            desc: None,
        }
    }

    fn token(field: FilterField, op: FilterOp, values: Vec<FilterValue>) -> AppliedToken {
        AppliedToken { field, op, values }
    }

    fn user(id: u32) -> FilterValue {
        FilterValue::User(UserRef {
            id: UserId::new(id).unwrap(),
            display: Some(format!("U{id}")),
        })
    }

    /// A filter in canonical order, as the business layer returns it.
    fn sample() -> AppliedFilter {
        AppliedFilter {
            tokens: vec![
                token(
                    FilterField::Assignee,
                    FilterOp::IsNot,
                    vec![FilterValue::Special(SpecialValue::Me), user(7)],
                ),
                token(
                    FilterField::Tag,
                    FilterOp::Is,
                    vec![
                        FilterValue::Tag(tag(2, "area", Some("ui"))),
                        FilterValue::Tag(tag(1, "doing", None)),
                    ],
                ),
                token(
                    FilterField::Sprint,
                    FilterOp::Is,
                    vec![FilterValue::Sprint(SprintOption {
                        id: SprintId::new(3),
                        name: Name200::new("S 3").unwrap(),
                    })],
                ),
                token(
                    FilterField::Kind,
                    FilterOp::IsOneOf,
                    vec![
                        FilterValue::Kind(WorkItemKind::Task),
                        FilterValue::Kind(WorkItemKind::Defect),
                    ],
                ),
            ],
            search: Some("Versão 2 + a&b".to_owned()),
        }
    }

    const SAMPLE: &str = "not%5Bassignee%5D=Me&not%5Bassignee%5D=7&tag=area::ui&tag=doing\
        &sprint=3&or%5Bkind%5D=task&or%5Bkind%5D=defect&search=Vers%C3%A3o%202%20%2B%20a%26b";

    #[test]
    fn the_canonical_query_follows_the_encoding_rules() {
        assert_eq!(canonical_query(&sample()), SAMPLE);
        assert!(!canonical(&sample()).is_empty());
        assert_eq!(canonical_query(&AppliedFilter::default()), "");
        assert!(canonical(&AppliedFilter::default()).is_empty());
        // Every byte outside `A–Z a–z 0–9 - . _ ~ :` is `%HH`, upper case; a space is `%20`.
        assert_eq!(encode_value("a-z.0_9~:"), "a-z.0_9~:");
        assert_eq!(encode_value("a b+c/é[]"), "a%20b%2Bc%2F%C3%A9%5B%5D");
        assert_eq!(address("/p", ""), "/p");
        assert_eq!(address("/p", "a=1"), "/p?a=1");
    }

    /// parse ∘ serialise is the identity on canonical queries: the pairs decoded from a
    /// canonical query, written again key by key, give the same bytes.
    #[test]
    fn decoding_a_canonical_query_and_writing_it_again_is_the_identity() {
        let pairs = query_pairs(Some(SAMPLE));
        assert_eq!(pairs[0], ("not[assignee]".to_owned(), "Me".to_owned()));
        assert_eq!(pairs.last().unwrap().1, "Versão 2 + a&b");
        let again: Vec<String> = pairs
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    k.replace('[', "%5B").replace(']', "%5D"),
                    encode_value(v)
                )
            })
            .collect();
        assert_eq!(again.join("&"), SAMPLE);
    }

    #[test]
    fn stored_queries_decode_plus_and_either_hex_case() {
        assert_eq!(
            query_pairs(Some("not%5btag%5D=a+b&search=%41%zz&x")),
            [
                ("not[tag]".to_owned(), "a b".to_owned()),
                ("search".to_owned(), "A%zz".to_owned()),
                ("x".to_owned(), String::new()),
            ]
        );
        assert_eq!(query_pairs(None), Vec::<(String, String)>::new());
    }

    #[test]
    fn page_parameters_are_split_from_the_filter() {
        let pairs = query_pairs(Some("tag=a&offset=3&limit=5&order=desc&sprint=1&page=2"));
        let (filter, page) = split(pairs.clone(), API_LIST_KEYS).unwrap();
        let key = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(
            filter.pairs,
            [key("tag", "a"), key("sprint", "1"), key("page", "2")]
        );
        assert_eq!(
            page,
            PageParams {
                limit: Some("5".to_owned()),
                offset: Some("3".to_owned()),
                order: Some("desc".to_owned()),
                page: None,
            }
        );
        // Only the route's own page parameters leave the filter.
        let (filter, page) = split(pairs, WEB_LIST_KEYS).unwrap();
        assert_eq!(
            filter.pairs,
            [key("tag", "a"), key("offset", "3"), key("sprint", "1")]
        );
        assert_eq!(page.page.as_deref(), Some("2"));
        assert_eq!(page.limit.as_deref(), Some("5"));
        // Present but empty is kept, and still counts as given.
        let twice = |query| split(query_pairs(Some(query)), API_CARD_KEYS);
        assert_eq!(twice("offset=").unwrap().1.offset.as_deref(), Some(""));
        assert_eq!(twice("offset=&offset=2"), Err("offset"));
        assert_eq!(twice("limit=1&limit=1"), Err("limit"));
    }

    /// FR-KBN-041: a tag pill adds `tag=<written form>` in byte order after the special values
    /// of the `tag` `=` token, or a new token in field order; a tag already held changes
    /// nothing; every other token and the free text are kept.
    #[test]
    fn fr_kbn_041_a_tag_link_adds_the_tag_token() {
        let filter = sample();
        assert_eq!(
            with_tag(&filter, &tag(9, "b", Some("x"))),
            SAMPLE.replace("tag=area::ui&tag=doing", "tag=area::ui&tag=b::x&tag=doing")
        );
        assert_eq!(
            with_tag(&filter, &tag(8, "zz", None)),
            SAMPLE.replace("tag=doing", "tag=doing&tag=zz")
        );
        assert_eq!(with_tag(&filter, &tag(1, "doing", None)), SAMPLE);
        let mut special = filter.clone();
        special.tokens[1].values = vec![FilterValue::Special(SpecialValue::Any)];
        assert!(
            with_tag(&special, &tag(9, "a", None)).contains("tag=Any&tag=a&sprint=3"),
            "{}",
            with_tag(&special, &tag(9, "a", None))
        );
        let mut no_tag = filter.clone();
        no_tag.tokens.remove(1);
        assert!(
            with_tag(&no_tag, &tag(9, "a", None))
                .starts_with("not%5Bassignee%5D=Me&not%5Bassignee%5D=7&tag=a&sprint=3"),
        );
        assert_eq!(
            with_tag(&AppliedFilter::default(), &tag(9, "a", None)),
            "tag=a"
        );
    }

    /// FR-VIEW-052: the state selector replaces the `state` token, the last field before the free
    /// text, or leaves it out; every other token and the free text are kept.
    #[test]
    fn fr_view_052_a_state_link_replaces_the_state_token() {
        let with = |filter: &AppliedFilter, state| canonical_with_state(filter, state).to_string();
        let open = Some(WorkItemState::Open);
        let closed = Some(WorkItemState::Closed);
        let filter = sample();
        assert_eq!(
            with(&filter, open),
            SAMPLE.replace("&search=", "&state=open&search=")
        );
        assert_eq!(with(&filter, None), SAMPLE);
        let mut stated = filter;
        stated.tokens.push(token(
            FilterField::State,
            FilterOp::Is,
            vec![FilterValue::State(WorkItemState::Open)],
        ));
        assert_eq!(
            with(&stated, closed),
            SAMPLE.replace("&search=", "&state=closed&search=")
        );
        assert_eq!(with(&stated, None), SAMPLE);
        let none = AppliedFilter::default();
        assert_eq!(with(&none, closed), "state=closed");
        assert_eq!(with(&none, None), "");
        assert!(canonical_with_state(&none, None).is_empty());
        assert!(!canonical_with_state(&none, open).is_empty());
    }

    /// FR-VIEW-047: a pill's remove link drops its value, and the token with its last value.
    #[test]
    fn fr_view_047_remove_links_drop_one_value() {
        let filter = sample();
        assert_eq!(
            without_value(&filter, 0, 1),
            SAMPLE.replace("&not%5Bassignee%5D=7", "")
        );
        assert_eq!(
            without_value(&filter, 2, 0),
            SAMPLE.replace("&sprint=3", "")
        );
        assert_eq!(without_value(&filter, 9, 9), SAMPLE);
        assert_eq!(
            without_search(&filter),
            SAMPLE.split("&search=").next().unwrap()
        );
        let only = AppliedFilter {
            tokens: Vec::new(),
            search: Some("x".to_owned()),
        };
        assert_eq!(without_search(&only), "");
        assert!(
            Canonical {
                filter: &only,
                edit: Edit::WithoutSearch
            }
            .is_empty()
        );
    }

    /// FR-SPR-044, FR-REL-032, FR-TAG-023, FR-ACC-029, FR-PRJ-026, FR-IDN-036, FR-AUD-024,
    /// FR-KBN-086: the pair of every address, the field under its own name, the days, then `search`,
    /// the text percent-encoded, nothing for no filter.
    #[test]
    fn the_query_of_a_list() {
        let day = |text| UtcDate::parse(text).expect("a date");
        let of = ListQuery::of;
        let query = |value, search| of(ListField::STATE, value, search);
        for (query, text) in [
            (query(None, None), ""),
            (query(Some("active"), None), "state=active"),
            (query(None, Some("#3")), "search=%233"),
            (
                query(Some("closed"), Some("Versão 1&2")),
                "state=closed&search=Vers%C3%A3o%201%262",
            ),
            (
                of(ListField::Type, Some("scoped"), Some("p::1")),
                "type=scoped&search=p::1",
            ),
            (of(ListField::Role, Some("viewer"), None), "role=viewer"),
            (ListQuery::text(Some("web")), "search=web"),
            (
                ListQuery {
                    from: Some(day("2026-12-01")),
                    to: Some(day("2026-12-31")),
                    ..of(ListField::Action, Some("modify"), Some("ana"))
                },
                "action=modify&from=2026-12-01&to=2026-12-31&search=ana",
            ),
            (
                ListQuery {
                    to: Some(day("1000-01-01")),
                    ..ListQuery::default()
                },
                "to=1000-01-01",
            ),
            (
                ListQuery {
                    always: Some(ALL_BOARDS),
                    ..ListQuery::text(Some("a b"))
                },
                "all=1&search=a%20b",
            ),
        ] {
            assert_eq!(query.to_string(), text);
            assert_eq!(QueryText::is_empty(&query), text.is_empty(), "{text}");
        }
        let boards = ListQuery {
            always: Some(ALL_BOARDS),
            ..ListQuery::text(Some("a"))
        };
        assert_eq!(boards.cleared().to_string(), "all=1");
    }
}
