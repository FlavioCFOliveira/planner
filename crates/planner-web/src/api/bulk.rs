//! The bulk edit, `POST /projects/{p}/workitems/bulk`, and the answer that it shares with the bulk
//! assignment and unassignment of a Sprint and of a Release (web-api.md Bulk edit, W11, W25;
//! FR-VIEW-104, FR-VIEW-105).
//!
//! 200 also when some or every Work Item was refused, with `outcome` first, which says so: the
//! operation was done, and each Work Item has its own result. A failure that ends it after some
//! Work Items is the problem of that failure, with what was done in `bulk_progress`.

use axum::Json;
use planner_api_types::dto::{
    BulkAssignmentRequest, BulkEditRequest, BulkItems, BulkProgress, BulkRefusal, BulkResult,
    ReplacedTags,
};
use planner_business_contracts::dto::{BulkAssignmentInput, BulkEditInput, BulkEditResult};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiResult};
use crate::error::problem_data;

/// `POST /projects/{p}/workitems/bulk` (FR-VIEW-098…105): an omitted member is no change, `null`
/// clears; the assignee by id or `email` (W20), a tag by id or by written form (W24).
pub async fn edit<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<BulkEditRequest>,
) -> ApiResult<Json<BulkResult>> {
    let input = BulkEditInput {
        wiids: convert::numbers(body.wiids),
        state: body.state,
        assignee: body.assignee.map(|user| user.map(convert::user_input)),
        add_tags: convert::numbers(body.add_tags),
        remove_tags: convert::numbers(body.remove_tags),
        sprint: body.sprint.map(|id| id.map(convert::number)),
        release: body.release.map(|id| id.map(convert::number)),
        parent: body.parent.map(|id| id.map(convert::number)),
    };
    let result = api
        .services
        .work_items()
        .bulk_update_work_items(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    answer(&api, result)
}

/// The Work Items of a bulk assignment, as given.
#[must_use]
pub fn assignment(body: BulkAssignmentRequest) -> BulkAssignmentInput {
    BulkAssignmentInput {
        wiids: body.wiids.map(convert::numbers),
    }
}

/// The answer to a bulk operation that was not refused as a whole.
///
/// # Errors
///
/// The failure that ended it before its end, with what was done.
pub fn answer<S>(api: &Api<S>, result: BulkEditResult) -> ApiResult<Json<BulkResult>> {
    let outcome = result.outcome().as_str().to_owned();
    let items = BulkItems {
        changed: result.changed.iter().map(|item| item.id.get()).collect(),
        unchanged: result.unchanged.iter().map(|id| id.get()).collect(),
        replaced_tags: result
            .changed
            .iter()
            .filter(|item| !item.replaced.is_empty())
            .map(|item| ReplacedTags {
                id: item.id.get(),
                tags: item.replaced.iter().map(convert::tag).collect(),
            })
            .collect(),
        refused: result
            .refused
            .iter()
            .map(|refusal| BulkRefusal {
                id: refusal.item.wiid,
                code: refusal.error.code().as_str().to_owned(),
                requirement: refusal.error.requirement().map(str::to_owned),
                detail: refusal.error.detail().to_owned(),
                data: problem_data(&refusal.error),
            })
            .collect(),
    };
    match result.failure {
        None => Ok(Json(BulkResult { outcome, items })),
        Some(failure) => Err(api.refused()(failure.error).after(BulkProgress {
            items,
            failed: failure.at.wiid,
            not_reached: failure.not_reached.iter().map(|item| item.wiid).collect(),
        })),
    }
}
