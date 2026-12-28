//! `/projects/{p}/boards[/{id}]`, `…/columns/{column_id}/cards`, `…/moves` and
//! `…/columns/{column_id}/order`: token clients read and configure boards, page column cards,
//! move cards and reorder a column (FR-KBN-*, UC-KBN-001; web-api.md Board column pages).
//!
//! The column order body names any subset of the column's cards in their new relative order
//! (FR-KBN-025), or one card and `start` or `end` (FR-KBN-043); whether each card is in the
//! column, named once, and how positions are exchanged is the service's (LA1). The board read
//! and the column pages take the filter of web-api.md Work Item filter (W21);
//! `PATCH …/columns/{column_id}` sets or clears a tag column's WIP limit (W22). Every board
//! returned gives its `base`, which a `PATCH` of the board passes back (FR-KBN-083); `POST
//! …/columns`, `DELETE …/columns/{column_id}` and `PUT …/columns/{column_id}/place` change one tag
//! column and need none (FR-KBN-084; web-api.md Board column writes).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use planner_api_types::dto::{
    Board, BoardCreateRequest, BoardListResponse, BoardPatchRequest, BoardView, CardMoveRequest,
    CardPage, ColumnCreateRequest, ColumnOrderRequest, ColumnPatchRequest, ColumnPlaceRequest,
    WorkItemDetail,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{
    BoardBase, BoardPatch, BoardReadInput, CardMoveInput, CardPageInput, ColumnOrderInput,
    ColumnPatch, ColumnPlaceInput, FilterInput, NewBoardInput, NewColumnInput,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;

use super::convert;
use super::extract::{
    Api, ApiFilterQuery, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input,
};
use crate::filter::API_CARD_KEYS;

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
            patch(set_wip_limit::<S>).delete(remove_column::<S>),
        )
        .route("/projects/{p}/boards/{id}/columns", post(add_column::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/place",
            put(place_column::<S>),
        )
        .route("/projects/{p}/boards/{id}/moves", post(move_card::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/order",
            put(reorder_column::<S>),
        )
}

/// `GET /projects/{p}/boards` (`limit`, `offset`, `order`) (FR-KBN-001).
async fn list_boards<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<BoardListResponse>> {
    let page = page_input(query);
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
        tags: convert::numbers(body.tags),
    };
    let board = api
        .services
        .boards()
        .create_board(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    api.created(
        &project,
        format_args!("/boards/{}", board.id.get()),
        convert::board(&board),
    )
}

/// `GET /projects/{p}/boards/{id}` (the filter without `state`, W21): the columns, each with
/// its count, its WIP state and its first page of cards (FR-KBN-004…006, FR-KBN-034,
/// FR-KBN-035, FR-KBN-037; W22). The board read takes no page parameter: `limit`, `offset` and
/// `order` are filter elements that name no field, refused by the business layer. No remembered board on `/api/v1` (FR-KBN-059).
async fn get_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    query: ApiFilterQuery,
) -> ApiResult<Json<BoardView>> {
    let input = BoardReadInput {
        filter: FilterInput { pairs: query.0 },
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

/// `PATCH /projects/{p}/boards/{id}` (`name`, ordered column `tags`, `base`) (FR-KBN-003,
/// FR-KBN-022, FR-KBN-023, FR-KBN-083): the business layer refuses a change without `base`, and
/// one of a board that no longer has it (FR-KBN-068).
async fn update_board<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<BoardPatchRequest>,
) -> ApiResult<Json<Board>> {
    let patch = BoardPatch {
        name: body.name,
        tags: body.tags.map(convert::numbers),
        base: body.base.map(|base| {
            base.map(|base| BoardBase {
                name: base.name,
                tags: base.tags.map(convert::numbers),
            })
        }),
    };
    let board = api
        .services
        .boards()
        .update_board(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}

/// `POST /projects/{p}/boards/{id}/columns` (`tag`): one tag column after the last one
/// (FR-KBN-070, FR-KBN-084); 200 with the board as changed.
async fn add_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<ColumnCreateRequest>,
) -> ApiResult<Json<Board>> {
    let input = NewColumnInput {
        tag: body.tag.map(convert::number),
    };
    let board = api
        .services
        .boards()
        .add_column(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}

/// `DELETE /projects/{p}/boards/{id}/columns/{column_id}`: that tag column only, its tag and the
/// tags of the Work Items kept (FR-KBN-049, FR-KBN-070, FR-KBN-084); 200 with the board as changed.
async fn remove_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
) -> ApiResult<Json<Board>> {
    let board = api
        .services
        .boards()
        .remove_column(&api.caller, &project, id, column_id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` (`anchor`, `place` `before` /
/// `after`): that tag column beside its neighbour (FR-KBN-070, FR-KBN-084); 200 with the board as
/// changed.
async fn place_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnPlaceRequest>,
) -> ApiResult<Json<Board>> {
    let input = ColumnPlaceInput {
        anchor: body.anchor.map(convert::number),
        place: body.place,
    };
    let board = api
        .services
        .boards()
        .place_column(&api.caller, &project, id, column_id, &input)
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
/// `limit`, `offset`): an interval of the column's cards, in card order (FR-KBN-015,
/// FR-KBN-034, FR-PLT-033). A column has its card order: `order` is a filter element that names
/// no field, refused by the business layer.
async fn column_cards<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    query: ApiFilterQuery,
) -> ApiResult<Json<CardPage>> {
    let (filter, page) = api.split(query, API_CARD_KEYS)?;
    let input = CardPageInput {
        filter,
        limit: page.limit,
        offset: page.offset,
    };
    let cards = api
        .services
        .boards()
        .column_cards(&api.caller, &project, id, column_id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(cards.page, |card| convert::card(&card))))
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
        wiid: body.wiid.map(convert::number),
        from: body.from.map(convert::number),
        to: body.to.map(convert::number),
        anchor: body.anchor.map(convert::number),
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
/// (FR-KBN-015, FR-KBN-025, FR-KBN-043; W23), passed as given: the business layer refuses the two
/// forms together (web-api.md Board column pages).
async fn reorder_column<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnOrderRequest>,
) -> ApiResult<impl IntoResponse> {
    let input = ColumnOrderInput {
        wiids: convert::numbers(body.wiids),
        wiid: body.wiid.map(convert::number),
        place: body.place,
    };
    api.services
        .boards()
        .reorder_column(&api.caller, &project, id, column_id, &input)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (`{"wip_limit": <number, or its text> | null}`):
/// sets or clears the WIP limit of a tag column; 200 with the board as the board list gives it
/// (FR-KBN-036, FR-KBN-039; W22).
async fn set_wip_limit<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, column_id)): ApiPath<(String, u16, u16)>,
    ApiJson(body): ApiJson<ColumnPatchRequest>,
) -> ApiResult<Json<Board>> {
    let patch = ColumnPatch {
        wip_limit: body.wip_limit.map(|limit| limit.map(|text| text.0)),
    };
    let board = api
        .services
        .boards()
        .set_wip_limit(&api.caller, &project, id, column_id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::board(&board)))
}
