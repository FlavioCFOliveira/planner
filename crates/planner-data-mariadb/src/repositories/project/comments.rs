//! `CommentRepository`: `planner_<project>`.`comments` (R C U D).

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::repositories::{CommentFilter, ICommentRepository};
use planner_domain::entities::{Comment, NewComment};
use planner_domain::enums::CommentKind;
use planner_domain::ids::{CommentId, UserId, WorkItemId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{LongText, ProjectName};

use super::mapping::{self, Tx};
use super::work_items::work_item_id;
use crate::backend::MariaDb;
use crate::pool::RuntimePool;
use crate::repositories::base::project::comments as base;
use crate::repositories::base::project_database;

const TABLE: &str = "comments";

/// The MariaDB `ICommentRepository` (LA2).
#[derive(Debug, Clone)]
pub struct CommentRepository {
    pool: RuntimePool,
}

impl CommentRepository {
    /// A repository running autocommit statements on `pool` (LA4).
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

fn entity(row: &base::Row) -> Result<Comment, DataError> {
    Ok(Comment::restore(
        CommentId::new(row.id),
        work_item_id(row.work_item_id)?,
        CommentKind::from_db_str(&row.kind)
            .ok_or_else(|| mapping::unknown_literal(TABLE, "kind", &row.kind))?,
        LongText::new(&row.text).map_err(mapping::corrupt)?,
        UserId::new(row.author_id).map_err(mapping::corrupt)?,
        mapping::datetime(TABLE, row.createddt)?,
        row.editeddt
            .map(|v| mapping::datetime(TABLE, v))
            .transpose()?,
    ))
}

const fn key(id: CommentId) -> base::Key {
    base::Key { id: id.get() }
}

fn filter(filter: &CommentFilter) -> base::Filter {
    base::Filter {
        work_item: filter.work_item.map(WorkItemId::get),
    }
}

fn row(comment: &Comment) -> base::RowRef<'_> {
    base::RowRef {
        id: comment.id.get(),
        work_item_id: comment.wiid().get(),
        kind: comment.kind().as_db_str(),
        text: comment.text().as_str(),
        author_id: comment.author().get(),
        createddt: comment.createddt().get(),
        editeddt: comment.editeddt().map(UtcDateTime::get),
    }
}

fn new_row(new: &NewComment) -> base::NewRef<'_> {
    base::NewRef {
        work_item_id: new.wiid().get(),
        kind: new.kind().as_db_str(),
        text: new.text().as_str(),
        author_id: new.author().get(),
        createddt: new.createddt().get(),
        editeddt: new.editeddt().map(UtcDateTime::get),
    }
}

impl IRepository for CommentRepository {
    type Scope = ProjectName;
    type Id = CommentId;
    type Entity = Comment;
    type Filter = CommentFilter;
}

impl IReadRepository<MariaDb> for CommentRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &CommentId,
    ) -> Result<Option<Comment>, DataError> {
        base::get(tx, &self.pool, scope, key(*id))
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &CommentId,
    ) -> Result<bool, DataError> {
        base::exists(tx, &self.pool, scope, key(*id)).await
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &CommentFilter,
        page: &PageRequest,
    ) -> Result<Page<Comment>, DataError> {
        let rows = base::list(tx, &self.pool, scope, &self::filter(filter), page).await?;
        mapping::page(rows, |row| entity(&row))
    }

    async fn list_all(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        filter: &CommentFilter,
    ) -> Result<Vec<Comment>, DataError> {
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
        id: &CommentId,
        mode: LockMode,
    ) -> Result<Option<Comment>, DataError> {
        base::get_locked(tx, scope, key(*id), mode)
            .await?
            .map(|row| entity(&row))
            .transpose()
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        filter: &CommentFilter,
        mode: LockMode,
    ) -> Result<Vec<Comment>, DataError> {
        base::list_locked(tx, scope, &self::filter(filter), mode)
            .await?
            .iter()
            .map(entity)
            .collect()
    }
}

impl ICreateRepository<MariaDb> for CommentRepository {
    type New = NewComment;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewComment,
    ) -> Result<CommentId, DataError> {
        let id = base::create(tx, &self.pool, scope, &new_row(new)).await?;
        Ok(CommentId::new(id))
    }
}

impl IUpdateRepository<MariaDb> for CommentRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Comment,
    ) -> Result<bool, DataError> {
        base::update(tx, &self.pool, scope, &row(entity)).await
    }
}

impl IDeleteRepository<MariaDb> for CommentRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &CommentId,
    ) -> Result<bool, DataError> {
        base::delete(tx, &self.pool, scope, key(*id)).await
    }
}

impl ICommentRepository<MariaDb> for CommentRepository {
    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[CommentId],
    ) -> Result<Vec<Comment>, DataError> {
        let select = format!(
            "SELECT `id`, `work_item_id`, `kind`, `text`, `author_id`, `createddt`, `editeddt` \
             FROM {}.`comments`",
            project_database(project)
        );
        let ids = ids.iter().map(|id| id.get()).collect();
        let rows: Vec<base::Row> = mapping::rows_by_ids(tx, &self.pool, &select, ids).await?;
        rows.iter().map(entity).collect()
    }
}
