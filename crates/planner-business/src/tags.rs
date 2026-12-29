//! The `Tags` unit: the project's tags (layered-architecture.md, Business units; tags.md). Tag
//! application belongs to the `WorkItems` unit; the unpaged `TagOptions` to the `Views` unit.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    FilterInput, NewTagInput, PlanningListInput, TagListView, TagPatch,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::tags::ITagService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{TagFilter, WorkItemTagFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{Board, NewTag, Tag};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity, TagType};
use planner_domain::ids::{BoardColumnId, BoardId, TagId, WorkItemId};
use planner_domain::values::{
    Color, LongText, ProjectName, TagName, TagValue, ValueError, ValueRule,
};

use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes::{self, WorkItemChanges};
use crate::internal::clock::IClock;
use crate::internal::designators;
use crate::internal::filter::PlanningFilter;
use crate::internal::input::{Fields, PageAsked, page_request, project_path};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::{tags, work_item_tags};
use crate::internal::refusal::{entity_refusal, from_op, internal};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tag_names;
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{
    ProjectDeps, check_read_in, check_write, check_write_alone, result_page, write_audit,
};

/// The `Tags` unit (LA2 naming: `ITagService` / `TagService`), over the data source `D`, the
/// clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct TagService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> TagService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

/// The transaction of the tag list, with plain reads: the page and the counts by type see one
/// snapshot, in a number of statements that does not depend on the list (FR-TAG-022, BR-TAG-004).
async fn list_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (input, request): (&FilterInput, &PageAsked),
) -> Result<TagListView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let asked = PlanningFilter::<TagType>::parse(input, "type", "FR-TAG-022")?;
    let filter = TagFilter {
        tag_type: asked.value,
        search: asked.name_search(|id| Some(TagId::new(id))),
    };
    let page =
        calls::tags_by_name::<B, P::Tags>(repositories.tags(), &mut *tx, name, &filter, request)
            .await?;
    let any_type = TagFilter {
        tag_type: None,
        ..filter
    };
    let counts =
        calls::tags_by_type::<B, P::Tags>(repositories.tags(), &mut *tx, name, &any_type).await?;
    let all = counts.simple.saturating_add(counts.scoped);
    let empty = page.items.is_empty().then(|| asked.why_empty(all));
    Ok(TagListView {
        page: result_page(page, request, |tag| tag),
        tag_type: asked.value,
        search: asked.search,
        simple: counts.simple,
        scoped: counts.scoped,
        all,
        empty,
    })
}

/// The requirement of a refused tag `name` or `value`: the character set (FR-TAG-012) or the
/// length (FR-TAG-014).
fn tag_text<T>(result: Result<T, ValueError>) -> (Result<T, ValueError>, &'static str) {
    let requirement = match &result {
        Err(e) if e.rule() == ValueRule::TooLong => "FR-TAG-014",
        _ => "FR-TAG-012",
    };
    (result, requirement)
}

/// The fields of a tag after validation (FR-TAG-002, FR-TAG-012…015).
#[derive(Debug)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
struct TagEdit {
    name: Option<TagName>,
    value: Option<Option<TagValue>>,
    color: Option<Option<Color>>,
    desc: Option<Option<LongText>>,
}

impl TagEdit {
    /// Parses a creation: `name` required; `value`, `color` and `desc` optional, empty meaning
    /// absent (FR-PLT-006).
    fn create(input: &NewTagInput) -> Result<NewTag, BusinessError> {
        let mut fields = Fields::new();
        let name = fields
            .required("name", input.name.as_deref(), "FR-TAG-002")
            .and_then(|n| {
                let (result, requirement) = tag_text(TagName::new(n));
                fields.check("name", result, requirement)
            });
        let value = input.value.as_deref().and_then(|v| {
            let (result, requirement) = tag_text(TagValue::new(v));
            if v.trim().is_empty() {
                None
            } else {
                fields.check("value", result, requirement)
            }
        });
        let color = fields.optional("color", input.color.as_deref(), Color::new, "FR-TAG-013");
        let desc = fields.optional("desc", input.desc.as_deref(), LongText::new, "FR-TAG-002");
        fields.finish()?;
        let name = name.ok_or_else(|| internal("tag input accepted without a name"))?;
        Ok(NewTag::new(name, value, color, desc))
    }

    /// Parses a `PATCH` (FR-TAG-009).
    fn patch(patch: &TagPatch) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let name = fields
            .not_cleared("name", patch.name.as_ref())
            .and_then(|n| {
                let (result, requirement) = tag_text(TagName::new(n));
                fields.check("name", result, requirement)
            });
        let value = match &patch.value {
            None => None,
            Some(None) => Some(None),
            Some(Some(v)) if v.trim().is_empty() => Some(None),
            Some(Some(v)) => {
                let (result, requirement) = tag_text(TagValue::new(v));
                fields.check("value", result, requirement).map(Some)
            }
        };
        let color = fields.patch("color", patch.color.as_ref(), Color::new, "FR-TAG-013");
        let desc = fields.patch("desc", patch.desc.as_ref(), LongText::new, "FR-TAG-002");
        fields.finish()?;
        Ok(Self {
            name,
            value,
            color,
            desc,
        })
    }

    /// Whether the edit gives a `name` or a `value`, the two by which the tags of a name are read.
    const fn moves_among_names(&self) -> bool {
        self.name.is_some() || self.value.is_some()
    }

    /// Applies the edit to `tag`.
    fn apply(&self, tag: &mut Tag) {
        if let Some(name) = &self.name {
            tag.name = name.clone();
        }
        if let Some(value) = &self.value {
            tag.value.clone_from(value);
        }
        if let Some(color) = self.color {
            tag.color = color;
        }
        if let Some(desc) = &self.desc {
            tag.desc.clone_from(desc);
        }
    }
}

impl<B, D, C, R, P> TagService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// Creates or edits a tag: `TAG_DUPLICATE` from `uq_tags_name_value` (FR-TAG-007);
    /// `TAG_NAME_CONFLICT` when a new `name` would give a Work Item two tags of one name
    /// (FR-TAG-018); `create` or `modify` `tag`.
    async fn save(
        &self,
        caller: &Caller,
        project: &str,
        save: Save<'_>,
    ) -> Result<Tag, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .write_runner()
            .run(|mut tx| async move {
                let result = async {
                    // The tags of one name are read as a range of (`name`, `value`) by every
                    // application of a tag (FR-TAG-016, FR-TAG-018). An edit of either moves the
                    // tag in that range, so it runs alone in the project (L11).
                    if matches!(save, Save::Edit(_, edit) if edit.moves_among_names()) {
                        check_write_alone::<B, R, C>(
                            &mut tx,
                            central,
                            clock,
                            caller,
                            name,
                            Need::Write,
                        )
                        .await?;
                    } else {
                        check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                            .await?;
                    }
                    let mut audit = AuditWriter::for_caller(caller);
                    let tag = match save {
                        Save::Create(new) => {
                            let id =
                                tags::create::<B, P::Tags>(repositories.tags(), &mut tx, name, new)
                                    .await?;
                            audit.project(
                                AuditAction::Create,
                                ProjectAuditEntity::Tag,
                                u32::from(id.get()),
                            );
                            Tag {
                                id,
                                name: new.name().clone(),
                                value: new.value().cloned(),
                                color: new.color(),
                                desc: new.desc().cloned(),
                            }
                        }
                        Save::Edit(given, edit) => {
                            let mut tag = designators::lock_tag::<B, P>(
                                &mut tx,
                                repositories,
                                name,
                                given,
                                LockMode::Exclusive,
                            )
                            .await?;
                            let before = tag.clone();
                            edit.apply(&mut tag);
                            if tag != before {
                                tag_names::update_tag::<B, P>(
                                    &mut tx,
                                    repositories,
                                    name,
                                    &before,
                                    &tag,
                                )
                                .await?;
                                audit.project_modify(
                                    ProjectAuditEntity::Tag,
                                    u32::from(tag.id.get()),
                                    changes::tag(&before, &tag),
                                );
                            }
                            tag
                        }
                    };
                    write_audit::<B, P, C>(&mut tx, repositories, clock, name, audit).await?;
                    Ok(tag)
                }
                .await;
                (tx, result)
            })
            .await
    }
}

/// A tag creation or edit.
#[derive(Debug, Clone, Copy)]
enum Save<'a> {
    /// A new tag.
    Create(&'a NewTag),
    /// An edit of the tag given.
    Edit(&'a str, &'a TagEdit),
}

/// The columns `tag` defines, each with its board, by board id (Tag deletion step 1), from
/// `boards` as locked by the boards and columns step.
fn columns_of_tag(boards: &[Board], tag: TagId) -> BTreeMap<BoardId, (&Board, BoardColumnId)> {
    boards
        .iter()
        .flat_map(|board| {
            board
                .columns()
                .iter()
                .filter(move |c| c.kind == BoardColumnKind::Tag(tag))
                .map(move |c| (board.id, (board, c.id)))
        })
        .collect()
}

/// The transaction of a tag deletion, the five steps of data-integrity-and-concurrency.md, Tag
/// deletion (FR-TAG-010, FR-KBN-017, FR-AUD-014):
///
/// 1. alone in the project (L11), X on every board and column (L3, FR-KBN-024), which gives the columns the tag defines;
///    S on the Work Items, which gives the open ones (L7); X on the tag; X on its assignments
///    (deleted by the cascade);
/// 2. per board with such a column, in ascending id: the open Work Items that, without that
///    column, carry none of its remaining column tags;
/// 3. the tag deleted: the cascade removes its assignments, its columns and their cards;
/// 4. the Work Items of step 2 appended to `open` (FR-KBN-004, FR-KBN-021);
/// 5. `delete` `tag`; `modify` `workitem` per Work Item that lost it; `modify` `board` per
///    board that lost a column.
async fn delete_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    given: &str,
) -> Result<(), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write_alone::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    // L3: X on every board and column before the tag (FR-KBN-024); the board columns the tag
    // defines are read there, a current read (L7).
    let locked = calls::lock_boards::<B, P::Boards>(
        repositories.boards(),
        &mut *tx,
        name,
        (LockMode::Exclusive, LockMode::Exclusive),
    )
    .await?;
    let cards = repositories.cards();
    // L3: Work Item rows before `tags`; a current read under the board lock (L7).
    let (open, _) = cards.open_and_closed::<B>(&mut *tx, name).await?;
    let id =
        designators::lock_tag::<B, P>(&mut *tx, repositories, name, given, LockMode::Exclusive)
            .await?
            .id;
    let carrying: BTreeSet<WorkItemId> = work_item_tags::list_locked::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        &mut *tx,
        name,
        &WorkItemTagFilter {
            wiid: None,
            tag: Some(id),
        },
        LockMode::Exclusive,
    )
    .await?
    .iter()
    .map(planner_domain::entities::WorkItemTag::wiid)
    .collect();
    // L8: the whole tag set of each Work Item that loses the tag, S (its row of this tag is
    // already held X), before the cascade deletes that row.
    let carrying_ids: Vec<WorkItemId> = carrying.iter().copied().collect();
    let tag_sets = calls::lock_tag_sets::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        &mut *tx,
        name,
        &carrying_ids,
        LockMode::Shared,
    )
    .await?;
    let columns: BTreeMap<BoardId, (&Board, BoardColumnId)> = columns_of_tag(&locked, id);
    let mut entering = Vec::with_capacity(columns.len());
    for (board, column) in columns.values() {
        if let Some(found) = cards
            .entering_open::<B>(&mut *tx, name, (board, *column), &open)
            .await?
        {
            entering.push(found);
        }
    }
    tags::delete::<B, P::Tags>(repositories.tags(), &mut *tx, name, &id).await?;
    for (open, wiids) in &entering {
        cards
            .append_to_column::<B>(&mut *tx, name, *open, wiids)
            .await?;
    }
    let mut audit = AuditWriter::for_caller(caller);
    audit.project(
        AuditAction::Delete,
        ProjectAuditEntity::Tag,
        u32::from(id.get()),
    );
    for (wiid, before) in &tag_sets {
        let mut after = before.clone();
        after.remove(&id);
        audit.project_modify(
            ProjectAuditEntity::WorkItem,
            wiid.get(),
            WorkItemChanges::new().tags(before, &after).finish(),
        );
    }
    for (board_id, (board, column)) in &columns {
        let before = (*board).clone();
        let mut after = before.clone();
        after.remove_tag_column(*column).map_err(entity_refusal)?;
        audit.project_modify(
            ProjectAuditEntity::Board,
            u32::from(board_id.get()),
            changes::board(&before, &after),
        );
    }
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await
}

impl<B, D, C, R, P> ITagService for TagService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_tags(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> Result<TagListView, BusinessError> {
        let request = page_request(&input.page)?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, request) = (&name, &request);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = list_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    (&input.filter, request),
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn create_tag(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewTagInput,
    ) -> Result<Tag, BusinessError> {
        let new = TagEdit::create(input)?;
        self.save(caller, project, Save::Create(&new)).await
    }

    async fn get_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
    ) -> Result<Tag, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        designators::tag::<B, P>(None, &*self.deps.project, grant.project.name(), tag)
            .await
            .map_err(from_op)
    }

    async fn update_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
        patch: &TagPatch,
    ) -> Result<Tag, BusinessError> {
        let edit = TagEdit::patch(patch)?;
        self.save(caller, project, Save::Edit(tag, &edit)).await
    }

    async fn delete_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .write_runner()
            .run(|mut tx| async move {
                let result = delete_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    tag,
                )
                .await;
                (tx, result)
            })
            .await
    }
}
