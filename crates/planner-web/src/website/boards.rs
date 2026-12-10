//! WEBSITE pages of boards, card moves, column order and board configuration (FR-KBN-*,
//! UC-KBN-001; web-api.md WEBSITE routes, Board column pages).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/boards` | GET, POST (`name`, repeated `tag`) | page: boards (paged) / 200 with `HX-Redirect: /projects/{p}/boards/{id}` |
//! | `/projects/{p}/boards/new` | GET | fragment: create form |
//! | `/projects/{p}/boards/{id}` | GET (`sprint`, `release`), PATCH (`name`, repeated `tag`), DELETE | page: `BoardView` / fragment: configuration / 200 with `HX-Redirect: /projects/{p}/boards` |
//! | `/projects/{p}/boards/{id}/edit` | GET | fragment: configuration form |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET (`sprint`, `release`, `after`, `limit`) | fragment: next card page |
//! | `/projects/{p}/boards/{id}/moves` | POST (`wiid`, `from`, `to`; optional `anchor`, `place`) | 204 |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT (repeated `wiid`) | 204 |
//!
//! The create and configuration forms send the whole ordered list of tag columns, so a
//! configuration `PATCH` always passes `tags`, empty when the form holds no tag column
//! (web-api.md WEBSITE routes, Request bodies). Membership, repetition and the column count are
//! the business layer's (FR-KBN-025, LA1).

use axum::Router;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use planner_business_contracts::dto::{
    BoardPatch, CardMoveInput, CardPageInput, ColumnOrderInput, FilterInput, NewBoardInput,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{
    Fields, FormNumbers, Web, WebPath, WebQuery, WebResult, WebState, Write, paged,
};
use super::render::{fragment, no_content, page, redirect};
use crate::templates::boards::{
    BoardConfig, BoardFilters, BoardItems, BoardNew, BoardPage, BoardsPage, ColumnCards,
};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/boards", get(boards::<S>).post(create::<S>))
        .route("/projects/{p}/boards/new", get(new_form::<S>))
        .route(
            "/projects/{p}/boards/{id}",
            get(board::<S>).patch(update::<S>).delete(delete::<S>),
        )
        .route("/projects/{p}/boards/{id}/edit", get(edit_form::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/cards",
            get(column_cards::<S>),
        )
        .route("/projects/{p}/boards/{id}/moves", post(move_card::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/order",
            put(reorder::<S>),
        )
}

/// The `sprint` and `release` filters of a query string.
fn filters<S: IServices>(
    web: &Web<S>,
    query: &Fields,
) -> Result<BoardFilters, super::extract::WebError> {
    Ok(BoardFilters {
        sprint: web.number("sprint", query.get("sprint"))?,
        release: web.number("release", query.get("release"))?,
        assignee: web.assignee_filter(query.get("assignee"))?,
    })
}

/// 200 with `HX-Redirect: location`; a location that is not a header value is a defect (500).
fn redirect_to(location: &str) -> Response {
    HeaderValue::from_str(location).map_or_else(
        |_| {
            tracing::error!("an HX-Redirect location is not a valid header value");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        },
        redirect,
    )
}

/// `GET /projects/{p}/boards`: the boards page; an htmx request with `after` gets the following
/// items.
async fn boards<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let input = web.page::<u16>(&query)?;
    let list = web
        .run(web.services.boards().list_boards(&web.caller, &p, &input))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(paged(if web.htmx && input.after.is_some() {
        fragment(
            StatusCode::OK,
            &BoardItems {
                project: &project,
                page: &list,
            },
        )
    } else {
        page(
            StatusCode::OK,
            &BoardsPage {
                caller: &web.ctx,
                project: &project,
                page: &list,
            },
        )
    }))
}

/// `POST /projects/{p}/boards` (`name`, repeated `tag`): 200 with `HX-Redirect` to the new
/// board's page.
async fn create<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let input = NewBoardInput {
        name: form.text("name"),
        tags: numbers.numbers("tags", "FR-KBN-003", form.all("tag")),
    };
    web.form_numbers(numbers)?;
    let board = web
        .run(web.services.boards().create_board(&web.caller, &p, &input))
        .await?;
    Ok(redirect_to(&format!(
        "/projects/{p}/boards/{}",
        board.id.get()
    )))
}

/// `GET /projects/{p}/boards/new`: the create form, with the role of the `POST`.
async fn new_form<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let tags = web
        .run(web.services.views().tag_options(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &BoardNew {
            project: &project,
            tags: &tags,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/boards/{id}` (`sprint`, `release`, `assignee`): the board page, each
/// column with its first card page (FR-KBN-018, FR-KBN-032).
async fn board<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let filters = filters(&web, &query)?;
    let filter = FilterInput {
        sprint: filters.sprint,
        release: filters.release,
        assignee: filters.assignee,
    };
    let board = web
        .run(
            web.services
                .boards()
                .get_board(&web.caller, &p, id, &filter),
        )
        .await?;
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &BoardPage {
            caller: &web.ctx,
            project: &project,
            board: &board,
            options: &options,
            filters,
        },
    ))
}

/// `PATCH /projects/{p}/boards/{id}` (`name`, repeated `tag`): the configuration fragment.
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let patch = BoardPatch {
        name: form.text("name"),
        tags: Some(numbers.numbers("tags", "FR-KBN-003", form.all("tag"))),
    };
    web.form_numbers(numbers)?;
    let board = web
        .run(
            web.services
                .boards()
                .update_board(&web.caller, &p, id, &patch),
        )
        .await?;
    configuration(&web, &p, &board).await
}

/// The configuration fragment of `board`.
async fn configuration<S: IServices>(
    web: &Web<S>,
    p: &str,
    board: &planner_business_contracts::dto::BoardSummary,
) -> WebResult {
    let tags = web
        .run(web.services.views().tag_options(&web.caller, p))
        .await?;
    let project = web.project(p).await?;
    Ok(fragment(
        StatusCode::OK,
        &BoardConfig {
            project: &project,
            board,
            tags: &tags,
            csrf_token: web.csrf(),
        },
    ))
}

/// `DELETE /projects/{p}/boards/{id}`: 200 with `HX-Redirect` to the board list.
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(web.services.boards().delete_board(&web.caller, &p, id))
        .await?;
    Ok(redirect_to(&format!("/projects/{p}/boards")))
}

/// `GET /projects/{p}/boards/{id}/edit`: the configuration form, with the role of the `PATCH`
/// (`board_configuration`).
async fn edit_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let board = web
        .run(
            web.services
                .boards()
                .board_configuration(&web.caller, &p, id),
        )
        .await?;
    configuration(&web, &p, &board).await
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (`sprint`, `release`, `after`,
/// `limit`): the next card page of the column.
async fn column_cards<S: IServices>(
    web: Web<S>,
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let filters = filters(&web, &query)?;
    let input = CardPageInput {
        sprint: filters.sprint,
        release: filters.release,
        assignee: filters.assignee,
        after: web.number("after", query.get("after"))?,
        limit: web.number("limit", query.get("limit"))?,
    };
    let cards = web
        .run(
            web.services
                .boards()
                .column_cards(&web.caller, &p, id, column_id, &input),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnCards {
            project: &project,
            board_id: id,
            column_id,
            page: &cards,
            filters,
        },
    ))
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `from`, `to`; optional `anchor`, `place`,
/// FR-KBN-026): 204.
async fn move_card<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let input = CardMoveInput {
        wiid: numbers.number("wiid", "UC-KBN-001", form.get("wiid")),
        from: numbers.number("from", "UC-KBN-001", form.get("from")),
        to: numbers.number("to", "UC-KBN-001", form.get("to")),
        anchor: numbers.number("anchor", "FR-KBN-026", form.get("anchor")),
        place: form.text("place"),
    };
    web.form_numbers(numbers)?;
    web.run(web.services.boards().move_card(&web.caller, &p, id, &input))
        .await?;
    Ok(no_content())
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` (repeated `wiid`, in the new
/// order): 204.
async fn reorder<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let input = ColumnOrderInput {
        wiids: numbers.numbers("wiid", "FR-KBN-025", form.all("wiid")),
    };
    web.form_numbers(numbers)?;
    web.run(
        web.services
            .boards()
            .reorder_column(&web.caller, &p, id, column_id, &input),
    )
    .await?;
    Ok(no_content())
}
