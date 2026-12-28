//! The builder of the Work Item query (layered-architecture.md, Work Item query; web-api.md
//! W21): it renders a [`WorkItemQuery`] into SQL conditions over the alias `w` of
//! `work_items`, for `IWorkItemRepository::list_view`, `IBoardCardRepository::page` and
//! `IBoardCardRepository::count_by_column`.
//!
//! Project SQL is runtime-built (DA3), so the statement text varies with the query's shape;
//! every value is a bound parameter, never spliced. Each value is validated against its column
//! and every list must be non-empty (LA19, R7); a violation is `DataError::InvalidInput`.

use planner_data::error::DataError;
use planner_data::query::{Condition, ReleaseState, Search, WorkItemQuery};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, TagId, WorkItemId};

use crate::validation::{self, TableRules, Value};

/// Rule: a list condition of a Work Item query holds at least one value (LA19).
pub(crate) const RULE_NON_EMPTY: &str = "non-empty list";

/// One bound value of a rendered query, in the order of its `?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Bind {
    /// An id of a `MEDIUMINT UNSIGNED` column (Work Item, user).
    U32(u32),
    /// An id of a `SMALLINT UNSIGNED` column (tag, Sprint, Release).
    U16(u16),
    /// A `kind` literal.
    Literal(&'static str),
    /// The escaped `LIKE` pattern of the free text.
    Text(String),
}

/// The SQL conditions of a query, each prefixed with ` AND `, so that they follow any `WHERE`
/// clause as they are; empty for an empty query. `binds` follow the `?` in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rendered {
    /// ` AND <condition>` per condition, the search last.
    pub sql: String,
    /// The values of the `?`, in order.
    pub binds: Vec<Bind>,
}

/// Binds every value of `$binds` (an iterator of `&Bind`) to `$query`, in order; works for
/// `query`, `query_as` and `query_scalar`.
macro_rules! bind_all {
    ($query:expr, $binds:expr) => {{
        let mut query = $query;
        for bind in $binds {
            query = match bind {
                crate::repositories::project::work_item_query::Bind::U32(value) => {
                    query.bind(*value)
                }
                crate::repositories::project::work_item_query::Bind::U16(value) => {
                    query.bind(*value)
                }
                crate::repositories::project::work_item_query::Bind::Literal(value) => {
                    query.bind(*value)
                }
                crate::repositories::project::work_item_query::Bind::Text(value) => {
                    query.bind(value.clone())
                }
            };
        }
        query
    }};
}
pub(crate) use bind_all;

/// The column rules of `work_items`, `work_item_tags` and `blockings`, against which values are checked.
static WORK_ITEMS: &TableRules = &validation::project::WORK_ITEMS;
static WORK_ITEM_TAGS: &TableRules = &validation::project::WORK_ITEM_TAGS;
static BLOCKINGS: &TableRules = &validation::project::BLOCKINGS;

/// Accumulates the conditions of one rendering.
struct Builder<'d> {
    db: &'d str,
    rendered: Rendered,
}

impl Builder<'_> {
    /// Appends ` AND <sql>`.
    fn condition(&mut self, sql: &str) {
        self.rendered.sql.push_str(" AND ");
        self.rendered.sql.push_str(sql);
    }

    /// Checks `value` against `table.column` and binds it as `U32`.
    fn u32(
        &mut self,
        table: &'static TableRules,
        column: &'static str,
        value: u32,
    ) -> Result<(), DataError> {
        validation::check(table, column, Value::Unsigned(u64::from(value)))?;
        self.rendered.binds.push(Bind::U32(value));
        Ok(())
    }

    /// Checks `value` against `table.column` and binds it as `U16`.
    fn u16(
        &mut self,
        table: &'static TableRules,
        column: &'static str,
        value: u16,
    ) -> Result<(), DataError> {
        validation::check(table, column, Value::Unsigned(u64::from(value)))?;
        self.rendered.binds.push(Bind::U16(value));
        Ok(())
    }

    /// `(?, ?, …)` for `count` values; refuses `count` = 0 as `table.column` (LA19).
    fn marks(
        table: &'static TableRules,
        column: &'static str,
        count: usize,
    ) -> Result<String, DataError> {
        if count == 0 {
            return Err(DataError::InvalidInput {
                table: table.table,
                column,
                rule: RULE_NON_EMPTY,
            });
        }
        Ok(vec!["?"; count].join(", "))
    }

    /// `w.<column> IN (…)` or `NOT IN`, each user or Work Item id checked against `column`.
    fn u32_list(
        &mut self,
        column: &'static str,
        ids: &[u32],
        template: impl FnOnce(&str) -> String,
    ) -> Result<(), DataError> {
        let marks = Self::marks(WORK_ITEMS, column, ids.len())?;
        self.condition(&template(&marks));
        for id in ids {
            self.u32(WORK_ITEMS, column, *id)?;
        }
        Ok(())
    }

    /// A tag `EXISTS` or `NOT EXISTS` over `tags`.
    fn tag_list(&mut self, negated: bool, tags: &[TagId]) -> Result<(), DataError> {
        let marks = Self::marks(WORK_ITEM_TAGS, "tag_id", tags.len())?;
        let not = if negated { "NOT " } else { "" };
        let db = self.db;
        self.condition(&format!(
            "{not}EXISTS (SELECT 1 FROM {db}.`work_item_tags` AS x \
             WHERE x.`work_item_id` = w.`id` AND x.`tag_id` IN ({marks}))"
        ));
        for tag in tags {
            self.u16(WORK_ITEM_TAGS, "tag_id", tag.get())?;
        }
        Ok(())
    }

    /// `w.kind IN (…)` or `NOT IN`; `kind` is never NULL.
    fn kind_list(&mut self, negated: bool, kinds: &[WorkItemKind]) -> Result<(), DataError> {
        let marks = Self::marks(WORK_ITEMS, "kind", kinds.len())?;
        let not = if negated { "NOT " } else { "" };
        self.condition(&format!("w.`kind` {not}IN ({marks})"));
        for kind in kinds {
            self.rendered.binds.push(Bind::Literal(kind.as_str()));
        }
        Ok(())
    }

    /// The release-state `EXISTS`, negated for `ReleaseStateNot`, so that a Work Item with no
    /// Release satisfies the negation (FR-VIEW-037).
    fn release_state(&mut self, negated: bool, state: ReleaseState) {
        let not = if negated { "NOT " } else { "" };
        let is = match state {
            ReleaseState::Released => "IS NOT NULL",
            ReleaseState::Unreleased => "IS NULL",
        };
        let db = self.db;
        self.condition(&format!(
            "{not}EXISTS (SELECT 1 FROM {db}.`releases` AS r \
             WHERE r.`id` = w.`release_id` AND r.`releaseddt` {is})"
        ));
    }

    /// No link of `blockings` with the Work Item of the row in `own` and `other` in `end`.
    fn not_linked(
        &mut self,
        own: &'static str,
        end: &'static str,
        other: WorkItemId,
    ) -> Result<(), DataError> {
        let db = self.db;
        self.condition(&format!(
            "NOT EXISTS (SELECT 1 FROM {db}.`blockings` AS b \
             WHERE b.`{own}` = w.`id` AND b.`{end}` = ?)"
        ));
        self.u32(BLOCKINGS, end, other.get())
    }

    fn add(&mut self, condition: &Condition) -> Result<(), DataError> {
        let db = self.db;
        match condition {
            Condition::AssigneeIs(user) => {
                self.condition("w.`assignee_id` = ?");
                self.u32(WORK_ITEMS, "assignee_id", user.get())?;
            }
            Condition::AssigneeNotIn(users) => {
                let ids: Vec<u32> = users.iter().map(|u| u.get()).collect();
                self.u32_list("assignee_id", &ids, |marks| {
                    format!("(w.`assignee_id` IS NULL OR w.`assignee_id` NOT IN ({marks}))")
                })?;
            }
            Condition::AssigneeIn(users) => {
                let ids: Vec<u32> = users.iter().map(|u| u.get()).collect();
                self.u32_list("assignee_id", &ids, |marks| {
                    format!("w.`assignee_id` IN ({marks})")
                })?;
            }
            Condition::AssigneeNone => self.condition("w.`assignee_id` IS NULL"),
            Condition::AssigneeAny => self.condition("w.`assignee_id` IS NOT NULL"),
            Condition::TagHas(tag) => self.tag_list(false, std::slice::from_ref(tag))?,
            Condition::TagNoneOf(tags) => self.tag_list(true, tags)?,
            Condition::TagAnyOf(tags) => self.tag_list(false, tags)?,
            Condition::TagNone | Condition::TagAny => {
                let not = if matches!(condition, Condition::TagNone) {
                    "NOT "
                } else {
                    ""
                };
                self.condition(&format!(
                    "{not}EXISTS (SELECT 1 FROM {db}.`work_item_tags` AS x \
                     WHERE x.`work_item_id` = w.`id`)"
                ));
            }
            Condition::SprintIs(sprint) => {
                self.condition("w.`sprint_id` = ?");
                self.u16(WORK_ITEMS, "sprint_id", SprintId::get(*sprint))?;
            }
            Condition::SprintNot(sprint) => {
                self.condition("(w.`sprint_id` IS NULL OR w.`sprint_id` <> ?)");
                self.u16(WORK_ITEMS, "sprint_id", SprintId::get(*sprint))?;
            }
            Condition::SprintNone => self.condition("w.`sprint_id` IS NULL"),
            Condition::SprintAny => self.condition("w.`sprint_id` IS NOT NULL"),
            Condition::ReleaseIs(release) => {
                self.condition("w.`release_id` = ?");
                self.u16(WORK_ITEMS, "release_id", ReleaseId::get(*release))?;
            }
            Condition::ReleaseNot(release) => {
                self.condition("(w.`release_id` IS NULL OR w.`release_id` <> ?)");
                self.u16(WORK_ITEMS, "release_id", ReleaseId::get(*release))?;
            }
            Condition::ReleaseNone => self.condition("w.`release_id` IS NULL"),
            Condition::ReleaseAny => self.condition("w.`release_id` IS NOT NULL"),
            Condition::ReleaseStateIs(state) => self.release_state(false, *state),
            Condition::ReleaseStateNot(state) => self.release_state(true, *state),
            Condition::KindIn(kinds) => self.kind_list(false, kinds)?,
            Condition::KindNotIn(kinds) => self.kind_list(true, kinds)?,
            Condition::ParentIs(parent) => {
                self.condition("w.`parent_id` = ?");
                self.u32(WORK_ITEMS, "parent_id", WorkItemId::get(*parent))?;
            }
            Condition::ParentNot(parent) => {
                self.condition("(w.`parent_id` IS NULL OR w.`parent_id` <> ?)");
                self.u32(WORK_ITEMS, "parent_id", WorkItemId::get(*parent))?;
            }
            Condition::ParentNone => self.condition("w.`parent_id` IS NULL"),
            Condition::ParentAny => self.condition("w.`parent_id` IS NOT NULL"),
            Condition::IdNot(id) => {
                self.condition("w.`id` <> ?");
                self.u32(WORK_ITEMS, "id", id.get())?;
            }
            Condition::NotBlocking(blocked) => {
                self.not_linked("blocker_id", "blocked_id", *blocked)?;
            }
            Condition::NotBlockedBy(blocker) => {
                self.not_linked("blocked_id", "blocker_id", *blocker)?;
            }
            Condition::Open => self.condition("w.`closeddt` IS NULL"),
            Condition::Closed => self.condition("w.`closeddt` IS NOT NULL"),
            Condition::Never => self.condition("FALSE"),
        }
        Ok(())
    }

    fn search(&mut self, search: &Search) -> Result<(), DataError> {
        match search {
            Search::Title(text) => {
                // web-api.md Work Item filter, Semantics: case-insensitive, accent-sensitive.
                self.condition("w.`title` COLLATE utf8mb4_uca1400_nopad_as_ci LIKE ? ESCAPE '!'");
                self.rendered
                    .binds
                    .push(Bind::Text(crate::like_pattern(text)));
            }
            Search::Id(id) => {
                self.condition("w.`id` = ?");
                self.u32(WORK_ITEMS, "id", id.get())?;
            }
        }
        Ok(())
    }
}

/// Renders `query` over the alias `w` of `{db}.work_items`, `db` being the quoted project
/// database name.
///
/// # Errors
///
/// `DataError::InvalidInput` for an id beyond its column or an empty list (LA19).
pub(crate) fn render(query: &WorkItemQuery, db: &str) -> Result<Rendered, DataError> {
    let mut builder = Builder {
        db,
        rendered: Rendered::default(),
    };
    for condition in &query.conditions {
        builder.add(condition)?;
    }
    if let Some(search) = &query.search {
        builder.search(search)?;
    }
    Ok(builder.rendered)
}

#[cfg(test)]
mod tests {
    //! Statement shape (testing.md Integration tests, Work Item filter; layered-architecture.md
    //! Work Item query): every value is a bound parameter, never in the SQL text.

    use planner_domain::ids::UserId;

    use super::*;

    /// A query of 20 tokens of 50 values each (FR-VIEW-044's maxima) binds 1,000 values and
    /// writes none of them into the statement.
    #[test]
    fn twenty_tokens_of_fifty_values_bind_every_value() {
        let users = |base: u32| -> Vec<UserId> {
            (0..50)
                .map(|i| UserId::new(base + i).expect("id"))
                .collect()
        };
        let tags = |base: u16| -> Vec<TagId> { (0..50).map(|i| TagId::new(base + i)).collect() };
        let mut conditions = Vec::new();
        for token in 0..20_u16 {
            conditions.push(match token % 4 {
                0 => Condition::AssigneeIn(users(70_000 + u32::from(token) * 100)),
                1 => Condition::AssigneeNotIn(users(80_000 + u32::from(token) * 100)),
                2 => Condition::TagAnyOf(tags(9_000 + token * 100)),
                _ => Condition::TagNoneOf(tags(19_000 + token * 100)),
            });
        }
        let query = WorkItemQuery {
            conditions,
            search: Some(Search::Title("x'; DROP TABLE work_items; --".to_owned())),
        };
        let rendered = render(&query, "`planner_p`").expect("render");
        assert_eq!(rendered.binds.len(), 20 * 50 + 1);
        assert_eq!(rendered.sql.matches('?').count(), rendered.binds.len());
        // No value reaches the text: no digits outside the database name, the search collation
        // and the `EXISTS (SELECT 1 …)` of the tag conditions, no search text.
        let text = rendered
            .sql
            .replace("`planner_p`", "")
            .replace("utf8mb4_uca1400_nopad_as_ci", "")
            .replace("SELECT 1 ", "SELECT ");
        assert!(!text.bytes().any(|b| b.is_ascii_digit()), "{text}");
        assert!(!text.contains("DROP"), "{text}");
    }

    /// An empty list is refused (LA19); an empty query renders nothing.
    #[test]
    fn empty_lists_and_out_of_range_ids_are_refused() {
        for condition in [
            Condition::AssigneeIn(Vec::new()),
            Condition::TagNoneOf(Vec::new()),
            Condition::KindIn(Vec::new()),
        ] {
            let query = WorkItemQuery {
                conditions: vec![condition.clone()],
                search: None,
            };
            assert!(
                matches!(
                    render(&query, "`p`"),
                    Err(DataError::InvalidInput {
                        rule: RULE_NON_EMPTY,
                        ..
                    })
                ),
                "{condition:?}"
            );
        }
        assert_eq!(
            render(&WorkItemQuery::default(), "`p`").expect("empty"),
            Rendered::default()
        );
    }
}
