//! The catalogue of field-error messages of the WEBSITE error fragment (architecture.md Error
//! display, Field messages; web-api.md WEBSITE routes, Refusals).
//!
//! `BusinessError` and the `/api/v1` problem details carry no message member: for a
//! `VALIDATION_FAILED` refusal the presentation layer derives the text of each refused field
//! from the field error's `code`, `field` and `requirement` through this catalogue. Lookup order:
//! (`code`, `field`, `requirement`), then (`code`, `field`), then (`code`). Every code of the
//! closed set of web-api.md Field-error codes has a generic entry; an unknown code reads
//! [`UNKNOWN_CODE`] (A18).

use std::borrow::Cow;
use std::sync::LazyLock;

use planner_business_contracts::dto::{
    MAX_BULK_ITEMS, MAX_PAGE_LIMIT, MAX_PHOTO_BYTES, MIN_SEARCH_CHARS,
};
use planner_domain::entities::MAX_TAG_COLUMNS;
use planner_domain::time::UtcDate;
use planner_domain::values::{
    CliDeviceId, Email, LONG_TEXT_MAX_BYTES, Name64, Name200, ProjectName, TagName, TagValue,
    Title, WipLimit,
};

/// The message of a field error whose `code` is not in the closed set (A18).
pub const UNKNOWN_CODE: &str = "This value was refused.";

/// One catalogue entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldMessage {
    /// The field error's `code` (web-api.md Errors).
    code: &'static str,
    /// The refused field; `None` for the generic entry of `code`.
    field: Option<&'static str>,
    /// The field error's `requirement`; `None` matches any requirement.
    requirement: Option<&'static str>,
    /// The message shown.
    text: Cow<'static, str>,
}

/// An entry for `code` on any field.
fn generic(code: &'static str, text: impl Into<Cow<'static, str>>) -> FieldMessage {
    FieldMessage {
        code,
        field: None,
        requirement: None,
        text: text.into(),
    }
}

/// An entry for `code` on `field`, whatever the requirement.
fn on(code: &'static str, field: &'static str, text: impl Into<Cow<'static, str>>) -> FieldMessage {
    FieldMessage {
        code,
        field: Some(field),
        requirement: None,
        text: text.into(),
    }
}

/// An entry for `code` on `field` citing `requirement`.
fn cited(
    code: &'static str,
    field: &'static str,
    requirement: &'static str,
    text: impl Into<Cow<'static, str>>,
) -> FieldMessage {
    FieldMessage {
        code,
        field: Some(field),
        requirement: Some(requirement),
        text: text.into(),
    }
}

const DATE: &str = "Enter a date as YYYY-MM-DD.";
const FROM_LIST: &str = "Choose a value from the list.";
const WORK_ITEM_ID: &str = "Enter a Work Item id (a whole number above 0).";
const PAGE_START: &str = "Enter a whole number of at least 0.";
const COLUMN_ID: &str = "Enter a column id (a whole number above 0).";
const DROP_POSITION: &str = "The drop position is incomplete.";

/// "Use at most `limit` characters."
fn at_most(limit: usize) -> String {
    format!("Use at most {limit} characters.")
}

/// `number` with a comma between its groups of three digits.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The rows of architecture.md Field messages, one entry per field and requirement. A limit in a
/// text is that of the business layer.
static FIELD_MESSAGES: LazyLock<Vec<FieldMessage>> = LazyLock::new(field_messages);

/// [`FIELD_MESSAGES`], built once.
#[allow(clippy::too_many_lines, reason = "one table, one row per message")]
fn field_messages() -> Vec<FieldMessage> {
    let page_limit = format!("Enter a whole number from 1 to {MAX_PAGE_LIMIT}.");
    let wip_limit = format!(
        "Enter a whole number from 1 to {}.",
        grouped(usize::from(WipLimit::MAX))
    );
    let device_id = format!("Enter exactly {} letters or digits.", CliDeviceId::LEN);
    let long_text = format!(
        "The text is too long: the limit is {} bytes.",
        grouped(LONG_TEXT_MAX_BYTES)
    );
    let tag_text = format!(
        "Use 1 to {} characters: lower-case letters, digits, _ or -.",
        TagName::MAX
    );
    let dates = format!(
        "Enter a date from {} to {}.",
        UtcDate::MIN.format(),
        UtcDate::MAX.format()
    );
    vec![
        generic("REQUIRED", "Enter a value."),
        on("REQUIRED", "kind", "Choose a kind."),
        on("REQUIRED", "role", "Choose a role."),
        on("REQUIRED", "user", "Choose a user."),
        on("REQUIRED", "owners", "Choose at least one owner."),
        on("REQUIRED", "tags", "Choose a tag."),
        on("REQUIRED", "wiids", "Select at least one Work Item."),
        on("REQUIRED", "changes", "Choose at least one change."),
        on("REQUIRED", "anchor", DROP_POSITION),
        on("REQUIRED", "place", DROP_POSITION),
        generic("TOO_LONG", "The value is too long."),
        on("TOO_LONG", "title", at_most(Title::MAX)),
        cited("TOO_LONG", "name", "FR-SPR-024", at_most(Name200::MAX)),
        cited("TOO_LONG", "name", "FR-REL-021", at_most(Name200::MAX)),
        cited("TOO_LONG", "name", "FR-KBN-022", at_most(Name200::MAX)),
        on("TOO_LONG", "displayname", at_most(Name200::MAX)),
        cited("TOO_LONG", "name", "FR-IDN-022", at_most(Name64::MAX)),
        on("TOO_LONG", "email", at_most(Email::MAX)),
        cited("TOO_LONG", "name", "FR-TAG-014", at_most(TagName::MAX)),
        cited("TOO_LONG", "value", "FR-TAG-014", at_most(TagValue::MAX)),
        cited("TOO_LONG", "name", "FR-PRJ-005", at_most(ProjectName::MAX)),
        on("TOO_LONG", "deviceid", device_id.clone()),
        on("TOO_LONG", "desc", long_text.clone()),
        on("TOO_LONG", "goal", long_text.clone()),
        on("TOO_LONG", "text", long_text.clone()),
        on(
            "TOO_LONG",
            "photo",
            format!("Choose a file of at most {} MiB.", MAX_PHOTO_BYTES >> 20),
        ),
        generic(
            "TOO_SHORT",
            format!("Enter at least {MIN_SEARCH_CHARS} characters."),
        ),
        generic("MALFORMED", "Check the format of this value."),
        cited("MALFORMED", "name", "FR-TAG-012", tag_text.clone()),
        cited("MALFORMED", "name", "FR-TAG-014", tag_text.clone()),
        cited("MALFORMED", "value", "FR-TAG-012", tag_text.clone()),
        cited("MALFORMED", "value", "FR-TAG-014", tag_text.clone()),
        cited(
            "MALFORMED",
            "name",
            "FR-PRJ-005",
            format!(
                "Start with a lower-case letter, then use up to {} lower-case letters, digits or _.",
                ProjectName::MAX - 1
            ),
        ),
        on("MALFORMED", "deviceid", device_id.clone()),
        on("MALFORMED", "email", "Enter a valid e-mail address."),
        on("MALFORMED", "color", "Choose a colour."),
        on("MALFORMED", "planstart", DATE),
        on("MALFORMED", "planend", DATE),
        on("MALFORMED", "startdt", DATE),
        on("MALFORMED", "enddt", DATE),
        on("MALFORMED", "plandt", DATE),
        on("MALFORMED", "releaseddt", DATE),
        on(
            "MALFORMED",
            "starteddt",
            "Enter a UTC date and time as YYYY-MM-DDTHH:MM:SS.",
        ),
        on("MALFORMED", "kind", FROM_LIST),
        on("MALFORMED", "role", FROM_LIST),
        on("MALFORMED", "order", FROM_LIST),
        on("MALFORMED", "place", FROM_LIST),
        on("MALFORMED", "sprint", FROM_LIST),
        on("MALFORMED", "release", FROM_LIST),
        on("MALFORMED", "user", FROM_LIST),
        on("MALFORMED", "owners", FROM_LIST),
        on("MALFORMED", "tags", FROM_LIST),
        on("MALFORMED", "assignee", FROM_LIST),
        on("MALFORMED", "state", FROM_LIST),
        on("MALFORMED", "add_tags", FROM_LIST),
        on("MALFORMED", "remove_tags", FROM_LIST),
        on("MALFORMED", "parent", WORK_ITEM_ID),
        on("MALFORMED", "wiid", WORK_ITEM_ID),
        on("MALFORMED", "anchor", WORK_ITEM_ID),
        cited("MALFORMED", "anchor", "FR-KBN-070", COLUMN_ID),
        on("MALFORMED", "from", COLUMN_ID),
        on("MALFORMED", "to", COLUMN_ID),
        on("MALFORMED", "limit", page_limit.clone()),
        on("MALFORMED", "offset", PAGE_START),
        generic("OUT_OF_RANGE", "The value is outside the allowed range."),
        on("OUT_OF_RANGE", "limit", page_limit.clone()),
        on("OUT_OF_RANGE", "offset", PAGE_START),
        on(
            "OUT_OF_RANGE",
            "tags",
            "A column position is outside the board.",
        ),
        on("OUT_OF_RANGE", "planstart", dates.clone()),
        on("OUT_OF_RANGE", "planend", dates.clone()),
        on("OUT_OF_RANGE", "starteddt", dates.clone()),
        on("OUT_OF_RANGE", "startdt", dates.clone()),
        on("OUT_OF_RANGE", "enddt", dates.clone()),
        on("OUT_OF_RANGE", "plandt", dates.clone()),
        on("OUT_OF_RANGE", "releaseddt", dates),
        generic(
            "END_BEFORE_START",
            "The end date must be on or after the start date.",
        ),
        generic("REPEATED", "An entry is given more than once."),
        on("REPEATED", "owners", "An owner is chosen more than once."),
        on("REPEATED", "wiid", "A card is named more than once."),
        on("REPEATED", "wiids", "A Work Item is given more than once."),
        generic(
            "NOT_A_PERMUTATION",
            "Name each tag column of the board exactly once.",
        ),
        generic("NOT_IN_COLUMN", "A card named is not in this column."),
        generic("NOT_SETTABLE", "This value cannot be set here."),
        on(
            "NOT_SETTABLE",
            "releaseddt",
            "The release date is set only by releasing the Release.",
        ),
        on(
            "NOT_SETTABLE",
            "wip_limit",
            "Only a tag column can have a WIP limit.",
        ),
        on("MALFORMED", "wip_limit", wip_limit.clone()),
        on("OUT_OF_RANGE", "wip_limit", wip_limit.clone()),
        generic("UNKNOWN_FIELD", "This filter field does not exist here."),
        generic(
            "OPERATOR_NOT_ALLOWED",
            "This filter does not take that operator or value.",
        ),
        generic("SINGLE_VALUE", "This filter takes one value only."),
        generic(
            "LIMIT_EXCEEDED",
            "The filter has too many conditions or values.",
        ),
        on(
            "LIMIT_EXCEEDED",
            "wiids",
            format!("A bulk edit takes at most {MAX_BULK_ITEMS} Work Items. Select fewer."),
        ),
    ]
}

/// The message of a field error with `code` on `field` citing `requirement` (A18 lookup
/// order); [`UNKNOWN_CODE`] when the catalogue has no entry for `code`.
#[must_use]
pub fn field_message(code: &str, field: &str, requirement: Option<&str>) -> &'static str {
    lookup(&FIELD_MESSAGES, code, field, requirement).unwrap_or(UNKNOWN_CODE)
}

/// [`field_message`] over `entries`, `None` without an entry for `code`.
fn lookup<'m>(
    entries: &'m [FieldMessage],
    code: &str,
    field: &str,
    requirement: Option<&str>,
) -> Option<&'m str> {
    let find = |field: Option<&str>, requirement: Option<&str>| {
        entries
            .iter()
            .find(|e| e.code == code && e.field == field && e.requirement == requirement)
            .map(|e| e.text.as_ref())
    };
    requirement
        .and_then(|requirement| find(Some(field), Some(requirement)))
        .or_else(|| find(Some(field), None))
        .or_else(|| find(None, None))
}

// ---------------------------------------------------------------------------------------------
// Error headings and messages (architecture.md Error messages, Business-rule messages)

/// The heading of the alert of a refusal with `code` and `status`: the first matching row of
/// architecture.md Error messages, Headings (code first, then status).
#[must_use]
pub fn error_heading(code: &str, status: u16) -> &'static str {
    match code {
        "VALIDATION_FAILED" | "IMAGE_TOO_LARGE" => return "Check your input",
        "AUTH_LOGIN_INVALID" | "AUTH_IDP_UNAVAILABLE" => return "Sign-in failed",
        "IDN_DEACTIVATED" => return "Account deactivated",
        "CSRF_REJECTED" => return "Page out of date",
        "RETRY_EXHAUSTED" | "POOL_EXHAUSTED" => return "Server busy",
        "REQUEST_TIMEOUT" | "PROCESSING_TIMEOUT" => return "Timed out",
        _ => {}
    }
    match status {
        400 => "Request not understood",
        403 => "Not allowed",
        404 => "Not found",
        409 | 422 => "Could not make this change",
        413 => "Too large",
        429 => "Too many requests",
        500.. => "Something went wrong",
        _ => "Request refused",
    }
}

/// The message of the `INTERNAL` code, also the fallback of every 5xx (architecture.md Error
/// messages).
const INTERNAL_MESSAGE: &str = "Something went wrong on the server. Try again; if it happens again, give the request id to an administrator.";

/// The fallback message of a 4xx code without an entry (architecture.md Error messages).
pub const FALLBACK_4XX: &str = "The request was refused.";

/// The message of the generic codes and of every business-rule code: (`code`, `requirement`,
/// text); a row with a requirement applies to that requirement (architecture.md Error
/// messages, Business-rule messages).
const FIXED_MESSAGES: &[ErrorMessage<&str>] = &[
    // Generic codes.
    (
        "VALIDATION_FAILED",
        None,
        "Some values were not accepted. Correct them and try again.",
    ),
    (
        "INVALID_REQUEST",
        None,
        "The request could not be read. Reload the page and try again.",
    ),
    (
        "IMAGE_TOO_LARGE",
        None,
        "The image is too large to process. Choose a smaller image.",
    ),
    (
        "AUTH_LOGIN_INVALID",
        None,
        "Sign-in could not be completed. Sign in again.",
    ),
    (
        "AUTH_REQUEST_INVALID",
        None,
        "This sign-in request from the command line is not valid. Start it again with `planner auth login`.",
    ),
    ("FORBIDDEN", None, "You do not have permission to do this."),
    (
        "IDN_DEACTIVATED",
        None,
        "Your account is deactivated. Contact a platform administrator.",
    ),
    (
        "CSRF_REJECTED",
        None,
        "This page is out of date. Reload it and try again.",
    ),
    (
        "NOT_FOUND",
        None,
        "This item was not found. It may have been deleted, or you may not have access to it.",
    ),
    (
        "NOT_FOUND",
        Some("FR-KBN-070"),
        "This column is no longer on the board. Reload the page to see the board as it is now.",
    ),
    (
        "NOT_FOUND",
        Some("UC-KBN-001"),
        "This column is no longer on the board. Reload the page to see the board as it is now.",
    ),
    (
        "NOT_FOUND",
        Some("FR-KBN-025"),
        "This column is no longer on the board. Reload the page to see the board as it is now.",
    ),
    (
        "DUPLICATE",
        None,
        "This already exists. Use a different value.",
    ),
    (
        "IN_USE",
        None,
        "This item is still in use and cannot be deleted.",
    ),
    (
        "REFERENCE_NOT_FOUND",
        None,
        "Something this change refers to no longer exists. Reload the page and try again.",
    ),
    (
        "REQUEST_TIMEOUT",
        None,
        "The request took too long to arrive. Try again.",
    ),
    (
        "PAYLOAD_TOO_LARGE",
        None,
        "What you sent is too large. Shorten it, or choose a smaller file.",
    ),
    (
        "RATE_LIMITED",
        None,
        "Too many requests in a short time. Wait a moment and try again.",
    ),
    (
        "AUTH_IDP_UNAVAILABLE",
        None,
        "The sign-in service is not available. Try again in a few minutes.",
    ),
    (
        "PROCESSING_TIMEOUT",
        None,
        "The server took too long to respond. Reload the page to see whether the change was made.",
    ),
    (
        "RETRY_EXHAUSTED",
        None,
        "The server is busy and the change was not made. Try again in a moment.",
    ),
    (
        "POOL_EXHAUSTED",
        None,
        "The server is busy and the change was not made. Try again in a moment.",
    ),
    (
        "ID_SPACE_EXHAUSTED",
        None,
        "No more items of this kind can be created. Contact a platform administrator.",
    ),
    ("INTERNAL", None, INTERNAL_MESSAGE),
    // Business-rule codes.
    (
        "CLS_OPEN_CHILDREN",
        None,
        "This Work Item has open children. Close them first.",
    ),
    (
        "CLS_BLOCKED_BY_OPEN_ISSUE",
        None,
        "This Work Item is blocked by an open Issue. Close the Issue or remove the blocking link first.",
    ),
    (
        "CLS_PARENT_CLOSED",
        None,
        "The parent Work Item is closed. Reopen it first, or choose an open parent.",
    ),
    (
        "CLS_BLOCKS_CLOSED_ITEM",
        None,
        "This Issue blocks a closed Work Item. Remove that blocking link first.",
    ),
    (
        "CLS_LINK_TO_CLOSED_ITEM",
        None,
        "An open Issue cannot block a closed Work Item.",
    ),
    (
        "CLS_NEW_PARENT_CLOSED",
        None,
        "The chosen parent is closed. Choose an open parent.",
    ),
    (
        "CLS_REOPEN_FROZEN",
        None,
        "This Work Item belongs to a closed Sprint or a released Release, so it cannot be reopened.",
    ),
    (
        "CLS_ALREADY_CLOSED",
        None,
        "This Work Item is already closed.",
    ),
    ("CLS_NOT_CLOSED", None, "This Work Item is already open."),
    (
        "WI_KIND_IMMUTABLE",
        None,
        "The kind of a Work Item cannot be changed after it is created.",
    ),
    (
        "WI_PARENT_NOT_ALLOWED",
        None,
        "A Work Item of this kind cannot have that parent. Choose a parent of an allowed kind.",
    ),
    (
        "WI_BLOCKER_NOT_ISSUE",
        None,
        "Only an Issue can block another Work Item.",
    ),
    ("WI_SELF_BLOCK", None, "A Work Item cannot block itself."),
    ("WI_LINK_EXISTS", None, "This blocking link already exists."),
    (
        "WI_BLOCKING_CYCLE",
        None,
        "This blocking link would create a cycle of blocking links.",
    ),
    (
        "WI_DELETE_FROZEN",
        None,
        "This Work Item belongs to a closed Sprint or a released Release, so it cannot be deleted.",
    ),
    (
        "WI_ASSIGNEE_INELIGIBLE",
        None,
        "Only an owner or member of this project can be assigned. Choose another user, or No assignee.",
    ),
    (
        "SPR_INVALID_TRANSITION",
        None,
        "A Sprint can only go from planned to active, and from active to closed.",
    ),
    (
        "SPR_ALREADY_ACTIVE",
        None,
        "Another Sprint of this project is already active. Close it first.",
    ),
    (
        "SPR_OPEN_ITEMS",
        None,
        "This Sprint has open Work Items. Close them or move them to another Sprint first.",
    ),
    (
        "SPR_KIND_NOT_ALLOWED",
        None,
        "Epics and Features cannot be assigned to a Sprint.",
    ),
    (
        "SPR_NAME_TAKEN",
        None,
        "Another Sprint in this project already has this name. Letter case and accents are ignored.",
    ),
    (
        "SPR_ASSIGNMENT_FROZEN",
        None,
        "The Sprint is closed, so Work Items cannot be added to it, removed from it or moved out of it.",
    ),
    (
        "SPR_HAS_ITEMS",
        None,
        "This Sprint has Work Items assigned, so it cannot be deleted. Move them out first.",
    ),
    (
        "SPR_FROZEN",
        None,
        "This Sprint is closed and can no longer be edited.",
    ),
    (
        "SPR_DELETE_CLOSED",
        None,
        "A closed Sprint cannot be deleted.",
    ),
    (
        "REL_OPEN_ITEMS",
        None,
        "This Release has open Work Items. Close them or move them to another Release first.",
    ),
    (
        "REL_KIND_NOT_ALLOWED",
        None,
        "Issues cannot be assigned to a Release.",
    ),
    (
        "REL_NAME_TAKEN",
        None,
        "Another Release in this project already has this name. Letter case and accents are ignored.",
    ),
    (
        "REL_UNRELEASE",
        None,
        "A released Release cannot be made unreleased.",
    ),
    (
        "REL_ASSIGNMENT_FROZEN",
        None,
        "The Release is released, so Work Items cannot be added to it, removed from it or moved out of it.",
    ),
    (
        "REL_HAS_ITEMS",
        None,
        "This Release has Work Items assigned, so it cannot be deleted. Move them out first.",
    ),
    (
        "REL_DATE_IN_FUTURE",
        None,
        "The release date cannot be later than today (UTC).",
    ),
    (
        "REL_FROZEN",
        None,
        "This Release is released and can no longer be edited.",
    ),
    (
        "REL_DELETE_RELEASED",
        None,
        "A released Release cannot be deleted.",
    ),
    (
        "TAG_ALREADY_APPLIED",
        None,
        "This Work Item already has this tag.",
    ),
    (
        "TAG_DUPLICATE",
        None,
        "A tag with this name and value already exists in this project.",
    ),
    (
        "TAG_NAME_CONFLICT",
        Some("FR-TAG-017"),
        "A Work Item can have only one tag of each name, whatever the value. Choose one tag of each name.",
    ),
    (
        "TAG_NAME_CONFLICT",
        Some("FR-TAG-018"),
        "A Work Item can have only one tag of each name, whatever the value. With this name, some Work Items would have two.",
    ),
    (
        "KBN_DUPLICATE_COLUMN",
        None,
        "A tag can be a column of a board only once.",
    ),
    (
        "KBN_BOARD_CHANGED",
        None,
        "This board has changed since you opened this form, so nothing was saved. Reload the page, then make your changes again.",
    ),
    (
        "KBN_NAME_TAKEN",
        None,
        "Another board in this project already has this name. Letter case and accents are ignored.",
    ),
    (
        "KBN_POSITION_EXHAUSTED",
        None,
        "This column has no room for another card. Reorder its cards by hand, then try again.",
    ),
    (
        "ACC_ALREADY_MEMBER",
        None,
        "This user is already a member of this project.",
    ),
    (
        "ACC_LAST_OWNER",
        Some("FR-ACC-014"),
        "A project must keep at least one owner. Make another member an owner first.",
    ),
    (
        "ACC_LAST_OWNER",
        Some("FR-IDN-018"),
        "This user is the last owner of a project. Make another member an owner of each such project first.",
    ),
    (
        "ACC_LAST_ADMIN",
        Some("FR-ACC-016"),
        "The platform must keep at least one active administrator. Make another user an administrator first.",
    ),
    (
        "ACC_LAST_ADMIN",
        Some("FR-IDN-020"),
        "This user is the last active administrator, so they cannot be deactivated. Make another user an administrator first.",
    ),
    (
        "ACC_NO_PROFILE",
        None,
        "This user has never signed in, so they cannot be given a role yet.",
    ),
    (
        "ACC_USER_DEACTIVATED",
        None,
        "This user is deactivated and cannot be given a role.",
    ),
    (
        "IDN_ALREADY_DEACTIVATED",
        None,
        "This user is already deactivated.",
    ),
    ("IDN_NOT_DEACTIVATED", None, "This user is already active."),
    (
        "AUTH_ALREADY_REVOKED",
        None,
        "This token is already revoked.",
    ),
];

/// A `code`, its requirement and its message.
type ErrorMessage<T> = (&'static str, Option<&'static str>, T);

/// The catalogue of the alerts, built once: [`FIXED_MESSAGES`] and those that hold a limit of the
/// business layer.
static ERROR_MESSAGES: LazyLock<Vec<ErrorMessage<Cow<'static, str>>>> = LazyLock::new(|| {
    FIXED_MESSAGES
        .iter()
        .map(|&(code, requirement, text)| (code, requirement, Cow::Borrowed(text)))
        .chain([(
            "KBN_TOO_MANY_COLUMNS",
            None,
            Cow::Owned(format!(
                "A board can have at most {MAX_TAG_COLUMNS} tag columns."
            )),
        )])
        .collect()
});

/// The message of the alert of a refusal with `code`, `requirement` and `status`
/// (architecture.md Error messages): the row of `code` and `requirement`, else the first row
/// of `code`, else the fallback of the status class.
#[must_use]
pub fn error_message(code: &str, requirement: Option<&str>, status: u16) -> &'static str {
    let rows = || ERROR_MESSAGES.iter().filter(|(c, _, _)| *c == code);
    requirement
        .and_then(|req| rows().find(|(_, r, _)| *r == Some(req)))
        .or_else(|| rows().next())
        .map_or(
            if status >= 500 {
                INTERNAL_MESSAGE
            } else {
                FALLBACK_4XX
            },
            |(_, _, text)| text.as_ref(),
        )
}

/// The entry of a field-bound refusal: the field its message is placed beside, and the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    /// The `field` of the entry, which `planner.js` resolves to a control.
    pub field: &'static str,
    /// The message of the entry.
    pub message: &'static str,
}

/// One row of architecture.md Field-bound refusals: (`code`, method, route as the router
/// declares it, `field`, message when it differs from the code's message).
const FIELD_BOUND: &[(&str, &str, &str, &str, Option<&str>)] = &[
    ("TAG_DUPLICATE", "POST", "/projects/{p}/tags", "name", None),
    (
        "TAG_DUPLICATE",
        "PATCH",
        "/projects/{p}/tags/{id}",
        "name",
        None,
    ),
    (
        "TAG_NAME_CONFLICT",
        "PATCH",
        "/projects/{p}/tags/{id}",
        "name",
        None,
    ),
    ("TAG_NAME_CONFLICT", "POST", BULK, "add_tags", None),
    (
        "SPR_NAME_TAKEN",
        "POST",
        "/projects/{p}/sprints",
        "name",
        None,
    ),
    (
        "SPR_NAME_TAKEN",
        "PATCH",
        "/projects/{p}/sprints/{id}",
        "name",
        None,
    ),
    (
        "REL_NAME_TAKEN",
        "POST",
        "/projects/{p}/releases",
        "name",
        None,
    ),
    (
        "REL_NAME_TAKEN",
        "PATCH",
        "/projects/{p}/releases/{id}",
        "name",
        None,
    ),
    (
        "KBN_NAME_TAKEN",
        "POST",
        "/projects/{p}/boards",
        "name",
        None,
    ),
    (
        "KBN_NAME_TAKEN",
        "PATCH",
        "/projects/{p}/boards/{id}",
        "name",
        None,
    ),
    (
        "KBN_DUPLICATE_COLUMN",
        "POST",
        "/projects/{p}/boards",
        "tags",
        None,
    ),
    (
        "KBN_DUPLICATE_COLUMN",
        "PATCH",
        "/projects/{p}/boards/{id}",
        "tags",
        None,
    ),
    (
        "KBN_DUPLICATE_COLUMN",
        "POST",
        "/projects/{p}/boards/{id}/columns",
        "tags",
        None,
    ),
    (
        "KBN_TOO_MANY_COLUMNS",
        "POST",
        "/projects/{p}/boards",
        "tags",
        None,
    ),
    (
        "KBN_TOO_MANY_COLUMNS",
        "PATCH",
        "/projects/{p}/boards/{id}",
        "tags",
        None,
    ),
    (
        "KBN_TOO_MANY_COLUMNS",
        "POST",
        "/projects/{p}/boards/{id}/columns",
        "tags",
        None,
    ),
    (
        "ACC_ALREADY_MEMBER",
        "POST",
        "/projects/{p}/members",
        "user",
        None,
    ),
    (
        "ACC_USER_DEACTIVATED",
        "POST",
        "/projects/{p}/members",
        "user",
        None,
    ),
    ("ACC_NO_PROFILE", "POST", "/admin/projects", "owners", None),
    (
        "ACC_USER_DEACTIVATED",
        "POST",
        "/admin/projects",
        "owners",
        None,
    ),
    (
        "ACC_LAST_OWNER",
        "PATCH",
        "/projects/{p}/members/{user_id}",
        "role",
        None,
    ),
    (
        "DUPLICATE",
        "POST",
        "/admin/projects",
        "name",
        Some("A project with this name already exists."),
    ),
    ("WI_LINK_EXISTS", "PUT", BLOCKS, "wiid", None),
    ("WI_SELF_BLOCK", "PUT", BLOCKS, "wiid", None),
    ("WI_BLOCKING_CYCLE", "PUT", BLOCKS, "wiid", None),
    ("CLS_LINK_TO_CLOSED_ITEM", "PUT", BLOCKS, "wiid", None),
    ("WI_BLOCKER_NOT_ISSUE", "PUT", BLOCKS, "wiid", None),
    ("CLS_PARENT_CLOSED", "POST", WORK_ITEMS, "parent", None),
    ("CLS_NEW_PARENT_CLOSED", "POST", WORK_ITEMS, "parent", None),
    ("CLS_NEW_PARENT_CLOSED", "PATCH", WORK_ITEM, "parent", None),
    ("WI_PARENT_NOT_ALLOWED", "PATCH", WORK_ITEM, "parent", None),
    ("SPR_KIND_NOT_ALLOWED", "PATCH", WORK_ITEM, "sprint", None),
    ("REL_KIND_NOT_ALLOWED", "PATCH", WORK_ITEM, "release", None),
    ("SPR_ASSIGNMENT_FROZEN", "POST", WORK_ITEMS, "sprint", None),
    ("SPR_ASSIGNMENT_FROZEN", "PATCH", WORK_ITEM, "sprint", None),
    ("REL_ASSIGNMENT_FROZEN", "POST", WORK_ITEMS, "release", None),
    ("REL_ASSIGNMENT_FROZEN", "PATCH", WORK_ITEM, "release", None),
    (
        "WI_ASSIGNEE_INELIGIBLE",
        "POST",
        WORK_ITEMS,
        "assignee",
        None,
    ),
    (
        "WI_ASSIGNEE_INELIGIBLE",
        "PATCH",
        WORK_ITEM,
        "assignee",
        None,
    ),
    ("WI_ASSIGNEE_INELIGIBLE", "POST", BULK, "assignee", None),
    (
        "REL_DATE_IN_FUTURE",
        "POST",
        "/projects/{p}/releases/{id}/release",
        "releaseddt",
        None,
    ),
];

const BLOCKS: &str = "/projects/{p}/workitems/{id}/blocks/{blocked_id}";
const WORK_ITEMS: &str = "/projects/{p}/workitems";
const WORK_ITEM: &str = "/projects/{p}/workitems/{id}";
const BULK: &str = "/projects/{p}/workitems/bulk";

/// The entry of a bulk edit refused because the value of `field` does not exist in the project
/// (`ErrorExtension::MissingReference`, FR-VIEW-102; architecture.md Field-bound refusals).
#[must_use]
pub fn missing_reference(field: &'static str) -> Bound {
    Bound {
        field,
        message: match field {
            "sprint" => "This Sprint no longer exists. Choose another.",
            "release" => "This Release no longer exists. Choose another.",
            "parent" => "This Work Item no longer exists. Choose another.",
            _ => {
                "One of these tags no longer exists. Reload the page to see the tags as they are now."
            }
        },
    }
}

/// The entry of a business-rule refusal with `code` and `requirement` on the WEBSITE route
/// `method` `route` when the code is field-bound there (architecture.md Field-bound
/// refusals); `None` for a general error.
#[must_use]
pub fn field_bound(
    code: &str,
    requirement: Option<&str>,
    method: &str,
    route: &str,
) -> Option<Bound> {
    FIELD_BOUND
        .iter()
        .find(|(c, m, r, _, _)| *c == code && *m == method && *r == route)
        .map(|(_, _, _, field, message)| Bound {
            field,
            message: message.unwrap_or_else(|| error_message(code, requirement, 409)),
        })
}

#[cfg(test)]
mod tests {
    use planner_business_contracts::error::{Code, FieldCode};

    use super::{
        Bound, ERROR_MESSAGES, FALLBACK_4XX, FIELD_BOUND, FIELD_MESSAGES, INTERNAL_MESSAGE,
        UNKNOWN_CODE, error_heading, error_message, field_bound, field_message,
    };
    use crate::error::PresentationCode;

    /// The generic message of `code`; the exhaustive `match` fails to compile when a code is
    /// added to the closed set without a catalogue decision (testing.md, Error display).
    fn generic_of(code: FieldCode) -> &'static str {
        match code {
            FieldCode::Required => "Enter a value.",
            FieldCode::TooLong => "The value is too long.",
            FieldCode::TooShort => "Enter at least 2 characters.",
            FieldCode::Malformed => "Check the format of this value.",
            FieldCode::OutOfRange => "The value is outside the allowed range.",
            FieldCode::EndBeforeStart => "The end date must be on or after the start date.",
            FieldCode::Repeated => "An entry is given more than once.",
            FieldCode::NotAPermutation => "Name each tag column of the board exactly once.",
            FieldCode::NotInColumn => "A card named is not in this column.",
            FieldCode::NotSettable => "This value cannot be set here.",
            FieldCode::UnknownField => "This filter field does not exist here.",
            FieldCode::OperatorNotAllowed => "This filter does not take that operator or value.",
            FieldCode::SingleValue => "This filter takes one value only.",
            FieldCode::LimitExceeded => "The filter has too many conditions or values.",
        }
    }

    #[test]
    fn every_code_has_a_generic_entry() {
        for code in FieldCode::ALL {
            let entry = FIELD_MESSAGES
                .iter()
                .find(|e| e.code == code.as_str() && e.field.is_none());
            assert_eq!(
                entry.map(|e| e.text.as_ref()),
                Some(generic_of(*code)),
                "{code}"
            );
            assert_eq!(
                field_message(code.as_str(), "zz-other", Some("FR-X-001")),
                generic_of(*code)
            );
        }
    }

    #[test]
    fn an_unknown_code_reads_the_fallback() {
        assert_eq!(field_message("FIELD_CODE", "name", None), UNKNOWN_CODE);
        assert_eq!(UNKNOWN_CODE, "This value was refused.");
    }

    #[test]
    fn no_entry_is_listed_twice() {
        for (i, a) in FIELD_MESSAGES.iter().enumerate() {
            for b in &FIELD_MESSAGES[i + 1..] {
                assert!(
                    (a.code, a.field, a.requirement) != (b.code, b.field, b.requirement),
                    "{a:?}"
                );
            }
        }
    }

    /// One case per row of architecture.md Field messages: (`code`, `field`, `requirement`)
    /// and the message the lookup returns.
    const ROWS: &[(&str, &str, Option<&str>, &str)] = &[
        ("REQUIRED", "title", Some("FR-PLT-006"), "Enter a value."),
        ("REQUIRED", "kind", Some("FR-WI-005"), "Choose a kind."),
        ("REQUIRED", "role", Some("FR-ACC-009"), "Choose a role."),
        ("REQUIRED", "user", Some("FR-ACC-009"), "Choose a user."),
        (
            "REQUIRED",
            "owners",
            Some("FR-ACC-015"),
            "Choose at least one owner.",
        ),
        ("REQUIRED", "tags", Some("FR-KBN-048"), "Choose a tag."),
        (
            "REQUIRED",
            "wiids",
            Some("FR-VIEW-102"),
            "Select at least one Work Item.",
        ),
        (
            "REQUIRED",
            "changes",
            Some("FR-VIEW-102"),
            "Choose at least one change.",
        ),
        (
            "REPEATED",
            "wiids",
            Some("FR-VIEW-102"),
            "A Work Item is given more than once.",
        ),
        (
            "LIMIT_EXCEEDED",
            "wiids",
            Some("FR-VIEW-098"),
            "A bulk edit takes at most 100 Work Items. Select fewer.",
        ),
        (
            "MALFORMED",
            "state",
            Some("FR-VIEW-095"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "add_tags",
            Some("FR-TAG-005"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "remove_tags",
            Some("FR-TAG-005"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "anchor",
            Some("FR-KBN-070"),
            "Enter a column id (a whole number above 0).",
        ),
        (
            "REQUIRED",
            "anchor",
            Some("FR-KBN-026"),
            "The drop position is incomplete.",
        ),
        (
            "REQUIRED",
            "place",
            Some("FR-KBN-026"),
            "The drop position is incomplete.",
        ),
        (
            "TOO_LONG",
            "goal",
            None,
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        ("TOO_LONG", "zz", None, "The value is too long."),
        (
            "OUT_OF_RANGE",
            "planstart",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "planend",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "starteddt",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "startdt",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "enddt",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "plandt",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "OUT_OF_RANGE",
            "releaseddt",
            Some("FR-PLT-037"),
            "Enter a date from 1000-01-01 to 9999-12-31.",
        ),
        (
            "TOO_LONG",
            "title",
            Some("FR-WI-025"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-SPR-024"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-REL-021"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-KBN-022"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "displayname",
            Some("FR-IDN-022"),
            "Use at most 200 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-IDN-022"),
            "Use at most 64 characters.",
        ),
        (
            "TOO_LONG",
            "email",
            Some("FR-IDN-022"),
            "Use at most 64 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-TAG-014"),
            "Use at most 50 characters.",
        ),
        (
            "TOO_LONG",
            "value",
            Some("FR-TAG-014"),
            "Use at most 50 characters.",
        ),
        (
            "TOO_LONG",
            "name",
            Some("FR-PRJ-005"),
            "Use at most 50 characters.",
        ),
        (
            "TOO_LONG",
            "deviceid",
            Some("FR-AUTH-023"),
            "Enter exactly 24 letters or digits.",
        ),
        (
            "TOO_LONG",
            "desc",
            Some("FR-WI-025"),
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        (
            "TOO_LONG",
            "text",
            Some("FR-CMT-012"),
            "The text is too long: the limit is 16,777,215 bytes.",
        ),
        (
            "TOO_LONG",
            "photo",
            Some("FR-IDN-009"),
            "Choose a file of at most 2 MiB.",
        ),
        (
            "TOO_SHORT",
            "q",
            Some("FR-ACC-020"),
            "Enter at least 2 characters.",
        ),
        ("MALFORMED", "zz", None, "Check the format of this value."),
        (
            "MALFORMED",
            "name",
            Some("FR-TAG-012"),
            "Use 1 to 50 characters: lower-case letters, digits, _ or -.",
        ),
        (
            "MALFORMED",
            "value",
            Some("FR-TAG-014"),
            "Use 1 to 50 characters: lower-case letters, digits, _ or -.",
        ),
        (
            "MALFORMED",
            "name",
            Some("FR-PRJ-005"),
            "Start with a lower-case letter, then use up to 49 lower-case letters, digits or _.",
        ),
        (
            "MALFORMED",
            "name",
            Some("FR-X-001"),
            "Check the format of this value.",
        ),
        (
            "MALFORMED",
            "deviceid",
            Some("FR-AUTH-023"),
            "Enter exactly 24 letters or digits.",
        ),
        (
            "MALFORMED",
            "email",
            Some("FR-IDN-022"),
            "Enter a valid e-mail address.",
        ),
        ("MALFORMED", "color", Some("FR-TAG-013"), "Choose a colour."),
        (
            "MALFORMED",
            "planstart",
            None,
            "Enter a date as YYYY-MM-DD.",
        ),
        ("MALFORMED", "planend", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "startdt", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "enddt", None, "Enter a date as YYYY-MM-DD."),
        ("MALFORMED", "plandt", None, "Enter a date as YYYY-MM-DD."),
        (
            "MALFORMED",
            "releaseddt",
            None,
            "Enter a date as YYYY-MM-DD.",
        ),
        (
            "MALFORMED",
            "starteddt",
            None,
            "Enter a UTC date and time as YYYY-MM-DDTHH:MM:SS.",
        ),
        ("MALFORMED", "kind", None, "Choose a value from the list."),
        ("MALFORMED", "role", None, "Choose a value from the list."),
        ("MALFORMED", "order", None, "Choose a value from the list."),
        ("MALFORMED", "place", None, "Choose a value from the list."),
        (
            "MALFORMED",
            "sprint",
            Some("FR-SPR-010"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "release",
            Some("FR-REL-006"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "user",
            Some("FR-ACC-009"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "owners",
            Some("FR-ACC-015"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "tags",
            Some("FR-KBN-003"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "assignee",
            Some("FR-WI-028"),
            "Choose a value from the list.",
        ),
        (
            "MALFORMED",
            "parent",
            Some("FR-WI-015"),
            "Enter a Work Item id (a whole number above 0).",
        ),
        (
            "MALFORMED",
            "wiid",
            None,
            "Enter a Work Item id (a whole number above 0).",
        ),
        (
            "MALFORMED",
            "anchor",
            None,
            "Enter a Work Item id (a whole number above 0).",
        ),
        (
            "MALFORMED",
            "from",
            None,
            "Enter a column id (a whole number above 0).",
        ),
        (
            "MALFORMED",
            "to",
            None,
            "Enter a column id (a whole number above 0).",
        ),
        (
            "OUT_OF_RANGE",
            "zz",
            None,
            "The value is outside the allowed range.",
        ),
        (
            "OUT_OF_RANGE",
            "limit",
            Some("FR-PLT-024"),
            "Enter a whole number from 1 to 200.",
        ),
        (
            "MALFORMED",
            "limit",
            Some("FR-PLT-024"),
            "Enter a whole number from 1 to 200.",
        ),
        (
            "OUT_OF_RANGE",
            "offset",
            Some("FR-PLT-024"),
            "Enter a whole number of at least 0.",
        ),
        (
            "MALFORMED",
            "offset",
            Some("FR-PLT-024"),
            "Enter a whole number of at least 0.",
        ),
        (
            "OUT_OF_RANGE",
            "tags",
            Some("FR-KBN-023"),
            "A column position is outside the board.",
        ),
        (
            "END_BEFORE_START",
            "enddt",
            Some("FR-SPR-017"),
            "The end date must be on or after the start date.",
        ),
        ("REPEATED", "zz", None, "An entry is given more than once."),
        (
            "REPEATED",
            "owners",
            None,
            "An owner is chosen more than once.",
        ),
        (
            "REPEATED",
            "wiid",
            Some("FR-KBN-025"),
            "A card is named more than once.",
        ),
        (
            "NOT_A_PERMUTATION",
            "tags",
            Some("FR-KBN-023"),
            "Name each tag column of the board exactly once.",
        ),
        (
            "NOT_IN_COLUMN",
            "wiid",
            Some("FR-KBN-025"),
            "A card named is not in this column.",
        ),
        ("NOT_SETTABLE", "zz", None, "This value cannot be set here."),
        (
            "NOT_SETTABLE",
            "releaseddt",
            Some("DM6"),
            "The release date is set only by releasing the Release.",
        ),
    ];

    #[test]
    fn every_row_of_the_message_table_resolves() {
        for (code, field, requirement, text) in ROWS {
            assert_eq!(
                field_message(code, field, *requirement),
                *text,
                "{code} {field} {requirement:?}"
            );
        }
    }

    #[test]
    fn no_message_shows_a_code() {
        for entry in FIELD_MESSAGES.iter() {
            for code in FieldCode::ALL {
                assert!(!entry.text.contains(code.as_str()), "{entry:?}");
            }
        }
    }

    /// Codes only `/api/v1` returns, the token endpoint's included: no entry, the fallbacks
    /// apply (architecture.md Error messages).
    const API_ONLY: &[&str] = &[
        "TOKEN_MISSING",
        "TOKEN_INVALID",
        "TOKEN_EXPIRED",
        "TOKEN_REVOKED",
        "DEVICE_MISMATCH",
        "HTTPS_REQUIRED",
        "AUTH_CLIENT_INVALID",
        "AUTH_CODE_INVALID",
        "AUTH_CODE_EXPIRED",
        "AUTH_PKCE_MISMATCH",
        "REFRESH_INVALID",
        "REFRESH_REUSED",
        "REFRESH_EXPIRED",
        // Bulk unassignment is WEB API and CLI only (FR-SPR-029, FR-REL-026); the WEBSITE move
        // always names its source column, so the inferred-source refusals are API only
        // (web-api.md WEBSITE routes, `…/moves`).
        "SPR_NOT_ASSIGNED",
        "REL_NOT_ASSIGNED",
        "KBN_SOURCE_AMBIGUOUS",
        "KBN_CARD_NOT_ON_BOARD",
        // An `email` designation is CLI only (web-api.md Member designation, WEBSITE row), and
        // the WEBSITE photo route answers IDN_NO_PHOTO with an empty 404 (architecture.md Error
        // messages).
        "ACC_USER_AMBIGUOUS",
        "IDN_NO_PHOTO",
    ];

    #[test]
    fn every_website_code_has_a_message_and_api_codes_take_the_fallback() {
        let codes = Code::ALL
            .iter()
            .map(|c| c.as_str())
            .chain(PresentationCode::ALL.iter().map(|c| c.as_str()));
        for code in codes {
            let has = ERROR_MESSAGES.iter().any(|(c, _, _)| *c == code);
            assert_eq!(has, !API_ONLY.contains(&code), "{code}");
            if API_ONLY.contains(&code) {
                assert_eq!(error_message(code, None, 401), FALLBACK_4XX, "{code}");
            }
            assert!(!error_heading(code, 409).is_empty(), "{code}");
        }
    }

    #[test]
    fn no_error_message_row_is_listed_twice_or_shows_a_code() {
        for (i, a) in ERROR_MESSAGES.iter().enumerate() {
            for b in &ERROR_MESSAGES[i + 1..] {
                assert!((a.0, a.1) != (b.0, b.1), "{a:?}");
            }
            for code in Code::ALL {
                assert!(!a.2.contains(code.as_str()), "{a:?}");
            }
        }
    }

    /// One case per row of architecture.md Error messages, Headings: (code, status, heading).
    const HEADINGS: &[(&str, u16, &str)] = &[
        ("VALIDATION_FAILED", 400, "Check your input"),
        ("IMAGE_TOO_LARGE", 400, "Check your input"),
        ("AUTH_LOGIN_INVALID", 400, "Sign-in failed"),
        ("AUTH_IDP_UNAVAILABLE", 503, "Sign-in failed"),
        ("IDN_DEACTIVATED", 403, "Account deactivated"),
        ("CSRF_REJECTED", 403, "Page out of date"),
        ("RETRY_EXHAUSTED", 503, "Server busy"),
        ("POOL_EXHAUSTED", 503, "Server busy"),
        ("REQUEST_TIMEOUT", 408, "Timed out"),
        ("PROCESSING_TIMEOUT", 503, "Timed out"),
        ("INVALID_REQUEST", 400, "Request not understood"),
        ("FORBIDDEN", 403, "Not allowed"),
        ("NOT_FOUND", 404, "Not found"),
        ("TAG_DUPLICATE", 409, "Could not make this change"),
        ("REFERENCE_NOT_FOUND", 422, "Could not make this change"),
        ("PAYLOAD_TOO_LARGE", 413, "Too large"),
        ("RATE_LIMITED", 429, "Too many requests"),
        ("TOKEN_MISSING", 401, "Request refused"),
        ("ZZ", 418, "Request refused"),
        ("INTERNAL", 500, "Something went wrong"),
        ("ID_SPACE_EXHAUSTED", 500, "Something went wrong"),
        ("ZZ", 503, "Something went wrong"),
    ];

    #[test]
    fn every_heading_row_resolves() {
        for (code, status, heading) in HEADINGS {
            assert_eq!(error_heading(code, *status), *heading, "{code} {status}");
        }
    }

    /// One case per row of architecture.md Error messages (generic codes and fallbacks) and
    /// Business-rule messages: (code, requirement, status, message).
    const MESSAGES: &[(&str, Option<&str>, u16, &str)] = &[
        (
            "VALIDATION_FAILED",
            None,
            400,
            "Some values were not accepted. Correct them and try again.",
        ),
        (
            "INVALID_REQUEST",
            None,
            400,
            "The request could not be read. Reload the page and try again.",
        ),
        (
            "IMAGE_TOO_LARGE",
            Some("FR-IDN-006"),
            400,
            "The image is too large to process. Choose a smaller image.",
        ),
        (
            "AUTH_LOGIN_INVALID",
            None,
            400,
            "Sign-in could not be completed. Sign in again.",
        ),
        (
            "AUTH_REQUEST_INVALID",
            None,
            400,
            "This sign-in request from the command line is not valid. Start it again with `planner auth login`.",
        ),
        (
            "FORBIDDEN",
            None,
            403,
            "You do not have permission to do this.",
        ),
        (
            "IDN_DEACTIVATED",
            Some("FR-IDN-014"),
            403,
            "Your account is deactivated. Contact a platform administrator.",
        ),
        (
            "CSRF_REJECTED",
            None,
            403,
            "This page is out of date. Reload it and try again.",
        ),
        (
            "NOT_FOUND",
            Some("FR-PRJ-010"),
            404,
            "This item was not found. It may have been deleted, or you may not have access to it.",
        ),
        (
            "NOT_FOUND",
            Some("FR-KBN-070"),
            404,
            "This column is no longer on the board. Reload the page to see the board as it is now.",
        ),
        (
            "NOT_FOUND",
            Some("UC-KBN-001"),
            404,
            "This column is no longer on the board. Reload the page to see the board as it is now.",
        ),
        (
            "NOT_FOUND",
            Some("FR-KBN-025"),
            404,
            "This column is no longer on the board. Reload the page to see the board as it is now.",
        ),
        (
            "DUPLICATE",
            None,
            409,
            "This already exists. Use a different value.",
        ),
        (
            "IN_USE",
            None,
            409,
            "This item is still in use and cannot be deleted.",
        ),
        (
            "REFERENCE_NOT_FOUND",
            None,
            422,
            "Something this change refers to no longer exists. Reload the page and try again.",
        ),
        (
            "REQUEST_TIMEOUT",
            None,
            408,
            "The request took too long to arrive. Try again.",
        ),
        (
            "PAYLOAD_TOO_LARGE",
            None,
            413,
            "What you sent is too large. Shorten it, or choose a smaller file.",
        ),
        (
            "RATE_LIMITED",
            None,
            429,
            "Too many requests in a short time. Wait a moment and try again.",
        ),
        (
            "AUTH_IDP_UNAVAILABLE",
            None,
            503,
            "The sign-in service is not available. Try again in a few minutes.",
        ),
        (
            "PROCESSING_TIMEOUT",
            None,
            503,
            "The server took too long to respond. Reload the page to see whether the change was made.",
        ),
        (
            "RETRY_EXHAUSTED",
            None,
            503,
            "The server is busy and the change was not made. Try again in a moment.",
        ),
        (
            "POOL_EXHAUSTED",
            None,
            503,
            "The server is busy and the change was not made. Try again in a moment.",
        ),
        (
            "ID_SPACE_EXHAUSTED",
            None,
            500,
            "No more items of this kind can be created. Contact a platform administrator.",
        ),
        ("INTERNAL", None, 500, INTERNAL_MESSAGE),
        ("ZZ", None, 409, "The request was refused."),
        ("TOKEN_EXPIRED", None, 401, "The request was refused."),
        ("ZZ", None, 502, INTERNAL_MESSAGE),
        (
            "CLS_OPEN_CHILDREN",
            Some("BR-CLS-001"),
            409,
            "This Work Item has open children. Close them first.",
        ),
        (
            "CLS_BLOCKED_BY_OPEN_ISSUE",
            None,
            409,
            "This Work Item is blocked by an open Issue. Close the Issue or remove the blocking link first.",
        ),
        (
            "CLS_PARENT_CLOSED",
            None,
            409,
            "The parent Work Item is closed. Reopen it first, or choose an open parent.",
        ),
        (
            "CLS_BLOCKS_CLOSED_ITEM",
            None,
            409,
            "This Issue blocks a closed Work Item. Remove that blocking link first.",
        ),
        (
            "CLS_LINK_TO_CLOSED_ITEM",
            None,
            409,
            "An open Issue cannot block a closed Work Item.",
        ),
        (
            "CLS_NEW_PARENT_CLOSED",
            None,
            409,
            "The chosen parent is closed. Choose an open parent.",
        ),
        (
            "CLS_REOPEN_FROZEN",
            None,
            409,
            "This Work Item belongs to a closed Sprint or a released Release, so it cannot be reopened.",
        ),
        (
            "CLS_ALREADY_CLOSED",
            None,
            409,
            "This Work Item is already closed.",
        ),
        (
            "CLS_NOT_CLOSED",
            None,
            409,
            "This Work Item is already open.",
        ),
        (
            "WI_KIND_IMMUTABLE",
            None,
            409,
            "The kind of a Work Item cannot be changed after it is created.",
        ),
        (
            "WI_PARENT_NOT_ALLOWED",
            None,
            409,
            "A Work Item of this kind cannot have that parent. Choose a parent of an allowed kind.",
        ),
        (
            "WI_BLOCKER_NOT_ISSUE",
            None,
            409,
            "Only an Issue can block another Work Item.",
        ),
        (
            "WI_SELF_BLOCK",
            None,
            409,
            "A Work Item cannot block itself.",
        ),
        (
            "WI_LINK_EXISTS",
            None,
            409,
            "This blocking link already exists.",
        ),
        (
            "WI_BLOCKING_CYCLE",
            None,
            409,
            "This blocking link would create a cycle of blocking links.",
        ),
        (
            "WI_DELETE_FROZEN",
            None,
            409,
            "This Work Item belongs to a closed Sprint or a released Release, so it cannot be deleted.",
        ),
        (
            "WI_ASSIGNEE_INELIGIBLE",
            None,
            409,
            "Only an owner or member of this project can be assigned. Choose another user, or No assignee.",
        ),
        (
            "SPR_INVALID_TRANSITION",
            None,
            409,
            "A Sprint can only go from planned to active, and from active to closed.",
        ),
        (
            "SPR_ALREADY_ACTIVE",
            None,
            409,
            "Another Sprint of this project is already active. Close it first.",
        ),
        (
            "SPR_OPEN_ITEMS",
            None,
            409,
            "This Sprint has open Work Items. Close them or move them to another Sprint first.",
        ),
        (
            "SPR_KIND_NOT_ALLOWED",
            None,
            409,
            "Epics and Features cannot be assigned to a Sprint.",
        ),
        (
            "SPR_NAME_TAKEN",
            None,
            409,
            "Another Sprint in this project already has this name. Letter case and accents are ignored.",
        ),
        (
            "SPR_ASSIGNMENT_FROZEN",
            None,
            409,
            "The Sprint is closed, so Work Items cannot be added to it, removed from it or moved out of it.",
        ),
        (
            "SPR_HAS_ITEMS",
            None,
            409,
            "This Sprint has Work Items assigned, so it cannot be deleted. Move them out first.",
        ),
        (
            "SPR_FROZEN",
            None,
            409,
            "This Sprint is closed and can no longer be edited.",
        ),
        (
            "SPR_DELETE_CLOSED",
            None,
            409,
            "A closed Sprint cannot be deleted.",
        ),
        (
            "REL_OPEN_ITEMS",
            None,
            409,
            "This Release has open Work Items. Close them or move them to another Release first.",
        ),
        (
            "REL_KIND_NOT_ALLOWED",
            None,
            409,
            "Issues cannot be assigned to a Release.",
        ),
        (
            "REL_NAME_TAKEN",
            None,
            409,
            "Another Release in this project already has this name. Letter case and accents are ignored.",
        ),
        (
            "REL_UNRELEASE",
            None,
            409,
            "A released Release cannot be made unreleased.",
        ),
        (
            "REL_ASSIGNMENT_FROZEN",
            None,
            409,
            "The Release is released, so Work Items cannot be added to it, removed from it or moved out of it.",
        ),
        (
            "REL_HAS_ITEMS",
            None,
            409,
            "This Release has Work Items assigned, so it cannot be deleted. Move them out first.",
        ),
        (
            "REL_DATE_IN_FUTURE",
            None,
            409,
            "The release date cannot be later than today (UTC).",
        ),
        (
            "REL_FROZEN",
            None,
            409,
            "This Release is released and can no longer be edited.",
        ),
        (
            "REL_DELETE_RELEASED",
            None,
            409,
            "A released Release cannot be deleted.",
        ),
        (
            "TAG_ALREADY_APPLIED",
            None,
            409,
            "This Work Item already has this tag.",
        ),
        (
            "TAG_DUPLICATE",
            None,
            409,
            "A tag with this name and value already exists in this project.",
        ),
        (
            "TAG_NAME_CONFLICT",
            Some("FR-TAG-017"),
            409,
            "A Work Item can have only one tag of each name, whatever the value. Choose one tag of each name.",
        ),
        (
            "TAG_NAME_CONFLICT",
            Some("FR-TAG-018"),
            409,
            "A Work Item can have only one tag of each name, whatever the value. With this name, some Work Items would have two.",
        ),
        (
            "KBN_DUPLICATE_COLUMN",
            None,
            409,
            "A tag can be a column of a board only once.",
        ),
        (
            "KBN_BOARD_CHANGED",
            None,
            409,
            "This board has changed since you opened this form, so nothing was saved. Reload the page, then make your changes again.",
        ),
        (
            "KBN_NAME_TAKEN",
            None,
            409,
            "Another board in this project already has this name. Letter case and accents are ignored.",
        ),
        (
            "KBN_TOO_MANY_COLUMNS",
            None,
            409,
            "A board can have at most 50 tag columns.",
        ),
        (
            "KBN_POSITION_EXHAUSTED",
            None,
            409,
            "This column has no room for another card. Reorder its cards by hand, then try again.",
        ),
        (
            "ACC_ALREADY_MEMBER",
            None,
            409,
            "This user is already a member of this project.",
        ),
        (
            "ACC_LAST_OWNER",
            Some("FR-ACC-014"),
            409,
            "A project must keep at least one owner. Make another member an owner first.",
        ),
        (
            "ACC_LAST_OWNER",
            Some("FR-IDN-018"),
            409,
            "This user is the last owner of a project. Make another member an owner of each such project first.",
        ),
        (
            "ACC_LAST_ADMIN",
            Some("FR-ACC-016"),
            409,
            "The platform must keep at least one active administrator. Make another user an administrator first.",
        ),
        (
            "ACC_LAST_ADMIN",
            Some("FR-IDN-020"),
            409,
            "This user is the last active administrator, so they cannot be deactivated. Make another user an administrator first.",
        ),
        (
            "ACC_NO_PROFILE",
            None,
            409,
            "This user has never signed in, so they cannot be given a role yet.",
        ),
        (
            "ACC_USER_DEACTIVATED",
            None,
            409,
            "This user is deactivated and cannot be given a role.",
        ),
        (
            "IDN_ALREADY_DEACTIVATED",
            None,
            409,
            "This user is already deactivated.",
        ),
        (
            "IDN_NOT_DEACTIVATED",
            None,
            409,
            "This user is already active.",
        ),
        (
            "AUTH_ALREADY_REVOKED",
            None,
            409,
            "This token is already revoked.",
        ),
    ];

    #[test]
    fn every_message_row_resolves() {
        for (code, requirement, status, message) in MESSAGES {
            assert_eq!(
                error_message(code, *requirement, *status),
                *message,
                "{code} {requirement:?}"
            );
        }
        // Every business-rule code of web-api.md that the WEBSITE can meet has its own row.
        for code in Code::ALL
            .iter()
            .skip_while(|c| **c != Code::ClsOpenChildren)
            .filter(|c| !API_ONLY.contains(&c.as_str()))
        {
            assert!(
                MESSAGES.iter().any(|(c, _, _, _)| *c == code.as_str()),
                "{code}"
            );
        }
    }

    /// One case per row of architecture.md Field-bound refusals: (code, method, route, field).
    const BOUND: &[(&str, &str, &str, &str)] = &[
        ("TAG_DUPLICATE", "POST", "/projects/{p}/tags", "name"),
        ("TAG_DUPLICATE", "PATCH", "/projects/{p}/tags/{id}", "name"),
        (
            "TAG_NAME_CONFLICT",
            "PATCH",
            "/projects/{p}/tags/{id}",
            "name",
        ),
        (
            "TAG_NAME_CONFLICT",
            "POST",
            "/projects/{p}/workitems/bulk",
            "add_tags",
        ),
        ("SPR_NAME_TAKEN", "POST", "/projects/{p}/sprints", "name"),
        (
            "SPR_NAME_TAKEN",
            "PATCH",
            "/projects/{p}/sprints/{id}",
            "name",
        ),
        ("REL_NAME_TAKEN", "POST", "/projects/{p}/releases", "name"),
        (
            "REL_NAME_TAKEN",
            "PATCH",
            "/projects/{p}/releases/{id}",
            "name",
        ),
        ("KBN_NAME_TAKEN", "POST", "/projects/{p}/boards", "name"),
        (
            "KBN_NAME_TAKEN",
            "PATCH",
            "/projects/{p}/boards/{id}",
            "name",
        ),
        (
            "KBN_DUPLICATE_COLUMN",
            "POST",
            "/projects/{p}/boards",
            "tags",
        ),
        (
            "KBN_DUPLICATE_COLUMN",
            "PATCH",
            "/projects/{p}/boards/{id}",
            "tags",
        ),
        (
            "KBN_DUPLICATE_COLUMN",
            "POST",
            "/projects/{p}/boards/{id}/columns",
            "tags",
        ),
        (
            "ACC_ALREADY_MEMBER",
            "POST",
            "/projects/{p}/members",
            "user",
        ),
        (
            "WI_LINK_EXISTS",
            "PUT",
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            "wiid",
        ),
        ("DUPLICATE", "POST", "/admin/projects", "name"),
        (
            "CLS_PARENT_CLOSED",
            "POST",
            "/projects/{p}/workitems",
            "parent",
        ),
        (
            "CLS_NEW_PARENT_CLOSED",
            "POST",
            "/projects/{p}/workitems",
            "parent",
        ),
        (
            "CLS_NEW_PARENT_CLOSED",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "parent",
        ),
        (
            "WI_PARENT_NOT_ALLOWED",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "parent",
        ),
        (
            "SPR_KIND_NOT_ALLOWED",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "sprint",
        ),
        (
            "REL_KIND_NOT_ALLOWED",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "release",
        ),
        (
            "SPR_ASSIGNMENT_FROZEN",
            "POST",
            "/projects/{p}/workitems",
            "sprint",
        ),
        (
            "SPR_ASSIGNMENT_FROZEN",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "sprint",
        ),
        (
            "REL_ASSIGNMENT_FROZEN",
            "POST",
            "/projects/{p}/workitems",
            "release",
        ),
        (
            "REL_ASSIGNMENT_FROZEN",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "release",
        ),
        (
            "WI_SELF_BLOCK",
            "PUT",
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            "wiid",
        ),
        (
            "WI_BLOCKING_CYCLE",
            "PUT",
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            "wiid",
        ),
        (
            "CLS_LINK_TO_CLOSED_ITEM",
            "PUT",
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            "wiid",
        ),
        (
            "WI_BLOCKER_NOT_ISSUE",
            "PUT",
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            "wiid",
        ),
        (
            "REL_DATE_IN_FUTURE",
            "POST",
            "/projects/{p}/releases/{id}/release",
            "releaseddt",
        ),
        (
            "KBN_TOO_MANY_COLUMNS",
            "POST",
            "/projects/{p}/boards",
            "tags",
        ),
        (
            "KBN_TOO_MANY_COLUMNS",
            "PATCH",
            "/projects/{p}/boards/{id}",
            "tags",
        ),
        (
            "KBN_TOO_MANY_COLUMNS",
            "POST",
            "/projects/{p}/boards/{id}/columns",
            "tags",
        ),
        (
            "ACC_USER_DEACTIVATED",
            "POST",
            "/projects/{p}/members",
            "user",
        ),
        ("ACC_NO_PROFILE", "POST", "/admin/projects", "owners"),
        ("ACC_USER_DEACTIVATED", "POST", "/admin/projects", "owners"),
        (
            "ACC_LAST_OWNER",
            "PATCH",
            "/projects/{p}/members/{user_id}",
            "role",
        ),
        (
            "WI_ASSIGNEE_INELIGIBLE",
            "POST",
            "/projects/{p}/workitems",
            "assignee",
        ),
        (
            "WI_ASSIGNEE_INELIGIBLE",
            "PATCH",
            "/projects/{p}/workitems/{id}",
            "assignee",
        ),
        (
            "WI_ASSIGNEE_INELIGIBLE",
            "POST",
            "/projects/{p}/workitems/bulk",
            "assignee",
        ),
    ];

    #[test]
    fn every_field_bound_row_resolves_and_nothing_else() {
        assert_eq!(BOUND.len(), FIELD_BOUND.len());
        for (code, method, route, field) in BOUND {
            let bound = field_bound(code, Some("FR-ACC-014"), method, route);
            let message = if *code == "DUPLICATE" {
                "A project with this name already exists."
            } else {
                error_message(code, Some("FR-ACC-014"), 409)
            };
            assert_eq!(
                bound,
                Some(Bound { field, message }),
                "{code} {method} {route}"
            );
        }
        // The same codes on other routes, and other codes, stay general errors.
        for (code, method, route) in [
            (
                "CLS_PARENT_CLOSED",
                "POST",
                "/projects/{p}/workitems/{id}/reopen",
            ),
            ("WI_PARENT_NOT_ALLOWED", "POST", "/projects/{p}/workitems"),
            ("SPR_KIND_NOT_ALLOWED", "POST", "/projects/{p}/workitems"),
            (
                "ACC_LAST_OWNER",
                "DELETE",
                "/projects/{p}/members/{user_id}",
            ),
            (
                "TAG_ALREADY_APPLIED",
                "PUT",
                "/projects/{p}/workitems/{id}/tags/{tag_id}",
            ),
            (
                "SPR_ALREADY_ACTIVE",
                "POST",
                "/projects/{p}/sprints/{id}/activate",
            ),
            ("DUPLICATE", "POST", "/projects/{p}/tags"),
            ("TAG_NAME_CONFLICT", "POST", "/projects/{p}/workitems"),
            ("TAG_DUPLICATE", "PUT", "/api/v1/projects/{p}/tags"),
        ] {
            assert_eq!(
                field_bound(code, None, method, route),
                None,
                "{code} {method} {route}"
            );
        }
    }
}
