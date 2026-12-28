//! WEBSITE pages of users, the own profile, the photo and CLI tokens (FR-IDN-006…008,
//! FR-IDN-021, FR-IDN-022, FR-IDN-030, FR-AUTH-004, FR-AUTH-005, FR-AUTH-028, FR-AUTH-044,
//! FR-AUTH-045; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/users/{id}` | GET | fragment: `UserCard` |
//! | `/users/{id}/photo` | GET | `image/webp`, or 404 without a photo |
//! | `/profile` | GET, PATCH (`name`, `email`, `displayname`) | page: own `ProfileView` / fragment |
//! | `/profile/edit` | GET | fragment: profile form |
//! | `/profile/photo` | PUT (`multipart/form-data`, field `photo`; body limit 2,162,688 bytes, P5), DELETE | fragment: photo |
//! | `/tokens` | GET | page: the active tokens (paged); no issue form (FR-AUTH-045) |
//! | `/tokens/{id}/revoke` | POST | fragment: token row |
//!
//! A user without a photo
//! gets a bare 404: the service reports no error, and the presentation layer may not raise the
//! business code `NOT_FOUND` (LA13).

use axum::Router;
use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use planner_business_contracts::dto::ProfilePatch;
use planner_business_contracts::error::Code;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;

use super::extract::{
    Fields, PhotoWrite, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write,
};
use super::render::{CONTENT_SECURITY_POLICY, fragment, page};
use crate::http::p5_body_limit::PHOTO_BODY_LIMIT;
use crate::templates::identity::{
    PhotoFragment, ProfileForm, ProfileFragment, ProfilePage, ProfilePath, UserCardFragment,
};
use crate::templates::tokens::{TokenRow, TokensPage};

/// The media type of a stored photo (architecture.md, User photo storage).
const IMAGE_WEBP: &str = "image/webp";

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/users/{id}", get(user_card::<S>))
        .route("/users/{id}/photo", get(user_photo::<S>))
        .route("/profile", get(profile::<S>).patch(update_profile::<S>))
        .route("/profile/edit", get(edit_profile::<S>))
        .route(
            "/profile/photo",
            axum::routing::put(set_photo::<S>)
                .delete(remove_photo::<S>)
                .layer(DefaultBodyLimit::max(PHOTO_BODY_LIMIT)),
        )
        .route("/tokens", get(tokens::<S>))
        .route("/tokens/{id}/revoke", post(revoke_token::<S>))
}

/// The profile change of a profile form: each present field is a change (empty clears it in
/// the business layer, FR-PLT-006).
///
/// # Errors
///
/// The `INVALID_REQUEST` refusal of [`Web::accept`].
pub fn profile_patch<S: IServices>(web: &Web<S>, form: &Fields) -> Result<ProfilePatch, WebError> {
    web.accept(form, &["name", "email", "displayname"], &[])?;
    Ok(ProfilePatch {
        name: form.patch_text("name"),
        email: form.patch_text("email"),
        displayname: form.patch_text("displayname"),
    })
}

/// A response with `status`, the SE7 header and no body.
fn bare(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    response
}

/// `GET /users/{id}`: the user's card.
async fn user_card<S: IServices>(web: Web<S>, WebPath(id): WebPath<u32>) -> WebResult {
    let card = web
        .run(web.services.identity().user_card(&web.caller, id))
        .await?;
    Ok(fragment(StatusCode::OK, &UserCardFragment { card: &card }))
}

/// `GET /users/{id}/photo`: the photo as `image/webp`; on `IDN_NO_PHOTO` a bare 404 with an
/// empty body, never the error page, since it is an `<img>` source (web-api.md WEBSITE
/// routes; FR-IDN-032).
async fn user_photo<S: IServices>(web: Web<S>, WebPath(id): WebPath<u32>) -> WebResult {
    match web.services.identity().user_photo(&web.caller, id).await {
        Ok(bytes) => {
            let mut response = bare(StatusCode::OK);
            *response.body_mut() = Body::from(bytes);
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(IMAGE_WEBP));
            Ok(response)
        }
        Err(error) if error.code() == Code::IdnNoPhoto => Ok(bare(StatusCode::NOT_FOUND)),
        Err(error) => Err(web.refused()(error)),
    }
}

/// `GET /profile`: the own profile page.
async fn profile<S: IServices>(mut web: Web<S>) -> WebResult {
    let profile = web
        .run(web.services.identity().own_profile(&web.caller))
        .await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ProfilePage {
            caller: &web.ctx,
            profile: &profile,
            base: ProfilePath::Own,
        },
    ))
}

/// `PATCH /profile` (`name`, `email`, `displayname`): the profile fragment.
async fn update_profile<S: IServices>(Write { web, form }: Write<S>) -> WebResult {
    let patch = profile_patch(&web, &form)?;
    let profile = web
        .run(
            web.services
                .identity()
                .update_own_profile(&web.caller, &patch),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProfileFragment {
            profile: &profile,
            base: ProfilePath::Own,
        },
    ))
}

/// `GET /profile/edit`: the profile form.
async fn edit_profile<S: IServices>(web: Web<S>) -> WebResult {
    let profile = web
        .run(web.services.identity().own_profile(&web.caller))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProfileForm {
            profile: &profile,
            base: ProfilePath::Own,
            csrf_token: web.csrf(),
        },
    ))
}

/// `PUT /profile/photo` (`photo`): the photo fragment.
async fn set_photo<S: IServices>(PhotoWrite { web, photo }: PhotoWrite<S>) -> WebResult {
    let profile = web
        .run(web.services.identity().set_own_photo(&web.caller, &photo))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &PhotoFragment {
            profile: &profile,
            base: ProfilePath::Own,
            csrf_token: web.csrf(),
        },
    ))
}

/// `DELETE /profile/photo`: the photo fragment.
async fn remove_photo<S: IServices>(Write { web, .. }: Write<S>) -> WebResult {
    let profile = web
        .run(web.services.identity().remove_own_photo(&web.caller))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &PhotoFragment {
            profile: &profile,
            base: ProfilePath::Own,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /tokens`: the caller's tokens (`page`, `order`; web-api.md List pages).
async fn tokens<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .authentication()
                .list_tokens(&web.caller, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond("/tokens", "", list.total) {
        return Ok(last);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &TokensPage {
            caller: &web.ctx,
            page: &list,
            at: request.at,
        },
    ))
}

/// `POST /tokens/{id}/revoke`: the token row, revoked (FR-AUTH-004).
async fn revoke_token<S: IServices>(
    WebPath(id): WebPath<u32>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    let token = web
        .run(web.services.authentication().revoke_token(&web.caller, id))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &TokenRow {
            token: &token,
            csrf_token: web.csrf(),
        },
    ))
}
