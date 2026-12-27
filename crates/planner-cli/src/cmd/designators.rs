//! Value parsers of the arguments that designate an entity or carry a formatted value
//! (cli.md, Argument designators; FR-CLI-014…020, NFR-USE-003).
//!
//! An id argument that does not parse names what it expects and the command that lists the
//! valid values, so an agent can recover without reading the help (NFR-USE-003). A tag
//! argument takes a tag id or its written form (C17); `--user` of the membership verbs takes a
//! user id or an `email` (C18).

use std::fmt;

/// `N` of a parser message: the largest value of the id type.
trait IdType: Sized + std::str::FromStr {
    /// The largest value.
    const MAX: u64;
}

impl IdType for u16 {
    const MAX: u64 = u16::MAX as u64;
}

impl IdType for u32 {
    const MAX: u64 = u32::MAX as u64;
}

/// Parses an entity id of type `T`: digits only, at most `T::MAX`; otherwise a message naming
/// `what`, the valid range and `listed_by`, the command that lists the valid ids. An entity id
/// starts at 1 (every id is generated from 1), so the message names 1 as the smallest; `0`
/// still parses and is left to the server, which answers `NOT_FOUND` as for any id that names
/// nothing.
fn parse_id<T: IdType>(value: &str, what: &str, listed_by: &str) -> Result<T, String> {
    parse_number(value, what, 1, listed_by)
}

/// Parses digits of type `T`, at most `T::MAX`; otherwise a message naming `what`, the range
/// from `min` and `listed_by`.
fn parse_number<T: IdType>(
    value: &str,
    what: &str,
    min: u64,
    listed_by: &str,
) -> Result<T, String> {
    let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    match value.parse::<T>() {
        Ok(id) if digits => Ok(id),
        _ => Err(format!(
            "expected {what}: a whole number from {min} to {}; {listed_by} lists the valid ones",
            T::MAX
        )),
    }
}

/// A Work Item id (`planner wi list`).
pub fn work_item_id(value: &str) -> Result<u32, String> {
    parse_id(value, "a Work Item id", "planner wi list --project <NAME>")
}

/// A Sprint id (`planner sprint list`).
pub fn sprint_id(value: &str) -> Result<u16, String> {
    parse_id(value, "a Sprint id", "planner sprint list --project <NAME>")
}

/// A Release id (`planner release list`).
pub fn release_id(value: &str) -> Result<u16, String> {
    parse_id(
        value,
        "a Release id",
        "planner release list --project <NAME>",
    )
}

/// A board id (`planner board list`).
pub fn board_id(value: &str) -> Result<u16, String> {
    parse_id(value, "a board id", "planner board list --project <NAME>")
}

/// A board column id (`planner board list`, each board with its columns).
pub fn column_id(value: &str) -> Result<u16, String> {
    parse_id(
        value,
        "a board column id",
        "planner board list --project <NAME> (each board with its columns)",
    )
}

/// A comment id (`planner comment list`).
pub fn comment_id(value: &str) -> Result<u32, String> {
    parse_id(
        value,
        "a comment id",
        "planner comment list --project <NAME> --wi <ID>",
    )
}

/// A user id (`planner member list`, `planner member search`).
pub fn user_id(value: &str) -> Result<u32, String> {
    parse_id(
        value,
        "a user id",
        "planner member list --project <NAME> (or planner member search)",
    )
}

/// One value of a repeatable `--wi` (`sprint`/`release` `assign`/`unassign`, `board
/// reorder`): a Work Item id, as [`work_item_id`]. Several ids in one value (`39,31`, `"39
/// 31"`) name the form to write instead: `repeat --wi for each Work Item: --wi 39 --wi 31`.
pub fn repeated_work_item_id(value: &str) -> Result<u32, String> {
    let parts: Vec<&str> = value
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > 1 {
        return Err(crate::output::repeat_wi_sentence(&parts));
    }
    work_item_id(value)
}

/// The page size of `--limit` (web-api.md W3, Pagination): 1 to 200.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLimit(pub u32);

impl PageLimit {
    /// The smallest page size.
    pub const MIN: u32 = 1;
    /// The largest page size the server accepts.
    pub const MAX: u32 = 200;
    /// The page size the server applies when `--limit` is not given.
    pub const DEFAULT: Self = Self(50);
}

impl fmt::Display for PageLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Parses `--limit`: a whole number from 1 to 200; anything else is a usage failure naming the
/// range, before any request.
pub fn page_limit(value: &str) -> Result<PageLimit, String> {
    let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    match value.parse::<u32>() {
        Ok(n) if digits && (PageLimit::MIN..=PageLimit::MAX).contains(&n) => Ok(PageLimit(n)),
        _ => Err(format!(
            "expected a page size: a whole number from {} to {} (default {})",
            PageLimit::MIN,
            PageLimit::MAX,
            PageLimit::DEFAULT
        )),
    }
}

/// The offset of `--offset` (web-api.md W3, Pagination; FR-PLT-024): the digits as given, of
/// any size, since the server sets no upper limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageOffset(String);

impl PageOffset {
    /// The smallest offset.
    pub const MIN: u64 = 0;
    /// The offset the server applies when `--offset` is not given.
    pub const DEFAULT: u64 = 0;
}

impl fmt::Display for PageOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Parses `--offset`: digits only, kept as given; anything else is a usage failure naming the
/// rule, before any request.
pub fn page_offset(value: &str) -> Result<PageOffset, String> {
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        Ok(PageOffset(value.to_owned()))
    } else {
        Err(format!(
            "expected an offset: a whole number of at least {} (default {})",
            PageOffset::MIN,
            PageOffset::DEFAULT
        ))
    }
}

/// A tag argument (C17, FR-CLI-014): only the digits `0`–`9` are a tag id; any other value is
/// the written form, `name` or `name::value`, resolved by the CLI from the tag listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagArg {
    /// A tag id.
    Id(u16),
    /// A written form, matched exactly.
    Written(String),
}

impl fmt::Display for TagArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Written(text) => f.write_str(text),
        }
    }
}

/// Parses a tag argument; digits that do not fit the tag id type (an unsigned 16-bit integer)
/// are a usage failure (cli.md, Tag arguments).
pub fn tag(value: &str) -> Result<TagArg, String> {
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        parse_id(
            value,
            "a tag id (or a tag written name or name::value)",
            "planner tag list --project <NAME>",
        )
        .map(TagArg::Id)
    } else {
        Ok(TagArg::Written(value.to_owned()))
    }
}

/// `--user` of `member add`, `set-role` and `remove` (C18), and the assignee arguments (C23)
/// (FR-CLI-018): only the digits `0`–`9` are a user id; any other value is an `email`, which
/// the server resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserArg {
    /// A user id.
    Id(u32),
    /// An `email`.
    Email(String),
}

impl UserArg {
    /// The `email` this argument designates; `None` for a user id.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        match self {
            Self::Id(_) => None,
            Self::Email(email) => Some(email),
        }
    }

    /// The value as the path segment `{user}` carries it, before encoding.
    #[must_use]
    pub fn segment(&self) -> String {
        match self {
            Self::Id(id) => id.to_string(),
            Self::Email(email) => email.clone(),
        }
    }
}

/// Parses `--user` of a membership verb; digits that do not fit an unsigned 32-bit integer are
/// a usage failure (cli.md, User arguments), and so is an empty value, which can be neither a
/// user id nor the `email` of any user (FR-CLI-018), so nothing is sent for it.
pub fn member_user(value: &str) -> Result<UserArg, String> {
    if value.is_empty() {
        return Err(
            "expected a user id (digits only) or the user's e-mail address, not an empty \
                    value; planner member search --project <NAME> --q <TEXT> finds the user id"
                .to_owned(),
        );
    }
    if value.bytes().all(|b| b.is_ascii_digit()) {
        parse_id(
            value,
            "a user id (or the user's e-mail address)",
            "planner member search --project <NAME> --q <TEXT>",
        )
        .map(UserArg::Id)
    } else {
        Ok(UserArg::Email(value.to_owned()))
    }
}

/// Parses an assignee argument: `wi assign --user`, `wi create --assignee` and the
/// `--assignee` filter of `wi list`, `board show` and `board cards` (cli.md, Assignee arguments,
/// C23): as [`member_user`], digits beyond an unsigned 32-bit integer and an empty value being
/// usage failures (FR-CLI-018); the messages name `planner member list`, which lists the
/// project's members with their user ids (FR-ACC-027).
pub fn assignee_user(value: &str) -> Result<UserArg, String> {
    if value.is_empty() {
        return Err(
            "expected a user id (digits only) or the user's e-mail address, not an empty \
             value; planner member list --project <NAME> lists the members with their user ids"
                .to_owned(),
        );
    }
    if value.bytes().all(|b| b.is_ascii_digit()) {
        parse_id(
            value,
            "a user id (or the user's e-mail address)",
            "planner member list --project <NAME>",
        )
        .map(UserArg::Id)
    } else {
        Ok(UserArg::Email(value.to_owned()))
    }
}

/// A value of an assignee filter option (C24; cli.md, Filter options, Assignee arguments): a
/// special value (`None`, `Any`, `Me`, exact), a user id (digits only, fitting 32 bits) or an
/// `email`, sent as given; the server resolves an `email` (FR-CLI-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterUser(pub String);

impl FilterUser {
    /// The `email` this value designates, when it is neither a special value nor a user id.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        let special = matches!(self.0.as_str(), "None" | "Any" | "Me");
        let digits = self.0.bytes().all(|b| b.is_ascii_digit());
        (!special && !digits).then_some(self.0.as_str())
    }
}

/// Parses an assignee filter option: not empty; digits fit an unsigned 32-bit integer (cli.md,
/// Local validation).
pub fn filter_user(value: &str) -> Result<FilterUser, String> {
    if matches!(value, "None" | "Any" | "Me") {
        return Ok(FilterUser(value.to_owned()));
    }
    assignee_user(value).map(|user| FilterUser(user.segment()))
}

/// A value of a tag filter option (C24; cli.md, Tag arguments): the special value `None` or
/// `Any`, exact, or a tag id or written form; an id is sent as its written form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterTag {
    /// `None` or `Any`.
    Special(String),
    /// A tag id or written form.
    Tag(TagArg),
}

/// Parses a tag filter option.
pub fn filter_tag(value: &str) -> Result<FilterTag, String> {
    if matches!(value, "None" | "Any") {
        Ok(FilterTag::Special(value.to_owned()))
    } else {
        tag(value).map(FilterTag::Tag)
    }
}

/// A value of a Sprint filter option (C24): a Sprint id or `None`, `Any`, `Current`, passed
/// unchanged, case included; the server refuses any other form with the field and the value
/// (FR-VIEW-036).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterSprint(pub String);

impl std::str::FromStr for FilterSprint {
    type Err = std::convert::Infallible;

    /// Any value, passed unchanged.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

/// A value of a Release filter option (C24): a Release id or `None`, `Any`, `Unreleased`,
/// `Released`, passed unchanged, case included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterRelease(pub String);

impl std::str::FromStr for FilterRelease {
    type Err = std::convert::Infallible;

    /// Any value, passed unchanged.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

/// A value of a parent filter option (C24): a Work Item id or `None`, `Any`, passed unchanged,
/// case included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterParent(pub String);

impl std::str::FromStr for FilterParent {
    type Err = std::convert::Infallible;

    /// Any value, passed unchanged.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

/// A WIP limit (FR-KBN-036; D33): a whole number from 1 to 65,535.
pub fn wip_limit(value: &str) -> Result<u16, String> {
    parse_number(
        value,
        "a WIP limit",
        1,
        "planner board show --project <NAME> <BOARD>",
    )
    .and_then(|limit: u16| {
        if limit == 0 {
            Err("expected a WIP limit: a whole number from 1 to 65535".to_owned())
        } else {
            Ok(limit)
        }
    })
}

/// A `DATETIME_MS` value, `YYYY-MM-DDTHH:MM:SSZ` or with `.` and fractional digits before the
/// `Z` (the format `planner schema` gives it; web-api.md W4, W15): the UTC form with its
/// trailing `Z` is checked here; the server stays the judge of the rest, refusing an impossible
/// date, and more than 3 fractional digits, as `VALIDATION_FAILED` `MALFORMED` (FR-WI-026: no
/// value is truncated).
pub fn datetime_ms(value: &str) -> Result<String, String> {
    let malformed = || {
        "expected a UTC date-time ending in Z: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3 fractional \
         second digits before the Z (YYYY-MM-DDTHH:MM:SS.sssZ), for example \
         2026-12-07T10:11:12Z or 2026-12-07T10:11:12.250Z"
            .to_owned()
    };
    let bytes = value.as_bytes();
    let Some((&b'Z', body)) = bytes.split_last() else {
        return Err(malformed());
    };
    let (whole, fraction) = match body.iter().position(|&b| b == b'.') {
        Some(dot) => (&body[..dot], Some(&body[dot + 1..])),
        None => (body, None),
    };
    let pattern = b"dddd-dd-ddTdd:dd:dd";
    let whole_ok = whole.len() == pattern.len()
        && whole.iter().zip(pattern).all(|(&b, &p)| match p {
            b'd' => b.is_ascii_digit(),
            other => b == other,
        });
    // The number of digits is the server's to refuse (FR-WI-026), not this form check's.
    let fraction_ok = fraction.is_none_or(|f| !f.is_empty() && f.iter().all(u8::is_ascii_digit));
    if whole_ok && fraction_ok {
        Ok(value.to_owned())
    } else {
        Err(malformed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NFR-USE-003: a non-numeric id names what is expected and the command that lists it.
    #[test]
    fn nfr_use_003_bad_ids_name_the_expected_value_and_the_listing_command() {
        let err = work_item_id("abc").expect_err("not an id");
        assert!(err.contains("a Work Item id"), "{err}");
        assert!(err.contains("4294967295"), "{err}");
        assert!(err.contains("planner wi list"), "{err}");
        let err = sprint_id("70000").expect_err("too large");
        assert!(
            err.contains("65535") && err.contains("planner sprint list"),
            "{err}"
        );
        for bad in ["", "-1", "+3", " 3", "3.0"] {
            assert!(work_item_id(bad).is_err(), "{bad:?}");
        }
        assert_eq!(work_item_id("0042"), Ok(42));
        assert!(user_id("x").unwrap_err().contains("planner member list"));
        assert!(
            comment_id("x")
                .unwrap_err()
                .contains("planner comment list")
        );
        assert!(board_id("x").unwrap_err().contains("planner board list"));
        assert!(column_id("x").unwrap_err().contains("planner board list"));
        assert!(
            release_id("x")
                .unwrap_err()
                .contains("planner release list")
        );
    }

    /// NFR-USE-003: an entity id is never 0, so its range starts at 1. Command names are written plain, as in every failure detail.
    #[test]
    fn nfr_use_003_id_ranges_start_at_1_and_name_commands_plain() {
        assert_eq!(
            work_item_id("abc").unwrap_err(),
            "expected a Work Item id: a whole number from 1 to 4294967295; planner wi list \
             --project <NAME> lists the valid ones"
        );
        for err in [
            sprint_id("x").unwrap_err(),
            release_id("x").unwrap_err(),
            board_id("x").unwrap_err(),
            column_id("x").unwrap_err(),
            comment_id("x").unwrap_err(),
            user_id("x").unwrap_err(),
            tag("70000").unwrap_err(),
            member_user("4294967296").unwrap_err(),
            member_user("").unwrap_err(),
        ] {
            assert!(!err.contains("from 0 "), "{err}");
            assert!(!err.contains('`'), "{err}");
        }
        assert!(sprint_id("x").unwrap_err().contains("from 1 to 65535"));
    }

    /// NFR-USE-003: a repeatable `--wi` takes one Work Item id per occurrence; several ids in one
    /// value name the repeated form.
    #[test]
    fn nfr_use_003_several_ids_in_one_wi_value_name_the_repeated_form() {
        assert_eq!(repeated_work_item_id("39"), Ok(39));
        for value in ["39,31", "39, 31", "39 31", "39;31"] {
            assert_eq!(
                repeated_work_item_id(value).unwrap_err(),
                "repeat --wi for each Work Item: --wi 39 --wi 31",
                "{value}"
            );
        }
        assert!(
            repeated_work_item_id("x")
                .unwrap_err()
                .starts_with("expected a Work Item id")
        );
    }

    /// web-api.md W3: `--limit` is 1 to 200; 0, 201 and non-numbers name the range.
    #[test]
    fn page_limit_is_1_to_200() {
        assert_eq!(page_limit("1"), Ok(PageLimit(1)));
        assert_eq!(page_limit("200"), Ok(PageLimit(200)));
        for bad in ["0", "201", "4294967296", "-1", "many", ""] {
            let err = page_limit(bad).expect_err(bad);
            assert!(err.contains("from 1 to 200"), "{bad}: {err}");
        }
    }

    /// FR-PLT-024, cli.md Local validation: `--offset` is digits only, any size, kept as given.
    #[test]
    fn fr_plt_024_page_offset_is_digits_of_any_size() {
        for good in ["0", "50", "007", "100000000000000000000000000000"] {
            assert_eq!(page_offset(good).expect(good).to_string(), good);
        }
        for bad in ["-1", "+1", "1.5", "x", " 1", ""] {
            assert_eq!(
                page_offset(bad).expect_err(bad),
                "expected an offset: a whole number of at least 0 (default 0)",
                "{bad}"
            );
        }
    }

    /// FR-CLI-014 (C17): digits are a tag id; anything else is a written form, kept exactly.
    #[test]
    fn fr_cli_014_tag_arguments_are_an_id_or_a_written_form() {
        assert_eq!(tag("12"), Ok(TagArg::Id(12)));
        assert_eq!(
            tag("prioridade::1-critica"),
            Ok(TagArg::Written("prioridade::1-critica".into()))
        );
        assert_eq!(tag("bug"), Ok(TagArg::Written("bug".into())));
        assert_eq!(tag("12a"), Ok(TagArg::Written("12a".into())));
        let err = tag("65536").expect_err("beyond the tag id type");
        assert!(err.contains("planner tag list"), "{err}");
    }

    /// FR-CLI-018 (C18): digits are a user id; anything else is an e-mail address.
    #[test]
    fn fr_cli_018_member_user_is_an_id_or_an_email() {
        assert_eq!(member_user("7"), Ok(UserArg::Id(7)));
        assert_eq!(
            member_user("Ana@Example.com"),
            Ok(UserArg::Email("Ana@Example.com".into()))
        );
        assert!(member_user("4294967296").is_err());
        assert_eq!(member_user("bruno"), Ok(UserArg::Email("bruno".into())));
        assert_eq!(UserArg::Id(7).segment(), "7");
        // An empty value designates no user: refused before any request.
        let err = member_user("").expect_err("empty");
        assert!(
            err.contains("not an empty value") && err.contains("planner member search"),
            "{err}"
        );
    }

    /// The `DATETIME_MS` form of `planner schema`: the trailing `Z` is required.
    #[test]
    fn datetime_ms_requires_the_z_form() {
        for good in [
            "2026-12-07T10:11:12Z",
            "2026-12-07T10:11:12.2Z",
            "2026-12-07T10:11:12.25Z",
            "2026-12-07T10:11:12.250Z",
            // Four digits pass the form check: the server refuses them as MALFORMED citing
            // FR-WI-026, so no value is truncated.
            "2026-12-07T10:11:12.2501Z",
        ] {
            assert_eq!(datetime_ms(good).as_deref(), Ok(good), "{good}");
        }
        for bad in [
            "2026-12-07T10:11:12",
            "2026-12-07T10:11:12.250",
            "2026-12-07T10:11:12.Z",
            "2026-12-07 10:11:12Z",
            "2026-12-07T10:11:12+00:00",
            "2026-12-07T10:11Z",
            "2026-12-07t10:11:12z",
            "",
        ] {
            let err = datetime_ms(bad).expect_err(bad);
            assert!(err.contains("YYYY-MM-DDTHH:MM:SSZ"), "{err}");
        }
    }
}
