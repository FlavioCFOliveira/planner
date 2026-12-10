//! Value objects with their constructors enforcing the **T** invariants (domain-model.md Value
//! objects; LA10, LA21).
//!
//! Text constructors, except [`IdpSubject::new`] (DM1), trim the input first (FR-PLT-006) and
//! count lengths in Unicode code points unless stated otherwise. Trimming uses [`str::trim`],
//! whose whitespace is exactly the characters with the Unicode `White_Space` property, the
//! definition of FR-PLT-006. An invalid value cannot exist in memory: every constructor returns a
//! [`ValueError`] naming the violated requirement.

use std::error::Error;
use std::fmt;

/// Which rule a refused value broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueRule {
    /// Required text empty after trimming: treated as missing (FR-PLT-006).
    Missing,
    /// Longer than the maximum length of the type.
    TooLong,
    /// Not of the form the type requires (character set or pattern).
    Malformed,
    /// A number outside the range of the type.
    OutOfRange,
}

/// A value refused by a value-object constructor (**T** invariant).
///
/// `requirement` is the source of the rule in domain-model.md (one or more ids). Types shared by
/// several fields (`Name200`, `LongText`) name every requirement they serve; the business layer
/// knows the field and may cite the one that applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ValueError {
    value_type: &'static str,
    rule: ValueRule,
    requirement: &'static str,
}

impl ValueError {
    const fn new(value_type: &'static str, rule: ValueRule, requirement: &'static str) -> Self {
        Self {
            value_type,
            rule,
            requirement,
        }
    }

    /// Name of the value type that refused the input.
    #[must_use]
    pub const fn value_type(&self) -> &'static str {
        self.value_type
    }

    /// The rule the input broke.
    #[must_use]
    pub const fn rule(&self) -> ValueRule {
        self.rule
    }

    /// The requirement id(s) of the rule.
    #[must_use]
    pub const fn requirement(&self) -> &'static str {
        self.requirement
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rule = match self.rule {
            ValueRule::Missing => "is missing",
            ValueRule::TooLong => "is too long",
            ValueRule::Malformed => "is malformed",
            ValueRule::OutOfRange => "is out of range",
        };
        write!(f, "{} {rule} ({})", self.value_type, self.requirement)
    }
}

impl Error for ValueError {}

/// Builds an optional text value (FR-PLT-006): input empty after trimming is `None` (absent,
/// stored as NULL, never `''`); any other input goes through `new`, whose refusal is returned.
///
/// ```
/// use planner_domain::values::{optional_text, LongText};
/// assert_eq!(optional_text("  ", LongText::new), Ok(None));
/// ```
pub fn optional_text<T>(
    input: &str,
    new: impl FnOnce(&str) -> Result<T, ValueError>,
) -> Result<Option<T>, ValueError> {
    if input.trim().is_empty() {
        Ok(None)
    } else {
        new(input).map(Some)
    }
}

/// Trims `input` (FR-PLT-006) and checks 1..=`max` code points.
fn bounded_text(
    input: &str,
    max: usize,
    value_type: &'static str,
    requirement: &'static str,
) -> Result<String, ValueError> {
    let text = input.trim();
    if text.is_empty() {
        Err(ValueError::new(
            value_type,
            ValueRule::Missing,
            "FR-PLT-006",
        ))
    } else if text.chars().count() > max {
        Err(ValueError::new(value_type, ValueRule::TooLong, requirement))
    } else {
        Ok(text.to_owned())
    }
}

/// Trims `input` and checks that it is 1..=`max` bytes, each satisfying `allowed`.
fn ascii_token(
    input: &str,
    max: usize,
    allowed: impl Fn(u8) -> bool,
    value_type: &'static str,
    requirement: &'static str,
) -> Result<String, ValueError> {
    let text = input.trim();
    if text.is_empty() {
        Err(ValueError::new(
            value_type,
            ValueRule::Missing,
            "FR-PLT-006",
        ))
    } else if !text.bytes().all(allowed) {
        Err(ValueError::new(
            value_type,
            ValueRule::Malformed,
            requirement,
        ))
    } else if text.len() > max {
        Err(ValueError::new(value_type, ValueRule::TooLong, requirement))
    } else {
        Ok(text.to_owned())
    }
}

/// `[a-z0-9_-]`: the tag character set (FR-TAG-012).
const fn is_tag_byte(b: u8) -> bool {
    matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')
}

/// Declares a `String`-backed value type with an `as_str` accessor.
macro_rules! text_value {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            /// The validated text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

text_value!(
    /// Work Item title: 1–200 code points after trimming (FR-WI-005, FR-WI-025).
    Title
);

impl Title {
    /// Trims `input` and checks 1–200 code points.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        bounded_text(input, 200, "Title", "FR-WI-005, FR-WI-025").map(Self)
    }
}

text_value!(
    /// A name of 1–200 code points after trimming: Sprint, Release and board `name`, profile
    /// `displayname` (FR-SPR-024, FR-REL-021, FR-KBN-022, FR-IDN-022).
    Name200
);

impl Name200 {
    /// Trims `input` and checks 1–200 code points.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        bounded_text(
            input,
            200,
            "Name200",
            "FR-SPR-024, FR-REL-021, FR-KBN-022, FR-IDN-022",
        )
        .map(Self)
    }
}

text_value!(
    /// A profile `name` edited in planner: 1–64 code points after trimming (FR-IDN-022).
    Name64
);

impl Name64 {
    /// Trims `input` and checks 1–64 code points.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        bounded_text(input, 64, "Name64", "FR-IDN-022").map(Self)
    }
}

/// Byte limit of a `MEDIUMTEXT` value (database-schema.md D7).
pub const LONG_TEXT_MAX_BYTES: usize = 16_777_215;

text_value!(
    /// Text with no functional length limit: at least 1 code point after trimming and at most
    /// 16,777,215 UTF-8 bytes (FR-WI-025, FR-CMT-012, FR-SPR-024, FR-REL-021, FR-PRJ-010; D7).
    LongText
);

impl LongText {
    /// Trims `input` and checks ≥ 1 code point and ≤ [`LONG_TEXT_MAX_BYTES`] UTF-8 bytes.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        const REQUIREMENT: &str = "FR-WI-025, FR-CMT-012, FR-SPR-024, FR-REL-021, FR-PRJ-010, D7";
        let text = input.trim();
        if text.is_empty() {
            Err(ValueError::new(
                "LongText",
                ValueRule::Missing,
                "FR-PLT-006",
            ))
        } else if text.len() > LONG_TEXT_MAX_BYTES {
            Err(ValueError::new("LongText", ValueRule::TooLong, REQUIREMENT))
        } else {
            Ok(Self(text.to_owned()))
        }
    }
}

text_value!(
    /// Tag `name`: `^[a-z0-9_-]{1,50}$` (FR-TAG-012, FR-TAG-014).
    TagName
);

impl TagName {
    /// Trims `input` and checks `^[a-z0-9_-]{1,50}$`.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        ascii_token(input, 50, is_tag_byte, "TagName", "FR-TAG-012, FR-TAG-014").map(Self)
    }
}

text_value!(
    /// Tag `value`: `^[a-z0-9_-]{1,50}$` (FR-TAG-012, FR-TAG-014). Absence is `Option::None`,
    /// never `""`.
    TagValue
);

impl TagValue {
    /// Trims `input` and checks `^[a-z0-9_-]{1,50}$`.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        ascii_token(input, 50, is_tag_byte, "TagValue", "FR-TAG-012, FR-TAG-014").map(Self)
    }
}

/// Tag colour as a 24-bit RGB value (FR-TAG-013, FR-TAG-015). Values that differ only in letter
/// case are the same value; it is formatted back as `#RRGGBB` in uppercase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(u32);

impl Color {
    const REQUIREMENT: &str = "FR-TAG-013, FR-TAG-015";

    /// Trims `input` and parses `#RRGGBB`, hexadecimal digits in either case.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        let text = input.trim();
        if text.is_empty() {
            return Err(ValueError::new("Color", ValueRule::Missing, "FR-PLT-006"));
        }
        let malformed = ValueError::new("Color", ValueRule::Malformed, Self::REQUIREMENT);
        let digits = text.strip_prefix('#').ok_or(malformed)?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(malformed);
        }
        u32::from_str_radix(digits, 16)
            .map(Self)
            .map_err(|_| malformed)
    }

    /// Wraps a stored 24-bit RGB value (`tags.color`), refusing one ≥ 2²⁴.
    pub const fn from_rgb(rgb: u32) -> Result<Self, ValueError> {
        if rgb <= 0x00FF_FFFF {
            Ok(Self(rgb))
        } else {
            Err(ValueError::new(
                "Color",
                ValueRule::OutOfRange,
                Self::REQUIREMENT,
            ))
        }
    }

    /// The 24-bit RGB value (< 2²⁴).
    #[must_use]
    pub const fn rgb(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Color {
    /// Formats as `#RRGGBB` in uppercase (FR-TAG-015).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06X}", self.0)
    }
}

text_value!(
    /// Project name: `^[a-z][a-z0-9_]{0,49}$` (FR-PRJ-005).
    ProjectName
);

impl ProjectName {
    /// Trims `input` and checks `^[a-z][a-z0-9_]{0,49}$`.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        let text = ascii_token(
            input,
            50,
            |b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'),
            "ProjectName",
            "FR-PRJ-005",
        )?;
        if text.as_bytes().first().is_some_and(u8::is_ascii_lowercase) {
            Ok(Self(text))
        } else {
            Err(ValueError::new(
                "ProjectName",
                ValueRule::Malformed,
                "FR-PRJ-005",
            ))
        }
    }
}

text_value!(
    /// CLI device id: `^[A-Za-z0-9]{24}$` (FR-AUTH-013, FR-AUTH-023).
    CliDeviceId
);

impl CliDeviceId {
    /// Trims `input` and checks `^[A-Za-z0-9]{24}$`.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        const REQUIREMENT: &str = "FR-AUTH-013, FR-AUTH-023";
        let text = ascii_token(
            input,
            24,
            |b| b.is_ascii_alphanumeric(),
            "CliDeviceId",
            REQUIREMENT,
        )?;
        if text.len() == 24 {
            Ok(Self(text))
        } else {
            Err(ValueError::new(
                "CliDeviceId",
                ValueRule::Malformed,
                REQUIREMENT,
            ))
        }
    }
}

/// Device that performed an action: the WEBSITE or a CLI device (FR-AUTH-015, FR-AUTH-016,
/// FR-AUD-005). Stored as the literal `GUI` or the CLI device id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DeviceId {
    /// The WEBSITE; literal `GUI`.
    Gui,
    /// A CLI device.
    Device(CliDeviceId),
}

impl DeviceId {
    /// Literal stored for [`DeviceId::Gui`].
    pub const GUI: &str = "GUI";

    /// Parses the stored form: `GUI`, or a CLI device id (trimmed, FR-PLT-006).
    pub fn new(input: &str) -> Result<Self, ValueError> {
        if input.trim() == Self::GUI {
            Ok(Self::Gui)
        } else {
            CliDeviceId::new(input).map(Self::Device)
        }
    }

    /// The stored form: `GUI` or the CLI device id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Gui => Self::GUI,
            Self::Device(id) => id.as_str(),
        }
    }
}

text_value!(
    /// E-mail address edited in planner: 1–64 code points and a WHATWG "valid e-mail address"
    /// (FR-IDN-022).
    Email
);

impl Email {
    /// Trims `input` and checks 1–64 code points and the WHATWG HTML "valid e-mail address"
    /// production: `1*( atext / "." ) "@" label *( "." label )`, where a label is 1–63 letters,
    /// digits or hyphens, starting and ending with a letter or digit.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        let text = bounded_text(input, 64, "Email", "FR-IDN-022")?;
        if is_whatwg_email(&text) {
            Ok(Self(text))
        } else {
            Err(ValueError::new("Email", ValueRule::Malformed, "FR-IDN-022"))
        }
    }
}

/// The WHATWG HTML "valid e-mail address" production (atext from RFC 5322 §3.2.3; label from
/// RFC 1034 §3.5, at most 63 characters).
fn is_whatwg_email(text: &str) -> bool {
    fn is_atext_or_dot(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&b)
    }
    fn is_label(label: &[u8]) -> bool {
        match (label.first(), label.last()) {
            (Some(first), Some(last)) => {
                label.len() <= 63
                    && first.is_ascii_alphanumeric()
                    && last.is_ascii_alphanumeric()
                    && label
                        .iter()
                        .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
            }
            _ => false,
        }
    }
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.bytes().all(is_atext_or_dot)
        && domain.as_bytes().split(|b| *b == b'.').all(is_label)
}

text_value!(
    /// OIDC `sub` of the single configured issuer: 1–255 characters, each in 0x20–0x7E
    /// (printable ASCII and space), with no space as first or last character (FR-IDN-001,
    /// FR-IDN-003, DM1).
    IdpSubject
);

impl IdpSubject {
    /// Checks 1–255 characters, each in 0x20–0x7E, with no space at either end (DM1). The input
    /// is **not** trimmed: values copied from the Identity Provider are exempt from FR-PLT-006,
    /// and the subject is an exact, case-sensitive key (BR-IDN-001). The empty value and any
    /// control character are refused.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        const REQUIREMENT: &str = "FR-IDN-001, FR-IDN-003, DM1";
        let bytes = input.as_bytes();
        if bytes.is_empty() {
            Err(ValueError::new("IdpSubject", ValueRule::Missing, "DM1"))
        } else if !bytes.iter().all(|b| matches!(b, 0x20..=0x7E))
            || bytes.first() == Some(&b' ')
            || bytes.last() == Some(&b' ')
        {
            Err(ValueError::new(
                "IdpSubject",
                ValueRule::Malformed,
                REQUIREMENT,
            ))
        } else if bytes.len() > 255 {
            Err(ValueError::new(
                "IdpSubject",
                ValueRule::TooLong,
                REQUIREMENT,
            ))
        } else {
            Ok(Self(input.to_owned()))
        }
    }
}

/// Declares a fixed-size byte-array value type.
macro_rules! bytes_value {
    ($(#[$meta:meta])* $name:ident, $len:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name([u8; $len]);

        impl $name {
            /// Wraps the bytes.
            #[must_use]
            pub const fn new(bytes: [u8; $len]) -> Self {
                Self(bytes)
            }

            /// The wrapped bytes.
            #[must_use]
            pub const fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }
        }
    };
}

bytes_value!(
    /// Key of a user photo file: 16 random bytes generated by planner on each upload
    /// (architecture.md, User photo storage); `users.photo_key`.
    PhotoKey,
    16
);
bytes_value!(
    /// SHA-256 of a CLI credential (NFR-SEC-001, security.md SE4): `tokens.access_hash`,
    /// `refresh_credentials.secret_hash`, `auth_codes.code_hash`.
    CredentialHash,
    32
);
bytes_value!(
    /// SHA-256 of a WEBSITE session cookie value (security.md, Website sessions);
    /// `sessions.id_hash`.
    SessionIdHash,
    32
);

/// The type of a CLI credential, named by its prefix (security.md SE4, Credentials).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CredentialKind {
    /// The access credential of a `login` token: `plnr_at_`.
    Access,
    /// A refresh credential: `plnr_rt_`.
    Refresh,
    /// A setup token: `plnr_st_`.
    Setup,
    /// A login code: `plnr_ac_`.
    LoginCode,
}

impl CredentialKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 4] = [Self::Access, Self::Refresh, Self::Setup, Self::LoginCode];

    /// The prefix of a credential of this kind (security.md SE4).
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Access => "plnr_at_",
            Self::Refresh => "plnr_rt_",
            Self::Setup => "plnr_st_",
            Self::LoginCode => "plnr_ac_",
        }
    }
}

/// A CLI credential: `^plnr_(at|rt|st|ac)_[A-Za-z0-9_-]{43}$`, the prefix naming its kind
/// (security.md SE4, Credentials). Exists only in memory, at issue and per request; only its
/// SHA-256 is stored ([`CredentialHash`]). `Debug` is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential {
    kind: CredentialKind,
    text: String,
}

impl Credential {
    /// The number of base64url characters after the prefix: 32 bytes without padding.
    pub const BODY_LEN: usize = 43;

    /// Trims `input` (FR-PLT-006) and checks the form of one of the four kinds.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        let text = input.trim();
        if text.is_empty() {
            return Err(ValueError::new(
                "Credential",
                ValueRule::Missing,
                "FR-PLT-006",
            ));
        }
        CredentialKind::ALL
            .into_iter()
            .find_map(|kind| {
                text.strip_prefix(kind.prefix())
                    .filter(|body| is_base64url_body(body))
                    .map(|_| Self {
                        kind,
                        text: text.to_owned(),
                    })
            })
            .ok_or(ValueError::new("Credential", ValueRule::Malformed, "SE4"))
    }

    /// As [`Credential::new`], refusing a credential of another kind than `kind` as
    /// malformed: the server refuses a credential of the wrong type without a database read
    /// (security.md, Credentials).
    pub fn of_kind(input: &str, kind: CredentialKind) -> Result<Self, ValueError> {
        let credential = Self::new(input)?;
        if credential.kind == kind {
            Ok(credential)
        } else {
            Err(ValueError::new("Credential", ValueRule::Malformed, "SE4"))
        }
    }

    /// The kind named by the prefix.
    #[must_use]
    pub const fn kind(&self) -> CredentialKind {
        self.kind
    }

    /// The credential itself, for hashing or for showing it once at issue.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.text
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Credential({:?}, <redacted>)", self.kind)
    }
}

/// Whether `body` is 43 characters of the base64url alphabet (RFC 4648 §5, no padding).
fn is_base64url_body(body: &str) -> bool {
    body.len() == Credential::BODY_LEN
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A PKCE `S256` code challenge: `^[A-Za-z0-9_-]{43}$`, BASE64URL(SHA256(verifier)) of a
/// 43-character verifier (security.md SE9, Authorization request; RFC 7636 §4.2). Not trimmed:
/// a protocol value compared exactly.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PkceChallenge(String);

impl PkceChallenge {
    /// Checks `^[A-Za-z0-9_-]{43}$`.
    pub fn new(input: &str) -> Result<Self, ValueError> {
        if input.is_empty() {
            Err(ValueError::new(
                "PkceChallenge",
                ValueRule::Missing,
                "FR-PLT-006",
            ))
        } else if is_base64url_body(input) {
            Ok(Self(input.to_owned()))
        } else {
            Err(ValueError::new(
                "PkceChallenge",
                ValueRule::Malformed,
                "SE9",
            ))
        }
    }

    /// The challenge.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The redirect URI of a CLI login (security.md SE9, Authorization request): the loopback
/// listener `http://127.0.0.1:<port>/callback`, or the pasted-code mode, whose URI is
/// `PLANNER_PUBLIC_URL` + `/oauth/code`. Stored as `auth_codes.redirect_port`, NULL for the
/// pasted-code mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedirectTarget {
    /// `http://127.0.0.1:<port>/callback`.
    Loopback(std::num::NonZeroU16),
    /// `PLANNER_PUBLIC_URL` + `/oauth/code`.
    PastedCode,
}

impl RedirectTarget {
    /// The loopback port; `None` for the pasted-code mode.
    #[must_use]
    pub const fn port(self) -> Option<u16> {
        match self {
            Self::Loopback(port) => Some(port.get()),
            Self::PastedCode => None,
        }
    }

    /// The target stored as `redirect_port`: `None` is the pasted-code mode; `Some(0)` is no
    /// valid port and gives `None`.
    #[must_use]
    pub fn from_port(port: Option<u16>) -> Option<Self> {
        match port {
            None => Some(Self::PastedCode),
            Some(port) => std::num::NonZeroU16::new(port).map(Self::Loopback),
        }
    }
}

/// The origin of an absolute `http` or `https` URL in the serialisation of RFC 6454 §6.2, and
/// the rest of the URL (path, query and fragment, unchanged): scheme and host lower-cased, the
/// default port of the scheme (`:443` for `https`, `:80` for `http`) removed (RFC 3986
/// §6.2.2.1, §6.2.3). `None` when `url` is not such a URL: another scheme, no host, user
/// information, or a port that is not decimal digits.
///
/// The one normalisation of `PLANNER_PUBLIC_URL`, its origin (security.md, CSRF) and the
/// pasted-code `redirect_uri` of the CLI login (security.md, Authorization request; U,
/// 2026-12-04).
#[must_use]
pub fn split_http_origin(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "https" => "443",
        "http" => "80",
        _ => return None,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let authority = authority.to_ascii_lowercase();
    let (host, port) = match authority.rsplit_once(':') {
        // A port, not the inside of an IPv6 literal.
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority.as_str(), None),
    };
    if host.is_empty() {
        return None;
    }
    let origin = match port {
        None | Some("") => format!("{scheme}://{host}"),
        Some(port) if port == default_port => format!("{scheme}://{host}"),
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{scheme}://{host}:{port}")
        }
        Some(_) => return None,
    };
    Some((origin, tail))
}

/// `url` normalised by [`split_http_origin`]: its origin followed by its path, query and
/// fragment unchanged (the path is kept as it is, case and trailing slash included).
#[must_use]
pub fn normalise_http_url(url: &str) -> Option<String> {
    split_http_origin(url).map(|(origin, rest)| format!("{origin}{rest}"))
}

/// The redirect URI of the pasted-code mode for `public_url` (`PLANNER_PUBLIC_URL`):
/// the normalised URL without the trailing `/` of its path, then `/oauth/code` (security.md,
/// Authorization request). `None` when `public_url` is not an absolute `http(s)` URL.
#[must_use]
pub fn pasted_redirect_uri(public_url: &str) -> Option<String> {
    let normalised = normalise_http_url(public_url)?;
    Some(format!("{}/oauth/code", normalised.trim_end_matches('/')))
}

/// Whether the `redirect_uri` of a request names the pasted-code mode of `pasted` (the value
/// of [`pasted_redirect_uri`]): equal once both are normalised by [`normalise_http_url`].
#[must_use]
pub fn is_pasted_redirect(redirect_uri: &str, pasted: &str) -> bool {
    normalise_http_url(redirect_uri).is_some_and(|uri| uri == pasted)
}

/// The WIP limit of a tag column (FR-KBN-036): a whole number from 1 to 65,535, the range of
/// `board_columns.wip_limit SMALLINT UNSIGNED` (database-schema.md D33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WipLimit(std::num::NonZeroU16);

impl WipLimit {
    const REQUIREMENT: &str = "FR-KBN-036";

    /// The limit `value`, refusing 0 (FR-KBN-036: at least 1).
    pub const fn new(value: u16) -> Result<Self, ValueError> {
        match std::num::NonZeroU16::new(value) {
            Some(limit) => Ok(Self(limit)),
            None => Err(ValueError::new(
                "WipLimit",
                ValueRule::OutOfRange,
                Self::REQUIREMENT,
            )),
        }
    }

    /// The limit as a number.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0.get()
    }
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[test]
    fn scheme_and_host_are_lower_cased_and_the_default_port_removed() {
        for (input, expected) in [
            (
                "https://Planner.Example.ORG/oauth/code",
                "https://planner.example.org/oauth/code",
            ),
            (
                "HTTPS://planner.example.org:443/oauth/code",
                "https://planner.example.org/oauth/code",
            ),
            (
                "http://127.0.0.1:80/oauth/code",
                "http://127.0.0.1/oauth/code",
            ),
            (
                "http://127.0.0.1:8080/oauth/code",
                "http://127.0.0.1:8080/oauth/code",
            ),
            (
                "https://planner.example.org:8443",
                "https://planner.example.org:8443",
            ),
            ("https://[::1]:443/x", "https://[::1]/x"),
            ("https://[::1]/x", "https://[::1]/x"),
            // The path is kept: case and trailing slash.
            (
                "https://h.example/Prefix/oauth/code/",
                "https://h.example/Prefix/oauth/code/",
            ),
        ] {
            assert_eq!(
                normalise_http_url(input).as_deref(),
                Some(expected),
                "{input}"
            );
        }
        for bad in [
            "ftp://h.example/",
            "h.example/oauth/code",
            "https:///oauth/code",
            "https://user@h.example/",
            "https://h.example:44a/",
            "https://:443/",
        ] {
            assert_eq!(normalise_http_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_pasted_redirect_drops_one_trailing_slash_of_the_public_url() {
        for (public, expected) in [
            (
                "https://planner.example.org",
                "https://planner.example.org/oauth/code",
            ),
            (
                "https://planner.example.org/",
                "https://planner.example.org/oauth/code",
            ),
            (
                "https://PLANNER.example.org:443",
                "https://planner.example.org/oauth/code",
            ),
            (
                "https://h.example/planner",
                "https://h.example/planner/oauth/code",
            ),
            (
                "https://h.example/planner/",
                "https://h.example/planner/oauth/code",
            ),
            (
                "http://127.0.0.1:41234",
                "http://127.0.0.1:41234/oauth/code",
            ),
        ] {
            assert_eq!(
                pasted_redirect_uri(public).as_deref(),
                Some(expected),
                "{public}"
            );
        }
        assert_eq!(pasted_redirect_uri("not a url"), None);
    }

    #[test]
    fn a_redirect_uri_matches_after_normalisation_only() {
        let pasted = pasted_redirect_uri("https://planner.example.org").expect("valid");
        for same in [
            "https://planner.example.org/oauth/code",
            "HTTPS://Planner.Example.Org:443/oauth/code",
        ] {
            assert!(is_pasted_redirect(same, &pasted), "{same}");
        }
        for other in [
            "https://planner.example.org/oauth/code/",
            "https://planner.example.org/OAuth/code",
            "https://planner.example.org/prefix/oauth/code",
            "http://planner.example.org/oauth/code",
            "https://planner.example.org:8443/oauth/code",
            "https://planner.example.org/oauth/code?x=1",
            "https://user@planner.example.org/oauth/code",
            "planner.example.org/oauth/code",
        ] {
            assert!(!is_pasted_redirect(other, &pasted), "{other}");
        }
        let prefixed = pasted_redirect_uri("https://h.example/planner/").expect("valid");
        assert!(is_pasted_redirect(
            "https://H.example:443/planner/oauth/code",
            &prefixed
        ));
        assert!(!is_pasted_redirect(
            "https://h.example/oauth/code",
            &prefixed
        ));
    }
}
