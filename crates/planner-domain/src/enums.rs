//! Closed enumerations of the domain model (domain-model.md Enumerations).
//!
//! Each variant maps one-to-one to the `ENUM` literal of its column in database-schema.md:
//! `as_db_str` returns the literal and `from_db_str` reads it back.

use crate::ids::TagId;

/// Declares a field-less enum with its one-to-one schema literals.
macro_rules! db_enum {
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
            /// The schema `ENUM` literal of this variant.
            #[must_use]
            pub const fn as_db_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $literal,)+
                }
            }

            /// The variant of a schema `ENUM` literal; `None` for any other string.
            #[must_use]
            pub fn from_db_str(literal: &str) -> Option<Self> {
                match literal {
                    $($literal => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

db_enum! {
    /// Kind of a Work Item (FR-WI-001); columns `work_items.kind`, `parent_kind`, `blocker_kind`.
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
    /// Every kind, in the order of FR-WI-001.
    pub const ALL: [Self; 8] = [
        Self::Epic,
        Self::Feature,
        Self::UserStory,
        Self::Task,
        Self::Defect,
        Self::Refactoring,
        Self::Spike,
        Self::Issue,
    ];

    /// The kinds a Work Item of this kind may have as parent under BR-WI-014, in FR-WI-001
    /// order; empty for a kind that never has a parent (BR-WI-016). The refusal of FR-WI-016
    /// names them (web-api.md Errors, `allowed_parent_kinds`).
    #[must_use]
    pub fn allowed_parent_kinds(self) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|parent| self.may_have_parent_of(*parent))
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

db_enum! {
    /// Type of a comment (BR-CMT-001); column `comments.kind`. The literal is the upper-case
    /// name.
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

db_enum! {
    /// State of a Sprint (FR-SPR-005); column `sprints.state`.
    SprintState {
        Planned => "planned",
        Active => "active",
        Closed => "closed",
    }
}

db_enum! {
    /// Project role of a user (FR-ACC-002, BR-ACC-001); column `project_roles.role`.
    Role {
        Owner => "owner",
        Member => "member",
        Viewer => "viewer",
    }
}

db_enum! {
    /// Kind of a CLI token, set at its creation and never changed (FR-AUTH-062); columns
    /// `tokens.kind` and `auth_codes.kind`.
    TokenKind {
        Login => "login",
        SetupToken => "setup-token",
    }
}

db_enum! {
    /// Action recorded by an audit entry (audit-log.md Inputs / Outputs); column
    /// `audit_log.action` of both logs.
    AuditAction {
        Create => "create",
        Modify => "modify",
        Delete => "delete",
    }
}

db_enum! {
    /// Entity named by a project audit entry (FR-AUD-009, FR-AUD-015); column
    /// `planner_<project>.audit_log.entity`.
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

db_enum! {
    /// Entity named by a platform audit entry (FR-AUD-007); column `planner.audit_log.entity`.
    PlatformAuditEntity {
        Project => "project",
        User => "user",
        Role => "role",
        Token => "token",
    }
}

db_enum! {
    /// Technical lifecycle state of a project, not part of the API
    /// (data-integrity-and-concurrency.md, Project provisioning and deletion); column
    /// `projects.state`.
    ProjectState {
        Provisioning => "provisioning",
        Active => "active",
        Deleting => "deleting",
    }
}

/// Kind of a board column (FR-KBN-002, FR-KBN-003). In the database: `board_columns.kind` plus
/// `tag_id`, which is set exactly for `Tag` (`ck_board_columns_tag`).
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
    /// The schema literal of `board_columns.kind`.
    #[must_use]
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Tag(_) => "tag",
            Self::Closed => "closed",
        }
    }

    /// The tag of a `Tag` column, stored in `board_columns.tag_id`; `None` otherwise.
    #[must_use]
    pub const fn tag_id(self) -> Option<TagId> {
        match self {
            Self::Tag(tag) => Some(tag),
            Self::Open | Self::Closed => None,
        }
    }

    /// The kind stored as `kind` literal plus `tag_id`. `None` when the literal is unknown or
    /// `tag_id` is not set exactly for `tag` (`ck_board_columns_tag`).
    #[must_use]
    pub fn from_db_str(literal: &str, tag_id: Option<TagId>) -> Option<Self> {
        match (literal, tag_id) {
            ("open", None) => Some(Self::Open),
            ("tag", Some(tag)) => Some(Self::Tag(tag)),
            ("closed", None) => Some(Self::Closed),
            _ => None,
        }
    }
}
