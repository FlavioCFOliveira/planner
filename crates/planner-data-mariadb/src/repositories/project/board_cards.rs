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
use planner_data::repositories::{BoardCardFilter, IBoardCardRepository};
use planner_domain::entities::{BoardCard, BoardCardKey};
use planner_domain::ids::{BoardColumnId, ReleaseId, SprintId, WorkItemId};
use planner_domain::values::ProjectName;
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use super::work_items::work_item_id;
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::board_cards as base;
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
        sprint: filter.sprint.map(SprintId::get),
        release: filter.release.map(ReleaseId::get),
    }
}

const fn row(card: &BoardCard) -> base::RowRef {
    base::RowRef {
        column_id: card.column().get(),
        work_item_id: card.wiid().get(),
        position: card.position(),
    }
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
    async fn max_position(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> Result<Option<u32>, DataError> {
        validation::check(
            &validation::project::BOARD_CARDS,
            "column_id",
            Value::Unsigned(u64::from(column.get())),
        )?;
        let db = project_database(project);
        // `ix_board_cards_order`: the last entry of the column's range.
        run!(
            sqlx::query_scalar::<_, Option<u32>>(AssertSqlSafe(format!(
                "SELECT MAX(t.`position`) FROM {db}.`board_cards` AS t WHERE t.`column_id` = ?"
            )))
            .bind(column.get()),
            fetch_one,
            tx,
            self.pool
        )
    }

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
        // `ix_board_cards_order`, as `max_position`; the locking read reads the latest version
        // of the entries it visits, not the transaction's snapshot (L7, [S95]).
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
        mut tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        filter: &BoardCardFilter,
        after: Option<WorkItemId>,
        limit: u16,
    ) -> Result<Page<BoardCard, WorkItemId>, DataError> {
        validation::check_limit(&validation::project::BOARD_CARDS, limit)?;
        let db = project_database(project);
        // The cursor card gives its (position, work_item_id); a card no longer in the column is
        // `NotFound`, which the business layer maps to BOARD_CURSOR_STALE.
        let cursor = match after {
            None => None,
            Some(wiid) => {
                let card = base::get(
                    tx.as_deref_mut(),
                    &self.pool,
                    project,
                    key(BoardCardKey { column, wiid }),
                )
                .await?
                .ok_or(DataError::NotFound)?;
                Some((card.position, card.work_item_id))
            }
        };
        let after_cond = if cursor.is_some() {
            " AND (t.`position` > ? OR (t.`position` = ? AND t.`work_item_id` > ?))"
        } else {
            ""
        };
        // The conditions of `BoardCardFilter`, as in the generated `list` (`_model.jinja`),
        // ANDed with the column of the page.
        let mut query = sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
            "SELECT t.`column_id`, t.`work_item_id`, t.`position` FROM {db}.`board_cards` AS t \
             WHERE t.`column_id` = ? \
             AND (? IS NULL OR t.`column_id` = ?) \
             AND (? IS NULL OR t.`work_item_id` = ?) \
             AND (? IS NULL OR EXISTS (SELECT 1 FROM {db}.`work_items` AS w \
                  WHERE w.`id` = t.`work_item_id` AND w.`sprint_id` = ?)) \
             AND (? IS NULL OR EXISTS (SELECT 1 FROM {db}.`work_items` AS w \
                  WHERE w.`id` = t.`work_item_id` AND w.`release_id` = ?)){after_cond} \
             ORDER BY t.`position` ASC, t.`work_item_id` ASC LIMIT ?"
        )))
        .bind(column.get());
        let f = self::filter(filter);
        query = query
            .bind(f.column)
            .bind(f.column)
            .bind(f.wiid)
            .bind(f.wiid)
            .bind(f.sprint)
            .bind(f.sprint)
            .bind(f.release)
            .bind(f.release);
        if let Some((position, wiid)) = cursor {
            query = query.bind(position).bind(position).bind(wiid);
        }
        let rows = run!(query.bind(limit), fetch_all, tx, self.pool)?;
        let next = if rows.len() == usize::from(limit) {
            rows.last()
                .map(|row| work_item_id(row.work_item_id))
                .transpose()?
        } else {
            None
        };
        Ok(Page {
            items: rows.iter().map(entity).collect::<Result<_, _>>()?,
            next,
        })
    }
}
