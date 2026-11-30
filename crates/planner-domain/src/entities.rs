//! Entities of the domain model built from ids, enums and value objects (domain-model.md
//! Entities).
//!
//! System-set fields are private and change only through methods. Each entity with private
//! fields has a `restore` constructor: the data layer's way to rebuild a stored row from
//! already-typed values (LA8). `restore` validates nothing beyond the types.

use std::error::Error;
use std::fmt;

use crate::enums::{
    AuditAction, BoardColumnKind, CommentKind, ProjectState, Role, SprintState, TokenLevel,
    WorkItemKind,
};
use crate::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ProjectRoleId, ReleaseId, SprintId,
    TagId, TokenId, UserId, WorkItemId,
};
use crate::time::{UtcDate, UtcDateTime};
use crate::values::{
    CliDeviceId, Color, DeviceId, IdpSubject, LongText, Name200, PhotoKey, ProjectName,
    SessionIdHash, TagName, TagValue, Title, TokenSecretHash,
};

/// A change refused by an entity (**T** invariant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityError {
    /// A Sprint state change other than `planned→active` or `active→closed` (FR-SPR-007).
    SprintInvalidTransition {
        /// State before the refused change.
        from: SprintState,
        /// State the change asked for.
        to: SprintState,
    },
    /// A Sprint whose `enddt` is earlier than its `startdt` (FR-SPR-017).
    SprintEndBeforeStart,
    /// A Release that is already released (FR-REL-014, FR-REL-019).
    ReleaseAlreadyReleased,
    /// Two columns of one board defined by the same tag (FR-KBN-020).
    BoardDuplicateTagColumn(TagId),
}

impl EntityError {
    /// The requirement id of the refused rule.
    #[must_use]
    pub const fn requirement(&self) -> &'static str {
        match self {
            Self::SprintInvalidTransition { .. } => "FR-SPR-007",
            Self::SprintEndBeforeStart => "FR-SPR-017",
            Self::ReleaseAlreadyReleased => "FR-REL-019",
            Self::BoardDuplicateTagColumn(_) => "FR-KBN-020",
        }
    }
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SprintInvalidTransition { from, to } => write!(
                f,
                "sprint cannot change from {} to {}",
                from.as_db_str(),
                to.as_db_str()
            )?,
            Self::SprintEndBeforeStart => f.write_str("sprint ends before it starts")?,
            Self::ReleaseAlreadyReleased => f.write_str("release is already released")?,
            Self::BoardDuplicateTagColumn(tag) => {
                write!(f, "board has two columns for tag {}", tag.get())?;
            }
        }
        write!(f, " ({})", self.requirement())
    }
}

impl Error for EntityError {}

// ---------------------------------------------------------------------------------------------
// Project database
// ---------------------------------------------------------------------------------------------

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
    /// Parent; column `parent_id`. Allowed pairs: [`WorkItemKind::may_have_parent_of`].
    pub parent: Option<WorkItemId>,
    /// Planned start date.
    pub planstart: Option<UtcDate>,
    /// Planned end date.
    pub planend: Option<UtcDate>,
    /// Start date-time.
    pub starteddt: Option<UtcDateTime>,
    closeddt: Option<UtcDateTime>,
    /// Sprint; column `sprint_id`. Allowed kinds: [`WorkItemKind::may_join_sprint`].
    pub sprint: Option<SprintId>,
    /// Release; column `release_id`. Allowed kinds: [`WorkItemKind::may_join_release`].
    pub release: Option<ReleaseId>,
}

impl WorkItem {
    /// Rebuilds a stored Work Item from typed values (LA8). Validates nothing beyond the types.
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
        parent: Option<WorkItemId>,
        planstart: Option<UtcDate>,
        planend: Option<UtcDate>,
        starteddt: Option<UtcDateTime>,
        closeddt: Option<UtcDateTime>,
        sprint: Option<SprintId>,
        release: Option<ReleaseId>,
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
        }
    }

    /// The kind; immutable, there is no setter (FR-WI-010).
    #[must_use]
    pub const fn kind(&self) -> WorkItemKind {
        self.kind
    }

    /// The close date-time, set only by the system (FR-WI-006, FR-WI-013); `None` while open.
    #[must_use]
    pub const fn closeddt(&self) -> Option<UtcDateTime> {
        self.closeddt
    }

    /// Closes the Work Item at `at`, the UTC date-time of the close operation (FR-WI-007). The
    /// closing rules (BR-CLS-001, BR-CLS-002, FR-CLS-002…006) are checked by the business layer.
    pub const fn close(&mut self, at: UtcDateTime) {
        self.closeddt = Some(at);
    }

    /// Reopens the Work Item, clearing `closeddt` (FR-WI-008).
    pub const fn reopen(&mut self) {
        self.closeddt = None;
    }
}

/// A comment on a Work Item (comments.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Id, unique within the project.
    pub id: CommentId,
    wiid: WorkItemId,
    /// Comment type (BR-CMT-001).
    pub kind: CommentKind,
    /// Content (FR-CMT-012).
    pub text: LongText,
    author: UserId,
    createddt: UtcDateTime,
    editeddt: Option<UtcDateTime>,
}

impl Comment {
    /// Rebuilds a stored comment from typed values (LA8). Validates nothing beyond the types.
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

/// A tag (tags.md).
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

/// A Sprint (sprints.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprint {
    /// Id, unique within the project.
    pub id: SprintId,
    /// Name (FR-SPR-024).
    pub name: Name200,
    /// Goal.
    pub goal: Option<LongText>,
    /// Start date (UTC).
    pub startdt: UtcDate,
    /// End date (UTC); not earlier than `startdt` (FR-SPR-017).
    pub enddt: UtcDate,
    state: SprintState,
}

impl Sprint {
    /// A new Sprint in state `planned` (FR-SPR-006), refusing `enddt` earlier than `startdt`
    /// (FR-SPR-017).
    pub fn new(
        id: SprintId,
        name: Name200,
        goal: Option<LongText>,
        startdt: UtcDate,
        enddt: UtcDate,
    ) -> Result<Self, EntityError> {
        if enddt < startdt {
            return Err(EntityError::SprintEndBeforeStart);
        }
        Ok(Self {
            id,
            name,
            goal,
            startdt,
            enddt,
            state: SprintState::Planned,
        })
    }

    /// Rebuilds a stored Sprint from typed values (LA8). Validates nothing beyond the types.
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

    /// The state; changes only through [`Sprint::activate`] and [`Sprint::close`].
    #[must_use]
    pub const fn state(&self) -> SprintState {
        self.state
    }

    /// `planned → active` (FR-SPR-007). Any other current state is refused. At most one active
    /// Sprint (FR-SPR-008) is enforced by the database.
    pub const fn activate(&mut self) -> Result<(), EntityError> {
        self.transition(SprintState::Planned, SprintState::Active)
    }

    /// `active → closed` (FR-SPR-007). Any other current state is refused. Closing requires
    /// every assigned Work Item to be closed (FR-SPR-009), checked by the business layer.
    pub const fn close(&mut self) -> Result<(), EntityError> {
        self.transition(SprintState::Active, SprintState::Closed)
    }

    const fn transition(&mut self, from: SprintState, to: SprintState) -> Result<(), EntityError> {
        // `PartialEq` is not `const`; compare the variants by pattern.
        let allowed = matches!(
            (self.state, from),
            (SprintState::Planned, SprintState::Planned)
                | (SprintState::Active, SprintState::Active)
        );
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

/// A Release (releases.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Id, unique within the project.
    pub id: ReleaseId,
    /// Name (FR-REL-021).
    pub name: Name200,
    /// Description; column `description`.
    pub desc: Option<LongText>,
    /// Planned date (UTC).
    pub plandt: Option<UtcDate>,
    releaseddt: Option<UtcDate>,
}

impl Release {
    /// Rebuilds a stored Release from typed values (LA8). Validates nothing beyond the types.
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

    /// The release date; `None` while unreleased (FR-REL-004). Never cleared once set
    /// (FR-REL-014): there is no method that clears it.
    #[must_use]
    pub const fn releaseddt(&self) -> Option<UtcDate> {
        self.releaseddt
    }

    /// Releases on `date` (FR-REL-013). A released Release is refused (FR-REL-019). The open
    /// Work Item check (FR-REL-005) and `date` ≤ current UTC date (FR-REL-018) are checked by
    /// the business layer.
    pub const fn release(&mut self, date: UtcDate) -> Result<(), EntityError> {
        if self.releaseddt.is_some() {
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
    /// Kind: `open`, a tag, or `closed` (FR-KBN-002, FR-KBN-003).
    pub kind: BoardColumnKind,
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
    /// Builds a board whose columns are always `[Open, Tag.., Closed]` (FR-KBN-002): `open` and
    /// `closed` are built here from their ids and `tags` gives the intermediate columns in order
    /// (FR-KBN-023). A tag given twice is refused (FR-KBN-020).
    ///
    /// This is also the data layer's way to rebuild a stored board (LA8): a constructor that
    /// skipped these checks could hold a board breaking FR-KBN-002 or FR-KBN-020.
    pub fn new(
        id: BoardId,
        name: Name200,
        open: BoardColumnId,
        tags: impl IntoIterator<Item = (BoardColumnId, TagId)>,
        closed: BoardColumnId,
    ) -> Result<Self, EntityError> {
        let mut columns = vec![BoardColumn {
            id: open,
            kind: BoardColumnKind::Open,
        }];
        for (column, tag) in tags {
            if columns.iter().any(|c| c.kind == BoardColumnKind::Tag(tag)) {
                return Err(EntityError::BoardDuplicateTagColumn(tag));
            }
            columns.push(BoardColumn {
                id: column,
                kind: BoardColumnKind::Tag(tag),
            });
        }
        columns.push(BoardColumn {
            id: closed,
            kind: BoardColumnKind::Closed,
        });
        Ok(Self { id, name, columns })
    }

    /// The columns in order: `open`, the tag columns, `closed`.
    #[must_use]
    pub fn columns(&self) -> &[BoardColumn] {
        &self.columns
    }
}

/// Project settings; row `project_settings.id = 1`. Edited only by an `owner` or an
/// administrator (FR-PRJ-010), checked by the business layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettings {
    /// Project description; column `description`.
    pub desc: Option<LongText>,
}

/// An audit entry of the project log (`E = ProjectAuditEntity`) or of the platform log
/// (`E = PlatformAuditEntity`). The type exposes no update or delete operation (FR-AUD-006);
/// no field holds changed data (FR-AUD-004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<E> {
    /// Id.
    pub id: AuditEntryId,
    /// Date-time of the action (UTC).
    pub createddt: UtcDateTime,
    /// Acting user; column `user_id`.
    pub user: UserId,
    /// Device of the action (FR-AUD-005).
    pub deviceid: DeviceId,
    /// Action.
    pub action: AuditAction,
    /// Kind of the entity acted on.
    pub entity: E,
    /// Id of the entity named by `entity`.
    pub entityid: u32,
}

// ---------------------------------------------------------------------------------------------
// Central database
// ---------------------------------------------------------------------------------------------

/// A user profile (users-and-identity.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// Id: the only external designation of the user (FR-IDN-025, FR-IDN-026).
    pub id: UserId,
    idp: IdpSubject,
    /// Identity Provider name truncated to 64 code points (FR-IDN-023); planner edits take `Name64`.
    pub name: Option<String>,
    /// Identity Provider e-mail truncated to 64 code points (FR-IDN-023); planner edits take `Email`.
    pub email: Option<String>,
    /// Display name (FR-IDN-022).
    pub displayname: Option<Name200>,
    /// Photo key; column `photo_key`.
    pub photo: Option<PhotoKey>,
    is_admin: bool,
    is_deactivated: bool,
}

impl User {
    /// Rebuilds a stored user from typed values (LA8). Validates nothing beyond the types.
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

    /// The Identity Provider subject, the immutable identity key (FR-IDN-003, BR-IDN-001). Internal: never
    /// returned by project-level operations, user search or token reads (FR-IDN-027).
    #[must_use]
    pub const fn idp(&self) -> &IdpSubject {
        &self.idp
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

    /// Grants or removes administrator status. Keeping the last active administrator
    /// (FR-ACC-016, FR-IDN-020) is checked by the business layer.
    pub const fn set_admin(&mut self, is_admin: bool) {
        self.is_admin = is_admin;
    }

    /// Deactivates the user (FR-IDN-012). Revoking the tokens and removing the roles in the same
    /// transaction, and the last-owner refusal (FR-IDN-018), are the business layer's.
    pub const fn deactivate(&mut self) {
        self.is_deactivated = true;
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
    /// Rebuilds a stored project from typed values (LA8). Validates nothing beyond the types.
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
}

/// The role of a user in a project (FR-ACC-002).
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
    /// Rebuilds a stored project role from typed values (LA8). Validates nothing beyond the
    /// types.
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

/// The access level a token grants on one project (FR-AUTH-006).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenGrant {
    /// Project.
    pub project: ProjectId,
    /// Level.
    pub level: TokenLevel,
}

/// A CLI token with its grants (cli-authentication.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Id.
    pub id: TokenId,
    user: UserId,
    secret_hash: TokenSecretHash,
    deviceid: CliDeviceId,
    issueddt: UtcDateTime,
    expiresdt: UtcDateTime,
    revoked: bool,
    grants: Vec<TokenGrant>,
}

impl Token {
    /// Rebuilds a stored token and its grants from typed values (LA8). Validates nothing beyond
    /// the types.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per column of the stored row plus its grants (LA8)"
    )]
    #[must_use]
    pub const fn restore(
        id: TokenId,
        user: UserId,
        secret_hash: TokenSecretHash,
        deviceid: CliDeviceId,
        issueddt: UtcDateTime,
        expiresdt: UtcDateTime,
        revoked: bool,
        grants: Vec<TokenGrant>,
    ) -> Self {
        Self {
            id,
            user,
            secret_hash,
            deviceid,
            issueddt,
            expiresdt,
            revoked,
            grants,
        }
    }

    /// The owning user.
    #[must_use]
    pub const fn user(&self) -> UserId {
        self.user
    }

    /// SHA-256 of the secret (FR-AUTH-001, NFR-SEC-001).
    #[must_use]
    pub const fn secret_hash(&self) -> &TokenSecretHash {
        &self.secret_hash
    }

    /// The bound CLI device; a `GUI` token is unrepresentable (FR-AUTH-009, FR-AUTH-023).
    #[must_use]
    pub const fn deviceid(&self) -> &CliDeviceId {
        &self.deviceid
    }

    /// Issue date-time (UTC), immutable (FR-AUTH-026).
    #[must_use]
    pub const fn issueddt(&self) -> UtcDateTime {
        self.issueddt
    }

    /// Expiry date-time (UTC): `issueddt` plus the expiry days (FR-AUTH-002, FR-AUTH-003).
    #[must_use]
    pub const fn expiresdt(&self) -> UtcDateTime {
        self.expiresdt
    }

    /// Whether the token has been revoked (FR-AUTH-004).
    #[must_use]
    pub const fn revoked(&self) -> bool {
        self.revoked
    }

    /// The grants, fixed at issue (FR-AUTH-007).
    #[must_use]
    pub fn grants(&self) -> &[TokenGrant] {
        &self.grants
    }

    /// Revokes the token (FR-AUTH-004, FR-IDN-012).
    pub const fn revoke(&mut self) {
        self.revoked = true;
    }
}

/// A WEBSITE session (security.md, Website sessions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    id_hash: SessionIdHash,
    user: UserId,
    csrf_token: [u8; 32],
    createddt: UtcDateTime,
    lastseendt: UtcDateTime,
}

impl Session {
    /// Rebuilds a stored session from typed values (LA8). Validates nothing beyond the types.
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

    /// Last-seen date-time (UTC), the idle-timeout reference.
    #[must_use]
    pub const fn lastseendt(&self) -> UtcDateTime {
        self.lastseendt
    }
}
