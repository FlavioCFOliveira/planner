//! The filter bar of the Work Item list and the Kanban boards, and the suggestions fragment of
//! `GET /projects/{p}/filter-values` (FR-VIEW-035…048, FR-KBN-034; architecture.md, Board page,
//! Filter bar; web-api.md Work Item filter, WEBSITE routes).
//!
//! The bar is a GET form whose tokens are the applied filter (`AppliedFilter`, in canonical
//! order): one pill per value, holding its hidden input and a remove link to the canonical
//! address without that value (FR-VIEW-048), so the bar works without JavaScript. `planner.js`
//! fills its menu from `data-filter-values-url` and adds the tokens the suggestions carry in
//! `template[data-filter-token]` (board-dom-contract.md §3). Every link is written by the one
//! canonical serialiser of [`crate::filter`].

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, FilterField, FilterOp, FilterSuggestions, FilterValue, FilterView, SpecialValue,
};
use planner_domain::values::ProjectName;

use std::fmt;

use super::pagination::{ListAddress, ListOrder};
use crate::filter::{self, Canonical, ValueText};

/// The label of a field in the bar and its suggestions.
#[must_use]
pub const fn field_label(field: &FilterField) -> &'static str {
    match *field {
        FilterField::Assignee => "Assignee",
        FilterField::Tag => "Tag",
        FilterField::Sprint => "Sprint",
        FilterField::Release => "Release",
        FilterField::Kind => "Kind",
        FilterField::Parent => "Parent",
        FilterField::State => "State",
    }
}

/// The icon of a field in the suggestions (vendored Tabler Icons).
#[must_use]
pub const fn field_icon(field: &FilterField) -> &'static str {
    match *field {
        FilterField::Assignee => "user",
        FilterField::Tag => "tags",
        FilterField::Sprint => "run",
        FilterField::Release => "rocket",
        FilterField::Kind => "list-details",
        FilterField::Parent => "subtask",
        FilterField::State => "check",
    }
}

/// The description of an operator in the suggestions (GitLab's wording).
#[must_use]
pub const fn op_label(op: &FilterOp) -> &'static str {
    match *op {
        FilterOp::Is => "is",
        FilterOp::IsNot => "is not one of",
        FilterOp::IsOneOf => "is one of",
    }
}

/// The view parameter of the suggestions route: `list` or `board`.
#[must_use]
pub const fn view_param(view: FilterView) -> &'static str {
    match view {
        FilterView::List => "list",
        FilterView::Board => "board",
    }
}

/// The value as plain text, as a [`fmt::Display`]: the name to display of a user (else `User
/// #<id>`), the written form of a tag, the name of a Sprint or Release, `#<id>` of a Work Item,
/// the literal of a kind, a state or a special value. The text alternative of a pill's remove
/// control.
#[derive(Debug, Clone, Copy)]
pub struct Plain<'a>(pub &'a FilterValue);

impl fmt::Display for Plain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            FilterValue::User(user) => match &user.display {
                Some(display) => f.write_str(display),
                None => write!(f, "User #{}", user.id.get()),
            },
            FilterValue::Sprint(sprint) => f.write_str(sprint.name.as_str()),
            FilterValue::Release(release) => f.write_str(release.name.as_str()),
            FilterValue::WorkItem(id) => write!(f, "#{}", id.get()),
            other => ValueText(other).fmt(f),
        }
    }
}

/// The value as plain text (see [`Plain`]).
#[must_use]
pub const fn plain(value: &FilterValue) -> Plain<'_> {
    Plain(value)
}

/// True when a value chosen for `field` under `op` replaces the values of the same key: the
/// single-valued keys (FR-VIEW-038) and `None` / `Any`, the sole value of their `=` key
/// (FR-VIEW-039).
#[must_use]
pub fn single(field: &FilterField, op: &FilterOp, value: &FilterValue) -> bool {
    let (field, op) = (*field, *op);
    let single_field = match op {
        FilterOp::Is => matches!(
            field,
            FilterField::Assignee
                | FilterField::Sprint
                | FilterField::Release
                | FilterField::Parent
                | FilterField::State
        ),
        FilterOp::IsNot => matches!(
            field,
            FilterField::Sprint | FilterField::Release | FilterField::Parent
        ),
        FilterOp::IsOneOf => false,
    };
    single_field
        || (op == FilterOp::Is
            && matches!(
                value,
                FilterValue::Special(SpecialValue::None | SpecialValue::Any)
            ))
}

/// The address of a filter bar's page without filter, as a [`fmt::Display`]:
/// `/projects/{p}/boards/{id}` for a board, `/projects/{p}/workitems` for the list.
#[derive(Debug, Clone, Copy)]
pub struct BarPath<'a> {
    /// The project.
    pub project: &'a ProjectName,
    /// The board; `None` for the Work Item list.
    pub board: Option<u16>,
}

impl fmt::Display for BarPath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.board {
            Some(board) => write!(f, "/projects/{}/boards/{board}", self.project.as_str()),
            None => write!(f, "/projects/{}/workitems", self.project.as_str()),
        }
    }
}

/// The suggestions route of a filter bar with its `view`, as a [`fmt::Display`].
#[derive(Debug, Clone, Copy)]
pub struct ValuesUrl<'a> {
    project: &'a ProjectName,
    view: FilterView,
}

impl fmt::Display for ValuesUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "/projects/{}/filter-values?view={}",
            self.project.as_str(),
            view_param(self.view)
        )
    }
}

/// The filter bar of a page (`fragments/filter_bar.html`, included by `wi_list.html` and
/// `board.html` as `bar`): one pill per value of every token, in canonical order. Every
/// address is written straight into the output (testing.md T9).
#[derive(Debug, Clone, Copy)]
pub struct FilterBar<'a> {
    project: &'a ProjectName,
    board: Option<u16>,
    view: FilterView,
    /// The filter as applied.
    pub filter: &'a AppliedFilter,
    /// The order the address of the list carries, sent with the form and kept by every link;
    /// `None` when it carries none, and for a board (FR-VIEW-054).
    pub order: Option<ListOrder>,
}

impl<'a> FilterBar<'a> {
    /// The bar of the board `board` of `project`, or of its Work Item list for `None`, under
    /// `filter`.
    #[must_use]
    pub const fn new(
        project: &'a ProjectName,
        board: Option<u16>,
        view: FilterView,
        filter: &'a AppliedFilter,
    ) -> Self {
        Self {
            project,
            board,
            view,
            filter,
            order: None,
        }
    }

    /// The bar of a list shown in the order `order` of its address.
    #[must_use]
    pub const fn with_order(self, order: Option<ListOrder>) -> Self {
        Self { order, ..self }
    }

    /// The address of the page alone: the form's `action`.
    #[must_use]
    pub const fn path(&self) -> BarPath<'a> {
        BarPath {
            project: self.project,
            board: self.board,
        }
    }

    /// The suggestions route (`data-filter-values-url`).
    #[must_use]
    pub const fn values_url(&self) -> ValuesUrl<'a> {
        ValuesUrl {
            project: self.project,
            view: self.view,
        }
    }

    /// The address of the page without filter, its order kept: the Clear link.
    #[must_use]
    pub const fn clear(&self) -> ListAddress<BarPath<'a>, &'static str> {
        ListAddress {
            path: self.path(),
            query: "",
            order: self.order,
        }
    }

    /// The canonical address without the value `value` of the token `token` (FR-VIEW-047), its
    /// order kept.
    #[must_use]
    pub const fn remove(
        &self,
        token: &usize,
        value: &usize,
    ) -> ListAddress<BarPath<'a>, Canonical<'a>> {
        ListAddress {
            path: self.path(),
            query: filter::canonical_without(self.filter, *token, *value),
            order: self.order,
        }
    }

    /// The free text, empty when absent.
    #[must_use]
    pub fn search(&self) -> &str {
        self.filter.search.as_deref().unwrap_or_default()
    }
}

/// `fragments/filter_values.html`: the menu content of the filter bar, the response to `GET
/// /projects/{p}/filter-values` (`view`, optional `field`, `op`, `q`): without `field`, the
/// fields of the view; with `field`, its operators; with `field` and `op`, its values, special
/// values first, each `button` carrying its token in `template[data-filter-token]`
/// (FR-VIEW-047; board-dom-contract.md §3.1).
#[derive(Debug, Template)]
#[template(path = "fragments/filter_values.html")]
pub struct FilterValues<'a> {
    /// The field asked for, as the business layer accepted it.
    pub field: Option<FilterField>,
    /// The operator asked for, as the business layer accepted it.
    pub op: Option<FilterOp>,
    /// The suggestions.
    pub suggestions: &'a FilterSuggestions,
}

crate::render_size!(FilterValues<'_>);
