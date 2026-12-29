//! Transaction runner: begin, commit, rollback and the L4 retry; the mapping of `DataError` to
//! `BusinessError` (L4, DA7, LA13, LA22; layered-architecture.md Internal components, Errors).
//!
//! [`TxRunner::run`] begins a transaction through `IDataSource`, runs the operation in it and
//! commits. An operation receives the transaction by value and hands it back with its result,
//! so its future borrows nothing from the runner and stays `Send`:
//!
//! ```ignore
//! runner.run(|mut tx| async move {
//!     let result = async { /* repository calls with &mut tx */ }.await;
//!     (tx, result)
//! }).await
//! ```
//!
//! On `DataError::Retryable` (deadlock 1213, snapshot conflict 1020, lock wait timeout 1205)
//! from the operation, `begin` or `commit`, the runner rolls back and re-runs the whole
//! operation after a delay uniform in `[0, 10·4ⁿ⁻¹]` ms before retry *n*, at most 3 times;
//! then `RETRY_EXHAUSTED` (L4). The retry count is recorded as the field `retries` of the
//! `transaction` span. Every other error rolls back and is mapped once by
//! [`map_data_error`].

use std::future::Future;
use std::marker::PhantomData;
use std::time::Duration;

use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_data::backend::IDataBackend;
use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::source::IDataSource;
use rand::RngExt;
use tracing::Instrument;

use crate::internal::constraints::{Mapped, Table};
use crate::internal::permission::CheckError;
use crate::internal::refusal::internal_error;

/// Maximum number of retries after the first attempt (L4).
pub const MAX_RETRIES: u32 = 3;

/// The error of an operation run by [`TxRunner::run`].
#[derive(Debug)]
pub enum OpError {
    /// A data-layer error, with the table of the repository that returned it; `None` for the
    /// data source or a read whose table carries no constraint mapping (the permission check).
    Data {
        /// The error.
        error: DataError,
        /// The table of the repository called (layered-architecture.md Errors).
        table: Option<Table>,
    },
    /// A refusal decided by the business layer.
    Refused(BusinessError),
}

impl OpError {
    /// A data-layer error returned by a repository of `table`.
    #[must_use]
    pub const fn data(error: DataError, table: Table) -> Self {
        Self::Data {
            error,
            table: Some(table),
        }
    }
}

impl From<BusinessError> for OpError {
    fn from(error: BusinessError) -> Self {
        Self::Refused(error)
    }
}

impl From<CheckError> for OpError {
    fn from(error: CheckError) -> Self {
        match error {
            CheckError::Refused(error) => Self::Refused(error),
            CheckError::Data(error) => Self::Data { error, table: None },
        }
    }
}

/// Tags the `DataError` of a repository call with the repository's table.
pub trait OnTable<T> {
    /// The result, with a `DataError` turned into [`OpError::Data`] of `table`.
    fn on(self, table: Table) -> Result<T, OpError>;
}

impl<T> OnTable<T> for Result<T, DataError> {
    fn on(self, table: Table) -> Result<T, OpError> {
        self.map_err(|error| OpError::data(error, table))
    }
}

/// Runs operations in transactions of one data source.
#[derive(Debug)]
pub struct TxRunner<'a, B, D> {
    source: &'a D,
    /// Whether its transactions read the latest committed rows (L10).
    read_committed: bool,
    backend: PhantomData<fn() -> B>,
}

impl<'a, B, D> TxRunner<'a, B, D>
where
    B: IDataBackend,
    D: IDataSource<B>,
{
    /// A runner over `source`.
    #[must_use]
    pub const fn new(source: &'a D) -> Self {
        Self {
            source,
            read_committed: false,
            backend: PhantomData,
        }
    }

    /// A runner over `source` whose transactions read the latest committed rows
    /// (`IDataSource::begin_read_committed`): those that write the rows of a project
    /// (data-integrity-and-concurrency.md L10).
    #[must_use]
    pub const fn read_committed(source: &'a D) -> Self {
        Self {
            source,
            read_committed: true,
            backend: PhantomData,
        }
    }

    /// Begins one transaction of this runner.
    async fn begin(&self) -> Result<B::Tx<'static>, DataError> {
        if self.read_committed {
            self.source.begin_read_committed().await
        } else {
            self.source.begin().await
        }
    }

    /// Runs `operation` in a transaction and commits it; retries the whole operation on
    /// `DataError::Retryable` per L4; rolls back and maps every other error
    /// ([`map_data_error`]). A refusal ([`OpError::Refused`]) rolls back and is returned as
    /// is.
    pub async fn run<T, F, Fut>(&self, mut operation: F) -> Result<T, BusinessError>
    where
        F: FnMut(B::Tx<'static>) -> Fut,
        Fut: Future<Output = (B::Tx<'static>, Result<T, OpError>)>,
    {
        let span = tracing::debug_span!("transaction", retries = tracing::field::Empty);
        async {
            let mut retries = 0;
            let outcome = loop {
                let failure = match self.begin().await {
                    Err(error) => (error, None),
                    Ok(tx) => match operation(tx).await {
                        (tx, Ok(value)) => match self.source.commit(tx).await {
                            Ok(()) => break Ok(value),
                            Err(error) => (error, None),
                        },
                        (tx, Err(error)) => {
                            self.rollback(tx).await;
                            match error {
                                OpError::Refused(error) => break Err(error),
                                OpError::Data { error, table } => (error, table),
                            }
                        }
                    },
                };
                match failure {
                    (DataError::Retryable, _) if retries < MAX_RETRIES => {
                        retries += 1;
                        tokio::time::sleep(retry_delay(retries)).await;
                    }
                    (error, table) => break Err(map_data_error(error, table)),
                }
            };
            tracing::Span::current().record("retries", retries);
            outcome
        }
        .instrument(span)
        .await
    }

    /// Rolls back `tx`. A failed rollback changes nothing for the caller: the operation has
    /// already failed, and the connection discards an unfinished transaction.
    async fn rollback(&self, tx: B::Tx<'static>) {
        if let Err(error) = self.source.rollback(tx).await {
            tracing::warn!(%error, "transaction rollback failed");
        }
    }
}

/// The delay before retry `n` (1-based): uniform in `[0, 10·4ⁿ⁻¹]` ms, full jitter (L4).
fn retry_delay(n: u32) -> Duration {
    let max_micros = 10_000_u64 * 4_u64.pow(n.saturating_sub(1));
    Duration::from_micros(rand::rng().random_range(0..=max_micros))
}

/// Maps a `DataError` the operation did not decide on to its `BusinessError`
/// (layered-architecture.md Errors; web-api.md Status mapping), `table` being the table of the
/// repository that returned it:
///
/// * `UniqueViolation`, `ForeignKeyViolation`: the generated constraint mapping
///   ([`crate::internal::constraints`]);
/// * `InvalidInput`, `CheckViolation`, `Other`: `INTERNAL`, logged at ERROR with the table,
///   column and rule, the constraint, or the driver error (LA22);
/// * `Retryable` (after the retries): `RETRY_EXHAUSTED`; `PoolExhausted`: `POOL_EXHAUSTED`;
///   `IdSpaceExhausted`: `ID_SPACE_EXHAUSTED`;
/// * `NotFound`: decided by the operation; one that reaches the runner is a defect,
///   `INTERNAL`.
///
/// A constraint the mapping does not know, or a constraint violation without a table, is a
/// defect: `INTERNAL`, logged at ERROR.
#[must_use]
pub fn map_data_error(error: DataError, table: Option<Table>) -> BusinessError {
    match error {
        DataError::UniqueViolation { constraint } => match table.and_then(|t| t.unique(constraint))
        {
            Some(mapped) => constraint_refusal(mapped, constraint),
            None => unknown_constraint(constraint, table),
        },
        DataError::ForeignKeyViolation { constraint, kind } => {
            let referenced = kind == ForeignKeyKind::Referenced;
            match table.and_then(|t| t.foreign_key(constraint, referenced)) {
                Some(mapped) => constraint_refusal(mapped, constraint),
                None => unknown_constraint(constraint, table),
            }
        }
        DataError::CheckViolation { constraint } => {
            tracing::error!(
                constraint,
                known = table.is_some_and(|t| t.is_check(constraint)),
                "CHECK constraint refused a write: a business validation is missing (LA22)"
            );
            internal_error()
        }
        DataError::InvalidInput {
            table,
            column,
            rule,
        } => {
            tracing::error!(
                table,
                column,
                rule,
                "data layer refused an input: a business validation is missing (LA22)"
            );
            internal_error()
        }
        DataError::Other(source) => {
            tracing::error!(error = %source, "data layer error (LA22)");
            internal_error()
        }
        DataError::NotFound => {
            tracing::error!("data layer NotFound not decided by the operation");
            internal_error()
        }
        DataError::Retryable => BusinessError::new(
            ErrorKind::Unavailable,
            Code::RetryExhausted,
            "The operation conflicted with concurrent operations; retry later.",
        ),
        DataError::PoolExhausted => BusinessError::new(
            ErrorKind::Unavailable,
            Code::PoolExhausted,
            "No database connection is available; retry later.",
        ),
        DataError::IdSpaceExhausted { .. } => BusinessError::new(
            ErrorKind::Internal,
            Code::IdSpaceExhausted,
            format!(
                "No id is left for a new {}.",
                table.map_or("entity", Table::entity)
            ),
        ),
    }
}

/// The refusal of a mapped constraint violation (409, or 422 for `REFERENCE_NOT_FOUND` by
/// code, LA33), with the `detail` of its code (W16, FR-PLT-010).
fn constraint_refusal(mapped: Mapped, constraint: &str) -> BusinessError {
    let detail = constraint_detail(mapped.code).unwrap_or_else(|| {
        // Every code the generated mapping returns has a text; a code without one is a defect
        // of this table, reported without hiding the code from the caller.
        tracing::error!(code = %mapped.code, "constraint code without a detail (W16)");
        "The change conflicts with an existing row."
    });
    // A service locking read precedes the write of each of these codes, so the constraint path
    // is unreachable while it holds; reached, it is a defect, logged at ERROR, and the refusal
    // carries no extension member (web-api.md Constraint refusal details).
    let safety_net = match mapped.code {
        Code::SprAlreadyActive => Some("a Sprint activation (FR-SPR-008)"),
        Code::SprHasItems => Some("a Sprint deletion (FR-SPR-021)"),
        Code::RelHasItems => Some("a Release deletion (FR-REL-016)"),
        Code::AccAlreadyMember => Some("a member add (FR-ACC-025)"),
        _ => None,
    };
    if let Some(operation) = safety_net {
        tracing::error!(
            code = %mapped.code,
            constraint,
            "the constraint refused {operation} that the locking read let through"
        );
    }
    let error = BusinessError::new(ErrorKind::Conflict, mapped.code, detail);
    match mapped.requirement {
        Some(requirement) => error.with_requirement(requirement),
        None => error,
    }
}

/// The `detail` of a refusal mapped from a constraint violation, by its `code` (web-api.md
/// Constraint refusal details; W16, FR-PLT-010): one text per code, so refusals for different
/// rules are told apart; `KBN_DUPLICATE_COLUMN` has the text of its service refusal. `None` for
/// a code the constraint mapping never returns.
#[must_use]
pub const fn constraint_detail(code: Code) -> Option<&'static str> {
    Some(match code {
        Code::AccAlreadyMember => "The user already holds a role in this project.",
        Code::SprAlreadyActive => {
            "Another Sprint of this project is already active; close it before activating this one."
        }
        Code::SprNameTaken => {
            "Another Sprint of this project already has this name (letter case and accents are \
             ignored)."
        }
        Code::SprHasItems => {
            "Work Items are assigned to this Sprint, so it cannot be deleted; unassign them first."
        }
        Code::RelNameTaken => {
            "Another Release of this project already has this name (letter case and accents are \
             ignored)."
        }
        Code::RelHasItems => {
            "Work Items are assigned to this Release, so it cannot be deleted; unassign them first."
        }
        Code::WiLinkExists => "The Issue already blocks this Work Item.",
        Code::TagDuplicate => "Another tag of this project already has this name and value.",
        Code::TagAlreadyApplied => "The Work Item already has this tag.",
        Code::KbnNameTaken => {
            "Another board of this project already has this name (letter case and accents are \
             ignored)."
        }
        Code::KbnDuplicateColumn => "The board already has a column for that tag.",
        Code::Duplicate => "A row with the same key already exists.",
        Code::InUse => "The row is still referenced.",
        Code::ReferenceNotFound => "A referenced row does not exist.",
        _ => return None,
    })
}

/// A constraint violation the mapping does not know: a defect.
fn unknown_constraint(constraint: &str, table: Option<Table>) -> BusinessError {
    tracing::error!(
        constraint,
        table = table.map(Table::name),
        database = table.map(Table::database),
        "constraint violation without a mapping"
    );
    internal_error()
}
