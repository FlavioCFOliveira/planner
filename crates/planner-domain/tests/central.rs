//! Unit tests of the central-database entities: `User`, `Project`, `ProjectRole`, `Token`,
//! `Session` and `AuditEntry` (testing.md T1; domain-model.md Entities — central database).

use planner_domain::entities::{
    AuditEntry, EntityError, IDP_PROFILE_MAX_CHARS, NewAuditEntry, NewProject, NewProjectRole,
    NewToken, NewUser, Project, ProjectRole, Session, Token, TokenGrant, User,
};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, ProjectState, Role, TokenLevel,
};
use planner_domain::ids::{AuditEntryId, ProjectId, ProjectRoleId, TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    CliDeviceId, DeviceId, Email, ExpiryDays, IdpSubject, Name64, Name200, PhotoKey, ProjectName,
    SessionIdHash, TokenSecretHash,
};
use time::{Date, Month, PrimitiveDateTime, Time};

fn user_id(n: u32) -> UserId {
    UserId::new(n).unwrap()
}

fn at(year: i32, month: Month, day: u8, hour: u8, minute: u8, second: u8) -> UtcDateTime {
    let date = Date::from_calendar_date(year, month, day).unwrap();
    let time = Time::from_hms(hour, minute, second).unwrap();
    UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date, time)).unwrap()
}

fn noon() -> UtcDateTime {
    at(2026, Month::November, 30, 12, 0, 0)
}

fn rep(c: char, count: usize) -> String {
    std::iter::repeat_n(c, count).collect()
}

// ------------------------------------------------------------------------------------------
// User
// ------------------------------------------------------------------------------------------

#[test]
fn fr_idn_004_fr_idn_017_new_user_profile_at_first_login() {
    let new = NewUser::from_idp(
        IdpSubject::new("sub-1").unwrap(),
        Some("Ana"),
        Some("ana@x.pt"),
        false,
    );
    assert_eq!(new.idp().as_str(), "sub-1");
    assert_eq!((new.name(), new.email()), (Some("Ana"), Some("ana@x.pt")));
    assert_eq!((new.displayname(), new.photo()), (None, None));
    assert!(!new.is_admin());
    assert!(!new.is_deactivated());
    assert!(NewUser::from_idp(IdpSubject::new("sub-2").unwrap(), None, None, true).is_admin());
}

#[test]
fn fr_idn_023_idp_values_are_truncated_to_64_code_points() {
    assert_eq!(IDP_PROFILE_MAX_CHARS, 64);
    let idp = || IdpSubject::new("s").unwrap();
    for c in ['a', 'é', '😀'] {
        let at_limit = NewUser::from_idp(idp(), Some(&rep(c, 64)), Some(&rep(c, 64)), false);
        assert_eq!(at_limit.name(), Some(rep(c, 64).as_str()));
        let over = NewUser::from_idp(idp(), Some(&rep(c, 65)), Some(&rep(c, 300)), false);
        assert_eq!(over.name(), Some(rep(c, 64).as_str()), "{c}");
        assert_eq!(over.email(), Some(rep(c, 64).as_str()), "{c}");
    }
}

#[test]
fn fr_idn_023_idp_values_are_not_validated_and_absent_stays_absent() {
    let idp = || IdpSubject::new("s").unwrap();
    // Neither trimmed (FR-PLT-006 exempts IdP values) nor checked against FR-IDN-022.
    let raw = NewUser::from_idp(idp(), Some("  "), Some("not an e-mail"), false);
    assert_eq!(
        (raw.name(), raw.email()),
        (Some("  "), Some("not an e-mail"))
    );
    let empty = NewUser::from_idp(idp(), Some(""), Some(""), false);
    assert_eq!((empty.name(), empty.email()), (Some(""), Some("")));
    let absent = NewUser::from_idp(idp(), None, None, false);
    assert_eq!((absent.name(), absent.email()), (None, None));
}

fn user(is_admin: bool, is_deactivated: bool) -> User {
    User::restore(
        user_id(5),
        IdpSubject::new("sub-5").unwrap(),
        Some("IdP name".to_owned()),
        None,
        Some(Name200::new("Display").unwrap()),
        Some(PhotoKey::new([7; 16])),
        is_admin,
        is_deactivated,
    )
}

#[test]
fn la8_user_restore_keeps_every_field() {
    let u = user(true, false);
    assert_eq!(u.id, user_id(5));
    assert_eq!(u.idp().as_str(), "sub-5");
    assert_eq!((u.name(), u.email()), (Some("IdP name"), None));
    assert_eq!(u.displayname.as_ref().map(Name200::as_str), Some("Display"));
    assert_eq!(u.photo, Some(PhotoKey::new([7; 16])));
    assert!(u.is_admin() && !u.is_deactivated());
}

#[test]
fn fr_idn_007_fr_idn_008_fr_idn_022_planner_edits_of_name_and_email() {
    let mut u = user(false, false);
    u.set_name(Some(Name64::new(" New name ").unwrap()));
    u.set_email(Some(Email::new("new@example.com").unwrap()));
    assert_eq!(
        (u.name(), u.email()),
        (Some("New name"), Some("new@example.com"))
    );
    u.set_name(None);
    u.set_email(None);
    assert_eq!((u.name(), u.email()), (None, None));
}

#[test]
fn fr_acc_013_set_admin_grants_and_removes() {
    let mut u = user(false, false);
    u.set_admin(true);
    assert!(u.is_admin());
    u.set_admin(false);
    assert!(!u.is_admin());
}

#[test]
fn fr_idn_010_fr_idn_019_deactivate_keeps_administrator_status() {
    for is_admin in [false, true] {
        let mut u = user(is_admin, false);
        u.deactivate().unwrap();
        assert!(u.is_deactivated());
        assert_eq!(u.is_admin(), is_admin);
    }
}

#[test]
fn fr_idn_028_deactivating_a_deactivated_user_is_refused() {
    let mut u = user(false, true);
    let err = u.deactivate().unwrap_err();
    assert_eq!(err, EntityError::UserAlreadyDeactivated);
    assert_eq!(err.requirement(), Some("FR-IDN-028"));
    assert_eq!(u, user(false, true));
}

#[test]
fn fr_idn_015_fr_idn_029_reactivate_only_a_deactivated_user() {
    let mut u = user(true, true);
    u.reactivate().unwrap();
    assert!(!u.is_deactivated());
    assert!(u.is_admin());
    let err = u.reactivate().unwrap_err();
    assert_eq!(err, EntityError::UserNotDeactivated);
    assert_eq!(err.requirement(), Some("FR-IDN-029"));
    assert_eq!(u, user(true, false));
}

// ------------------------------------------------------------------------------------------
// Project, ProjectRole
// ------------------------------------------------------------------------------------------

fn project(state: ProjectState) -> Project {
    Project::restore(ProjectId::new(3), ProjectName::new("alpha").unwrap(), state)
}

#[test]
fn fr_prj_005_new_project_is_provisioning() {
    let new = NewProject::new(ProjectName::new("alpha").unwrap());
    assert_eq!(new.name().as_str(), "alpha");
    assert_eq!(new.state(), ProjectState::Provisioning);
}

#[test]
fn dm2_project_activate_only_from_provisioning() {
    let mut p = project(ProjectState::Provisioning);
    p.activate().unwrap();
    assert_eq!(p.state(), ProjectState::Active);
    for from in [ProjectState::Active, ProjectState::Deleting] {
        let mut p = project(from);
        let err = p.activate().unwrap_err();
        assert_eq!(
            err,
            EntityError::ProjectInvalidTransition {
                from,
                to: ProjectState::Active
            }
        );
        assert_eq!(err.requirement(), Some("DM2"));
        assert_eq!(p, project(from));
    }
}

#[test]
fn fr_prj_009_project_start_deletion_only_from_active() {
    let mut p = project(ProjectState::Active);
    p.start_deletion().unwrap();
    assert_eq!(p.state(), ProjectState::Deleting);
    for from in [ProjectState::Provisioning, ProjectState::Deleting] {
        let mut p = project(from);
        let err = p.start_deletion().unwrap_err();
        assert_eq!(
            err,
            EntityError::ProjectInvalidTransition {
                from,
                to: ProjectState::Deleting
            }
        );
        assert_eq!(err.requirement(), Some("FR-PRJ-009"));
        assert_eq!(p, project(from));
    }
}

#[test]
fn fr_prj_007_project_name_survives_the_lifecycle() {
    let mut p = project(ProjectState::Provisioning);
    p.activate().unwrap();
    p.start_deletion().unwrap();
    assert_eq!((p.id, p.name().as_str()), (ProjectId::new(3), "alpha"));
}

#[test]
fn fr_acc_002_project_role_keeps_project_and_user_and_changes_role() {
    let new = NewProjectRole::new(ProjectId::new(1), user_id(2), Role::Owner);
    assert_eq!(
        (new.project(), new.user(), new.role()),
        (ProjectId::new(1), user_id(2), Role::Owner)
    );
    let mut role = ProjectRole::restore(
        ProjectRoleId::new(9).unwrap(),
        ProjectId::new(1),
        user_id(2),
        Role::Viewer,
    );
    role.role = Role::Member;
    assert_eq!(role.id, ProjectRoleId::new(9).unwrap());
    assert_eq!(
        (role.project(), role.user(), role.role),
        (ProjectId::new(1), user_id(2), Role::Member)
    );
}

// ------------------------------------------------------------------------------------------
// Token
// ------------------------------------------------------------------------------------------

fn device() -> CliDeviceId {
    CliDeviceId::new("AbCdEfGhIjKlMnOpQrStUv01").unwrap()
}

fn grant(project: u16, level: TokenLevel) -> TokenGrant {
    TokenGrant {
        project: ProjectId::new(project),
        level,
    }
}

fn issue(
    issueddt: UtcDateTime,
    days: u16,
    grants: Vec<TokenGrant>,
) -> Result<NewToken, EntityError> {
    NewToken::issue(
        user_id(4),
        TokenSecretHash::new([1; 32]),
        device(),
        issueddt,
        ExpiryDays::new(days).unwrap(),
        grants,
    )
}

#[test]
fn fr_auth_002_fr_auth_003_issue_sets_expiresdt_to_issueddt_plus_days() {
    let issued = at(2026, Month::November, 30, 13, 14, 15);
    for (days, expires) in [
        (1, at(2026, Month::December, 1, 13, 14, 15)),
        (30, at(2026, Month::December, 30, 13, 14, 15)),
        (365, at(2027, Month::November, 30, 13, 14, 15)),
    ] {
        let token = issue(issued, days, vec![grant(1, TokenLevel::Read)]).unwrap();
        assert_eq!(token.issueddt(), issued);
        assert_eq!(token.expiresdt(), expires, "{days} days");
        assert!(token.expiresdt() > token.issueddt());
    }
}

#[test]
fn fr_auth_002_expiry_crosses_year_end_and_leap_day() {
    let token = issue(
        at(2026, Month::December, 31, 23, 59, 59),
        1,
        vec![grant(1, TokenLevel::Read)],
    )
    .unwrap();
    assert_eq!(token.expiresdt(), at(2027, Month::January, 1, 23, 59, 59));
    let leap = issue(
        at(2028, Month::February, 28, 0, 0, 0),
        1,
        vec![grant(1, TokenLevel::Read)],
    )
    .unwrap();
    assert_eq!(leap.expiresdt(), at(2028, Month::February, 29, 0, 0, 0));
    let year = issue(
        at(2028, Month::January, 1, 0, 0, 0),
        365,
        vec![grant(1, TokenLevel::Read)],
    )
    .unwrap();
    assert_eq!(year.expiresdt(), at(2028, Month::December, 31, 0, 0, 0));
}

#[test]
fn fr_auth_001_fr_auth_023_new_token_keeps_user_hash_device_and_is_not_revoked() {
    let token = issue(noon(), 30, vec![grant(1, TokenLevel::Read)]).unwrap();
    assert_eq!(token.user(), user_id(4));
    assert_eq!(token.secret_hash(), &TokenSecretHash::new([1; 32]));
    assert_eq!(token.deviceid(), &device());
    assert!(!token.revoked());
}

#[test]
fn fr_auth_006_fr_auth_007_grants_become_token_grant_rows_in_order() {
    let token = issue(
        noon(),
        30,
        vec![grant(2, TokenLevel::ReadWrite), grant(1, TokenLevel::Read)],
    )
    .unwrap();
    let id = TokenId::new(11).unwrap();
    let rows: Vec<_> = token
        .grants(id)
        .iter()
        .map(|g| (g.token(), g.project(), g.level()))
        .collect();
    assert_eq!(
        rows,
        [
            (id, ProjectId::new(2), TokenLevel::ReadWrite),
            (id, ProjectId::new(1), TokenLevel::Read)
        ]
    );
}

#[test]
fn dm6_issue_refuses_a_token_without_grants() {
    let err = issue(noon(), 30, vec![]).unwrap_err();
    assert_eq!(err, EntityError::TokenWithoutGrant);
    assert_eq!(err.requirement(), Some("DM6"));
}

#[test]
fn fr_auth_006_issue_refuses_two_grants_for_one_project() {
    for grants in [
        vec![grant(1, TokenLevel::Read), grant(1, TokenLevel::Read)],
        vec![
            grant(1, TokenLevel::Read),
            grant(2, TokenLevel::Read),
            grant(1, TokenLevel::ReadWrite),
        ],
    ] {
        let err = issue(noon(), 30, grants).unwrap_err();
        assert_eq!(err, EntityError::TokenDuplicateGrant(ProjectId::new(1)));
        assert_eq!(err.requirement(), Some("FR-AUTH-006"));
    }
}

#[test]
fn issue_refuses_an_expiry_past_the_largest_date_time() {
    let last_day =
        UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(Date::MAX, Time::MIDNIGHT)).unwrap();
    let err = issue(last_day, 1, vec![grant(1, TokenLevel::Read)]).unwrap_err();
    assert_eq!(err, EntityError::TokenExpiryOutOfRange);
    assert_eq!(err.requirement(), None);
}

fn token(revoked: bool) -> Token {
    Token::restore(
        TokenId::new(8).unwrap(),
        user_id(4),
        TokenSecretHash::new([2; 32]),
        device(),
        noon(),
        at(2026, Month::December, 30, 12, 0, 0),
        revoked,
        vec![grant(1, TokenLevel::ReadWrite)],
    )
}

#[test]
fn la8_fr_auth_026_token_restore_keeps_every_field() {
    let t = token(false);
    assert_eq!(t.id, TokenId::new(8).unwrap());
    assert_eq!(
        (t.user(), t.secret_hash(), t.deviceid()),
        (user_id(4), &TokenSecretHash::new([2; 32]), &device())
    );
    assert_eq!(
        (t.issueddt(), t.expiresdt()),
        (noon(), at(2026, Month::December, 30, 12, 0, 0))
    );
    assert!(!t.revoked());
    assert_eq!(t.grants(), [grant(1, TokenLevel::ReadWrite)]);
}

#[test]
fn fr_auth_004_revoke_marks_the_token_revoked() {
    let mut t = token(false);
    t.revoke().unwrap();
    assert!(t.revoked());
    assert_eq!(t, token(true));
}

#[test]
fn fr_auth_028_revoking_a_revoked_token_is_refused() {
    let mut t = token(true);
    let err = t.revoke().unwrap_err();
    assert_eq!(err, EntityError::TokenAlreadyRevoked);
    assert_eq!(err.requirement(), Some("FR-AUTH-028"));
    assert_eq!(t, token(true));
}

// ------------------------------------------------------------------------------------------
// Session (SE2)
// ------------------------------------------------------------------------------------------

fn session() -> Session {
    Session::new(SessionIdHash::new([3; 32]), user_id(6), [4; 32], noon())
}

#[test]
fn se2_new_session_sets_createddt_and_lastseendt_to_login() {
    let s = session();
    assert_eq!(s.id_hash(), &SessionIdHash::new([3; 32]));
    assert_eq!((s.user(), s.csrf_token()), (user_id(6), &[4; 32]));
    assert_eq!((s.createddt(), s.lastseendt()), (noon(), noon()));
}

#[test]
fn se2_touch_moves_lastseendt_forward_or_keeps_it() {
    let mut s = session();
    s.touch(noon()).unwrap();
    assert_eq!(s.lastseendt(), noon());
    let later = at(2026, Month::November, 30, 12, 0, 1);
    s.touch(later).unwrap();
    assert_eq!((s.createddt(), s.lastseendt()), (noon(), later));
}

#[test]
fn se2_touch_before_creation_is_refused() {
    let mut s = session();
    let err = s
        .touch(at(2026, Month::November, 30, 11, 59, 59))
        .unwrap_err();
    assert_eq!(err, EntityError::SessionTouchBeforeCreation);
    assert_eq!(err.requirement(), Some("SE2"));
    assert_eq!(s, session());
}

#[test]
fn la8_session_restore_keeps_every_field() {
    let later = at(2026, Month::November, 30, 13, 0, 0);
    let s = Session::restore(
        SessionIdHash::new([3; 32]),
        user_id(6),
        [4; 32],
        noon(),
        later,
    );
    assert_eq!((s.createddt(), s.lastseendt()), (noon(), later));
}

// ------------------------------------------------------------------------------------------
// AuditEntry (FR-AUD-002, FR-AUD-005, FR-AUD-006, FR-AUD-007)
// ------------------------------------------------------------------------------------------

#[test]
fn fr_aud_002_fr_aud_005_new_project_audit_entry_keeps_its_fields() {
    let entry = NewAuditEntry::new(
        noon(),
        user_id(1),
        DeviceId::Gui,
        AuditAction::Modify,
        ProjectAuditEntity::WorkItem,
        u32::MAX,
    );
    assert_eq!((entry.createddt(), entry.user()), (noon(), user_id(1)));
    assert_eq!(entry.deviceid(), &DeviceId::Gui);
    assert_eq!(
        (entry.action(), entry.entity(), entry.entityid()),
        (AuditAction::Modify, ProjectAuditEntity::WorkItem, u32::MAX)
    );
}

#[test]
fn fr_aud_007_platform_audit_entry_restore_keeps_its_fields() {
    let device = DeviceId::Device(device());
    let entry = AuditEntry::restore(
        AuditEntryId::new(5),
        noon(),
        user_id(2),
        device.clone(),
        AuditAction::Delete,
        PlatformAuditEntity::Token,
        8,
    );
    assert_eq!(entry.id, AuditEntryId::new(5));
    assert_eq!(
        (entry.createddt(), entry.user(), entry.deviceid()),
        (noon(), user_id(2), &device)
    );
    assert_eq!(
        (entry.action(), entry.entity(), entry.entityid()),
        (AuditAction::Delete, PlatformAuditEntity::Token, 8)
    );
}
