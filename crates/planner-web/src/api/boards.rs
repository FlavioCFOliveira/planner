//! `/projects/{p}/boards[/{id}]`, `…/columns/{column_id}/cards`, `…/moves` and
//! `…/columns/{column_id}/order`: token clients read and configure boards, page column cards,
//! move cards and reorder a column (FR-KBN-*, UC-KBN-001; web-api.md Board column pages).
//!
//! The column order body names any subset of the column's cards in their new relative order
//! (FR-KBN-025); whether each card is in the column, named once, and how positions are
//! exchanged is the service's (LA1).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use planner_api_types::dto::{
    Board, BoardCreateRequest, BoardListResponse, BoardPatchRequest, BoardQuery, BoardView,
    CardMoveRequest, CardPage, CardPageQuery, ColumnOrderRequest, WorkItemDetail,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{
    BoardPatch, CardMoveInput, CardPageInput, ColumnOrderInput, FilterInput, NewBoardInput,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;

use super::assignee;
use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT};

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

/// `GET /projects/{p}/boards/{id}` (`sprint`, `release`, `assignee`, `no_assignee`): the
/// columns, each with its first page of cards (FR-KBN-004…006, FR-KBN-018, FR-KBN-032).
async fn get_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiQuery(query): ApiQuery<BoardQuery>,
) -> ApiResult<Json<BoardView>> {
    let assignee = assignee::filter(&api, &project, query.assignee, query.no_assignee).await?;
    let filter = FilterInput {
        sprint: query.sprint,
        release: query.release,
        assignee,
    };
    let view = api
        .services
        .boards()
        .get_board(&api.caller, &project, id, &filter)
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

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (`sprint`, `release`, `assignee`,
/// `no_assignee`, `after`, `limit`): the cards after the `wiid` cursor, in card order
/// (FR-KBN-015, FR-KBN-032).
async fn column_cards<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiQuery(query): ApiQuery<CardPageQuery>,
) -> ApiResult<Json<CardPage>> {
    let assignee = assignee::filter(&api, &project, query.assignee, query.no_assignee).await?;
    let input = CardPageInput {
        sprint: query.sprint,
        release: query.release,
        assignee,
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
/// of the column's cards in their new relative order) (FR-KBN-015, FR-KBN-025).
async fn reorder_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnOrderRequest>,
) -> ApiResult<impl IntoResponse> {
    let input = ColumnOrderInput { wiids: body.wiids };
    api.services
        .boards()
        .reorder_column(&api.caller, &project, id, column_id, &input)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}
