//! The Work Item `assignee` of the `/api/v1` requests (W20; web-api.md Work Item assignee): the
//! user `id` or `email` of the `POST` and `PATCH` bodies, and the `email` values of the
//! `assignee` tokens of the filter of the list and board reads (W21). An `email` is resolved by the business layer after its
//! permission check (FR-WI-032, FR-CLI-018…020), then the user id goes to the operation.

use planner_api_types::dto::MemberUser;
use planner_business_contracts::dto::{FilterInput, UserEmailPurpose};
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

/// Resolves the `email` values of the `assignee` tokens of `filter` to user ids, in place
/// (web-api.md Work Item filter, Values, step 7; FR-VIEW-040, FR-CLI-018): a value of the keys
/// `assignee`, `not[assignee]` and `or[assignee]` that is neither empty after trimming, nor
/// only digits, nor a special value (`None`, `Any`, `Me`, exact), nor the deprecated
/// `assignee=none` (FR-VIEW-046), is an `email`, resolved by the business layer after the read
/// permission check (`UserEmailPurpose::Filter`); every other pair is left for the business
/// layer to validate.
pub async fn resolve_filter_emails<S: IServices>(
    api: &Api<S>,
    project: &str,
    filter: &mut FilterInput,
) -> ApiResult<()> {
    for (key, value) in &mut filter.pairs {
        let is_assignee = matches!(key.as_str(), "assignee" | "not[assignee]" | "or[assignee]");
        let special = matches!(value.as_str(), "None" | "Any" | "Me")
            || (key == "assignee" && value == "none");
        let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        if !is_assignee || special || digits || value.trim().is_empty() {
            continue;
        }
        let id = api
            .services
            .access()
            .resolve_user_email(&api.caller, project, value, UserEmailPurpose::Filter)
            .await
            .map_err(api.refused())?;
        *value = id.to_string();
    }
    Ok(())
}
