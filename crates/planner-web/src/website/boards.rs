//! WEBSITE pages of boards, card moves, column order, WIP limits, the board switcher and board
//! configuration (FR-KBN-*, UC-KBN-001…005; web-api.md WEBSITE routes, Board column pages,
//! Work Item filter; security.md SE13).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/projects/{p}/boards` | GET (`all`, `after`, `limit`), POST (`name`, repeated `tag`) | page: boards (paged); a full-page `GET` with an empty query and a remembered board: 303 to it / 200 with `HX-Redirect: /projects/{p}/boards/{id}` |
//! | `/projects/{p}/boards/new` | GET | fragment: create form |
//! | `/projects/{p}/boards/switcher` | GET (`q`, `current`, the filter) | fragment: the switcher's board items |
//! | `/projects/{p}/boards/{id}` | GET (the filter), PATCH (`name`, repeated `tag`, `context`), DELETE | page: `BoardView`, 303 to the canonical address, the remembered-board cookie on a 200 / fragment: configuration; with `context=board`, 204 (column drag) or `HX-Redirect` (Create list, Remove list) / 200 with `HX-Redirect: /projects/{p}/boards?all=1` |
//! | `/projects/{p}/boards/{id}/edit` | GET | fragment: configuration form |
//! | `/projects/{p}/boards/{id}/columns/new` | GET | fragment: the `Create list` form |
//! | `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH (`wip_limit`, `context`) | fragment: the column header |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/new` | GET | fragment: the create form of the column |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET (the filter, `after`, `limit`) | fragment: next card page |
//! | `/projects/{p}/boards/{id}/moves` | POST (`wiid`, `from`, `to`; optional `anchor`, `place`) | 204 |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT (repeated `wiid`, or `wiid` and `place`) | 204 |
//!
//! The filter is the query pairs other than `after`, `limit` and `order`, passed as they come
//! to the business layer (W21, LA10); every address written back is the canonical form of the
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
    BoardPatch, BoardReadInput, CardMoveInput, CardPageInput, ColumnOrderInput, ColumnPatch,
    FilterInput, FilterMode, FilterView, NewBoardInput, PageInput,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;
use planner_domain::enums::BoardColumnKind;

use super::extract::{
    FormNumbers, HX_CURRENT_URL, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write,
    paged,
};
use super::render::{fragment, no_content, page, redirect, see_other};
use crate::filter::{self, PageParams};
use crate::http::p4_origin::PublicOrigin;
use crate::http::p8_cookies::{self, BoardCookie};
use crate::templates::boards::{
    BoardConfig, BoardItems, BoardNew, BoardPage, BoardSwitcherItems, BoardsPage, ColumnCards,
    ColumnHeader, ColumnNew,
};
use crate::templates::work_items::{ColumnTarget, WorkItemForm};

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
        .route(
            "/projects/{p}/boards/{id}/columns/new",
            get(column_new::<S>),
        )
        .route(
            "/projects/{p}/boards/{id}/columns/{column_id}",
            patch(set_wip_limit::<S>),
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

/// The filter and the page parameters of a query string (web-api.md Work Item filter, Keys); a
/// page parameter given twice is 400 `INVALID_REQUEST` (P6).
///
/// # Errors
///
/// The `INVALID_REQUEST` refusal.
pub fn split_query<S: IServices>(
    web: &Web<S>,
    pairs: Vec<(String, String)>,
) -> Result<(FilterInput, PageParams), WebError> {
    filter::split(pairs)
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

/// 303 See Other to `location` (RFC 9110 §15.4.4); a location that is not a header value is a
/// defect (500).
fn see_other_to(location: &str) -> Response {
    HeaderValue::from_str(location).map_or_else(
        |_| {
            tracing::error!("a 303 location is not a valid header value");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        },
        see_other,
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

/// The board page as shown, filter included, for the `HX-Redirect` of a board-context write:
/// the same-origin path and query of `HX-Current-URL` on `/projects/{p}/boards/{id}` (of board
/// `id` when given), otherwise `/projects/{p}/boards/{id}`, or `/projects/{p}/boards` without
/// an id (web-api.md WEBSITE routes, Write responses).
#[must_use]
pub fn board_return(
    public: &PublicOrigin,
    headers: &HeaderMap,
    p: &str,
    id: Option<u16>,
) -> String {
    match current_board(public, headers, p) {
        Some((shown, path, _)) if id.is_none_or(|id| id == shown) => path.to_owned(),
        _ => id.map_or_else(
            || format!("/projects/{p}/boards"),
            |id| format!("/projects/{p}/boards/{id}"),
        ),
    }
}

/// A 404 `NOT_FOUND` refusal with `detail`.
fn not_found<S: IServices>(web: &Web<S>, detail: &'static str) -> WebError {
    web.refused()(BusinessError::new(
        ErrorKind::NotFound,
        Code::NotFound,
        detail,
    ))
}

/// `GET /projects/{p}/boards` (`all`, `after`, `limit`): the boards page; an htmx request with
/// `after` gets the following items. A full-page request with an empty query string answers
/// 303 to the remembered board of the project, with its filter resolved leniently, when the
/// cookie names one the caller may open (FR-KBN-057, FR-KBN-061, FR-KBN-063; security.md SE13).
async fn boards<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
    headers: HeaderMap,
) -> WebResult {
    let input = web.page::<u16>(&query)?;
    if !web.htmx
        && uri.query().is_none_or(str::is_empty)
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
                &format!("/projects/{p}/boards/{}", remembered.board.get()),
                &filter::canonical_query(&remembered.filter),
            )));
        }
    }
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

/// `GET /projects/{p}/boards/switcher` (`q`, `current`, the filter): the switcher's board items
/// whose name contains `q`, each linking with the filter, canonical (FR-KBN-053…055). The
/// `Recent` section comes with an empty search only.
async fn switcher<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    headers: HeaderMap,
) -> WebResult {
    let current = web.number::<u16>("current", query.get("current"))?;
    let q = query.text("q");
    let pairs = query
        .0
        .into_iter()
        .filter(|(key, _)| key != "q" && key != "current")
        .collect();
    let (filter, _) = split_query(&web, pairs)?;
    let applied = web
        .run(web.services.views().resolve_filter(
            &web.caller,
            &p,
            FilterView::Board,
            &filter,
            FilterMode::Remembered,
        ))
        .await?;
    let recent = if q.as_deref().is_none_or(|q| q.trim().is_empty()) {
        p8_cookies::remembered_board(&headers)
            .map_or_else(Vec::new, |cookie| cookie.recent_section())
    } else {
        Vec::new()
    };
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
    let (filter, _) = split_query(&web, query.0)?;
    let cookie = if web.htmx {
        None
    } else {
        p8_cookies::remembered_board(&headers)
    };
    let input = BoardReadInput {
        filter,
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
            &format!("/projects/{p}/boards/{}", board.id.get()),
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

/// `PATCH /projects/{p}/boards/{id}` (`name`, repeated `tag`, `context`): the configuration
/// fragment; with `context=board`, 204 for the column drag of `planner.js` (no `HX-Request`)
/// and 200 with `HX-Redirect` to the board as shown for `Create list` and `Remove list`
/// (FR-KBN-047…049; web-api.md WEBSITE routes, Write responses).
async fn update<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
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
    if form.get("context") == Some("board") {
        return Ok(if web.htmx {
            redirect_to(&board_return(
                &state.site.public_origin,
                &headers,
                &p,
                Some(id),
            ))
        } else {
            no_content()
        });
    }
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

/// `DELETE /projects/{p}/boards/{id}`: 200 with `HX-Redirect` to the board list, never the
/// remembered board (`all=1`, FR-KBN-057).
async fn delete<S: IServices>(
    WebPath((p, id)): WebPath<(String, u16)>,
    Write { web, .. }: Write<S>,
) -> WebResult {
    web.run(web.services.boards().delete_board(&web.caller, &p, id))
        .await?;
    Ok(redirect_to(&format!("/projects/{p}/boards?all=1")))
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

/// `GET /projects/{p}/boards/{id}/columns/new`: the `Create list` form, with the role of the
/// `PATCH` (FR-KBN-048).
async fn column_new<S: IServices>(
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
    let tags = web
        .run(web.services.views().tag_options(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnNew {
            project: &project,
            board: &board,
            tags: &tags,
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
    let patch = ColumnPatch {
        wip_limit: form.get("wip_limit").map(|text| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }),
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

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/new`: the create form of FR-KBN-042 in
/// the column, with the level of the `POST`: `wi_form.html` in create mode with the column's
/// tag (none for `open`) and `context=board`; `closed`, or a column not on the board, is 404.
async fn column_form<S: IServices>(
    web: Web<S>,
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
) -> WebResult {
    let project = web
        .run(web.services.projects().write_context(&web.caller, &p))
        .await?;
    // The board list, from the board itself, one item: its columns at level R.
    let input = PageInput {
        after: id.checked_sub(1),
        limit: Some(1),
        order: None,
    };
    let boards = web
        .run(web.services.boards().list_boards(&web.caller, &p, &input))
        .await?;
    let column = boards
        .items
        .iter()
        .filter(|b| b.id.get() == id)
        .flat_map(|b| b.columns.iter())
        .find(|c| c.id.get() == column_id && !matches!(c.kind, BoardColumnKind::Closed))
        .ok_or_else(|| not_found(&web, "No column of this board takes new Work Items here."))?;
    let options = web
        .run(web.services.views().filter_options(&web.caller, &p))
        .await?;
    let assignees = web
        .run(web.services.views().assignee_options(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &WorkItemForm {
            project: &project,
            item: None,
            options: &options,
            assignees: Some(&assignees),
            column: Some(ColumnTarget {
                column_id,
                tag: column.tag.as_ref(),
            }),
            drawer: false,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (the filter, `after`, `limit`):
/// the next card page of the column, its pager carrying the canonical filter (FR-KBN-015,
/// FR-KBN-034, FR-KBN-050).
async fn column_cards<S: IServices>(
    web: Web<S>,
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let (filter, params) = split_query(&web, query.0)?;
    let input = CardPageInput {
        filter,
        after: web.number("after", params.after.as_deref())?,
        limit: web.number("limit", params.limit.as_deref())?,
    };
    let cards = web
        .run(
            web.services
                .boards()
                .column_cards(&web.caller, &p, id, column_id, &input),
        )
        .await?;
    let applied = web
        .run(web.services.views().resolve_filter(
            &web.caller,
            &p,
            FilterView::Board,
            &input.filter,
            FilterMode::Request,
        ))
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ColumnCards {
            project: &project,
            board_id: id,
            column_id,
            page: &cards,
            filter: &applied,
            following: input.after.is_some(),
            // The card page read carries no board view: the business layer grants `can_move`
            // by the write permission on the project (`Need::Write`, planner-business
            // `boards.rs`), which `ProjectContext::can_write` states.
            can_move: project.can_write,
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
/// order; or one `wiid` and `place` `start` / `end`, FR-KBN-043): 204.
async fn reorder<S: IServices>(
    WebPath((p, id, column_id)): WebPath<(String, u16, u16)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let mut numbers = FormNumbers::new();
    let place = form.text("place");
    let input = if place.is_some() {
        ColumnOrderInput {
            wiids: Vec::new(),
            wiid: numbers.number("wiid", "FR-KBN-043", form.get("wiid")),
            place,
        }
    } else {
        ColumnOrderInput {
            wiids: numbers.numbers("wiid", "FR-KBN-025", form.all("wiid")),
            wiid: None,
            place: None,
        }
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
