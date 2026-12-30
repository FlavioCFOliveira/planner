//! Fakes of the repositories of the project databases `planner_<project>`. A call on a project
//! whose database does not exist, or whose runtime grants are revoked, fails with
//! `DataError::Other`, as the server refuses it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, Page, PageRequest};
use planner_data::query::{AuditQuery, Condition, NameSearch, Search, WorkItemQuery};
use planner_data::repositories::{
    ActionCounts, ActivityFilter, ActivityKey, ActivityPage, AssignedTo, AssignedWorkItem,
    AuditPage, BlockingFilter, BoardCardFilter, BoardColumnFilter, BoardFilter, ChildProgress,
    CommentFilter, DatedWorkItem, IBlockingRepository, IBoardCardRepository,
    IBoardColumnRepository, IBoardRepository, ICommentRepository, IProjectAuditLogRepository,
    IProjectSettingsRepository, IReleaseRepository, ISprintRepository, ITagRepository,
    IWorkItemRepository, IWorkItemTagRepository, OpenWorkItem, ProjectAuditLogFilter,
    ProjectSettingsFilter, ReleaseCounts, ReleaseFilter, SprintCounts, SprintFilter, TagCounts,
    TagFilter, WorkItemCount, WorkItemEnds, WorkItemFilter, WorkItemTagFilter,
};
use planner_domain::entities::{
    AuditEntry, Blocking, BlockingKey, Board, BoardCard, BoardCardKey, BoardColumn, Comment,
    NewAuditEntry, NewBoard, NewBoardColumn, NewComment, NewRelease, NewSprint, NewTag,
    NewWorkItem, ProjectSettings, Release, Sprint, Tag, WorkItem, WorkItemTag, WorkItemTagKey,
};
use planner_domain::enums::{
    AuditAction, BoardColumnKind, ProjectAuditEntity, ReleaseState, SprintState, TagType,
};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ReleaseId, SprintId, TagId, UserId, WorkItemId,
};
use planner_domain::values::{ProjectName, TagName, TagValue};

use super::central::{audit_page, clone_rows, insert_audit};
use super::state::{
    BoardRow, ProjectDb, State, check_work_item_references, delete_board, delete_board_column,
    delete_tag, delete_work_item, is_issue, require, restrict, same_name, small, unique,
};
use super::view::{View, check_limit, filtered, impl_read, interval, page_of};
use super::{FakeBackend, FakeData, Faults, Tx, fake_common, other};

/// Declares a fake project repository struct with its `new` and `fail_next`.
macro_rules! fake_repository {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone)]
        pub struct $name {
            data: FakeData,
            faults: Faults,
        }

        fake_common!($name);
    };
}

// --- project_settings ------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IProjectSettingsRepository`] (`planner_<project>`.`project_settings`): the row
    /// `id = 1` written by [`super::FakeProjectProvisioner`].
    FakeProjectSettingsRepository
);

impl IRepository for FakeProjectSettingsRepository {
    type Scope = ProjectName;
    type Id = ();
    type Entity = ProjectSettings;
    type Filter = ProjectSettingsFilter;
}

impl View for FakeProjectSettingsRepository {
    type Key = ();
    const TABLE: &'static str = "project_settings";

    fn key((): &()) {}

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<((), ProjectSettings)>, DataError> {
        Ok(state
            .project(scope)?
            .settings
            .iter()
            .map(|s| ((), s.clone()))
            .collect())
    }

    fn matches(_: &State, _: &ProjectName, _: &ProjectSettings, _: &ProjectSettingsFilter) -> bool {
        true
    }
}

impl_read!(FakeProjectSettingsRepository);

impl IUpdateRepository<FakeBackend> for FakeProjectSettingsRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &ProjectSettings,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            match db.settings.as_mut() {
                Some(stored) => {
                    // Mutable: description (R6).
                    stored.desc.clone_from(&entity.desc);
                    Ok(true)
                }
                None => Ok(false),
            }
        })
    }
}

impl IProjectSettingsRepository<FakeBackend> for FakeProjectSettingsRepository {}

// --- sprints ---------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`ISprintRepository`] (`planner_<project>`.`sprints`).
    FakeSprintRepository
);

impl IRepository for FakeSprintRepository {
    type Scope = ProjectName;
    type Id = SprintId;
    type Entity = Sprint;
    type Filter = SprintFilter;
}

impl View for FakeSprintRepository {
    type Key = SprintId;
    const TABLE: &'static str = "sprints";

    fn key(id: &SprintId) -> SprintId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(SprintId, Sprint)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.sprints.rows))
    }

    fn matches(_: &State, _: &ProjectName, sprint: &Sprint, filter: &SprintFilter) -> bool {
        filter.state.is_none_or(|state| sprint.state() == state)
            && finds(filter.search.as_ref(), &sprint.id, sprint.name().as_str())
    }
}

impl_read!(FakeSprintRepository);

/// `uq_sprints_name` and `uq_sprints_one_active` for `sprint`, ignoring the row `id`.
fn check_sprint_keys(
    db: &ProjectDb,
    id: Option<SprintId>,
    sprint: &Sprint,
) -> Result<(), DataError> {
    let others = || db.sprints.rows.values().filter(move |s| Some(s.id) != id);
    if others().any(|s| same_name(s.name().as_str(), sprint.name().as_str())) {
        return Err(unique("uq_sprints_name"));
    }
    if sprint.state() == SprintState::Active && others().any(|s| s.state() == SprintState::Active) {
        return Err(unique("uq_sprints_one_active"));
    }
    Ok(())
}

impl ICreateRepository<FakeBackend> for FakeSprintRepository {
    type New = NewSprint;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewSprint,
    ) -> Result<SprintId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let probe = Sprint::restore(
                SprintId::new(0),
                new.name().clone(),
                new.goal().cloned(),
                new.startdt(),
                new.enddt(),
                new.state(),
            );
            check_sprint_keys(db, None, &probe)?;
            let id = db.sprints.next_id(|n| small(n).map(SprintId::new))?;
            db.sprints.rows.insert(
                id,
                Sprint::restore(
                    id,
                    new.name().clone(),
                    new.goal().cloned(),
                    new.startdt(),
                    new.enddt(),
                    new.state(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeSprintRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Sprint,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.sprints.rows.contains_key(&entity.id) {
                return Ok(false);
            }
            check_sprint_keys(db, Some(entity.id), entity)?;
            // Mutable: name, goal, startdt, enddt, state (R6): every column but the id.
            db.sprints.rows.insert(entity.id, entity.clone());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeSprintRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &SprintId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.sprints.rows.contains_key(id) {
                return Ok(false);
            }
            let referenced = db.work_items.rows.values().any(|w| w.sprint() == Some(*id));
            restrict(referenced, "fk_work_items_sprint")?;
            db.sprints.rows.remove(id);
            Ok(true)
        })
    }
}

impl ISprintRepository<FakeBackend> for FakeSprintRepository {
    async fn get_active(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Option<Sprint>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .sprints
                .rows
                .values()
                .find(|s| s.state() == SprintState::Active)
                .cloned())
        })
    }

    async fn lock_active(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        _: LockMode,
    ) -> Result<Option<SprintId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .project(project)?
                .sprints
                .rows
                .values()
                .find(|s| s.state() == SprintState::Active)
                .map(|s| s.id))
        })
    }

    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &SprintFilter,
    ) -> Result<SprintCounts, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = SprintCounts::default();
            for (_, sprint) in filtered::<Self>(state, project, filter)? {
                match sprint.state() {
                    SprintState::Planned => counts.planned += 1,
                    SprintState::Active => counts.active += 1,
                    SprintState::Closed => counts.closed += 1,
                }
            }
            Ok(counts)
        })
    }
}

// --- releases --------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IReleaseRepository`] (`planner_<project>`.`releases`).
    FakeReleaseRepository
);

impl IRepository for FakeReleaseRepository {
    type Scope = ProjectName;
    type Id = ReleaseId;
    type Entity = Release;
    type Filter = ReleaseFilter;
}

impl View for FakeReleaseRepository {
    type Key = ReleaseId;
    const TABLE: &'static str = "releases";

    fn key(id: &ReleaseId) -> ReleaseId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(ReleaseId, Release)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.releases.rows))
    }

    fn matches(_: &State, _: &ProjectName, release: &Release, filter: &ReleaseFilter) -> bool {
        filter.state.is_none_or(|state| release.state() == state)
            && finds(filter.search.as_ref(), &release.id, release.name().as_str())
    }
}

impl_read!(FakeReleaseRepository);

/// `uq_releases_name` for `name`, ignoring the row `id`.
fn check_release_name(db: &ProjectDb, id: Option<ReleaseId>, name: &str) -> Result<(), DataError> {
    if db
        .releases
        .rows
        .values()
        .any(|r| Some(r.id) != id && same_name(r.name().as_str(), name))
    {
        Err(unique("uq_releases_name"))
    } else {
        Ok(())
    }
}

impl ICreateRepository<FakeBackend> for FakeReleaseRepository {
    type New = NewRelease;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewRelease,
    ) -> Result<ReleaseId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            check_release_name(db, None, new.name().as_str())?;
            let id = db.releases.next_id(|n| small(n).map(ReleaseId::new))?;
            db.releases.rows.insert(
                id,
                Release::restore(
                    id,
                    new.name().clone(),
                    new.desc().cloned(),
                    new.plandt(),
                    new.releaseddt(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeReleaseRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Release,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.releases.rows.contains_key(&entity.id) {
                return Ok(false);
            }
            check_release_name(db, Some(entity.id), entity.name().as_str())?;
            // Mutable: name, description, plandt, releaseddt (R6): every column but the id.
            db.releases.rows.insert(entity.id, entity.clone());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeReleaseRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &ReleaseId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.releases.rows.contains_key(id) {
                return Ok(false);
            }
            let referenced = db
                .work_items
                .rows
                .values()
                .any(|w| w.release() == Some(*id));
            restrict(referenced, "fk_work_items_release")?;
            db.releases.rows.remove(id);
            Ok(true)
        })
    }
}

impl IReleaseRepository<FakeBackend> for FakeReleaseRepository {
    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &ReleaseFilter,
    ) -> Result<ReleaseCounts, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = ReleaseCounts::default();
            for (_, release) in filtered::<Self>(state, project, filter)? {
                match release.state() {
                    ReleaseState::Unreleased => counts.unreleased += 1,
                    ReleaseState::Released => counts.released += 1,
                }
            }
            Ok(counts)
        })
    }
}

// --- work_items ------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IWorkItemRepository`] (`planner_<project>`.`work_items`). Deleting a Work Item
    /// that still has children fails (`fk_work_items_parent`, `RESTRICT`); its blockings, tag
    /// assignments, comments and board cards are deleted with it (`CASCADE`).
    FakeWorkItemRepository
);

impl IRepository for FakeWorkItemRepository {
    type Scope = ProjectName;
    type Id = WorkItemId;
    type Entity = WorkItem;
    type Filter = WorkItemFilter;
}

/// Whether `item` meets `filter` (the conditions of `_model.jinja`).
fn work_item_matches(item: &WorkItem, filter: &WorkItemFilter) -> bool {
    filter.sprint.is_none_or(|s| item.sprint() == Some(s))
        && filter.release.is_none_or(|r| item.release() == Some(r))
        && filter
            .parent
            .is_none_or(|p| item.parent().is_some_and(|parent| parent.id == p))
}

/// Whether `search` finds the Sprint, the Release or the tag `id` named or written `name`; every one without a search.
pub(crate) fn finds<I: PartialEq>(search: Option<&NameSearch<I>>, id: &I, name: &str) -> bool {
    search.is_none_or(|search| match search {
        NameSearch::Name(text) => text_contains(name, text),
        NameSearch::Id(wanted) => id == wanted,
        NameSearch::Nothing => false,
    })
}

/// Whether `own`, a title or a name, contains `text`, ignoring letter case only (FR-VIEW-041). The MariaDB
/// collation `utf8mb4_uca1400_nopad_as_ci` also equates other tertiary differences (TOQ-053);
/// the fake compares lower-cased text, which covers the case-only examples.
fn text_contains(own: &str, text: &str) -> bool {
    own.to_lowercase().contains(&text.to_lowercase())
}

/// A count of fake rows, which a test never makes exceed `u32`.
fn fake_count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Refuses an empty list in a condition of `query`, as the data layer does (LA19).
fn check_query(query: &WorkItemQuery) -> Result<(), DataError> {
    let empty = query.conditions.iter().any(|c| match c {
        Condition::AssigneeNotIn(v) | Condition::AssigneeIn(v) => v.is_empty(),
        Condition::TagNoneOf(v) | Condition::TagAnyOf(v) => v.is_empty(),
        Condition::KindIn(v) | Condition::KindNotIn(v) => v.is_empty(),
        _ => false,
    });
    if empty {
        Err(DataError::InvalidInput {
            table: "work_items",
            column: "condition",
            rule: "non-empty list",
        })
    } else {
        Ok(())
    }
}

/// Whether `item` of `db` meets `query` (layered-architecture.md Work Item query).
fn query_matches(db: &ProjectDb, item: &WorkItem, query: &WorkItemQuery) -> bool {
    let tags: BTreeSet<TagId> = db
        .work_item_tags
        .rows
        .keys()
        .filter(|(w, _)| *w == item.id)
        .map(|(_, t)| *t)
        .collect();
    let released = |state: ReleaseState| {
        item.release()
            .and_then(|r| db.releases.rows.get(&r))
            .is_some_and(|r| r.state() == state)
    };
    let parent = item.parent().map(|p| p.id);
    let linked = |blocker, blocked| db.blockings.rows.contains_key(&(blocker, blocked));
    let condition = |c: &Condition| match c {
        Condition::AssigneeIs(u) => item.assignee() == Some(*u),
        Condition::AssigneeNotIn(us) => item.assignee().is_none_or(|a| !us.contains(&a)),
        Condition::AssigneeIn(us) => item.assignee().is_some_and(|a| us.contains(&a)),
        Condition::AssigneeNone => item.assignee().is_none(),
        Condition::AssigneeAny => item.assignee().is_some(),
        Condition::TagHas(t) => tags.contains(t),
        Condition::TagNoneOf(ts) => !ts.iter().any(|t| tags.contains(t)),
        Condition::TagAnyOf(ts) => ts.iter().any(|t| tags.contains(t)),
        Condition::TagNone => tags.is_empty(),
        Condition::TagAny => !tags.is_empty(),
        Condition::SprintIs(s) => item.sprint() == Some(*s),
        Condition::SprintNot(s) => item.sprint() != Some(*s),
        Condition::SprintNone => item.sprint().is_none(),
        Condition::SprintAny => item.sprint().is_some(),
        Condition::ReleaseIs(r) => item.release() == Some(*r),
        Condition::ReleaseNot(r) => item.release() != Some(*r),
        Condition::ReleaseNone => item.release().is_none(),
        Condition::ReleaseAny => item.release().is_some(),
        Condition::ReleaseStateIs(state) => released(*state),
        Condition::ReleaseStateNot(state) => !released(*state),
        Condition::KindIn(ks) => ks.contains(&item.kind()),
        Condition::KindNotIn(ks) => !ks.contains(&item.kind()),
        Condition::ParentIs(p) => parent == Some(*p),
        Condition::ParentNot(p) => parent != Some(*p),
        Condition::ParentNone => parent.is_none(),
        Condition::ParentAny => parent.is_some(),
        Condition::IdNot(id) => item.id != *id,
        Condition::NotBlocking(blocked) => !linked(item.id, *blocked),
        Condition::NotBlockedBy(blocker) => !linked(*blocker, item.id),
        Condition::Open => item.closeddt().is_none(),
        Condition::Closed => item.closeddt().is_some(),
        Condition::Never => false,
    };
    query.conditions.iter().all(condition)
        && query.search.as_ref().is_none_or(|search| match search {
            Search::Title(text) => text_contains(item.title.as_str(), text),
            Search::Id(id) => item.id == *id,
        })
}

impl View for FakeWorkItemRepository {
    type Key = WorkItemId;
    const TABLE: &'static str = "work_items";

    fn key(id: &WorkItemId) -> WorkItemId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(WorkItemId, WorkItem)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.work_items.rows))
    }

    fn matches(_: &State, _: &ProjectName, item: &WorkItem, filter: &WorkItemFilter) -> bool {
        work_item_matches(item, filter)
    }
}

impl_read!(FakeWorkItemRepository);

impl ICreateRepository<FakeBackend> for FakeWorkItemRepository {
    type New = NewWorkItem;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewWorkItem,
    ) -> Result<WorkItemId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let id = db.work_items.next_id(WorkItemId::new)?;
            let item = WorkItem::restore(
                id,
                new.kind(),
                new.title().clone(),
                new.desc().clone(),
                new.parent(),
                new.planstart(),
                new.planend(),
                new.starteddt(),
                new.closeddt(),
                new.sprint(),
                new.release(),
                new.assignee(),
            );
            check_work_item_references(db, &item)?;
            db.work_items.rows.insert(id, item);
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeWorkItemRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &WorkItem,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let Some(stored) = db.work_items.rows.get(&entity.id) else {
                return Ok(false);
            };
            // Mutable: every column but the id and the kind (R6).
            let item = WorkItem::restore(
                entity.id,
                stored.kind(),
                entity.title.clone(),
                entity.desc.clone(),
                entity.parent(),
                entity.planstart,
                entity.planend,
                entity.starteddt,
                entity.closeddt(),
                entity.sprint(),
                entity.release(),
                entity.assignee(),
            );
            check_work_item_references(db, &item)?;
            db.work_items.rows.insert(entity.id, item);
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeWorkItemRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data
            .write(tx, |state| delete_work_item(state.project_mut(scope)?, *id))
    }
}

/// The rows of `ids` that exist, each once, in ascending id.
fn rows_by_ids<K: Ord + Copy, V: Clone>(rows: &BTreeMap<K, V>, ids: &[K]) -> Vec<V> {
    let ids: BTreeSet<K> = ids.iter().copied().collect();
    ids.iter().filter_map(|id| rows.get(id).cloned()).collect()
}

/// The ids of the open Work Items of `project` meeting `select`, in ascending id.
fn open_work_items(
    state: &State,
    project: &ProjectName,
    select: impl Fn(&WorkItem) -> bool,
) -> Result<Vec<WorkItemId>, DataError> {
    Ok(state
        .project(project)?
        .work_items
        .rows
        .values()
        .filter(|w| w.closeddt().is_none() && select(w))
        .map(|w| w.id)
        .collect())
}

impl IWorkItemRepository<FakeBackend> for FakeWorkItemRepository {
    async fn lock_open_children(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        parent: WorkItemId,
        _: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            open_work_items(state, project, |w| {
                w.parent().is_some_and(|p| p.id == parent)
            })
        })
    }

    async fn lock_open_of_sprint(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        sprint: SprintId,
        _: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            open_work_items(state, project, |w| w.sprint() == Some(sprint))
        })
    }

    async fn lock_open_of_release(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        release: ReleaseId,
        _: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            open_work_items(state, project, |w| w.release() == Some(release))
        })
    }

    async fn lock_ids_assigned(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        to: AssignedTo,
        _: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        let assigned = self.list_assigned(Some(tx), project, to).await?;
        Ok(assigned.iter().map(|w| w.id).collect())
    }

    async fn list_counts(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<WorkItemCount>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts: Vec<WorkItemCount> = Vec::new();
            for w in state.project(project)?.work_items.rows.values() {
                let one = WorkItemCount {
                    kind: w.kind(),
                    closed: w.closeddt().is_some(),
                    sprint: w.sprint(),
                    assigned: w.assignee().is_some(),
                    count: 1,
                };
                match counts
                    .iter_mut()
                    .find(|c| WorkItemCount { count: 1, ..**c } == one)
                {
                    Some(group) => group.count += 1,
                    None => counts.push(one),
                }
            }
            Ok(counts)
        })
    }

    async fn list_assigned(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        to: AssignedTo,
    ) -> Result<Vec<AssignedWorkItem>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .work_items
                .rows
                .values()
                .filter(|w| match to {
                    AssignedTo::Sprint(id) => w.sprint() == Some(id),
                    AssignedTo::Release(id) => w.release() == Some(id),
                })
                .map(|w| AssignedWorkItem {
                    id: w.id,
                    kind: w.kind(),
                    title: w.title.clone(),
                    closed: w.closeddt().is_some(),
                    assignee: w.assignee(),
                })
                .collect())
        })
    }

    async fn list_open_of_assignee(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        assignee: UserId,
    ) -> Result<Vec<OpenWorkItem>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .work_items
                .rows
                .values()
                .filter(|w| w.closeddt().is_none() && w.assignee() == Some(assignee))
                .map(|w| OpenWorkItem {
                    id: w.id,
                    planend: w.planend,
                    sprint: w.sprint(),
                })
                .collect())
        })
    }

    async fn list_view(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
        page: &PageRequest,
    ) -> Result<Page<WorkItem>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        check_query(query)?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let items = db
                .work_items
                .rows
                .values()
                .filter(|w| query_matches(db, w, query))
                .cloned()
                .collect();
            Ok(page_of(items, page))
        })
    }

    async fn count_view(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
    ) -> Result<u32, DataError> {
        self.faults.check()?;
        check_query(query)?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let items = db.work_items.rows.values();
            Ok(fake_count(
                items.filter(|w| query_matches(db, w, query)).count(),
            ))
        })
    }

    async fn list_dated(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &WorkItemFilter,
    ) -> Result<Vec<DatedWorkItem>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .work_items
                .rows
                .values()
                .filter(|w| Self::matches(state, project, w, filter))
                .map(|w| DatedWorkItem {
                    id: w.id,
                    title: w.title.clone(),
                    planstart: w.planstart,
                    planend: w.planend,
                    starteddt: w.starteddt,
                    closeddt: w.closeddt(),
                })
                .filter(|w| {
                    w.planstart.is_some()
                        || w.planend.is_some()
                        || w.starteddt.is_some()
                        || w.closeddt.is_some()
                })
                .collect())
        })
    }

    async fn child_progress(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        parents: &[WorkItemId],
    ) -> Result<Vec<ChildProgress>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let mut out: Vec<ChildProgress> = Vec::new();
            let wanted: BTreeSet<WorkItemId> = parents.iter().copied().collect();
            for parent in wanted {
                let children: Vec<&WorkItem> = db
                    .work_items
                    .rows
                    .values()
                    .filter(|w| w.parent().is_some_and(|p| p.id == parent))
                    .collect();
                if children.is_empty() {
                    continue;
                }
                let closed = children.iter().filter(|w| w.closeddt().is_some()).count();
                out.push(ChildProgress {
                    parent,
                    total: fake_count(children.len()),
                    closed: fake_count(closed),
                });
            }
            Ok(out)
        })
    }

    async fn list_assignees(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Vec<UserId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let ids: std::collections::BTreeSet<UserId> = state
                .project(project)?
                .work_items
                .rows
                .values()
                .filter_map(WorkItem::assignee)
                .collect();
            Ok(ids.into_iter().collect())
        })
    }

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[WorkItemId],
    ) -> Result<Vec<WorkItem>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(rows_by_ids(&state.project(project)?.work_items.rows, ids))
        })
    }

    async fn clear_parent_of_children(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        parent: WorkItemId,
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(project)?;
            for item in db.work_items.rows.values_mut() {
                if item.parent().is_some_and(|p| p.id == parent) {
                    item.set_parent(None)
                        .map_err(|e| other(format!("clear parent: {e}")))?;
                }
            }
            Ok(())
        })
    }
}

// --- blockings -------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IBlockingRepository`] (`planner_<project>`.`blockings`). The blocker must be an
    /// existing Issue (`fk_blockings_blocker`) and the blocked Work Item must exist
    /// (`fk_blockings_blocked`).
    FakeBlockingRepository
);

impl IRepository for FakeBlockingRepository {
    type Scope = ProjectName;
    type Id = BlockingKey;
    type Entity = Blocking;
    type Filter = BlockingFilter;
}

impl View for FakeBlockingRepository {
    type Key = (WorkItemId, WorkItemId);
    const TABLE: &'static str = "blockings";

    fn key(id: &BlockingKey) -> (WorkItemId, WorkItemId) {
        (id.blocker, id.blocked)
    }

    fn rows(
        state: &State,
        scope: &ProjectName,
    ) -> Result<Vec<((WorkItemId, WorkItemId), Blocking)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.blockings.rows))
    }

    fn matches(_: &State, _: &ProjectName, link: &Blocking, filter: &BlockingFilter) -> bool {
        filter
            .involving
            .is_none_or(|w| link.blocker() == w || link.blocked() == w)
    }
}

impl_read!(FakeBlockingRepository);

impl ICreateRepository<FakeBackend> for FakeBlockingRepository {
    type New = Blocking;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &Blocking,
    ) -> Result<BlockingKey, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let key = Self::key(&new.key());
            db.blockings.check_primary(&key)?;
            require(is_issue(db, new.blocker()), "fk_blockings_blocker")?;
            require(
                db.work_items.rows.contains_key(&new.blocked()),
                "fk_blockings_blocked",
            )?;
            db.blockings.rows.insert(key, *new);
            Ok(new.key())
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeBlockingRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BlockingKey,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state
                .project_mut(scope)?
                .blockings
                .rows
                .remove(&Self::key(id))
                .is_some())
        })
    }
}

impl IBlockingRepository<FakeBackend> for FakeBlockingRepository {
    async fn open_blocker_counts(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        blocked: &[WorkItemId],
    ) -> Result<Vec<(WorkItemId, u32)>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let wanted: BTreeSet<WorkItemId> = blocked.iter().copied().collect();
            let mut out = Vec::new();
            for wiid in wanted {
                let count = db
                    .blockings
                    .rows
                    .keys()
                    .filter(|(blocker, b)| {
                        *b == wiid
                            && db
                                .work_items
                                .rows
                                .get(blocker)
                                .is_some_and(|w| w.closeddt().is_none())
                    })
                    .count();
                if count > 0 {
                    out.push((wiid, fake_count(count)));
                }
            }
            Ok(out)
        })
    }

    async fn count_open_blocked(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<u32, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let open = |id: &WorkItemId| {
                let item = db.work_items.rows.get(id);
                item.is_some_and(|w| w.closeddt().is_none())
            };
            let blocked: BTreeSet<WorkItemId> = db
                .blockings
                .rows
                .keys()
                .filter(|(blocker, blocked)| open(blocker) && open(blocked))
                .map(|(_, blocked)| *blocked)
                .collect();
            Ok(fake_count(blocked.len()))
        })
    }

    async fn lock_links_of(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        wiid: WorkItemId,
        _: LockMode,
    ) -> Result<Vec<Blocking>, DataError> {
        // The fakes do not model locks: a locking read is a plain read (module documentation).
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .project(project)?
                .blockings
                .rows
                .iter()
                .filter(|&(&(blocker, blocked), _)| blocker == wiid || blocked == wiid)
                .map(|(_, link)| *link)
                .collect())
        })
    }

    async fn lock_open_blockers(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        blocked: WorkItemId,
        _: LockMode,
    ) -> Result<Vec<WorkItemId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            let db = state.project(project)?;
            Ok(db
                .blockings
                .rows
                .keys()
                .filter(|&&(_, b)| b == blocked)
                .map(|&(blocker, _)| blocker)
                .filter(|blocker| {
                    db.work_items
                        .rows
                        .get(blocker)
                        .is_some_and(|w| w.closeddt().is_none())
                })
                .collect())
        })
    }

    async fn lock_is_reachable(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        from: WorkItemId,
        to: WorkItemId,
        _: LockMode,
    ) -> Result<bool, DataError> {
        // The fakes do not model locks: a locking read is a plain read (module documentation).
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            let db = state.project(project)?;
            // The recursive CTE: the Work Items blocked by `from`, then those they block, …
            let mut reached = BTreeSet::new();
            let mut queue = VecDeque::from([from]);
            while let Some(blocker) = queue.pop_front() {
                for &(_, blocked) in db.blockings.rows.keys().filter(|&&(b, _)| b == blocker) {
                    if reached.insert(blocked) {
                        queue.push_back(blocked);
                    }
                }
            }
            Ok(reached.contains(&to))
        })
    }
}

// --- tags ------------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`ITagRepository`] (`planner_<project>`.`tags`). Deleting a tag deletes its
    /// assignments and its board columns with their cards (`CASCADE`).
    FakeTagRepository
);

impl IRepository for FakeTagRepository {
    type Scope = ProjectName;
    type Id = TagId;
    type Entity = Tag;
    type Filter = TagFilter;
}

impl View for FakeTagRepository {
    type Key = TagId;
    const TABLE: &'static str = "tags";

    fn key(id: &TagId) -> TagId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(TagId, Tag)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.tags.rows))
    }

    fn matches(_: &State, _: &ProjectName, tag: &Tag, filter: &TagFilter) -> bool {
        filter
            .tag_type
            .is_none_or(|tag_type| tag.tag_type() == tag_type)
            && finds(filter.search.as_ref(), &tag.id, &tag.written())
    }
}

impl_read!(FakeTagRepository);

/// `uq_tags_name_value` for `name` and `value`, ignoring the row `id`.
fn check_tag_key(
    db: &ProjectDb,
    id: Option<TagId>,
    name: &TagName,
    value: Option<&TagValue>,
) -> Result<(), DataError> {
    if db
        .tags
        .rows
        .values()
        .any(|t| Some(t.id) != id && t.name == *name && t.value.as_ref() == value)
    {
        Err(unique("uq_tags_name_value"))
    } else {
        Ok(())
    }
}

impl ICreateRepository<FakeBackend> for FakeTagRepository {
    type New = NewTag;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewTag,
    ) -> Result<TagId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            check_tag_key(db, None, new.name(), new.value())?;
            let id = db.tags.next_id(|n| small(n).map(TagId::new))?;
            db.tags.rows.insert(
                id,
                Tag {
                    id,
                    name: new.name().clone(),
                    value: new.value().cloned(),
                    color: new.color(),
                    desc: new.desc().cloned(),
                },
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeTagRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Tag,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.tags.rows.contains_key(&entity.id) {
                return Ok(false);
            }
            check_tag_key(db, Some(entity.id), &entity.name, entity.value.as_ref())?;
            // Mutable: name, value, color, description (R6): every column but the id.
            db.tags.rows.insert(entity.id, entity.clone());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeTagRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &TagId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data
            .write(tx, |state| Ok(delete_tag(state.project_mut(scope)?, *id)))
    }
}

impl ITagRepository<FakeBackend> for FakeTagRepository {
    async fn find_by_name_value(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        name: &TagName,
        value: Option<&TagValue>,
    ) -> Result<Option<Tag>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .tags
                .rows
                .values()
                .find(|t| t.name == *name && t.value.as_ref() == value)
                .cloned())
        })
    }

    async fn lock_ids_of_name(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        name: &TagName,
    ) -> Result<Vec<TagId>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .project(project)?
                .tags
                .rows
                .values()
                .filter(|t| t.name == *name)
                .map(|t| t.id)
                .collect())
        })
    }

    async fn list_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
        page: &PageRequest,
    ) -> Result<Page<Tag>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let mut tags: Vec<Tag> = filtered::<Self>(state, project, filter)?
                .into_iter()
                .map(|(_, tag)| tag)
                .collect();
            tags.sort_by(|a, b| {
                let by_value = || {
                    let (a, b) = (a.value.as_ref(), b.value.as_ref());
                    a.map(TagValue::as_str).cmp(&b.map(TagValue::as_str))
                };
                a.name.as_str().cmp(b.name.as_str()).then_with(by_value)
            });
            Ok(page_of(tags, page))
        })
    }

    async fn count_by_type(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
    ) -> Result<TagCounts, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = TagCounts::default();
            for (_, tag) in filtered::<Self>(state, project, filter)? {
                match tag.tag_type() {
                    TagType::Simple => counts.simple += 1,
                    TagType::Scoped => counts.scoped += 1,
                }
            }
            Ok(counts)
        })
    }
}

// --- work_item_tags --------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IWorkItemTagRepository`] (`planner_<project>`.`work_item_tags`).
    FakeWorkItemTagRepository
);

impl IRepository for FakeWorkItemTagRepository {
    type Scope = ProjectName;
    type Id = WorkItemTagKey;
    type Entity = WorkItemTag;
    type Filter = WorkItemTagFilter;
}

impl View for FakeWorkItemTagRepository {
    type Key = (WorkItemId, TagId);
    const TABLE: &'static str = "work_item_tags";

    fn key(id: &WorkItemTagKey) -> (WorkItemId, TagId) {
        (id.wiid, id.tag)
    }

    fn rows(
        state: &State,
        scope: &ProjectName,
    ) -> Result<Vec<((WorkItemId, TagId), WorkItemTag)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.work_item_tags.rows))
    }

    fn matches(_: &State, _: &ProjectName, link: &WorkItemTag, filter: &WorkItemTagFilter) -> bool {
        filter.wiid.is_none_or(|w| link.wiid() == w) && filter.tag.is_none_or(|t| link.tag() == t)
    }
}

impl_read!(FakeWorkItemTagRepository);

impl ICreateRepository<FakeBackend> for FakeWorkItemTagRepository {
    type New = WorkItemTag;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &WorkItemTag,
    ) -> Result<WorkItemTagKey, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let key = Self::key(&new.key());
            db.work_item_tags.check_primary(&key)?;
            require(
                db.work_items.rows.contains_key(&new.wiid()),
                "fk_work_item_tags_wi",
            )?;
            require(
                db.tags.rows.contains_key(&new.tag()),
                "fk_work_item_tags_tag",
            )?;
            db.work_item_tags.rows.insert(key, *new);
            Ok(new.key())
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeWorkItemTagRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &WorkItemTagKey,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state
                .project_mut(scope)?
                .work_item_tags
                .rows
                .remove(&Self::key(id))
                .is_some())
        })
    }
}

impl IWorkItemTagRepository<FakeBackend> for FakeWorkItemTagRepository {
    async fn list_work_items_of_tag(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> Result<Vec<WorkItemId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .work_item_tags
                .rows
                .keys()
                .filter(|&&(_, t)| t == tag)
                .map(|&(wiid, _)| wiid)
                .collect())
        })
    }

    async fn list_tags_of_work_item(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> Result<Vec<TagId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .work_item_tags
                .rows
                .keys()
                .filter(|&&(w, _)| w == wiid)
                .map(|&(_, tag)| tag)
                .collect())
        })
    }

    async fn lock_tags_of_work_items(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        wiids: &[WorkItemId],
        _: LockMode,
    ) -> Result<Vec<WorkItemTag>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .project(project)?
                .work_item_tags
                .rows
                .keys()
                .filter(|&&(w, _)| wiids.contains(&w))
                .map(|&(w, tag)| WorkItemTag::new(w, tag))
                .collect())
        })
    }

    async fn list_tags_of_work_items(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiids: &[WorkItemId],
    ) -> Result<Vec<(WorkItemId, Tag)>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            Ok(db
                .work_item_tags
                .rows
                .keys()
                .filter(|&&(w, _)| wiids.contains(&w))
                .filter_map(|&(w, tag)| db.tags.rows.get(&tag).map(|t| (w, t.clone())))
                .collect())
        })
    }
}

// --- comments --------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`ICommentRepository`] (`planner_<project>`.`comments`).
    FakeCommentRepository
);

impl IRepository for FakeCommentRepository {
    type Scope = ProjectName;
    type Id = CommentId;
    type Entity = Comment;
    type Filter = CommentFilter;
}

impl View for FakeCommentRepository {
    type Key = CommentId;
    const TABLE: &'static str = "comments";

    fn key(id: &CommentId) -> CommentId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(CommentId, Comment)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.comments.rows))
    }

    fn matches(_: &State, _: &ProjectName, comment: &Comment, filter: &CommentFilter) -> bool {
        filter.work_item.is_none_or(|w| comment.wiid() == w)
    }
}

impl_read!(FakeCommentRepository);

impl ICreateRepository<FakeBackend> for FakeCommentRepository {
    type New = NewComment;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewComment,
    ) -> Result<CommentId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            require(
                db.work_items.rows.contains_key(&new.wiid()),
                "fk_comments_work_item",
            )?;
            let id = db
                .comments
                .next_id(|n| Ok::<_, std::convert::Infallible>(CommentId::new(n)))?;
            db.comments.rows.insert(
                id,
                Comment::restore(
                    id,
                    new.wiid(),
                    new.kind(),
                    new.text().clone(),
                    new.author(),
                    new.createddt(),
                    new.editeddt(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeCommentRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Comment,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let Some(stored) = db.comments.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: text, editeddt (R6).
            *stored = Comment::restore(
                entity.id,
                stored.wiid(),
                stored.kind(),
                entity.text().clone(),
                stored.author(),
                stored.createddt(),
                entity.editeddt(),
            );
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeCommentRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &CommentId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state.project_mut(scope)?.comments.rows.remove(id).is_some())
        })
    }
}

impl ICommentRepository<FakeBackend> for FakeCommentRepository {
    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[CommentId],
    ) -> Result<Vec<Comment>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(rows_by_ids(&state.project(project)?.comments.rows, ids))
        })
    }
}

// --- boards ----------------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IBoardRepository`] (`planner_<project>`.`boards`). Boards are read with their
    /// columns; `create` and `update` write only the board row, so a board is readable once its
    /// open and closed columns exist ([`FakeBoardColumnRepository`]). Deleting a board deletes
    /// its columns and their cards (`CASCADE`).
    FakeBoardRepository
);

impl IRepository for FakeBoardRepository {
    type Scope = ProjectName;
    type Id = BoardId;
    type Entity = Board;
    type Filter = BoardFilter;
}

/// The board `id` with its columns.
///
/// # Errors
///
/// `DataError::Other` when its open or closed column is missing, or a tag column has no
/// position, as the MariaDB implementation reports an inconsistent row.
fn board_entity(db: &ProjectDb, id: BoardId, row: &BoardRow) -> Result<Board, DataError> {
    let mut open = None;
    let mut closed = None;
    let mut tags = Vec::new();
    for column in db.board_columns.rows.values().filter(|c| c.board() == id) {
        match (column.kind, column.position()) {
            (BoardColumnKind::Open, None) => open = Some(column.id),
            (BoardColumnKind::Closed, None) => closed = Some(column.id),
            (BoardColumnKind::Tag(tag), Some(position)) => {
                tags.push((column.id, tag, position, column.wip_limit()));
            }
            _ => return Err(other(format!("board {}: inconsistent column", id.get()))),
        }
    }
    let (Some(open), Some(closed)) = (open, closed) else {
        return Err(other(format!(
            "board {}: a board without its open and closed columns",
            id.get()
        )));
    };
    Board::restore(id, row.name.clone(), open, tags, closed)
        .map_err(|e| other(format!("board {}: {e}", id.get())))
}

impl View for FakeBoardRepository {
    type Key = BoardId;
    const TABLE: &'static str = "boards";

    fn key(id: &BoardId) -> BoardId {
        *id
    }

    fn rows(state: &State, scope: &ProjectName) -> Result<Vec<(BoardId, Board)>, DataError> {
        let db = state.project(scope)?;
        db.boards
            .rows
            .iter()
            .map(|(id, row)| Ok((*id, board_entity(db, *id, row)?)))
            .collect()
    }

    fn matches(_: &State, _: &ProjectName, _: &Board, _: &BoardFilter) -> bool {
        true
    }
}

impl_read!(FakeBoardRepository);

/// `uq_boards_name` for `name`, ignoring the row `id`.
fn check_board_name(db: &ProjectDb, id: Option<BoardId>, name: &str) -> Result<(), DataError> {
    if db
        .boards
        .rows
        .iter()
        .any(|(i, row)| Some(*i) != id && same_name(row.name.as_str(), name))
    {
        Err(unique("uq_boards_name"))
    } else {
        Ok(())
    }
}

impl ICreateRepository<FakeBackend> for FakeBoardRepository {
    type New = NewBoard;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewBoard,
    ) -> Result<BoardId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            check_board_name(db, None, new.name().as_str())?;
            let id = db.boards.next_id(|n| small(n).map(BoardId::new))?;
            db.boards.rows.insert(
                id,
                BoardRow {
                    name: new.name().clone(),
                },
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeBoardRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &Board,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            if !db.boards.rows.contains_key(&entity.id) {
                return Ok(false);
            }
            check_board_name(db, Some(entity.id), entity.name.as_str())?;
            // Mutable: name (R6). The columns are not written.
            db.boards.rows.insert(
                entity.id,
                BoardRow {
                    name: entity.name.clone(),
                },
            );
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeBoardRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data
            .write(tx, |state| Ok(delete_board(state.project_mut(scope)?, *id)))
    }
}

impl IBoardRepository<FakeBackend> for FakeBoardRepository {
    async fn lock_with_columns(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        id: BoardId,
        _board: LockMode,
        _columns: LockMode,
    ) -> Result<Option<Board>, DataError> {
        // The fakes model no locks: a locking read is a read in `tx` (module docs).
        self.get_locked(tx, scope, &id, LockMode::Exclusive).await
    }

    async fn lock_all_with_columns(
        &self,
        tx: &mut Tx<'_>,
        scope: &ProjectName,
        _boards: LockMode,
        _columns: LockMode,
    ) -> Result<Vec<Board>, DataError> {
        self.list_locked(tx, scope, &BoardFilter {}, LockMode::Exclusive)
            .await
    }
}

// --- board_columns ---------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IBoardColumnRepository`] (`planner_<project>`.`board_columns`). Deleting a
    /// column deletes its cards (`CASCADE`).
    FakeBoardColumnRepository
);

impl IRepository for FakeBoardColumnRepository {
    type Scope = ProjectName;
    type Id = BoardColumnId;
    type Entity = BoardColumn;
    type Filter = BoardColumnFilter;
}

impl View for FakeBoardColumnRepository {
    type Key = BoardColumnId;
    const TABLE: &'static str = "board_columns";

    fn key(id: &BoardColumnId) -> BoardColumnId {
        *id
    }

    fn rows(
        state: &State,
        scope: &ProjectName,
    ) -> Result<Vec<(BoardColumnId, BoardColumn)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.board_columns.rows))
    }

    fn matches(
        _: &State,
        _: &ProjectName,
        column: &BoardColumn,
        filter: &BoardColumnFilter,
    ) -> bool {
        filter.board.is_none_or(|b| column.board() == b)
    }
}

impl_read!(FakeBoardColumnRepository);

impl ICreateRepository<FakeBackend> for FakeBoardColumnRepository {
    type New = NewBoardColumn;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewBoardColumn,
    ) -> Result<BoardColumnId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let same_board = || {
                db.board_columns
                    .rows
                    .values()
                    .filter(|c| c.board() == new.board())
            };
            match new.kind() {
                BoardColumnKind::Tag(_) => {
                    if same_board().any(|c| c.kind == new.kind()) {
                        return Err(unique("uq_board_columns_tag"));
                    }
                }
                BoardColumnKind::Open | BoardColumnKind::Closed => {
                    if same_board().any(|c| c.kind == new.kind()) {
                        return Err(unique("uq_board_columns_fixed"));
                    }
                }
            }
            require(
                db.boards.rows.contains_key(&new.board()),
                "fk_board_columns_board",
            )?;
            if let BoardColumnKind::Tag(tag) = new.kind() {
                require(db.tags.rows.contains_key(&tag), "fk_board_columns_tag")?;
            }
            let id = db
                .board_columns
                .next_id(|n| small(n).map(BoardColumnId::new))?;
            db.board_columns.rows.insert(
                id,
                BoardColumn::restore(id, new.board(), new.kind(), new.position(), None),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeBoardColumnRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &BoardColumn,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let Some(stored) = db.board_columns.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: position (R6).
            *stored = BoardColumn::restore(
                stored.id,
                stored.board(),
                stored.kind,
                entity.position(),
                entity.wip_limit(),
            );
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeBoardColumnRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardColumnId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(delete_board_column(state.project_mut(scope)?, *id))
        })
    }
}

impl IBoardColumnRepository<FakeBackend> for FakeBoardColumnRepository {
    async fn list_columns_of_tag(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> Result<Vec<(BoardId, BoardColumnId)>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .board_columns
                .rows
                .values()
                .filter(|c| c.kind == BoardColumnKind::Tag(tag))
                .map(|c| (c.board(), c.id))
                .collect())
        })
    }
}

// --- board_cards -----------------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IBoardCardRepository`] (`planner_<project>`.`board_cards`).
    FakeBoardCardRepository
);

impl IRepository for FakeBoardCardRepository {
    type Scope = ProjectName;
    type Id = BoardCardKey;
    type Entity = BoardCard;
    type Filter = BoardCardFilter;
}

/// Whether `card` meets `filter`; the Sprint, Release and assignee conditions read its Work
/// Item.
fn card_matches(card: &BoardCard, filter: &BoardCardFilter) -> bool {
    filter.column.is_none_or(|c| card.column() == c) && filter.wiid.is_none_or(|w| card.wiid() == w)
}

/// Whether the Work Item of `card` meets `query`.
fn card_query_matches(db: &ProjectDb, card: &BoardCard, query: &WorkItemQuery) -> bool {
    db.work_items
        .rows
        .get(&card.wiid())
        .is_some_and(|w| query_matches(db, w, query))
}

impl View for FakeBoardCardRepository {
    type Key = (BoardColumnId, WorkItemId);
    const TABLE: &'static str = "board_cards";

    fn key(id: &BoardCardKey) -> (BoardColumnId, WorkItemId) {
        (id.column, id.wiid)
    }

    fn rows(
        state: &State,
        scope: &ProjectName,
    ) -> Result<Vec<((BoardColumnId, WorkItemId), BoardCard)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.board_cards.rows))
    }

    fn matches(_: &State, _: &ProjectName, card: &BoardCard, filter: &BoardCardFilter) -> bool {
        card_matches(card, filter)
    }
}

impl_read!(FakeBoardCardRepository);

/// Inserts `card` after the `PRIMARY` and foreign-key checks.
fn insert_card(db: &mut ProjectDb, card: BoardCard) -> Result<(), DataError> {
    let key = (card.column(), card.wiid());
    db.board_cards.check_primary(&key)?;
    require(
        db.board_columns.rows.contains_key(&card.column()),
        "fk_board_cards_column",
    )?;
    require(
        db.work_items.rows.contains_key(&card.wiid()),
        "fk_board_cards_work_item",
    )?;
    db.board_cards.rows.insert(key, card);
    Ok(())
}

impl ICreateRepository<FakeBackend> for FakeBoardCardRepository {
    type New = BoardCard;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &BoardCard,
    ) -> Result<BoardCardKey, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            insert_card(state.project_mut(scope)?, *new)?;
            Ok(new.key())
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeBoardCardRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        entity: &BoardCard,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(scope)?;
            let Some(stored) = db.board_cards.rows.get_mut(&Self::key(&entity.key())) else {
                return Ok(false);
            };
            // Mutable: position (R6).
            stored.set_position(entity.position());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeBoardCardRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        id: &BoardCardKey,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state
                .project_mut(scope)?
                .board_cards
                .rows
                .remove(&Self::key(id))
                .is_some())
        })
    }
}

impl IBoardCardRepository<FakeBackend> for FakeBoardCardRepository {
    async fn lock_cards_of_column(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> Result<Vec<BoardCard>, DataError> {
        // The fakes do not model locks: a locking read is a plain read (module documentation).
        let filter = BoardCardFilter {
            column: Some(column),
            wiid: None,
        };
        self.list_all(Some(tx), project, &filter).await
    }

    async fn max_position(
        &self,
        tx: &mut Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> Result<Option<u32>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .project(project)?
                .board_cards
                .rows
                .values()
                .filter(|c| c.column() == column)
                .map(BoardCard::position)
                .max())
        })
    }

    async fn append(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        first_position: u32,
        wiids: &[WorkItemId],
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(project)?;
            let mut position = first_position;
            for wiid in wiids {
                insert_card(db, BoardCard::new(column, *wiid, position))?;
                position = position
                    .checked_add(1)
                    .ok_or_else(|| other("board card position out of range"))?;
            }
            Ok(())
        })
    }

    async fn set_positions(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        positions: &[(WorkItemId, u32)],
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(project)?;
            for (wiid, position) in positions {
                if let Some(card) = db.board_cards.rows.get_mut(&(column, *wiid)) {
                    card.set_position(*position);
                }
            }
            Ok(())
        })
    }

    async fn page(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        query: &WorkItemQuery,
        offset: u64,
        limit: u16,
    ) -> Result<Vec<(BoardCard, WorkItem)>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, limit)?;
        check_query(query)?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let mut cards: Vec<BoardCard> = db
                .board_cards
                .rows
                .values()
                .filter(|c| c.column() == column && card_query_matches(db, c, query))
                .copied()
                .collect();
            cards.sort_by_key(|c| (c.position(), c.wiid()));
            Ok(interval(cards, offset, limit)
                .into_iter()
                .filter_map(|c| db.work_items.rows.get(&c.wiid()).map(|w| (c, w.clone())))
                .collect())
        })
    }

    async fn page_up_to(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        card: &BoardCard,
        query: &WorkItemQuery,
        limit: u16,
    ) -> Result<Vec<(BoardCard, WorkItem)>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, limit)?;
        check_query(query)?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let place = (card.position(), card.wiid());
            let mut cards: Vec<BoardCard> = db
                .board_cards
                .rows
                .values()
                .filter(|c| {
                    c.column() == card.column()
                        && (c.position(), c.wiid()) <= place
                        && card_query_matches(db, c, query)
                })
                .copied()
                .collect();
            cards.sort_by_key(|c| std::cmp::Reverse((c.position(), c.wiid())));
            Ok(interval(cards, 0, limit)
                .into_iter()
                .filter_map(|c| db.work_items.rows.get(&c.wiid()).map(|w| (c, w.clone())))
                .collect())
        })
    }

    async fn count_by_column(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        columns: &[BoardColumnId],
        query: Option<&WorkItemQuery>,
    ) -> Result<Vec<(BoardColumnId, u32)>, DataError> {
        self.faults.check()?;
        if let Some(query) = query {
            check_query(query)?;
        }
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            let wanted: BTreeSet<BoardColumnId> = columns.iter().copied().collect();
            let mut out = Vec::new();
            for column in wanted {
                let count = db
                    .board_cards
                    .rows
                    .values()
                    .filter(|c| {
                        c.column() == column && query.is_none_or(|q| card_query_matches(db, c, q))
                    })
                    .count();
                if count > 0 {
                    out.push((column, fake_count(count)));
                }
            }
            Ok(out)
        })
    }
}

// --- audit_log (project) ---------------------------------------------------------------------

fake_repository!(
    /// Fake of [`IProjectAuditLogRepository`] (`planner_<project>`.`audit_log`).
    FakeProjectAuditLogRepository
);

impl IRepository for FakeProjectAuditLogRepository {
    type Scope = ProjectName;
    type Id = AuditEntryId;
    type Entity = AuditEntry<ProjectAuditEntity>;
    type Filter = ProjectAuditLogFilter;
}

impl View for FakeProjectAuditLogRepository {
    type Key = AuditEntryId;
    const TABLE: &'static str = "audit_log";

    fn key(id: &AuditEntryId) -> AuditEntryId {
        *id
    }

    fn rows(
        state: &State,
        scope: &ProjectName,
    ) -> Result<Vec<(AuditEntryId, AuditEntry<ProjectAuditEntity>)>, DataError> {
        Ok(clone_rows(&state.project(scope)?.audit_log.rows))
    }

    fn matches(
        _: &State,
        _: &ProjectName,
        _: &AuditEntry<ProjectAuditEntity>,
        _: &ProjectAuditLogFilter,
    ) -> bool {
        true
    }
}

impl_read!(FakeProjectAuditLogRepository);

/// The entries with entity `workitem` of `wiid`, in ascending id.
fn work_item_entries(
    db: &ProjectDb,
    wiid: WorkItemId,
) -> impl Iterator<Item = &AuditEntry<ProjectAuditEntity>> {
    db.audit_log
        .rows
        .values()
        .filter(move |e| e.entity() == ProjectAuditEntity::WorkItem && e.entityid() == wiid.get())
}

impl ICreateRepository<FakeBackend> for FakeProjectAuditLogRepository {
    type New = NewAuditEntry<ProjectAuditEntity>;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &ProjectName,
        new: &NewAuditEntry<ProjectAuditEntity>,
    ) -> Result<AuditEntryId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            insert_audit(&mut state.project_mut(scope)?.audit_log, new)
        })
    }
}

impl IProjectAuditLogRepository<FakeBackend> for FakeProjectAuditLogRepository {
    async fn create_many(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        entries: &[NewAuditEntry<ProjectAuditEntity>],
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let db = state.project_mut(project)?;
            for new in entries {
                insert_audit(&mut db.audit_log, new)?;
            }
            Ok(())
        })
    }

    async fn page(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> Result<AuditPage<ProjectAuditEntity>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let found = audit_page(&state.project(project)?.audit_log.rows, query, page);
            let ActionCounts {
                create,
                modify,
                delete,
            } = found.counts;
            // The fake stores no count, so the counts of the whole log read every entry.
            let counted = if query.search.is_none() && query.from.is_none() && query.to.is_none() {
                create + modify + delete
            } else {
                0
            };
            Ok(AuditPage { counted, ..found })
        })
    }

    async fn last_id(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
    ) -> Result<Option<AuditEntryId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .project(project)?
                .audit_log
                .rows
                .keys()
                .next_back()
                .copied())
        })
    }

    async fn store_count(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        _: AuditEntryId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data
            .read(tx, |state| state.project(project).map(|_| false))
    }

    async fn list_work_item_activity(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
        filter: ActivityFilter,
        page: &PageRequest,
    ) -> Result<ActivityPage, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            // The order of the data layer: second, entry before comment, id.
            let entries: Vec<_> = work_item_entries(db, wiid)
                .map(|e| {
                    let second = e.createddt().to_whole_seconds().get();
                    ((second, 0, e.id.get()), ActivityKey::Entry(e.id))
                })
                .collect();
            let comments: Vec<_> = db
                .comments
                .rows
                .values()
                .filter(|c| c.wiid() == wiid)
                .map(|c| {
                    let second = c.createddt().get();
                    ((second, 1, c.id.get()), ActivityKey::Comment(c.id))
                })
                .collect();
            let (entry_count, comment_count) =
                (fake_count(entries.len()), fake_count(comments.len()));
            let mut items = match filter {
                ActivityFilter::All => entries.into_iter().chain(comments).collect(),
                ActivityFilter::Entries => entries,
                ActivityFilter::Comments => comments,
            };
            match page.order {
                Order::Asc => items.sort_by_key(|(key, _)| *key),
                Order::Desc => items.sort_by_key(|(key, _)| Reverse(*key)),
            }
            Ok(ActivityPage {
                items: items
                    .into_iter()
                    .map(|(_, item)| item)
                    .skip(usize::try_from(page.offset).unwrap_or(usize::MAX))
                    .take(usize::from(page.limit))
                    .collect(),
                comments: comment_count,
                entries: entry_count,
            })
        })
    }

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        ids: &[AuditEntryId],
    ) -> Result<Vec<AuditEntry<ProjectAuditEntity>>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(rows_by_ids(&state.project(project)?.audit_log.rows, ids))
        })
    }

    async fn work_item_ends(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> Result<WorkItemEnds, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let db = state.project(project)?;
            Ok(WorkItemEnds {
                created: work_item_entries(db, wiid)
                    .find(|e| e.action() == AuditAction::Create)
                    .cloned(),
                newest: work_item_entries(db, wiid)
                    .max_by_key(|e| (e.createddt().get(), e.id))
                    .cloned(),
            })
        })
    }
}
