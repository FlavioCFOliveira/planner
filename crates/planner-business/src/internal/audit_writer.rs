//! Audit writer: collects the audit entries of one operation and writes them with one
//! `createddt` (L5; layered-architecture.md, Internal components).
//!
//! The entries of an operation (FR-AUD-002, FR-AUD-014) are inserted in the operation's
//! transaction, all with one `createddt` taken once from the business clock (L5). They are
//! attributed to the acting user (BR-ACC-002, BR-AUTH-002) with the request's device: `GUI` for
//! a session caller (FR-AUTH-015), the token's device id otherwise (BR-AUTH-001, FR-AUD-005).
//! The one exception is the entries for tokens, which record the token's own `DEVICE-ID`
//! whatever the request's origin ([`AuditWriter::token`]; FR-AUD-005, FR-AUD-016).
//!
//! An operation adds its entries with [`AuditWriter::central`] and [`AuditWriter::project`],
//! then stamps them once with [`AuditWriter::finish`] and writes each log through its
//! repository's `create_many` ([`AuditEntries::write_central`],
//! [`AuditEntries::write_project`]). Automatic board placement records no entry (FR-KBN-021):
//! card maintenance never calls the writer.

use planner_business_contracts::caller::Caller;
use planner_data::backend::IDataBackend;
use planner_data::repositories::{ICentralAuditLogRepository, IProjectAuditLogRepository};
use planner_domain::entities::{AuditChange, NewAuditEntry};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::UserId;
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::{CliDeviceId, DeviceId, ProjectName};

use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::constraints::{self, Table};
use crate::internal::refusal::entity_refusal;
use crate::internal::tx_runner::{OnTable, OpError};

/// One entry before it is stamped: action, entity and its id, the changes of a `modify`
/// entry (FR-AUD-017), and the device of a token entry, which replaces the request's
/// (FR-AUD-016).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending<E> {
    action: AuditAction,
    entity: E,
    entityid: u32,
    deviceid: Option<DeviceId>,
    changes: Option<Vec<AuditChange>>,
}

/// Collects the audit entries of one operation (L5).
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "an operation's audit entries are written only through `finish`"]
pub struct AuditWriter {
    user: UserId,
    deviceid: DeviceId,
    central: Vec<Pending<PlatformAuditEntity>>,
    project: Vec<Pending<ProjectAuditEntity>>,
}

impl AuditWriter {
    /// A writer for the entries of `caller`'s operation: attributed to its user (BR-ACC-002,
    /// BR-AUTH-002), with `GUI` for a session and the token's device id for a token
    /// (FR-AUTH-015, BR-AUTH-001).
    pub fn for_caller(caller: &Caller) -> Self {
        Self::new(caller.user(), caller.device())
    }

    /// A writer for entries attributed to `user` on `deviceid`, for operations that run before
    /// a `Caller` exists (the login transaction: `GUI`, security.md OIDC login and First
    /// administrator).
    pub const fn new(user: UserId, deviceid: DeviceId) -> Self {
        Self {
            user,
            deviceid,
            central: Vec::new(),
            project: Vec::new(),
        }
    }

    /// Adds a `create` or `delete` entry of the central (platform) log (FR-AUD-007). A `modify`
    /// entry goes through [`AuditWriter::central_modify`].
    pub fn central(&mut self, action: AuditAction, entity: PlatformAuditEntity, entityid: u32) {
        self.central.push(Pending {
            action,
            entity,
            entityid,
            deviceid: None,
            changes: None,
        });
    }

    /// Adds a `modify` entry of the central log with its `changes` (FR-AUD-017); nothing when
    /// `changes` is empty: no field changed, no entry (TOQ-052).
    pub fn central_modify(
        &mut self,
        entity: PlatformAuditEntity,
        entityid: u32,
        changes: Vec<AuditChange>,
    ) {
        if !changes.is_empty() {
            self.central.push(Pending {
                action: AuditAction::Modify,
                entity,
                entityid,
                deviceid: None,
                changes: Some(changes),
            });
        }
    }

    /// Adds a central entry for a token, `create` or `modify` `token`, recorded with the
    /// token's own `DEVICE-ID` whatever the request's origin (FR-AUD-005, FR-AUD-016). A
    /// `modify` entry is a revocation: `revoked` `false` → `true`.
    pub fn token(&mut self, action: AuditAction, token: u32, deviceid: &CliDeviceId) {
        let changes = (action == AuditAction::Modify).then(changes::token_revoked);
        self.central.push(Pending {
            action,
            entity: PlatformAuditEntity::Token,
            entityid: token,
            deviceid: Some(DeviceId::Device(deviceid.clone())),
            changes,
        });
    }

    /// Adds a `create` or `delete` entry of the project log (FR-AUD-002, FR-AUD-009). A
    /// `modify` entry goes through [`AuditWriter::project_modify`].
    pub fn project(&mut self, action: AuditAction, entity: ProjectAuditEntity, entityid: u32) {
        self.project.push(Pending {
            action,
            entity,
            entityid,
            deviceid: None,
            changes: None,
        });
    }

    /// Adds a `modify` entry of the project log with its `changes` (FR-AUD-017); nothing when
    /// `changes` is empty: no field changed, no entry (TOQ-052).
    pub fn project_modify(
        &mut self,
        entity: ProjectAuditEntity,
        entityid: u32,
        changes: Vec<AuditChange>,
    ) {
        if !changes.is_empty() {
            self.project.push(Pending {
                action: AuditAction::Modify,
                entity,
                entityid,
                deviceid: None,
                changes: Some(changes),
            });
        }
    }

    /// Whether no entry was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.central.is_empty() && self.project.is_empty()
    }

    /// Stamps every entry with one `createddt`, read once from `clock` (L5), after the
    /// operation's deciding locks (L9).
    pub fn finish(self, clock: &impl IClock) -> Result<AuditEntries, OpError> {
        self.finish_at(clock.now())
    }

    /// Stamps every entry with `createddt`, for an operation that already read the clock for
    /// its own system columns and records the same instant (L5).
    ///
    /// # Errors
    ///
    /// `INTERNAL` when an entry's changes do not fit its action (DM9), a defect of the unit.
    pub fn finish_at(self, createddt: UtcDateTimeMs) -> Result<AuditEntries, OpError> {
        Ok(AuditEntries {
            central: stamp(self.central, createddt, self.user, &self.deviceid)?,
            project: stamp(self.project, createddt, self.user, &self.deviceid)?,
        })
    }
}

/// The entries of `pending`, each stamped with `createddt` and the actor.
fn stamp<E: Copy>(
    pending: Vec<Pending<E>>,
    createddt: UtcDateTimeMs,
    user: UserId,
    deviceid: &DeviceId,
) -> Result<Vec<NewAuditEntry<E>>, OpError> {
    pending
        .into_iter()
        .map(|p| {
            NewAuditEntry::new(
                createddt,
                user,
                p.deviceid.unwrap_or_else(|| deviceid.clone()),
                p.action,
                p.entity,
                p.entityid,
                p.changes,
            )
            .map_err(|e| OpError::from(entity_refusal(e)))
        })
        .collect()
}

/// The stamped entries of one operation, all with the same `createddt` (L5).
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "stamped audit entries must be written in the operation's transaction"]
pub struct AuditEntries {
    central: Vec<NewAuditEntry<PlatformAuditEntity>>,
    project: Vec<NewAuditEntry<ProjectAuditEntity>>,
}

impl AuditEntries {
    /// The central entries.
    #[must_use]
    pub fn central(&self) -> &[NewAuditEntry<PlatformAuditEntity>] {
        &self.central
    }

    /// The project entries.
    #[must_use]
    pub fn project(&self) -> &[NewAuditEntry<ProjectAuditEntity>] {
        &self.project
    }

    /// Writes the central entries in `tx` through `repository` (one `create_many`); does
    /// nothing when there is none.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn write_central<B, R>(
        &self,
        tx: &mut B::Tx<'_>,
        repository: &R,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        R: ICentralAuditLogRepository<B> + Sync,
    {
        async move {
            if self.central.is_empty() {
                return Ok(());
            }
            repository
                .create_many(Some(tx), &self.central)
                .await
                .on(Table::Central(constraints::central::Table::AuditLog))
        }
    }

    /// Writes the project entries in `tx` through `repository` into the log of `project`
    /// (one `create_many`); does nothing when there is none.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn write_project<B, R>(
        &self,
        tx: &mut B::Tx<'_>,
        repository: &R,
        project: &ProjectName,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        R: IProjectAuditLogRepository<B> + Sync,
    {
        async move {
            if self.project.is_empty() {
                return Ok(());
            }
            repository
                .create_many(Some(tx), project, &self.project)
                .await
                .on(Table::Project(constraints::project::Table::AuditLog))
        }
    }
}
