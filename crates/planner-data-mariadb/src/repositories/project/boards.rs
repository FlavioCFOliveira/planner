//! `BoardRepository`: `planner_<project>`.`boards` (R C U D).
//!
//! A `Board` is read with its columns (`board_columns`) and written as its `boards` row only;
//! the business layer writes the columns through `BoardColumnRepository` (layered-architecture.md
//! Repository catalogue). A locking read locks the columns after the board, in the same L3 step
//! (`boards` with their `board_columns`), with the board's mode (`get_locked`, `list_locked`) or
//! a mode of their own (`lock_with_columns`, `lock_all_with_columns`), so the board and its
//! columns are the latest committed ones (L7).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{BoardFilter, IBoardRepository};
use planner_domain::entities::{Board, NewBoard};
use planner_domain::ids::{BoardColumnId, BoardId, TagId};
use planner_domain::values::{Name200, ProjectName};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::board_columns as columns;
use crate::repositories::base::project::boards as base;
use crate::repositories::base::{in_snapshot, project_database};

const TABLE: &str = "board_columns";

/// The MariaDB `IBoardRepository` (LA2).
#[derive(Debug, Clone)]
pub struct BoardRepository {
    pool: RuntimePool,
}

impl BoardRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The board of `row` with its columns, taken from `columns` (any order, other boards'
/// columns ignored).
fn entity(row: &base::Row, columns: &[columns::Row]) -> Result<Board, DataError> {
    let mut open = None;
    let mut closed = None;
    let mut tags = Vec::new();
    for column in columns.iter().filter(|c| c.board_id == row.id) {
        let id = BoardColumnId::new(column.id);
        match (column.kind.as_str(), column.tag_id, column.position) {
            ("open", None, None) if open.is_none() => open = Some(id),
            ("closed", None, None) if closed.is_none() => closed = Some(id),
            ("tag", Some(tag), Some(position)) => tags.push((
                id,
                TagId::new(tag),
                position,
                super::board_columns::wip_limit(column.wip_limit)?,
            )),
            _ => {
                return Err(mapping::inconsistent(
                    TABLE,
                    "kind, tag_id and position (ck_board_columns_tag, ck_board_columns_position, \
                     uq_board_columns_fixed)",
                ));
            }
        }
    }
    let (Some(open), Some(closed)) = (open, closed) else {
        return Err(mapping::inconsistent(
            TABLE,
            "a board without its open and closed columns",
        ));
    };
    Board::restore(
        BoardId::new(row.id),
        Name200::new(&row.name).map_err(mapping::corrupt)?,
        open,
        tags,
        closed,
    )
    .map_err(mapping::corrupt)
}

const fn key(id: BoardId) -> base::Key {
    base::Key { id: id.get() }
}

/// The columns of the boards `first..=last`, unlocked, in (board, id) order.
async fn columns_of_range(
    tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    project: &ProjectName,
    first: u16,
    last: u16,
) -> Result<Vec<columns::Row>, DataError> {
    let db = project_database(project);
    // `uq_board_columns_tag` (board_id, tag_id) serves the range.
    run!(
        sqlx::query_as::<_, columns::Row>(AssertSqlSafe(format!(
            "SELECT t.`id`, t.`board_id`, t.`kind`, t.`tag_id`, t.`position`, t.`wip_limit` \
             FROM {db}.`board_columns` AS t WHERE t.`board_id` BETWEEN ? AND ? \
             ORDER BY t.`board_id` ASC, t.`id` ASC"
        )))
        .bind(first)
        .bind(last),
        fetch_all,
        tx,
        pool
    )
}

impl BoardRepository {
    /// The board `id` with its columns, both read in `tx`.
    async fn get_in(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: BoardId,
    ) -> Result<Option<Board>, DataError> {
        let Some(row) = base::get(Some(&mut *tx), &self.pool, scope, key(id)).await? else {
            return Ok(None);
        };
        let columns = columns_of_range(Some(tx), &self.pool, scope, row.id, row.id).await?;
        entity(&row, &columns).map(Some)
    }

    /// A page of boards with their columns, all read in `tx`.
    async fn list_in(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        page: &PageRequest,
    ) -> Result<Page<Board>, DataError> {
        let rows = base::list(Some(&mut *tx), &self.pool, scope, &base::Filter, page).await?;
        // Without a filter, a page in id order holds every board between its lowest and highest
        // id, so one range read gives the columns of the whole page.
        let ids = rows.items.iter().map(|r| r.id);
        let columns = match (ids.clone().min(), ids.max()) {
            (Some(first), Some(last)) => {
                columns_of_range(Some(tx), &self.pool, scope, first, last).await?
            }
            _ => Vec::new(),
        };
        mapping::page(rows, |row| entity(&row, &columns))
    }
}

impl IRepository for BoardRepository {
    type Scope = ProjectName;
    type Id = BoardId;
    type Entity = Board;
    type Filter = BoardFilter;
}

impl IReadRepository<MariaDb> for BoardRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardId,
    ) -> Result<Option<Board>, DataError> {
        // Without a caller transaction, the board and its columns are read in one read-only
        // transaction, so a board deleted between the two reads is not seen without its columns.
        if let Some(tx) = tx {
            self.get_in(tx, scope, *id).await
        } else {
            let mut ro = self.pool.begin_read_only().await?;
            let board = self.get_in(&mut ro, scope, *id).await?;
            ro.commit().await.map_err(crate::error_map::map_error)?;
            Ok(board)
        }
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &BoardFilter,
        page: &PageRequest,
    ) -> Result<Page<Board>, DataError> {
        // As `get`: one read-only transaction when the caller has none. The page is checked
        // first, so a refused `limit` issues no statement (LA19, R1).
        crate::validation::check_limit(&crate::validation::project::BOARDS, page.limit)?;
        if let Some(tx) = tx {
            self.list_in(tx, scope, page).await
        } else {
            let mut ro = self.pool.begin_read_only().await?;
            let boards = self.list_in(&mut ro, scope, page).await?;
            ro.commit().await.map_err(crate::error_map::map_error)?;
            Ok(boards)
        }
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &BoardFilter,
    ) -> Result<Vec<Board>, DataError> {
        // One statement for the boards and one for their columns, in one snapshot.
        in_snapshot!(tx, self.pool, |tx| {
            let rows = base::list_all(Some(&mut *tx), &self.pool, scope, &base::Filter).await?;
            let columns = columns::list_all(
                Some(tx),
                &self.pool,
                scope,
                &columns::Filter { board: None },
            )
            .await?;
            rows.iter()
                .map(|row| entity(row, &columns))
                .collect::<Result<Vec<_>, _>>()
        })
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &BoardId,
        mode: LockMode,
    ) -> Result<Option<Board>, DataError> {
        self.lock_with_columns(tx, scope, *id, mode, mode).await
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        _filter: &BoardFilter,
        mode: LockMode,
    ) -> Result<Vec<Board>, DataError> {
        self.lock_all_with_columns(tx, scope, mode, mode).await
    }
}

impl ICreateRepository<MariaDb> for BoardRepository {
    type New = NewBoard;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewBoard,
    ) -> Result<BoardId, DataError> {
        let row = base::NewRef {
            name: new.name().as_str(),
        };
        let id = base::create(tx, &self.pool, scope, &row).await?;
        Ok(BoardId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for BoardRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Board,
    ) -> Result<bool, DataError> {
        let row = base::RowRef {
            id: entity.id.get(),
            name: entity.name.as_str(),
        };
        base::update(tx, &self.pool, scope, &row).await
    }
}

impl IDeleteRepository<MariaDb> for BoardRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IBoardRepository<MariaDb> for BoardRepository {
    async fn lock_with_columns(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        id: BoardId,
        board: LockMode,
        columns: LockMode,
    ) -> Result<Option<Board>, DataError> {
        let Some(row) = base::get_locked(tx, project, key(id), board).await? else {
            return Ok(None);
        };
        let filter = columns::Filter {
            board: Some(row.id),
        };
        let columns = columns::list_locked(tx, project, &filter, columns).await?;
        entity(&row, &columns).map(Some)
    }

    async fn lock_all_with_columns(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        boards: LockMode,
        columns: LockMode,
    ) -> Result<Vec<Board>, DataError> {
        let rows = base::list_locked(tx, project, &base::Filter, boards).await?;
        let columns =
            columns::list_locked(tx, project, &columns::Filter { board: None }, columns).await?;
        rows.iter().map(|row| entity(row, &columns)).collect()
    }
}
