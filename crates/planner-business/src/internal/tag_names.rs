//! A Work Item has at most one tag of each `name`, simple or scoped (BR-TAG-003, FR-TAG-005): what
//! applying tags does to the tags a Work Item has (FR-TAG-016), what a request may name
//! (FR-TAG-017) and which rename is refused (FR-TAG-018) (data-integrity-and-concurrency.md, One
//! tag of each name).
//!
//! The single door to those tags: no other file of this crate writes a row of `work_item_tags`
//! or updates one of `tags` (`planner-server`, `tests/architecture.rs`). The rows are written only
//! from an [`AppliedTags`] or a [`NewItemTags`], which exist only once the rule was checked, and a
//! tag is updated only with the check of its new name.

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::WorkItemTagFilter;
use planner_domain::entities::{Tag, WorkItemTag};
use planner_domain::ids::{TagId, WorkItemId};
use planner_domain::values::{ProjectName, TagName};

use crate::internal::calls;
use crate::internal::filter::tag_written;
use crate::internal::plumbing::project::{tags, work_item_tags};
use crate::internal::refusal::{conflict, not_found};
use crate::internal::repositories::IProjectRepositories;
use crate::internal::tx_runner::OpError;

/// `TAG_NAME_CONFLICT` (FR-TAG-017) when two of `tags`, different tags to apply to one Work Item,
/// have the same `name`, naming every such tag by its written form.
pub fn refuse_same_name(tags: &[Tag]) -> Result<(), BusinessError> {
    let mut by_name: BTreeMap<&str, Vec<&Tag>> = BTreeMap::new();
    for tag in tags {
        by_name.entry(tag.name.as_str()).or_default().push(tag);
    }
    let mut names: Vec<String> = by_name
        .into_values()
        .filter(|same| same.len() > 1)
        .flatten()
        .map(tag_written)
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    names.sort_unstable();
    Err(conflict(
        Code::TagNameConflict,
        "FR-TAG-017",
        &format!(
            "A Work Item has at most one tag of each name, whatever the value, and these tags to \
             apply have the same name: {}.",
            names.join(", ")
        ),
    )
    .with_extension(ErrorExtension::ConflictingTags(names)))
}

/// Tags to apply to a Work Item, with every tag of the project that has the name of one of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppliedTags {
    /// The tags to apply, no two with the same name.
    applied: BTreeSet<TagId>,
    /// Every tag with the name of one of them, themselves included.
    of_their_names: BTreeSet<TagId>,
}

impl AppliedTags {
    /// The tags of a Work Item that had `before` once these are applied: each is the only one of
    /// its name, also when the Work Item already had it beside another, stored before the rule
    /// (FR-TAG-016, FR-TAG-020). The tags with other names stay.
    fn onto(&self, before: &BTreeSet<TagId>) -> BTreeSet<TagId> {
        before
            .difference(&self.of_their_names)
            .chain(&self.applied)
            .copied()
            .collect()
    }
}

/// Prepares the application of `tags`, whose rows the caller holds S, before it locks the tags of
/// the Work Item (L3): refuses two of one name (FR-TAG-017), then takes S on the range of each
/// name, in ascending name, so that until the commit no rename gives the name to another tag of
/// the Work Item (FR-TAG-019).
pub async fn lock_applied<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    tags: &[Tag],
) -> Result<AppliedTags, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    refuse_same_name(tags)?;
    let mut found = AppliedTags {
        applied: tags.iter().map(|tag| tag.id).collect(),
        of_their_names: BTreeSet::new(),
    };
    let names: BTreeMap<&str, &TagName> = tags
        .iter()
        .map(|tag| (tag.name.as_str(), &tag.name))
        .collect();
    for name in names.into_values() {
        found.of_their_names.extend(
            calls::lock_ids_of_name::<B, P::Tags>(repositories.tags(), &mut *tx, project, name)
                .await?,
        );
    }
    Ok(found)
}

/// The tags of a Work Item before and after a change.
pub type TagSets = (BTreeSet<TagId>, BTreeSet<TagId>);

/// Changes the tags of the Work Item `wiid`, held X: takes X on them (L8), removes `removed` and
/// applies `applied`, each as the only tag of its name (FR-TAG-016), and writes the rows that
/// differ. No tag of `applied` is in `removed`.
pub async fn change<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    wiid: WorkItemId,
    applied: &AppliedTags,
    removed: &BTreeSet<TagId>,
) -> Result<TagSets, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let before = lock_tags_of::<B, P>(&mut *tx, repositories, project, wiid).await?;
    let left = before.difference(removed).copied().collect();
    let after = applied.onto(&left);
    write_rows::<B, P>(tx, repositories, project, wiid, (&before, &after)).await?;
    Ok((before, after))
}

/// Applies `tag`, whose row the caller holds S, to the Work Item `wiid`, held X, in the place of
/// the tags of its name (FR-TAG-016): `TAG_ALREADY_APPLIED` when the Work Item has it, whatever
/// other tag of the name it has (FR-TAG-006, FR-TAG-020).
pub async fn apply<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    wiid: WorkItemId,
    tag: Tag,
) -> Result<TagSets, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let id = tag.id;
    let applied = lock_applied::<B, P>(&mut *tx, repositories, project, &[tag]).await?;
    let before = lock_tags_of::<B, P>(&mut *tx, repositories, project, wiid).await?;
    // The primary key of `work_item_tags` refuses the tag that is there.
    work_item_tags::create::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        &mut *tx,
        project,
        &WorkItemTag::new(wiid, id),
    )
    .await?;
    let mut held = before.clone();
    held.insert(id);
    let after = applied.onto(&before);
    write_rows::<B, P>(tx, repositories, project, wiid, (&held, &after)).await?;
    Ok((before, after))
}

/// Removes `tag`, whose row the caller holds S, from the Work Item `wiid`, held X: `NOT_FOUND`
/// when the Work Item does not have it.
pub async fn remove<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    wiid: WorkItemId,
    tag: &Tag,
) -> Result<TagSets, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let removed = BTreeSet::from([tag.id]);
    let sets = change::<B, P>(
        tx,
        repositories,
        project,
        wiid,
        &AppliedTags::default(),
        &removed,
    )
    .await?;
    if sets.0.contains(&tag.id) {
        Ok(sets)
    } else {
        Err(not_found("The tag is not applied to the Work Item.").into())
    }
}

/// The tags of a Work Item to create, no two with the same name.
#[derive(Debug)]
pub struct NewItemTags(BTreeSet<TagId>);

impl NewItemTags {
    /// `tags`, whose rows the caller holds S until the commit, so that no rename changes the
    /// names compared; refuses two of one name (FR-TAG-017, FR-WI-039).
    pub fn new(tags: &[Tag]) -> Result<Self, BusinessError> {
        refuse_same_name(tags)?;
        Ok(Self(tags.iter().map(|tag| tag.id).collect()))
    }

    /// Writes them on the Work Item `wiid`, just created in this transaction and without tags.
    pub async fn write<B, P>(
        &self,
        tx: &mut B::Tx<'_>,
        repositories: &P,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> Result<(), OpError>
    where
        B: IDataBackend,
        P: IProjectRepositories<B>,
    {
        let none = BTreeSet::new();
        write_rows::<B, P>(tx, repositories, project, wiid, (&none, &self.0)).await
    }
}

/// The tags of `wiid`, X until the commit (L8).
async fn lock_tags_of<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    wiid: WorkItemId,
) -> Result<BTreeSet<TagId>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    calls::lock_tag_set::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        tx,
        project,
        wiid,
        LockMode::Exclusive,
    )
    .await
}

/// Writes the rows by which the tags of `wiid`, held X, go from `before` to `after`.
async fn write_rows<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    wiid: WorkItemId,
    (before, after): (&BTreeSet<TagId>, &BTreeSet<TagId>),
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    for tag in before.difference(after) {
        work_item_tags::delete::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            project,
            &WorkItemTag::new(wiid, *tag).key(),
        )
        .await?;
    }
    for tag in after.difference(before) {
        work_item_tags::create::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            project,
            &WorkItemTag::new(wiid, *tag),
        )
        .await?;
    }
    Ok(())
}

/// Writes `tag`, edited from `before` and held X: `TAG_DUPLICATE` from `uq_tags_name_value`
/// (FR-TAG-007), and a changed `name` under the check of `check_rename` (FR-TAG-018). An edit
/// that keeps the name gives no Work Item a second tag of it, so nothing is checked.
pub async fn update_tag<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    before: &Tag,
    tag: &Tag,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    tags::update::<B, P::Tags>(repositories.tags(), &mut *tx, project, tag).await?;
    if tag.name == before.name {
        return Ok(());
    }
    check_rename::<B, P>(tx, repositories, project, tag).await
}

/// Refuses the rename of `tag`, whose row holds the new name already, when it gives a Work Item,
/// open or closed, a second tag of that name: `TAG_NAME_CONFLICT` with the id of every such Work
/// Item, ascending (FR-TAG-018). The caller rolls the rename back.
///
/// The check comes after the write, which waits for every transaction that is applying a tag of
/// the new name and holds its range ([`lock_applied`]): what they stored is read here. Checked
/// before the write, a tag applied in between would not be seen.
async fn check_rename<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    tag: &Tag,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let same: BTreeSet<TagId> =
        calls::lock_ids_of_name::<B, P::Tags>(repositories.tags(), &mut *tx, project, &tag.name)
            .await?
            .into_iter()
            .collect();
    if same.iter().all(|id| *id == tag.id) {
        return Ok(());
    }
    // S on the assignments of each tag of the name, in ascending tag: the order in which the
    // deletion of a Work Item removes its own.
    let mut carrying: BTreeSet<WorkItemId> = BTreeSet::new();
    let mut others: BTreeSet<WorkItemId> = BTreeSet::new();
    for id in same {
        let wiids = work_item_tags::list_locked::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            project,
            &WorkItemTagFilter {
                wiid: None,
                tag: Some(id),
            },
            LockMode::Shared,
        )
        .await?;
        let into = if id == tag.id {
            &mut carrying
        } else {
            &mut others
        };
        into.extend(wiids.iter().map(WorkItemTag::wiid));
    }
    let both: Vec<u32> = carrying.intersection(&others).map(|id| id.get()).collect();
    if both.is_empty() {
        return Ok(());
    }
    let named = both
        .iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(conflict(
        Code::TagNameConflict,
        "FR-TAG-018",
        &format!(
            "A Work Item has at most one tag of each name, whatever the value, and with this name \
             these Work Items would have two: {named}."
        ),
    )
    .with_extension(ErrorExtension::ConflictingItems(both))
    .into())
}

#[cfg(test)]
mod tests {
    use planner_domain::values::TagValue;

    use super::*;

    fn tag(id: u16, name: &str, value: Option<&str>) -> Tag {
        Tag {
            id: TagId::new(id),
            name: TagName::new(name).expect("a tag name"),
            value: value.map(|v| TagValue::new(v).expect("a tag value")),
            color: None,
            desc: None,
        }
    }

    fn ids(ids: &[u16]) -> BTreeSet<TagId> {
        ids.iter().copied().map(TagId::new).collect()
    }

    /// FR-TAG-016, FR-TAG-020: the tags of the name of a tag applied go, the one applied stays
    /// alone, whether or not the Work Item had it, and the other names are left as they are.
    #[test]
    fn applying_replaces_the_tags_of_the_same_name_only() {
        let applied = AppliedTags {
            applied: ids(&[2]),
            of_their_names: ids(&[1, 2, 3]),
        };
        for (before, after) in [
            (&[][..], &[2][..]),
            (&[1, 9], &[2, 9]),
            (&[2, 9], &[2, 9]),
            (&[1, 2, 3], &[2]),
            (&[7, 8], &[2, 7, 8]),
        ] {
            assert_eq!(applied.onto(&ids(before)), ids(after), "{before:?}");
        }
        assert_eq!(AppliedTags::default().onto(&ids(&[1, 2])), ids(&[1, 2]));
    }

    /// FR-TAG-017: every tag that shares its name with another is named, in the order of the
    /// written forms; a name that starts another is another name.
    #[test]
    fn two_tags_of_one_name_are_refused_and_named() {
        let error = refuse_same_name(&[
            tag(4, "prioridade", Some("2-alta")),
            tag(1, "frontend", None),
            tag(3, "prioridade", None),
            tag(5, "status", Some("doing")),
            tag(6, "status", Some("review")),
        ])
        .expect_err("two names are repeated");
        assert_eq!(
            (error.code(), error.requirement()),
            (Code::TagNameConflict, Some("FR-TAG-017"))
        );
        let named = [
            "prioridade",
            "prioridade::2-alta",
            "status::doing",
            "status::review",
        ];
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::ConflictingTags(
                named.map(str::to_owned).to_vec()
            ))
        );
        assert!(error.detail().ends_with(&format!("{}.", named.join(", "))));
        assert_eq!(
            refuse_same_name(&[
                tag(1, "prio", None),
                tag(2, "prioridade", Some("prio")),
                tag(3, "frontend", None),
            ]),
            Ok(())
        );
        assert_eq!(refuse_same_name(&[]), Ok(()));
    }
}
