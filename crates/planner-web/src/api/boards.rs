//! `/projects/{p}/boards[/{id}]`, `…/columns/{column_id}/cards`, `…/moves` and
//! `…/columns/{column_id}/order`: token clients read and configure boards, page column cards,
//! move cards and reorder a column (FR-KBN-*, UC-KBN-001; web-api.md Board column pages).
//!
//! The column order body names any subset of the column's cards in their new relative order
//! (FR-KBN-025), or one card and `start` or `end` (FR-KBN-043); whether each card is in the
//! column, named once, and how positions are exchanged is the service's (LA1). The board read
//! and the column pages take the filter of web-api.md Work Item filter (W21), whose `email`
//! values of `assignee` are resolved here before the call; `PATCH …/columns/{column_id}` sets
//! or clears a tag column's WIP limit (W22).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use planner_api_types::dto::{
    Board, BoardCreateRequest, BoardListResponse, BoardPatchRequest, BoardView, CardMoveRequest,
    CardPage, ColumnOrderRequest, ColumnPatchRequest, WorkItemDetail,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{
    BoardPatch, BoardReadInput, CardMoveInput, CardPageInput, ColumnOrderInput, ColumnPatch,
    NewBoardInput,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;

use super::assignee;
use super::convert;
use super::extract::{
    Api, ApiFilterQuery, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT,
};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route(
            "/projects/{p}/boards",
            get(list_boards::<S>).post(create_board::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}",
            get(get_board::<S>)
                .patch(update_board::<S>)
                .delete(delete_board::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/cards",
            get(column_cards::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}",
            patch(set_wip_limit::<S>),
        )
        .route("/projects/{p}/boards/{id}/moves", post(move_card::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/order",
            put(reorder_column::<S>),
        )
}

/// `GET /projects/{p}/boards` (`after`, `limit`, `order`) (FR-KBN-001).
async fn list_boards<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<BoardListResponse>> {
    let page = api.page_input::<u16>(query)?;
    let boards = api
        .services
        .boards()
        .list_boards(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(boards, |board| convert::board(&board))))
}

/// `POST /projects/{p}/boards` (`name`, ordered column `tags`) (FR-KBN-016, FR-KBN-022).
async fn create_board<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<BoardCreateRequest>,
) -> ApiResult<Created<Board>> {
    let input = NewBoardInput {
        name: body.name,
        tags: body.tags,
    };
    let board = api
        .services
        .boards()
        .create_board(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/boards/{}", board.id.get()),
        convert::board(&board),
    ))
}

/// `GET /projects/{p}/boards/{id}` (the filter without `state`, W21): the columns, each with
/// its count, its WIP state and its first page of cards (FR-KBN-004…006, FR-KBN-034,
/// FR-KBN-035, FR-KBN-037; W22). The board read takes no page parameter: `after`, `limit` and
/// `order` are 400 `INVALID_REQUEST` (P6). No remembered board on `/api/v1` (FR-KBN-059).
async fn get_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    query: ApiFilterQuery,
) -> ApiResult<Json<BoardView>> {
    if query.after.is_some() || query.limit.is_some() || query.order.is_some() {
        return Err(api.invalid(
            "The board read takes no `after`, `limit` or `order`; page a column with \
             `…/columns/{column_id}/cards`.",
        ));
    }
    let mut filter = query.filter;
    assignee::resolve_filter_emails(&api, &project, &mut filter).await?;
    let input = BoardReadInput {
        filter,
        recent: Vec::new(),
    };
    let view = api
        .services
        .boards()
        .get_board(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board_view(view)))
}

/// `PATCH /projects/{p}/boards/{id}` (`name`, ordered column `tags`) (FR-KBN-003, FR-KBN-022,
/// FR-KBN-023).
async fn update_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<BoardPatchRequest>,
) -> ApiResult<Json<Board>> {
    let patch = BoardPatch {
        name: body.name,
        tags: body.tags,
    };
    let board = api
        .services
        .boards()
        .update_board(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}

/// `DELETE /projects/{p}/boards/{id}` (FR-KBN-016).
async fn delete_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .boards()
        .delete_board(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (the filter without `state`,
/// `after`, `limit`): the cards after the `wiid` cursor, in card order (FR-KBN-015,
/// FR-KBN-034). `order` is 400 `INVALID_REQUEST`: a column has its card order (P6).
async fn column_cards<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    query: ApiFilterQuery,
) -> ApiResult<Json<CardPage>> {
    if query.order.is_some() {
        return Err(api.invalid("A column page takes no `order`: cards keep the column's order."));
    }
    let mut filter = query.filter;
    assignee::resolve_filter_emails(&api, &project, &mut filter).await?;
    let input = CardPageInput {
        filter,
        after: query.after,
        limit: query.limit,
    };
    let cards = api
        .services
        .boards()
        .column_cards(&api.caller, &project, id, column_id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(cards, |card| convert::card(&card))))
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `to` column ids; optional `from`,
/// `anchor`, `place`) (UC-KBN-001, FR-KBN-026, FR-KBN-029): 200 with the moved card's Work
/// Item as `GET …/workitems/{id}` returns it (FR-KBN-028, W12).
async fn move_card<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<CardMoveRequest>,
) -> ApiResult<Json<WorkItemDetail>> {
    let input = CardMoveInput {
        wiid: body.wiid,
        from: body.from,
        to: body.to,
        anchor: body.anchor,
        place: body.place,
    };
    let detail = api
        .services
        .boards()
        .move_card(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` (`{"wiids": [...]}`, any subset
/// of the column's cards in their new relative order; or `{"wiid", "place": "start" | "end"}`)
/// (FR-KBN-015, FR-KBN-025, FR-KBN-043; W23). `wiid` or `place` with a non-empty `wiids` is 400
/// `INVALID_REQUEST`: the two forms are exclusive (web-api.md Board column pages).
async fn reorder_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnOrderRequest>,
) -> ApiResult<impl IntoResponse> {
    if !body.wiids.is_empty() && (body.wiid.is_some() || body.place.is_some()) {
        return Err(api.invalid("Give either `wiids`, or `wiid` with `place`, not both."));
    }
    let input = ColumnOrderInput {
        wiids: body.wiids,
        wiid: body.wiid,
        place: body.place,
    };
    api.services
        .boards()
        .reorder_column(&api.caller, &project, id, column_id, &input)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (`{"wip_limit": <number> | null}`):
/// sets or clears the WIP limit of a tag column; 200 with the board as the board list gives it
/// (FR-KBN-036, FR-KBN-039; W22).
async fn set_wip_limit<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnPatchRequest>,
) -> ApiResult<Json<Board>> {
    let patch = ColumnPatch {
        wip_limit: body.wip_limit.map(|limit| limit.map(|number| number.0)),
    };
    let board = api
        .services
        .boards()
        .set_wip_limit(&api.caller, &project, id, column_id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}
