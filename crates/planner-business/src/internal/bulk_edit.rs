//! The bulk edit of Work Items, and what it admits for their kinds (FR-VIEW-096, FR-VIEW-098…103; data-integrity-and-
//! concurrency.md, Other composite operations, Bulk edit).
//!
//! Not all-or-nothing, unlike the bulk assignment ([`crate::internal::bulk_assignment`]): one transaction checks what
//! refuses the operation as a whole, then each Work Item is updated in a transaction of its own,
//! under the rules and the locks of the operations on one Work Item ([`crate::internal::work_item_edit`]): the
//! state first, then the fields, then the tags, with one `modify` entry for all of them.
//!
//! The order of the Work Items does not matter (FR-VIEW-101). A refusal that another Work Item
//! can lift names it: an open child or blocking Issue of a close, a closed parent or blocked Work
//! Item of a reopen. So a refused Work Item is tried again after a pass that accepted one of
//! those its refusal names, until a pass accepts none. Every Work Item moves to the same state, so
//! an accepted one never makes another be refused, and the reason left is the one that stands.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkEditFailure, BulkEditFields, BulkEditInput, BulkEditItem, BulkEditParents, BulkEditRefusal,
    BulkEditResult, MAX_BULK_ITEMS, WorkItemState,
};
use planner_business_contracts::error::{
    BusinessError, ErrorExtension, ErrorKind, FieldCode, FieldError,
};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::source::IDataSource;
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, TagId, WorkItemId};
use planner_domain::values::{ProjectName, Title};

use crate::internal::assignment::{self, Plan};
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, project_path, trimmed, work_item_path};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::{releases, sprints, tags, work_items};
use crate::internal::refusal::reference_not_found;
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tag_names::{self, TagSets};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_write};
use crate::internal::work_item_edit::{
    Edit, assignee_change, close_locked, edit_locked, kind_input, lock_assigned, lock_tag,
    reopen_locked, write_changes,
};

/// The requirement of the refusals of the whole operation.
const WHOLE: &str = "FR-VIEW-102";

/// The changes of a bulk edit, the same for each Work Item.
#[derive(Debug)]
struct Changes {
    /// The Work Items, in request order, each once.
    wiids: Vec<u32>,
    state: Option<WorkItemState>,
    /// The parent, the Sprint, the Release and the assignee.
    edit: Edit,
    add: BTreeSet<TagId>,
    remove: BTreeSet<TagId>,
}

impl Changes {
    /// Parses `input`: how many Work Items it names, each once, a known state and at least one
    /// change (FR-VIEW-098, FR-VIEW-102). An empty value is no change (FR-PLT-006).
    fn parse(input: &BulkEditInput) -> Result<Self, BusinessError> {
        if input.wiids.len() > MAX_BULK_ITEMS as usize {
            return Err(BusinessError::validation(
                format!("A bulk edit names at most {MAX_BULK_ITEMS} Work Items."),
                vec![
                    FieldError::new("wiids", FieldCode::LimitExceeded, "FR-VIEW-098")
                        .with_limit(MAX_BULK_ITEMS),
                ],
            ));
        }
        let mut fields = Fields::new();
        let mut seen = BTreeSet::new();
        let wiids: Vec<u32> = fields.numbers("wiids", &input.wiids, WHOLE);
        if input.wiids.is_empty() {
            fields.refuse("wiids", FieldCode::Required, WHOLE);
        } else if !wiids.iter().all(|id| seen.insert(*id)) {
            fields.refuse("wiids", FieldCode::Repeated, WHOLE);
        }
        let state = match trimmed(input.state.as_deref()) {
            None => None,
            Some("open") => Some(WorkItemState::Open),
            Some("closed") => Some(WorkItemState::Closed),
            Some(_) => {
                fields.refuse("state", FieldCode::Malformed, "FR-VIEW-095");
                None
            }
        };
        let mut tag_ids = |field, given: &[String]| -> BTreeSet<TagId> {
            let ids: Vec<u16> = fields.numbers(field, given, "FR-TAG-005");
            ids.into_iter().map(TagId::new).collect()
        };
        let add = tag_ids("add_tags", &input.add_tags);
        let remove = tag_ids("remove_tags", &input.remove_tags);
        let assignee = change(
            &mut fields,
            "assignee",
            input.assignee.as_ref(),
            "FR-WI-028",
        );
        let sprint = change(&mut fields, "sprint", input.sprint.as_ref(), "FR-SPR-010");
        let release = change(&mut fields, "release", input.release.as_ref(), "FR-REL-006");
        let parent = change(&mut fields, "parent", input.parent.as_ref(), "FR-WI-015");
        let is_change = |value: &Option<Option<String>>| matches!(value, Some(text) if text.as_ref().is_none_or(|t| !t.trim().is_empty()));
        if trimmed(input.state.as_deref()).is_none()
            && ![
                &input.assignee,
                &input.sprint,
                &input.release,
                &input.parent,
            ]
            .into_iter()
            .any(is_change)
            && input.add_tags.is_empty()
            && input.remove_tags.is_empty()
        {
            fields.refuse("changes", FieldCode::Required, WHOLE);
        }
        fields.finish()?;
        let parent = match parent {
            None => None,
            Some(None) => Some(None),
            // An id beyond the range of `work_items` names no Work Item.
            Some(Some(id)) => Some(Some(WorkItemId::new(id).map_err(|_| missing("parent"))?)),
        };
        Ok(Self {
            wiids,
            state,
            edit: Edit {
                parent,
                sprint: sprint.map(|s: Option<u16>| s.map(SprintId::new)),
                release: release.map(|r: Option<u16>| r.map(ReleaseId::new)),
                assignee,
                ..Edit::default()
            },
            add,
            remove,
        })
    }

    /// Whether it names a tag.
    fn names_tags(&self) -> bool {
        !self.add.is_empty() || !self.remove.is_empty()
    }
}

/// The change of the number `field` of a bulk edit: an empty value is no change, unlike in a
/// `PATCH`; `Some(None)` clears it.
#[allow(
    clippy::option_option,
    reason = "as a PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
fn change<T: FromStr>(
    fields: &mut Fields,
    field: &'static str,
    value: Option<&Option<String>>,
    requirement: &'static str,
) -> Option<Option<T>> {
    match value? {
        None => Some(None),
        Some(text) => fields.number(field, Some(text), requirement).map(Some),
    }
}

/// The refusal of the whole operation because the value of `field` does not exist in the project.
fn missing(field: &'static str) -> BusinessError {
    reference_not_found("A value of the bulk edit does not exist in the project.")
        .with_requirement(WHOLE)
        .with_extension(ErrorExtension::MissingReference { field })
}

/// The kinds that `texts` name, for what a bulk edit of Work Items of these kinds admits: at least
/// one, each a literal of FR-WI-001.
pub(crate) fn kinds(texts: &[String]) -> Result<Vec<WorkItemKind>, BusinessError> {
    let mut fields = Fields::new();
    if texts.is_empty() {
        fields.refuse("kind", FieldCode::Required, "FR-VIEW-096");
    }
    let kinds = texts
        .iter()
        .filter_map(|text| kind_input(&mut fields, Some(text)))
        .collect();
    fields.finish()?;
    Ok(kinds)
}

/// What a bulk edit admits for Work Items of all of `kinds` (FR-VIEW-096), by the rules that refuse
/// the change on each of them: [`assignment::check`] and the parent of
/// [`planner_domain::entities::WorkItem::set_parent`].
pub(crate) fn admitted(kinds: &[WorkItemKind]) -> BulkEditFields {
    let parents = WorkItemKind::common_parent_kinds(kinds);
    BulkEditFields {
        sprint: assignment::admits(Plan::Sprint, kinds),
        release: assignment::admits(Plan::Release, kinds),
        parent: if !parents.is_empty() {
            BulkEditParents::Kinds(parents)
        } else if kinds.iter().all(|kind| kind.may_have_parent()) {
            BulkEditParents::NoneInCommon
        } else {
            BulkEditParents::Never
        },
    }
}

/// Whether `error` refuses one Work Item; otherwise the operation itself failed.
const fn is_refusal(error: &BusinessError) -> bool {
    matches!(
        error.kind(),
        ErrorKind::Validation | ErrorKind::NotFound | ErrorKind::Conflict | ErrorKind::Forbidden
    )
}

/// The Work Items whose state a refusal names as its reason (FR-CLS-001, FR-CLS-002, FR-CLS-003,
/// FR-CLS-005): the refusal can be lifted by a change to one of them.
fn reasons(error: &BusinessError) -> &[u32] {
    match error.extension() {
        Some(
            ErrorExtension::OpenChildren(ids)
            | ErrorExtension::BlockingIssues(ids)
            | ErrorExtension::ClosedItems(ids),
        ) => ids,
        Some(ErrorExtension::Parent(id)) => std::slice::from_ref(id),
        _ => &[],
    }
}

/// The bulk edit `input` of the project `project` (module documentation).
pub(crate) async fn bulk_edit<B, D, C, R, P>(
    deps: &ProjectDeps<B, D, C, R, P>,
    caller: &Caller,
    project: &str,
    input: &BulkEditInput,
) -> Result<BulkEditResult, BusinessError>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let name = project_path(project)?;
    let changes = Changes::parse(input)?;
    let (central, clock, repositories) = (&*deps.central, &*deps.clock, &*deps.project);
    let (name, changes) = (&name, &changes);
    let titles = deps
        .runner()
        .run(|mut tx| async move {
            let result = check_in_tx::<B, C, R, P>(
                &mut tx,
                (central, clock, repositories),
                caller,
                name,
                (changes, &changes.wiids),
            )
            .await;
            (tx, result)
        })
        .await?;
    let item = |wiid: u32| BulkEditItem {
        wiid,
        title: titles.get(&wiid).cloned(),
    };

    let mut accepted: BTreeMap<u32, WorkItemId> = BTreeMap::new();
    let mut refused: BTreeMap<u32, BusinessError> = BTreeMap::new();
    let mut failed = None;
    let mut todo = changes.wiids.clone();
    'passes: while !todo.is_empty() {
        let mut news = BTreeSet::new();
        for wiid in todo {
            let outcome = match work_item_path(wiid) {
                Err(error) => Err(error),
                Ok(id) => deps
                    .runner()
                    .run(|mut tx| async move {
                        let result = edit_in_tx::<B, C, R, P>(
                            &mut tx,
                            (central, clock, repositories),
                            caller,
                            name,
                            id,
                            changes,
                        )
                        .await;
                        (tx, result)
                    })
                    .await
                    .map(|()| id),
            };
            match outcome {
                Ok(id) => {
                    refused.remove(&wiid);
                    accepted.insert(wiid, id);
                    news.insert(wiid);
                }
                Err(error) if is_refusal(&error) => {
                    refused.insert(wiid, error);
                }
                Err(error) => {
                    // Before any Work Item was accepted, the operation failed as a whole.
                    if accepted.is_empty() {
                        return Err(error);
                    }
                    refused.remove(&wiid);
                    failed = Some((wiid, error));
                    break 'passes;
                }
            }
        }
        todo = changes
            .wiids
            .iter()
            .copied()
            .filter(|wiid| {
                refused
                    .get(wiid)
                    .is_some_and(|error| reasons(error).iter().any(|id| news.contains(id)))
            })
            .collect();
    }

    let mut result = BulkEditResult::default();
    let mut not_reached = Vec::new();
    for &wiid in &changes.wiids {
        if let Some(id) = accepted.get(&wiid) {
            result.updated.push(*id);
        } else if let Some(error) = refused.remove(&wiid) {
            result.refused.push(BulkEditRefusal {
                item: item(wiid),
                error,
            });
        } else if failed.as_ref().is_some_and(|(at, _)| *at != wiid) {
            not_reached.push(item(wiid));
        }
    }
    result.failure = failed.map(|(at, error)| BulkEditFailure {
        error,
        at: item(at),
        not_reached,
    });
    Ok(result)
}

/// The checks that refuse the operation as a whole (FR-VIEW-098, FR-VIEW-102): the permission to
/// write, the assignee, that each value named exists, and that no two tags to apply have the same
/// name (FR-TAG-017); each Work Item is checked again in its own transaction. Returns the titles of those of `wiids` that exist, to name the refused ones.
async fn check_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (changes, wiids): (&Changes, &[u32]),
) -> Result<BTreeMap<u32, Title>, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let edit = &changes.edit;
    assignee_change::<B, R>(&mut *tx, central, grant.project.id, edit.assignee).await?;
    let mut to_apply = Vec::with_capacity(changes.add.len());
    for (field, ids) in [("add_tags", &changes.add), ("remove_tags", &changes.remove)] {
        for id in ids {
            let tag = tags::get::<B, P::Tags>(repositories.tags(), Some(&mut *tx), name, id)
                .await?
                .ok_or_else(|| missing(field))?;
            if !changes.remove.contains(id) {
                to_apply.push(tag);
            }
        }
    }
    tag_names::refuse_same_name(&to_apply)?;
    if let Some(Some(id)) = edit.sprint
        && !sprints::exists::<B, P::Sprints>(repositories.sprints(), Some(&mut *tx), name, &id)
            .await?
    {
        return Err(missing("sprint").into());
    }
    if let Some(Some(id)) = edit.release
        && !releases::exists::<B, P::Releases>(repositories.releases(), Some(&mut *tx), name, &id)
            .await?
    {
        return Err(missing("release").into());
    }
    if let Some(Some(id)) = edit.parent
        && !work_items::exists::<B, P::WorkItems>(
            repositories.work_items(),
            Some(&mut *tx),
            name,
            &id,
        )
        .await?
    {
        return Err(missing("parent").into());
    }
    let ids: Vec<WorkItemId> = wiids
        .iter()
        .filter_map(|id| WorkItemId::new(*id).ok())
        .collect();
    Ok(
        calls::work_items_by_ids::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            &ids,
        )
        .await?
        .into_iter()
        .map(|item| (item.id.get(), item.title))
        .collect(),
    )
}

/// Makes `changes` to the Work Item `id`, all or none, in the lock order of L3: the boards and
/// columns when its cards can move, the Sprints and Releases, the Work Item, those its rules
/// depend on, then the tags. What is already so changes nothing (FR-VIEW-100).
async fn edit_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: WorkItemId,
    changes: &Changes,
) -> Result<(), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let edit = &changes.edit;
    let new_assignee =
        assignee_change::<B, R>(&mut *tx, central, grant.project.id, edit.assignee).await?;
    let boards = if changes.state.is_some() || changes.names_tags() {
        repositories
            .cards()
            .lock_boards::<B>(&mut *tx, name)
            .await?
    } else {
        Vec::new()
    };
    let mut assigned = lock_assigned::<B, P>(
        &mut *tx,
        repositories,
        name,
        id,
        edit.sprint.flatten(),
        edit.release.flatten(),
    )
    .await?;
    let before = assigned.item.clone();
    if changes.state.is_some()
        && let Some(Some(parent)) = edit.parent
    {
        // L3: the new parent, a Work Item row, before the `blockings` rows of a state change;
        // `edit_locked` reads it under this lock.
        work_items::get_locked::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            &parent,
            LockMode::Shared,
        )
        .await?;
    }
    // FR-VIEW-101: the state changes first.
    let mut closed_at = None;
    match (changes.state, before.closeddt()) {
        (Some(WorkItemState::Closed), None) => {
            closed_at = Some(
                close_locked::<B, P, C>(&mut *tx, repositories, name, &mut assigned.item, clock)
                    .await?,
            );
        }
        (Some(WorkItemState::Open), Some(_)) => {
            reopen_locked::<B, P>(&mut *tx, repositories, name, &mut assigned).await?;
        }
        _ => {}
    }
    edit_locked::<B, P>(
        &mut *tx,
        repositories,
        name,
        &mut assigned,
        edit,
        new_assignee,
    )
    .await?;
    let (tags_before, tags_after) = if changes.names_tags() {
        change_tags::<B, P>(&mut *tx, repositories, name, id, changes).await?
    } else {
        Default::default()
    };
    write_changes::<B, P>(
        tx,
        repositories,
        caller,
        (name, &boards),
        (&before, &assigned.item),
        (&tags_before, &tags_after),
        // L9: the instant of the close, else the one after the deciding locks.
        closed_at.unwrap_or_else(|| clock.now()),
    )
    .await
}

/// Applies the tags to add and removes those to remove, which win over the first (FR-VIEW-101):
/// S on each tag named, ascending, then on the range of the name of each one to apply, X on the
/// tag set of the Work Item (L3, L8), then the rows that differ. Each tag applied ends as the only
/// one of its name, also where the Work Item had it already (FR-TAG-016, FR-TAG-020). Two tags to
/// apply that a rename gave the same name after the whole operation was checked refuse this Work
/// Item (FR-TAG-017). Returns the set before and after.
async fn change_tags<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    id: WorkItemId,
    changes: &Changes,
) -> Result<TagSets, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut to_apply = Vec::with_capacity(changes.add.len());
    for tag in changes.add.union(&changes.remove) {
        let row = lock_tag::<B, P>(&mut *tx, repositories, name, *tag).await?;
        if !changes.remove.contains(tag) {
            to_apply.push(row);
        }
    }
    let applied = tag_names::lock_applied::<B, P>(&mut *tx, repositories, name, &to_apply).await?;
    tag_names::change::<B, P>(tx, repositories, name, id, &applied, &changes.remove).await
}
