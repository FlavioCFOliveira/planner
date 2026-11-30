//! `BoardRepository`: `planner_<project>`.`boards` (R C U D).
//!
//! A `Board` is read with its columns (`board_columns`) and written as its `boards` row only;
//! the business layer writes the columns through `BoardColumnRepository` (layered-architecture.md
//! Repository catalogue). A locking read locks the columns with the board's lock mode, after the
//! board (L3: `boards` before `board_columns`), so the columns are the latest committed ones.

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
use crate::repositories::base::project_database;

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
            ("tag", Some(tag), Some(position)) => tags.push((id, TagId::new(tag), position)),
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
            "SELECT t.`id`, t.`board_id`, t.`kind`, t.`tag_id`, t.`position` \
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

impl IRepository for BoardRepository {
    type Scope = ProjectName;
    type Id = BoardId;
    type Entity = Board;
    type Filter = BoardFilter;
}

impl IReadRepository<MariaDb> for BoardRepository {
    async fn get(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardId,
    ) -> Result<Option<Board>, DataError> {
        let Some(row) = base::get(tx.as_deref_mut(), &self.pool, scope, key(*id)).await? else {
            return Ok(None);
        };
        let columns = columns_of_range(tx, &self.pool, scope, row.id, row.id).await?;
        entity(&row, &columns).map(Some)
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
        mut tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        _filter: &BoardFilter,
        page: &PageRequest<BoardId>,
    ) -> Result<Page<Board, BoardId>, DataError> {
        let request = mapping::page_request(page, |id| key(*id));
        let rows = base::list(
            tx.as_deref_mut(),
            &self.pool,
            scope,
            &base::Filter,
            &request,
        )
        .await?;
        // Without a filter, a keyset page holds every board between its first and last id, so
        // one range read gives the columns of the whole page.
        let ids = rows.items.iter().map(|r| r.id);
        let columns = match (ids.clone().min(), ids.max()) {
            (Some(first), Some(last)) => {
                columns_of_range(tx, &self.pool, scope, first, last).await?
            }
            _ => Vec::new(),
        };
        mapping::page(
            rows,
            |row| entity(&row, &columns),
            |k| Ok(BoardId::new(k.id)),
        )
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &BoardId,
        mode: LockMode,
    ) -> Result<Option<Board>, DataError> {
        let Some(row) = base::get_locked(tx, scope, key(*id), mode).await? else {
            return Ok(None);
        };
        let filter = columns::Filter {
            board: Some(row.id),
        };
        let columns = columns::list_locked(tx, scope, &filter, mode).await?;
        entity(&row, &columns).map(Some)
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        _filter: &BoardFilter,
        mode: LockMode,
    ) -> Result<Vec<Board>, DataError> {
        let rows = base::list_locked(tx, scope, &base::Filter, mode).await?;
        let columns =
            columns::list_locked(tx, scope, &columns::Filter { board: None }, mode).await?;
        rows.iter().map(|row| entity(row, &columns)).collect()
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

impl IBoardRepository<MariaDb> for BoardRepository {}
