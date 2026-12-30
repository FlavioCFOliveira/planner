//! Unit tests of `Sprint` and `Release` (testing.md T1; domain-model.md Sprint, Release, DM5,
//! DM6).

use planner_domain::entities::{EntityError, NewRelease, NewSprint, Release, Sprint};
use planner_domain::enums::{ReleaseState, SprintState};
use planner_domain::ids::{ReleaseId, SprintId};
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200};
use time::{Date, Month};

fn date(day: u8) -> UtcDate {
    UtcDate::new(Date::from_calendar_date(2026, Month::November, day).unwrap())
}

fn name(text: &str) -> Name200 {
    Name200::new(text).unwrap()
}

fn sprint(state: SprintState) -> Sprint {
    Sprint::restore(
        SprintId::new(1),
        name("Sprint 1"),
        Some(LongText::new("goal").unwrap()),
        date(2),
        date(15),
        state,
    )
}

const STATES: [SprintState; 3] = [
    SprintState::Planned,
    SprintState::Active,
    SprintState::Closed,
];

// ------------------------------------------------------------------------------------------
// NewSprint
// ------------------------------------------------------------------------------------------

#[test]
fn fr_spr_003_fr_spr_006_new_sprint_is_planned_and_keeps_its_fields() {
    let new = NewSprint::new(
        name("S"),
        Some(LongText::new("g").unwrap()),
        date(1),
        date(14),
    )
    .unwrap();
    assert_eq!(new.name().as_str(), "S");
    assert_eq!(new.goal().map(LongText::as_str), Some("g"));
    assert_eq!((new.startdt(), new.enddt()), (date(1), date(14)));
    assert_eq!(new.state(), SprintState::Planned);
    assert_eq!(
        NewSprint::new(name("S"), None, date(1), date(2))
            .unwrap()
            .goal(),
        None
    );
}

#[test]
fn fr_spr_017_new_sprint_accepts_enddt_equal_to_startdt() {
    let new = NewSprint::new(name("S"), None, date(5), date(5)).unwrap();
    assert_eq!(new.startdt(), new.enddt());
}

#[test]
fn fr_spr_017_new_sprint_refuses_enddt_before_startdt() {
    let err = NewSprint::new(name("S"), None, date(5), date(4)).unwrap_err();
    assert_eq!(err, EntityError::SprintEndBeforeStart);
    assert_eq!(err.requirement(), Some("FR-SPR-017"));
}

// ------------------------------------------------------------------------------------------
// Sprint transitions (FR-SPR-007, DM5)
// ------------------------------------------------------------------------------------------

#[test]
fn la8_sprint_restore_keeps_every_field() {
    let s = sprint(SprintState::Active);
    assert_eq!(s.id, SprintId::new(1));
    assert_eq!(s.name().as_str(), "Sprint 1");
    assert_eq!(s.goal().map(LongText::as_str), Some("goal"));
    assert_eq!(
        (s.startdt(), s.enddt(), s.state()),
        (date(2), date(15), SprintState::Active)
    );
}

#[test]
fn fr_spr_007_activate_is_allowed_only_from_planned() {
    for from in STATES {
        let mut s = sprint(from);
        let result = s.activate();
        if from == SprintState::Planned {
            assert_eq!(result, Ok(()));
            assert_eq!(s.state(), SprintState::Active);
        } else {
            let err = result.unwrap_err();
            assert_eq!(
                err,
                EntityError::SprintInvalidTransition {
                    from,
                    to: SprintState::Active
                }
            );
            assert_eq!(err.requirement(), Some("FR-SPR-007"));
            assert_eq!(s, sprint(from), "unchanged after refusal");
        }
    }
}

#[test]
fn fr_spr_007_close_is_allowed_only_from_active() {
    for from in STATES {
        let mut s = sprint(from);
        let result = s.close();
        if from == SprintState::Active {
            assert_eq!(result, Ok(()));
            assert_eq!(s.state(), SprintState::Closed);
        } else {
            let err = result.unwrap_err();
            assert_eq!(
                err,
                EntityError::SprintInvalidTransition {
                    from,
                    to: SprintState::Closed
                }
            );
            assert_eq!(s, sprint(from), "unchanged after refusal");
        }
    }
}

#[test]
fn fr_spr_007_full_lifecycle_planned_active_closed() {
    let mut s = sprint(SprintState::Planned);
    s.activate().unwrap();
    s.close().unwrap();
    assert_eq!(s.state(), SprintState::Closed);
}

#[test]
fn fr_spr_007_dm5_repeated_activate_and_close_are_refused() {
    let mut s = sprint(SprintState::Planned);
    s.activate().unwrap();
    assert_eq!(
        s.activate(),
        Err(EntityError::SprintInvalidTransition {
            from: SprintState::Active,
            to: SprintState::Active
        })
    );
    s.close().unwrap();
    assert_eq!(
        s.close(),
        Err(EntityError::SprintInvalidTransition {
            from: SprintState::Closed,
            to: SprintState::Closed
        })
    );
}

#[test]
fn fr_spr_007_planned_to_closed_and_out_of_closed_are_refused() {
    assert!(sprint(SprintState::Planned).close().is_err());
    assert!(sprint(SprintState::Closed).activate().is_err());
}

// ------------------------------------------------------------------------------------------
// Sprint edits (FR-SPR-017, FR-SPR-022)
// ------------------------------------------------------------------------------------------

#[test]
fn fr_spr_024_planned_and_active_sprints_are_editable() {
    for state in [SprintState::Planned, SprintState::Active] {
        let mut s = sprint(state);
        s.rename(name("Renamed")).unwrap();
        s.set_goal(None).unwrap();
        s.set_dates(date(10), date(10)).unwrap();
        assert_eq!(s.name().as_str(), "Renamed");
        assert_eq!(s.goal(), None);
        assert_eq!((s.startdt(), s.enddt()), (date(10), date(10)));
        s.set_goal(Some(LongText::new("new goal").unwrap()))
            .unwrap();
        assert_eq!(s.goal().map(LongText::as_str), Some("new goal"));
        assert_eq!(s.state(), state);
    }
}

#[test]
fn fr_spr_022_a_closed_sprint_is_frozen() {
    let closed = sprint(SprintState::Closed);
    let mut s = closed.clone();
    for result in [
        s.rename(name("Renamed")),
        s.set_goal(None),
        s.set_dates(date(3), date(4)),
        // Frozen is reported even when the dates are also invalid.
        s.set_dates(date(4), date(3)),
    ] {
        let err = result.unwrap_err();
        assert_eq!(err, EntityError::SprintFrozen);
        assert_eq!(err.requirement(), Some("FR-SPR-022"));
    }
    assert_eq!(s, closed);
}

#[test]
fn fr_spr_017_set_dates_refuses_enddt_before_startdt_and_changes_nothing() {
    let mut s = sprint(SprintState::Planned);
    assert_eq!(
        s.set_dates(date(10), date(9)),
        Err(EntityError::SprintEndBeforeStart)
    );
    assert_eq!(s, sprint(SprintState::Planned));
}

// ------------------------------------------------------------------------------------------
// Release
// ------------------------------------------------------------------------------------------

fn release(releaseddt: Option<UtcDate>) -> Release {
    Release::restore(
        ReleaseId::new(1),
        name("1.0"),
        Some(LongText::new("first").unwrap()),
        Some(date(20)),
        releaseddt,
    )
}

#[test]
fn fr_rel_004_dm6_new_release_is_unreleased() {
    let new = NewRelease::new(
        name("1.0"),
        Some(LongText::new("d").unwrap()),
        Some(date(20)),
    );
    assert_eq!(new.name().as_str(), "1.0");
    assert_eq!(new.desc().map(LongText::as_str), Some("d"));
    assert_eq!(new.plandt(), Some(date(20)));
    assert_eq!(new.releaseddt(), None);
    let bare = NewRelease::new(name("2.0"), None, None);
    assert_eq!(
        (bare.desc(), bare.plandt(), bare.releaseddt()),
        (None, None, None)
    );
}

#[test]
fn la8_release_restore_keeps_every_field() {
    let r = release(Some(date(21)));
    assert_eq!(r.id, ReleaseId::new(1));
    assert_eq!(r.name().as_str(), "1.0");
    assert_eq!(r.desc().map(LongText::as_str), Some("first"));
    assert_eq!(
        (r.plandt(), r.releaseddt()),
        (Some(date(20)), Some(date(21)))
    );
}

#[test]
fn fr_rel_021_an_unreleased_release_is_editable() {
    let mut r = release(None);
    r.rename(name("1.1")).unwrap();
    r.set_desc(None).unwrap();
    r.set_plandt(None).unwrap();
    assert_eq!(
        (r.name().as_str(), r.desc(), r.plandt()),
        ("1.1", None, None)
    );
    r.set_desc(Some(LongText::new("again").unwrap())).unwrap();
    r.set_plandt(Some(date(25))).unwrap();
    assert_eq!(r.desc().map(LongText::as_str), Some("again"));
    assert_eq!(r.plandt(), Some(date(25)));
}

#[test]
fn fr_rel_013_release_sets_releaseddt() {
    let mut r = release(None);
    r.release(date(22)).unwrap();
    assert_eq!(r.releaseddt(), Some(date(22)));
}

#[test]
fn fr_rel_019_dm5_a_released_release_is_frozen_and_not_released_again() {
    let released = release(Some(date(21)));
    let mut r = released.clone();
    for result in [
        r.rename(name("1.1")),
        r.set_desc(None),
        r.set_plandt(None),
        r.release(date(22)),
        r.release(date(21)),
    ] {
        let err = result.unwrap_err();
        assert_eq!(err, EntityError::ReleaseAlreadyReleased);
        assert_eq!(err.requirement(), Some("FR-REL-019"));
    }
    assert_eq!(r, released);
}

/// FR-SPR-007, FR-SPR-022, FR-SPR-023, FR-REL-019, FR-REL-020: what the state allows, as the flags
/// say it, is what the methods accept.
#[test]
fn what_the_state_allows_is_what_the_methods_accept() {
    for state in STATES {
        let s = sprint(state);
        let closed = state == SprintState::Closed;
        assert_eq!(s.is_closed(), closed, "{state:?}");
        assert_eq!(s.can_delete(), !closed, "{state:?}");
        assert_eq!(s.can_edit(), s.clone().rename(name("S")).is_ok());
        assert_eq!(s.can_edit(), s.clone().set_goal(None).is_ok());
        assert_eq!(s.can_edit(), s.clone().set_dates(date(1), date(2)).is_ok());
        assert_eq!(s.can_activate(), s.clone().activate().is_ok());
        assert_eq!(s.can_close(), s.clone().close().is_ok());
        assert_eq!(
            (s.can_edit(), s.can_activate(), s.can_close()),
            (
                !closed,
                state == SprintState::Planned,
                state == SprintState::Active
            )
        );
    }
    for released in [None, Some(date(3))] {
        let r = release(released);
        assert_eq!(r.is_released(), released.is_some());
        // FR-REL-004, BR-REL-003: the state is derived from `releaseddt`.
        let state = if released.is_some() {
            ReleaseState::Released
        } else {
            ReleaseState::Unreleased
        };
        assert_eq!(r.state(), state);
        assert_eq!(state.has_releaseddt(), r.releaseddt().is_some());
        assert_eq!(r.can_delete(), released.is_none());
        assert_eq!(r.can_edit(), r.clone().rename(name("R")).is_ok());
        assert_eq!(r.can_edit(), r.clone().set_desc(None).is_ok());
        assert_eq!(r.can_edit(), r.clone().set_plandt(None).is_ok());
        assert_eq!(r.can_release(), r.clone().release(date(4)).is_ok());
        assert_eq!(
            (r.can_edit(), r.can_release()),
            (released.is_none(), released.is_none())
        );
    }
}
