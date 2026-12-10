//! `BoardCardRepository`: `planner_<project>`.`board_cards` (R C U D), its card-order methods
//! and the column pages of web-api.md (Board column pages).
//!
//! Cards are ordered by `(position, work_item_id)` (FR-KBN-015), read through
//! `ix_board_cards_order` (`column_id`, `position`), whose entries also carry the primary key. The
//! business layer computes positions under the X lock on the column and refuses an exhausted
//! one (`KBN_POSITION_EXHAUSTED`); the repository only range-checks them (LA19, LA22).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::query::WorkItemQuery;
use planner_data::repositories::{BoardCardFilter, IBoardCardRepository};
use planner_domain::entities::{BoardCard, BoardCardKey, WorkItem};
use planner_domain::ids::{BoardColumnId, WorkItemId};
use planner_domain::values::ProjectName;
use sqlx::AssertSqlSafe;
use sqlx::mysql::MySqlRow;

use super::mapping::{self, Tx, run};
use super::work_item_query::{self, bind_all};
use super::work_items::{self, work_item_id};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::board_cards as base;
use crate::repositories::base::project::work_items as wi_base;
use crate::repositories::base::project_database;
use crate::validation::{self, RULE_RANGE, Value};

/// Rows per multi-row statement of `append` and `renumber`: 3 parameters per row stay far
/// below the 65,535 placeholders of one prepared statement.
const CHUNK: usize = 1_000;

/// The MariaDB `IBoardCardRepository` (LA2).
#[derive(Debug, Clone)]
pub struct BoardCardRepository {
    pool: RuntimePool,
}

impl BoardCardRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<BoardCard, DataError> {
    Ok(BoardCard::restore(
        BoardColumnId::new(row.column_id),
        work_item_id(row.work_item_id)?,
        row.position,
    ))
}

const fn key(key: BoardCardKey) -> base::Key {
    base::Key {
        column_id: key.column.get(),
        work_item_id: key.wiid.get(),
    }
}

fn domain_key(key: base::Key) -> Result<BoardCardKey, DataError> {
    Ok(BoardCardKey {
        column: BoardColumnId::new(key.column_id),
        wiid: work_item_id(key.work_item_id)?,
    })
}

fn filter(filter: &BoardCardFilter) -> base::Filter {
    base::Filter {
        column: filter.column.map(BoardColumnId::get),
        wiid: filter.wiid.map(WorkItemId::get),
    }
}

const fn row(card: &BoardCard) -> base::RowRef {
    base::RowRef {
        column_id: card.column().get(),
        work_item_id: card.wiid().get(),
        position: card.position(),
    }
}

/// Checks a column id parameter against `board_cards.column_id` (R7, LA19).
fn check_column(column: BoardColumnId) -> Result<(), DataError> {
    validation::check(
        &validation::project::BOARD_CARDS,
        "column_id",
        Value::Unsigned(u64::from(column.get())),
    )
}

/// The `InvalidInput` of a card position beyond `INT UNSIGNED` (LA19).
fn position_out_of_range() -> DataError {
    DataError::InvalidInput {
        table: validation::project::BOARD_CARDS.table,
        column: "position",
        rule: RULE_RANGE,
    }
}

/// The rows of `wiids` in `column` at `first`, `first + 1`, …, each validated (R7).
fn positioned(
    column: BoardColumnId,
    first: u32,
    wiids: &[WorkItemId],
) -> Result<Vec<base::RowRef>, DataError> {
    wiids
        .iter()
        .enumerate()
        .map(|(offset, wiid)| {
            let position = u32::try_from(offset)
                .ok()
                .and_then(|offset| first.checked_add(offset))
                .ok_or_else(position_out_of_range)?;
            let row = base::RowRef {
                column_id: column.get(),
                work_item_id: wiid.get(),
                position,
            };
            row.validate()?;
            Ok(row)
        })
        .collect()
}

impl IRepository for BoardCardRepository {
    type Scope = ProjectName;
    type Id = BoardCardKey;
    type Entity = BoardCard;
    type Filter = BoardCardFilter;
}

impl IReadRepository<MariaDb> for BoardCardRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardCardKey,
    ) -> Result<Option<BoardCard>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardCardKey,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &BoardCardFilter,
        page: &PageRequest<BoardCardKey>,
    ) -> Result<Page<BoardCard, BoardCardKey>, DataError> {
        let page = mapping::page_request(page, |k| key(*k));
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), &page).await?;
        mapping::page(rows, |row| entity(&row), domain_key)
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &BoardCardKey,
        mode: LockMode,
    ) -> Result<Option<BoardCard>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &BoardCardFilter,
        mode: LockMode,
    ) -> Result<Vec<BoardCard>, DataError> {
        base::list_locked(tx, scope, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for BoardCardRepository {
    type New = BoardCard;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &BoardCard,
    ) -> Result<BoardCardKey, DataError> {
        base::create(tx, &self.pool, scope, &row(new)).await?;
        Ok(new.key())
    }
}

impl IUpdateRepository<MariaDb> for BoardCardRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &BoardCard,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for BoardCardRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardCardKey,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl IBoardCardRepository<MariaDb> for BoardCardRepository {
    async fn lock_max_position(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        mode: LockMode,
    ) -> Result<Option<u32>, DataError> {
        validation::check(
            &validation::project::BOARD_CARDS,
            "column_id",
            Value::Unsigned(u64::from(column.get())),
        )?;
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // `ix_board_cards_order`: the last entry of the column's range. The locking read reads
        // the latest version of the entries it visits, not the transaction's snapshot (L7,
        // [S95]).
        sqlx::query_scalar::<_, Option<u32>>(AssertSqlSafe(format!(
            "SELECT MAX(t.`position`) FROM {db}.`board_cards` AS t WHERE t.`column_id` = ? {lock}"
        )))
        .bind(column.get())
        .fetch_one(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)
    }

    async fn append(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        first_position: u32,
        wiids: &[WorkItemId],
    ) -> Result<(), DataError> {
        // Every row is checked before the first statement (R7).
        let rows = positioned(column, first_position, wiids)?;
        let db = project_database(project);
        for chunk in rows.chunks(CHUNK) {
            let values = vec!["(?, ?, ?)"; chunk.len()].join(", ");
            let mut query = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO {db}.`board_cards` (`column_id`, `work_item_id`, `position`) \
                 VALUES {values}"
            )));
            for row in chunk {
                query = query
                    .bind(row.column_id)
                    .bind(row.work_item_id)
                    .bind(row.position);
            }
            run!(query, execute, tx.as_deref_mut(), self.pool)?;
        }
        Ok(())
    }

    async fn renumber(
        &self,
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        wiids: &[WorkItemId],
    ) -> Result<(), DataError> {
        let rows = positioned(column, 1, wiids)?;
        let db = project_database(project);
        // Positions are not unique, so the chunks may run in any order.
        for chunk in rows.chunks(CHUNK) {
            let cases = vec!["WHEN ? THEN ?"; chunk.len()].join(" ");
            let ids = vec!["?"; chunk.len()].join(", ");
            let mut query = sqlx::query(AssertSqlSafe(format!(
                "UPDATE {db}.`board_cards` SET `position` = CASE `work_item_id` {cases} END \
                 WHERE `column_id` = ? AND `work_item_id` IN ({ids})"
            )));
            for row in chunk {
                query = query.bind(row.work_item_id).bind(row.position);
            }
            query = query.bind(column.get());
            for row in chunk {
                query = query.bind(row.work_item_id);
            }
            run!(query, execute, tx.as_deref_mut(), self.pool)?;
        }
        Ok(())
    }

    async fn page_after(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        query: &WorkItemQuery,
        after: Option<WorkItemId>,
        limit: u16,
    ) -> Result<Page<(BoardCard, WorkItem), WorkItemId>, DataError> {
        validation::check_limit(&validation::project::BOARD_CARDS, limit)?;
        check_column(column)?;
        let db = project_database(project);
        let conditions = work_item_query::render(query, &db)?;
        // One statement per page (business-outputs.md Board read, card page read): the cards
        // in card order joined with their Work Items (one primary-key lookup each), under the
        // Work Item query (layered-architecture.md Work Item query). The column names of
        // `board_cards` and `work_items` do not collide, so one row decodes as both rows.
        let select = format!(
            "t.`column_id`, t.`work_item_id`, t.`position`, {}",
            work_items::COLUMNS
        );
        let rows = match after {
            None => {
                let statement = sqlx::query(AssertSqlSafe(format!(
                    "SELECT {select} FROM {db}.`board_cards` AS t \
                     JOIN {db}.`work_items` AS w ON w.`id` = t.`work_item_id` \
                     WHERE t.`column_id` = ?{} \
                     ORDER BY t.`position` ASC, t.`work_item_id` ASC LIMIT ?",
                    conditions.sql
                )))
                .bind(column.get());
                let statement = bind_all!(statement, &conditions.binds).bind(limit);
                run!(statement, fetch_all, tx, self.pool)?
            }
            Some(wiid) => {
                // The cursor card is the derived table `c`, looked up without the query
                // (web-api.md Board column pages): a stale cursor (the card no longer in the
                // column) gives no row at all, and an existing cursor with no following card
                // gives one row of NULL card columns, so the page needs no second statement.
                let statement = sqlx::query(AssertSqlSafe(format!(
                    "SELECT {select} FROM (SELECT b.`position` AS cp, b.`work_item_id` AS cw \
                       FROM {db}.`board_cards` AS b WHERE b.`column_id` = ? AND b.`work_item_id` = ?) AS c \
                     LEFT JOIN ({db}.`board_cards` AS t \
                       JOIN {db}.`work_items` AS w ON w.`id` = t.`work_item_id`) \
                     ON t.`column_id` = ?{} \
                       AND (t.`position` > c.cp OR (t.`position` = c.cp AND t.`work_item_id` > c.cw)) \
                     ORDER BY t.`position` ASC, t.`work_item_id` ASC LIMIT ?",
                    conditions.sql
                )))
                .bind(column.get())
                .bind(wiid.get())
                .bind(column.get());
                let statement = bind_all!(statement, &conditions.binds).bind(limit);
                let rows = run!(statement, fetch_all, tx, self.pool)?;
                if rows.is_empty() {
                    return Err(DataError::NotFound);
                }
                rows
            }
        };
        let mut items = Vec::with_capacity(rows.len());
        for row in &rows {
            let present: Option<u16> =
                sqlx::Row::try_get(row, "column_id").map_err(crate::error_map::map_error)?;
            if present.is_none() {
                // The NULL row of a cursor without following cards.
                continue;
            }
            let card = <base::Row as sqlx::FromRow<'_, MySqlRow>>::from_row(row)
                .map_err(crate::error_map::map_error)?;
            let item = <wi_base::Row as sqlx::FromRow<'_, MySqlRow>>::from_row(row)
                .map_err(crate::error_map::map_error)?;
            items.push((entity(&card)?, work_items::entity(&item)?));
        }
        let next = if items.len() == usize::from(limit) {
            items.last().map(|(card, _)| card.wiid())
        } else {
            None
        };
        Ok(Page { items, next })
    }

    async fn count_by_column(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        columns: &[BoardColumnId],
        query: Option<&WorkItemQuery>,
    ) -> Result<Vec<(BoardColumnId, u32)>, DataError> {
        if columns.is_empty() {
            return Ok(Vec::new());
        }
        for column in columns {
            check_column(*column)?;
        }
        let db = project_database(project);
        let marks = work_items::marks(columns.len());
        // `ix_board_cards_order` (column_id, …): one range per column; with a query, each card
        // joined to its Work Item by primary key (web-api.md Index coverage).
        let (join, conditions) = match query {
            Some(query) => (
                format!(" JOIN {db}.`work_items` AS w ON w.`id` = t.`work_item_id`"),
                work_item_query::render(query, &db)?,
            ),
            None => (String::new(), work_item_query::Rendered::default()),
        };
        let mut statement = sqlx::query_as::<_, (u16, u64)>(AssertSqlSafe(format!(
            "SELECT t.`column_id`, CAST(COUNT(*) AS UNSIGNED) FROM {db}.`board_cards` AS t{join} \
             WHERE t.`column_id` IN ({marks}){} GROUP BY t.`column_id` ORDER BY t.`column_id`",
            conditions.sql
        )));
        for column in columns {
            statement = statement.bind(column.get());
        }
        let statement = bind_all!(statement, &conditions.binds);
        let rows = run!(statement, fetch_all, tx, self.pool)?;
        rows.into_iter()
            .map(|(column, count)| Ok((BoardColumnId::new(column), work_items::count(count)?)))
            .collect()
    }

    async fn lock_columns_of_work_item(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        wiid: WorkItemId,
        columns: &[BoardColumnId],
        mode: LockMode,
    ) -> Result<Vec<BoardColumnId>, DataError> {
        validation::check(
            &validation::project::BOARD_CARDS,
            "work_item_id",
            Value::Unsigned(u64::from(wiid.get())),
        )?;
        if columns.is_empty() {
            return Ok(Vec::new());
        }
        let db = project_database(project);
        let lock = mapping::lock_clause(mode);
        // `ix_board_cards_work_item` (work_item_id): one row per column holding the card, the
        // board's columns kept (FR-KBN-029).
        let marks = vec!["?"; columns.len()].join(", ");
        let mut query = sqlx::query_scalar::<_, u16>(AssertSqlSafe(format!(
            "SELECT t.`column_id` FROM {db}.`board_cards` AS t \
             WHERE t.`work_item_id` = ? AND t.`column_id` IN ({marks}) \
             ORDER BY t.`column_id` ASC {lock}"
        )))
        .bind(wiid.get());
        for column in columns {
            query = query.bind(column.get());
        }
        let found = query
            .fetch_all(&mut **tx)
            .await
            .map_err(crate::error_map::map_error)?;
        Ok(found.into_iter().map(BoardColumnId::new).collect())
    }
}
