//! Typed identifiers of the domain model (domain-model.md).
//!
//! Each entity has its own id type, so ids of different entities cannot be confused at compile
//! time. An id holds two, three or four bytes: `u16`, `u32` checked ≤ [`THREE_BYTE_ID_MAX`], or
//! plain `u32`. Project-scoped ids are unique only within their project (BR-PRJ-001).

use std::error::Error;
use std::fmt;

/// Largest value of an id of three bytes.
pub const THREE_BYTE_ID_MAX: u32 = 16_777_215;

/// A value above [`THREE_BYTE_ID_MAX`] given to an id of three bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdOutOfRange {
    id_type: &'static str,
    value: u32,
}

impl IdOutOfRange {
    /// Name of the id type that refused the value.
    #[must_use]
    pub const fn id_type(&self) -> &'static str {
        self.id_type
    }

    /// The refused value.
    #[must_use]
    pub const fn value(&self) -> u32 {
        self.value
    }
}

impl fmt::Display for IdOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} exceeds {THREE_BYTE_ID_MAX}",
            self.id_type, self.value
        )
    }
}

impl Error for IdOutOfRange {}

/// Declares an id newtype whose whole primitive range is valid.
macro_rules! id_full_range {
    ($(#[$meta:meta])* $name:ident($inner:ty)) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name($inner);

        impl $name {
            /// Wraps a raw id value.
            #[must_use]
            pub const fn new(value: $inner) -> Self {
                Self(value)
            }

            /// The raw id value.
            #[must_use]
            pub const fn get(self) -> $inner {
                self.0
            }
        }
    };
}

/// Declares a `u32` id newtype checked against [`THREE_BYTE_ID_MAX`].
macro_rules! id_three_bytes {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u32);

        impl $name {
            /// Wraps a raw id value, refusing one above [`THREE_BYTE_ID_MAX`].
            pub const fn new(value: u32) -> Result<Self, IdOutOfRange> {
                if value <= THREE_BYTE_ID_MAX {
                    Ok(Self(value))
                } else {
                    Err(IdOutOfRange {
                        id_type: stringify!($name),
                        value,
                    })
                }
            }

            /// The raw id value (≤ [`THREE_BYTE_ID_MAX`]).
            #[must_use]
            pub const fn get(self) -> u32 {
                self.0
            }
        }
    };
}

id_full_range!(
    /// Id of a project.
    ProjectId(u16)
);
id_full_range!(
    /// Id of a Sprint, unique within its project.
    SprintId(u16)
);
id_full_range!(
    /// Id of a Release, unique within its project.
    ReleaseId(u16)
);
id_full_range!(
    /// Id of a Kanban board, unique within its project.
    BoardId(u16)
);
id_full_range!(
    /// Id of a board column, unique within its project.
    BoardColumnId(u16)
);
id_full_range!(
    /// Id of a tag, unique within its project.
    TagId(u16)
);
id_three_bytes!(
    /// Id of a user (FR-IDN-025).
    UserId
);
id_three_bytes!(
    /// Id of a project role.
    ProjectRoleId
);
id_three_bytes!(
    /// Id of a CLI token.
    TokenId
);
id_three_bytes!(
    /// Id of a Work Item, unique within its project (FR-WI-003).
    WorkItemId
);
id_full_range!(
    /// Id of a comment, unique within its project (FR-CMT-004).
    CommentId(u32)
);
id_full_range!(
    /// Id of a refresh credential of a `login` token.
    RefreshCredentialId(u32)
);
id_full_range!(
    /// Id of an audit entry, of a project or of the platform. One type serves both logs; the
    /// range each one stores is checked by the data layer (LA19).
    AuditEntryId(u32)
);
