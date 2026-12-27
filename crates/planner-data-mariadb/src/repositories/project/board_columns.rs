//! `BoardColumnRepository`: `planner_<project>`.`board_columns` (R C U D).
//!
//! The business layer writes the columns under the X lock on their board, from the values the
//! `Board` methods produce (domain-model.md Board); `get_locked` with [`LockMode::Exclusive`]
//! is the X lock on a column before its cards are appended or renumbered (FR-KBN-021,
//! FR-KBN-015).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{BoardColumnFilter, IBoardColumnRepository};
use planner_domain::entities::{BoardColumn, NewBoardColumn};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, BoardId, TagId};
use planner_domain::values::{ProjectName, WipLimit};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::board_columns as base;
use crate::repositories::base::project_database;
use crate::validation::{self, Value};

const TABLE: &str = "board_columns";

/// The MariaDB `IBoardColumnRepository` (LA2).
#[derive(Debug, Clone)]
pub struct BoardColumnRepository {
    pool: RuntimePool,
}

impl BoardColumnRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The domain column of a stored row (`BoardColumn::restore`, DM4). A `kind` without its
/// `tag_id`, or a `position` that does not match the kind, breaks a row check and is reported as
/// inconsistent.
fn entity(row: &base::Row) -> Result<BoardColumn, DataError> {
    let kind = BoardColumnKind::from_db_str(&row.kind, row.tag_id.map(TagId::new))
        .ok_or_else(|| mapping::inconsistent(TABLE, "kind and tag_id (ck_board_columns_tag)"))?;
    match (kind, row.position) {
        (BoardColumnKind::Tag(_), Some(_))
        | (BoardColumnKind::Open | BoardColumnKind::Closed, None) => Ok(BoardColumn::restore(
            BoardColumnId::new(row.id),
            BoardId::new(row.board_id),
            kind,
            row.position,
            wip_limit(row.wip_limit)?,
        )),
        _ => Err(mapping::inconsistent(
            TABLE,
            "kind and position (ck_board_columns_position)",
        )),
    }
}

/// The WIP limit of a stored `wip_limit` (D33): NULL is no limit; 0 breaks
/// `ck_board_columns_wip` and is reported as inconsistent.
pub(super) fn wip_limit(stored: Option<u16>) -> Result<Option<WipLimit>, DataError> {
    stored
        .map(|limit| {
            WipLimit::new(limit)
                .map_err(|_| mapping::inconsistent(TABLE, "wip_limit (ck_board_columns_wip)"))
        })
        .transpose()
}

const fn key(id: BoardColumnId) -> base::Key {
    base::Key { id: id.get() }
}

fn filter(filter: &BoardColumnFilter) -> base::Filter {
    base::Filter {
        board: filter.board.map(BoardId::get),
    }
}

impl IRepository for BoardColumnRepository {
    type Scope = ProjectName;
    type Id = BoardColumnId;
    type Entity = BoardColumn;
    type Filter = BoardColumnFilter;
}

impl IReadRepository<MariaDb> for BoardColumnRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardColumnId,
    ) -> Result<Option<BoardColumn>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardColumnId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &BoardColumnFilter,
        page: &PageRequest,
    ) -> Result<Page<BoardColumn>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &BoardColumnFilter,
    ) -> Result<Vec<BoardColumn>, DataError> {
        base::list_all(tx, &self.pool, scope, &self::filter(filter))
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &BoardColumnId,
        mode: LockMode,
    ) -> Result<Option<BoardColumn>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &BoardColumnFilter,
        mode: LockMode,
    ) -> Result<Vec<BoardColumn>, DataError> {
        base::list_locked(tx, scope, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for BoardColumnRepository {
    type New = NewBoardColumn;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewBoardColumn,
    ) -> Result<BoardColumnId, DataError> {
        let row = base::NewRef {
            board_id: new.board().get(),
            kind: new.kind().as_db_str(),
            tag_id: new.kind().tag_id().map(TagId::get),
            position: new.position(),
            // A new column has no WIP limit (FR-KBN-036; domain-model.md NewBoardColumn).
            wip_limit: None,
        };
        let id = base::create(tx, &self.pool, scope, &row).await?;
        Ok(BoardColumnId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for BoardColumnRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &BoardColumn,
    ) -> Result<bool, DataError> {
        let row = base::RowRef {
            id: entity.id.get(),
            board_id: entity.board().get(),
            kind: entity.kind.as_db_str(),
            tag_id: entity.kind.tag_id().map(TagId::get),
            position: entity.position(),
            wip_limit: entity.wip_limit().map(WipLimit::get),
        };
        base::update(tx, &self.pool, scope, &row).await
    }
}

impl IDeleteRepository<MariaDb> for BoardColumnRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardColumnId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IBoardColumnRepository<MariaDb> for BoardColumnRepository {
    async fn list_columns_of_tag(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> Result<Vec<(BoardId, BoardColumnId)>, DataError> {
        validation::check(
            &validation::project::BOARD_COLUMNS,
            "tag_id",
            Value::Unsigned(u64::from(tag.get())),
        )?;
        let db = project_database(project);
        // `ix_board_columns_tag` (tag_id), whose entries follow the primary key.
        let rows: Vec<(u16, u16)> = run!(
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT t.`board_id`, t.`id` FROM {db}.`board_columns` AS t \
                 WHERE t.`tag_id` = ? ORDER BY t.`id` ASC"
            )))
            .bind(tag.get()),
            fetch_all,
            tx,
            self.pool
        )?;
        Ok(rows
            .into_iter()
            .map(|(board, column)| (BoardId::new(board), BoardColumnId::new(column)))
            .collect())
    }
}
