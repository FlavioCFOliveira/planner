//! The tag management page, the tag row and the tag form (FR-TAG-001…015; web-api.md W7).
//!
//! The structs borrow the domain `Tag`s as the services return them (LA28). Tag controls follow
//! `ProjectContext::can_write` (FR-TAG-011, LA29). The colour swatch is an SVG `rect` filled
//! from `Color`'s `Display` (`#RRGGBB`, FR-TAG-015), never a `style` attribute (SE7).

use askama::Template;
use planner_business_contracts::dto::{CallerContext, ProjectContext};
use planner_domain::entities::Tag;

/// `tags.html`: the tags of `/projects/{p}/tags` (name, value, `name::value` label of a scoped
/// tag, swatch, desc); "New tag" loading `…/tags/new` when `can_write` (FR-TAG-001…011).
#[derive(Debug, Template)]
#[template(path = "tags.html")]
pub struct TagsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project's tags.
    pub tags: &'a [Tag],
}

/// `fragments/tag_row.html`: one tag, the response to `POST /projects/{p}/tags`,
/// `PATCH /projects/{p}/tags/{id}` and `GET /projects/{p}/tags/{id}`; edit and delete when
/// `can_write` (FR-TAG-009, FR-TAG-010, FR-TAG-011).
#[derive(Debug, Template)]
#[template(path = "fragments/tag_row.html")]
pub struct TagRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag.
    pub tag: &'a Tag,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/tag_form.html`: the create form of `…/tags/new` (`tag` = `None`) and the edit
/// form of `…/tags/{id}/edit`, which takes the place of the tag's row: name, value, colour,
/// desc (FR-TAG-002, FR-TAG-009).
#[derive(Debug, Template)]
#[template(path = "fragments/tag_form.html")]
pub struct TagForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag to edit; `None` for the create form.
    pub tag: Option<&'a Tag>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(TagsPage<'_>, TagRow<'_>, TagForm<'_>);
