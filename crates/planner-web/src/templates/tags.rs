//! The tag management page, its row fragments, the tag row and the tag form (FR-TAG-001…015;
//! web-api.md W3, W7).
//!
//! The structs borrow the domain `Tag`s as the services return them (LA28); the tag list is
//! paged, `ResultPage<Tag, TagId>` with "Load more" (business-outputs.md `TagOptions`). Tag controls follow
//! `ProjectContext::can_write` (FR-TAG-011, LA29). The colour swatch is a Tabler status dot
//! whose `style` attribute takes `Color`'s `Display` (`#RRGGBB`, FR-TAG-015), a typed value
//! (security.md SE7, `style` attribute values).

use askama::Template;
use planner_business_contracts::dto::{CallerContext, ProjectContext, ResultPage};
use planner_domain::entities::Tag;
use planner_domain::ids::TagId;

/// `tags.html`: the tags of `/projects/{p}/tags` (name, value, `name::value` label of a scoped
/// tag, swatch, desc); "New tag" loading `…/tags/new` when `can_write` (FR-TAG-001…011).
#[derive(Debug, Template)]
#[template(path = "tags.html")]
pub struct TagsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of the project's tags.
    pub page: &'a ResultPage<Tag, TagId>,
}

/// The number of columns of the tag table: five, and the controls column with `can_write`;
/// the `colspan` of the pager row.
#[must_use]
pub const fn columns(project: &ProjectContext) -> u8 {
    if project.can_write { 6 } else { 5 }
}

/// `fragments/tag_rows.html`: the rows of a following page of tags, with the pager row
/// (web-api.md W7 Pages); `tags.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/tag_rows.html")]
pub struct TagRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of tags.
    pub page: &'a ResultPage<Tag, TagId>,
}

/// `fragments/tag_row.html`: one tag, the response to `POST /projects/{p}/tags`,
/// `PATCH /projects/{p}/tags/{id}` and `GET /projects/{p}/tags/{id}`; edit and delete when
/// `can_write` (FR-TAG-009, FR-TAG-010, FR-TAG-011). The delete form is an `hx-delete` form,
/// covered by the `X-CSRF-Token` header alone (security.md CSRF step 2), so it takes no token.
#[derive(Debug, Template)]
#[template(path = "fragments/tag_row.html")]
pub struct TagRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag.
    pub tag: &'a Tag,
}

/// `fragments/tag_form.html`: the create form of `…/tags/new` (`tag` = `None`) and the edit
/// form of `…/tags/{id}/edit`, which takes the place of the tag's row: name, value, colour,
/// desc (FR-TAG-002, FR-TAG-009). The colour is a colour well with the "No colour" checkbox
/// `color_none` (web-api.md W7, Tag colour).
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

impl TagForm<'_> {
    /// True when the "No colour" checkbox starts checked: always on the create form, and on the
    /// edit form of a tag without a colour (web-api.md W7, Tag colour).
    #[must_use]
    pub fn color_none(&self) -> bool {
        self.tag.is_none_or(|t| t.color.is_none())
    }
}

crate::render_size!(TagsPage<'_>, TagRows<'_>, TagRow<'_>, TagForm<'_>);
