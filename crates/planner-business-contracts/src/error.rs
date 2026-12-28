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

use planner_domain::enums::{Role, WorkItemKind};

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
    /// Insufficient level or role (security.md, Authorisation); with requirement FR-ACC-024,
    /// `caller_role` and `required_role` when the caller's project role decides (W18).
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
    /// A project absent or not active, or an entity absent (web-api.md Status mapping); with
    /// requirement FR-ACC-023 and `user_id` for a membership operation naming no user.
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
    /// BR-CLS-001 (FR-CLS-001), with `open_children`.
    ClsOpenChildren => "CLS_OPEN_CHILDREN",
    /// BR-CLS-002 (FR-CLS-001), with `blocking_issues`.
    ClsBlockedByOpenIssue => "CLS_BLOCKED_BY_OPEN_ISSUE",
    /// FR-CLS-002, with `parent`.
    ClsParentClosed => "CLS_PARENT_CLOSED",
    /// FR-CLS-003, with `closed_items`.
    ClsBlocksClosedItem => "CLS_BLOCKS_CLOSED_ITEM",
    /// FR-CLS-004.
    ClsLinkToClosedItem => "CLS_LINK_TO_CLOSED_ITEM",
    /// FR-CLS-005, with `parent`.
    ClsNewParentClosed => "CLS_NEW_PARENT_CLOSED",
    /// FR-CLS-006, with `closed_sprint` and `released_release`.
    ClsReopenFrozen => "CLS_REOPEN_FROZEN",
    /// FR-CLS-007.
    ClsAlreadyClosed => "CLS_ALREADY_CLOSED",
    /// FR-CLS-008.
    ClsNotClosed => "CLS_NOT_CLOSED",
    /// FR-WI-010.
    WiKindImmutable => "WI_KIND_IMMUTABLE",
    /// FR-WI-016, with `child_kind` and `allowed_parent_kinds`.
    WiParentNotAllowed => "WI_PARENT_NOT_ALLOWED",
    /// FR-WI-009.
    WiBlockerNotIssue => "WI_BLOCKER_NOT_ISSUE",
    /// FR-WI-009.
    WiSelfBlock => "WI_SELF_BLOCK",
    /// FR-WI-017 (link already present).
    WiLinkExists => "WI_LINK_EXISTS",
    /// FR-WI-023.
    WiBlockingCycle => "WI_BLOCKING_CYCLE",
    /// FR-WI-024, with `closed_sprint` and `released_release`.
    WiDeleteFrozen => "WI_DELETE_FROZEN",
    /// FR-WI-030 (an assignee without the `owner` or `member` role in the project, or
    /// deactivated), with `user_id` (web-api.md Work Item assignee).
    WiAssigneeIneligible => "WI_ASSIGNEE_INELIGIBLE",
    /// FR-SPR-007.
    SprInvalidTransition => "SPR_INVALID_TRANSITION",
    /// FR-SPR-008, with `active_sprint` when the service raises it.
    SprAlreadyActive => "SPR_ALREADY_ACTIVE",
    /// FR-SPR-009, with `open_items`.
    SprOpenItems => "SPR_OPEN_ITEMS",
    /// FR-SPR-011.
    SprKindNotAllowed => "SPR_KIND_NOT_ALLOWED",
    /// FR-SPR-016.
    SprNameTaken => "SPR_NAME_TAKEN",
    /// FR-SPR-020, with `closed_sprint`.
    SprAssignmentFrozen => "SPR_ASSIGNMENT_FROZEN",
    /// FR-SPR-021, with `assigned_items` when the service raises it.
    SprHasItems => "SPR_HAS_ITEMS",
    /// FR-SPR-022.
    SprFrozen => "SPR_FROZEN",
    /// FR-SPR-023.
    SprDeleteClosed => "SPR_DELETE_CLOSED",
    /// FR-REL-005, with `open_items`.
    RelOpenItems => "REL_OPEN_ITEMS",
    /// FR-REL-007.
    RelKindNotAllowed => "REL_KIND_NOT_ALLOWED",
    /// FR-REL-012.
    RelNameTaken => "REL_NAME_TAKEN",
    /// FR-REL-014.
    RelUnrelease => "REL_UNRELEASE",
    /// FR-REL-015, with `released_release`.
    RelAssignmentFrozen => "REL_ASSIGNMENT_FROZEN",
    /// FR-REL-016, with `assigned_items` when the service raises it.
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
    /// Two tags of one `name` on a Work Item (BR-TAG-003): named by a creation or a bulk edit,
    /// FR-TAG-017, with `conflicting_tags`; or the result of a changed tag `name`, FR-TAG-018,
    /// with `conflicting_items`.
    TagNameConflict => "TAG_NAME_CONFLICT",
    /// FR-KBN-020.
    KbnDuplicateColumn => "KBN_DUPLICATE_COLUMN",
    /// FR-KBN-022.
    KbnNameTaken => "KBN_NAME_TAKEN",
    /// FR-KBN-024.
    KbnTooManyColumns => "KBN_TOO_MANY_COLUMNS",
    /// FR-KBN-068 (a change of the name or of the tag columns of a board that changed since the
    /// configuration the request started from).
    KbnBoardChanged => "KBN_BOARD_CHANGED",
    /// FR-KBN-021 (position bound).
    KbnPositionExhausted => "KBN_POSITION_EXHAUSTED",
    /// FR-ACC-025, FR-ACC-002 (already a member), with `current_role` when the service raises
    /// it.
    AccAlreadyMember => "ACC_ALREADY_MEMBER",
    /// FR-ACC-014, FR-IDN-018 (deactivation of a last owner).
    AccLastOwner => "ACC_LAST_OWNER",
    /// FR-ACC-016, FR-IDN-020 (removal of administrator status from, or deactivation of, the
    /// last active administrator).
    AccLastAdmin => "ACC_LAST_ADMIN",
    /// FR-ACC-018, on the owners of a project creation only (FR-ACC-015); a membership
    /// operation naming no user is `NOT_FOUND`, FR-ACC-023.
    AccNoProfile => "ACC_NO_PROFILE",
    /// FR-ACC-022 (a role for a deactivated user).
    AccUserDeactivated => "ACC_USER_DEACTIVATED",
    /// FR-CLI-020 (an `email` that matches more than one active user), with
    /// `matching_users` (web-api.md Member designation).
    AccUserAmbiguous => "ACC_USER_AMBIGUOUS",
    /// FR-IDN-032 (the photo of a user who has no photo; status 404 by code, LA33).
    IdnNoPhoto => "IDN_NO_PHOTO",
    /// FR-IDN-028.
    IdnAlreadyDeactivated => "IDN_ALREADY_DEACTIVATED",
    /// FR-IDN-029.
    IdnNotDeactivated => "IDN_NOT_DEACTIVATED",
    /// FR-AUTH-028.
    AuthAlreadyRevoked => "AUTH_ALREADY_REVOKED",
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
    /// A number or position outside the allowed range, including a `limit` outside 1–200 and a
    /// negative `offset` (FR-PLT-024).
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
    /// `PATCH` (FR-REL-013) (web-api.md Resource map, Releases); `wip_limit` on `open` or
    /// `closed` (FR-KBN-036).
    NotSettable,
    /// A filter key that names no field of the view (FR-VIEW-036, FR-VIEW-042).
    UnknownField,
    /// A filter operator, or a special value, the field does not take with it (FR-VIEW-036,
    /// FR-VIEW-039).
    OperatorNotAllowed,
    /// More than one value where the filter allows one (FR-VIEW-038, FR-VIEW-041,
    /// FR-VIEW-042).
    SingleValue,
    /// More filter tokens or values than allowed, with `limit` (FR-VIEW-044).
    LimitExceeded,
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
        FieldCode::UnknownField,
        FieldCode::OperatorNotAllowed,
        FieldCode::SingleValue,
        FieldCode::LimitExceeded,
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
            Self::UnknownField => "UNKNOWN_FIELD",
            Self::OperatorNotAllowed => "OPERATOR_NOT_ALLOWED",
            Self::SingleValue => "SINGLE_VALUE",
            Self::LimitExceeded => "LIMIT_EXCEEDED",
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
    /// trimming, or FR-PLT-024 for `limit` and `offset` (web-api.md Field-error codes).
    pub requirement: &'static str,
    /// The refused input as given, where the requirement names it (FR-VIEW-030, FR-PLT-024).
    pub value: Option<String>,
    /// The Work Items a `NOT_IN_COLUMN` entry names, ascending, without repeats (FR-KBN-025,
    /// FR-KBN-031; web-api.md Errors, `work_items`).
    pub work_items: Option<Vec<u32>>,
    /// The cards a `REPEATED` entry of a reorder names more than once, ascending (FR-KBN-025;
    /// web-api.md Errors, `duplicates`).
    pub duplicates: Option<Vec<u32>>,
    /// The limit a `LIMIT_EXCEEDED` entry of the filter exceeds: 20 tokens or 50 values
    /// (FR-VIEW-044; web-api.md Errors, `limit`).
    pub limit: Option<u32>,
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
            work_items: None,
            duplicates: None,
            limit: None,
        }
    }

    /// The same error naming the refused `value` (FR-VIEW-030).
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// The same error naming the Work Items `ids`, ascending and without repeats whatever the
    /// order given (`work_items`, FR-KBN-025, FR-KBN-031).
    #[must_use]
    pub fn with_work_items(mut self, ids: impl IntoIterator<Item = u32>) -> Self {
        self.work_items = Some(ascending(ids));
        self
    }

    /// The same error naming the `limit` exceeded (`limit`, FR-VIEW-044).
    #[must_use]
    pub const fn with_limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// The same error naming the cards `ids` given more than once, ascending and without
    /// repeats (`duplicates`, FR-KBN-025).
    #[must_use]
    pub fn with_duplicates(mut self, ids: impl IntoIterator<Item = u32>) -> Self {
        self.duplicates = Some(ascending(ids));
        self
    }
}

/// `ids` in ascending order, without repeats.
fn ascending(ids: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut ids: Vec<u32> = ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    ids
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
    /// On a `SPR_ASSIGNMENT_FROZEN` or `REL_ASSIGNMENT_FROZEN` entry, the id of the Work Item's
    /// current Sprint (Release) when it is closed (released) and the item would be moved or
    /// removed out of it; `None` for an assignment to a closed (released) target, and on every
    /// other entry. Carried as `closed_sprint` / `released_release` on the frozen entries only
    /// (web-api.md Bulk assignment; FR-SPR-020, FR-REL-015).
    pub frozen_source: Option<u32>,
}

/// The extension member of a refusal beyond the W2 members (web-api.md Errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorExtension {
    /// `failures` of `SPR_BULK_REFUSED` and `REL_BULK_REFUSED`, in first-occurrence order.
    Failures(Vec<BulkFailure>),
    /// `columns` of `KBN_SOURCE_AMBIGUOUS`: the columns holding the card, in board order.
    Columns(Vec<BoardColumnSummary>),
    /// `child_kind` and `allowed_parent_kinds` of `WI_PARENT_NOT_ALLOWED` (FR-WI-016): the
    /// child's kind and the kinds BR-WI-014 allows as its parent, in FR-WI-001 order; empty for
    /// a kind that never has a parent (BR-WI-016).
    ParentNotAllowed {
        /// The child's kind.
        child_kind: WorkItemKind,
        /// The kinds allowed as its parent.
        allowed_parent_kinds: Vec<WorkItemKind>,
    },
    /// `open_children` of `CLS_OPEN_CHILDREN` (FR-CLS-001): the ids of every open child,
    /// ascending.
    OpenChildren(Vec<u32>),
    /// `blocking_issues` of `CLS_BLOCKED_BY_OPEN_ISSUE` (FR-CLS-001): the ids of every open
    /// Issue that blocks the Work Item, ascending.
    BlockingIssues(Vec<u32>),
    /// `matching_users` of `ACC_USER_AMBIGUOUS` (FR-CLI-020): the user ids of every active user
    /// whose `email` matches, ascending.
    MatchingUsers(Vec<u32>),
    /// `open_items` of `SPR_OPEN_ITEMS` and `REL_OPEN_ITEMS` (FR-SPR-009, FR-REL-005): the ids
    /// of every open Work Item assigned to the Sprint or Release, ascending.
    OpenItems(Vec<u32>),
    /// `active_sprint` of `SPR_ALREADY_ACTIVE` (FR-SPR-008): the id of the active Sprint.
    ActiveSprint(u32),
    /// `parent` of `CLS_PARENT_CLOSED` (FR-CLS-002) and `CLS_NEW_PARENT_CLOSED` (FR-CLS-005):
    /// the id of the closed parent, of the Work Item created or reopened, or given as the new
    /// parent.
    Parent(u32),
    /// `closed_items` of `CLS_BLOCKS_CLOSED_ITEM` (FR-CLS-003): the ids of every closed Work
    /// Item the Issue blocks, ascending.
    ClosedItems(Vec<u32>),
    /// `closed_sprint` and `released_release` of `CLS_REOPEN_FROZEN` (FR-CLS-006) and
    /// `WI_DELETE_FROZEN` (FR-WI-024): both always present, `None` for the one that does not
    /// apply.
    Frozen {
        /// The id of the Work Item's Sprint when it is closed.
        closed_sprint: Option<u32>,
        /// The id of the Work Item's Release when it is released.
        released_release: Option<u32>,
    },
    /// `closed_sprint` of `SPR_ASSIGNMENT_FROZEN` (FR-SPR-020): the id of the Work Item's
    /// current Sprint when it is closed (a removal, or a move out of it); `None` for an
    /// assignment to a closed Sprint from a Sprint that is not closed or from none.
    ClosedSprint(Option<u32>),
    /// `released_release` of `REL_ASSIGNMENT_FROZEN` (FR-REL-015), as [`Self::ClosedSprint`]
    /// for the Work Item's current Release when it is released.
    ReleasedRelease(Option<u32>),
    /// `assigned_items` of `SPR_HAS_ITEMS` and `REL_HAS_ITEMS` (FR-SPR-021, FR-REL-016): the ids
    /// of every Work Item assigned to the Sprint or Release, open and closed, ascending.
    AssignedItems(Vec<u32>),
    /// `current_role` of `ACC_ALREADY_MEMBER` (FR-ACC-025): the role the user already holds in
    /// the project.
    CurrentRole(Role),
    /// `caller_role` and `required_role` of `FORBIDDEN` with requirement FR-ACC-024 (W18).
    RoleRefusal {
        /// The caller's role in the project; `None` when the caller holds none.
        caller_role: Option<Role>,
        /// The least role, in the order `viewer`, `member`, `owner`, that permits the
        /// operation on the object.
        required_role: Role,
    },
    /// `user_id` of `NOT_FOUND` with requirement FR-ACC-023: the user id given, which
    /// designates no user.
    UserId(u32),
    /// `filter_value` of `NOT_FOUND` with requirement FR-VIEW-045: the filter field and the
    /// value as given, which designates no entity of that kind.
    FilterValue {
        /// The field: `assignee`, `tag`, `sprint`, `release` or `parent`.
        field: &'static str,
        /// The value as given.
        value: String,
    },
    /// The field of a bulk edit whose value names no tag, Sprint, Release or Work Item of the
    /// project, on `REFERENCE_NOT_FOUND` with requirement FR-VIEW-102. WEBSITE only: no problem
    /// member.
    MissingReference {
        /// The field: `add_tags`, `remove_tags`, `sprint`, `release` or `parent`.
        field: &'static str,
    },
    /// `missing_tags` of `NOT_FOUND` with requirement FR-TAG-021, or FR-WI-039 for a creation: the
    /// tags given, by id or by written form, that the project does not have, as given and in the
    /// order given, without repeats.
    MissingTags(Vec<String>),
    /// `conflicting_tags` of `TAG_NAME_CONFLICT` with requirement FR-TAG-017: the written form of
    /// every tag to apply that has the `name` of another one, in byte order.
    ConflictingTags(Vec<String>),
    /// `conflicting_items` of `TAG_NAME_CONFLICT` with requirement FR-TAG-018: the ids of every
    /// Work Item, open or closed, that would have two tags of the new `name`, ascending.
    ConflictingItems(Vec<u32>),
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
