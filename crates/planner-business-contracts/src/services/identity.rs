//! `IIdentityService`: contract of the identity business unit (layered-architecture.md#business-units).
//!
//! functional-spec/users-and-identity.md: profiles, OIDC login,
//! first administrator, deactivation, photos; the administrator user list, `UserCard` and
//! `ProfileView` (business-outputs.md, Administration; Users and profiles).

use crate::caller::Caller;
use crate::dto::{
    AdminUserView, LoginCallbackInput, LoginRedirect, LoginSession, PhotoInput, PlanningListInput,
    ProfilePatch, ProfileView, UserCard, UserListView,
};
use crate::error::BusinessError;

/// The identity unit (layered-architecture.md, Business units).
///
/// Profile edits and photo changes are WEBSITE-only (FR-IDN-007): they are refused for a token
/// `Caller` (FR-AUTH-024; layered-architecture.md, Presentation layer).
pub trait IIdentityService: Send + Sync {
    /// Starts a WEBSITE login: `state`, `nonce` and PKCE verifier, the pre-login cookie content
    /// and the authorization URL (FR-IDN-001, FR-IDN-024; security.md SE1, OIDC login,
    /// step 2). `return_to` is the raw `return` parameter: kept in the pre-login cookie when it
    /// is a relative reference starting with `/oauth/authorize?` of at most 2,048 characters,
    /// ignored otherwise (FR-AUTH-031; no open redirect). No caller: the request has no
    /// session. `GET /auth/login`.
    fn login_start(
        &self,
        return_to: Option<&str>,
    ) -> impl Future<Output = Result<LoginRedirect, BusinessError>> + Send;

    /// Completes a WEBSITE login: checks the pre-login cookie and `state`, exchanges the code,
    /// validates the ID Token, refuses a deactivated user, creates the profile on first login,
    /// applies the first-administrator rule and creates a session (FR-IDN-003, FR-IDN-004,
    /// FR-IDN-014, FR-IDN-017, FR-IDN-023, FR-IDN-025, FR-ACC-012, FR-ACC-017; security.md,
    /// OIDC login, steps 3–6; First administrator). No caller. `GET /auth/callback`.
    fn login_callback(
        &self,
        input: &LoginCallbackInput,
    ) -> impl Future<Output = Result<LoginSession, BusinessError>> + Send;

    /// A user's id, name to display and whether they have a photo; any session or any valid
    /// token (FR-IDN-021, FR-IDN-030, FR-IDN-031, FR-AUTH-027). `GET /users/{id}`.
    fn user_card(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<UserCard, BusinessError>> + Send;

    /// A user's photo, WebP bytes; any session or any valid token (FR-IDN-006, FR-AUTH-027;
    /// architecture.md, User photo storage). A user who exists but has no photo, or whose
    /// photo file is absent, is refused with `IDN_NO_PHOTO` (FR-IDN-032), distinct from the
    /// `NOT_FOUND` of a user who does not exist. `GET /users/{id}/photo`.
    fn user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<Vec<u8>, BusinessError>> + Send;

    /// The caller's own profile; session only (FR-IDN-006, FR-IDN-007). `GET /profile`,
    /// `GET /profile/edit`.
    fn own_profile(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Edits the caller's own profile, without propagation to the Identity Provider; session
    /// only (FR-IDN-007, FR-IDN-008, FR-IDN-022). `PATCH /profile`.
    fn update_own_profile(
        &self,
        caller: &Caller,
        patch: &ProfilePatch,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Replaces the caller's own photo; session only (FR-IDN-006, FR-IDN-007; architecture.md,
    /// User photo storage). `PUT /profile/photo`.
    fn set_own_photo(
        &self,
        caller: &Caller,
        input: &PhotoInput,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Removes the caller's own photo; session only (FR-IDN-006, FR-IDN-007).
    /// `DELETE /profile/photo`.
    fn remove_own_photo(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// The users with their administrator and deactivation state, by name to display, under the
    /// filter `state` and `search` of `input`; administrator session only (FR-ACC-007, FR-ACC-013,
    /// FR-IDN-010, FR-IDN-015, FR-IDN-035, BR-IDN-002). `GET /admin/users`.
    fn list_users(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<UserListView, BusinessError>> + Send;

    /// Another user's profile; administrator session only (FR-IDN-007).
    /// `GET /admin/users/{id}`, `GET /admin/users/{id}/edit`.
    fn user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Edits another user's profile; administrator session only (FR-IDN-007, FR-IDN-008,
    /// FR-IDN-022). `PATCH /admin/users/{id}`.
    fn update_user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
        patch: &ProfilePatch,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Replaces another user's photo; administrator session only (FR-IDN-006, FR-IDN-007).
    /// `PUT /admin/users/{id}/photo`.
    fn set_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
        input: &PhotoInput,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Removes another user's photo; administrator session only (FR-IDN-006, FR-IDN-007).
    /// `DELETE /admin/users/{id}/photo`.
    fn remove_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send;

    /// Deactivates a user: revokes their tokens, removes their roles and sessions;
    /// administrator session only (FR-IDN-010, FR-IDN-012, FR-IDN-014, FR-IDN-018…020,
    /// FR-IDN-028, FR-AUD-014). `POST /admin/users/{id}/deactivate`.
    fn deactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send;

    /// Reactivates a deactivated user, without restoring roles or tokens; administrator
    /// session only (FR-IDN-015, FR-IDN-016, FR-IDN-029). `POST /admin/users/{id}/reactivate`.
    fn reactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send;
}
