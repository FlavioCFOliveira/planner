//! The bulk edit of Work Items, and what it admits for their kinds (FR-VIEW-096, FR-VIEW-098…105;
//! data-integrity-and-concurrency.md, Other composite operations, Bulk edit).
//!
//! The bulk assignment and unassignment of a Sprint or a Release (`bulk_assignment`) are bulk
//! edits of that one field (FR-SPR-025…029, FR-REL-022…026).
//!
//! Not all-or-nothing: one transaction checks what refuses the operation as a whole, then each
//! Work Item is updated in a transaction of its own,
//! under the rules and the locks of the operations on one Work Item ([`crate::internal::work_item_edit`]): the
//! state first, then the fields, then the tags, with one `modify` entry for all of them.
//!
//! The order of the Work Items does not matter (FR-VIEW-101). A refusal that another Work Item
//! can lift names it: an open child or blocking Issue of a close, a closed parent or blocked Work
//! Item of a reopen. So a refused Work Item is tried again after a pass that accepted one of
//! those its refusal names, until a pass accepts none. Every Work Item moves to the same state, so
//! an accepted one never makes another be refused, and the reason left is the one that stands.

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditChange, BulkEditFailure, BulkEditFields, BulkEditInput,
    BulkEditItem, BulkEditParents, BulkEditRefusal, BulkEditResult, MAX_BULK_ITEMS, UserInput,
    WorkItemState,
};
use planner_business_contracts::error::{
    BusinessError, Code, ErrorExtension, ErrorKind, FieldCode, FieldError,
};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::source::IDataSource;
use planner_domain::entities::{Tag, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, TagId, WorkItemId};
use planner_domain::values::{ProjectName, Title};

use crate::internal::assignment::{self, Plan};
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::designators::{self, NO_SUCH_TAG, NamedTags, NamedUser, no_tags};
use crate::internal::input::{Fields, project_path, trimmed, work_item_path};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::{releases, sprints, tags, work_items};
use crate::internal::refusal::{conflict, not_found, reference_not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tag_names::{self, TagSets};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_write};
use crate::internal::work_item_edit::{
    Edit, assignee_change, close_locked, edit_locked, kind_input, lock_assigned, reopen_locked,
    state_change_mode, write_changes,
};

/// The requirement of the refusals of the whole operation.
const WHOLE: &str = "FR-VIEW-102";

/// The Sprint or the Release of a bulk assignment, by the id of its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// `…/sprints/{id}/assign|unassign`.
    Sprint(u16),
    /// `…/releases/{id}/assign|unassign`.
    Release(u16),
}

/// The direction of a bulk assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// To the target (FR-SPR-025, FR-REL-022).
    Assign,
    /// Out of the target (FR-SPR-026, FR-REL-023).
    Unassign,
}

impl Target {
    /// Refuses to take `item` out of this target when it is in another one, which the request does
    /// not name (FR-SPR-026, FR-REL-023).
    fn check_leaves(self, item: &WorkItem) -> Result<(), BusinessError> {
        let (code, requirement, what, id, current) = match self {
            Self::Sprint(id) => (
                Code::SprNotAssigned,
                "FR-SPR-026",
                "Sprint",
                id,
                item.sprint().map(SprintId::get),
            ),
            Self::Release(id) => (
                Code::RelNotAssigned,
                "FR-REL-023",
                "Release",
                id,
                item.release().map(ReleaseId::get),
            ),
        };
        match current {
            Some(other) if other != id => Err(conflict(
                code,
                requirement,
                &format!("The Work Item is not assigned to {what} {id}, but to {what} {other}."),
            )),
            _ => Ok(()),
        }
    }
}

/// The changes of a bulk edit, the same for each Work Item.
#[derive(Debug)]
struct Changes {
    /// The Work Items, in request order, each once.
    wiids: Vec<u32>,
    state: Option<WorkItemState>,
    /// The parent, the Sprint, the Release and the assignee.
    edit: Edit,
    /// The tags to add and to remove, as given.
    add: Vec<String>,
    remove: Vec<String>,
    /// The target of a bulk assignment, which is that change of `edit`.
    place: Option<(Target, Direction)>,
}

/// The Work Items that `given` names: at least one, at most 100, each once (FR-VIEW-098,
/// FR-VIEW-102). Too many are the one refusal, returned at once; the others go to `fields`.
fn named_items(fields: &mut Fields, given: &[String]) -> Result<Vec<u32>, BusinessError> {
    if given.len() > MAX_BULK_ITEMS as usize {
        return Err(BusinessError::validation(
            format!("A bulk edit names at most {MAX_BULK_ITEMS} Work Items."),
            vec![
                FieldError::new("wiids", FieldCode::LimitExceeded, "FR-VIEW-098")
                    .with_limit(MAX_BULK_ITEMS),
            ],
        ));
    }
    let mut seen = BTreeSet::new();
    let wiids: Vec<u32> = fields.numbers("wiids", given, WHOLE);
    let repeated: Vec<u32> = wiids
        .iter()
        .copied()
        .filter(|id| !seen.insert(*id))
        .collect();
    if given.is_empty() {
        fields.refuse("wiids", FieldCode::Required, WHOLE);
    } else if !repeated.is_empty() {
        fields.push(FieldError::new("wiids", FieldCode::Repeated, WHOLE).with_duplicates(repeated));
    }
    Ok(wiids)
}

/// Whether `value` is a change of the number of a field: a number or none, but not an empty text.
fn is_change(value: Option<&Option<String>>) -> bool {
    value.is_some_and(|text| text.as_deref().is_none_or(|t| !t.trim().is_empty()))
}

impl Changes {
    /// Parses `input`: how many Work Items it names, each once, a known state and at least one
    /// change (FR-VIEW-098, FR-VIEW-102). An empty value is no change (FR-PLT-006), and a state given
    /// with no value is refused (FR-PLT-038). The change of the assignee comes apart, for the caller
    /// to give its user id.
    #[allow(
        clippy::option_option,
        clippy::type_complexity,
        reason = "as a PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    fn parse(input: &BulkEditInput) -> Result<(Self, Option<Option<NamedUser>>), BusinessError> {
        let mut fields = Fields::new();
        let wiids = named_items(&mut fields, &input.wiids)?;
        // An empty text is what the form sends when nothing is chosen (FR-VIEW-095); `null` asks to
        // clear the state, which cannot be cleared.
        if input.state == Some(None) {
            fields.refuse("state", FieldCode::Required, WHOLE);
        }
        let state = trimmed(input.state.as_ref().and_then(Option::as_deref)).and_then(|text| {
            let state = WorkItemState::from_literal(text);
            if state.is_none() {
                fields.refuse("state", FieldCode::Malformed, "FR-VIEW-095");
            }
            state
        });
        let assignee = match input.assignee.as_ref() {
            None => None,
            Some(None) => Some(None),
            Some(user) => fields
                .user("assignee", user.as_ref(), "FR-WI-028")
                .map(Some),
        };
        let assigns = match &input.assignee {
            None => false,
            Some(Some(UserInput::Id(id))) => !id.trim().is_empty(),
            // An empty text is refused, since it could be no `email`.
            Some(None | Some(UserInput::IdOrEmail(_))) => true,
        };
        let sprint = change(&mut fields, "sprint", input.sprint.as_ref(), "FR-SPR-010");
        let release = change(&mut fields, "release", input.release.as_ref(), "FR-REL-006");
        let parent = change(&mut fields, "parent", input.parent.as_ref(), "FR-WI-015");
        if input
            .state
            .as_ref()
            .is_none_or(|state| state.as_ref().is_some_and(|text| text.trim().is_empty()))
            && !assigns
            && ![&input.sprint, &input.release, &input.parent]
                .into_iter()
                .any(|value| is_change(value.as_ref()))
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
            Some(Some(id)) => Some(Some(
                WorkItemId::new(id).map_err(|_| missing("parent", id))?,
            )),
        };
        let changes = Self {
            wiids,
            state,
            edit: Edit {
                parent,
                sprint: sprint.map(|s: Option<u16>| s.map(SprintId::new)),
                release: release.map(|r: Option<u16>| r.map(ReleaseId::new)),
                ..Edit::default()
            },
            add: input.add_tags.clone(),
            remove: input.remove_tags.clone(),
            place: None,
        };
        Ok((changes, assignee))
    }

    /// The change of the Sprint or the Release that a bulk assignment is.
    fn of_assignment(
        input: &BulkAssignmentInput,
        place: (Target, Direction),
    ) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let wiids = named_items(&mut fields, input.wiids.as_deref().unwrap_or_default())?;
        fields.finish()?;
        let (target, direction) = place;
        let to = |id| (direction == Direction::Assign).then_some(id);
        let mut edit = Edit::default();
        match target {
            Target::Sprint(id) => edit.sprint = Some(to(id).map(SprintId::new)),
            Target::Release(id) => edit.release = Some(to(id).map(ReleaseId::new)),
        }
        Ok(Self {
            wiids,
            state: None,
            edit,
            add: Vec::new(),
            remove: Vec::new(),
            place: Some(place),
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
fn change<T: TryFrom<u64>>(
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

/// The refusal of the whole operation because `id`, the value of `field`, does not exist in the
/// project.
fn missing(field: &'static str, id: u32) -> BusinessError {
    let given = id.to_string();
    reference_not_found(&format!(
        "The value {given} of {field} does not exist in the project."
    ))
    .with_requirement(WHOLE)
    .with_extension(ErrorExtension::MissingReference {
        field,
        given: vec![given],
    })
}

/// The refusal of the whole operation because the tags `given` in `field` do not exist in the
/// project: that of every request that names a tag (FR-TAG-021), with its field.
fn missing_tags(field: &'static str, given: Vec<String>) -> BusinessError {
    no_tags(given.clone(), NO_SUCH_TAG)
        .with_extension(ErrorExtension::MissingReference { field, given })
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
    let (mut changes, assignee) = Changes::parse(input)?;
    changes.edit.assignee = match assignee {
        Some(Some(user)) => Some(Some(deps.assignee_id(caller, project, user).await?)),
        Some(None) => Some(None),
        None => None,
    };
    run(deps, caller, &name, &changes).await
}

/// The bulk edit that assigns the Work Items of `input` to the Sprint or the Release `target` of
/// the project `project`, or takes them out of it (module documentation). The target is that of the
/// path: `NOT_FOUND` when it does not exist.
pub(crate) async fn bulk_assignment<B, D, C, R, P>(
    deps: &ProjectDeps<B, D, C, R, P>,
    caller: &Caller,
    project: &str,
    place: (Target, Direction),
    input: &BulkAssignmentInput,
) -> Result<BulkEditResult, BusinessError>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let name = project_path(project)?;
    let changes = Changes::of_assignment(input, place)?;
    run(deps, caller, &name, &changes).await
}

/// Makes `changes` to each of their Work Items (module documentation).
async fn run<B, D, C, R, P>(
    deps: &ProjectDeps<B, D, C, R, P>,
    caller: &Caller,
    name: &ProjectName,
    changes: &Changes,
) -> Result<BulkEditResult, BusinessError>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let (central, clock, repositories) = (&*deps.central, &*deps.clock, &*deps.project);
    let Checked { titles, tags } = deps
        .write_runner()
        .run(|mut tx| async move {
            let result = check_in_tx::<B, C, R, P>(
                &mut tx,
                (central, clock, repositories),
                caller,
                name,
                changes,
            )
            .await;
            (tx, result)
        })
        .await?;
    let tags = &tags;
    let mut accepted: Accepted = BTreeMap::new();
    let mut refused: BTreeMap<u32, BusinessError> = BTreeMap::new();
    let mut failed = None;
    let mut todo = changes.wiids.clone();
    'passes: while !todo.is_empty() {
        let mut news = BTreeSet::new();
        for wiid in todo {
            let outcome = match work_item_path(wiid) {
                Err(error) => Err(error),
                Ok(id) => deps
                    .write_runner()
                    .run(|mut tx| async move {
                        let result = edit_in_tx::<B, C, R, P>(
                            &mut tx,
                            (central, clock, repositories),
                            caller,
                            name,
                            id,
                            (changes, tags),
                        )
                        .await;
                        (tx, result)
                    })
                    .await
                    .map(|edited| (id, edited)),
            };
            match outcome {
                Ok(edited) => {
                    refused.remove(&wiid);
                    accepted.insert(wiid, edited);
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

    Ok(result_of(
        &changes.wiids,
        &titles,
        (accepted, refused, failed),
    ))
}

/// The Work Items accepted, by id.
type Accepted = BTreeMap<u32, (WorkItemId, Edited)>;

/// The outcome of the Work Items `wiids`, each list in their order: those accepted, those refused and
/// the one at which the operation failed, if it did; the others were not reached.
fn result_of(
    wiids: &[u32],
    titles: &BTreeMap<u32, Title>,
    (mut accepted, mut refused, failed): (
        Accepted,
        BTreeMap<u32, BusinessError>,
        Option<(u32, BusinessError)>,
    ),
) -> BulkEditResult {
    let item = |wiid: u32| BulkEditItem {
        wiid,
        title: titles.get(&wiid).cloned(),
    };
    let mut result = BulkEditResult::default();
    let mut not_reached = Vec::new();
    for &wiid in wiids {
        if let Some((id, edited)) = accepted.remove(&wiid) {
            match edited {
                Edited::Changed { replaced } => {
                    result.changed.push(BulkEditChange { id, replaced });
                }
                Edited::Unchanged => result.unchanged.push(id),
            }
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
    result
}

/// What [`check_in_tx`] read.
struct Checked {
    /// The titles of the Work Items that exist, to name those refused.
    titles: BTreeMap<u32, Title>,
    /// The tags named.
    tags: Tags,
}

/// The tags of the changes, by id.
#[derive(Default)]
struct Tags {
    add: NamedTags,
    remove: NamedTags,
}

/// What a bulk edit did to an accepted Work Item.
enum Edited {
    /// Something changed.
    Changed {
        /// The tags removed because they have the name of one applied (FR-TAG-016).
        replaced: Vec<Tag>,
    },
    /// Everything was already so (FR-VIEW-100).
    Unchanged,
}

/// The checks that refuse the operation as a whole (FR-VIEW-098, FR-VIEW-102): the permission to
/// write, the assignee, that each value named exists, and that no two tags to apply have the same
/// name (FR-TAG-017); each Work Item is checked again in its own transaction.
async fn check_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    changes: &Changes,
) -> Result<Checked, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let edit = &changes.edit;
    assignee_change::<B, R>(&mut *tx, central, grant.project.id, edit.assignee).await?;
    let mut read = async |field, given: &[String]| -> Result<(NamedTags, Vec<Tag>), OpError> {
        let (named, rows, absent) =
            designators::read_tags::<B, P>(&mut *tx, repositories, name, given).await?;
        if absent.is_empty() {
            Ok((named, rows))
        } else {
            Err(missing_tags(field, absent).into())
        }
    };
    let (add, mut to_apply) = read("add_tags", &changes.add).await?;
    let (remove, _) = read("remove_tags", &changes.remove).await?;
    to_apply.retain(|tag| !remove.contains_key(&tag.id));
    tag_names::refuse_same_name(&to_apply)?;
    // The Sprint and the Release named: by the path of a bulk assignment, or by the changes.
    let (sprint, release) = match changes.place {
        Some((Target::Sprint(id), _)) => (Some(SprintId::new(id)), None),
        Some((Target::Release(id), _)) => (None, Some(ReleaseId::new(id))),
        None => (edit.sprint.flatten(), edit.release.flatten()),
    };
    if let Some(id) = sprint
        && !sprints::exists::<B, P::Sprints>(repositories.sprints(), Some(&mut *tx), name, &id)
            .await?
    {
        return Err(match changes.place {
            Some(_) => not_found("The Sprint does not exist."),
            None => missing("sprint", id.get().into()),
        }
        .into());
    }
    if let Some(id) = release
        && !releases::exists::<B, P::Releases>(repositories.releases(), Some(&mut *tx), name, &id)
            .await?
    {
        return Err(match changes.place {
            Some(_) => not_found("The Release does not exist."),
            None => missing("release", id.get().into()),
        }
        .into());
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
        return Err(missing("parent", id.get()).into());
    }
    let ids: Vec<WorkItemId> = changes
        .wiids
        .iter()
        .filter_map(|id| WorkItemId::new(*id).ok())
        .collect();
    let items = calls::work_items_by_ids::<B, P::WorkItems>(
        repositories.work_items(),
        &mut *tx,
        name,
        &ids,
    )
    .await?;
    Ok(Checked {
        titles: items
            .into_iter()
            .map(|item| (item.id.get(), item.title))
            .collect(),
        tags: Tags { add, remove },
    })
}

/// Makes `changes` to the Work Item `id`, all or none, in the lock order of L3: the relations when
/// its state or its parent changes, the Sprints and Releases, the Work Item, those its rules
/// depend on, the tags, then the columns its cards enter. What is already so changes nothing (FR-VIEW-100).
async fn edit_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: WorkItemId,
    (changes, tags): (&Changes, &Tags),
) -> Result<Edited, OpError>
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
        repositories.cards().boards::<B>(&mut *tx, name).await?
    } else {
        Vec::new()
    };
    let mut assigned = lock_assigned::<B, P>(
        &mut *tx,
        repositories,
        name,
        id,
        (edit.sprint.flatten(), edit.release.flatten()),
        |item| {
            // L12: a parent changed, or the state.
            if edit.parent.is_some() {
                return Some(LockMode::Exclusive);
            }
            let closed = item.closeddt().is_some();
            let to_closed = changes.state? == WorkItemState::Closed;
            state_change_mode(closed, to_closed)
        },
    )
    .await?;
    if let Some((target, Direction::Unassign)) = changes.place {
        target.check_leaves(&assigned.item)?;
    }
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
        change_tags::<B, P>(&mut *tx, repositories, name, id, tags).await?
    } else {
        Default::default()
    };
    // Their rows stay: only what applied them to the Work Item is gone.
    let mut replaced = Vec::new();
    for old in tags_before.difference(&tags_after) {
        if !tags.remove.contains_key(old) {
            replaced.extend(
                tags::get::<B, P::Tags>(repositories.tags(), Some(&mut *tx), name, old).await?,
            );
        }
    }
    let written = write_changes::<B, P>(
        tx,
        repositories,
        caller,
        (name, &boards),
        (&before, &assigned.item),
        (&tags_before, &tags_after),
        // L9: the instant of the close, else the one after the deciding locks.
        closed_at.unwrap_or_else(|| clock.now()),
    )
    .await?;
    Ok(if written {
        Edited::Changed { replaced }
    } else {
        Edited::Unchanged
    })
}

/// Applies the tags to add and removes those to remove, which win over the first (FR-VIEW-101):
/// S on each tag named, ascending, then on the range of the name of each one to apply, X on the
/// tag set of the Work Item (L3, L8), then the rows that differ. Each tag applied ends as the only
/// one of its name, also where the Work Item had it already (FR-TAG-016, FR-TAG-020). A tag that was
/// deleted, or renamed so that its written form names it no more, and two tags to apply that a rename
/// gave the same name, after the whole operation was checked, refuse this Work Item (FR-TAG-017,
/// FR-TAG-021). Returns the set before and after.
async fn change_tags<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    id: WorkItemId,
    tags: &Tags,
) -> Result<TagSets, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut to_apply = Vec::with_capacity(tags.add.len());
    let named: BTreeSet<TagId> = tags.add.keys().chain(tags.remove.keys()).copied().collect();
    for tag in named {
        let given: Vec<&str> = [tags.add.get(&tag), tags.remove.get(&tag)]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let row =
            designators::lock_named::<B, P>(&mut *tx, repositories, name, tag, &given).await?;
        if !tags.remove.contains_key(&tag) {
            to_apply.push(row);
        }
    }
    let removed = tags.remove.keys().copied().collect();
    let applied = tag_names::lock_applied::<B, P>(&mut *tx, repositories, name, &to_apply).await?;
    tag_names::change::<B, P>(tx, repositories, name, id, &applied, &removed).await
}
