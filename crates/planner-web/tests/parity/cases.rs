//! The cases of an operation: every input worth trying on each of its fields, by the kind of the
//! field, written once as the WEBSITE sends it and once as the WEB API does.
//!
//! A case varies one field and gives every other one a valid value. What the two formats cannot
//! both say (a JSON text where the form has a number) has no case.

use std::fmt;

use planner_business_contracts::dto::{FilterField, FilterOp, SpecialValue};

use crate::operations::{Field, Input, Kind, Operation};

// The names of the variants, which `differences.rs` uses.
pub const VALID: &str = "valid";
pub const ABSENT: &str = "absent";
pub const EMPTY: &str = "empty";
pub const SPACES: &str = "only spaces";
pub const PADDED: &str = "spaces around it";
/// Empty in the form, `null` in JSON: what each format has to clear a value.
pub const CLEARED: &str = "cleared";
/// Empty in the form, `""` in JSON, for a member that also takes a number.
pub const EMPTY_TEXT: &str = "an empty text";
/// Two values for a field that takes one.
pub const REPEATED: &str = "given twice";
/// The same in the parameters of a list, which both applications refuse.
pub const REPEATED_PARAMETER: &str = "a parameter given twice";
pub const TWICE: &str = "the same value twice";
pub const EMPTY_AMONG_OTHERS: &str = "an empty value among others";
pub const ZERO: &str = "zero";
pub const NOT_A_NUMBER: &str = "not a number";
/// A number that JSON writes as a text, as a form does.
pub const NUMBER_AS_TEXT: &str = "a number as a text";
pub const PADDED_TEXT: &str = "spaces around it, as a text";
pub const FRACTION: &str = "a fraction";
pub const WHOLE_FRACTION: &str = "a whole number written with a fraction";
pub const EXPONENT: &str = "a whole number written with an exponent";
pub const NEGATIVE: &str = "negative";
pub const TOO_BIG: &str = "out of range";
pub const ABOVE_16_BITS: &str = "above 16 bits";
pub const BEYOND_64_BITS: &str = "beyond 64 bits";
pub const SIGNED: &str = "with a plus sign";
pub const EMAIL: &str = "a text the WEB API reads as an e-mail address";
pub const UNKNOWN: &str = "an unknown name";
pub const NOTHING_SENT: &str = "nothing sent";
pub const BEYOND_THE_LAST: &str = "beyond the last page";
pub const LEFT_OUT: &str = "left out";
pub const CHOSEN: &str = "chosen by the client";
/// The second page of a list, at the default page size.
pub const SECOND_PAGE: &str = "the second";
/// The second page of a list, of ten elements each.
pub const SECOND_OF_TEN: &str = "the second, of ten each";

/// The field of the case that sends every field, all valid.
pub const EVERY_FIELD: &str = "(every field)";
/// The field of the cases that send a name no field has.
pub const OTHER: &str = "(another name)";
/// The same in a filter, where every name is a key for the business layer to judge.
pub const OTHER_KEY: &str = "(another key)";

/// A request as one application receives it.
#[derive(Debug, Clone)]
pub struct Sent {
    /// The HTTP method.
    pub method: &'static str,
    /// The path and the query string.
    pub address: String,
    /// The form or the JSON body.
    pub body: Option<String>,
}

impl fmt::Display for Sent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.address)?;
        match &self.body {
            Some(body) => write!(f, "  {body}"),
            None => Ok(()),
        }
    }
}

/// How the business layer refuses the operation of a case ([`crate::outcome`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `VALIDATION_FAILED` with two fields.
    Fields,
    /// A refusal with a requirement and no field.
    Permission,
    /// `IDN_NO_PHOTO`.
    NoPhoto,
}

/// One input of one operation, for both applications.
#[derive(Debug, Clone)]
pub struct Case {
    /// The operation.
    pub operation: &'static str,
    /// The field that varies.
    pub field: String,
    /// What is tried on it.
    pub variant: String,
    /// The WEBSITE request.
    pub website: Sent,
    /// The WEB API request.
    pub web_api: Sent,
    /// How business refuses it.
    pub refusal: Refusal,
    /// Sent again with the operation accepted, to compare the answers.
    pub answered: bool,
}

/// A case written by hand in the table of operations.
#[derive(Clone)]
pub struct Extra {
    field: &'static str,
    variant: &'static str,
    form: &'static str,
    json: &'static str,
    refusal: Refusal,
}

impl Extra {
    /// The form `form` against the JSON body `json`, in an operation that takes a body.
    pub const fn body(
        field: &'static str,
        variant: &'static str,
        form: &'static str,
        json: &'static str,
    ) -> Self {
        Self {
            field,
            variant,
            form,
            json,
            refusal: Refusal::Fields,
        }
    }

    /// The query string `query`, the same for both applications.
    pub const fn query(field: &'static str, variant: &'static str, query: &'static str) -> Self {
        Self::body(field, variant, query, query)
    }

    /// The photo of a user who has none.
    pub const fn no_photo() -> Self {
        Self {
            field: "photo",
            variant: "the user has none",
            form: "",
            json: "",
            refusal: Refusal::NoPhoto,
        }
    }
}

/// The path of `operation` with `segments` in the place of its parameters after the project.
fn path(operation: &Operation, project: &str, segments: &[String]) -> String {
    let mut segments = segments.iter();
    operation
        .route
        .split('/')
        .map(|part| match part {
            "{p}" => project,
            part if part.starts_with('{') => segments.next().expect("an id for each parameter"),
            part => part,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// `text` as a form or query value.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").expect("writing to a String");
        }
    }
    out
}

/// `text` as a JSON string.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The parts of a query string or form that are not empty, joined.
fn joined(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    parts.join("&")
}

/// The values of one field in both formats: one form value and one JSON member for each entry, so
/// none is absent and two are repeated.
struct Values {
    variant: String,
    form: Vec<String>,
    json: Vec<String>,
}

fn values(variant: &str, form: &[&str], json: &[&str]) -> Values {
    let owned = |list: &[&str]| list.iter().map(|value| (*value).to_owned()).collect();
    Values {
        variant: variant.to_owned(),
        form: owned(form),
        json: owned(json),
    }
}

impl Field {
    /// Its valid value.
    fn valid_values(&self) -> Values {
        let json = match self.kind {
            Kind::Text { .. } => quoted(self.valid),
            Kind::Number(_) | Kind::User | Kind::NumberAsText => self.valid.to_owned(),
            Kind::Tags => format!("[{}]", self.valid),
        };
        values(VALID, &[self.valid], &[&json])
    }

    /// Every value tried on it besides the valid one.
    fn variants(&self) -> Vec<Values> {
        let valid = self.valid;
        let padded = format!(" {valid} ");
        let mut all = vec![values(ABSENT, &[], &[])];
        match &self.kind {
            Kind::Text { clears, also } => {
                let text = |variant: &str, text: &str| values(variant, &[text], &[&quoted(text)]);
                all.push(text(EMPTY, ""));
                all.push(text(SPACES, "   "));
                all.push(text(PADDED, &padded));
                all.push(values(
                    REPEATED,
                    &[valid, "other"],
                    &[&quoted(valid), &quoted("other")],
                ));
                if *clears {
                    all.push(values(CLEARED, &[""], &["null"]));
                }
                all.extend(also.iter().map(|value| text(value, value)));
            }
            Kind::Number(max) => {
                all.extend(number_variants(*max, valid));
                for (variant, text) in [
                    (NOT_A_NUMBER, "abc"),
                    (PADDED_TEXT, padded.as_str()),
                    (NUMBER_AS_TEXT, valid),
                    (EMPTY_TEXT, ""),
                    (NEGATIVE, "-1"),
                ] {
                    all.push(values(variant, &[text], &[&quoted(text)]));
                }
            }
            Kind::User => {
                all.extend(number_variants(u32::MAX, valid));
                all.push(values(EMPTY_TEXT, &[""], &[r#""""#]));
                all.push(values(SPACES, &["   "], &[r#""   ""#]));
                for text in ["ana@example.com", "abc"] {
                    all.push(values(EMAIL, &[text], &[&quoted(text)]));
                }
            }
            Kind::Tags => {
                let list = |variant: &str, items: &[&str], json: &[&str]| {
                    values(variant, items, &[&format!("[{}]", json.join(","))])
                };
                for (variant, items, json) in [
                    ("several", &["3", "1"][..], &["3", "1"][..]),
                    (TWICE, &["3", "3"], &["3", "3"]),
                    (EMPTY, &[""], &[r#""""#]),
                    (SPACES, &["  "], &[r#""  ""#]),
                    (PADDED, &[" 3 "], &[r#"" 3 ""#]),
                    (EMPTY_AMONG_OTHERS, &["3", ""], &["3", r#""""#]),
                    (ZERO, &["0"], &["0"]),
                    ("by written form", &["3", "p::high"], &["3", r#""p::high""#]),
                    (FRACTION, &["1.5"], &["1.5"]),
                    (NEGATIVE, &["-1"], &["-1"]),
                    (TOO_BIG, &["4294967296"], &["4294967296"]),
                ] {
                    all.push(list(variant, items, json));
                }
            }
            Kind::NumberAsText => {
                let text = |variant: &str, text: &str| values(variant, &[text], &[&quoted(text)]);
                all.extend(
                    number_variants(65_535, valid)
                        .into_iter()
                        .filter(|values| values.variant != PADDED),
                );
                all.push(text(PADDED, &padded));
                all.push(text(EMPTY_TEXT, ""));
                all.push(text(NOT_A_NUMBER, "abc"));
                all.push(values(WHOLE_FRACTION, &["5.0"], &["5.0"]));
                all.push(values(EXPONENT, &["1e2"], &["1e2"]));
                let beyond = "99999999999999999999";
                all.push(values(BEYOND_64_BITS, &[beyond], &[beyond]));
            }
        }
        all
    }
}

/// The variants of a number up to `max` that both formats can say.
fn number_variants(max: u32, valid: &str) -> Vec<Values> {
    let too_big = (u64::from(max) + 1).to_string();
    let same = |variant: &str, value: &str| values(variant, &[value], &[value]);
    vec![
        values(CLEARED, &[""], &["null"]),
        values(PADDED, &[&format!(" {valid} ")], &[valid]),
        values(REPEATED, &[valid, "1"], &[valid, "1"]),
        same(ZERO, "0"),
        same(FRACTION, "1.5"),
        same(NEGATIVE, "-1"),
        same(TOO_BIG, &too_big),
    ]
}

/// One request of an operation in both formats, before its path.
struct Pair {
    field: String,
    variant: String,
    website: String,
    web_api: String,
    answered: bool,
}

fn pair(field: &str, variant: &str, website: &str, web_api: &str) -> Pair {
    Pair {
        field: field.to_owned(),
        variant: variant.to_owned(),
        website: website.to_owned(),
        web_api: web_api.to_owned(),
        answered: false,
    }
}

/// The form and the JSON body with `values` for each of `fields`.
fn bodies(fields: &[Field], values: &[Values]) -> (String, String) {
    let (mut form, mut json) = (Vec::new(), Vec::new());
    for (field, values) in fields.iter().zip(values) {
        form.extend(
            values
                .form
                .iter()
                .map(|value| format!("{}={}", field.form, encoded(value))),
        );
        json.extend(
            values
                .json
                .iter()
                .map(|value| format!("\"{}\":{value}", field.json)),
        );
    }
    (form.join("&"), format!("{{{}}}", json.join(",")))
}

/// The bodies of an operation with `fields`.
fn field_pairs(fields: &[Field]) -> Vec<Pair> {
    let valid = || fields.iter().map(Field::valid_values).collect::<Vec<_>>();
    let (form, json) = bodies(fields, &valid());
    let mut pairs = vec![
        Pair {
            answered: true,
            ..pair(EVERY_FIELD, VALID, &form, &json)
        },
        pair("(body)", NOTHING_SENT, "", "{}"),
        pair(
            OTHER,
            UNKNOWN,
            &joined(&[&form, "bogus=1"]),
            &json.replacen('{', r#"{"bogus":1,"#, 1),
        ),
    ];
    for (at, field) in fields.iter().enumerate() {
        for varied in field.variants() {
            let variant = varied.variant.clone();
            let mut all = valid();
            all[at] = varied;
            let (form, json) = bodies(fields, &all);
            pairs.push(pair(field.json, &variant, &form, &json));
        }
    }
    pairs
}

/// The query strings of a read with the parameters `fields`: the same text for both applications.
fn query_pairs(fields: &[Field]) -> Vec<Pair> {
    let same = |field: &str, variant: &str, query: &str| pair(field, variant, query, query);
    let valid = |field: &Field| format!("{}={}", field.form, encoded(field.valid));
    let every: Vec<String> = fields.iter().map(valid).collect();
    let every = every.join("&");
    let mut pairs = vec![
        Pair {
            answered: true,
            ..same(EVERY_FIELD, VALID, &every)
        },
        same("(query)", NOTHING_SENT, ""),
        same(OTHER, UNKNOWN, &joined(&[&every, "bogus=1"])),
    ];
    for field in fields {
        let mut texts = vec![
            (EMPTY, vec![String::new()]),
            (SPACES, vec!["   ".to_owned()]),
            (PADDED, vec![format!(" {} ", field.valid)]),
            (REPEATED, vec![field.valid.to_owned(), "1".to_owned()]),
        ];
        match &field.kind {
            Kind::Number(max) => {
                for (variant, text) in [
                    (ZERO, "0"),
                    (NOT_A_NUMBER, "abc"),
                    (FRACTION, "1.5"),
                    (NEGATIVE, "-1"),
                    (SIGNED, "+1"),
                ] {
                    texts.push((variant, vec![text.to_owned()]));
                }
                texts.push((TOO_BIG, vec![(u64::from(*max) + 1).to_string()]));
            }
            Kind::Text { also, .. } => {
                texts.extend(also.iter().map(|text| (*text, vec![(*text).to_owned()])));
            }
            Kind::User | Kind::Tags | Kind::NumberAsText => {
                unreachable!("no query parameter of this kind")
            }
        }
        for (variant, values) in texts {
            let query: Vec<String> = values
                .iter()
                .map(|value| format!("{}={}", field.form, encoded(value)))
                .collect();
            pairs.push(same(field.form, variant, &query.join("&")));
        }
    }
    pairs
}

/// The page the WEBSITE asks for when its address names none, as the WEB API says it: by saying
/// nothing, so that the defaults are those of the business layer.
const FIRST_PAGE: &str = "";

/// The pages, the page sizes and the orders of a list: `page` on the WEBSITE is an `offset` on the WEB
/// API; `limit` and `order` are the same on both.
fn page_pairs() -> Vec<Pair> {
    let mut pairs = vec![
        Pair {
            answered: true,
            ..pair("page", ABSENT, "", FIRST_PAGE)
        },
        pair("page", SECOND_PAGE, "page=2", "offset=100"),
        pair(
            "page",
            SECOND_OF_TEN,
            "limit=10&page=2",
            "limit=10&offset=10",
        ),
        Pair {
            answered: true,
            ..pair("page", BEYOND_THE_LAST, "page=99", "offset=9800")
        },
        pair("page", EMPTY, "page=", "offset="),
        pair("page", SPACES, "page=%20", "offset=%20"),
        pair("page", ZERO, "page=0", "offset=-100"),
        pair("page", NOT_A_NUMBER, "page=abc", "offset=abc"),
        pair("page", FRACTION, "page=1.5", "offset=1.5"),
        pair(
            "page",
            REPEATED_PARAMETER,
            "page=1&page=2",
            "offset=0&offset=100",
        ),
        pair("limit", LEFT_OUT, "", ""),
        pair(OTHER, UNKNOWN, "bogus=1", &joined(&[FIRST_PAGE, "bogus=1"])),
    ];
    // FR-PLT-039, OQ-250: the WEBSITE offers the limit, any that the WEB API takes, and passes it on as
    // given for the business layer to accept or refuse.
    for (variant, limit) in [
        (CHOSEN, "limit=10"),
        ("the least", "limit=1"),
        ("the most", "limit=1000"),
        (ZERO, "limit=0"),
        (TOO_BIG, "limit=1001"),
        (NEGATIVE, "limit=-1"),
        (NOT_A_NUMBER, "limit=abc"),
        (FRACTION, "limit=1.5"),
        (PADDED, "limit=%2050%20"),
        (EMPTY, "limit="),
        (REPEATED_PARAMETER, "limit=50&limit=100"),
    ] {
        pairs.push(pair("limit", variant, limit, limit));
    }
    for (variant, order) in [
        ("asc", "order=asc"),
        ("desc", "order=desc"),
        (PADDED, "order=%20desc%20"),
        ("in capitals", "order=DESC"),
        ("another value", "order=newest"),
        (EMPTY, "order="),
        (SPACES, "order=%20"),
        (REPEATED_PARAMETER, "order=asc&order=desc"),
    ] {
        pairs.push(pair("order", variant, order, &joined(&[FIRST_PAGE, order])));
    }
    pairs
}

/// The offsets of the cards of a column, which the WEBSITE takes too (FR-PLT-033).
fn card_page_pairs() -> Vec<Pair> {
    let mut pairs = Vec::new();
    for (variant, offset) in [
        (VALID, "offset=50"),
        (EMPTY, "offset="),
        (SPACES, "offset=%20"),
        (ZERO, "offset=0"),
        (NOT_A_NUMBER, "offset=abc"),
        (FRACTION, "offset=1.5"),
        (NEGATIVE, "offset=-1"),
        (TOO_BIG, "offset=99999999999999999999"),
        (REPEATED_PARAMETER, "offset=0&offset=50"),
    ] {
        pairs.push(Pair {
            answered: variant == VALID,
            ..pair("offset", variant, offset, offset)
        });
    }
    pairs.push(pair("limit", LEFT_OUT, "", ""));
    pairs.push(pair("limit", CHOSEN, "limit=10", "limit=10"));
    pairs.push(pair("order", "desc", "order=desc", "order=desc"));
    pairs
}

/// Every key of the filter with every special value, those of other fields included, and with
/// other values; `web_api_page` is what the WEB API adds to state the page of the WEBSITE.
fn filter_pairs(web_api_page: &str) -> Vec<Pair> {
    let filter = |field: &str, variant: &str, query: &str| {
        pair(field, variant, query, &joined(&[web_api_page, query]))
    };
    let mut pairs = vec![Pair {
        answered: true,
        ..filter("(filter)", NOTHING_SENT, "")
    }];
    let texts = [
        SpecialValue::None.as_str(),
        SpecialValue::Any.as_str(),
        SpecialValue::Me.as_str(),
        SpecialValue::Current.as_str(),
        SpecialValue::Unreleased.as_str(),
        SpecialValue::Released.as_str(),
        "none",
        "5",
        "1.5",
        "4294967296",
        "bug",
        "priority::high",
        "open",
        "",
        "   ",
    ];
    for field in FilterField::ALL {
        for op in [FilterOp::Is, FilterOp::IsNot, FilterOp::IsOneOf] {
            let name = op.key(field);
            let key = encoded(&name);
            for text in texts {
                let variant = match text {
                    "" => EMPTY,
                    "   " => SPACES,
                    text => text,
                };
                pairs.push(filter(&name, variant, &format!("{key}={}", encoded(text))));
            }
            pairs.push(filter(&name, TWICE, &format!("{key}=5&{key}=5")));
            pairs.push(filter(&name, "two values", &format!("{key}=5&{key}=6")));
            pairs.push(filter(
                &name,
                "a value and `None`",
                &format!("{key}=5&{key}=None"),
            ));
        }
        // The key as the field is not written.
        let capital = field.as_str().to_uppercase();
        pairs.push(filter(OTHER_KEY, UNKNOWN, &format!("{capital}=5")));
    }
    for (field, variant, query) in [
        (
            "assignee",
            "an e-mail address",
            "assignee=ana%40example.com",
        ),
        (
            "assignee",
            "two e-mail addresses",
            "assignee=ana%40example.com&assignee=rui%40example.com",
        ),
        (
            "assignee",
            "an e-mail address and an unknown key",
            "assignee=ana%40example.com&bogus=1",
        ),
        ("search", VALID, "search=pay%20by"),
        ("search", "an id", "search=%2310"),
        ("search", EMPTY, "search="),
        ("search", SPACES, "search=%20%20"),
        ("search", REPEATED_PARAMETER, "search=a&search=b"),
        ("not[search]", VALID, "not%5Bsearch%5D=a"),
        ("no_assignee", VALID, "no_assignee=true"),
        (OTHER_KEY, UNKNOWN, "bogus=1"),
        (OTHER_KEY, UNKNOWN, "bogus%5Btag%5D=5"),
        (
            "(filter)",
            "several fields",
            "tag=bug&kind=task&sprint=Current&search=a",
        ),
    ] {
        pairs.push(filter(field, variant, query));
    }
    pairs
}

/// The requests of the kinds of the fields of `operation`; none for one written by hand.
fn pairs_of(operation: &Operation) -> Vec<Pair> {
    match &operation.input {
        Input::Nothing => vec![
            Pair {
                answered: true,
                ..pair("(nothing)", VALID, "", "")
            },
            pair("(query)", UNKNOWN, "bogus=1", "bogus=1"),
        ],
        Input::Fields(fields) => field_pairs(fields),
        Input::ByHand => Vec::new(),
        Input::Query(fields) => query_pairs(fields),
        Input::Pages => page_pairs(),
        Input::Filter => filter_pairs(""),
        Input::FilteredPages => {
            let mut pairs = page_pairs();
            // On a filtered list, a name that is no page parameter is a key of the filter.
            pairs.retain(|pair| pair.field != OTHER);
            pairs.extend(filter_pairs(FIRST_PAGE));
            pairs
        }
        Input::FilteredCards => {
            let mut pairs = card_page_pairs();
            pairs.extend(filter_pairs(""));
            pairs
        }
    }
}

/// `pair` sent to `operation` in the project `project`, with `ids` in its path.
fn case(operation: &Operation, pair: &Pair, project: &str, ids: &[String]) -> Case {
    let in_body = matches!(operation.input, Input::Fields(_) | Input::ByHand);
    let path = path(operation, project, ids);
    let sent = |prefix: &str, needs: &str, input: &str| {
        let query = joined(&[needs, if in_body { "" } else { input }]);
        let mark = if query.is_empty() { "" } else { "?" };
        Sent {
            method: operation.method,
            address: format!("{prefix}{path}{mark}{query}"),
            body: in_body.then(|| input.to_owned()),
        }
    };
    Case {
        operation: operation.name,
        field: pair.field.clone(),
        variant: pair.variant.clone(),
        website: sent("", operation.website_needs, &pair.website),
        web_api: sent("/api/v1", "", &pair.web_api),
        refusal: Refusal::Fields,
        answered: pair.answered,
    }
}

/// The JSON body `body` sent to `operation` of the WEB API; the form is empty.
pub fn json_case(operation: &Operation, body: &str) -> Case {
    let ids: Vec<String> = operation.ids.iter().map(ToString::to_string).collect();
    case(
        operation,
        &pair("(body)", "by hand", "", body),
        "demo",
        &ids,
    )
}

/// The cases of the path and of a refusal without fields, `first` being the input sent.
fn path_cases(operation: &Operation, first: &Pair, ids: &[String]) -> Vec<Case> {
    let on_path = |field: &str, variant: &str, project: &str, ids: &[String]| Case {
        field: field.to_owned(),
        variant: variant.to_owned(),
        answered: false,
        ..case(operation, first, project, ids)
    };
    let mut cases = vec![Case {
        refusal: Refusal::Permission,
        ..on_path("(refusal)", "the caller has no permission", "demo", ids)
    }];
    if operation.route.contains("{p}") {
        cases.push(on_path("path {p}", "another name", "No%20such", ids));
    }
    let parameters = operation
        .route
        .split('/')
        .filter(|part| part.starts_with('{') && *part != "{p}");
    for (at, parameter) in parameters.enumerate() {
        // On the WEB API, a user that is not only digits is an e-mail address (FR-CLI-018).
        let text = |variant| {
            if parameter == "{user_id}" {
                EMAIL
            } else {
                variant
            }
        };
        for (variant, segment) in [
            (text(NOT_A_NUMBER), "ana%40example.com"),
            (text(NEGATIVE), "-1"),
            (text(FRACTION), "1.5"),
            (text(SIGNED), "+1"),
            (ZERO, "0"),
            (ABOVE_16_BITS, "65536"),
            (TOO_BIG, "4294967296"),
        ] {
            if operation.fixture_id && [SIGNED, ZERO, ABOVE_16_BITS].contains(&variant) {
                continue;
            }
            let mut ids = ids.to_vec();
            segment.clone_into(&mut ids[at]);
            cases.push(on_path(&format!("path {parameter}"), variant, "demo", &ids));
        }
    }
    cases
}

/// Every case of `operation`.
pub fn cases_of(operation: &Operation) -> Vec<Case> {
    let ids: Vec<String> = operation.ids.iter().map(ToString::to_string).collect();
    let mut pairs = pairs_of(operation);
    let mut cases = Vec::new();
    for extra in &operation.extra {
        let pair = pair(extra.field, extra.variant, extra.form, extra.json);
        cases.push(Case {
            refusal: extra.refusal,
            ..case(operation, &pair, "demo", &ids)
        });
        if matches!(operation.input, Input::ByHand) && pairs.is_empty() {
            // The first request by hand is a valid one: the paths are tried with it.
            cases.pop();
            pairs.push(Pair {
                answered: true,
                ..pair
            });
        }
    }
    cases.extend(pairs.iter().map(|pair| case(operation, pair, "demo", &ids)));
    cases.extend(path_cases(operation, &pairs[0], &ids));
    cases
}
