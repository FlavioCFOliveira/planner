//! The numbers of entries of an audit log by action, for both logs (D36, D37).

use planner_data::error::DataError;
use planner_data::repositories::ActionCounts;
use planner_domain::enums::AuditAction;

use super::base::total;

/// Adds `entries` to the count of `action`.
///
/// # Errors
///
/// `DataError::Other` beyond `u32`, which no log reaches ([`total`]).
pub(crate) fn add(
    counts: &mut ActionCounts,
    action: AuditAction,
    entries: u64,
) -> Result<(), DataError> {
    let of_action = match action {
        AuditAction::Create => &mut counts.create,
        AuditAction::Modify => &mut counts.modify,
        AuditAction::Delete => &mut counts.delete,
    };
    *of_action = total(u64::from(*of_action).saturating_add(entries))?;
    Ok(())
}

/// The entries of `action`, or of every action without one.
///
/// # Errors
///
/// As [`add`].
pub(crate) fn under(counts: ActionCounts, action: Option<AuditAction>) -> Result<u32, DataError> {
    let ActionCounts {
        create,
        modify,
        delete,
    } = counts;
    match action {
        Some(AuditAction::Create) => Ok(create),
        Some(AuditAction::Modify) => Ok(modify),
        Some(AuditAction::Delete) => Ok(delete),
        None => total(u64::from(create) + u64::from(modify) + u64::from(delete)),
    }
}
