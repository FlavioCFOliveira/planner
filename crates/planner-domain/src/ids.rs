//! Typed identifiers of the domain model (domain-model.md, database-schema.md D2).
//!
//! Each entity has its own id type, so ids of different entities cannot be confused at compile
//! time. The width follows the column: `u16` for `SMALLINT UNSIGNED`; `u32` checked
//! ≤ 16,777,215 for `MEDIUMINT UNSIGNED`; plain `u32` for `INT UNSIGNED`. Project-scoped ids are
//! unique only within their project (BR-PRJ-001).

use std::error::Error;
use std::fmt;

/// Largest value of a `MEDIUMINT UNSIGNED` column (database-schema.md D2).
pub const MEDIUMINT_UNSIGNED_MAX: u32 = 16_777_215;

/// A value above [`MEDIUMINT_UNSIGNED_MAX`] given to a `MEDIUMINT`-sized id (D2).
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
            "{} {} exceeds {MEDIUMINT_UNSIGNED_MAX} (database-schema.md D2)",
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

/// Declares a `u32` id newtype checked against the `MEDIUMINT UNSIGNED` range.
macro_rules! id_mediumint {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u32);

        impl $name {
            /// Wraps a raw id value, refusing one above [`MEDIUMINT_UNSIGNED_MAX`] (D2).
            pub const fn new(value: u32) -> Result<Self, IdOutOfRange> {
                if value <= MEDIUMINT_UNSIGNED_MAX {
                    Ok(Self(value))
                } else {
                    Err(IdOutOfRange {
                        id_type: stringify!($name),
                        value,
                    })
                }
            }

            /// The raw id value (≤ [`MEDIUMINT_UNSIGNED_MAX`]).
            #[must_use]
            pub const fn get(self) -> u32 {
                self.0
            }
        }
    };
}

id_full_range!(
    /// Id of a project (`projects.id`, `SMALLINT UNSIGNED`).
    ProjectId(u16)
);
id_full_range!(
    /// Id of a Sprint, unique within its project (`sprints.id`, `SMALLINT UNSIGNED`).
    SprintId(u16)
);
id_full_range!(
    /// Id of a Release, unique within its project (`releases.id`, `SMALLINT UNSIGNED`).
    ReleaseId(u16)
);
id_full_range!(
    /// Id of a Kanban board, unique within its project (`boards.id`, `SMALLINT UNSIGNED`).
    BoardId(u16)
);
id_full_range!(
    /// Id of a board column, unique within its project (`board_columns.id`, `SMALLINT UNSIGNED`).
    BoardColumnId(u16)
);
id_full_range!(
    /// Id of a tag, unique within its project (`tags.id`, `SMALLINT UNSIGNED`).
    TagId(u16)
);
id_mediumint!(
    /// Id of a user (`users.id`, `MEDIUMINT UNSIGNED`; FR-IDN-025).
    UserId
);
id_mediumint!(
    /// Id of a project role (`project_roles.id`, `MEDIUMINT UNSIGNED`).
    ProjectRoleId
);
id_mediumint!(
    /// Id of a CLI token (`tokens.id`, `MEDIUMINT UNSIGNED`).
    TokenId
);
id_mediumint!(
    /// Id of a Work Item, unique within its project (`work_items.id`, `MEDIUMINT UNSIGNED`;
    /// FR-WI-003).
    WorkItemId
);
id_full_range!(
    /// Id of a comment, unique within its project (`comments.id`, `INT UNSIGNED`; FR-CMT-004).
    CommentId(u32)
);
id_full_range!(
    /// Id of a refresh credential of a `login` token (`refresh_credentials.id`, `INT UNSIGNED`;
    /// database-schema.md D2, D29).
    RefreshCredentialId(u32)
);
id_full_range!(
    /// Id of an audit entry: `INT UNSIGNED` in project databases, `MEDIUMINT UNSIGNED` in the
    /// central database. One type serves both logs; the central range is checked by the data
    /// layer (LA19).
    AuditEntryId(u32)
);
