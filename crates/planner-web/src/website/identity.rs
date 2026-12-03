//! WEBSITE pages of users, the own profile, the photo and CLI tokens (FR-IDN-006…008,
//! FR-IDN-021, FR-IDN-022, FR-IDN-030, FR-AUTH-001…009, FR-AUTH-017, FR-AUTH-028; web-api.md
//! WEBSITE routes; security.md, CLI tokens).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/users/{id}` | GET | fragment: `UserCard` |
//! | `/users/{id}/photo` | GET | `image/webp`, or 404 without a photo |
//! | `/profile` | GET, PATCH (`name`, `email`, `displayname`) | page: own `ProfileView` / fragment |
//! | `/profile/edit` | GET | fragment: profile form |
//! | `/profile/photo` | PUT (`multipart/form-data`, field `photo`; body limit 2,162,688 bytes, P5), DELETE | fragment: photo |
//! | `/tokens` | GET, POST (`deviceid`, `expiry`, repeated `project`, `level`) | page: tokens (paged) / fragment: the secret, once |
//! | `/tokens/new` | GET | fragment: issue form |
//! | `/tokens/{id}/revoke` | POST | fragment: token row |
//!
//! The secret fragment of `POST /tokens` is the only response that sends
//! `Cache-Control: no-store` (security.md, CLI tokens, Issue response). A user without a photo
//! gets a bare 404: the service reports no error, and the presentation layer may not raise the
//! business code `NOT_FOUND` (LA13).

use axum::Router;
use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use planner_business_contracts::dto::{ProfilePatch, TokenGrantInput, TokenIssueInput};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;

use super::extract::{
    Fields, PhotoWrite, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write, paged,
};
use super::render::{CONTENT_SECURITY_POLICY, fragment, page};
use crate::http::p5_body_limit::PHOTO_BODY_LIMIT;
use crate::templates::identity::{
    PhotoFragment, ProfileForm, ProfileFragment, ProfilePage, ProfilePath, UserCardFragment,
};
use crate::templates::tokens::{TokenForm, TokenRow, TokenRows, TokenSecretFragment, TokensPage};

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
        .route("/tokens", get(tokens::<S>).post(issue_token::<S>))
        .route("/tokens/new", get(new_token::<S>))
        .route("/tokens/{id}/revoke", post(revoke_token::<S>))
}

/// The profile change of a profile form: each present field is a change (empty clears it in
/// the business layer, FR-PLT-006).
#[must_use]
pub fn profile_patch(form: &Fields) -> ProfilePatch {
    ProfilePatch {
        name: form.patch_text("name"),
        email: form.patch_text("email"),
        displayname: form.patch_text("displayname"),
    }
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

/// `GET /users/{id}/photo`: the photo as `image/webp`, or a bare 404 without one.
async fn user_photo<S: IServices>(web: Web<S>, WebPath(id): WebPath<u32>) -> WebResult {
    let photo = web
        .run(web.services.identity().user_photo(&web.caller, id))
        .await?;
    Ok(match photo {
        Some(bytes) => {
            let mut response = bare(StatusCode::OK);
            *response.body_mut() = Body::from(bytes);
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(IMAGE_WEBP));
            response
        }
        None => bare(StatusCode::NOT_FOUND),
    })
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
    let profile = web
        .run(
            web.services
                .identity()
                .update_own_profile(&web.caller, &profile_patch(&form)),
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

/// `GET /tokens`: the caller's tokens; an htmx request with `after` gets the following rows.
async fn tokens<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    let input = web.page::<u32>(&query)?;
    let list = web
        .run(
            web.services
                .authentication()
                .list_tokens(&web.caller, &input),
        )
        .await?;
    web.load_switcher().await?;
    Ok(paged(if web.htmx && input.after.is_some() {
        fragment(
            StatusCode::OK,
            &TokenRows {
                page: &list,
                csrf_token: web.csrf(),
            },
        )
    } else {
        page(
            StatusCode::OK,
            &TokensPage {
                caller: &web.ctx,
                page: &list,
            },
        )
    }))
}

/// The issue input of a token form: `deviceid`, `expiry` and the `project`, `level` pairs in
/// order (web-api.md WEBSITE routes, Request bodies). An empty `level` is passed on: the
/// business layer ignores that pair.
fn issue_input<S: IServices>(web: &Web<S>, form: &Fields) -> Result<TokenIssueInput, WebError> {
    let projects: Vec<&str> = form.all("project").collect();
    let levels: Vec<&str> = form.all("level").collect();
    if projects.len() != levels.len() {
        return Err(web.invalid("The fields `project` and `level` must come in pairs.".to_owned()));
    }
    Ok(TokenIssueInput {
        deviceid: form.text("deviceid"),
        expiry: form.text("expiry"),
        grants: projects
            .into_iter()
            .zip(levels)
            .map(|(project, level)| TokenGrantInput {
                project: project.to_owned(),
                level: level.to_owned(),
            })
            .collect(),
    })
}

/// `POST /tokens`: the one-time display of the secret, with `Cache-Control: no-store`.
async fn issue_token<S: IServices>(Write { web, form }: Write<S>) -> WebResult {
    let input = issue_input(&web, &form)?;
    let secret = web
        .run(
            web.services
                .authentication()
                .issue_token(&web.caller, &input),
        )
        .await?;
    let mut response = fragment(StatusCode::OK, &TokenSecretFragment { secret: &secret });
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// `GET /tokens/new`: the issue form from `TokenIssueChoices`.
async fn new_token<S: IServices>(web: Web<S>) -> WebResult {
    let choices = web
        .run(
            web.services
                .authentication()
                .token_issue_choices(&web.caller),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &TokenForm {
            choices: &choices,
            csrf_token: web.csrf(),
        },
    ))
}

/// `POST /tokens/{id}/revoke`: the token row.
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
