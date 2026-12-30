//! Closed enumerations of the domain model (domain-model.md Enumerations).
//!
//! Each variant maps one-to-one to a literal, the same wherever the value is written (the API, the
//! pages, the storage): `as_str` returns it and `from_literal` reads it back.

use crate::ids::TagId;

/// A closed enumeration by its literals, for code generic over the enumeration.
pub trait ILiteralEnum: Copy + 'static {
    /// The literal of every variant, in the order declared.
    const LITERALS: &'static [&'static str];

    /// The variant of a literal; `None` for any other string.
    fn from_literal(literal: &str) -> Option<Self>;
}

/// Declares a field-less enum with its one-to-one literals.
macro_rules! literal_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $($(#[$vmeta:meta])* $variant:ident => $literal:literal,)+ }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
        }

        impl $name {
            /// Every variant, in the order declared.
            pub const ALL: [Self; [$($literal),+].len()] = [$(Self::$variant),+];

            /// The literal of every variant, in the same order.
            pub const LITERALS: &[&'static str] = &[$($literal),+];

            /// The literal of this variant.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $literal,)+
                }
            }

            /// The variant of a literal; `None` for any other string.
            #[must_use]
            pub fn from_literal(literal: &str) -> Option<Self> {
                match literal {
                    $($literal => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl ILiteralEnum for $name {
            const LITERALS: &'static [&'static str] = Self::LITERALS;

            fn from_literal(literal: &str) -> Option<Self> {
                Self::from_literal(literal)
            }
        }
    };
}

literal_enum! {
    /// Kind of a Work Item (FR-WI-001).
    WorkItemKind {
        Epic => "epic",
        Feature => "feature",
        UserStory => "userstory",
        Task => "task",
        Defect => "defect",
        Refactoring => "refactoring",
        Spike => "spike",
        Issue => "issue",
    }
}

impl WorkItemKind {
    /// The kinds a Work Item of this kind may have as parent under BR-WI-014, in FR-WI-001
    /// order; empty for a kind that never has a parent (BR-WI-016). The refusal of FR-WI-016
    /// names them (web-api.md Errors, `allowed_parent_kinds`).
    #[must_use]
    pub fn allowed_parent_kinds(self) -> Vec<Self> {
        Self::common_parent_kinds(&[self])
    }

    /// The kinds that every one of `kinds` may have as parent under BR-WI-014, in FR-WI-001
    /// order: the parents that Work Items of these kinds can share (FR-VIEW-095).
    #[must_use]
    pub fn common_parent_kinds(kinds: &[Self]) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|parent| kinds.iter().all(|kind| kind.may_have_parent_of(*parent)))
            .collect()
    }

    /// The kinds a Work Item of this kind may have as children under BR-WI-014, in FR-WI-001
    /// order; empty for a kind that never has children.
    #[must_use]
    pub fn allowed_child_kinds(self) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|child| child.may_have_parent_of(self))
            .collect()
    }

    /// The kinds that may be a parent at all under BR-WI-014, in FR-WI-001 order.
    #[must_use]
    pub fn parent_kinds() -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|kind| !kind.allowed_child_kinds().is_empty())
            .collect()
    }

    /// Whether a Work Item of this kind may have a parent of kind `parent` (BR-WI-014,
    /// BR-WI-016). Epics, Issues, Defects, Refactorings and Spikes never have a parent.
    #[must_use]
    pub const fn may_have_parent_of(self, parent: WorkItemKind) -> bool {
        matches!(
            (self, parent),
            (Self::Feature, Self::Epic)
                | (Self::UserStory, Self::Feature)
                | (
                    Self::Task,
                    Self::UserStory | Self::Defect | Self::Refactoring | Self::Spike
                )
        )
    }

    /// Whether a Work Item of this kind may have a parent at all (BR-WI-016).
    #[must_use]
    pub fn may_have_parent(self) -> bool {
        Self::ALL
            .into_iter()
            .any(|parent| self.may_have_parent_of(parent))
    }

    /// Whether a Work Item of this kind may block others: an Issue (FR-WI-009).
    #[must_use]
    pub const fn may_block(self) -> bool {
        matches!(self, Self::Issue)
    }

    /// The kinds that may block others ([`WorkItemKind::may_block`]), in FR-WI-001 order.
    #[must_use]
    pub fn blocking_kinds() -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|kind| kind.may_block())
            .collect()
    }

    /// Whether a Work Item of this kind may be assigned to a Sprint (FR-SPR-011): every kind
    /// except Epic and Feature.
    #[must_use]
    pub const fn may_join_sprint(self) -> bool {
        !matches!(self, Self::Epic | Self::Feature)
    }

    /// Whether a Work Item of this kind may be assigned to a Release (FR-REL-007): every kind
    /// except Issue.
    #[must_use]
    pub const fn may_join_release(self) -> bool {
        !matches!(self, Self::Issue)
    }
}

literal_enum! {
    /// Type of a comment (BR-CMT-001). The literal is the upper-case name.
    CommentKind {
        Hypothesis => "HYPOTHESIS",
        Test => "TEST",
        Finding => "FINDING",
        Decision => "DECISION",
        Progress => "PROGRESS",
        Update => "UPDATE",
        Note => "NOTE",
        Question => "QUESTION",
        FollowUp => "FOLLOW-UP",
        Blocker => "BLOCKER",
        Handoff => "HANDOFF",
        Assumption => "ASSUMPTION",
        Risk => "RISK",
        Review => "REVIEW",
        Debt => "DEBT",
    }
}

literal_enum! {
    /// State of a Sprint (FR-SPR-005).
    SprintState {
        Planned => "planned",
        Active => "active",
        Closed => "closed",
    }
}

literal_enum! {
    /// State of a Release, which its `releaseddt` gives (FR-REL-004): [`Release::state`].
    ///
    /// [`Release::state`]: crate::entities::Release::state
    ReleaseState {
        Unreleased => "unreleased",
        Released => "released",
    }
}

impl ReleaseState {
    /// Whether a Release in this state has a `releaseddt` (FR-REL-004): how the storage tells the
    /// states apart.
    #[must_use]
    pub const fn has_releaseddt(self) -> bool {
        matches!(self, Self::Released)
    }
}

literal_enum! {
    /// Type of a tag, which its `value` gives (BR-TAG-004): [`Tag::tag_type`].
    ///
    /// [`Tag::tag_type`]: crate::entities::Tag::tag_type
    TagType {
        Simple => "simple",
        Scoped => "scoped",
    }
}

impl TagType {
    /// Whether a tag of this type has a `value` (BR-TAG-004): how the storage tells the types apart.
    #[must_use]
    pub const fn has_value(self) -> bool {
        matches!(self, Self::Scoped)
    }
}

literal_enum! {
    /// State of a user, which its `is_deactivated` gives (FR-IDN-010): [`User::state`].
    ///
    /// [`User::state`]: crate::entities::User::state
    UserState {
        Active => "active",
        Deactivated => "deactivated",
    }
}

impl UserState {
    /// Whether a user in this state is deactivated: how the storage tells the states apart.
    #[must_use]
    pub const fn is_deactivated(self) -> bool {
        matches!(self, Self::Deactivated)
    }
}

literal_enum! {
    /// Project role of a user (FR-ACC-002, BR-ACC-001).
    Role {
        Owner => "owner",
        Member => "member",
        Viewer => "viewer",
    }
}

literal_enum! {
    /// Kind of a CLI token, set at its creation and never changed (FR-AUTH-062).
    TokenKind {
        Login => "login",
        SetupToken => "setup-token",
    }
}

literal_enum! {
    /// Action recorded by an audit entry (audit-log.md Inputs / Outputs).
    AuditAction {
        Create => "create",
        Modify => "modify",
        Delete => "delete",
    }
}

literal_enum! {
    /// Entity named by a project audit entry (FR-AUD-009, FR-AUD-015).
    ProjectAuditEntity {
        WorkItem => "workitem",
        Comment => "comment",
        Tag => "tag",
        Board => "board",
        Sprint => "sprint",
        Release => "release",
        Project => "project",
    }
}

literal_enum! {
    /// Entity named by a platform audit entry (FR-AUD-007).
    PlatformAuditEntity {
        Project => "project",
        User => "user",
        Role => "role",
        Token => "token",
    }
}

literal_enum! {
    /// Technical lifecycle state of a project, not part of the API
    /// (data-integrity-and-concurrency.md, Project provisioning and deletion).
    ProjectState {
        Provisioning => "provisioning",
        Active => "active",
        Deleting => "deleting",
    }
}

/// Kind of a board column (FR-KBN-002, FR-KBN-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoardColumnKind {
    /// The fixed first column `open`.
    Open,
    /// An intermediate column defined by a tag.
    Tag(TagId),
    /// The fixed last column `closed`.
    Closed,
}

impl BoardColumnKind {
    /// The literal of the kind, `tag` for every tag column.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Tag(_) => "tag",
            Self::Closed => "closed",
        }
    }

    /// The tag of a `Tag` column; `None` otherwise.
    #[must_use]
    pub const fn tag_id(self) -> Option<TagId> {
        match self {
            Self::Tag(tag) => Some(tag),
            Self::Open | Self::Closed => None,
        }
    }

    /// The kind of the literal `literal` and the tag `tag_id`. `None` when the literal is unknown
    /// or a tag is not given exactly for `tag`.
    #[must_use]
    pub fn from_literal(literal: &str, tag_id: Option<TagId>) -> Option<Self> {
        match (literal, tag_id) {
            ("open", None) => Some(Self::Open),
            ("tag", Some(tag)) => Some(Self::Tag(tag)),
            ("closed", None) => Some(Self::Closed),
            _ => None,
        }
    }
}
