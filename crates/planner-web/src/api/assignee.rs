//! The Work Item `assignee` of the `/api/v1` requests (W20; web-api.md Work Item assignee): the
//! user `id` or `email` of the `POST` and `PATCH` bodies, and the `assignee` / `no_assignee`
//! filter of the list and board reads. An `email` is resolved by the business layer after its
//! permission check (FR-WI-032, FR-CLI-018…020), then the user id goes to the operation.

use planner_api_types::dto::MemberUser;
use planner_business_contracts::dto::{AssigneeInput, UserEmailPurpose};
use planner_business_contracts::error::{BusinessError, FieldCode, FieldError};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::registry::IServices;

use super::extract::{Api, ApiResult};

/// `VALIDATION_FAILED`, field `assignee`, `MALFORMED`, FR-CLI-018: a value empty after trimming
/// (FR-PLT-006) is neither a user id nor any user's `email`.
fn empty_assignee() -> BusinessError {
    BusinessError::validation(
        "The assignee is empty: give a user id or an e-mail address.",
        vec![FieldError::new(
            "assignee",
            FieldCode::Malformed,
            "FR-CLI-018",
        )],
    )
}

/// The user id of `user`, the `assignee` member of a Work Item body: an id as is; an `email`
/// resolved for `purpose` (W20 steps 1 to 3).
async fn user_id<S: IServices>(
    api: &Api<S>,
    project: &str,
    user: MemberUser,
    purpose: UserEmailPurpose,
) -> ApiResult<u32> {
    match user {
        MemberUser::Id(id) => Ok(id),
        MemberUser::Email(email) => {
            if email.trim().is_empty() {
                return Err(api.refused()(empty_assignee()));
            }
            api.services
                .access()
                .resolve_user_email(&api.caller, project, &email, purpose)
                .await
                .map_err(api.refused())
        }
    }
}

/// The `assignee` of a creation: absent or `null` is no assignee (FR-WI-038).
pub async fn for_create<S: IServices>(
    api: &Api<S>,
    project: &str,
    assignee: Option<MemberUser>,
) -> ApiResult<Option<u32>> {
    match assignee {
        None => Ok(None),
        Some(user) => user_id(api, project, user, UserEmailPurpose::Assignment)
            .await
            .map(Some),
    }
}

/// The `assignee` of a `PATCH`: absent is unchanged, `null` unassigns, a user assigns
/// (FR-WI-028, FR-WI-034).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub async fn for_patch<S: IServices>(
    api: &Api<S>,
    project: &str,
    assignee: Option<Option<MemberUser>>,
) -> ApiResult<Option<Option<u32>>> {
    match assignee {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(user)) => user_id(api, project, user, UserEmailPurpose::Assignment)
            .await
            .map(|id| Some(Some(id))),
    }
}

/// The assignee filter of a list or board read (FR-VIEW-034, FR-KBN-032): `assignee` of only
/// the digits `0`–`9` is a user id (beyond 32 bits: 400 `INVALID_REQUEST`), any other value an
/// `email` resolved after the read permission check; empty after trimming is `MALFORMED`;
/// `no_assignee=true` keeps the Work Items without assignee, and with `assignee` is 400
/// `INVALID_REQUEST`.
pub async fn filter<S: IServices>(
    api: &Api<S>,
    project: &str,
    assignee: Option<String>,
    no_assignee: Option<bool>,
) -> ApiResult<Option<AssigneeInput>> {
    let unassigned = no_assignee == Some(true);
    match assignee {
        Some(_) if unassigned => Err(api
            .invalid("The parameters `assignee` and `no_assignee=true` cannot be given together.")),
        None if unassigned => Ok(Some(AssigneeInput::Unassigned)),
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Err(api.refused()(empty_assignee())),
        Some(value) if value.bytes().all(|b| b.is_ascii_digit()) => value
            .parse::<u32>()
            .map(|id| Some(AssigneeInput::User(id)))
            .map_err(|_| api.invalid("The parameter `assignee` is out of range.")),
        Some(email) => api
            .services
            .access()
            .resolve_user_email(&api.caller, project, &email, UserEmailPurpose::Filter)
            .await
            .map(|id| Some(AssigneeInput::User(id)))
            .map_err(api.refused()),
    }
}
