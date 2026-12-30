//! The main fields of the Work Items of a page, read for the whole page at once: the rows of the
//! WEBSITE's Work Item list, and the part of a board card that is the same (FR-VIEW-049,
//! FR-KBN-040; business-outputs.md Board read, card page read).

use std::collections::BTreeMap;

use planner_business_contracts::dto::{SprintOption, WorkItemRowView};
use planner_data::backend::IDataBackend;
use planner_data::repositories::SprintFilter;
use planner_domain::entities::{Sprint, Tag, WorkItem};
use planner_domain::ids::{SprintId, UserId, WorkItemId};
use planner_domain::time::UtcDate;
use planner_domain::values::ProjectName;

use crate::internal::assignee::{self, CardAssignee};
use crate::internal::calls;
use crate::internal::plumbing::project::sprints;
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;

/// What a row shows besides its Work Item, for one request: the project's Sprints by id and
/// the current UTC date (FR-KBN-040, FR-PLT-005).
#[derive(Debug)]
pub struct RowContext {
    sprints: BTreeMap<SprintId, SprintOption>,
    today: UtcDate,
}

impl RowContext {
    /// The context of one request: the project's Sprints read once, in `tx`
    /// (business-outputs.md Board read, card page read), and the business clock's date.
    ///
    /// # Errors
    ///
    /// A data failure.
    pub async fn read<B, P>(
        tx: &mut B::Tx<'_>,
        repositories: &P,
        name: &ProjectName,
        today: UtcDate,
    ) -> Result<Self, OpError>
    where
        B: IDataBackend,
        P: IProjectRepositories<B>,
    {
        let sprints = sprints::list_all::<B, P::Sprints>(
            repositories.sprints(),
            Some(&mut *tx),
            name,
            &SprintFilter::default(),
        )
        .await?;
        Ok(Self::new(&sprints, today))
    }

    /// The context of one request that has already read `sprints`, every Sprint of the project.
    #[must_use]
    pub fn new(sprints: &[Sprint], today: UtcDate) -> Self {
        let sprints = sprints
            .iter()
            .map(|s| {
                (
                    s.id,
                    SprintOption {
                        id: s.id,
                        name: s.name().clone(),
                    },
                )
            })
            .collect();
        Self { sprints, today }
    }

    /// `overdue`: `planend` earlier than the current UTC date and the Work Item `open`
    /// (FR-KBN-040).
    #[must_use]
    pub fn overdue(&self, open: bool, planend: Option<UtcDate>) -> bool {
        open && planend.is_some_and(|end| end < self.today)
    }
}

/// The [`WorkItemRowView`] of each of `items`, in their order, read in `tx` with two statements
/// whatever their number: their tags and their open blocker counts; then one primary-key read
/// of `users` per assignee not yet in `users`, the names already read for the request
/// (FR-KBN-040).
///
/// # Errors
///
/// A data failure, or `INTERNAL` for an assignee without a `users` row.
pub async fn read<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    (users, context): (&mut BTreeMap<UserId, CardAssignee>, &RowContext),
    name: &ProjectName,
    items: Vec<WorkItem>,
) -> Result<Vec<WorkItemRowView>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let wiids: Vec<WorkItemId> = items.iter().map(|item| item.id).collect();
    let mut by_item: BTreeMap<WorkItemId, Vec<Tag>> = BTreeMap::new();
    for (wiid, tag) in calls::tags_with_rows::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        Some(&mut *tx),
        name,
        &wiids,
    )
    .await?
    {
        by_item.entry(wiid).or_default().push(tag);
    }
    let blockers = calls::open_blocker_counts::<B, P::Blockings>(
        repositories.blockings(),
        Some(&mut *tx),
        name,
        &wiids,
    )
    .await?;
    let assigned: Vec<UserId> = items.iter().filter_map(WorkItem::assignee).collect();
    assignee::add_card_assignees::<B, R>(Some(&mut *tx), central, users, assigned).await?;
    Ok(items
        .into_iter()
        .map(|item| {
            let assigned = item.assignee().and_then(|id| users.get(&id));
            WorkItemRowView {
                assignee: assigned.map(|(user, _)| user.clone()),
                assignee_has_photo: assigned.is_some_and(|(_, photo)| *photo),
                tags: by_item.remove(&item.id).unwrap_or_default(),
                sprint: item.sprint().and_then(|s| context.sprints.get(&s).cloned()),
                overdue: context.overdue(item.closeddt().is_none(), item.planend),
                open_blockers: blockers.get(&item.id).copied().unwrap_or(0),
                item,
            }
        })
        .collect())
}
