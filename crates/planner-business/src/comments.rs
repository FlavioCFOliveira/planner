//! The `Comments` unit: the work log of a Work Item (layered-architecture.md, Business units;
//! comments.md).

use std::collections::BTreeMap;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CommentPatch, CommentView, NewCommentInput, PageInput, ResultPage, UserRef,
};
use planner_business_contracts::error::{BusinessError, FieldCode};
use planner_business_contracts::services::comments::ICommentService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::CommentFilter;
use planner_data::source::IDataSource;
use planner_domain::entities::{Comment, NewComment};
use planner_domain::enums::{AuditAction, CommentKind, ProjectAuditEntity};
use planner_domain::ids::{CommentId, UserId};
use planner_domain::values::{LongText, ProjectName};

use crate::internal::audit_writer::AuditWriter;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, page_request, project_path};
use crate::internal::outputs::user_ref;
use crate::internal::permission::{EffectivePermission, Need};
use crate::internal::plumbing::central::users;
use crate::internal::plumbing::project::{comments, work_items};
use crate::internal::refusal::{from_op, internal, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_write};
use crate::work_items::{work_item_not_found, work_item_path};

/// The `Comments` unit (LA2 naming: `ICommentService` / `CommentService`), over the data source
/// `D`, the clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct CommentService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> CommentService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

/// `NOT_FOUND` for a comment id that names no comment.
fn comment_not_found() -> BusinessError {
    not_found("The comment does not exist.")
}

/// The refusal of a comment change naming no comment: `NOT_FOUND` for a caller who can read
/// the project; for a caller without a role, the role refusal of a comment it did not write
/// (`owner`), so that the refusal states nothing about the project's objects (FR-ACC-024).
fn absent_comment(permission: EffectivePermission) -> BusinessError {
    if permission.can_read() {
        comment_not_found()
    } else {
        permission
            .require_comment_change(false)
            .err()
            .unwrap_or_else(comment_not_found)
    }
}

/// The comment view of `comment` by `author` for a caller with `permission` (LA29): edit and
/// delete need `read+write` and the owner's rights, or the authorship while holding `member` or
/// `owner` (FR-CMT-006, FR-CMT-007, FR-CMT-010).
pub(crate) fn view(
    comment: Comment,
    author: UserRef,
    caller: &Caller,
    permission: EffectivePermission,
) -> CommentView {
    let allowed = permission.allows_comment_change(comment.author() == caller.user());
    CommentView {
        comment,
        author,
        can_edit: allowed,
        can_delete: allowed,
    }
}

/// The comment type of an input (FR-CMT-003, BR-CMT-001): one of the fifteen literals after
/// trimming.
fn kind_input(fields: &mut Fields, value: Option<&str>) -> Option<CommentKind> {
    let text = fields.required("kind", value, "FR-CMT-005")?.trim();
    if text.is_empty() {
        fields.refuse("kind", FieldCode::Required, "FR-PLT-006");
        return None;
    }
    let kind = CommentKind::from_db_str(text);
    if kind.is_none() {
        fields.refuse("kind", FieldCode::Malformed, "BR-CMT-001");
    }
    kind
}

/// What a comment change does.
#[derive(Debug)]
enum Change {
    /// The text edit of a `PATCH`; `None` changes nothing (FR-CMT-008).
    Edit(Option<LongText>),
    /// The deletion (FR-CMT-007).
    Delete,
}

impl<B, D, C, R, P> CommentService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The author of a comment as `UserRef` (FR-CMT-013), read with a plain read; users are
    /// never deleted (FR-IDN-011).
    async fn author(&self, user: UserId) -> Result<UserRef, BusinessError> {
        users::get::<B, R::Users>(self.deps.central.users(), None, &user)
            .await
            .map_err(from_op)?
            .map(|u| user_ref(&u))
            .ok_or_else(|| internal("a comment names an author without a users row"))
    }

    /// The comment `id` of a project, with the caller's permission satisfying `need`: `Read`,
    /// or `CommentChange`, after which the caller decides with `require_comment_change`.
    async fn read(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        need: Need,
    ) -> Result<(Comment, EffectivePermission), BusinessError> {
        let grant = self.deps.check_read(caller, project, need).await?;
        let comment = comments::get::<B, P::Comments>(
            self.deps.project.comments(),
            None,
            grant.project.name(),
            &CommentId::new(id),
        )
        .await
        .map_err(from_op)?
        .ok_or_else(|| absent_comment(grant.permission))?;
        Ok((comment, grant.permission))
    }

    /// Edits or deletes the comment `id` (FR-CMT-006…008, FR-CMT-010): the permission check
    /// with `read` under its locks, then X on the comment and the comment rights; `modify` or
    /// `delete` `comment`.
    async fn change(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        change: &Change,
    ) -> Result<Option<CommentView>, BusinessError> {
        let name = project_path(project)?;
        let id = CommentId::new(id);
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        let changed = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = change_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    id,
                    change,
                )
                .await;
                (tx, result)
            })
            .await?;
        match changed {
            None => Ok(None),
            Some((comment, permission)) => {
                let author = self.author(comment.author()).await?;
                Ok(Some(view(comment, author, caller, permission)))
            }
        }
    }
}

/// The transaction of [`CommentService::change`]; the edited comment and the permission, or
/// `None` after a deletion.
async fn change_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: CommentId,
    change: &Change,
) -> Result<Option<(Comment, EffectivePermission)>, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    // The rights depend on the authorship, known after the comment is read: the check runs
    // with `CommentChange`, then the comment rights decide (`allows_comment_change` includes
    // the write level of the role, FR-AUTH-008), so a refusal names the least role for this
    // comment (FR-ACC-024).
    let grant =
        check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::CommentChange).await?;
    let mut comment = comments::get_locked::<B, P::Comments>(
        repositories.comments(),
        &mut *tx,
        name,
        &id,
        LockMode::Exclusive,
    )
    .await?
    .ok_or_else(|| absent_comment(grant.permission))?;
    grant
        .permission
        .require_comment_change(comment.author() == caller.user())?;
    let instant = clock.now();
    let now = instant.to_whole_seconds();
    let mut audit = AuditWriter::for_caller(caller);
    let kept = match change {
        Change::Edit(None) => Some(comment),
        Change::Edit(Some(text)) => {
            let before = comment.clone();
            comment.edit(text.clone(), now);
            comments::update::<B, P::Comments>(repositories.comments(), &mut *tx, name, &comment)
                .await?;
            audit.project_modify(
                ProjectAuditEntity::Comment,
                comment.id.get(),
                changes::comment(&before, &comment),
            );
            Some(comment)
        }
        Change::Delete => {
            comments::delete::<B, P::Comments>(repositories.comments(), &mut *tx, name, &id)
                .await?;
            audit.project(AuditAction::Delete, ProjectAuditEntity::Comment, id.get());
            None
        }
    };
    audit
        .finish_at(instant)?
        .write_project::<B, P::AuditLog>(&mut *tx, repositories.audit_log(), name)
        .await?;
    Ok(kept.map(|c| (c, grant.permission)))
}

impl<B, D, C, R, P> ICommentService for CommentService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_comments(
        &self,
        caller: &Caller,
        project: &str,
        work_item_id: u32,
        page: &PageInput,
    ) -> Result<ResultPage<CommentView>, BusinessError> {
        let request = page_request(page)?;
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let wiid = work_item_path(work_item_id)?;
        let exists = work_items::exists::<B, P::WorkItems>(
            self.deps.project.work_items(),
            None,
            name,
            &wiid,
        )
        .await
        .map_err(from_op)?;
        if !exists {
            return Err(work_item_not_found());
        }
        let page = comments::list::<B, P::Comments>(
            self.deps.project.comments(),
            None,
            name,
            &CommentFilter {
                work_item: Some(wiid),
            },
            &request,
        )
        .await
        .map_err(from_op)?;
        let mut authors: BTreeMap<UserId, UserRef> = BTreeMap::new();
        let mut items = Vec::with_capacity(page.items.len());
        for comment in page.items {
            let author = if let Some(author) = authors.get(&comment.author()) {
                author.clone()
            } else {
                let author = self.author(comment.author()).await?;
                authors.insert(author.id, author.clone());
                author
            };
            items.push(view(comment, author, caller, grant.permission));
        }
        Ok(ResultPage {
            items,
            total: page.total,
            limit: request.limit,
            offset: request.offset,
        })
    }

    async fn create_comment(
        &self,
        caller: &Caller,
        project: &str,
        work_item_id: u32,
        input: &NewCommentInput,
    ) -> Result<CommentView, BusinessError> {
        let name = project_path(project)?;
        let wiid = work_item_path(work_item_id)?;
        let mut fields = Fields::new();
        let kind = kind_input(&mut fields, input.kind.as_deref());
        let text = fields.text(
            "text",
            input.text.as_deref(),
            LongText::new,
            "FR-CMT-005",
            "FR-CMT-012",
        );
        fields.finish()?;
        let (Some(kind), Some(text)) = (kind, text) else {
            return Err(internal("comment input accepted without a value"));
        };
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, text) = (&name, &text);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = async {
                    let grant =
                        check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                            .await?;
                    work_items::get_locked::<B, P::WorkItems>(
                        repositories.work_items(),
                        &mut tx,
                        name,
                        &wiid,
                        LockMode::Shared,
                    )
                    .await?
                    .ok_or_else(work_item_not_found)?;
                    // FR-CMT-004, FR-CMT-011: the author is the acting user, `createddt` now.
                    let instant = clock.now();
                    let now = instant.to_whole_seconds();
                    let new = NewComment::new(wiid, kind, text.clone(), caller.user(), now);
                    let id = comments::create::<B, P::Comments>(
                        repositories.comments(),
                        &mut tx,
                        name,
                        &new,
                    )
                    .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.project(AuditAction::Create, ProjectAuditEntity::Comment, id.get());
                    audit
                        .finish_at(instant)?
                        .write_project::<B, P::AuditLog>(&mut tx, repositories.audit_log(), name)
                        .await?;
                    let comment = Comment::restore(
                        id,
                        wiid,
                        kind,
                        text.clone(),
                        caller.user(),
                        now,
                        new.editeddt(),
                    );
                    Ok(view(
                        comment,
                        user_ref(&grant.user),
                        caller,
                        grant.permission,
                    ))
                }
                .await;
                (tx, result)
            })
            .await
    }

    async fn get_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<CommentView, BusinessError> {
        let (comment, permission) = self.read(caller, project, id, Need::Read).await?;
        let author = self.author(comment.author()).await?;
        Ok(view(comment, author, caller, permission))
    }

    async fn edit_comment_form(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<CommentView, BusinessError> {
        let (comment, permission) = self.read(caller, project, id, Need::CommentChange).await?;
        permission.require_comment_change(comment.author() == caller.user())?;
        let author = self.author(comment.author()).await?;
        Ok(view(comment, author, caller, permission))
    }

    async fn update_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        patch: &CommentPatch,
    ) -> Result<CommentView, BusinessError> {
        let mut fields = Fields::new();
        let text = patch
            .text
            .as_deref()
            .and_then(|t| fields.check("text", LongText::new(t), "FR-CMT-012"));
        fields.finish()?;
        self.change(caller, project, id, &Change::Edit(text))
            .await?
            .ok_or_else(|| internal("a comment edit returned no comment"))
    }

    async fn delete_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<(), BusinessError> {
        self.change(caller, project, id, &Change::Delete)
            .await
            .map(|_| ())
    }
}
