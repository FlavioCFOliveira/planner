//! The refusals shared by the units (web-api.md Status mapping, Business-rule codes;
//! layered-architecture.md LA13, LA22, LA33).

use std::fmt::Display;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::{
    BusinessError, Code, ErrorExtension, ErrorKind, FieldCode,
};
use planner_data::error::DataError;
use planner_domain::entities::{EntityError, MAX_TAG_COLUMNS};
use planner_domain::enums::WorkItemKind;

use crate::internal::assignment::{Plan, Refused};
use crate::internal::constraints::Table;
use crate::internal::input::invalid_field;
use crate::internal::permission::CheckError;
use crate::internal::tx_runner::{OpError, map_data_error};

/// `NOT_FOUND`: an entity absent, or a project the caller cannot read (web-api.md Status
/// mapping).
#[must_use]
pub fn not_found(detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::NotFound, Code::NotFound, detail)
}

/// `NOT_FOUND` for a project that is absent or not active, which are indistinguishable (web-api.md
/// Status mapping). An active project where the caller holds no role is a role refusal (W18).
#[must_use]
pub fn project_not_found() -> BusinessError {
    not_found("The project does not exist.")
}

/// `NOT_FOUND` for a user id that names no profile.
#[must_use]
pub fn user_not_found() -> BusinessError {
    not_found("The user does not exist.")
}

/// The `detail` of a refusal that names `user`, an id of no user, as given (web-api.md Work Item
/// filter, Refusals).
#[must_use]
pub fn no_user_detail(user: impl Display) -> String {
    format!("No user has user id {user}.")
}

/// `NOT_FOUND` naming `user`, an id of no user given in the input, with `requirement`: FR-WI-031
/// for an assignment or a creation, FR-ACC-023 for a member (web-api.md Work Item assignee, Member
/// designation).
#[must_use]
pub fn no_user(user: u32, requirement: &'static str) -> BusinessError {
    not_found(&no_user_detail(user))
        .with_requirement(requirement)
        .with_extension(ErrorExtension::UserId(user))
}

/// `NOT_FOUND` for a Work Item id that names no Work Item.
#[must_use]
pub fn work_item_not_found() -> BusinessError {
    not_found("The Work Item does not exist.")
}

/// `ACC_USER_DEACTIVATED`: a role for a deactivated user (FR-ACC-022).
#[must_use]
pub fn user_deactivated() -> BusinessError {
    conflict(
        Code::AccUserDeactivated,
        "FR-ACC-022",
        "The user is deactivated.",
    )
}

/// `FORBIDDEN` without requirement: insufficient level, or a deactivated acting user (security.md,
/// Authorisation; web-api.md Status mapping).
#[must_use]
pub fn forbidden() -> BusinessError {
    BusinessError::new(
        ErrorKind::Forbidden,
        Code::Forbidden,
        "The caller's level or role does not permit this operation.",
    )
}

/// A business-rule refusal: `code`, enforcing `requirement` (web-api.md Business-rule codes;
/// status 409).
#[must_use]
pub fn conflict(code: Code, requirement: &'static str, detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Conflict, code, detail).with_requirement(requirement)
}

/// `SPR_HAS_ITEMS` (FR-SPR-021) or `REL_HAS_ITEMS` (FR-REL-016) raised by the service, naming
/// `assigned`, every Work Item assigned to the Sprint or Release, open and closed, as read under
/// the S locks of the check (`assigned_items`, ascending; web-api.md Errors). The `detail` is the
/// code's own text, which the constraint path gives too (web-api.md Constraint refusal details).
#[must_use]
pub fn has_items(
    code: Code,
    requirement: &'static str,
    assigned: &[planner_domain::entities::WorkItem],
) -> BusinessError {
    let detail = crate::internal::tx_runner::constraint_detail(code)
        .unwrap_or("Work Items are assigned to it, so it cannot be deleted.");
    let mut ids: Vec<u32> = assigned.iter().map(|w| w.id.get()).collect();
    ids.sort_unstable();
    conflict(code, requirement, detail).with_extension(ErrorExtension::AssignedItems(ids))
}

/// `INTERNAL`: a defect, logged at ERROR with `what` (LA22; web-api.md Status mapping, any other
/// failure).
#[must_use]
pub fn internal(what: &str) -> BusinessError {
    tracing::error!(defect = what, "business defect");
    internal_error()
}

/// `INTERNAL` of a failure that the caller has logged.
#[must_use]
pub fn internal_error() -> BusinessError {
    BusinessError::new(ErrorKind::Internal, Code::Internal, "Internal error.")
}

/// `WI_PARENT_NOT_ALLOWED` (FR-WI-016), naming the kind of the child and the kinds allowed as its
/// parent (web-api.md Errors, `child_kind`, `allowed_parent_kinds`). Before the kind of the child
/// is chosen, `child` is `None`: the parent admits no child at all, and the refusal names every
/// kind that admits one.
#[must_use]
pub fn parent_not_allowed(child: Option<WorkItemKind>) -> BusinessError {
    conflict(
        Code::WiParentNotAllowed,
        "FR-WI-016",
        "The parent's kind is not allowed for this Work Item.",
    )
    .with_extension(ErrorExtension::ParentNotAllowed {
        child_kind: child,
        allowed_parent_kinds: child.map_or_else(
            WorkItemKind::parent_kinds,
            WorkItemKind::allowed_parent_kinds,
        ),
    })
}

/// `REFERENCE_NOT_FOUND` (422 by code, LA33): a referenced row given in the input does not
/// exist, the code the foreign key would raise (web-api.md Status mapping, Business-rule codes:
/// a rule enforced by a foreign key reports the same code whether the service refuses it or
/// the database raises 1452).
#[must_use]
pub fn reference_not_found(detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Conflict, Code::ReferenceNotFound, detail)
}

/// The refusal of a domain `EntityError` (web-api.md Business-rule codes, Field-error codes):
/// the business-rule code of its requirement (409); the field-level variants as
/// `VALIDATION_FAILED` on their field; `BoardColumnNotOnBoard` as `NOT_FOUND`; a variant that
/// only system code paths raise is a defect, `INTERNAL` (web-api.md Field-error codes).
#[must_use]
pub fn entity_refusal(error: EntityError) -> BusinessError {
    let too_many_columns = format!("A board has at most {MAX_TAG_COLUMNS} tag columns.");
    let (code, detail) = match error {
        EntityError::UserAlreadyDeactivated => (
            Code::IdnAlreadyDeactivated,
            "The user is already deactivated.",
        ),
        EntityError::UserNotDeactivated => {
            (Code::IdnNotDeactivated, "The user is not deactivated.")
        }
        EntityError::TokenAlreadyRevoked => {
            (Code::AuthAlreadyRevoked, "The token is already revoked.")
        }
        EntityError::WorkItemParentNotAllowed { kind, .. } => {
            return parent_not_allowed(Some(kind));
        }
        EntityError::WorkItemSprintNotAllowed(_) => return Refused::Kind(Plan::Sprint).into(),
        EntityError::WorkItemReleaseNotAllowed(_) => return Refused::Kind(Plan::Release).into(),
        EntityError::WorkItemAlreadyClosed => {
            (Code::ClsAlreadyClosed, "The Work Item is already closed.")
        }
        EntityError::WorkItemNotClosed => (Code::ClsNotClosed, "The Work Item is not closed."),
        EntityError::BlockerNotIssue(_) => (
            Code::WiBlockerNotIssue,
            "Only an Issue can block a Work Item.",
        ),
        EntityError::SelfBlock => (Code::WiSelfBlock, "A Work Item cannot block itself."),
        EntityError::SprintInvalidTransition { .. } => (
            Code::SprInvalidTransition,
            "The Sprint cannot change to that state.",
        ),
        EntityError::SprintFrozen => (Code::SprFrozen, "The Sprint is closed."),
        EntityError::ReleaseAlreadyReleased => (Code::RelFrozen, "The Release is released."),
        EntityError::BoardDuplicateTagColumn(_) => (
            Code::KbnDuplicateColumn,
            "The board already has a column for that tag.",
        ),
        EntityError::BoardTooManyTagColumns => (Code::KbnTooManyColumns, too_many_columns.as_str()),
        EntityError::SprintEndBeforeStart => {
            return invalid_field("enddt", FieldCode::EndBeforeStart, "FR-SPR-017");
        }
        EntityError::BoardColumnIndexOutOfRange { .. } => {
            return invalid_field("tags", FieldCode::OutOfRange, "FR-KBN-023");
        }
        EntityError::BoardOrderNotPermutation => {
            return invalid_field("tags", FieldCode::NotAPermutation, "FR-KBN-023");
        }
        EntityError::BoardColumnNotOnBoard(_) => {
            return not_found("The column is not on the board.");
        }
        EntityError::BoardFixedColumn(_) => {
            return invalid_field("column", FieldCode::NotSettable, "FR-KBN-002");
        }
        EntityError::BoardWipLimitNotSettable(_) => {
            return invalid_field("wip_limit", FieldCode::NotSettable, "FR-KBN-036");
        }
        other => return internal(&format!("unexpected entity refusal: {other}")),
    };
    match error.requirement() {
        Some(requirement) => conflict(code, requirement, detail),
        None => internal(&format!("entity refusal without requirement: {error}")),
    }
}

/// The `BusinessError` of a `DataError` returned outside a transaction, by a repository of
/// `table` (layered-architecture.md Errors): the mapping of the transaction runner.
#[must_use]
pub fn data_error(error: DataError, table: Table) -> BusinessError {
    map_data_error(error, Some(table))
}

/// The `BusinessError` of an [`OpError`] returned outside a transaction (a read through the
/// generated plumbing): a refusal as is, a `DataError` through the runner's mapping.
#[must_use]
pub fn from_op(error: OpError) -> BusinessError {
    match error {
        OpError::Refused(error) => error,
        OpError::Data { error, table } => map_data_error(error, table),
    }
}

/// The `BusinessError` of a [`CheckError`] of a permission check run outside a transaction.
#[must_use]
pub fn from_check(error: CheckError) -> BusinessError {
    match error {
        CheckError::Refused(error) => error,
        CheckError::Data(error) => map_data_error(error, None),
    }
}

/// Refuses a token `Caller` on a WEBSITE-only operation (FR-AUTH-024, FR-AUTH-045, FR-IDN-007;
/// layered-architecture.md, Presentation layer) with `FORBIDDEN`.
pub fn require_session(caller: &Caller) -> Result<(), BusinessError> {
    if caller.is_session() {
        Ok(())
    } else {
        Err(forbidden())
    }
}
