//! WEBSITE pages of boards, card moves, column order, WIP limits, the board switcher and board
//! configuration (FR-KBN-*, UC-KBN-001…005; web-api.md WEBSITE routes, Board column pages,
//! Work Item filter; security.md SE13).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/boards` | GET (`all`, the filter, `order`, `limit`, `page`), POST (`name`, repeated `tag`) | page: list and filter bar (paged), 303 to the canonical address, which has `all=1`; a full-page `GET` with an empty query and a remembered board: 303 to it / 200 with `HX-Redirect: /projects/{p}/boards/{id}` |
//! | `/projects/{p}/boards/new` | GET | fragment: create form |
//! | `/projects/{p}/boards/switcher` | GET (`q`, `current`, the filter) | fragment: the switcher's board items |
//! | `/projects/{p}/boards/{id}` | GET (the filter), PATCH (`name`, `columns`, repeated `tag`, `base`, `base_name`, repeated `base_tag`), DELETE | page: `BoardView`, 303 to the canonical address, the remembered-board cookie on a 200 / 200 with `HX-Redirect` to the board as shown / 200 with `HX-Redirect: /projects/{p}/boards?all=1` |
//! | `/projects/{p}/boards/{id}/edit` | GET | fragment: configuration form |
//! | `/projects/{p}/boards/{id}/columns` | POST (`tag`) | 200 with `HX-Redirect` to the board as shown |
//! | `/projects/{p}/boards/{id}/columns/new` | GET | fragment: the `Create list` form |
//! | `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH (`wip_limit`, `context`), DELETE | fragment: the column header / 200 with `HX-Redirect` to the board as shown |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/place` | PUT (`anchor`, `place`) | fragment: the columns of the board, in order |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/new` | GET | fragment: the dialog that creates a Work Item from the column |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET (the filter, `offset`) | fragment: the cards from `offset` |
//! | `/projects/{p}/boards/{id}/moves` | POST (`wiid`, `from`, `to`; optional `anchor`, `place`) | fragment: where the cards of the Work Item then are on the board as shown, and its counts / 204 outside a board page |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT (repeated `wiid`; `place`) | with `place`, as a move; else 204 |
//!
//! The filter is every query pair other than the `offset` of a column's cards, passed as it
//! comes to the business layer (W21, LA10); every address written back is the canonical form of the
//! applied filter ([`crate::filter`], FR-VIEW-048). The remembered-board cookie (P8,
//! [`p8_cookies`]) is written only on a 200 full-page board `GET`, read on a full-page `GET
//! /projects/{p}/boards` with an empty query (the redirect) and on full board pages (the
//! `Recent` section).

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use planner_business_contracts::dto::{
    BoardBase, BoardPatch, BoardReadInput, CardMoveInput, CardPageInput, ColumnOrderInput,
    ColumnPatch, ColumnPlaceInput, FilterInput, FilterMode, FilterView, NewBoardInput,
    NewColumnInput,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{
    Act, HX_CURRENT_URL, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write,
};
use super::planning::planning_request;
use super::render::{fragment, no_content, page, redirect, see_other_to};
use crate::filter::{self, ALL_BOARDS, PageParams, WEB_CARD_KEYS};
use crate::http::p4_origin::PublicOrigin;
use crate::http::p8_cookies::{self, BoardCookie};
use crate::templates::boards::{
    BoardConfig, BoardNew, BoardPage, BoardSwitcherItems, BoardsPage, CardPlaces, ColumnCards,
    ColumnHeader, ColumnItemNew, ColumnNew, ColumnOrder, ColumnTag, board_query,
};

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/projects/{p}/boards", get(boards::<S>).post(create::<S>))
        .route("/projects/{p}/boards/new", get(new_form::<S>))
        .route("/projects/{p}/boards/switcher", get(switcher::<S>))
        .route(
            "/projects/{p}/boards/{id}",
            get(board::<S>).patch(update::<S>).delete(delete::<S>),
        )
        .route("/projects/{p}/boards/{id}/edit", get(edit_form::<S>))
        .route("/projects/{p}/boards/{id}/columns", post(add_column::<S>))
        .route(
            "/projects/{p}/boards/{id}/columns/new",
            get(column_new::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}",
            patch(set_wip_limit::<S>).delete(remove_column::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/place",
            put(place_column::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}/new",
            get(column_form::<S>),
        )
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

/// The filter and the page parameters `keys` of a query string (web-api.md Work Item filter,
/// Keys); a page parameter given twice is 400 `INVALID_REQUEST` (P6).
///
/// # Errors
///
/// The `INVALID_REQUEST` refusal.
pub fn split_query<S: IServices>(
    web: &Web<S>,
    pairs: Vec<(String, String)>,
    keys: &[&'static str],
) -> Result<(FilterInput, PageParams), WebError> {
    filter::split(pairs, keys)
        .map_err(|key| web.invalid(format!("The parameter `{key}` is given more than once.")))
}

/// 200 with `HX-Redirect: location`; a location that is not a header value is a defect (500).
pub fn redirect_to(location: &str) -> Response {
    HeaderValue::from_str(location).map_or_else(
        |_| {
            tracing::error!("an HX-Redirect location is not a valid header value");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        },
        redirect,
    )
}

/// The board id of `path_and_query` when its path is `/projects/{p}/boards/{id}`.
fn board_path_id(path_and_query: &str, p: &str) -> Option<u16> {
    let path = path_and_query.split('?').next()?;
    let id = path
        .strip_prefix("/projects/")?
        .strip_prefix(p)?
        .strip_prefix("/boards/")?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// The board page the request was sent from: the board id and the query string of
/// `HX-Current-URL`, when its origin is the public origin and its path is
/// `/projects/{p}/boards/{id}` (web-api.md WEBSITE routes, Write responses; security.md, the
/// open-redirect rule of WEBSITE sessions).
#[must_use]
pub fn current_board<'h>(
    public: &PublicOrigin,
    headers: &'h HeaderMap,
    p: &str,
) -> Option<(u16, &'h str, &'h str)> {
    let url = headers.get(&HX_CURRENT_URL)?.to_str().ok()?;
    let path = public.same_origin_path(url)?;
    let id = board_path_id(path, p)?;
    let query = path.split_once('?').map_or("", |(_, q)| q);
    Some((id, path, query))
}

/// The query string of the Work Item list the request was sent from: that of `HX-Current-URL`,
/// when its origin is the public origin and its path is `/projects/{p}/workitems` (FR-VIEW-060;
/// the rule of [`current_board`]).
#[must_use]
pub fn current_list<'h>(public: &PublicOrigin, headers: &'h HeaderMap, p: &str) -> Option<&'h str> {
    let url = headers.get(&HX_CURRENT_URL)?.to_str().ok()?;
    let address = public.same_origin_path(url)?;
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let project = path
        .strip_prefix("/projects/")?
        .strip_suffix("/workitems")?;
    (project == p).then_some(query)
}

/// The board page as shown, filter included, for the `HX-Redirect` of a board-context write:
/// the same-origin path and query of `HX-Current-URL` on `/projects/{p}/boards/{id}` (of board
/// `id` when given), otherwise that of `id` under `list`, the address of the project's boards, or
/// `list` without an id (web-api.md WEBSITE routes, Write responses).
#[must_use]
pub fn board_return(
    public: &PublicOrigin,
    headers: &HeaderMap,
    p: &str,
    list: &str,
    id: Option<u16>,
) -> String {
    match current_board(public, headers, p) {
        Some((shown, path, _)) if id.is_none_or(|id| id == shown) => path.to_owned(),
        _ => id.map_or_else(|| list.to_owned(), |id| format!("{list}/{id}")),
    }
}

/// A 404 `NOT_FOUND` refusal with `detail`.
pub(super) fn not_found<S: IServices>(web: &Web<S>, detail: &'static str) -> WebError {
    web.refused()(BusinessError::new(
        ErrorKind::NotFound,
        Code::NotFound,
        detail,
    ))
}

/// `GET /projects/{p}/boards`: the boards page under the filter of the address (FR-KBN-085…089;
/// web-api.md List pages). A full-page request with an empty query string answers 303 to the remembered
/// board of the project, with its filter resolved leniently, when the cookie names one the caller may
/// open, else the list; an address with a parameter never does, and every address of the list has
/// `all=1` (FR-KBN-057, FR-KBN-061, FR-KBN-063; security.md SE13). That read, which has the check and
/// the refusal of the list, answers in its place or gives nothing. `all` says which page is meant, so
/// it stays here; the rest goes to the business layer.
async fn boards<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(mut query): WebQuery,
    uri: Uri,
    headers: HeaderMap,
) -> WebResult {
    let bare = uri.query().is_none_or(str::is_empty);
    web.once(&query, ALL_BOARDS.0)?;
    query.0.retain(|(name, _)| name != ALL_BOARDS.0);
    let (request, input) = planning_request(&web, query)?;
    if !web.htmx
        && bare
        && let Some(cookie) = p8_cookies::remembered_board(&headers)
    {
        let filter = FilterInput {
            pairs: filter::query_pairs(Some(&cookie.query)),
        };
        if let Some(remembered) = web
            .run(
                web.services
                    .boards()
                    .remembered_board(&web.caller, &p, cookie.board, &filter),
            )
            .await?
        {
            return Ok(see_other_to(&filter::address(
                &web.in_project(&p, format_args!("/boards/{}", remembered.board.get()))?,
                &filter::canonical_query(&remembered.filter),
            )));
        }
    }
    let list = web
        .run(web.services.boards().list_boards(&web.caller, &p, &input))
        .await?;
    let path = web.in_project(&p, "/boards")?;
    // Without a query, the list stays at the address that the user opened.
    if !bare && let Some(canonical) = request.canonical(&uri, &path, board_query(&list), &list.page)
    {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &BoardsPage {
            caller: &web.ctx,
            project: &project,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// `POST /projects/{p}/boards` (`name`, repeated `tag`): 200 with `HX-Redirect` to the new
/// board's page.
async fn create<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["name"], &["tag"])?;
    let input = NewBoardInput {
        name: form.text("name"),
        tags: form.texts("tag"),
    };
    let board = web
        .run(web.services.boards().create_board(&web.caller, &p, &input))
        .await?;
    let address = web.in_project(&p, format_args!("/boards/{}", board.id.get()))?;
    Ok(redirect_to(&address))
}

/// `GET /projects/{p}/boards/new`: the create form, with the role of the `POST`.
async fn new_form<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let tags = web
        .run(web.services.boards().new_board_tags(&web.caller, &p))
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

/// `GET /projects/{p}/boards/switcher` (`q`, `current`, the filter): the switcher's board items
/// whose name contains `q`, each linking with the filter, canonical (FR-KBN-053…055). The business
/// layer decides when the `Recent` section comes, from the boards of the cookie (FR-KBN-058).
async fn switcher<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    headers: HeaderMap,
) -> WebResult {
    let current = web.number::<u16>("current", web.once(&query, "current")?)?;
    let q = web.once(&query, "q")?.map(str::to_owned);
    let pairs = query
        .0
        .into_iter()
        .filter(|(key, _)| key != "q" && key != "current")
        .collect();
    let filter = FilterInput { pairs };
    let applied = web
        .run(web.services.views().resolve_filter(
            &web.caller,
            &p,
            FilterView::Board,
            &filter,
            FilterMode::Remembered,
        ))
        .await?;
    let recent = p8_cookies::remembered_board(&headers)
        .map_or_else(Vec::new, |cookie| cookie.recent_section());
    let list = web
        .run(
            web.services
                .boards()
                .board_switcher(&web.caller, &p, &recent, q.as_deref()),
        )
        .await?;
    let project = web.project(&p).await?;
    let canonical = filter::canonical_query(&applied);
    Ok(fragment(
        StatusCode::OK,
        &BoardSwitcherItems {
            project_name: &project.name,
            switcher: &list,
            current,
            query: &canonical,
        },
    ))
}

/// `GET /projects/{p}/boards/{id}` (the filter without `state`): the board page, each column
/// with its first card page (FR-KBN-034…058). A full-page request whose query string is not
/// the canonical form of its filter is answered 303 to the canonical address; the 200 page
/// writes the remembered-board cookie with the board, its filter and the recent boards
/// (FR-KBN-060, FR-KBN-062; web-api.md Work Item filter; security.md SE13).
async fn board<S: IServices>(
    mut web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
    WebQuery(query): WebQuery,
    uri: Uri,
    headers: HeaderMap,
) -> WebResult {
    let cookie = if web.htmx {
        None
    } else {
        p8_cookies::remembered_board(&headers)
    };
    let input = BoardReadInput {
        filter: FilterInput { pairs: query.0 },
        recent: cookie
            .as_ref()
            .map_or_else(Vec::new, BoardCookie::recent_section),
    };
    let board = web
        .run(web.services.boards().get_board(&web.caller, &p, id, &input))
        .await?;
    let canonical = filter::canonical_query(&board.filter);
    if !web.htmx && uri.query().unwrap_or_default() != canonical {
        return Ok(see_other_to(&filter::address(
            &web.in_project(&p, format_args!("/boards/{}", board.id.get()))?,
            &canonical,
        )));
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    let mut response = page(
        StatusCode::OK,
        &BoardPage {
            caller: &web.ctx,
            project: &project,
            board: &board,
        },
    );
    if !web.htmx && response.status() == StatusCode::OK {
        let recent = cookie.map_or_else(Vec::new, |cookie| cookie.next_recent(board.id.get()));
        let cookie =
            p8_cookies::remember_board(project.name.as_str(), board.id.get(), &canonical, &recent);
        if let Ok(value) = HeaderValue::from_str(&cookie.to_string()) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    Ok(response)
}

/// 200 with `HX-Redirect` to the board `id` as shown, filter included ([`board_return`]).
fn redirect_to_board<S: IServices>(
    state: &WebState<S>,
    web: &Web<S>,
    headers: &HeaderMap,
    p: &str,
    id: u16,
) -> WebResult {
    let list = web.in_project(p, "/boards")?;
    let public = &state.site.public_origin;
    Ok(redirect_to(&board_return(
        public,
        headers,
        p,
        &list,
        Some(id),
    )))
}

/// `PATCH /projects/{p}/boards/{id}` (`name`; with `columns=1`, repeated `tag`; with `base=1`,
/// `base_name` and repeated `base_tag`): `Save` of the configuration form, answered 200 with
/// `HX-Redirect` to the board as shown (FR-KBN-066). `columns` marks a form that states the tag
/// columns, `base` one that states the configuration it was opened with, which the board must
/// still have (FR-KBN-068): each marker tells a list without a tag from a form without the
/// list, which leaves the columns as they are, as on the WEB API; a field of either list states it
/// without the marker.
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(
        &form,
        &["name", "columns", "base", "base_name", "context"],
        &["tag", "base_tag"],
    )?;
    let columns = form.get("columns") == Some("1") || form.get("tag").is_some();
    let tags = columns.then(|| form.texts("tag"));
    let states_base = ["base", "base_name", "base_tag"]
        .iter()
        .any(|name| form.get(name).is_some());
    let base = states_base.then(|| {
        Some(BoardBase {
            name: form.text("base_name"),
            tags: Some(form.texts("base_tag")),
        })
    });
    let patch = BoardPatch {
        name: form.patch_text("name"),
        tags,
        base,
    };
    web.run(
        web.services
            .boards()
            .update_board(&web.caller, &p, id, &patch),
    )
    .await?;
    redirect_to_board(&state, &web, &headers, &p, id)
}

/// `POST /projects/{p}/boards/{id}/columns` (`tag`): `Create list`, one tag column after the
/// last one (FR-KBN-048, FR-KBN-070): 200 with `HX-Redirect` to the board as shown.
async fn add_column<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["tag"], &[])?;
    let input = NewColumnInput {
        tag: form.text("tag"),
    };
    web.run(
        web.services
            .boards()
            .add_column(&web.caller, &p, id, &input),
    )
    .await?;
    redirect_to_board(&state, &web, &headers, &p, id)
}

/// `DELETE /projects/{p}/boards/{id}/columns/{column_id}`: `Remove list`, that tag column only
/// (FR-KBN-049, FR-KBN-070): 200 with `HX-Redirect` to the board as shown.
async fn remove_column<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    web.run(
        web.services
            .boards()
            .remove_column(&web.caller, &p, id, column_id),
    )
    .await?;
    redirect_to_board(&state, &web, &headers, &p, id)
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` (`anchor`, `place` `before` /
/// `after`): the drag of that tag column beside its neighbour (FR-KBN-047, FR-KBN-070): 200 with the
/// columns of the board in the order they now have, which `planner.js` gives the page.
async fn place_column<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["anchor", "place"], &[])?;
    let input = ColumnPlaceInput {
        anchor: form.text("anchor"),
        place: form.text("place"),
    };
    let board = web
        .run(
            web.services
                .boards()
                .place_column(&web.caller, &p, id, column_id, &input),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnOrder {
            columns: &board.columns,
        },
    ))
}

/// `DELETE /projects/{p}/boards/{id}`: 200 with `HX-Redirect` to the board list, never the
/// remembered board (`all=1`, FR-KBN-057).
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Act(web): Act<S>,
) -> WebResult {
    web.run(web.services.boards().delete_board(&web.caller, &p, id))
        .await?;
    Ok(redirect_to(&web.in_project(&p, "/boards?all=1")?))
}

/// `GET /projects/{p}/boards/{id}/edit`: the configuration form, with the role of the `PATCH`
/// (`board_configuration`).
async fn edit_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let configuration = web
        .run(
            web.services
                .boards()
                .board_configuration(&web.caller, &p, id),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &BoardConfig {
            project: &project,
            board: &configuration.board,
            tags: &configuration.tags,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/boards/{id}/columns/new`: the `Create list` form, with the role of the
/// `POST` (FR-KBN-048).
async fn column_new<S: IServices>(
    web: Web<S>,
    WebPath((p, id)): WebPath<(String, u16)>,
) -> WebResult {
    let configuration = web
        .run(
            web.services
                .boards()
                .board_configuration(&web.caller, &p, id),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnNew {
            project: &project,
            board: &configuration.board,
            tags: &configuration.tags,
            csrf_token: web.csrf(),
        },
    ))
}

/// `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (`wip_limit`, `context`): sets or
/// clears the WIP limit (empty clears) and answers the column header, its count under the
/// filter of the board as shown (`HX-Current-URL`), or unfiltered when that address gives none
/// (FR-KBN-036, FR-KBN-037; W22).
async fn set_wip_limit<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["wip_limit", "context"], &[])?;
    let patch = ColumnPatch {
        wip_limit: form.get("wip_limit").map(|text| Some(text.to_owned())),
    };
    web.run(
        web.services
            .boards()
            .set_wip_limit(&web.caller, &p, id, column_id, &patch),
    )
    .await?;
    let shown = current_board(&state.site.public_origin, &headers, &p)
        .filter(|(shown, _, _)| *shown == id)
        .map_or_else(Vec::new, |(_, _, query)| filter::query_pairs(Some(query)));
    let read = |pairs| BoardReadInput {
        filter: FilterInput { pairs },
        recent: Vec::new(),
    };
    let board = match web
        .services
        .boards()
        .get_board(&web.caller, &p, id, &read(shown))
        .await
    {
        Ok(board) => board,
        Err(_) => {
            web.run(
                web.services
                    .boards()
                    .get_board(&web.caller, &p, id, &read(Vec::new())),
            )
            .await?
        }
    };
    let column = board
        .columns
        .iter()
        .find(|c| c.id.get() == column_id)
        .ok_or_else(|| not_found(&web, "No column of this board has this id."))?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnHeader {
            project: &project,
            board_id: id,
            column,
        },
    ))
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/new`: the dialog that creates a
/// Work Item from the column (FR-KBN-042), with the level of the `POST`; the business layer
/// answers 404 for a column that takes none.
async fn column_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    let creation = web
        .run(
            web.services
                .boards()
                .creation_column(&web.caller, &p, id, column_id),
        )
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnItemNew {
            project: &project,
            column: &creation.column,
            kinds: &creation.kinds,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (the filter, `offset`):
/// a page of cards of the column from `offset`, their pager item carrying the canonical filter
/// (FR-KBN-015, FR-KBN-034, FR-KBN-050, FR-PLT-033).
async fn column_cards<S: IServices>(
    web: Web<S>,
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let (filter, params) = split_query(&web, query.0, WEB_CARD_KEYS)?;
    let input = CardPageInput {
        filter,
        limit: None,
        offset: params.offset,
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
            // The card page read does not give the column's tag, and reading the board for it
            // would cost a statement per tag column on every load: `planner.js`, which alone
            // loads a page, hides that tag before the swap (FR-KBN-040).
            column_tag: ColumnTag::default(),
            page: &cards.page,
            filter: &cards.filter,
            following: input.offset.is_some(),
            can_move: cards.can_move,
        },
    ))
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `from`, `to`; optional `anchor`, `place`,
/// FR-KBN-026): 200 with where the cards of the Work Item then are on the board as shown
/// (`HX-Current-URL`, its filter included) and the counts of its columns, which `planner.js`
/// applies as they are. 204 when the request comes from no page of this board, or when that read
/// fails: the move is applied all the same, and the page reads the board again.
async fn move_card<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["wiid", "from", "to", "anchor", "place"], &[])?;
    let input = CardMoveInput {
        wiid: form.text("wiid"),
        from: form.text("from"),
        to: form.text("to"),
        anchor: form.text("anchor"),
        place: form.text("place"),
    };
    let moved = web
        .run(web.services.boards().move_card(&web.caller, &p, id, &input))
        .await?;
    Ok(card_places(&web, &state, &headers, &p, id, moved.item.id.get()).await)
}

/// Where the cards of the Work Item `wiid` are on the board `id` as shown, after a write that moved
/// one: the fragment, or 204 when the request comes from no page of this board or the read fails.
async fn card_places<S: IServices>(
    web: &Web<S>,
    state: &WebState<S>,
    headers: &HeaderMap,
    p: &str,
    id: u16,
    wiid: u32,
) -> Response {
    let shown =
        current_board(&state.site.public_origin, headers, p).filter(|(shown, _, _)| *shown == id);
    let Some((_, _, query)) = shown else {
        return no_content();
    };
    let filter = FilterInput {
        pairs: filter::query_pairs(Some(query)),
    };
    let boards = web.services.boards();
    let Ok(places) = web
        .run(boards.card_places(&web.caller, p, id, wiid, &filter))
        .await
    else {
        return no_content();
    };
    let Ok(project) = web.project(p).await else {
        return no_content();
    };
    fragment(
        StatusCode::OK,
        &CardPlaces {
            project: &project,
            board_id: id,
            places: &places,
        },
    )
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` (repeated `wiid`, in the new
/// order; or one `wiid` and `place` `start` / `end`, FR-KBN-043). The second answers where the card
/// then is, as [`move_card`]; the first 204, and the page reads the board again. A form has one field for
/// the cards of both: a single one with `place` is the card of the second form, and several with
/// `place` go on as given, for the business layer to refuse.
async fn reorder<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["place"], &["wiid"])?;
    let place = form.text("place");
    let mut wiids = form.texts("wiid");
    let wiid = if place.is_some() && wiids.len() == 1 {
        wiids.pop()
    } else {
        None
    };
    let input = ColumnOrderInput { wiids, wiid, place };
    let moved = web
        .run(
            web.services
                .boards()
                .reorder_column(&web.caller, &p, id, column_id, &input),
        )
        .await?;
    Ok(match moved {
        Some(wiid) => card_places(&web, &state, &headers, &p, id, wiid.get()).await,
        None => no_content(),
    })
}
