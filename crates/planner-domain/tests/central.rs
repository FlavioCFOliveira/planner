//! Unit tests of the central-database entities: `User`, `Project`, `ProjectRole`, `Token`,
//! `Session` and `AuditEntry` (testing.md T1; domain-model.md Entities — central database).

use planner_domain::entities::{
    AuditChange, AuditEntry, AuditValue, AuthCode, EntityError, IDP_PROFILE_MAX_CHARS,
    NewAuditEntry, NewAuthCode, NewProject, NewProjectRole, NewRefreshCredential, NewToken,
    NewUser, Project, ProjectRole, RefreshCredential, Session, Token, User,
};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, ProjectState, Role, TokenKind,
};
use planner_domain::ids::{
    AuditEntryId, ProjectId, ProjectRoleId, RefreshCredentialId, TokenId, UserId,
};
use planner_domain::time::{UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{
    CliDeviceId, CredentialHash, DeviceId, Email, IdpSubject, Name64, Name200, PhotoKey,
    PkceChallenge, ProjectName, RedirectTarget, SessionIdHash,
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

fn hash(n: u8) -> CredentialHash {
    CredentialHash::new([n; 32])
}

#[test]
fn fr_auth_002_fr_auth_026_login_token_lifetimes() {
    let issued = at(2026, Month::November, 30, 10, 0, 0);
    let token = NewToken::login(user_id(4), device(), hash(1), issued).unwrap();
    assert_eq!(token.kind(), TokenKind::Login);
    assert_eq!((token.issueddt(), token.refresheddt()), (issued, issued));
    assert_eq!(
        token.access_expiresdt(),
        at(2026, Month::November, 30, 18, 0, 0)
    );
    assert_eq!(token.expiresdt(), at(2026, Month::December, 30, 10, 0, 0));
    assert_eq!(
        (token.user(), token.access_hash(), token.deviceid()),
        (user_id(4), &hash(1), &device())
    );
    assert!(!token.revoked());
}

#[test]
fn fr_auth_059_setup_token_lifetime_is_365_days() {
    let issued = at(2028, Month::January, 1, 0, 0, 0);
    let token = NewToken::setup(user_id(4), device(), hash(1), issued).unwrap();
    assert_eq!(token.kind(), TokenKind::SetupToken);
    assert_eq!(token.expiresdt(), at(2028, Month::December, 31, 0, 0, 0));
    assert_eq!(token.access_expiresdt(), token.expiresdt());
    assert_eq!(token.refresheddt(), issued);
}

#[test]
fn creation_refuses_an_expiry_past_the_largest_date_time() {
    let last_day =
        UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(Date::MAX, Time::MIDNIGHT)).unwrap();
    for err in [
        NewToken::login(user_id(4), device(), hash(1), last_day).unwrap_err(),
        NewToken::setup(user_id(4), device(), hash(1), last_day).unwrap_err(),
    ] {
        assert_eq!(err, EntityError::TokenExpiryOutOfRange);
        assert_eq!(err.requirement(), None);
    }
}

fn token(kind: TokenKind, revoked: bool) -> Token {
    Token::restore(
        TokenId::new(8).unwrap(),
        user_id(4),
        kind,
        device(),
        hash(2),
        at(2026, Month::November, 30, 20, 0, 0),
        noon(),
        noon(),
        at(2026, Month::December, 30, 12, 0, 0),
        revoked,
    )
}

#[test]
fn la8_token_restore_keeps_every_field() {
    let t = token(TokenKind::Login, false);
    assert_eq!(t.id, TokenId::new(8).unwrap());
    assert_eq!(
        (t.user(), t.kind(), t.access_hash(), t.deviceid()),
        (user_id(4), TokenKind::Login, &hash(2), &device())
    );
    assert_eq!(
        (t.issueddt(), t.refresheddt(), t.expiresdt()),
        (noon(), noon(), at(2026, Month::December, 30, 12, 0, 0))
    );
    assert_eq!(
        t.access_expiresdt(),
        at(2026, Month::November, 30, 20, 0, 0)
    );
    assert!(!t.revoked());
    assert_eq!(t.last_use(), Some(noon()));
    assert_eq!(token(TokenKind::SetupToken, false).last_use(), None);
}

#[test]
fn fr_auth_041_active_until_expiry_unless_revoked() {
    let t = token(TokenKind::Login, false);
    assert!(t.is_active(at(2026, Month::December, 30, 11, 59, 59)));
    assert!(!t.is_active(at(2026, Month::December, 30, 12, 0, 0)));
    assert!(!token(TokenKind::Login, true).is_active(noon()));
}

#[test]
fn fr_auth_039_fr_auth_049_refresh_moves_every_lifetime() {
    let mut t = token(TokenKind::Login, false);
    let later = at(2026, Month::December, 29, 9, 15, 0);
    t.refresh(hash(3), later).unwrap();
    assert_eq!(t.access_hash(), &hash(3));
    assert_eq!(t.refresheddt(), later);
    assert_eq!(
        t.access_expiresdt(),
        at(2026, Month::December, 29, 17, 15, 0)
    );
    assert_eq!(t.expiresdt(), at(2027, Month::January, 28, 9, 15, 0));
    assert_eq!(t.issueddt(), noon());
}

#[test]
fn fr_auth_026_fr_auth_040_fr_auth_059_refresh_refusals() {
    let expiry = at(2026, Month::December, 30, 12, 0, 0);
    let cases = [
        (
            token(TokenKind::SetupToken, false),
            noon(),
            EntityError::TokenNotRefreshable,
        ),
        (
            token(TokenKind::Login, true),
            noon(),
            EntityError::TokenRefreshRevoked,
        ),
        (
            token(TokenKind::Login, false),
            expiry,
            EntityError::TokenRefreshExpired,
        ),
    ];
    for (mut t, when, expected) in cases {
        let before = t.clone();
        assert_eq!(t.refresh(hash(3), when).unwrap_err(), expected);
        assert_eq!(t, before, "a refused refresh changes nothing");
    }
}

#[test]
fn fr_auth_043_revoke_marks_the_token_revoked() {
    let mut t = token(TokenKind::Login, false);
    t.revoke().unwrap();
    assert!(t.revoked());
    assert_eq!(t, token(TokenKind::Login, true));
}

#[test]
fn fr_auth_028_revoking_a_revoked_token_is_refused() {
    let mut t = token(TokenKind::Login, true);
    let err = t.revoke().unwrap_err();
    assert_eq!(err, EntityError::TokenAlreadyRevoked);
    assert_eq!(err.requirement(), Some("FR-AUTH-028"));
    assert_eq!(t, token(TokenKind::Login, true));
}

#[test]
fn fr_auth_039_refresh_credential_is_replaced_once() {
    let token_id = TokenId::new(8).unwrap();
    let new = NewRefreshCredential::new(token_id, hash(5), noon());
    assert_eq!(
        (new.token(), new.secret_hash(), new.issueddt()),
        (token_id, &hash(5), noon())
    );
    assert!(!new.replaced());
    let mut credential = RefreshCredential::restore(
        RefreshCredentialId::new(70_000),
        token_id,
        hash(5),
        noon(),
        false,
    );
    credential.replace().unwrap();
    assert!(credential.replaced());
    assert_eq!(
        credential.replace().unwrap_err(),
        EntityError::RefreshCredentialReplaced
    );
}

fn challenge() -> PkceChallenge {
    PkceChallenge::new("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").unwrap()
}

#[test]
fn fr_auth_052_login_code_lives_10_minutes_and_is_redeemed_once() {
    let shown = at(2026, Month::December, 4, 10, 0, 0);
    let new = NewAuthCode::new(
        hash(9),
        user_id(4),
        TokenKind::Login,
        device(),
        challenge(),
        RedirectTarget::PastedCode,
        shown,
    )
    .unwrap();
    assert_eq!(new.expiresdt(), at(2026, Month::December, 4, 10, 10, 0));
    let code = |used: bool, token: Option<TokenId>| {
        AuthCode::restore(
            hash(9),
            user_id(4),
            TokenKind::Login,
            device(),
            challenge(),
            RedirectTarget::from_port(Some(53_682)).unwrap(),
            shown,
            new.expiresdt(),
            used,
            token,
        )
    };
    let mut fresh = code(false, None);
    fresh
        .redeem(at(2026, Month::December, 4, 10, 9, 59))
        .unwrap();
    assert!(fresh.used());
    let token_id = TokenId::new(3).unwrap();
    fresh.record_token(token_id).unwrap();
    assert_eq!(fresh.token(), Some(token_id));
    assert_eq!(
        fresh.record_token(token_id).unwrap_err(),
        EntityError::AuthCodeTokenNotRecordable
    );
    assert_eq!(
        code(false, None).record_token(token_id).unwrap_err(),
        EntityError::AuthCodeTokenNotRecordable
    );
    assert_eq!(
        code(false, None)
            .redeem(at(2026, Month::December, 4, 10, 10, 0))
            .unwrap_err(),
        EntityError::AuthCodeExpired
    );
    assert_eq!(
        code(true, Some(token_id)).redeem(shown).unwrap_err(),
        EntityError::AuthCodeUsed
    );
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

fn noon_ms() -> UtcDateTimeMs {
    UtcDateTimeMs::from_millis(noon().get()).unwrap()
}

fn title_change() -> Vec<AuditChange> {
    vec![AuditChange::values(
        "title",
        AuditValue::Text("Old".to_owned()),
        AuditValue::Text("New".to_owned()),
    )]
}

#[test]
fn fr_aud_002_fr_aud_005_new_project_audit_entry_keeps_its_fields() {
    let entry = NewAuditEntry::new(
        noon_ms(),
        user_id(1),
        DeviceId::Gui,
        AuditAction::Modify,
        ProjectAuditEntity::WorkItem,
        u32::MAX,
        Some(title_change()),
    )
    .unwrap();
    assert_eq!((entry.createddt(), entry.user()), (noon_ms(), user_id(1)));
    assert_eq!(entry.deviceid(), &DeviceId::Gui);
    assert_eq!(
        (entry.action(), entry.entity(), entry.entityid()),
        (AuditAction::Modify, ProjectAuditEntity::WorkItem, u32::MAX)
    );
    assert_eq!(entry.changes(), Some(title_change().as_slice()));
}

#[test]
fn dm9_changes_must_fit_the_action() {
    let new = |action, changes| {
        NewAuditEntry::new(
            noon_ms(),
            user_id(1),
            DeviceId::Gui,
            action,
            ProjectAuditEntity::Tag,
            3,
            changes,
        )
    };
    assert!(new(AuditAction::Create, None).is_ok());
    assert!(new(AuditAction::Delete, None).is_ok());
    for (action, changes) in [
        (AuditAction::Create, Some(title_change())),
        (AuditAction::Delete, Some(title_change())),
        (AuditAction::Modify, None),
        (AuditAction::Modify, Some(Vec::new())),
    ] {
        assert_eq!(
            new(action, changes).unwrap_err(),
            EntityError::AuditChangesMismatch
        );
    }
}

#[test]
fn fr_aud_019_long_text_fields_are_name_only_in_the_field_tables() {
    use planner_domain::entities::{AuditEntity, AuditFieldKind};
    let name_only = |fields: &[planner_domain::entities::AuditField]| {
        fields
            .iter()
            .filter(|f| f.kind == AuditFieldKind::NameOnly)
            .map(|f| f.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        name_only(ProjectAuditEntity::WorkItem.audit_fields()),
        ["desc"]
    );
    assert_eq!(
        name_only(ProjectAuditEntity::Comment.audit_fields()),
        ["text"]
    );
    assert_eq!(name_only(ProjectAuditEntity::Tag.audit_fields()), ["desc"]);
    assert_eq!(
        name_only(ProjectAuditEntity::Sprint.audit_fields()),
        ["goal"]
    );
    assert_eq!(
        name_only(ProjectAuditEntity::Release.audit_fields()),
        ["desc"]
    );
    assert_eq!(
        name_only(ProjectAuditEntity::Project.audit_fields()),
        ["desc"]
    );
    assert_eq!(
        name_only(PlatformAuditEntity::User.audit_fields()),
        ["photo"]
    );
    assert_eq!(
        ProjectAuditEntity::Board
            .audit_field("card_order")
            .map(|f| f.kind),
        Some(AuditFieldKind::CardOrder)
    );
}

#[test]
fn fr_aud_007_platform_audit_entry_restore_keeps_its_fields() {
    let device = DeviceId::Device(device());
    let entry = AuditEntry::restore(
        AuditEntryId::new(5),
        noon_ms(),
        user_id(2),
        device.clone(),
        AuditAction::Delete,
        PlatformAuditEntity::Token,
        8,
        None,
    );
    assert_eq!(entry.id, AuditEntryId::new(5));
    assert_eq!(
        (entry.createddt(), entry.user(), entry.deviceid()),
        (noon_ms(), user_id(2), &device)
    );
    assert_eq!(
        (entry.action(), entry.entity(), entry.entityid()),
        (AuditAction::Delete, PlatformAuditEntity::Token, 8)
    );
    assert_eq!(entry.changes(), None);
}

/// FR-AUTH-002, FR-AUTH-026, FR-AUTH-041, FR-AUTH-052: expired from the moment that `now` reaches
/// the expiry, for an access credential, a token and a login code.
#[test]
fn everything_expires_at_the_moment_of_its_expiry() {
    let t = token(TokenKind::Login, false);
    let second = |at: UtcDateTime| {
        UtcDateTime::from_whole_seconds(at.get() - time::Duration::seconds(1)).unwrap()
    };
    assert!(!t.is_access_expired(second(t.access_expiresdt())));
    assert!(t.is_access_expired(t.access_expiresdt()));
    assert!(!t.is_expired(t.access_expiresdt()));
    assert!(!t.is_expired(second(t.expiresdt())) && t.is_active(second(t.expiresdt())));
    assert!(t.is_expired(t.expiresdt()) && !t.is_active(t.expiresdt()));
    assert!(!token(TokenKind::Login, true).is_active(second(t.expiresdt())));

    let shown = at(2026, Month::December, 4, 10, 0, 0);
    let expiry = at(2026, Month::December, 4, 10, 10, 0);
    let code = AuthCode::restore(
        hash(9),
        user_id(4),
        TokenKind::Login,
        device(),
        challenge(),
        RedirectTarget::PastedCode,
        shown,
        expiry,
        false,
        None,
    );
    assert!(!code.is_expired(second(expiry)) && code.is_expired(expiry));
}
