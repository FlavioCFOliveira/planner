//! The user and the tag that a request names: a user by `id` or by `email` (FR-CLI-018 to
//! FR-CLI-020; web-api.md Member designation, Work Item assignee), a tag by `id` or by written form
//! (FR-TAG-021; web-api.md Tag designation).
//!
//! Neither is looked up before the permission check of the operation, so that a refusal does not
//! say whether the user or the tag exists.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::dto::UserInput;
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_domain::entities::Tag;
use planner_domain::ids::{TagId, UserId};
use planner_domain::values::ProjectName;

use crate::internal::calls;
use crate::internal::filter::written_form;
use crate::internal::input::{Fields, is_digits, trimmed, whole};
use crate::internal::plumbing::project::tags;
use crate::internal::refusal::{conflict, not_found};
use crate::internal::repositories::IProjectRepositories;
use crate::internal::tx_runner::OpError;

/// The requirement of the refusals of a tag that the project does not have.
pub const NO_SUCH_TAG: &str = "FR-TAG-021";

/// A user named in a request, after the field validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedUser {
    /// By user `id`, which may be that of no user.
    Id(u32),
    /// By `email`, trimmed, still to be looked up ([`user_of_email`]).
    Email(String),
}

impl Fields {
    /// The user of an optional member: absent, or an `id` empty after trimming, is `None`. An
    /// `id` that is no number is `MALFORMED` citing `requirement`; a text that is empty can be
    /// neither an `id` nor an `email`, `MALFORMED` citing FR-CLI-018.
    pub fn user(
        &mut self,
        field: &'static str,
        value: Option<&UserInput>,
        requirement: &'static str,
    ) -> Option<NamedUser> {
        match value? {
            UserInput::Id(id) => self.number(field, Some(id), requirement).map(NamedUser::Id),
            UserInput::IdOrEmail(text) => match trimmed(Some(text)) {
                None => {
                    self.refuse(field, FieldCode::Malformed, "FR-CLI-018");
                    None
                }
                Some(id) if is_digits(id) => {
                    self.number(field, Some(id), requirement).map(NamedUser::Id)
                }
                Some(email) => Some(NamedUser::Email(email.to_owned())),
            },
        }
    }

    /// The change of the user of a `PATCH` ([`Fields::patch`] semantics, [`Fields::user`] forms).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn patch_user(
        &mut self,
        field: &'static str,
        value: Option<&Option<UserInput>>,
        requirement: &'static str,
    ) -> Option<Option<NamedUser>> {
        Some(self.user(field, value?.as_ref(), requirement))
    }
}

/// The user among `active`, the active users that have an `email`, whose `email` is `email`,
/// compared in Rust by Unicode lower case, not by a collation (web-api.md Member designation,
/// Comparison).
///
/// # Errors
///
/// `NOT_FOUND`, FR-CLI-019, for none; `ACC_USER_AMBIGUOUS`, FR-CLI-020, naming each one, for
/// several.
pub fn user_of_email(active: &[(UserId, String)], email: &str) -> Result<UserId, BusinessError> {
    let wanted = email.trim().to_lowercase();
    let mut matching: Vec<UserId> = active
        .iter()
        .filter(|(_, stored)| stored.to_lowercase() == wanted)
        .map(|(id, _)| *id)
        .collect();
    matching.sort_unstable();
    match matching.as_slice() {
        [] => {
            Err(not_found("No active user has that e-mail address.").with_requirement("FR-CLI-019"))
        }
        [id] => Ok(*id),
        several => Err(conflict(
            Code::AccUserAmbiguous,
            "FR-CLI-020",
            "The e-mail address matches more than one active user; designate the user by id.",
        )
        .with_extension(ErrorExtension::MatchingUsers(
            several.iter().map(|id| id.get()).collect(),
        ))),
    }
}

/// `NOT_FOUND` citing `requirement`, naming the tags `given` that the project does not have.
#[must_use]
pub fn no_tags(given: Vec<String>, requirement: &'static str) -> BusinessError {
    not_found(&format!(
        "No tag of this project has the id or the written form {}.",
        given.join(", ")
    ))
    .with_requirement(requirement)
    .with_extension(ErrorExtension::MissingTags(given))
}

/// The id of the tag that `given` names, by a plain read in `tx` when given: only digits are an
/// `id`, which may be that of no tag; anything else is a written form, matched exactly, `None`
/// when no tag has it.
pub async fn tag_id<B, P>(
    tx: Option<&mut B::Tx<'_>>,
    repositories: &P,
    project: &ProjectName,
    given: &str,
) -> Result<Option<TagId>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    if is_digits(given.trim()) {
        return Ok(whole(given.trim()).map(TagId::new));
    }
    let Some((name, value)) = written_form(given) else {
        return Ok(None);
    };
    let tag = calls::tag_by_written_form::<B, P::Tags>(
        repositories.tags(),
        tx,
        project,
        (&name, value.as_ref()),
    )
    .await?;
    Ok(tag.map(|tag| tag.id))
}

/// Whether `tag`, found by `given`, is still what `given` names: a rename may come between the
/// read that found it and its lock.
fn is_named(tag: &Tag, given: &str) -> bool {
    is_digits(given.trim()) || tag.written() == given
}

/// The tag that `given` names, by plain reads, in `tx` when given; `NOT_FOUND` naming it when the
/// project has no such tag.
pub async fn tag<B, P>(
    mut tx: Option<&mut B::Tx<'_>>,
    repositories: &P,
    project: &ProjectName,
    given: &str,
) -> Result<Tag, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let found = match tag_id::<B, P>(tx.as_deref_mut(), repositories, project, given).await? {
        None => None,
        Some(id) => tags::get::<B, P::Tags>(repositories.tags(), tx, project, &id).await?,
    };
    found.ok_or_else(|| no_tags(vec![given.to_owned()], NO_SUCH_TAG).into())
}

/// The tag that `given` names, its row locked with `mode`; `NOT_FOUND` naming it when the project
/// has no such tag.
pub async fn lock_tag<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    given: &str,
    mode: LockMode,
) -> Result<Tag, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let found = match tag_id::<B, P>(Some(&mut *tx), repositories, project, given).await? {
        None => None,
        Some(id) => {
            tags::get_locked::<B, P::Tags>(repositories.tags(), tx, project, &id, mode).await?
        }
    };
    found
        .filter(|tag| is_named(tag, given))
        .ok_or_else(|| no_tags(vec![given.to_owned()], NO_SUCH_TAG).into())
}

/// The tags that a request names, by id, each with the text that names it: the written form where
/// one was given.
pub type NamedTags = BTreeMap<TagId, String>;

/// The tags that `given` names, by plain reads in `tx`, and the texts, in the order given and each
/// once, that name no tag of the project. They decide no write: [`lock_named`] reads each again.
pub async fn read_tags<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    given: &[String],
) -> Result<(NamedTags, Vec<Tag>, Vec<String>), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut named = NamedTags::new();
    let (mut rows, mut missing) = (Vec::new(), Vec::new());
    let mut seen = BTreeSet::new();
    for text in given.iter().filter(|text| seen.insert(text.as_str())) {
        let row = match tag_id::<B, P>(Some(&mut *tx), repositories, project, text).await? {
            None => None,
            Some(id) => {
                tags::get::<B, P::Tags>(repositories.tags(), Some(&mut *tx), project, &id).await?
            }
        };
        match row {
            None => missing.push(text.clone()),
            Some(row) => {
                let written = !is_digits(text.trim());
                match named.entry(row.id) {
                    Entry::Vacant(entry) => {
                        entry.insert(text.clone());
                        rows.push(row);
                    }
                    Entry::Occupied(mut entry) if written => {
                        entry.insert(text.clone());
                    }
                    Entry::Occupied(_) => {}
                }
            }
        }
    }
    Ok((named, rows, missing))
}

/// The tag `id` of [`read_tags`], its row locked S; `NOT_FOUND` naming the first of `given` that no
/// longer names it, after a deletion or a rename.
pub async fn lock_named<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    id: TagId,
    given: &[&str],
) -> Result<Tag, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let row =
        tags::get_locked::<B, P::Tags>(repositories.tags(), tx, project, &id, LockMode::Shared)
            .await?;
    let lost = given
        .iter()
        .find(|text| !row.as_ref().is_some_and(|tag| is_named(tag, text)));
    match (row, lost) {
        (Some(tag), None) => Ok(tag),
        (_, lost) => {
            let text = lost.map_or_else(|| id.get().to_string(), |text| (*text).to_owned());
            Err(no_tags(vec![text], NO_SUCH_TAG).into())
        }
    }
}

/// The tags that `given` names, each once, their rows locked S in ascending id (L3); `NOT_FOUND`
/// citing `requirement` and naming every one that the project does not have.
pub async fn lock_tags<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    given: &[String],
    requirement: &'static str,
) -> Result<Vec<Tag>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut ids: BTreeMap<&str, Option<TagId>> = BTreeMap::new();
    for text in given {
        if !ids.contains_key(text.as_str()) {
            let id = tag_id::<B, P>(Some(&mut *tx), repositories, project, text).await?;
            ids.insert(text, id);
        }
    }
    let wanted: BTreeSet<TagId> = ids.values().copied().flatten().collect();
    let mut found: BTreeMap<TagId, Tag> = BTreeMap::new();
    for id in wanted {
        if let Some(tag) = tags::get_locked::<B, P::Tags>(
            repositories.tags(),
            &mut *tx,
            project,
            &id,
            LockMode::Shared,
        )
        .await?
        {
            found.insert(id, tag);
        }
    }
    ids.retain(|text, id| {
        !id.and_then(|id| found.get(&id))
            .is_some_and(|tag| is_named(tag, text))
    });
    if ids.is_empty() {
        return Ok(found.into_values().collect());
    }
    // In the order given, each once.
    let missing = given
        .iter()
        .filter(|text| ids.remove(text.as_str()).is_some())
        .cloned()
        .collect();
    Err(no_tags(missing, requirement).into())
}
