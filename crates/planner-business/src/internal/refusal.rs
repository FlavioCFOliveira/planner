//! The refusals shared by the units (web-api.md Status mapping, Business-rule codes;
//! layered-architecture.md LA13, LA22, LA33).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_data::error::DataError;
use planner_domain::entities::EntityError;

use crate::internal::constraints::Table;
use crate::internal::permission::CheckError;
use crate::internal::tx_runner::{OpError, map_data_error};

/// `NOT_FOUND`: an entity absent, or a project the caller cannot read (web-api.md Status
/// mapping).
#[must_use]
pub fn not_found(detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::NotFound, Code::NotFound, detail)
}

/// `NOT_FOUND` for a project that is absent, not active, or not readable by the caller: the
/// three are indistinguishable (web-api.md Status mapping).
#[must_use]
pub fn project_not_found() -> BusinessError {
    not_found("The project does not exist.")
}

/// `NOT_FOUND` for a user id that names no profile.
#[must_use]
pub fn user_not_found() -> BusinessError {
    not_found("The user does not exist.")
}

/// `FORBIDDEN`: insufficient level or role (security.md, Authorisation; web-api.md Status
/// mapping).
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

/// `INTERNAL`: a defect, logged at ERROR with `what` (LA22; web-api.md Status mapping, any other
/// failure).
#[must_use]
pub fn internal(what: &str) -> BusinessError {
    tracing::error!(defect = what, "business defect");
    BusinessError::new(ErrorKind::Internal, Code::Internal, "Internal error.")
}

/// The refusal of a domain `EntityError` raised by a state transition (web-api.md
/// Business-rule codes, Field-error codes): the business-rule code of its requirement; a
/// variant that only system code paths raise is a defect, `INTERNAL` (web-api.md Field-error
/// codes).
#[must_use]
pub fn entity_refusal(error: EntityError) -> BusinessError {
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

/// Refuses a token `Caller` on a WEBSITE-only operation (FR-AUTH-017, FR-AUTH-024, FR-IDN-007;
/// layered-architecture.md, Presentation layer) with `FORBIDDEN`.
pub fn require_session(caller: &Caller) -> Result<(), BusinessError> {
    if caller.is_session() {
        Ok(())
    } else {
        Err(forbidden())
    }
}
