//! Unit tests of `EntityError`: every variant names its requirement and renders it
//! (domain-model.md Construction and change: a refusal names the requirement or decision).

use planner_domain::entities::EntityError;
use planner_domain::enums::{ProjectState, SprintState, WorkItemKind};
use planner_domain::ids::{BoardColumnId, TagId};

/// Every variant with its requirement and its rendering.
const CASES: [(EntityError, Option<&str>, &str); 31] = [
    (
        EntityError::WorkItemParentNotAllowed {
            kind: WorkItemKind::Task,
            parent: WorkItemKind::Epic,
        },
        Some("FR-WI-016"),
        "a task cannot have an epic parent (FR-WI-016)",
    ),
    (
        EntityError::WorkItemSprintNotAllowed(WorkItemKind::Feature),
        Some("FR-SPR-011"),
        "a feature cannot join a sprint (FR-SPR-011)",
    ),
    (
        EntityError::WorkItemReleaseNotAllowed(WorkItemKind::Issue),
        Some("FR-REL-007"),
        "an issue cannot join a release (FR-REL-007)",
    ),
    (
        EntityError::WorkItemAlreadyClosed,
        Some("FR-CLS-007"),
        "work item is already closed (FR-CLS-007)",
    ),
    (
        EntityError::WorkItemNotClosed,
        Some("FR-CLS-008"),
        "work item is not closed (FR-CLS-008)",
    ),
    (
        EntityError::BlockerNotIssue(WorkItemKind::Task),
        Some("FR-WI-009"),
        "a task cannot block a work item (FR-WI-009)",
    ),
    (
        EntityError::SelfBlock,
        Some("FR-WI-009"),
        "a work item cannot block itself (FR-WI-009)",
    ),
    (
        EntityError::SprintInvalidTransition {
            from: SprintState::Planned,
            to: SprintState::Closed,
        },
        Some("FR-SPR-007"),
        "sprint cannot change from planned to closed (FR-SPR-007)",
    ),
    (
        EntityError::SprintEndBeforeStart,
        Some("FR-SPR-017"),
        "sprint ends before it starts (FR-SPR-017)",
    ),
    (
        EntityError::SprintFrozen,
        Some("FR-SPR-022"),
        "sprint is closed (FR-SPR-022)",
    ),
    (
        EntityError::ReleaseAlreadyReleased,
        Some("FR-REL-019"),
        "release is already released (FR-REL-019)",
    ),
    (
        EntityError::BoardDuplicateTagColumn(TagId::new(4)),
        Some("FR-KBN-020"),
        "board has two columns for tag 4 (FR-KBN-020)",
    ),
    (
        EntityError::BoardTooManyTagColumns,
        Some("FR-KBN-024"),
        "board would have more than 50 tag columns (FR-KBN-024)",
    ),
    (
        EntityError::BoardColumnIndexOutOfRange {
            index: 5,
            tag_columns: 3,
        },
        Some("FR-KBN-023"),
        "tag column index 5 is past the last of 3 tag columns (FR-KBN-023)",
    ),
    (
        EntityError::BoardFixedColumn(BoardColumnId::new(1)),
        Some("FR-KBN-002"),
        "column 1 is a fixed column (FR-KBN-002)",
    ),
    (
        EntityError::BoardColumnNotOnBoard(BoardColumnId::new(2)),
        None,
        "column 2 is not on the board",
    ),
    (
        EntityError::BoardOrderNotPermutation,
        Some("FR-KBN-023"),
        "order is not a permutation of the board's tag columns (FR-KBN-023)",
    ),
    (
        EntityError::UserAlreadyDeactivated,
        Some("FR-IDN-028"),
        "user is already deactivated (FR-IDN-028)",
    ),
    (
        EntityError::UserNotDeactivated,
        Some("FR-IDN-029"),
        "user is not deactivated (FR-IDN-029)",
    ),
    (
        EntityError::ProjectInvalidTransition {
            from: ProjectState::Active,
            to: ProjectState::Active,
        },
        Some("DM2"),
        "project cannot change from active to active (DM2)",
    ),
    (
        EntityError::ProjectInvalidTransition {
            from: ProjectState::Provisioning,
            to: ProjectState::Deleting,
        },
        Some("FR-PRJ-009"),
        "project cannot change from provisioning to deleting (FR-PRJ-009)",
    ),
    (
        EntityError::TokenExpiryOutOfRange,
        None,
        "token expiry is out of range",
    ),
    (
        EntityError::TokenAlreadyRevoked,
        Some("FR-AUTH-028"),
        "token is already revoked (FR-AUTH-028)",
    ),
    (
        EntityError::TokenNotRefreshable,
        Some("FR-AUTH-059"),
        "a setup token cannot be refreshed (FR-AUTH-059)",
    ),
    (
        EntityError::TokenRefreshRevoked,
        Some("FR-AUTH-040"),
        "a revoked token cannot be refreshed (FR-AUTH-040)",
    ),
    (
        EntityError::TokenRefreshExpired,
        Some("FR-AUTH-026"),
        "the refresh credential has expired (FR-AUTH-026)",
    ),
    (
        EntityError::RefreshCredentialReplaced,
        Some("FR-AUTH-039"),
        "the refresh credential is already replaced (FR-AUTH-039)",
    ),
    (
        EntityError::AuthCodeUsed,
        Some("FR-AUTH-052"),
        "the login code was already used (FR-AUTH-052)",
    ),
    (
        EntityError::AuthCodeExpired,
        Some("FR-AUTH-052"),
        "the login code has expired (FR-AUTH-052)",
    ),
    (
        EntityError::AuthCodeTokenNotRecordable,
        Some("FR-AUTH-052"),
        "the login code's token cannot be recorded (FR-AUTH-052)",
    ),
    (
        EntityError::SessionTouchBeforeCreation,
        Some("SE2"),
        "session touched before its creation (SE2)",
    ),
];

#[test]
fn every_entity_error_names_its_requirement_and_renders_it() {
    for (error, requirement, display) in CASES {
        assert_eq!(error.requirement(), requirement, "{error:?}");
        assert_eq!(error.to_string(), display, "{error:?}");
    }
}
