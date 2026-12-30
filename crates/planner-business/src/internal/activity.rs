//! The activity of a Work Item: its comments and its own audit entries as the WEBSITE shows
//! them, with the names of what the entries refer to (FR-CMT-002, FR-AUD-010; business-outputs.md
//! Work Item page and activity).
//!
//! An audit entry holds ids, as stored when it was written (FR-AUD-018): what they name is read
//! once for the whole page, and an id that names nothing any more is left out of
//! [`ActivityNames`].

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::dto::{
    ActivityNames, AuditEntryView, BoardRef, ColumnName, ParentTitle, ReleaseOption, SprintOption,
    UserRef,
};
use planner_business_contracts::error::BusinessError;
use planner_data::backend::IDataBackend;
use planner_data::repositories::{BoardFilter, ReleaseFilter, SprintFilter, TagFilter};
use planner_domain::entities::{AuditChange, AuditEntry, AuditValue, ChangeDetail, Tag};
use planner_domain::enums::{BoardColumnKind, ProjectAuditEntity};
use planner_domain::ids::{BoardColumnId, BoardId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::values::ProjectName;

use crate::internal::assignee::CardAssignee;
use crate::internal::calls;
use crate::internal::outputs::user_ref;
use crate::internal::plumbing::project::{boards, releases, sprints, tags};
use crate::internal::refusal::internal;
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;

/// The ids the items of an activity page refer to, each once.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct References {
    users: BTreeSet<UserId>,
    tags: BTreeSet<TagId>,
    sprints: BTreeSet<SprintId>,
    releases: BTreeSet<ReleaseId>,
    work_items: BTreeSet<WorkItemId>,
    boards: BTreeSet<BoardId>,
    columns: BTreeSet<BoardColumnId>,
}

impl References {
    /// Adds the author of a comment.
    pub fn add_user(&mut self, user: UserId) {
        self.users.insert(user);
    }

    /// Adds the actor of `entry` and what its changes refer to, before and after.
    pub fn add_entry(&mut self, entry: &AuditEntry<ProjectAuditEntity>) {
        self.users.insert(entry.user());
        for change in entry.changes().unwrap_or_default() {
            self.add_change(change);
        }
    }

    fn add_change(&mut self, change: &AuditChange) {
        match change.detail() {
            ChangeDetail::Values { before, after } => {
                for id in ids(before).iter().chain(ids(after)) {
                    self.add_id(change.field(), *id);
                }
            }
            ChangeDetail::BoardColumn {
                board,
                before,
                after,
            } => {
                self.boards.insert(*board);
                self.columns.extend([*before, *after]);
            }
            // No Work Item field but `desc`, by name only (FR-AUD-019).
            ChangeDetail::NameOnly
            | ChangeDetail::CardOrder { .. }
            | ChangeDetail::WipLimit { .. } => {}
        }
    }

    /// Adds `id`, a value of the Work Item field `field` (`WORK_ITEM_FIELDS`). An id beyond the
    /// range of its table names nothing.
    fn add_id(&mut self, field: &str, id: u32) {
        let small = u16::try_from(id).ok();
        match field {
            "assignee" => self.users.extend(UserId::new(id).ok()),
            "tags" => self.tags.extend(small.map(TagId::new)),
            "sprint" => self.sprints.extend(small.map(SprintId::new)),
            "release" => self.releases.extend(small.map(ReleaseId::new)),
            "parent" | "blocked_by" | "blocks" => {
                self.work_items.extend(WorkItemId::new(id).ok());
            }
            _ => {}
        }
    }
}

/// The ids of a recorded value; none for a value of another form.
fn ids(value: &AuditValue) -> &[u32] {
    match value {
        AuditValue::Id(id) => std::slice::from_ref(id),
        AuditValue::Ids(ids) => ids,
        _ => &[],
    }
}

/// The users an activity refers to, by id, each with whether they have a photo.
pub type Users = BTreeMap<UserId, CardAssignee>;

/// The users of `ids` that exist, each read once, by primary key, in `tx`.
///
/// # Errors
///
/// A data failure.
pub async fn read_users<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    ids: impl IntoIterator<Item = UserId>,
) -> Result<Users, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let ids: BTreeSet<UserId> = ids.into_iter().collect();
    let ids: Vec<UserId> = ids.into_iter().collect();
    Ok(
        calls::users_by_ids::<B, R::Users>(central.users(), Some(tx), &ids)
            .await?
            .into_iter()
            .map(|(id, user)| (id, (user_ref(&user), user.photo.is_some())))
            .collect(),
    )
}

/// The actor or author `id` among `users`: users are never deleted (FR-IDN-011), so one without
/// a row is a defect.
///
/// # Errors
///
/// `INTERNAL` for a user without a `users` row.
pub fn known_user(users: &Users, id: UserId) -> Result<UserRef, BusinessError> {
    users
        .get(&id)
        .map(|(user, _)| user.clone())
        .ok_or_else(|| internal("an activity item names a user without a users row"))
}

/// `entry` with its actor (FR-IDN-026).
///
/// # Errors
///
/// As [`known_user`].
pub fn entry_view(
    users: &Users,
    entry: AuditEntry<ProjectAuditEntity>,
) -> Result<AuditEntryView<ProjectAuditEntity>, BusinessError> {
    let user = known_user(users, entry.user())?;
    Ok(AuditEntryView { entry, user })
}

/// The users and the names of `references`, read in `tx`: one read of `users` per user, and at
/// most one list of each other table, only when the page refers to it.
///
/// # Errors
///
/// A data failure.
pub async fn read_names<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
    references: &References,
) -> Result<(Users, ActivityNames), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let users = read_users::<B, R>(&mut *tx, central, references.users.iter().copied()).await?;
    let mut names = ActivityNames {
        users: users.values().map(|(user, _)| user.clone()).collect(),
        with_photo: users
            .iter()
            .filter(|(_, (_, photo))| *photo)
            .map(|(id, _)| *id)
            .collect(),
        ..ActivityNames::default()
    };
    if !references.sprints.is_empty() {
        names.sprints = sprints::list_all::<B, P::Sprints>(
            repositories.sprints(),
            Some(&mut *tx),
            name,
            &SprintFilter::default(),
        )
        .await?
        .into_iter()
        .filter(|sprint| references.sprints.contains(&sprint.id))
        .map(|sprint| SprintOption {
            id: sprint.id,
            name: sprint.name().clone(),
        })
        .collect();
    }
    if !references.releases.is_empty() {
        names.releases = releases::list_all::<B, P::Releases>(
            repositories.releases(),
            Some(&mut *tx),
            name,
            &ReleaseFilter::default(),
        )
        .await?
        .into_iter()
        .filter(|release| references.releases.contains(&release.id))
        .map(|release| ReleaseOption {
            id: release.id,
            name: release.name().clone(),
        })
        .collect();
    }
    if !references.work_items.is_empty() {
        let ids: Vec<WorkItemId> = references.work_items.iter().copied().collect();
        names.work_items = calls::work_items_by_ids::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            &ids,
        )
        .await?
        .into_iter()
        .map(|item| ParentTitle {
            id: item.id,
            title: item.title,
        })
        .collect();
    }
    read_board_names::<B, P>(&mut *tx, repositories, name, references, &mut names).await?;
    Ok((users, names))
}

/// Adds to `names` the tags, boards and columns of `references`, as [`read_names`].
async fn read_board_names<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    references: &References,
    names: &mut ActivityNames,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    // A tag column is named by its tag, so columns need the tags too.
    let mut by_id: BTreeMap<TagId, Tag> = BTreeMap::new();
    if !references.tags.is_empty() || !references.columns.is_empty() {
        by_id = tags::list_all::<B, P::Tags>(
            repositories.tags(),
            Some(&mut *tx),
            name,
            &TagFilter::default(),
        )
        .await?
        .into_iter()
        .map(|tag| (tag.id, tag))
        .collect();
    }
    if !references.boards.is_empty() {
        for board in boards::list_all::<B, P::Boards>(
            repositories.boards(),
            Some(&mut *tx),
            name,
            &BoardFilter {},
        )
        .await?
        .into_iter()
        .filter(|board| references.boards.contains(&board.id))
        {
            names.boards.push(BoardRef {
                id: board.id,
                name: board.name.clone(),
            });
            names.columns.extend(
                board
                    .columns()
                    .iter()
                    .filter(|column| references.columns.contains(&column.id))
                    .map(|column| ColumnName {
                        id: column.id,
                        kind: column.kind,
                        tag: match column.kind {
                            BoardColumnKind::Tag(tag) => by_id.get(&tag).cloned(),
                            BoardColumnKind::Open | BoardColumnKind::Closed => None,
                        },
                    }),
            );
        }
        names.columns.sort_unstable_by_key(|column| column.id);
    }
    by_id.retain(|id, _| references.tags.contains(id));
    names.tags = by_id.into_values().collect();
    Ok(())
}
