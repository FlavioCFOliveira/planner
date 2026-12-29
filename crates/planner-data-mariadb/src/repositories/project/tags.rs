//! `TagRepository`: `planner_<project>`.`tags` (R C U D).
//!
//! A simple tag has no value: the domain's `None` is stored as `''` (`value` is `NOT NULL
//! DEFAULT ''`, so that `uq_tags_name_value` also holds for simple tags) and read back as
//! `None`. `color` is the 24-bit RGB value in `MEDIUMINT UNSIGNED`.

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{ITagRepository, TagCounts, TagFilter};
use planner_domain::entities::{NewTag, Tag};
use planner_domain::enums::TagType;
use planner_domain::ids::TagId;
use planner_domain::values::{Color, LongText, ProjectName, TagName, TagValue};
use sqlx::AssertSqlSafe;

use super::mapping::{self, Tx, run};
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::tags as base;
use crate::repositories::base::{name_pattern, project_database, total};
use crate::validation::{self, Value};

/// The stored `value` of a simple tag.
const NO_VALUE: &str = "";

/// The MariaDB `ITagRepository` (LA2).
#[derive(Debug, Clone)]
pub struct TagRepository {
    pool: RuntimePool,
}

impl TagRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

/// The tag stored in `row` (LA8, DM4).
pub(super) fn entity(row: &base::Row) -> Result<Tag, DataError> {
    let value = if row.value == NO_VALUE {
        None
    } else {
        Some(TagValue::new(&row.value).map_err(mapping::corrupt)?)
    };
    Ok(Tag {
        id: TagId::new(row.id),
        name: TagName::new(&row.name).map_err(mapping::corrupt)?,
        value,
        color: row
            .color
            .map(Color::from_rgb)
            .transpose()
            .map_err(mapping::corrupt)?,
        desc: row
            .description
            .as_deref()
            .map(LongText::new)
            .transpose()
            .map_err(mapping::corrupt)?,
    })
}

/// The stored `value` of `value`.
fn stored_value(value: Option<&TagValue>) -> &str {
    value.map_or(NO_VALUE, TagValue::as_str)
}

const fn key(id: TagId) -> base::Key {
    base::Key { id: id.get() }
}

fn row(tag: &Tag) -> base::RowRef<'_> {
    base::RowRef {
        id: tag.id.get(),
        name: tag.name.as_str(),
        value: stored_value(tag.value.as_ref()),
        color: tag.color.map(Color::rgb),
        description: tag.desc.as_ref().map(LongText::as_str),
    }
}

fn new_row(new: &NewTag) -> base::NewRef<'_> {
    base::NewRef {
        name: new.name().as_str(),
        value: stored_value(new.value()),
        color: new.color().map(Color::rgb),
        description: new.desc().map(LongText::as_str),
    }
}

/// The base filter of `filter`, `pattern` being the pattern of its search.
fn filter<'a>(filter: &TagFilter, pattern: Option<&'a str>) -> base::Filter<'a> {
    base::Filter {
        simple: filter
            .tag_type
            .is_some_and(|tag_type| !tag_type.has_value()),
        scoped: filter.tag_type.is_some_and(TagType::has_value),
        id: match filter.search {
            Some(NameSearch::Id(id)) => Some(id.get()),
            _ => None,
        },
        written: pattern,
        nothing: matches!(filter.search, Some(NameSearch::Nothing)),
    }
}

impl IRepository for TagRepository {
    type Scope = ProjectName;
    type Id = TagId;
    type Entity = Tag;
    type Filter = TagFilter;
}

impl IReadRepository<MariaDb> for TagRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &TagId,
    ) -> Result<Option<Tag>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &TagId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &TagFilter,
        page: &PageRequest,
    ) -> Result<Page<Tag>, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        let rows = base::list(tx, &self.pool, scope, &filter, page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &TagFilter,
    ) -> Result<Vec<Tag>, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        base::list_all(tx, &self.pool, scope, &filter)
            .await?
            .iter()
            .map(entity)
            .collect()
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: &TagId,
        mode: LockMode,
    ) -> Result<Option<Tag>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &TagFilter,
        mode: LockMode,
    ) -> Result<Vec<Tag>, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        base::list_locked(tx, scope, &filter, mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for TagRepository {
    type New = NewTag;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewTag,
    ) -> Result<TagId, DataError> {
        let id = base::create(tx, &self.pool, scope, &new_row(new)).await?;
        Ok(TagId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for TagRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Tag,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for TagRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &TagId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl ITagRepository<MariaDb> for TagRepository {
    async fn find_by_name_value(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        name: &TagName,
        value: Option<&TagValue>,
    ) -> Result<Option<Tag>, DataError> {
        let value = stored_value(value);
        let rules = &validation::project::TAGS;
        validation::check(rules, "name", Value::Text(name.as_str()))?;
        validation::check(rules, "value", Value::Text(value))?;
        let db = project_database(project);
        // `uq_tags_name_value`.
        let row = run!(
            sqlx::query_as::<_, base::Row>(AssertSqlSafe(format!(
                "SELECT t.`id`, t.`name`, t.`value`, t.`color`, t.`description` \
                 FROM {db}.`tags` AS t WHERE t.`name` = ? AND t.`value` = ?"
            )))
            .bind(name.as_str())
            .bind(value),
            fetch_optional,
            tx,
            self.pool
        )?;
        row.as_ref().map(entity).transpose()
    }

    async fn lock_ids_of_name(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        name: &TagName,
    ) -> Result<Vec<TagId>, DataError> {
        validation::check(
            &validation::project::TAGS,
            "name",
            Value::Text(name.as_str()),
        )?;
        let db = project_database(project);
        let lock = mapping::lock_clause(LockMode::Shared);
        // `FORCE INDEX` pins the read to the range of `name` in `uq_tags_name_value`, whose gaps
        // are locked too. Only the `id` is read, so that index covers the statement and an S read
        // locks no record of the primary key.
        let mut ids: Vec<u16> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT t.`id` FROM {db}.`tags` AS t FORCE INDEX (`uq_tags_name_value`) \
             WHERE t.`name` = ? {lock}"
        )))
        .bind(name.as_str())
        .fetch_all(&mut **tx)
        .await
        .map_err(crate::error_map::map_error)?;
        ids.sort_unstable();
        Ok(ids.into_iter().map(TagId::new).collect())
    }

    async fn list_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
        page: &PageRequest,
    ) -> Result<Page<Tag>, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        // The order of `uq_tags_name_value`: both columns are `ascii_nopad_bin`, compared by code
        // point, and the `''` of a simple tag comes first.
        let rows = base::list_by_name(tx, &self.pool, project, &filter, page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn count_by_type(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
    ) -> Result<TagCounts, DataError> {
        let pattern = name_pattern(filter.search.as_ref());
        let filter = self::filter(filter, pattern.as_deref());
        let mut counts = TagCounts::default();
        for (has_value, count) in base::count_by_type(tx, &self.pool, project, &filter).await? {
            let of_type = if has_value {
                &mut counts.scoped
            } else {
                &mut counts.simple
            };
            *of_type = total(count)?;
        }
        Ok(counts)
    }
}
