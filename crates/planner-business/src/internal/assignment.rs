//! May a Work Item go to a Sprint or a Release, or leave the one it is in (FR-SPR-011, FR-SPR-020,
//! FR-REL-007, FR-REL-015): the one answer of the creation, the edit, the bulk edit and the bulk
//! assignment.
//!
//! The kind of the Work Item is refused first, the reason nobody can lift; then the Sprint that
//! is closed or the Release that is released, the one left before the one joined.
//!
//! The single door to those refusals: no other file of this crate names their codes
//! (`planner-server`, `tests/architecture.rs`).

use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_domain::entities::{Release, Sprint};
use planner_domain::enums::{SprintState, WorkItemKind};

use crate::internal::refusal::conflict;
use crate::internal::tx_runner::OpError;

/// What a Work Item is assigned to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// A Sprint.
    Sprint,
    /// A Release.
    Release,
}

/// A Sprint or a Release of the check: its id and whether its assignments are frozen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// The id.
    pub id: u16,
    /// Whether the Sprint is closed, or the Release released.
    pub frozen: bool,
}

impl From<&Sprint> for End {
    fn from(sprint: &Sprint) -> Self {
        Self {
            id: sprint.id.get(),
            frozen: sprint_closed(Some(sprint)),
        }
    }
}

impl From<&Release> for End {
    fn from(release: &Release) -> Self {
        Self {
            id: release.id.get(),
            frozen: release_released(Some(release)),
        }
    }
}

/// Why an assignment is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The kind of the Work Item never joins a Sprint, or a Release.
    Kind(Plan),
    /// The assignments are frozen. `source` is the Sprint or Release the Work Item would leave,
    /// when that is the frozen one: a removal, or a move out of it; `None` for an assignment to
    /// a frozen one from one that is not frozen or from none (web-api.md Errors).
    Frozen {
        /// Of a Sprint or of a Release.
        plan: Plan,
        /// The frozen one it would leave.
        source: Option<u16>,
    },
}

impl Refused {
    /// The code and the requirement of the refusal.
    #[must_use]
    pub const fn rule(self) -> (Code, &'static str) {
        match self {
            Self::Kind(Plan::Sprint) => (Code::SprKindNotAllowed, "FR-SPR-011"),
            Self::Kind(Plan::Release) => (Code::RelKindNotAllowed, "FR-REL-007"),
            Self::Frozen {
                plan: Plan::Sprint, ..
            } => (Code::SprAssignmentFrozen, "FR-SPR-020"),
            Self::Frozen {
                plan: Plan::Release,
                ..
            } => (Code::RelAssignmentFrozen, "FR-REL-015"),
        }
    }

    /// The frozen Sprint or Release the Work Item would leave.
    #[must_use]
    pub fn frozen_source(self) -> Option<u32> {
        match self {
            Self::Kind(_) => None,
            Self::Frozen { source, .. } => source.map(u32::from),
        }
    }
}

impl From<Refused> for BusinessError {
    fn from(refused: Refused) -> Self {
        let (code, requirement) = refused.rule();
        let source = refused.frozen_source();
        match refused {
            Refused::Kind(Plan::Sprint) => conflict(
                code,
                requirement,
                "A Work Item of this kind cannot join a Sprint.",
            ),
            Refused::Kind(Plan::Release) => conflict(
                code,
                requirement,
                "A Work Item of this kind cannot join a Release.",
            ),
            Refused::Frozen {
                plan: Plan::Sprint, ..
            } => conflict(
                code,
                requirement,
                "The assignments of a closed Sprint are frozen.",
            )
            .with_extension(ErrorExtension::ClosedSprint(source)),
            Refused::Frozen {
                plan: Plan::Release,
                ..
            } => conflict(
                code,
                requirement,
                "The assignments of a released Release are frozen.",
            )
            .with_extension(ErrorExtension::ReleasedRelease(source)),
        }
    }
}

impl From<Refused> for OpError {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused.into())
    }
}

/// Whether every one of `kinds` may join a Sprint, or a Release (FR-SPR-011, FR-REL-007).
#[must_use]
pub fn admits(plan: Plan, kinds: &[WorkItemKind]) -> bool {
    kinds.iter().all(|kind| match plan {
        Plan::Sprint => kind.may_join_sprint(),
        Plan::Release => kind.may_join_release(),
    })
}

/// Whether a Work Item of `kind` may go from `current` to `target`, both of `plan` and locked by
/// the caller; `None` is no Sprint, or no Release. The caller has found that they differ.
///
/// # Errors
///
/// The first reason that refuses it, the kind before the freeze.
pub fn check(
    plan: Plan,
    kind: WorkItemKind,
    current: Option<End>,
    target: Option<End>,
) -> Result<(), Refused> {
    if target.is_some() && !admits(plan, &[kind]) {
        return Err(Refused::Kind(plan));
    }
    match (current, target) {
        (Some(End { id, frozen: true }), _) => Err(Refused::Frozen {
            plan,
            source: Some(id),
        }),
        (_, Some(End { frozen: true, .. })) => Err(Refused::Frozen { plan, source: None }),
        _ => Ok(()),
    }
}

/// [`check`] of a Sprint.
///
/// # Errors
///
/// As [`check`].
pub fn check_sprint(
    kind: WorkItemKind,
    current: Option<&Sprint>,
    target: Option<&Sprint>,
) -> Result<(), Refused> {
    check(
        Plan::Sprint,
        kind,
        current.map(End::from),
        target.map(End::from),
    )
}

/// [`check`] of a Release.
///
/// # Errors
///
/// As [`check`].
pub fn check_release(
    kind: WorkItemKind,
    current: Option<&Release>,
    target: Option<&Release>,
) -> Result<(), Refused> {
    check(
        Plan::Release,
        kind,
        current.map(End::from),
        target.map(End::from),
    )
}

/// Whether `sprint` is closed (FR-SPR-020, FR-CLS-006).
#[must_use]
pub fn sprint_closed(sprint: Option<&Sprint>) -> bool {
    sprint.is_some_and(|s| s.state() == SprintState::Closed)
}

/// Whether `release` is released (FR-REL-015, FR-CLS-006).
#[must_use]
pub fn release_released(release: Option<&Release>) -> bool {
    release.is_some_and(|r| r.releaseddt().is_some())
}

/// The closed Sprint and the released Release among `sprint` and `release`, those of one Work
/// Item, locked by the caller: what forbids its reopening (FR-CLS-006) and its deletion
/// (FR-WI-024), as the refusal names them. `None` when neither is frozen.
#[must_use]
pub fn frozen_in(sprint: Option<&Sprint>, release: Option<&Release>) -> Option<ErrorExtension> {
    let frozen = |end: Option<End>| end.filter(|e| e.frozen).map(|e| u32::from(e.id));
    let closed_sprint = frozen(sprint.map(End::from));
    let released_release = frozen(release.map(End::from));
    (closed_sprint.is_some() || released_release.is_some()).then_some(ErrorExtension::Frozen {
        closed_sprint,
        released_release,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: Option<End> = Some(End {
        id: 1,
        frozen: false,
    });
    const FROZEN: Option<End> = Some(End {
        id: 2,
        frozen: true,
    });

    /// FR-SPR-011, FR-SPR-020, FR-REL-007, FR-REL-015: the kind, then the one left, then the one
    /// joined.
    #[test]
    fn the_kind_is_refused_before_the_freeze_and_the_source_before_the_target() {
        for (plan, never, admitted) in [
            (Plan::Sprint, WorkItemKind::Epic, WorkItemKind::Task),
            (Plan::Release, WorkItemKind::Issue, WorkItemKind::Epic),
        ] {
            for target in [OPEN, FROZEN] {
                for current in [None, OPEN, FROZEN] {
                    assert_eq!(
                        check(plan, never, current, target),
                        Err(Refused::Kind(plan)),
                        "{current:?} {target:?}"
                    );
                }
            }
            let frozen = |source| Err(Refused::Frozen { plan, source });
            for (current, target, expected) in [
                (None, OPEN, Ok(())),
                (OPEN, None, Ok(())),
                (OPEN, OPEN, Ok(())),
                (None, FROZEN, frozen(None)),
                (OPEN, FROZEN, frozen(None)),
                (FROZEN, None, frozen(Some(2))),
                (FROZEN, OPEN, frozen(Some(2))),
                (FROZEN, FROZEN, frozen(Some(2))),
            ] {
                assert_eq!(
                    check(plan, admitted, current, target),
                    expected,
                    "{plan:?} {current:?} {target:?}"
                );
            }
        }
    }
}
