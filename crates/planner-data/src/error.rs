//! `DataError`: the neutral data-layer error (LA13).

use std::error::Error;
use std::fmt;

/// The neutral error of every data-layer operation (LA13).
///
/// An implementation crate maps its driver and validation errors to these variants; the business
/// layer decides what each means (layered-architecture.md Errors).
#[derive(Debug)]
pub enum DataError {
    /// An input refused before any statement was issued (LA19).
    InvalidInput {
        /// Table the value was meant for.
        table: &'static str,
        /// Column the value was meant for.
        column: &'static str,
        /// The storage rule the value breaks.
        rule: &'static str,
    },
    /// A row or file the operation required is absent.
    NotFound,
    /// A UNIQUE or PRIMARY KEY constraint refused the write.
    UniqueViolation {
        /// Constraint name as in database-schema.md.
        constraint: &'static str,
    },
    /// A FOREIGN KEY constraint refused the write.
    ForeignKeyViolation {
        /// Constraint name as in database-schema.md.
        constraint: &'static str,
        /// Which side of the reference made the write impossible.
        kind: ForeignKeyKind,
    },
    /// A CHECK constraint refused the write.
    CheckViolation {
        /// Constraint name as in database-schema.md.
        constraint: &'static str,
    },
    /// Deadlock, snapshot conflict or lock wait timeout: the business layer retries (L4).
    Retryable,
    /// No pooled connection within the acquire timeout (DA7).
    PoolExhausted,
    /// The `AUTO_INCREMENT` counter of `table` is exhausted: no id is left for a new row
    /// (database-schema.md D2; MariaDB error 167).
    IdSpaceExhausted {
        /// Table of the repository that issued the insert.
        table: &'static str,
    },
    /// Any other error, including an out-of-range value.
    Other(Box<dyn Error + Send + Sync>),
}

/// Why a FOREIGN KEY constraint refused a write.
///
/// The business layer maps the two cases to different refusals (web-api.md Status mapping): a
/// row that is still referenced (e.g. `SPR_HAS_ITEMS`) versus a reference to a row that does not
/// exist (`REFERENCE_NOT_FOUND`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ForeignKeyKind {
    /// The row being deleted or updated is still referenced by a child row (MariaDB 1451).
    Referenced,
    /// The row being written references a parent row that does not exist (MariaDB 1452).
    Missing,
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput {
                table,
                column,
                rule,
            } => write!(f, "invalid input for {table}.{column}: {rule}"),
            Self::NotFound => f.write_str("required row or file not found"),
            Self::UniqueViolation { constraint } => {
                write!(f, "unique constraint {constraint} violated")
            }
            Self::ForeignKeyViolation { constraint, kind } => match kind {
                ForeignKeyKind::Referenced => write!(
                    f,
                    "foreign key constraint {constraint} violated: row is still referenced"
                ),
                ForeignKeyKind::Missing => write!(
                    f,
                    "foreign key constraint {constraint} violated: referenced row is missing"
                ),
            },
            Self::CheckViolation { constraint } => {
                write!(f, "check constraint {constraint} violated")
            }
            Self::Retryable => f.write_str("retryable transaction conflict"),
            Self::PoolExhausted => f.write_str("connection pool exhausted"),
            Self::IdSpaceExhausted { table } => {
                write!(f, "id space of table {table} exhausted")
            }
            Self::Other(source) => write!(f, "data layer error: {source}"),
        }
    }
}

impl Error for DataError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Other(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}
