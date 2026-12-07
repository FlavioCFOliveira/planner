//! `BusinessError`: the business error with its kind, `code`, `requirement`, `detail` and, for
//! `VALIDATION_FAILED`, its field errors (layered-architecture.md LA13, LA22, LA33;
//! web-api.md Errors).
//!
//! The codes are business vocabulary (LA13): [`Code`] holds every code of web-api.md Status
//! mapping and Business-rule codes that the business layer raises, plus `CSRF_REJECTED`
//! (security.md, CSRF, step 2). The codes the presentation layer raises itself through its HTTP
//! protocol mechanisms (LA23: `INVALID_REQUEST` P6, `HTTPS_REQUIRED` P3, `RATE_LIMITED` P2,
//! `REQUEST_TIMEOUT`, `PAYLOAD_TOO_LARGE` and `PROCESSING_TIMEOUT` P5) are not here.
//!
//! The presentation layer derives the HTTP status from the `code` where web-api.md Status
//! mapping fixes one, otherwise from the [`ErrorKind`] (LA33); that table is the presentation
//! layer's. No kind exists for a code whose status web-api.md fixes on its own (for example
//! `REFERENCE_NOT_FOUND` 422, `IMAGE_TOO_LARGE` and `AUTH_LOGIN_INVALID` 400, `IDN_DEACTIVATED`
//! 403, `AUTH_IDP_UNAVAILABLE` 503).

use std::borrow::Cow;
use std::error::Error;
use std::fmt;

use crate::dto::BoardColumnSummary;

/// The kind of a [`BusinessError`]: the closed list of layered-architecture.md Contracts
/// (U, 2026-12-01; LA33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// A field rule refused by the business layer's validation (status 400).
    Validation,
    /// An entity absent, or a project the caller cannot read (status 404).
    NotFound,
    /// A business-rule refusal or a declarative constraint (status 409).
    Conflict,
    /// Insufficient level or role (status 403).
    Forbidden,
    /// A missing or invalid credential (status 401).
    Unauthenticated,
    /// A transient failure: retries or the pool exhausted (status 503).
    Unavailable,
    /// A defect or any other failure (status 500).
    Internal,
}

/// Declares [`Code`] with the literal of each variant.
macro_rules! codes {
    ($($(#[$meta:meta])* $variant:ident => $literal:literal,)+) => {
        /// A code of a [`BusinessError`]: web-api.md Status mapping and Business-rule codes, the
        /// codes the business layer raises, plus `CSRF_REJECTED` (security.md, CSRF).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Code {
            $($(#[$meta])* $variant,)+
        }

        impl Code {
            /// Every code, in declaration order.
            pub const ALL: &[Code] = &[$(Code::$variant,)+];

            /// The literal of the code, as the problem details carry it (web-api.md W2).
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Code::$variant => $literal,)+
                }
            }
        }
    };
}

codes! {
    // Status mapping (web-api.md).
    /// A field rule refused by the business layer's validation, including `limit` above 200
    /// (web-api.md Status mapping, Pagination).
    ValidationFailed => "VALIDATION_FAILED",
    /// A photo over the decoder limits, `image::Limits` (FR-IDN-006): a refusal of the input,
    /// status 400 fixed by the code (web-api.md Status mapping; LA33).
    ImageTooLarge => "IMAGE_TOO_LARGE",
    /// A login callback without `code`, with an `error` parameter, with the pre-login cookie
    /// absent, undecryptable or expired, or with a `state` or `nonce` that does not match
    /// (security.md, OIDC login; status 400 by code, LA33).
    AuthLoginInvalid => "AUTH_LOGIN_INVALID",
    /// No token was presented (FR-AUTH-011).
    TokenMissing => "TOKEN_MISSING",
    /// The token is unknown (FR-AUTH-011).
    TokenInvalid => "TOKEN_INVALID",
    /// The token is expired (FR-AUTH-011, FR-AUTH-026).
    TokenExpired => "TOKEN_EXPIRED",
    /// The token is revoked (FR-AUTH-011).
    TokenRevoked => "TOKEN_REVOKED",
    /// The `DEVICE-ID` differs from the token's (FR-AUTH-010, FR-AUTH-011).
    DeviceMismatch => "DEVICE_MISMATCH",
    /// Insufficient level or role (security.md, Authorisation).
    Forbidden => "FORBIDDEN",
    /// The login of a deactivated user (FR-IDN-014; security.md, OIDC login; status 403 by
    /// code, LA33).
    IdnDeactivated => "IDN_DEACTIVATED",
    /// The synchronizer token of a state-changing WEBSITE request is missing or wrong
    /// (security.md, CSRF, step 2).
    CsrfRejected => "CSRF_REJECTED",
    /// An invalid authorization request of the CLI login, answered on the WEBSITE error page
    /// (security.md, Authorization request; status 400 by code, LA33).
    AuthRequestInvalid => "AUTH_REQUEST_INVALID",
    /// Token endpoint: a `client_id` other than `planner` (web-api.md, Token endpoint; 400).
    AuthClientInvalid => "AUTH_CLIENT_INVALID",
    /// Token endpoint: a login code unknown, already used, or bound to another `redirect_uri`,
    /// `token_kind` or `DEVICE-ID` (FR-AUTH-052; 400).
    AuthCodeInvalid => "AUTH_CODE_INVALID",
    /// Token endpoint: a login code displayed 10 minutes ago or more (FR-AUTH-052; 400).
    AuthCodeExpired => "AUTH_CODE_EXPIRED",
    /// Token endpoint: the `code_verifier` does not match the challenge (RFC 7636 §4.6; 400).
    AuthPkceMismatch => "AUTH_PKCE_MISMATCH",
    /// Token endpoint: a refresh credential unknown (FR-AUTH-040, FR-AUTH-070; 400).
    RefreshInvalid => "REFRESH_INVALID",
    /// Token endpoint: a replaced refresh credential, whose token is now revoked (FR-AUTH-053;
    /// 400).
    RefreshReused => "REFRESH_REUSED",
    /// Token endpoint: a refresh credential expired (FR-AUTH-026; 400).
    RefreshExpired => "REFRESH_EXPIRED",
    /// A project not visible to the caller, or an entity absent (web-api.md Status mapping).
    NotFound => "NOT_FOUND",
    /// A duplicate key with no code of its own (web-api.md Status mapping).
    Duplicate => "DUPLICATE",
    /// A row still referenced, with no code of its own (web-api.md Status mapping).
    InUse => "IN_USE",
    /// A referenced row missing (web-api.md Status mapping; status 422 by code, LA33).
    ReferenceNotFound => "REFERENCE_NOT_FOUND",
    /// Deadlock, snapshot conflict or lock wait timeout after the L4 retries.
    RetryExhausted => "RETRY_EXHAUSTED",
    /// No pool connection within 2 s (DA7).
    PoolExhausted => "POOL_EXHAUSTED",
    /// The Identity Provider unreachable, or its response invalid, during login, including at
    /// `GET /auth/login` (security.md, OIDC login; status 503 by code, LA33).
    AuthIdpUnavailable => "AUTH_IDP_UNAVAILABLE",
    /// An auto-increment counter exhausted (database-schema.md D2).
    IdSpaceExhausted => "ID_SPACE_EXHAUSTED",
    /// Any other failure: a defect, logged at ERROR (LA22).
    Internal => "INTERNAL",
    // Business-rule codes (web-api.md).
    /// BR-CLS-001 / FR-CLS-001.
    ClsOpenChildren => "CLS_OPEN_CHILDREN",
    /// BR-CLS-002 / FR-CLS-001.
    ClsBlockedByOpenIssue => "CLS_BLOCKED_BY_OPEN_ISSUE",
    /// FR-CLS-002.
    ClsParentClosed => "CLS_PARENT_CLOSED",
    /// FR-CLS-003.
    ClsBlocksClosedItem => "CLS_BLOCKS_CLOSED_ITEM",
    /// FR-CLS-004.
    ClsLinkToClosedItem => "CLS_LINK_TO_CLOSED_ITEM",
    /// FR-CLS-005.
    ClsNewParentClosed => "CLS_NEW_PARENT_CLOSED",
    /// FR-CLS-006.
    ClsReopenFrozen => "CLS_REOPEN_FROZEN",
    /// FR-CLS-007.
    ClsAlreadyClosed => "CLS_ALREADY_CLOSED",
    /// FR-CLS-008.
    ClsNotClosed => "CLS_NOT_CLOSED",
    /// FR-WI-010.
    WiKindImmutable => "WI_KIND_IMMUTABLE",
    /// FR-WI-016.
    WiParentNotAllowed => "WI_PARENT_NOT_ALLOWED",
    /// FR-WI-009.
    WiBlockerNotIssue => "WI_BLOCKER_NOT_ISSUE",
    /// FR-WI-009.
    WiSelfBlock => "WI_SELF_BLOCK",
    /// FR-WI-017 (link already present).
    WiLinkExists => "WI_LINK_EXISTS",
    /// FR-WI-023.
    WiBlockingCycle => "WI_BLOCKING_CYCLE",
    /// FR-WI-024.
    WiDeleteFrozen => "WI_DELETE_FROZEN",
    /// FR-SPR-007.
    SprInvalidTransition => "SPR_INVALID_TRANSITION",
    /// FR-SPR-008.
    SprAlreadyActive => "SPR_ALREADY_ACTIVE",
    /// FR-SPR-009.
    SprOpenItems => "SPR_OPEN_ITEMS",
    /// FR-SPR-011.
    SprKindNotAllowed => "SPR_KIND_NOT_ALLOWED",
    /// FR-SPR-016.
    SprNameTaken => "SPR_NAME_TAKEN",
    /// FR-SPR-020.
    SprAssignmentFrozen => "SPR_ASSIGNMENT_FROZEN",
    /// FR-SPR-021.
    SprHasItems => "SPR_HAS_ITEMS",
    /// FR-SPR-022.
    SprFrozen => "SPR_FROZEN",
    /// FR-SPR-023.
    SprDeleteClosed => "SPR_DELETE_CLOSED",
    /// FR-REL-005.
    RelOpenItems => "REL_OPEN_ITEMS",
    /// FR-REL-007.
    RelKindNotAllowed => "REL_KIND_NOT_ALLOWED",
    /// FR-REL-012.
    RelNameTaken => "REL_NAME_TAKEN",
    /// FR-REL-014.
    RelUnrelease => "REL_UNRELEASE",
    /// FR-REL-015.
    RelAssignmentFrozen => "REL_ASSIGNMENT_FROZEN",
    /// FR-REL-016.
    RelHasItems => "REL_HAS_ITEMS",
    /// FR-REL-018.
    RelDateInFuture => "REL_DATE_IN_FUTURE",
    /// FR-REL-019.
    RelFrozen => "REL_FROZEN",
    /// FR-REL-020.
    RelDeleteReleased => "REL_DELETE_RELEASED",
    /// FR-TAG-006.
    TagAlreadyApplied => "TAG_ALREADY_APPLIED",
    /// FR-TAG-007.
    TagDuplicate => "TAG_DUPLICATE",
    /// FR-KBN-020.
    KbnDuplicateColumn => "KBN_DUPLICATE_COLUMN",
    /// FR-KBN-022.
    KbnNameTaken => "KBN_NAME_TAKEN",
    /// FR-KBN-024.
    KbnTooManyColumns => "KBN_TOO_MANY_COLUMNS",
    /// FR-KBN-021 (position bound).
    KbnPositionExhausted => "KBN_POSITION_EXHAUSTED",
    /// FR-ACC-002 (already a member).
    AccAlreadyMember => "ACC_ALREADY_MEMBER",
    /// FR-ACC-014, FR-IDN-018 (deactivation of a last owner).
    AccLastOwner => "ACC_LAST_OWNER",
    /// FR-ACC-016, FR-IDN-020 (removal of administrator status from, or deactivation of, the
    /// last active administrator).
    AccLastAdmin => "ACC_LAST_ADMIN",
    /// FR-ACC-018.
    AccNoProfile => "ACC_NO_PROFILE",
    /// FR-ACC-022 (a role for a deactivated user).
    AccUserDeactivated => "ACC_USER_DEACTIVATED",
    /// FR-IDN-028.
    IdnAlreadyDeactivated => "IDN_ALREADY_DEACTIVATED",
    /// FR-IDN-029.
    IdnNotDeactivated => "IDN_NOT_DEACTIVATED",
    /// FR-AUTH-028.
    AuthAlreadyRevoked => "AUTH_ALREADY_REVOKED",
    /// FR-KBN-015 (board column page cursor).
    BoardCursorStale => "BOARD_CURSOR_STALE",
    /// FR-KBN-030 (omitted source column, card in two or more columns), with `columns`.
    KbnSourceAmbiguous => "KBN_SOURCE_AMBIGUOUS",
    /// FR-KBN-030 (omitted source column, card in no column of the board).
    KbnCardNotOnBoard => "KBN_CARD_NOT_ON_BOARD",
    /// FR-SPR-027 (bulk assignment or unassignment refused), with `failures`.
    SprBulkRefused => "SPR_BULK_REFUSED",
    /// FR-REL-024 (bulk assignment or unassignment refused), with `failures`.
    RelBulkRefused => "REL_BULK_REFUSED",
    /// FR-SPR-026: a `failures` code only (bulk unassignment of a Work Item not in the Sprint).
    SprNotAssigned => "SPR_NOT_ASSIGNED",
    /// FR-REL-023: a `failures` code only (bulk unassignment of a Work Item not in the
    /// Release).
    RelNotAssigned => "REL_NOT_ASSIGNED",
    /// FR-SPR-027, FR-REL-024: a `failures` code only (a `wiid` named more than once).
    Repeated => "REPEATED",
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `code` of a field error: exactly the closed set of web-api.md Field-error codes
/// (U, 2026-12-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldCode {
    /// A required value is missing, or text is empty after trimming.
    Required,
    /// Longer than the type's maximum (code points, or bytes for `LongText`); a photo file over
    /// 2 MiB.
    TooLong,
    /// A search term shorter than 2 code points after trimming (FR-ACC-020, FR-ACC-021).
    TooShort,
    /// Not of the form the type requires (character set, pattern, colour, e-mail, date or
    /// date-time format).
    Malformed,
    /// A number or position outside the allowed range, including `limit` above 200 (W3).
    OutOfRange,
    /// An end date earlier than its start date (FR-SPR-017).
    EndBeforeStart,
    /// An entry given twice in a list (FR-ACC-015, FR-KBN-025).
    Repeated,
    /// A column order that is not a permutation of the board's tag columns (FR-KBN-023).
    NotAPermutation,
    /// A reorder names a card that is not in the column (FR-KBN-025).
    NotInColumn,
    /// The field cannot be set by this operation: `releaseddt` in a Release `POST` (DM6) or
    /// `PATCH` (FR-REL-013) (web-api.md Resource map, Releases).
    NotSettable,
}

impl FieldCode {
    /// Every field-error code, in declaration order.
    pub const ALL: &[FieldCode] = &[
        FieldCode::Required,
        FieldCode::TooLong,
        FieldCode::TooShort,
        FieldCode::Malformed,
        FieldCode::OutOfRange,
        FieldCode::EndBeforeStart,
        FieldCode::Repeated,
        FieldCode::NotAPermutation,
        FieldCode::NotInColumn,
        FieldCode::NotSettable,
    ];

    /// The literal of the code, as the `errors` entries carry it (web-api.md Errors).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Required => "REQUIRED",
            Self::TooLong => "TOO_LONG",
            Self::TooShort => "TOO_SHORT",
            Self::Malformed => "MALFORMED",
            Self::OutOfRange => "OUT_OF_RANGE",
            Self::EndBeforeStart => "END_BEFORE_START",
            Self::Repeated => "REPEATED",
            Self::NotAPermutation => "NOT_A_PERMUTATION",
            Self::NotInColumn => "NOT_IN_COLUMN",
            Self::NotSettable => "NOT_SETTABLE",
        }
    }
}

impl fmt::Display for FieldCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One refused field of a `VALIDATION_FAILED` error: `{field, code, requirement}`, and
/// `value` where the requirement says the refusal names the value (web-api.md Errors,
/// Field-error codes; FR-VIEW-030).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// The refused input member, by its functional name (for example `title`, `limit`).
    pub field: Cow<'static, str>,
    /// The field-error code.
    pub code: FieldCode,
    /// Always set: the requirement of the field's rule, FR-PLT-006 for a value empty after
    /// trimming, or W3 for `limit` (web-api.md Field-error codes).
    pub requirement: &'static str,
    /// The refused input as given, where the requirement names it (FR-VIEW-030).
    pub value: Option<String>,
}

impl FieldError {
    /// A field error on `field`.
    #[must_use]
    pub fn new(
        field: impl Into<Cow<'static, str>>,
        code: FieldCode,
        requirement: &'static str,
    ) -> Self {
        Self {
            field: field.into(),
            code,
            requirement,
            value: None,
        }
    }

    /// The same error naming the refused `value` (FR-VIEW-030).
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }
}

/// One failing Work Item of a refused bulk assignment: its `wiid` as given, the first failing
/// reason and its requirement (web-api.md Bulk assignment; business-outputs.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkFailure {
    /// The raw input: a `NOT_FOUND` or `REPEATED` item may not be a valid Work Item id.
    pub wiid: u32,
    /// The reason.
    pub code: Code,
    /// The requirement of the reason.
    pub requirement: &'static str,
}

/// The extension member of a refusal beyond the W2 members (web-api.md Errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorExtension {
    /// `failures` of `SPR_BULK_REFUSED` and `REL_BULK_REFUSED`, in first-occurrence order.
    Failures(Vec<BulkFailure>),
    /// `columns` of `KBN_SOURCE_AMBIGUOUS`: the columns holding the card, in board order.
    Columns(Vec<BoardColumnSummary>),
}

/// The error of every business operation (LA13).
///
/// Field errors exist only on a `VALIDATION_FAILED` error of kind [`ErrorKind::Validation`],
/// built by [`BusinessError::validation`]; every other error carries none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessError {
    kind: ErrorKind,
    code: Code,
    requirement: Option<&'static str>,
    detail: String,
    errors: Vec<FieldError>,
    extension: Option<Box<ErrorExtension>>,
}

impl BusinessError {
    /// An error of `kind` with `code` and `detail`, one human sentence (web-api.md Errors),
    /// without requirement or field errors.
    #[must_use]
    pub fn new(kind: ErrorKind, code: Code, detail: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            requirement: None,
            detail: detail.into(),
            errors: Vec::new(),
            extension: None,
        }
    }

    /// A `VALIDATION_FAILED` error of kind [`ErrorKind::Validation`] with its refused fields
    /// (LA22; web-api.md Errors).
    #[must_use]
    pub fn validation(detail: impl Into<String>, errors: Vec<FieldError>) -> Self {
        Self {
            kind: ErrorKind::Validation,
            code: Code::ValidationFailed,
            requirement: None,
            detail: detail.into(),
            errors,
            extension: None,
        }
    }

    /// The same error carrying the extension member `extension` (web-api.md Errors).
    #[must_use]
    pub fn with_extension(mut self, extension: ErrorExtension) -> Self {
        self.extension = Some(Box::new(extension));
        self
    }

    /// The same error carrying `requirement`, the ID the refusal enforces (web-api.md W2).
    #[must_use]
    pub fn with_requirement(mut self, requirement: &'static str) -> Self {
        self.requirement = Some(requirement);
        self
    }

    /// The kind, from which the status derives where the `code` fixes none (LA33).
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The stable, machine-readable code (web-api.md W2).
    #[must_use]
    pub const fn code(&self) -> Code {
        self.code
    }

    /// The requirement the refusal enforces, when one applies (web-api.md W2).
    #[must_use]
    pub const fn requirement(&self) -> Option<&'static str> {
        self.requirement
    }

    /// One human sentence (web-api.md Errors).
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The refused fields of a `VALIDATION_FAILED` error; empty otherwise.
    #[must_use]
    pub fn errors(&self) -> &[FieldError] {
        &self.errors
    }

    /// The extension member, when the refusal carries one (web-api.md Errors).
    #[must_use]
    pub fn extension(&self) -> Option<&ErrorExtension> {
        self.extension.as_deref()
    }
}

impl fmt::Display for BusinessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)?;
        if let Some(requirement) = self.requirement {
            write!(f, " ({requirement})")?;
        }
        write!(f, ": {}", self.detail)
    }
}

impl Error for BusinessError {}
