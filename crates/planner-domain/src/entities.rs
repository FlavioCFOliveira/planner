//! Entities of the domain model built from ids, enums and value objects (domain-model.md
//! Entities, Construction and change).
//!
//! Every state change is a creation constructor or an entity method (DM2). Where the database
//! assigns the id, the creation constructor builds `New<Entity>`, the entity without its id
//! (DM3); `Session` and the link types are created as themselves. A field whose rule involves
//! another field, the entity's state or a system-set value is private, has a read accessor of
//! the same name, and changes only through a method that enforces the rule. A refused operation
//! returns [`EntityError`] and changes nothing.
//!
//! `restore(..)` is the data layer's only way to rebuild a stored entity (LA8, DM4). It
//! validates nothing beyond the types, except [`Board::restore`]. The business layer never calls
//! it to create or change an entity.

use std::error::Error;
use std::fmt;

use time::Duration;

use crate::enums::{
    AuditAction, BoardColumnKind, CommentKind, PlatformAuditEntity, ProjectAuditEntity,
    ProjectState, ReleaseState, Role, SprintState, TagType, TokenKind, UserState, WorkItemKind,
};
use crate::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ProjectRoleId, RefreshCredentialId,
    ReleaseId, SprintId, TagId, TokenId, UserId, WorkItemId,
};
use crate::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use crate::values::{
    CliDeviceId, Color, CredentialHash, DeviceId, Email, IdpSubject, LongText, Name64, Name200,
    PhotoKey, PkceChallenge, ProjectName, RedirectTarget, SessionIdHash, TagName, TagValue, Title,
    WipLimit,
};

/// Maximum number of tag columns of a board (FR-KBN-024).
pub const MAX_TAG_COLUMNS: usize = 50;

/// Maximum length, in code points, of a profile `name` or `email` copied from the Identity
/// Provider (FR-IDN-023).
pub const IDP_PROFILE_MAX_CHARS: usize = 64;

/// An operation refused by an entity (**T** invariant). [`EntityError::requirement`] names the
/// rule, from which the business layer derives its business-rule code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityError {
    /// A parent whose kind is not allowed for the child's kind (FR-WI-016, BR-WI-014,
    /// BR-WI-016).
    WorkItemParentNotAllowed {
        /// Kind of the child.
        kind: WorkItemKind,
        /// Kind of the refused parent.
        parent: WorkItemKind,
    },
    /// A Sprint for a Work Item of a kind that may not join one (FR-SPR-011).
    WorkItemSprintNotAllowed(WorkItemKind),
    /// A Release for a Work Item of a kind that may not join one (FR-REL-007).
    WorkItemReleaseNotAllowed(WorkItemKind),
    /// Closing a Work Item that is already closed (FR-CLS-007).
    WorkItemAlreadyClosed,
    /// Reopening a Work Item that is open (FR-CLS-008).
    WorkItemNotClosed,
    /// A blocking link whose blocker is not an Issue (FR-WI-009).
    BlockerNotIssue(WorkItemKind),
    /// A Work Item blocking itself (FR-WI-009).
    SelfBlock,
    /// A Sprint state change other than `planned→active` or `active→closed` (FR-SPR-007).
    SprintInvalidTransition {
        /// State before the refused change.
        from: SprintState,
        /// State the change asked for.
        to: SprintState,
    },
    /// A Sprint whose `enddt` is earlier than its `startdt` (FR-SPR-017).
    SprintEndBeforeStart,
    /// An edit of a closed Sprint (FR-SPR-022).
    SprintFrozen,
    /// An edit or a second release of a released Release (FR-REL-019).
    ReleaseAlreadyReleased,
    /// Two columns of one board defined by the same tag (FR-KBN-020).
    BoardDuplicateTagColumn(TagId),
    /// More than [`MAX_TAG_COLUMNS`] tag columns on one board (FR-KBN-024).
    BoardTooManyTagColumns,
    /// A tag column position past the last tag column (FR-KBN-023).
    BoardColumnIndexOutOfRange {
        /// The refused index.
        index: usize,
        /// Number of tag columns of the board.
        tag_columns: usize,
    },
    /// Removing the `open` or the `closed` column (FR-KBN-002).
    BoardFixedColumn(BoardColumnId),
    /// A column that is not on the board: a not-found condition, not a rule, so
    /// [`EntityError::requirement`] is `None` (the business layer reports `NOT_FOUND`).
    BoardColumnNotOnBoard(BoardColumnId),
    /// A tag column order that is not a permutation of the board's tag columns (FR-KBN-023).
    BoardOrderNotPermutation,
    /// A WIP limit on the `open` or the `closed` column (FR-KBN-036).
    BoardWipLimitNotSettable(BoardColumnId),
    /// Deactivating a user who is already deactivated (FR-IDN-028).
    UserAlreadyDeactivated,
    /// Reactivating a user who is active (FR-IDN-029).
    UserNotDeactivated,
    /// A project state change other than `provisioning→active` or `active→deleting` (DM2;
    /// FR-PRJ-009 for the deletion).
    ProjectInvalidTransition {
        /// State before the refused change.
        from: ProjectState,
        /// State the change asked for.
        to: ProjectState,
    },
    /// Technical guard, not a functional rule: a date-time plus a token, credential or login
    /// code lifetime is past the largest representable [`UtcDateTime`]. It cannot occur in
    /// practice; [`EntityError::requirement`] is `None` and the business layer maps it to
    /// `INTERNAL`.
    TokenExpiryOutOfRange,
    /// Revoking a token that is already revoked (FR-AUTH-028).
    TokenAlreadyRevoked,
    /// Refreshing a setup token, which has no refresh credential (FR-AUTH-059).
    TokenNotRefreshable,
    /// Refreshing a revoked token (FR-AUTH-040).
    TokenRefreshRevoked,
    /// Refreshing a token whose current refresh credential has expired (FR-AUTH-026).
    TokenRefreshExpired,
    /// Replacing a refresh credential that is already replaced (FR-AUTH-039).
    RefreshCredentialReplaced,
    /// Redeeming a login code that has already completed a login (FR-AUTH-052).
    AuthCodeUsed,
    /// Redeeming a login code 10 minutes or more after its display (FR-AUTH-052).
    AuthCodeExpired,
    /// Recording the token of a login code that is not redeemed, or whose token is already
    /// recorded (FR-AUTH-052).
    AuthCodeTokenNotRecordable,
    /// A session touched at a date-time earlier than its creation (SE2).
    SessionTouchBeforeCreation,
    /// An audit entry whose `changes` do not fit its action: `Some` for `create` or `delete`,
    /// `None` or empty for `modify` (DM9). A defect of the caller, not a functional rule:
    /// [`EntityError::requirement`] is `DM9` and the business layer maps it to `INTERNAL`.
    AuditChangesMismatch,
}

impl EntityError {
    /// The requirement id of the refused rule or, where no functional requirement applies, the
    /// technical decision id (DM2, DM6, SE2).
    ///
    /// `None` when no rule was broken: [`EntityError::BoardColumnNotOnBoard`] (not found) and
    /// [`EntityError::TokenExpiryOutOfRange`] (technical guard). The business layer maps those
    /// two by variant.
    #[must_use]
    pub const fn requirement(&self) -> Option<&'static str> {
        Some(match self {
            Self::WorkItemParentNotAllowed { .. } => "FR-WI-016",
            Self::WorkItemSprintNotAllowed(_) => "FR-SPR-011",
            Self::WorkItemReleaseNotAllowed(_) => "FR-REL-007",
            Self::WorkItemAlreadyClosed => "FR-CLS-007",
            Self::WorkItemNotClosed => "FR-CLS-008",
            Self::BlockerNotIssue(_) | Self::SelfBlock => "FR-WI-009",
            Self::SprintInvalidTransition { .. } => "FR-SPR-007",
            Self::SprintEndBeforeStart => "FR-SPR-017",
            Self::SprintFrozen => "FR-SPR-022",
            Self::ReleaseAlreadyReleased => "FR-REL-019",
            Self::BoardDuplicateTagColumn(_) => "FR-KBN-020",
            Self::BoardTooManyTagColumns => "FR-KBN-024",
            Self::BoardColumnIndexOutOfRange { .. } | Self::BoardOrderNotPermutation => {
                "FR-KBN-023"
            }
            Self::BoardFixedColumn(_) => "FR-KBN-002",
            Self::BoardWipLimitNotSettable(_) => "FR-KBN-036",
            Self::BoardColumnNotOnBoard(_) | Self::TokenExpiryOutOfRange => return None,
            Self::UserAlreadyDeactivated => "FR-IDN-028",
            Self::UserNotDeactivated => "FR-IDN-029",
            Self::ProjectInvalidTransition {
                to: ProjectState::Deleting,
                ..
            } => "FR-PRJ-009",
            Self::ProjectInvalidTransition { .. } => "DM2",
            Self::TokenAlreadyRevoked => "FR-AUTH-028",
            Self::TokenNotRefreshable => "FR-AUTH-059",
            Self::TokenRefreshRevoked => "FR-AUTH-040",
            Self::TokenRefreshExpired => "FR-AUTH-026",
            Self::RefreshCredentialReplaced => "FR-AUTH-039",
            Self::AuthCodeUsed | Self::AuthCodeExpired | Self::AuthCodeTokenNotRecordable => {
                "FR-AUTH-052"
            }
            Self::SessionTouchBeforeCreation => "SE2",
            Self::AuditChangesMismatch => "DM9",
        })
    }
}

/// The English indefinite article for a lower-case kind literal ("an epic", "a task").
fn article(word: &str) -> &'static str {
    if word.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkItemParentNotAllowed { kind, parent } => write!(
                f,
                "{} {} cannot have {} {} parent",
                article(kind.as_str()),
                kind.as_str(),
                article(parent.as_str()),
                parent.as_str()
            )?,
            Self::WorkItemSprintNotAllowed(kind) => {
                write!(
                    f,
                    "{} {} cannot join a sprint",
                    article(kind.as_str()),
                    kind.as_str()
                )?;
            }
            Self::WorkItemReleaseNotAllowed(kind) => {
                write!(
                    f,
                    "{} {} cannot join a release",
                    article(kind.as_str()),
                    kind.as_str()
                )?;
            }
            Self::WorkItemAlreadyClosed => f.write_str("work item is already closed")?,
            Self::WorkItemNotClosed => f.write_str("work item is not closed")?,
            Self::BlockerNotIssue(kind) => {
                write!(
                    f,
                    "{} {} cannot block a work item",
                    article(kind.as_str()),
                    kind.as_str()
                )?;
            }
            Self::SelfBlock => f.write_str("a work item cannot block itself")?,
            Self::SprintInvalidTransition { from, to } => write!(
                f,
                "sprint cannot change from {} to {}",
                from.as_str(),
                to.as_str()
            )?,
            Self::SprintEndBeforeStart => f.write_str("sprint ends before it starts")?,
            Self::SprintFrozen => f.write_str("sprint is closed")?,
            Self::ReleaseAlreadyReleased => f.write_str("release is already released")?,
            Self::BoardDuplicateTagColumn(tag) => {
                write!(f, "board has two columns for tag {}", tag.get())?;
            }
            Self::BoardTooManyTagColumns => write!(
                f,
                "board would have more than {MAX_TAG_COLUMNS} tag columns"
            )?,
            Self::BoardColumnIndexOutOfRange { index, tag_columns } => write!(
                f,
                "tag column index {index} is past the last of {tag_columns} tag columns"
            )?,
            Self::BoardFixedColumn(column) => {
                write!(f, "column {} is a fixed column", column.get())?;
            }
            Self::BoardColumnNotOnBoard(column) => {
                write!(f, "column {} is not on the board", column.get())?;
            }
            Self::BoardOrderNotPermutation => {
                f.write_str("order is not a permutation of the board's tag columns")?;
            }
            Self::BoardWipLimitNotSettable(column) => {
                write!(f, "column {} cannot have a WIP limit", column.get())?;
            }
            Self::UserAlreadyDeactivated => f.write_str("user is already deactivated")?,
            Self::UserNotDeactivated => f.write_str("user is not deactivated")?,
            Self::ProjectInvalidTransition { from, to } => write!(
                f,
                "project cannot change from {} to {}",
                from.as_str(),
                to.as_str()
            )?,
            Self::TokenExpiryOutOfRange => f.write_str("token expiry is out of range")?,
            Self::TokenAlreadyRevoked => f.write_str("token is already revoked")?,
            Self::TokenNotRefreshable => f.write_str("a setup token cannot be refreshed")?,
            Self::TokenRefreshRevoked => f.write_str("a revoked token cannot be refreshed")?,
            Self::TokenRefreshExpired => f.write_str("the refresh credential has expired")?,
            Self::RefreshCredentialReplaced => {
                f.write_str("the refresh credential is already replaced")?;
            }
            Self::AuthCodeUsed => f.write_str("the login code was already used")?,
            Self::AuthCodeExpired => f.write_str("the login code has expired")?,
            Self::AuthCodeTokenNotRecordable => {
                f.write_str("the login code's token cannot be recorded")?;
            }
            Self::SessionTouchBeforeCreation => {
                f.write_str("session touched before its creation")?;
            }
            Self::AuditChangesMismatch => {
                f.write_str("audit entry changes do not fit its action")?;
            }
        }
        match self.requirement() {
            Some(requirement) => write!(f, " ({requirement})"),
            None => Ok(()),
        }
    }
}

impl Error for EntityError {}

/// Checks the parent pair against [`WorkItemKind::may_have_parent_of`] (FR-WI-016, BR-WI-014,
/// BR-WI-016) and returns the parent.
const fn check_parent(
    kind: WorkItemKind,
    parent: Option<ParentRef>,
) -> Result<Option<ParentRef>, EntityError> {
    match parent {
        Some(p) if !kind.may_have_parent_of(p.kind) => Err(EntityError::WorkItemParentNotAllowed {
            kind,
            parent: p.kind,
        }),
        _ => Ok(parent),
    }
}

/// Refuses a Sprint for a kind outside [`WorkItemKind::may_join_sprint`] (FR-SPR-011).
const fn check_sprint(kind: WorkItemKind, sprint: Option<SprintId>) -> Result<(), EntityError> {
    if sprint.is_some() && !kind.may_join_sprint() {
        Err(EntityError::WorkItemSprintNotAllowed(kind))
    } else {
        Ok(())
    }
}

/// Refuses a Release for a kind outside [`WorkItemKind::may_join_release`] (FR-REL-007).
const fn check_release(kind: WorkItemKind, release: Option<ReleaseId>) -> Result<(), EntityError> {
    if release.is_some() && !kind.may_join_release() {
        Err(EntityError::WorkItemReleaseNotAllowed(kind))
    } else {
        Ok(())
    }
}

/// Refuses `enddt` earlier than `startdt` (FR-SPR-017).
fn check_sprint_dates(startdt: UtcDate, enddt: UtcDate) -> Result<(), EntityError> {
    if enddt < startdt {
        Err(EntityError::SprintEndBeforeStart)
    } else {
        Ok(())
    }
}

/// Refuses a tag that already defines one of `columns` (FR-KBN-020).
fn check_new_tag(columns: &[BoardColumn], tag: TagId) -> Result<(), EntityError> {
    if columns.iter().any(|c| c.kind == BoardColumnKind::Tag(tag)) {
        Err(EntityError::BoardDuplicateTagColumn(tag))
    } else {
        Ok(())
    }
}

/// The first 64 code points of an Identity Provider value; an absent value stays absent
/// (FR-IDN-023).
fn truncate_idp_value(value: Option<&str>) -> Option<String> {
    value.map(|v| v.chars().take(IDP_PROFILE_MAX_CHARS).collect())
}

// ---------------------------------------------------------------------------------------------
// Project database
// ---------------------------------------------------------------------------------------------

/// The parent of a Work Item: its id and its kind (DM7); columns `parent_id`, `parent_kind`.
///
/// The business layer supplies `kind` from the parent it reads under an S lock (FR-CLS-002,
/// FR-CLS-005), so the data layer writes and validates `parent_kind` without a query (LA19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParentRef {
    /// The parent's id; column `parent_id`.
    pub id: WorkItemId,
    /// The parent's kind; column `parent_kind`.
    pub kind: WorkItemKind,
}

/// A Work Item not yet stored: the [`WorkItem`] without its id (DM3), built by
/// [`NewWorkItem::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWorkItem {
    kind: WorkItemKind,
    title: Title,
    desc: LongText,
    parent: Option<ParentRef>,
    planstart: Option<UtcDate>,
    planend: Option<UtcDate>,
    starteddt: Option<UtcDateTimeMs>,
    sprint: Option<SprintId>,
    release: Option<ReleaseId>,
    assignee: Option<UserId>,
}

impl NewWorkItem {
    /// An open Work Item, with no `closeddt` (FR-WI-006, FR-WI-013). `parent` is a
    /// [`ParentRef`] (DM7).
    ///
    /// Refuses a parent pair outside [`WorkItemKind::may_have_parent_of`] (FR-WI-016), a Sprint
    /// for an Epic or a Feature (FR-SPR-011) and a Release for an Issue (FR-REL-007). Date order
    /// is not validated (FR-WI-014). The assignee's eligibility (FR-WI-030, FR-WI-031,
    /// FR-WI-038) is checked by the business layer.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per field given at creation (domain-model.md WorkItem)"
    )]
    pub fn new(
        kind: WorkItemKind,
        title: Title,
        desc: LongText,
        parent: Option<ParentRef>,
        planstart: Option<UtcDate>,
        planend: Option<UtcDate>,
        starteddt: Option<UtcDateTimeMs>,
        sprint: Option<SprintId>,
        release: Option<ReleaseId>,
        assignee: Option<UserId>,
    ) -> Result<Self, EntityError> {
        let parent = check_parent(kind, parent)?;
        check_sprint(kind, sprint)?;
        check_release(kind, release)?;
        Ok(Self {
            kind,
            title,
            desc,
            parent,
            planstart,
            planend,
            starteddt,
            sprint,
            release,
            assignee,
        })
    }

    /// The kind (FR-WI-001).
    #[must_use]
    pub const fn kind(&self) -> WorkItemKind {
        self.kind
    }

    /// The title (FR-WI-005, FR-WI-025).
    #[must_use]
    pub const fn title(&self) -> &Title {
        &self.title
    }

    /// The description; column `description` (FR-WI-025).
    #[must_use]
    pub const fn desc(&self) -> &LongText {
        &self.desc
    }

    /// The parent; columns `parent_id`, `parent_kind` (DM7).
    #[must_use]
    pub const fn parent(&self) -> Option<ParentRef> {
        self.parent
    }

    /// The planned start date.
    #[must_use]
    pub const fn planstart(&self) -> Option<UtcDate> {
        self.planstart
    }

    /// The planned end date.
    #[must_use]
    pub const fn planend(&self) -> Option<UtcDate> {
        self.planend
    }

    /// The start date-time, with its milliseconds (FR-WI-026).
    #[must_use]
    pub const fn starteddt(&self) -> Option<UtcDateTimeMs> {
        self.starteddt
    }

    /// The close date-time: always `None`, a new Work Item is open (FR-WI-006).
    #[must_use]
    pub const fn closeddt(&self) -> Option<UtcDateTimeMs> {
        None
    }

    /// The Sprint; column `sprint_id`.
    #[must_use]
    pub const fn sprint(&self) -> Option<SprintId> {
        self.sprint
    }

    /// The Release; column `release_id`.
    #[must_use]
    pub const fn release(&self) -> Option<ReleaseId> {
        self.release
    }

    /// The assignee; column `assignee_id` (FR-WI-027, FR-WI-038, D32).
    #[must_use]
    pub const fn assignee(&self) -> Option<UserId> {
        self.assignee
    }
}

/// A Work Item (work-items.md). Tags, blocking links, comments and board cards are associations
/// loaded separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItem {
    /// Id, unique within the project.
    pub id: WorkItemId,
    kind: WorkItemKind,
    /// Title (FR-WI-005, FR-WI-025).
    pub title: Title,
    /// Description; column `description` (FR-WI-025).
    pub desc: LongText,
    parent: Option<ParentRef>,
    /// Planned start date.
    pub planstart: Option<UtcDate>,
    /// Planned end date.
    pub planend: Option<UtcDate>,
    /// Start date-time, with its milliseconds (FR-WI-026, DM8).
    pub starteddt: Option<UtcDateTimeMs>,
    closeddt: Option<UtcDateTimeMs>,
    sprint: Option<SprintId>,
    release: Option<ReleaseId>,
    assignee: Option<UserId>,
}

impl WorkItem {
    /// Rebuilds a stored Work Item from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per column of the stored row (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        id: WorkItemId,
        kind: WorkItemKind,
        title: Title,
        desc: LongText,
        parent: Option<ParentRef>,
        planstart: Option<UtcDate>,
        planend: Option<UtcDate>,
        starteddt: Option<UtcDateTimeMs>,
        closeddt: Option<UtcDateTimeMs>,
        sprint: Option<SprintId>,
        release: Option<ReleaseId>,
        assignee: Option<UserId>,
    ) -> Self {
        Self {
            id,
            kind,
            title,
            desc,
            parent,
            planstart,
            planend,
            starteddt,
            closeddt,
            sprint,
            release,
            assignee,
        }
    }

    /// The kind; immutable, there is no setter (FR-WI-010).
    #[must_use]
    pub const fn kind(&self) -> WorkItemKind {
        self.kind
    }

    /// The parent; columns `parent_id`, `parent_kind` (DM7). Changes only through
    /// [`WorkItem::set_parent`].
    #[must_use]
    pub const fn parent(&self) -> Option<ParentRef> {
        self.parent
    }

    /// The close date-time, set only by the system (FR-WI-006, FR-WI-013), with its
    /// milliseconds (FR-WI-026); `None` while open.
    #[must_use]
    pub const fn closeddt(&self) -> Option<UtcDateTimeMs> {
        self.closeddt
    }

    /// The Sprint; column `sprint_id`. Changes only through [`WorkItem::set_sprint`].
    #[must_use]
    pub const fn sprint(&self) -> Option<SprintId> {
        self.sprint
    }

    /// The Release; column `release_id`. Changes only through [`WorkItem::set_release`].
    #[must_use]
    pub const fn release(&self) -> Option<ReleaseId> {
        self.release
    }

    /// The assignee; column `assignee_id`, a logical reference to `users` (FR-WI-027, D10,
    /// D32). Changes only through [`WorkItem::set_assignee`].
    #[must_use]
    pub const fn assignee(&self) -> Option<UserId> {
        self.assignee
    }

    /// Assigns, replaces or clears the assignee (FR-WI-027, FR-WI-028, FR-WI-034). No refusal:
    /// the assignee's eligibility (FR-WI-030, FR-WI-031) is checked by the business layer, and
    /// neither the closed state nor a closed Sprint or released Release applies (FR-WI-035).
    pub const fn set_assignee(&mut self, assignee: Option<UserId>) {
        self.assignee = assignee;
    }

    /// Sets, changes or clears the parent; `parent` is the new parent's [`ParentRef`] (DM7)
    /// (FR-WI-022). Refuses a pair outside [`WorkItemKind::may_have_parent_of`] (FR-WI-016).
    /// The closed-parent rule (FR-CLS-005) is checked by the business layer.
    pub const fn set_parent(&mut self, parent: Option<ParentRef>) -> Result<(), EntityError> {
        match check_parent(self.kind, parent) {
            Ok(parent) => {
                self.parent = parent;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Assigns, moves or removes the Sprint (FR-SPR-010, FR-SPR-012). Refuses a Sprint for an
    /// Epic or a Feature (FR-SPR-011). The frozen-assignment rule (FR-SPR-020) is checked by the
    /// business layer.
    pub const fn set_sprint(&mut self, sprint: Option<SprintId>) -> Result<(), EntityError> {
        if let Err(e) = check_sprint(self.kind, sprint) {
            return Err(e);
        }
        self.sprint = sprint;
        Ok(())
    }

    /// Assigns, moves or removes the Release (FR-REL-006). Refuses a Release for an Issue
    /// (FR-REL-007). The frozen-assignment rule (FR-REL-015) is checked by the business layer.
    pub const fn set_release(&mut self, release: Option<ReleaseId>) -> Result<(), EntityError> {
        if let Err(e) = check_release(self.kind, release) {
            return Err(e);
        }
        self.release = release;
        Ok(())
    }

    /// Closes the Work Item at `at`, the UTC instant of the close operation with its
    /// milliseconds (FR-WI-007, FR-WI-026). Refuses a closed Work Item, leaving `closeddt`
    /// unchanged (FR-CLS-007). The closing rules (BR-CLS-001, BR-CLS-002, FR-CLS-002…006) are
    /// checked by the business layer.
    pub const fn close(&mut self, at: UtcDateTimeMs) -> Result<(), EntityError> {
        if self.closeddt.is_some() {
            return Err(EntityError::WorkItemAlreadyClosed);
        }
        self.closeddt = Some(at);
        Ok(())
    }

    /// Reopens the Work Item, clearing `closeddt` (FR-WI-008). Refuses an open Work Item
    /// (FR-CLS-008). The reopen rules (FR-CLS-006) are checked by the business layer.
    pub const fn reopen(&mut self) -> Result<(), EntityError> {
        if self.closeddt.is_none() {
            return Err(EntityError::WorkItemNotClosed);
        }
        self.closeddt = None;
        Ok(())
    }
}

/// A comment not yet stored: the [`Comment`] without its id (DM3), built by
/// [`NewComment::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewComment {
    wiid: WorkItemId,
    kind: CommentKind,
    text: LongText,
    author: UserId,
    createddt: UtcDateTime,
}

impl NewComment {
    /// A comment on `wiid` (FR-CMT-004, FR-CMT-005). `author` is the acting user (FR-CMT-011);
    /// `createddt` is the UTC date-time of creation; there is no `editeddt`. `kind` is fixed
    /// from now on (DM6).
    #[must_use]
    pub const fn new(
        wiid: WorkItemId,
        kind: CommentKind,
        text: LongText,
        author: UserId,
        createddt: UtcDateTime,
    ) -> Self {
        Self {
            wiid,
            kind,
            text,
            author,
            createddt,
        }
    }

    /// The Work Item; column `work_item_id`.
    #[must_use]
    pub const fn wiid(&self) -> WorkItemId {
        self.wiid
    }

    /// The comment type (BR-CMT-001).
    #[must_use]
    pub const fn kind(&self) -> CommentKind {
        self.kind
    }

    /// The content (FR-CMT-012).
    #[must_use]
    pub const fn text(&self) -> &LongText {
        &self.text
    }

    /// The author; column `author_id` (FR-CMT-011).
    #[must_use]
    pub const fn author(&self) -> UserId {
        self.author
    }

    /// The creation date-time (UTC).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTime {
        self.createddt
    }

    /// The last edit date-time: always `None` for a new comment (FR-CMT-008).
    #[must_use]
    pub const fn editeddt(&self) -> Option<UtcDateTime> {
        None
    }
}

/// A comment on a Work Item (comments.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Id, unique within the project.
    pub id: CommentId,
    wiid: WorkItemId,
    kind: CommentKind,
    text: LongText,
    author: UserId,
    createddt: UtcDateTime,
    editeddt: Option<UtcDateTime>,
}

impl Comment {
    /// Rebuilds a stored comment from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[must_use]
    pub const fn restore(
        id: CommentId,
        wiid: WorkItemId,
        kind: CommentKind,
        text: LongText,
        author: UserId,
        createddt: UtcDateTime,
        editeddt: Option<UtcDateTime>,
    ) -> Self {
        Self {
            id,
            wiid,
            kind,
            text,
            author,
            createddt,
            editeddt,
        }
    }

    /// The Work Item the comment belongs to; column `work_item_id`, fixed (FR-CMT-002).
    #[must_use]
    pub const fn wiid(&self) -> WorkItemId {
        self.wiid
    }

    /// The comment type (BR-CMT-001), fixed at creation (DM6).
    #[must_use]
    pub const fn kind(&self) -> CommentKind {
        self.kind
    }

    /// The content (FR-CMT-012). Changes only through [`Comment::edit`].
    #[must_use]
    pub const fn text(&self) -> &LongText {
        &self.text
    }

    /// The author; column `author_id`, set from the acting user and immutable (FR-CMT-011).
    #[must_use]
    pub const fn author(&self) -> UserId {
        self.author
    }

    /// Creation date-time (UTC).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTime {
        self.createddt
    }

    /// Date-time of the last edit; `None` if never edited (FR-CMT-008).
    #[must_use]
    pub const fn editeddt(&self) -> Option<UtcDateTime> {
        self.editeddt
    }

    /// Replaces the text and sets `editeddt` to `at`, the UTC date-time of the edit
    /// (FR-CMT-008). Edit rights (FR-CMT-006, FR-CMT-010) are checked by the business layer.
    pub fn edit(&mut self, text: LongText, at: UtcDateTime) {
        self.text = text;
        self.editeddt = Some(at);
    }
}

/// A tag not yet stored: the [`Tag`] without its id (DM3), built by [`NewTag::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTag {
    name: TagName,
    value: Option<TagValue>,
    color: Option<Color>,
    desc: Option<LongText>,
}

impl NewTag {
    /// A tag (FR-TAG-002). No rule beyond the value types (FR-TAG-012…015).
    #[must_use]
    pub const fn new(
        name: TagName,
        value: Option<TagValue>,
        color: Option<Color>,
        desc: Option<LongText>,
    ) -> Self {
        Self {
            name,
            value,
            color,
            desc,
        }
    }

    /// The name (FR-TAG-012, FR-TAG-014).
    #[must_use]
    pub const fn name(&self) -> &TagName {
        &self.name
    }

    /// The value; `None` is a simple tag, stored as `''`.
    #[must_use]
    pub const fn value(&self) -> Option<&TagValue> {
        self.value.as_ref()
    }

    /// The colour (FR-TAG-013, FR-TAG-015).
    #[must_use]
    pub const fn color(&self) -> Option<Color> {
        self.color
    }

    /// The description; column `description`.
    #[must_use]
    pub const fn desc(&self) -> Option<&LongText> {
        self.desc.as_ref()
    }
}

/// A tag (tags.md). Every field is editable (FR-TAG-009) under the rules of its type, so the
/// fields are public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Id, unique within the project.
    pub id: TagId,
    /// Name (FR-TAG-012, FR-TAG-014).
    pub name: TagName,
    /// Value; `None` is a simple tag, stored as `''`.
    pub value: Option<TagValue>,
    /// Colour (FR-TAG-013, FR-TAG-015).
    pub color: Option<Color>,
    /// Description; column `description`.
    pub desc: Option<LongText>,
}

impl Tag {
    /// The type of the tag: `scoped` with a `value`, `simple` without one (BR-TAG-004).
    #[must_use]
    pub const fn tag_type(&self) -> TagType {
        if self.value.is_some() {
            TagType::Scoped
        } else {
            TagType::Simple
        }
    }

    /// The written form of the tag: `name`, or `name::value` (BR-TAG-002).
    #[must_use]
    pub fn written(&self) -> String {
        self.written_form().to_string()
    }

    /// The written form of the tag (see [`Tag::written`]), written without a `String`.
    #[must_use]
    pub const fn written_form(&self) -> WrittenForm<'_> {
        WrittenForm(self)
    }

    /// The order of the written forms of two tags, in bytes (FR-VIEW-048), that of
    /// [`Tag::written`] without building them.
    #[must_use]
    pub fn cmp_written(&self, other: &Self) -> std::cmp::Ordering {
        fn bytes(tag: &Tag) -> impl Iterator<Item = u8> + '_ {
            let value = tag.value.as_ref().map(TagValue::as_str);
            let separator = value.map_or("", |_| "::");
            tag.name
                .as_str()
                .bytes()
                .chain(separator.bytes())
                .chain(value.unwrap_or_default().bytes())
        }
        bytes(self).cmp(bytes(other))
    }
}

/// The written form of a tag (BR-TAG-002), as a [`fmt::Display`]: `name` or `name::value`.
#[derive(Debug, Clone, Copy)]
pub struct WrittenForm<'a>(&'a Tag);

impl fmt::Display for WrittenForm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name.as_str())?;
        if let Some(value) = &self.0.value {
            f.write_str("::")?;
            f.write_str(value.as_str())?;
        }
        Ok(())
    }
}

/// A Sprint not yet stored: the [`Sprint`] without its id (DM3), built by [`NewSprint::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSprint {
    name: Name200,
    goal: Option<LongText>,
    startdt: UtcDate,
    enddt: UtcDate,
}

impl NewSprint {
    /// A Sprint in state `planned` (FR-SPR-003, FR-SPR-006). Refuses `enddt` earlier than
    /// `startdt` (FR-SPR-017).
    pub fn new(
        name: Name200,
        goal: Option<LongText>,
        startdt: UtcDate,
        enddt: UtcDate,
    ) -> Result<Self, EntityError> {
        check_sprint_dates(startdt, enddt)?;
        Ok(Self {
            name,
            goal,
            startdt,
            enddt,
        })
    }

    /// The name (FR-SPR-024).
    #[must_use]
    pub const fn name(&self) -> &Name200 {
        &self.name
    }

    /// The goal.
    #[must_use]
    pub const fn goal(&self) -> Option<&LongText> {
        self.goal.as_ref()
    }

    /// The start date (UTC).
    #[must_use]
    pub const fn startdt(&self) -> UtcDate {
        self.startdt
    }

    /// The end date (UTC), not earlier than `startdt` (FR-SPR-017).
    #[must_use]
    pub const fn enddt(&self) -> UtcDate {
        self.enddt
    }

    /// The state: always `planned` (FR-SPR-006).
    #[must_use]
    pub const fn state(&self) -> SprintState {
        SprintState::Planned
    }
}

/// A Sprint (sprints.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprint {
    /// Id, unique within the project.
    pub id: SprintId,
    name: Name200,
    goal: Option<LongText>,
    startdt: UtcDate,
    enddt: UtcDate,
    state: SprintState,
}

impl Sprint {
    /// Rebuilds a stored Sprint from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[must_use]
    pub const fn restore(
        id: SprintId,
        name: Name200,
        goal: Option<LongText>,
        startdt: UtcDate,
        enddt: UtcDate,
        state: SprintState,
    ) -> Self {
        Self {
            id,
            name,
            goal,
            startdt,
            enddt,
            state,
        }
    }

    /// The name (FR-SPR-024).
    #[must_use]
    pub const fn name(&self) -> &Name200 {
        &self.name
    }

    /// The name (FR-SPR-024), taken out of the consumed entity: a label moved into an output
    /// instead of copied (the Gantt view model, business-outputs.md).
    #[must_use]
    pub fn into_name(self) -> Name200 {
        self.name
    }

    /// The goal.
    #[must_use]
    pub const fn goal(&self) -> Option<&LongText> {
        self.goal.as_ref()
    }

    /// The start date (UTC).
    #[must_use]
    pub const fn startdt(&self) -> UtcDate {
        self.startdt
    }

    /// The end date (UTC), not earlier than `startdt` (FR-SPR-017).
    #[must_use]
    pub const fn enddt(&self) -> UtcDate {
        self.enddt
    }

    /// The state; changes only through [`Sprint::activate`] and [`Sprint::close`].
    #[must_use]
    pub const fn state(&self) -> SprintState {
        self.state
    }

    /// Whether the Sprint is closed: its fields and its assignments are frozen (FR-SPR-020,
    /// FR-SPR-022, FR-CLS-006).
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        matches!(self.state, SprintState::Closed)
    }

    /// Whether its state allows an edit (FR-SPR-022).
    #[must_use]
    pub const fn can_edit(&self) -> bool {
        !self.is_closed()
    }

    /// Whether its state allows [`Sprint::activate`] (FR-SPR-007).
    #[must_use]
    pub const fn can_activate(&self) -> bool {
        matches!(self.state, SprintState::Planned)
    }

    /// Whether its state allows [`Sprint::close`] (FR-SPR-007).
    #[must_use]
    pub const fn can_close(&self) -> bool {
        matches!(self.state, SprintState::Active)
    }

    /// Whether its state allows its deletion (FR-SPR-023). That no Work Item is assigned to it
    /// (FR-SPR-021) is checked by the business layer.
    #[must_use]
    pub const fn can_delete(&self) -> bool {
        !self.is_closed()
    }

    /// Refuses an edit that the state does not allow.
    const fn check_editable(&self) -> Result<(), EntityError> {
        if self.can_edit() {
            Ok(())
        } else {
            Err(EntityError::SprintFrozen)
        }
    }

    /// Renames the Sprint (FR-SPR-024). Refuses a closed Sprint (FR-SPR-022). Name uniqueness
    /// (FR-SPR-016) is enforced by the database.
    pub fn rename(&mut self, name: Name200) -> Result<(), EntityError> {
        self.check_editable()?;
        self.name = name;
        Ok(())
    }

    /// Sets or clears the goal. Refuses a closed Sprint (FR-SPR-022).
    pub fn set_goal(&mut self, goal: Option<LongText>) -> Result<(), EntityError> {
        self.check_editable()?;
        self.goal = goal;
        Ok(())
    }

    /// Sets both dates. Refuses a closed Sprint (FR-SPR-022) and `enddt` earlier than `startdt`
    /// (FR-SPR-017).
    pub fn set_dates(&mut self, startdt: UtcDate, enddt: UtcDate) -> Result<(), EntityError> {
        self.check_editable()?;
        check_sprint_dates(startdt, enddt)?;
        self.startdt = startdt;
        self.enddt = enddt;
        Ok(())
    }

    /// `planned → active` (FR-SPR-007). Any other current state is refused. At most one active
    /// Sprint (FR-SPR-008) is enforced by the database.
    pub const fn activate(&mut self) -> Result<(), EntityError> {
        self.transition(self.can_activate(), SprintState::Active)
    }

    /// `active → closed` (FR-SPR-007). Any other current state is refused. Closing requires
    /// every assigned Work Item to be closed (FR-SPR-009), checked by the business layer.
    pub const fn close(&mut self) -> Result<(), EntityError> {
        self.transition(self.can_close(), SprintState::Closed)
    }

    const fn transition(&mut self, allowed: bool, to: SprintState) -> Result<(), EntityError> {
        if allowed {
            self.state = to;
            Ok(())
        } else {
            Err(EntityError::SprintInvalidTransition {
                from: self.state,
                to,
            })
        }
    }
}

/// A Release not yet stored: the [`Release`] without its id (DM3), built by
/// [`NewRelease::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRelease {
    name: Name200,
    desc: Option<LongText>,
    plandt: Option<UtcDate>,
}

impl NewRelease {
    /// An unreleased Release: it takes no `releaseddt` (FR-REL-004, FR-REL-010, FR-REL-011,
    /// DM6).
    #[must_use]
    pub const fn new(name: Name200, desc: Option<LongText>, plandt: Option<UtcDate>) -> Self {
        Self { name, desc, plandt }
    }

    /// The name (FR-REL-021).
    #[must_use]
    pub const fn name(&self) -> &Name200 {
        &self.name
    }

    /// The description; column `description`.
    #[must_use]
    pub const fn desc(&self) -> Option<&LongText> {
        self.desc.as_ref()
    }

    /// The planned date (UTC).
    #[must_use]
    pub const fn plandt(&self) -> Option<UtcDate> {
        self.plandt
    }

    /// The release date: always `None`, a new Release is unreleased (DM6).
    #[must_use]
    pub const fn releaseddt(&self) -> Option<UtcDate> {
        None
    }
}

/// A Release (releases.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Id, unique within the project.
    pub id: ReleaseId,
    name: Name200,
    desc: Option<LongText>,
    plandt: Option<UtcDate>,
    releaseddt: Option<UtcDate>,
}

impl Release {
    /// Rebuilds a stored Release from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[must_use]
    pub const fn restore(
        id: ReleaseId,
        name: Name200,
        desc: Option<LongText>,
        plandt: Option<UtcDate>,
        releaseddt: Option<UtcDate>,
    ) -> Self {
        Self {
            id,
            name,
            desc,
            plandt,
            releaseddt,
        }
    }

    /// The name (FR-REL-021).
    #[must_use]
    pub const fn name(&self) -> &Name200 {
        &self.name
    }

    /// The name (FR-REL-021), taken out of the consumed entity: a label moved into an output
    /// instead of copied (the Gantt view model, business-outputs.md).
    #[must_use]
    pub fn into_name(self) -> Name200 {
        self.name
    }

    /// The description; column `description`.
    #[must_use]
    pub const fn desc(&self) -> Option<&LongText> {
        self.desc.as_ref()
    }

    /// The planned date (UTC).
    #[must_use]
    pub const fn plandt(&self) -> Option<UtcDate> {
        self.plandt
    }

    /// The release date; `None` while unreleased (FR-REL-004). Never cleared once set
    /// (FR-REL-014): there is no method that clears it.
    #[must_use]
    pub const fn releaseddt(&self) -> Option<UtcDate> {
        self.releaseddt
    }

    /// Whether the Release is released (FR-REL-004): its fields and its assignments are frozen
    /// (FR-REL-015, FR-REL-019, FR-CLS-006).
    #[must_use]
    pub const fn is_released(&self) -> bool {
        self.releaseddt.is_some()
    }

    /// The state of the Release (FR-REL-004).
    #[must_use]
    pub const fn state(&self) -> ReleaseState {
        if self.is_released() {
            ReleaseState::Released
        } else {
            ReleaseState::Unreleased
        }
    }

    /// Whether its state allows an edit (FR-REL-019).
    #[must_use]
    pub const fn can_edit(&self) -> bool {
        !self.is_released()
    }

    /// Whether its state allows [`Release::release`] (FR-REL-019).
    #[must_use]
    pub const fn can_release(&self) -> bool {
        !self.is_released()
    }

    /// Whether its state allows its deletion (FR-REL-020). That no Work Item is assigned to it
    /// (FR-REL-016) is checked by the business layer.
    #[must_use]
    pub const fn can_delete(&self) -> bool {
        !self.is_released()
    }

    /// Refuses an edit that the state does not allow.
    const fn check_editable(&self) -> Result<(), EntityError> {
        if self.can_edit() {
            Ok(())
        } else {
            Err(EntityError::ReleaseAlreadyReleased)
        }
    }

    /// Renames the Release (FR-REL-021). Refuses a released Release (FR-REL-019). Name
    /// uniqueness (FR-REL-012) is enforced by the database.
    pub fn rename(&mut self, name: Name200) -> Result<(), EntityError> {
        self.check_editable()?;
        self.name = name;
        Ok(())
    }

    /// Sets or clears the description. Refuses a released Release (FR-REL-019).
    pub fn set_desc(&mut self, desc: Option<LongText>) -> Result<(), EntityError> {
        self.check_editable()?;
        self.desc = desc;
        Ok(())
    }

    /// Sets or clears the planned date. Refuses a released Release (FR-REL-019).
    pub const fn set_plandt(&mut self, plandt: Option<UtcDate>) -> Result<(), EntityError> {
        if let Err(e) = self.check_editable() {
            return Err(e);
        }
        self.plandt = plandt;
        Ok(())
    }

    /// Releases on `date` (FR-REL-013). A released Release is refused (FR-REL-019). The open
    /// Work Item check (FR-REL-005) and `date` ≤ current UTC date (FR-REL-018) are checked by
    /// the business layer.
    pub const fn release(&mut self, date: UtcDate) -> Result<(), EntityError> {
        if !self.can_release() {
            return Err(EntityError::ReleaseAlreadyReleased);
        }
        self.releaseddt = Some(date);
        Ok(())
    }
}

/// A column of a Kanban board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardColumn {
    /// Id, unique within the project.
    pub id: BoardColumnId,
    board: BoardId,
    /// Kind: `open`, a tag, or `closed` (FR-KBN-002, FR-KBN-003).
    pub kind: BoardColumnKind,
    position: Option<u8>,
    wip_limit: Option<WipLimit>,
}

impl BoardColumn {
    /// Rebuilds a stored column (LA8, DM4); the data layer's rebuild path for a column read
    /// without its board. Validates nothing beyond the types.
    #[must_use]
    pub const fn restore(
        id: BoardColumnId,
        board: BoardId,
        kind: BoardColumnKind,
        position: Option<u8>,
        wip_limit: Option<WipLimit>,
    ) -> Self {
        Self {
            id,
            board,
            kind,
            position,
            wip_limit,
        }
    }

    /// The WIP limit; column `wip_limit`: `None` for `open` and `closed` and for a tag column
    /// without one (FR-KBN-036, D33). Changes only through [`Board::set_wip_limit`].
    #[must_use]
    pub const fn wip_limit(&self) -> Option<WipLimit> {
        self.wip_limit
    }

    /// The board; column `board_id`.
    #[must_use]
    pub const fn board(&self) -> BoardId {
        self.board
    }

    /// The position; column `position`: 1…n for the tag columns in order, `None` for `open` and
    /// `closed` (FR-KBN-023). Changes only through the [`Board`] methods.
    #[must_use]
    pub const fn position(&self) -> Option<u8> {
        self.position
    }
}

/// The position of the tag column at `index` (0-based) among the tag columns: `index + 1`.
/// Refuses an index whose position does not fit the column (FR-KBN-024 bounds it at
/// [`MAX_TAG_COLUMNS`]).
fn tag_position(index: usize) -> Result<u8, EntityError> {
    index
        .checked_add(1)
        .and_then(|p| u8::try_from(p).ok())
        .ok_or(EntityError::BoardTooManyTagColumns)
}

/// The tags of the tag columns of a board, in column order: refuses a tag given twice
/// (FR-KBN-020) and more than [`MAX_TAG_COLUMNS`] tags (FR-KBN-024).
pub fn check_tag_columns(tags: impl IntoIterator<Item = TagId>) -> Result<Vec<TagId>, EntityError> {
    let mut checked: Vec<TagId> = Vec::new();
    for tag in tags {
        if checked.contains(&tag) {
            return Err(EntityError::BoardDuplicateTagColumn(tag));
        }
        if checked.len() == MAX_TAG_COLUMNS {
            return Err(EntityError::BoardTooManyTagColumns);
        }
        checked.push(tag);
    }
    Ok(checked)
}

/// A board not yet stored: the [`Board`] without its ids (DM3), built by [`NewBoard::new`].
///
/// Its columns are `open`, one tag column per entry of [`NewBoard::tags`] in that order, and
/// `closed` (FR-KBN-002); [`NewBoard::columns`] gives them once the board has its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBoard {
    name: Name200,
    tags: Vec<TagId>,
}

impl NewBoard {
    /// A board with the columns `open`, one per tag in the given order, and `closed`
    /// (FR-KBN-002, FR-KBN-003, FR-KBN-023), under the refusals of [`check_tag_columns`].
    pub fn new(name: Name200, tags: impl IntoIterator<Item = TagId>) -> Result<Self, EntityError> {
        Ok(Self {
            name,
            tags: check_tag_columns(tags)?,
        })
    }

    /// The name (FR-KBN-022).
    #[must_use]
    pub const fn name(&self) -> &Name200 {
        &self.name
    }

    /// The tags of the intermediate columns, in column order (FR-KBN-023).
    #[must_use]
    pub fn tags(&self) -> &[TagId] {
        &self.tags
    }

    /// The columns to create once `create` has returned the board's id `board`: `open` (no
    /// position), each tag at positions 1…n in order, `closed` (no position) (FR-KBN-002,
    /// FR-KBN-023). The business layer creates each one.
    #[must_use]
    pub fn columns(&self, board: BoardId) -> Vec<NewBoardColumn> {
        let mut columns = Vec::with_capacity(self.tags.len() + 2);
        columns.push(NewBoardColumn {
            board,
            kind: BoardColumnKind::Open,
            position: None,
        });
        // `new` admits at most MAX_TAG_COLUMNS (50) tags, so every position fits `u8`.
        columns.extend(
            self.tags
                .iter()
                .zip(1..=u8::MAX)
                .map(|(tag, position)| NewBoardColumn {
                    board,
                    kind: BoardColumnKind::Tag(*tag),
                    position: Some(position),
                }),
        );
        columns.push(NewBoardColumn {
            board,
            kind: BoardColumnKind::Closed,
            position: None,
        });
        columns
    }
}

/// A board column not yet stored (DM3), from [`NewBoard::columns`] or
/// [`Board::add_tag_column`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewBoardColumn {
    board: BoardId,
    kind: BoardColumnKind,
    position: Option<u8>,
}

impl NewBoardColumn {
    /// The board; column `board_id`.
    #[must_use]
    pub const fn board(&self) -> BoardId {
        self.board
    }

    /// The kind; columns `kind` and `tag_id`.
    #[must_use]
    pub const fn kind(&self) -> BoardColumnKind {
        self.kind
    }

    /// The position; column `position`: 1…n for a tag column, `None` for `open` and `closed`.
    #[must_use]
    pub const fn position(&self) -> Option<u8> {
        self.position
    }
}

/// The side of its neighbour on which a moved element is placed: a card (FR-KBN-026) or a tag
/// column (FR-KBN-070).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Immediately before the neighbour.
    Before,
    /// Immediately after the neighbour.
    After,
}

/// A Kanban board with its columns (kanban-boards.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// Id, unique within the project.
    pub id: BoardId,
    /// Name (FR-KBN-022).
    pub name: Name200,
    columns: Vec<BoardColumn>,
}

impl Board {
    /// Rebuilds a stored board (LA8, DM4): `open`, the tag columns `(id, tag, position,
    /// wip_limit)` in `position` order, then `closed`, so the shape of FR-KBN-002 always holds.
    /// Refuses a repeated tag (FR-KBN-020).
    pub fn restore(
        id: BoardId,
        name: Name200,
        open: BoardColumnId,
        tags: impl IntoIterator<Item = (BoardColumnId, TagId, u8, Option<WipLimit>)>,
        closed: BoardColumnId,
    ) -> Result<Self, EntityError> {
        let mut tags: Vec<(BoardColumnId, TagId, u8, Option<WipLimit>)> =
            tags.into_iter().collect();
        tags.sort_by_key(|&(_, _, position, _)| position);
        let mut columns = Vec::with_capacity(tags.len() + 2);
        columns.push(BoardColumn {
            id: open,
            board: id,
            kind: BoardColumnKind::Open,
            position: None,
            wip_limit: None,
        });
        for (column, tag, position, wip_limit) in tags {
            check_new_tag(&columns, tag)?;
            columns.push(BoardColumn {
                id: column,
                board: id,
                kind: BoardColumnKind::Tag(tag),
                position: Some(position),
                wip_limit,
            });
        }
        columns.push(BoardColumn {
            id: closed,
            board: id,
            kind: BoardColumnKind::Closed,
            position: None,
            wip_limit: None,
        });
        Ok(Self { id, name, columns })
    }

    /// The columns in order: `open`, the tag columns, `closed` (FR-KBN-002).
    #[must_use]
    pub fn columns(&self) -> &[BoardColumn] {
        &self.columns
    }

    /// The tag columns, between `open` and `closed`.
    fn tag_columns(&self) -> &[BoardColumn] {
        // Every constructor builds `open` first and `closed` last, so `columns.len() >= 2`.
        self.columns
            .get(1..self.columns.len().saturating_sub(1))
            .unwrap_or_default()
    }

    /// The tags that define the tag columns, in column order (FR-KBN-023).
    #[must_use]
    pub fn tags(&self) -> Vec<TagId> {
        self.tag_columns()
            .iter()
            .filter_map(|c| c.kind.tag_id())
            .collect()
    }

    /// The index of the tag column `column` among the tag columns. Refuses `open` and `closed`
    /// (FR-KBN-002) and a column not on the board
    /// ([`EntityError::BoardColumnNotOnBoard`], no requirement).
    fn tag_column_index(&self, column: BoardColumnId) -> Result<usize, EntityError> {
        self.tag_columns()
            .iter()
            .position(|c| c.id == column)
            .ok_or_else(|| {
                if self.columns.iter().any(|c| c.id == column) {
                    EntityError::BoardFixedColumn(column)
                } else {
                    EntityError::BoardColumnNotOnBoard(column)
                }
            })
    }

    /// `tags` with the tag columns from `from` (0-based) on at position `index + 1 + shift`,
    /// where `index` is their index in `tags`. Changes nothing on refusal.
    fn renumbered(
        tags: &[BoardColumn],
        from: usize,
        shift: usize,
    ) -> Result<Vec<BoardColumn>, EntityError> {
        let mut renumbered = tags.to_vec();
        for (index, column) in renumbered.iter_mut().enumerate().skip(from) {
            column.position = Some(tag_position(index + shift)?);
        }
        Ok(renumbered)
    }

    /// Replaces the tag columns with `tags` and returns those that existed before with another
    /// position, with their new position, in column order.
    fn replace_tag_columns(&mut self, tags: Vec<BoardColumn>) -> Vec<BoardColumn> {
        let old = self.tag_columns();
        let moved = tags
            .iter()
            .filter(|new| {
                old.iter()
                    .any(|column| column.id == new.id && column.position != new.position)
            })
            .copied()
            .collect();
        let mut columns = Vec::with_capacity(tags.len() + 2);
        columns.extend(self.columns.first().copied());
        columns.extend(tags);
        columns.extend(self.columns.last().copied());
        self.columns = columns;
        moved
    }

    /// The tag column to create for `tag` at `index`, with position `index + 1` (FR-KBN-003,
    /// FR-KBN-023), and the existing columns whose position changed: the tag columns from
    /// `index` on move up one position. The business layer creates the new column and updates
    /// the moved ones. The new column is not part of this board until it is read back.
    ///
    /// `index` counts from 0 among the tag columns and accepts `0..=n`, where n is the number of
    /// tag columns: `0` puts the column first, n appends it after the last one.
    ///
    /// Refuses a tag that already defines a column of the board (FR-KBN-020), a board that
    /// already has [`MAX_TAG_COLUMNS`] tag columns (FR-KBN-024), and `index` > n (FR-KBN-023).
    pub fn add_tag_column(
        &mut self,
        tag: TagId,
        index: usize,
    ) -> Result<(NewBoardColumn, Vec<BoardColumn>), EntityError> {
        let tag_columns = self.tag_columns();
        check_new_tag(tag_columns, tag)?;
        if tag_columns.len() >= MAX_TAG_COLUMNS {
            return Err(EntityError::BoardTooManyTagColumns);
        }
        if index > tag_columns.len() {
            return Err(EntityError::BoardColumnIndexOutOfRange {
                index,
                tag_columns: tag_columns.len(),
            });
        }
        let position = tag_position(index)?;
        let tags = Self::renumbered(tag_columns, index, 1)?;
        let moved = self.replace_tag_columns(tags);
        let new = NewBoardColumn {
            board: self.id,
            kind: BoardColumnKind::Tag(tag),
            position: Some(position),
        };
        Ok((new, moved))
    }

    /// Removes a tag column (FR-KBN-003) and returns the columns whose position changed: the
    /// tag columns after it move down one position. The business layer deletes the column and
    /// updates the moved ones. Refuses `open` and `closed` (FR-KBN-002). A column not on the
    /// board is not found ([`EntityError::BoardColumnNotOnBoard`], no requirement).
    pub fn remove_tag_column(
        &mut self,
        column: BoardColumnId,
    ) -> Result<Vec<BoardColumn>, EntityError> {
        let at = self.tag_column_index(column)?;
        let mut tags = self.tag_columns().to_vec();
        tags.remove(at);
        let tags = Self::renumbered(&tags, at, 0)?;
        Ok(self.replace_tag_columns(tags))
    }

    /// Moves the tag column `column` immediately before or after the tag column `anchor`, or
    /// after the last tag column when `anchor` is the column itself or not a tag column of the
    /// board (FR-KBN-047, FR-KBN-070, FR-KBN-084). The other tag columns keep their order.
    /// Returns the columns whose position changed, for the business layer to update. Refuses
    /// `column` as [`Self::remove_tag_column`] does.
    pub fn move_tag_column(
        &mut self,
        column: BoardColumnId,
        anchor: BoardColumnId,
        place: Place,
    ) -> Result<Vec<BoardColumn>, EntityError> {
        let at = self.tag_column_index(column)?;
        let mut tags = self.tag_columns().to_vec();
        let moved = tags.remove(at);
        let to = tags
            .iter()
            .position(|c| c.id == anchor)
            .map_or(tags.len(), |index| match place {
                Place::Before => index,
                Place::After => index + 1,
            });
        tags.insert(to, moved);
        let tags = Self::renumbered(&tags, 0, 0)?;
        Ok(self.replace_tag_columns(tags))
    }

    /// Sets the order of the tag columns and their positions 1…n (FR-KBN-023); `open` and
    /// `closed` stay first and last (FR-KBN-002). Returns the columns whose position changed,
    /// for the business layer to update. Refuses any `order` that is not a permutation of the
    /// board's tag column ids.
    pub fn reorder_tag_columns(
        &mut self,
        order: &[BoardColumnId],
    ) -> Result<Vec<BoardColumn>, EntityError> {
        let tag_columns = self.tag_columns();
        if order.len() != tag_columns.len() {
            return Err(EntityError::BoardOrderNotPermutation);
        }
        let mut reordered = Vec::with_capacity(order.len());
        for (i, id) in order.iter().enumerate() {
            let repeated = order.get(..i).is_some_and(|seen| seen.contains(id));
            match tag_columns.iter().find(|c| c.id == *id) {
                Some(column) if !repeated => reordered.push(*column),
                _ => return Err(EntityError::BoardOrderNotPermutation),
            }
        }
        let tags = Self::renumbered(&reordered, 0, 0)?;
        Ok(self.replace_tag_columns(tags))
    }

    /// Sets (`Some`) or clears (`None`) the WIP limit of the tag column `column` (FR-KBN-036).
    /// Returns the column as changed, for the business layer to update, with its previous
    /// limit; `None` when the limit is already `limit`, so that no write and no audit entry
    /// follow (FR-KBN-039). Refuses `open` and `closed`
    /// ([`EntityError::BoardWipLimitNotSettable`]); a column not on the board is not found
    /// ([`EntityError::BoardColumnNotOnBoard`]).
    pub fn set_wip_limit(
        &mut self,
        column: BoardColumnId,
        limit: Option<WipLimit>,
    ) -> Result<Option<(BoardColumn, Option<WipLimit>)>, EntityError> {
        let Some(found) = self.columns.iter_mut().find(|c| c.id == column) else {
            return Err(EntityError::BoardColumnNotOnBoard(column));
        };
        if !matches!(found.kind, BoardColumnKind::Tag(_)) {
            return Err(EntityError::BoardWipLimitNotSettable(column));
        }
        if found.wip_limit == limit {
            return Ok(None);
        }
        let before = found.wip_limit;
        found.wip_limit = limit;
        Ok(Some((*found, before)))
    }
}

/// Project settings; row `project_settings.id = 1`, created by project provisioning. Edited
/// only by an `owner` or an administrator (FR-PRJ-010), checked by the business layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettings {
    /// Project description; column `description`.
    pub desc: Option<LongText>,
}

/// One field changed by an operation, as a `modify` audit entry records it (FR-AUD-017…021;
/// domain-model.md `AuditEntry`, DM9). `field` is the API name of web-api.md Audit entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditChange {
    field: &'static str,
    detail: ChangeDetail,
}

impl AuditChange {
    /// A field with its previous and new value (FR-AUD-018).
    #[must_use]
    pub const fn values(field: &'static str, before: AuditValue, after: AuditValue) -> Self {
        Self {
            field,
            detail: ChangeDetail::Values { before, after },
        }
    }

    /// A long-text field, by name only (FR-AUD-019).
    #[must_use]
    pub const fn name_only(field: &'static str) -> Self {
        Self {
            field,
            detail: ChangeDetail::NameOnly,
        }
    }

    /// The card order of a board column, naming the column (FR-AUD-019, FR-KBN-015).
    #[must_use]
    pub const fn card_order(column: BoardColumnId) -> Self {
        Self {
            field: FIELD_CARD_ORDER,
            detail: ChangeDetail::CardOrder { column },
        }
    }

    /// The board column of a moved card: the board, the source and the target column
    /// (FR-AUD-021).
    #[must_use]
    pub const fn board_column(board: BoardId, before: BoardColumnId, after: BoardColumnId) -> Self {
        Self {
            field: FIELD_BOARD_COLUMN,
            detail: ChangeDetail::BoardColumn {
                board,
                before,
                after,
            },
        }
    }

    /// The WIP limit of the tag column defined by `tag`, with its previous and new value, an
    /// absent value standing for no WIP limit (FR-KBN-039).
    #[must_use]
    pub const fn wip_limit(tag: TagId, before: Option<WipLimit>, after: Option<WipLimit>) -> Self {
        Self {
            field: FIELD_WIP_LIMIT,
            detail: ChangeDetail::WipLimit { tag, before, after },
        }
    }

    /// The field's API name.
    #[must_use]
    pub const fn field(&self) -> &'static str {
        self.field
    }

    /// What the entry records of the change.
    #[must_use]
    pub const fn detail(&self) -> &ChangeDetail {
        &self.detail
    }
}

/// The API name of the card order of a column (web-api.md Audit entries).
pub const FIELD_CARD_ORDER: &str = "card_order";
/// The API name of the board column of a moved card (web-api.md Audit entries).
pub const FIELD_BOARD_COLUMN: &str = "board_column";
/// The API name of the WIP limit of a tag column (web-api.md Audit entries; FR-KBN-039).
pub const FIELD_WIP_LIMIT: &str = "wip_limit";

/// What a `modify` entry records of one changed field (DM9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeDetail {
    /// The previous and the new value (FR-AUD-018).
    Values {
        /// The previous value.
        before: AuditValue,
        /// The new value.
        after: AuditValue,
    },
    /// A long-text field: the name only, no value can be represented (FR-AUD-019).
    NameOnly,
    /// The card order of a column (FR-AUD-019, FR-KBN-015).
    CardOrder {
        /// The reordered column.
        column: BoardColumnId,
    },
    /// The board column of a moved card (FR-AUD-021).
    BoardColumn {
        /// The board of the move.
        board: BoardId,
        /// The source column.
        before: BoardColumnId,
        /// The target column.
        after: BoardColumnId,
    },
    /// The WIP limit of a tag column, naming the tag that defines it (FR-KBN-039).
    WipLimit {
        /// The tag of the column.
        tag: TagId,
        /// The previous limit; `None`: no limit.
        before: Option<WipLimit>,
        /// The new limit; `None`: no limit.
        after: Option<WipLimit>,
    },
}

/// A previous or new value of a changed field, in the field's own form (FR-AUD-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditValue {
    /// An absent value.
    Absent,
    /// A boolean (`admin`, `revoked`).
    Bool(bool),
    /// A reference by `id`, as stored.
    Id(u32),
    /// A set of ids in ascending order (tags, blocking links) or an ordered list (a board's
    /// columns), per the field.
    Ids(Vec<u32>),
    /// A text (names, `email`, a tag's `value`).
    Text(String),
    /// An enumeration literal (`state`, `role`).
    Literal(&'static str),
    /// A calendar date.
    Date(UtcDate),
    /// A whole-second date-time.
    DateTime(UtcDateTime),
    /// A millisecond date-time (FR-PLT-009).
    DateTimeMs(UtcDateTimeMs),
    /// A colour.
    Color(Color),
}

/// The kind of a field of an audited entity: how its change is recorded (web-api.md Audit
/// entries, field table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditFieldKind {
    /// [`AuditValue::Bool`].
    Bool,
    /// [`AuditValue::Id`].
    Id,
    /// [`AuditValue::Ids`].
    Ids,
    /// [`AuditValue::Text`].
    Text,
    /// [`AuditValue::Literal`], one of these literals.
    Literal(&'static [&'static str]),
    /// [`AuditValue::Date`].
    Date,
    /// [`AuditValue::DateTime`].
    DateTime,
    /// [`AuditValue::DateTimeMs`].
    DateTimeMs,
    /// [`AuditValue::Color`].
    Color,
    /// [`ChangeDetail::NameOnly`] (FR-AUD-019).
    NameOnly,
    /// [`ChangeDetail::CardOrder`].
    CardOrder,
    /// [`ChangeDetail::BoardColumn`].
    BoardColumn,
    /// [`ChangeDetail::WipLimit`].
    WipLimit,
}

/// One field of an audited entity, in the entity's field order (web-api.md Audit entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditField {
    /// The API name.
    pub name: &'static str,
    /// How a change of it is recorded.
    pub kind: AuditFieldKind,
}

const fn field(name: &'static str, kind: AuditFieldKind) -> AuditField {
    AuditField { name, kind }
}

/// The literals of a user's `state` (FR-IDN-010, FR-IDN-015).
pub const USER_STATES: &[&str] = &["active", "deactivated"];

/// The fields of a Work Item entry, in order (web-api.md Audit entries).
pub const WORK_ITEM_FIELDS: &[AuditField] = &[
    field("title", AuditFieldKind::Text),
    field("desc", AuditFieldKind::NameOnly),
    field("parent", AuditFieldKind::Id),
    field("planstart", AuditFieldKind::Date),
    field("planend", AuditFieldKind::Date),
    field("starteddt", AuditFieldKind::DateTimeMs),
    field("closeddt", AuditFieldKind::DateTimeMs),
    field("sprint", AuditFieldKind::Id),
    field("release", AuditFieldKind::Id),
    field("assignee", AuditFieldKind::Id),
    field("tags", AuditFieldKind::Ids),
    field("blocked_by", AuditFieldKind::Ids),
    field("blocks", AuditFieldKind::Ids),
    field(FIELD_BOARD_COLUMN, AuditFieldKind::BoardColumn),
];
const COMMENT_FIELDS: &[AuditField] = &[
    field("text", AuditFieldKind::NameOnly),
    field("editeddt", AuditFieldKind::DateTime),
];
const TAG_FIELDS: &[AuditField] = &[
    field("name", AuditFieldKind::Text),
    field("value", AuditFieldKind::Text),
    field("color", AuditFieldKind::Color),
    field("desc", AuditFieldKind::NameOnly),
];
const BOARD_FIELDS: &[AuditField] = &[
    field("name", AuditFieldKind::Text),
    field("columns", AuditFieldKind::Ids),
    field(FIELD_WIP_LIMIT, AuditFieldKind::WipLimit),
    field(FIELD_CARD_ORDER, AuditFieldKind::CardOrder),
];
const SPRINT_FIELDS: &[AuditField] = &[
    field("name", AuditFieldKind::Text),
    field("goal", AuditFieldKind::NameOnly),
    field("startdt", AuditFieldKind::Date),
    field("enddt", AuditFieldKind::Date),
    field("state", AuditFieldKind::Literal(SprintState::LITERALS)),
];
const RELEASE_FIELDS: &[AuditField] = &[
    field("name", AuditFieldKind::Text),
    field("desc", AuditFieldKind::NameOnly),
    field("plandt", AuditFieldKind::Date),
    field("releaseddt", AuditFieldKind::Date),
];
const PROJECT_FIELDS: &[AuditField] = &[field("desc", AuditFieldKind::NameOnly)];
const USER_FIELDS: &[AuditField] = &[
    field("name", AuditFieldKind::Text),
    field("email", AuditFieldKind::Text),
    field("displayname", AuditFieldKind::Text),
    field("photo", AuditFieldKind::NameOnly),
    field("admin", AuditFieldKind::Bool),
    field("state", AuditFieldKind::Literal(USER_STATES)),
];
const ROLE_FIELDS: &[AuditField] = &[field("role", AuditFieldKind::Literal(Role::LITERALS))];
const TOKEN_FIELDS: &[AuditField] = &[field("revoked", AuditFieldKind::Bool)];

/// An entity named by an audit entry, with the fields a `modify` entry may list (web-api.md
/// Audit entries).
pub trait AuditEntity: Copy {
    /// The fields of a `modify` entry on this entity, in their order.
    fn audit_fields(self) -> &'static [AuditField];

    /// The field named `name`, if the entity has it.
    fn audit_field(self, name: &str) -> Option<&'static AuditField> {
        self.audit_fields().iter().find(|f| f.name == name)
    }
}

impl AuditEntity for ProjectAuditEntity {
    fn audit_fields(self) -> &'static [AuditField] {
        match self {
            Self::WorkItem => WORK_ITEM_FIELDS,
            Self::Comment => COMMENT_FIELDS,
            Self::Tag => TAG_FIELDS,
            Self::Board => BOARD_FIELDS,
            Self::Sprint => SPRINT_FIELDS,
            Self::Release => RELEASE_FIELDS,
            Self::Project => PROJECT_FIELDS,
        }
    }
}

impl AuditEntity for PlatformAuditEntity {
    fn audit_fields(self) -> &'static [AuditField] {
        match self {
            // Central `project` entries are `create` and `delete` only (FR-AUD-007).
            Self::Project => &[],
            Self::User => USER_FIELDS,
            Self::Role => ROLE_FIELDS,
            Self::Token => TOKEN_FIELDS,
        }
    }
}

/// Checks `changes` against `action` (DM9): `None` for `create` and `delete`, a non-empty list
/// for `modify`.
fn check_changes(action: AuditAction, changes: Option<&[AuditChange]>) -> Result<(), EntityError> {
    match (action, changes) {
        (AuditAction::Create | AuditAction::Delete, None) => Ok(()),
        (AuditAction::Modify, Some(list)) if !list.is_empty() => Ok(()),
        _ => Err(EntityError::AuditChangesMismatch),
    }
}

/// An audit entry not yet stored: the [`AuditEntry`] without its id (DM3), built by
/// [`NewAuditEntry::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAuditEntry<E> {
    createddt: UtcDateTimeMs,
    user: UserId,
    deviceid: DeviceId,
    action: AuditAction,
    entity: E,
    entityid: u32,
    changes: Option<Vec<AuditChange>>,
}

impl<E: Copy> NewAuditEntry<E> {
    /// An audit entry (FR-AUD-002, FR-AUD-005, FR-AUD-007, FR-AUD-014, FR-AUD-017). One
    /// `createddt` per operation is the business layer's (L5).
    ///
    /// # Errors
    ///
    /// [`EntityError::AuditChangesMismatch`] for `Some` changes on a `create` or `delete`, and
    /// for `None` or an empty list on a `modify` (DM9).
    pub fn new(
        createddt: UtcDateTimeMs,
        user: UserId,
        deviceid: DeviceId,
        action: AuditAction,
        entity: E,
        entityid: u32,
        changes: Option<Vec<AuditChange>>,
    ) -> Result<Self, EntityError> {
        check_changes(action, changes.as_deref())?;
        Ok(Self {
            createddt,
            user,
            deviceid,
            action,
            entity,
            entityid,
            changes,
        })
    }

    /// Date-time of the action (UTC, milliseconds; FR-AUD-020).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTimeMs {
        self.createddt
    }

    /// Acting user; column `user_id`.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// Device of the action (FR-AUD-005).
    #[must_use]
    pub const fn deviceid(&self) -> &DeviceId {
        &self.deviceid
    }

    /// Action.
    #[must_use]
    pub const fn action(&self) -> AuditAction {
        self.action
    }

    /// Kind of the entity acted on.
    #[must_use]
    pub const fn entity(&self) -> E {
        self.entity
    }

    /// Id of the entity named by `entity`.
    #[must_use]
    pub const fn entityid(&self) -> u32 {
        self.entityid
    }

    /// The changed fields of a `modify` entry; `None` for `create` and `delete`.
    #[must_use]
    pub fn changes(&self) -> Option<&[AuditChange]> {
        self.changes.as_deref()
    }
}

/// An audit entry of the project log (`E = ProjectAuditEntity`) or of the platform log
/// (`E = PlatformAuditEntity`). Every field but the id is private and no method changes it, so
/// an entry is immutable in memory (FR-AUD-006). A long-text field holds no value
/// ([`ChangeDetail::NameOnly`], FR-AUD-019).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<E> {
    /// Id.
    pub id: AuditEntryId,
    createddt: UtcDateTimeMs,
    user: UserId,
    deviceid: DeviceId,
    action: AuditAction,
    entity: E,
    entityid: u32,
    changes: Option<Vec<AuditChange>>,
}

impl<E: Copy> AuditEntry<E> {
    /// Rebuilds a stored audit entry from typed values (LA8, DM4). Validates nothing beyond the
    /// types: a `modify` entry written before the migration has `None` changes (TOQ-051).
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per column of the stored row (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        id: AuditEntryId,
        createddt: UtcDateTimeMs,
        user: UserId,
        deviceid: DeviceId,
        action: AuditAction,
        entity: E,
        entityid: u32,
        changes: Option<Vec<AuditChange>>,
    ) -> Self {
        Self {
            id,
            createddt,
            user,
            deviceid,
            action,
            entity,
            entityid,
            changes,
        }
    }

    /// Date-time of the action (UTC, milliseconds; FR-AUD-020).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTimeMs {
        self.createddt
    }

    /// Acting user; column `user_id`.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// Device of the action (FR-AUD-005).
    #[must_use]
    pub const fn deviceid(&self) -> &DeviceId {
        &self.deviceid
    }

    /// Action.
    #[must_use]
    pub const fn action(&self) -> AuditAction {
        self.action
    }

    /// Kind of the entity acted on.
    #[must_use]
    pub const fn entity(&self) -> E {
        self.entity
    }

    /// Id of the entity named by `entity`.
    #[must_use]
    pub const fn entityid(&self) -> u32 {
        self.entityid
    }

    /// The changed fields: `None` for `create` and `delete`, and for a `modify` entry written
    /// before the migration (TOQ-051).
    #[must_use]
    pub fn changes(&self) -> Option<&[AuditChange]> {
        self.changes.as_deref()
    }
}

// ---------------------------------------------------------------------------------------------
// Link tables (project database)
// ---------------------------------------------------------------------------------------------

/// Key of a [`Blocking`] (R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockingKey {
    /// The blocking Issue; column `blocker_id`.
    pub blocker: WorkItemId,
    /// The blocked Work Item; column `blocked_id`.
    pub blocked: WorkItemId,
}

/// A blocking link: an Issue blocking a Work Item (FR-WI-009, FR-WI-017); table `blockings`.
/// `blocker_kind` is a persistence-only copy, always `issue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Blocking {
    blocker: WorkItemId,
    blocked: WorkItemId,
}

#[expect(
    clippy::similar_names,
    reason = "`blocker` and `blocked` are the field names of domain-model.md Link tables"
)]
impl Blocking {
    /// A blocking link; `blocker` is the blocking Work Item's id and kind. Refuses a blocker
    /// that is not an Issue and `blocker` = `blocked` (FR-WI-009). Cycles and closed-state
    /// rules (FR-WI-023, FR-CLS-004) are checked by the business layer.
    pub const fn new(
        blocker: (WorkItemId, WorkItemKind),
        blocked: WorkItemId,
    ) -> Result<Self, EntityError> {
        let (blocker, kind) = blocker;
        if !kind.may_block() {
            return Err(EntityError::BlockerNotIssue(kind));
        }
        if blocker.get() == blocked.get() {
            return Err(EntityError::SelfBlock);
        }
        Ok(Self { blocker, blocked })
    }

    /// Rebuilds a stored blocking link (LA8, DM4). Validates nothing beyond the types.
    #[must_use]
    pub const fn restore(blocker: WorkItemId, blocked: WorkItemId) -> Self {
        Self { blocker, blocked }
    }

    /// The blocking Issue.
    #[must_use]
    pub const fn blocker(&self) -> WorkItemId {
        self.blocker
    }

    /// The blocked Work Item.
    #[must_use]
    pub const fn blocked(&self) -> WorkItemId {
        self.blocked
    }

    /// The key (R3).
    #[must_use]
    pub const fn key(&self) -> BlockingKey {
        BlockingKey {
            blocker: self.blocker,
            blocked: self.blocked,
        }
    }
}

/// Key of a [`WorkItemTag`] (R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkItemTagKey {
    /// The Work Item; column `work_item_id`.
    pub wiid: WorkItemId,
    /// The tag; column `tag_id`.
    pub tag: TagId,
}

/// A tag applied to a Work Item (FR-TAG-005); table `work_item_tags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkItemTag {
    wiid: WorkItemId,
    tag: TagId,
}

impl WorkItemTag {
    /// A tag assignment (FR-TAG-005). No rule beyond the types; a repeated assignment
    /// (FR-TAG-006) is refused by the database.
    #[must_use]
    pub const fn new(wiid: WorkItemId, tag: TagId) -> Self {
        Self { wiid, tag }
    }

    /// Rebuilds a stored tag assignment (LA8, DM4). Validates nothing beyond the types.
    #[must_use]
    pub const fn restore(wiid: WorkItemId, tag: TagId) -> Self {
        Self { wiid, tag }
    }

    /// The Work Item.
    #[must_use]
    pub const fn wiid(&self) -> WorkItemId {
        self.wiid
    }

    /// The tag.
    #[must_use]
    pub const fn tag(&self) -> TagId {
        self.tag
    }

    /// The key (R3).
    #[must_use]
    pub const fn key(&self) -> WorkItemTagKey {
        WorkItemTagKey {
            wiid: self.wiid,
            tag: self.tag,
        }
    }
}

/// Key of a [`BoardCard`] (R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoardCardKey {
    /// The column; column `column_id`.
    pub column: BoardColumnId,
    /// The Work Item; column `work_item_id`.
    pub wiid: WorkItemId,
}

/// The persisted place of a Work Item in a board column (FR-KBN-015, FR-KBN-021); table
/// `board_cards`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoardCard {
    column: BoardColumnId,
    wiid: WorkItemId,
    position: u32,
}

impl BoardCard {
    /// A card entering `column`; `position` is computed by the business layer
    /// (`MAX(position) + 1`, FR-KBN-021).
    #[must_use]
    pub const fn new(column: BoardColumnId, wiid: WorkItemId, position: u32) -> Self {
        Self {
            column,
            wiid,
            position,
        }
    }

    /// Rebuilds a stored card (LA8, DM4). Validates nothing beyond the types.
    #[must_use]
    pub const fn restore(column: BoardColumnId, wiid: WorkItemId, position: u32) -> Self {
        Self {
            column,
            wiid,
            position,
        }
    }

    /// The column.
    #[must_use]
    pub const fn column(&self) -> BoardColumnId {
        self.column
    }

    /// The Work Item.
    #[must_use]
    pub const fn wiid(&self) -> WorkItemId {
        self.wiid
    }

    /// The position within the column; ties are ordered by Work Item id.
    #[must_use]
    pub const fn position(&self) -> u32 {
        self.position
    }

    /// Sets the position for a manual reorder; the business layer renumbers the column `1…n`
    /// (FR-KBN-015).
    pub const fn set_position(&mut self, position: u32) {
        self.position = position;
    }

    /// The key (R3).
    #[must_use]
    pub const fn key(&self) -> BoardCardKey {
        BoardCardKey {
            column: self.column,
            wiid: self.wiid,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Central database
// ---------------------------------------------------------------------------------------------

/// A user profile not yet stored: the [`User`] without its id (DM3), built by
/// [`NewUser::from_idp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewUser {
    idp: IdpSubject,
    name: Option<String>,
    email: Option<String>,
    is_admin: bool,
}

impl NewUser {
    /// The profile created at first login (FR-IDN-004, FR-IDN-017). `name` and `email` are the
    /// Identity Provider values, accepted without validation and truncated to their first 64
    /// code points; an absent value stays absent (FR-IDN-023). No `displayname`, no `photo`,
    /// not deactivated. `is_admin` is true only under the first-administrator rule
    /// (FR-ACC-012), decided by the business layer.
    #[must_use]
    pub fn from_idp(
        idp: IdpSubject,
        name: Option<&str>,
        email: Option<&str>,
        is_admin: bool,
    ) -> Self {
        Self {
            idp,
            name: truncate_idp_value(name),
            email: truncate_idp_value(email),
            is_admin,
        }
    }

    /// The Identity Provider subject (FR-IDN-003). Internal (FR-IDN-027).
    #[must_use]
    pub const fn idp(&self) -> &IdpSubject {
        &self.idp
    }

    /// The name, at most 64 code points (FR-IDN-023).
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The e-mail, at most 64 code points (FR-IDN-023).
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }

    /// The display name: always `None` at first login.
    #[must_use]
    pub const fn displayname(&self) -> Option<&Name200> {
        None
    }

    /// The photo key: always `None` at first login.
    #[must_use]
    pub const fn photo(&self) -> Option<PhotoKey> {
        None
    }

    /// Whether the user is a platform administrator (FR-ACC-012).
    #[must_use]
    pub const fn is_admin(&self) -> bool {
        self.is_admin
    }

    /// Whether the user is deactivated: always `false` for a new profile.
    #[must_use]
    pub const fn is_deactivated(&self) -> bool {
        false
    }
}

/// A user profile (users-and-identity.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// Id: the only external designation of the user (FR-IDN-025, FR-IDN-026).
    pub id: UserId,
    idp: IdpSubject,
    name: Option<String>,
    email: Option<String>,
    /// Display name (FR-IDN-022).
    pub displayname: Option<Name200>,
    /// Photo key; column `photo_key`.
    pub photo: Option<PhotoKey>,
    is_admin: bool,
    is_deactivated: bool,
}

impl User {
    /// Rebuilds a stored user from typed values (LA8, DM4). Validates nothing beyond the types.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per column of the stored row (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        id: UserId,
        idp: IdpSubject,
        name: Option<String>,
        email: Option<String>,
        displayname: Option<Name200>,
        photo: Option<PhotoKey>,
        is_admin: bool,
        is_deactivated: bool,
    ) -> Self {
        Self {
            id,
            idp,
            name,
            email,
            displayname,
            photo,
            is_admin,
            is_deactivated,
        }
    }

    /// The Identity Provider subject, the immutable identity key (FR-IDN-003, BR-IDN-001).
    /// Internal: never returned by project-level operations, user search or token reads
    /// (FR-IDN-027).
    #[must_use]
    pub const fn idp(&self) -> &IdpSubject {
        &self.idp
    }

    /// The name: an Identity Provider value truncated to 64 code points (FR-IDN-023) or a
    /// planner edit (FR-IDN-022).
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The e-mail: an Identity Provider value truncated to 64 code points (FR-IDN-023) or a
    /// planner edit (FR-IDN-022).
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }

    /// Whether the user is a platform administrator.
    #[must_use]
    pub const fn is_admin(&self) -> bool {
        self.is_admin
    }

    /// Whether the user is deactivated.
    #[must_use]
    pub const fn is_deactivated(&self) -> bool {
        self.is_deactivated
    }

    /// The state of the user: `deactivated`, or `active` otherwise.
    #[must_use]
    pub const fn state(&self) -> UserState {
        if self.is_deactivated {
            UserState::Deactivated
        } else {
            UserState::Active
        }
    }

    /// Planner edit of the name (FR-IDN-007, FR-IDN-022); `None` clears it.
    pub fn set_name(&mut self, name: Option<Name64>) {
        self.name = name.map(|n| n.as_str().to_owned());
    }

    /// Planner edit of the e-mail (FR-IDN-008, FR-IDN-022); `None` clears it.
    pub fn set_email(&mut self, email: Option<Email>) {
        self.email = email.map(|e| e.as_str().to_owned());
    }

    /// Grants or removes administrator status (FR-ACC-013). Keeping the last active
    /// administrator (FR-ACC-016, FR-IDN-020) is checked by the business layer.
    pub const fn set_admin(&mut self, is_admin: bool) {
        self.is_admin = is_admin;
    }

    /// Deactivates the user (FR-IDN-010); administrator status is unchanged (FR-IDN-019).
    /// Refuses a deactivated user (FR-IDN-028). Revoking the tokens and removing the roles in
    /// the same transaction, and the last-owner refusal (FR-IDN-012, FR-IDN-018), are the
    /// business layer's.
    pub const fn deactivate(&mut self) -> Result<(), EntityError> {
        if self.is_deactivated {
            return Err(EntityError::UserAlreadyDeactivated);
        }
        self.is_deactivated = true;
        Ok(())
    }

    /// Reactivates the user (FR-IDN-015); no role or token is restored (FR-IDN-016). Refuses an
    /// active user (FR-IDN-029).
    pub const fn reactivate(&mut self) -> Result<(), EntityError> {
        if !self.is_deactivated {
            return Err(EntityError::UserNotDeactivated);
        }
        self.is_deactivated = false;
        Ok(())
    }
}

/// A project not yet stored: the [`Project`] without its id (DM3), built by
/// [`NewProject::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    name: ProjectName,
}

impl NewProject {
    /// A project in state `provisioning` (FR-PRJ-005, FR-PRJ-008; data-integrity-and-concurrency.md
    /// Project provisioning, step 1).
    #[must_use]
    pub const fn new(name: ProjectName) -> Self {
        Self { name }
    }

    /// The name, immutable (FR-PRJ-007).
    #[must_use]
    pub const fn name(&self) -> &ProjectName {
        &self.name
    }

    /// The state: always `provisioning`.
    #[must_use]
    pub const fn state(&self) -> ProjectState {
        ProjectState::Provisioning
    }
}

/// A project (multi-project.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// Id.
    pub id: ProjectId,
    name: ProjectName,
    state: ProjectState,
}

impl Project {
    /// Rebuilds a stored project from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[must_use]
    pub const fn restore(id: ProjectId, name: ProjectName, state: ProjectState) -> Self {
        Self { id, name, state }
    }

    /// The name; immutable (FR-PRJ-007).
    #[must_use]
    pub const fn name(&self) -> &ProjectName {
        &self.name
    }

    /// The technical lifecycle state (not part of the API).
    #[must_use]
    pub const fn state(&self) -> ProjectState {
        self.state
    }

    /// `provisioning → active` (Project provisioning, step 3). Any other current state is
    /// refused.
    pub const fn activate(&mut self) -> Result<(), EntityError> {
        if !matches!(self.state, ProjectState::Provisioning) {
            return Err(EntityError::ProjectInvalidTransition {
                from: self.state,
                to: ProjectState::Active,
            });
        }
        self.state = ProjectState::Active;
        Ok(())
    }

    /// `active → deleting` (FR-PRJ-009; Project deletion, step 1). Any other current state is
    /// refused.
    pub const fn start_deletion(&mut self) -> Result<(), EntityError> {
        if !matches!(self.state, ProjectState::Active) {
            return Err(EntityError::ProjectInvalidTransition {
                from: self.state,
                to: ProjectState::Deleting,
            });
        }
        self.state = ProjectState::Deleting;
        Ok(())
    }
}

/// A project role not yet stored: the [`ProjectRole`] without its id (DM3), built by
/// [`NewProjectRole::new`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewProjectRole {
    project: ProjectId,
    user: UserId,
    role: Role,
}

impl NewProjectRole {
    /// The role of `user` in `project` (FR-ACC-002, FR-ACC-009, FR-ACC-015). No rule beyond
    /// the types.
    #[must_use]
    pub const fn new(project: ProjectId, user: UserId, role: Role) -> Self {
        Self {
            project,
            user,
            role,
        }
    }

    /// The project.
    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    /// The user.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The role.
    #[must_use]
    pub const fn role(&self) -> Role {
        self.role
    }
}

/// The role of a user in a project (FR-ACC-002). `project` and `user` never change; `role`
/// changes in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectRole {
    /// Id.
    pub id: ProjectRoleId,
    project: ProjectId,
    user: UserId,
    /// Role.
    pub role: Role,
}

impl ProjectRole {
    /// Rebuilds a stored project role from typed values (LA8, DM4). Validates nothing beyond
    /// the types.
    #[must_use]
    pub const fn restore(id: ProjectRoleId, project: ProjectId, user: UserId, role: Role) -> Self {
        Self {
            id,
            project,
            user,
            role,
        }
    }

    /// The project.
    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    /// The user.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }
}

/// The validity of the access credential of a `login` token: 8 hours from its issue
/// (FR-AUTH-002; security.md SE10).
pub const ACCESS_LIFETIME: Duration = Duration::hours(8);

/// The validity of a refresh credential: 30 days from its issue, so a `login` token expires
/// 30 days after its last use (FR-AUTH-026; security.md SE10).
pub const REFRESH_LIFETIME: Duration = Duration::days(30);

/// The validity of a setup token: 365 days from its creation (FR-AUTH-059; security.md SE10).
pub const SETUP_LIFETIME: Duration = Duration::days(365);

/// The validity of a login code: 10 minutes from its display (FR-AUTH-052; security.md SE10).
pub const LOGIN_CODE_LIFETIME: Duration = Duration::minutes(10);

/// How long a replaced refresh credential is kept after its issue before the hourly purge
/// deletes it (FR-AUTH-070).
pub const REPLACED_REFRESH_RETENTION: Duration = Duration::days(30);

/// `at` plus `lifetime`, refused past the largest representable [`UtcDateTime`]
/// ([`EntityError::TokenExpiryOutOfRange`], a technical guard). A whole number of seconds
/// keeps the value in whole seconds, so `from_whole_seconds` accepts it.
fn after(at: UtcDateTime, lifetime: Duration) -> Result<UtcDateTime, EntityError> {
    at.get()
        .checked_add(lifetime)
        .and_then(UtcDateTime::from_whole_seconds)
        .ok_or(EntityError::TokenExpiryOutOfRange)
}

/// A token not yet stored: the [`Token`] without its id (DM3), built by [`NewToken::login`]
/// or [`NewToken::setup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewToken {
    user: UserId,
    kind: TokenKind,
    deviceid: CliDeviceId,
    access_hash: CredentialHash,
    access_expiresdt: UtcDateTime,
    issueddt: UtcDateTime,
    refresheddt: UtcDateTime,
    expiresdt: UtcDateTime,
}

impl NewToken {
    /// A token of kind `login` created by a login at `at`: `issueddt` = `refresheddt` = `at`,
    /// `access_expiresdt` = `at` + 8 h, `expiresdt` = `at` + 30 days, not revoked
    /// (FR-AUTH-002, FR-AUTH-009, FR-AUTH-025, FR-AUTH-026, FR-AUTH-049). The business layer
    /// creates its first refresh credential in the same transaction. A `GUI` device is
    /// unrepresentable (FR-AUTH-023).
    pub fn login(
        user: UserId,
        deviceid: CliDeviceId,
        access_hash: CredentialHash,
        at: UtcDateTime,
    ) -> Result<Self, EntityError> {
        Ok(Self {
            user,
            kind: TokenKind::Login,
            deviceid,
            access_hash,
            access_expiresdt: after(at, ACCESS_LIFETIME)?,
            issueddt: at,
            refresheddt: at,
            expiresdt: after(at, REFRESH_LIFETIME)?,
        })
    }

    /// A setup token created by a login at `at`: `issueddt` = `refresheddt` = `at`,
    /// `access_expiresdt` = `expiresdt` = `at` + 365 days (FR-AUTH-058, FR-AUTH-059).
    pub fn setup(
        user: UserId,
        deviceid: CliDeviceId,
        access_hash: CredentialHash,
        at: UtcDateTime,
    ) -> Result<Self, EntityError> {
        let expiresdt = after(at, SETUP_LIFETIME)?;
        Ok(Self {
            user,
            kind: TokenKind::SetupToken,
            deviceid,
            access_hash,
            access_expiresdt: expiresdt,
            issueddt: at,
            refresheddt: at,
            expiresdt,
        })
    }

    /// The owning user.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The kind (FR-AUTH-062).
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The bound CLI device (FR-AUTH-009, FR-AUTH-023).
    #[must_use]
    pub const fn deviceid(&self) -> &CliDeviceId {
        &self.deviceid
    }

    /// SHA-256 of the access credential or of the setup token (NFR-SEC-001).
    #[must_use]
    pub const fn access_hash(&self) -> &CredentialHash {
        &self.access_hash
    }

    /// Expiry of the access credential (UTC).
    #[must_use]
    pub const fn access_expiresdt(&self) -> UtcDateTime {
        self.access_expiresdt
    }

    /// Creation date-time (UTC, FR-AUTH-025).
    #[must_use]
    pub const fn issueddt(&self) -> UtcDateTime {
        self.issueddt
    }

    /// Last use (UTC, FR-AUTH-049): the creation.
    #[must_use]
    pub const fn refresheddt(&self) -> UtcDateTime {
        self.refresheddt
    }

    /// Expiry of the token (UTC, FR-AUTH-026, FR-AUTH-059).
    #[must_use]
    pub const fn expiresdt(&self) -> UtcDateTime {
        self.expiresdt
    }

    /// Whether the token is revoked: always `false` at creation.
    #[must_use]
    pub const fn revoked(&self) -> bool {
        false
    }
}

/// A CLI token of either kind (cli-authentication.md; domain-model.md Token). It carries no
/// per-project grant: its permissions are the user's roles at each request (FR-AUTH-008).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Id.
    pub id: TokenId,
    user: UserId,
    kind: TokenKind,
    deviceid: CliDeviceId,
    access_hash: CredentialHash,
    access_expiresdt: UtcDateTime,
    issueddt: UtcDateTime,
    refresheddt: UtcDateTime,
    expiresdt: UtcDateTime,
    revoked: bool,
}

impl Token {
    /// Rebuilds a stored token from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per column of the stored row (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        id: TokenId,
        user: UserId,
        kind: TokenKind,
        deviceid: CliDeviceId,
        access_hash: CredentialHash,
        access_expiresdt: UtcDateTime,
        issueddt: UtcDateTime,
        refresheddt: UtcDateTime,
        expiresdt: UtcDateTime,
        revoked: bool,
    ) -> Self {
        Self {
            id,
            user,
            kind,
            deviceid,
            access_hash,
            access_expiresdt,
            issueddt,
            refresheddt,
            expiresdt,
            revoked,
        }
    }

    /// The owning user (BR-AUTH-002).
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The kind, never changed (FR-AUTH-062).
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The bound CLI device; a `GUI` token is unrepresentable (FR-AUTH-009, FR-AUTH-023).
    #[must_use]
    pub const fn deviceid(&self) -> &CliDeviceId {
        &self.deviceid
    }

    /// SHA-256 of the current access credential, or of the setup token (NFR-SEC-001).
    #[must_use]
    pub const fn access_hash(&self) -> &CredentialHash {
        &self.access_hash
    }

    /// Expiry of the current access credential (UTC, FR-AUTH-002, FR-AUTH-059).
    #[must_use]
    pub const fn access_expiresdt(&self) -> UtcDateTime {
        self.access_expiresdt
    }

    /// Creation date-time (UTC), immutable (FR-AUTH-025, FR-AUTH-026).
    #[must_use]
    pub const fn issueddt(&self) -> UtcDateTime {
        self.issueddt
    }

    /// Last use (UTC): the creation or the latest refresh (FR-AUTH-049).
    #[must_use]
    pub const fn refresheddt(&self) -> UtcDateTime {
        self.refresheddt
    }

    /// Expiry of the token (UTC): `refresheddt` + 30 days for `login`, `issueddt` + 365 days
    /// for a setup token (FR-AUTH-026, FR-AUTH-059).
    #[must_use]
    pub const fn expiresdt(&self) -> UtcDateTime {
        self.expiresdt
    }

    /// Whether the token has been revoked (FR-AUTH-043).
    #[must_use]
    pub const fn revoked(&self) -> bool {
        self.revoked
    }

    /// Whether the token, and with it its current refresh credential, is expired at `now`: from
    /// the moment `now` reaches its `expiresdt` (FR-AUTH-026, FR-AUTH-059).
    #[must_use]
    pub fn is_expired(&self, now: UtcDateTime) -> bool {
        self.expiresdt <= now
    }

    /// Whether its access credential is expired at `now`: from the moment `now` reaches its
    /// `access_expiresdt` (FR-AUTH-002, FR-AUTH-059), and with an expired token (FR-AUTH-041).
    #[must_use]
    pub fn is_access_expired(&self, now: UtcDateTime) -> bool {
        self.access_expiresdt <= now || self.is_expired(now)
    }

    /// Whether the token is active at `now`: neither revoked nor expired (FR-AUTH-041).
    #[must_use]
    pub fn is_active(&self, now: UtcDateTime) -> bool {
        !self.revoked && !self.is_expired(now)
    }

    /// The last use the token list shows: `refresheddt` for a `login` token, none for a setup
    /// token (FR-AUTH-044).
    #[must_use]
    pub const fn last_use(&self) -> Option<UtcDateTime> {
        match self.kind {
            TokenKind::Login => Some(self.refresheddt),
            TokenKind::SetupToken => None,
        }
    }

    /// Refreshes a `login` token at `at` with the hash of a new access credential:
    /// `access_expiresdt` = `at` + 8 h, `refresheddt` = `at`, `expiresdt` = `at` + 30 days
    /// (FR-AUTH-039, FR-AUTH-049). Refuses a setup token (FR-AUTH-059), a revoked token
    /// (FR-AUTH-040) and `at` at or after `expiresdt` (FR-AUTH-026).
    pub fn refresh(
        &mut self,
        access_hash: CredentialHash,
        at: UtcDateTime,
    ) -> Result<(), EntityError> {
        if self.kind == TokenKind::SetupToken {
            return Err(EntityError::TokenNotRefreshable);
        }
        if self.revoked {
            return Err(EntityError::TokenRefreshRevoked);
        }
        if self.is_expired(at) {
            return Err(EntityError::TokenRefreshExpired);
        }
        let access_expiresdt = after(at, ACCESS_LIFETIME)?;
        let expiresdt = after(at, REFRESH_LIFETIME)?;
        self.access_hash = access_hash;
        self.access_expiresdt = access_expiresdt;
        self.refresheddt = at;
        self.expiresdt = expiresdt;
        Ok(())
    }

    /// Revokes the token (FR-AUTH-043). Refuses a revoked token (FR-AUTH-028); deactivation
    /// revokes only the tokens not yet revoked (FR-IDN-012), so it never meets this refusal.
    pub const fn revoke(&mut self) -> Result<(), EntityError> {
        if self.revoked {
            return Err(EntityError::TokenAlreadyRevoked);
        }
        self.revoked = true;
        Ok(())
    }
}

/// A refresh credential not yet stored (DM3), created with its `login` token and at each
/// refresh (FR-AUTH-039).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRefreshCredential {
    token: TokenId,
    secret_hash: CredentialHash,
    issueddt: UtcDateTime,
}

impl NewRefreshCredential {
    /// The credential of `token` issued at `at`, not replaced.
    #[must_use]
    pub const fn new(token: TokenId, secret_hash: CredentialHash, at: UtcDateTime) -> Self {
        Self {
            token,
            secret_hash,
            issueddt: at,
        }
    }

    /// The token.
    #[must_use]
    pub const fn token(&self) -> TokenId {
        self.token
    }

    /// SHA-256 of the credential.
    #[must_use]
    pub const fn secret_hash(&self) -> &CredentialHash {
        &self.secret_hash
    }

    /// Issue date-time (UTC).
    #[must_use]
    pub const fn issueddt(&self) -> UtcDateTime {
        self.issueddt
    }

    /// Whether the credential is replaced: always `false` at issue.
    #[must_use]
    pub const fn replaced(&self) -> bool {
        false
    }
}

/// A refresh credential of a `login` token, current or replaced (FR-AUTH-039, FR-AUTH-053;
/// database-schema.md `refresh_credentials`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshCredential {
    /// Id.
    pub id: RefreshCredentialId,
    token: TokenId,
    secret_hash: CredentialHash,
    issueddt: UtcDateTime,
    replaced: bool,
}

impl RefreshCredential {
    /// Rebuilds a stored refresh credential from typed values (LA8, DM4).
    #[must_use]
    pub const fn restore(
        id: RefreshCredentialId,
        token: TokenId,
        secret_hash: CredentialHash,
        issueddt: UtcDateTime,
        replaced: bool,
    ) -> Self {
        Self {
            id,
            token,
            secret_hash,
            issueddt,
            replaced,
        }
    }

    /// The token.
    #[must_use]
    pub const fn token(&self) -> TokenId {
        self.token
    }

    /// SHA-256 of the credential.
    #[must_use]
    pub const fn secret_hash(&self) -> &CredentialHash {
        &self.secret_hash
    }

    /// Issue date-time (UTC).
    #[must_use]
    pub const fn issueddt(&self) -> UtcDateTime {
        self.issueddt
    }

    /// Whether a refresh replaced the credential (FR-AUTH-039).
    #[must_use]
    pub const fn replaced(&self) -> bool {
        self.replaced
    }

    /// Marks the credential replaced by a refresh (FR-AUTH-039). Refuses a replaced
    /// credential: its reuse is detected by the business layer before (FR-AUTH-053).
    pub const fn replace(&mut self) -> Result<(), EntityError> {
        if self.replaced {
            return Err(EntityError::RefreshCredentialReplaced);
        }
        self.replaced = true;
        Ok(())
    }
}

/// A login code not yet stored, written by the consent approval (security.md, Consent;
/// database-schema.md `auth_codes`). Its key, the SHA-256 of the code, is supplied by the
/// business layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAuthCode {
    code_hash: CredentialHash,
    user: UserId,
    kind: TokenKind,
    deviceid: CliDeviceId,
    challenge: PkceChallenge,
    redirect: RedirectTarget,
    createddt: UtcDateTime,
    expiresdt: UtcDateTime,
}

impl NewAuthCode {
    /// A login code displayed at `at`: `expiresdt` = `at` + 10 min, not used, no token
    /// (FR-AUTH-052).
    pub fn new(
        code_hash: CredentialHash,
        user: UserId,
        kind: TokenKind,
        deviceid: CliDeviceId,
        challenge: PkceChallenge,
        redirect: RedirectTarget,
        at: UtcDateTime,
    ) -> Result<Self, EntityError> {
        Ok(Self {
            code_hash,
            user,
            kind,
            deviceid,
            challenge,
            redirect,
            createddt: at,
            expiresdt: after(at, LOGIN_CODE_LIFETIME)?,
        })
    }

    /// SHA-256 of the login code.
    #[must_use]
    pub const fn code_hash(&self) -> &CredentialHash {
        &self.code_hash
    }

    /// The user who authorised the login.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The kind of token the login creates (FR-AUTH-062).
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The `DEVICE-ID` the token is bound to (FR-AUTH-009).
    #[must_use]
    pub const fn deviceid(&self) -> &CliDeviceId {
        &self.deviceid
    }

    /// The PKCE challenge.
    #[must_use]
    pub const fn challenge(&self) -> &PkceChallenge {
        &self.challenge
    }

    /// The redirect URI.
    #[must_use]
    pub const fn redirect(&self) -> RedirectTarget {
        self.redirect
    }

    /// Display date-time (UTC).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTime {
        self.createddt
    }

    /// Expiry (UTC): `createddt` + 10 min.
    #[must_use]
    pub const fn expiresdt(&self) -> UtcDateTime {
        self.expiresdt
    }
}

/// A login code (FR-AUTH-052, FR-AUTH-071; database-schema.md `auth_codes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthCode {
    code_hash: CredentialHash,
    user: UserId,
    kind: TokenKind,
    deviceid: CliDeviceId,
    challenge: PkceChallenge,
    redirect: RedirectTarget,
    createddt: UtcDateTime,
    expiresdt: UtcDateTime,
    used: bool,
    token: Option<TokenId>,
}

impl AuthCode {
    /// Rebuilds a stored login code from typed values (LA8, DM4).
    #[expect(
        clippy::too_many_arguments,
        clippy::similar_names,
        reason = "one argument per column of the stored row, named as the column (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        code_hash: CredentialHash,
        user: UserId,
        kind: TokenKind,
        deviceid: CliDeviceId,
        challenge: PkceChallenge,
        redirect: RedirectTarget,
        createddt: UtcDateTime,
        expiresdt: UtcDateTime,
        used: bool,
        token: Option<TokenId>,
    ) -> Self {
        Self {
            code_hash,
            user,
            kind,
            deviceid,
            challenge,
            redirect,
            createddt,
            expiresdt,
            used,
            token,
        }
    }

    /// SHA-256 of the login code: the key.
    #[must_use]
    pub const fn code_hash(&self) -> &CredentialHash {
        &self.code_hash
    }

    /// The user who authorised the login.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The kind of token the login creates (FR-AUTH-062).
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The `DEVICE-ID` the token is bound to (FR-AUTH-009).
    #[must_use]
    pub const fn deviceid(&self) -> &CliDeviceId {
        &self.deviceid
    }

    /// The PKCE challenge.
    #[must_use]
    pub const fn challenge(&self) -> &PkceChallenge {
        &self.challenge
    }

    /// The redirect URI.
    #[must_use]
    pub const fn redirect(&self) -> RedirectTarget {
        self.redirect
    }

    /// Display date-time (UTC).
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTime {
        self.createddt
    }

    /// Expiry (UTC).
    #[must_use]
    pub const fn expiresdt(&self) -> UtcDateTime {
        self.expiresdt
    }

    /// Whether the code has completed a login (FR-AUTH-052).
    #[must_use]
    pub const fn used(&self) -> bool {
        self.used
    }

    /// The token its login created, once recorded (FR-AUTH-071).
    #[must_use]
    pub const fn token(&self) -> Option<TokenId> {
        self.token
    }

    /// Whether the code is expired at `now`: from the moment `now` reaches its `expiresdt`
    /// (FR-AUTH-052).
    #[must_use]
    pub fn is_expired(&self, now: UtcDateTime) -> bool {
        self.expiresdt <= now
    }

    /// Redeems the code at `at`: `used` = true. Refuses a used code and `at` at or after
    /// `expiresdt` (FR-AUTH-052).
    pub fn redeem(&mut self, at: UtcDateTime) -> Result<(), EntityError> {
        if self.used {
            return Err(EntityError::AuthCodeUsed);
        }
        if self.is_expired(at) {
            return Err(EntityError::AuthCodeExpired);
        }
        self.used = true;
        Ok(())
    }

    /// Records the token the redemption created, in the same transaction. Refuses an unused
    /// code and one whose token is already recorded (FR-AUTH-052, FR-AUTH-071).
    pub const fn record_token(&mut self, token: TokenId) -> Result<(), EntityError> {
        if !self.used || self.token.is_some() {
            return Err(EntityError::AuthCodeTokenNotRecordable);
        }
        self.token = Some(token);
        Ok(())
    }
}

/// A WEBSITE session (security.md SE2, Website sessions). Created as itself: the business layer
/// supplies its key (DM3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    id_hash: SessionIdHash,
    user: UserId,
    csrf_token: [u8; 32],
    createddt: UtcDateTime,
    lastseendt: UtcDateTime,
}

impl Session {
    /// A session created at login: `createddt` = `lastseendt` = `at`, the UTC date-time of
    /// login (SE2).
    #[must_use]
    pub const fn new(
        id_hash: SessionIdHash,
        user: UserId,
        csrf_token: [u8; 32],
        at: UtcDateTime,
    ) -> Self {
        Self {
            id_hash,
            user,
            csrf_token,
            createddt: at,
            lastseendt: at,
        }
    }

    /// Rebuilds a stored session from typed values (LA8, DM4). Validates nothing beyond the
    /// types.
    #[must_use]
    pub const fn restore(
        id_hash: SessionIdHash,
        user: UserId,
        csrf_token: [u8; 32],
        createddt: UtcDateTime,
        lastseendt: UtcDateTime,
    ) -> Self {
        Self {
            id_hash,
            user,
            csrf_token,
            createddt,
            lastseendt,
        }
    }

    /// SHA-256 of the cookie value; the cookie value itself is never stored.
    #[must_use]
    pub const fn id_hash(&self) -> &SessionIdHash {
        &self.id_hash
    }

    /// The signed-in user.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// The per-session CSRF synchronizer token.
    #[must_use]
    pub const fn csrf_token(&self) -> &[u8; 32] {
        &self.csrf_token
    }

    /// Creation date-time (UTC), the absolute-timeout reference.
    #[must_use]
    pub const fn createddt(&self) -> UtcDateTime {
        self.createddt
    }

    /// Last-seen date-time (UTC), the idle-timeout reference; never earlier than `createddt`.
    #[must_use]
    pub const fn lastseendt(&self) -> UtcDateTime {
        self.lastseendt
    }

    /// Sets `lastseendt` to `at`, the UTC date-time of the request (SE2). Refuses `at` earlier
    /// than `createddt`. The timeouts are checked by the business layer.
    pub fn touch(&mut self, at: UtcDateTime) -> Result<(), EntityError> {
        if at < self.createddt {
            return Err(EntityError::SessionTouchBeforeCreation);
        }
        self.lastseendt = at;
        Ok(())
    }
}
