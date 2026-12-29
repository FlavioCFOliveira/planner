//! The filter bar of the Work Item list and the Kanban boards, that of the lists of Sprints, Releases,
//! tags and members, and the suggestions fragment of `GET /projects/{p}/filter-values`
//! (FR-VIEW-035…048, FR-KBN-034, FR-SPR-041…044, FR-REL-032, FR-TAG-023, FR-ACC-029;
//! architecture.md, Board page, Filter bar; web-api.md Work Item filter, Sprint and Release filter,
//! Tag and member filter, WEBSITE routes).
//!
//! The bar is a GET form whose tokens are the applied filter (`AppliedFilter`, in canonical
//! order): one pill per value, holding its hidden input and a remove link to the canonical
//! address without that value (FR-VIEW-048), so the bar works without JavaScript. `planner.js`
//! fills its menu from `data-filter-values-url` and adds the tokens the suggestions carry in
//! `template[data-filter-token]` (board-dom-contract.md §3). Every link is written by the one
//! canonical serialiser of [`crate::filter`].
//!
//! `fragments/filter_bar.html` draws a [`FilterBar`] or a [`FieldBar`], which have the same methods.
//! The menu of a [`FieldBar`] is in the page (`fragments/field_values.html`): its one field takes
//! the literals of an enum of the domain, so there is nothing to ask for.

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, FilterField, FilterOp, FilterSuggestions, FilterValue, FilterView, ResultPage,
};
use planner_domain::values::ProjectName;

use std::fmt;

use super::boards::{Capitalised, capitalised};
use super::filters::user_name;
use super::pagination::{ListAddress, ListAt, ListOrder, PageBlock};
use super::urls::ProjectUrl;
use crate::filter::{self, Canonical, FieldQuery, ListField, ValueText};

/// The label of a field in the bar and its suggestions.
#[must_use]
pub const fn field_label(field: &ListField) -> &'static str {
    match *field {
        ListField::WorkItem(field) => match field {
            FilterField::Assignee => "Assignee",
            FilterField::Tag => "Tag",
            FilterField::Sprint => "Sprint",
            FilterField::Release => "Release",
            FilterField::Kind => "Kind",
            FilterField::Parent => "Parent",
            FilterField::State => "State",
        },
        ListField::Type => "Type",
        ListField::Role => "Role",
    }
}

/// The icon of a field in the suggestions (vendored Tabler Icons).
#[must_use]
pub const fn field_icon(field: &ListField) -> &'static str {
    match *field {
        ListField::WorkItem(field) => match field {
            FilterField::Assignee => "user",
            FilterField::Tag => "tags",
            FilterField::Sprint => "run",
            FilterField::Release => "rocket",
            FilterField::Kind => "list-details",
            FilterField::Parent => "subtask",
            FilterField::State => "check",
        },
        ListField::Type => "tags",
        ListField::Role => "users",
    }
}

/// The field `field` of the Work Item filter, for a template.
#[must_use]
pub const fn work_item_field(field: &FilterField) -> ListField {
    ListField::WorkItem(*field)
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
            FilterValue::User(user) => user_name(user.display.as_deref(), user.id.get()).fmt(f),
            FilterValue::Sprint(sprint) => f.write_str(sprint.name.as_str()),
            FilterValue::Release(release) => f.write_str(release.name.as_str()),
            FilterValue::WorkItem(id) => write!(f, "#{}", id.get()),
            other => ValueText(other).fmt(f),
        }
    }
}

/// The value of a pill or of a suggestion.
#[derive(Debug, Clone, Copy)]
pub enum PillValue<'a> {
    /// A value of the Work Item filter.
    Filter(&'a FilterValue),
    /// A literal of the domain: a state, the type of a tag or a role.
    Literal(&'static str),
}

impl<'a> PillValue<'a> {
    /// The value as an address writes it (see [`ValueText`]).
    #[must_use]
    pub const fn text(self) -> PillText<'a> {
        PillText(self)
    }

    /// The value as plain text (see [`Plain`]).
    #[must_use]
    pub const fn plain(self) -> PillPlain<'a> {
        PillPlain(self)
    }
}

/// The value `value` of the Work Item filter, for a template.
#[must_use]
pub const fn filter_value(value: &FilterValue) -> PillValue<'_> {
    PillValue::Filter(value)
}

/// The literal `value`, for a template.
#[must_use]
pub const fn literal_value(value: &&'static str) -> PillValue<'static> {
    PillValue::Literal(value)
}

/// See [`PillValue::text`].
#[derive(Debug, Clone, Copy)]
pub struct PillText<'a>(PillValue<'a>);

impl fmt::Display for PillText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            PillValue::Filter(value) => ValueText(value).fmt(f),
            PillValue::Literal(literal) => f.write_str(literal),
        }
    }
}

/// See [`PillValue::plain`].
#[derive(Debug, Clone, Copy)]
pub struct PillPlain<'a>(PillValue<'a>);

impl fmt::Display for PillPlain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            PillValue::Filter(value) => Plain(value).fmt(f),
            PillValue::Literal(literal) => f.write_str(literal),
        }
    }
}

/// One applied value of a filter bar: a pill (FR-VIEW-047).
#[derive(Debug, Clone, Copy)]
pub struct Pill<'a, A> {
    /// The field of its token.
    pub field: ListField,
    /// The operator of its token.
    pub op: FilterOp,
    /// The value.
    pub value: PillValue<'a>,
    /// The address without it, the order and the page size kept.
    pub remove: A,
}

/// One link of the selector of a list, of the state, the type or the role (FR-VIEW-052, FR-SPR-042,
/// FR-REL-032, FR-TAG-023, FR-ACC-029).
#[derive(Debug, Clone, Copy)]
pub struct StateLink<A> {
    /// The value of the field, or `All`.
    pub label: Capitalised<'static>,
    /// What it shows under the rest of the filter, as the business layer counts it.
    pub count: u64,
    /// The list shown is this one.
    pub current: bool,
    /// The list with the value replaced, at its first page.
    pub href: A,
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
    /// The page size the address of the list carries, sent and kept as `order` (FR-VIEW-054).
    pub limit: Option<u16>,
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
            limit: None,
        }
    }

    /// The bar of a list whose address states `at`: it keeps its order and its page size.
    #[must_use]
    pub const fn of_list(self, at: ListAt) -> Self {
        Self {
            order: at.order,
            limit: at.limit,
            ..self
        }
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
    pub const fn values_url(&self) -> Option<ValuesUrl<'a>> {
        Some(ValuesUrl {
            project: self.project,
            view: self.view,
        })
    }

    /// The pills: one per value of every token, in canonical order.
    pub fn pills(&self) -> impl Iterator<Item = Pill<'a, ListAddress<BarPath<'a>, Canonical<'a>>>> {
        let bar = *self;
        let tokens = bar.filter.tokens.iter().enumerate();
        tokens.flat_map(move |(t, token)| {
            let values = token.values.iter().enumerate();
            values.map(move |(v, value)| Pill {
                field: ListField::WorkItem(token.field),
                op: token.op,
                value: PillValue::Filter(value),
                remove: bar.remove(t, v),
            })
        })
    }

    /// The address of the page without filter, its order and its page size kept: the Clear link.
    #[must_use]
    pub const fn clear(&self) -> ListAddress<BarPath<'a>, &'static str> {
        ListAddress {
            path: self.path(),
            query: "",
            order: self.order,
            limit: self.limit,
        }
    }

    /// The canonical address without the value `value` of the token `token` (FR-VIEW-047), its
    /// order and its page size kept.
    const fn remove(&self, token: usize, value: usize) -> ListAddress<BarPath<'a>, Canonical<'a>> {
        ListAddress {
            path: self.path(),
            query: filter::canonical_without(self.filter, token, value),
            order: self.order,
            limit: self.limit,
        }
    }

    /// The free text, empty when absent.
    #[must_use]
    pub fn search(&self) -> &str {
        self.filter.search.as_deref().unwrap_or_default()
    }
}

/// The address of a list filtered by one field and a free text.
pub type FieldListUrl<'a> = ListAddress<ProjectUrl<'a>, FieldQuery<'a>>;

/// The filter bar of a list whose filter is one field and a free text, and the other links of its page
/// that keep that filter: the Sprints, the Releases, the tags and the members (FR-SPR-041…044,
/// FR-REL-032, FR-TAG-023, FR-ACC-029).
#[derive(Debug, Clone, Copy)]
pub struct FieldBar<'a> {
    path: ProjectUrl<'a>,
    filter: FieldQuery<'a>,
    at: ListAt,
    /// The one field of the filter.
    pub field: ListField,
    /// The literals that the field takes, for its suggestions.
    pub literals: &'static [&'static str],
    /// The order the address carries, as [`FilterBar::order`].
    pub order: Option<ListOrder>,
    /// The page size the address carries, as [`FilterBar::limit`].
    pub limit: Option<u16>,
}

impl<'a> FieldBar<'a> {
    /// The bar of the list at `path` under `filter`, as applied, whose field takes
    /// `literals` and whose address states `at`.
    #[must_use]
    pub const fn new(
        path: ProjectUrl<'a>,
        filter: FieldQuery<'a>,
        literals: &'static [&'static str],
        at: ListAt,
    ) -> Self {
        Self {
            path,
            filter,
            at,
            field: filter.field,
            literals,
            order: at.order,
            limit: at.limit,
        }
    }

    /// The address of the page alone: the form's `action`.
    #[must_use]
    pub const fn path(&self) -> ProjectUrl<'a> {
        self.path
    }

    /// None: the suggestions are in the page.
    #[must_use]
    pub const fn values_url(&self) -> Option<ValuesUrl<'a>> {
        None
    }

    /// The first page of the list under `query` in the order `order`, its page size kept.
    const fn url(&self, query: FieldQuery<'a>, order: Option<ListOrder>) -> FieldListUrl<'a> {
        ListAddress {
            path: self.path,
            query,
            order,
            limit: self.limit,
        }
    }

    /// The list with the value `value` in the place of any other, or without one for `None`; the free
    /// text, the order and the page size kept.
    const fn with_value(&self, value: Option<&'static str>) -> FieldListUrl<'a> {
        self.url(
            FieldQuery {
                value,
                ..self.filter
            },
            self.order,
        )
    }

    /// The pill of the value applied, if any.
    pub fn pills(&self) -> impl Iterator<Item = Pill<'static, FieldListUrl<'a>>> {
        let (field, remove) = (self.field, self.with_value(None));
        self.filter.value.into_iter().map(move |value| Pill {
            field,
            op: FilterOp::Is,
            value: PillValue::Literal(value),
            remove,
        })
    }

    /// The address of the page without filter, its order and its page size kept: the Clear link.
    #[must_use]
    pub const fn clear(&self) -> FieldListUrl<'a> {
        let none = FieldQuery {
            field: self.field,
            value: None,
            search: None,
        };
        self.url(none, self.order)
    }

    /// The free text, empty when absent.
    #[must_use]
    pub fn search(&self) -> &'a str {
        self.filter.search.unwrap_or_default()
    }

    /// The link of the selector to the value `value`, or to `All` for `None`, which shows `count`
    /// entries (FR-SPR-042).
    #[must_use]
    pub fn link(&self, value: Option<&'static str>, count: u32) -> StateLink<FieldListUrl<'a>> {
        StateLink {
            label: capitalised(value.unwrap_or("All")),
            count: u64::from(count),
            current: self.filter.value == value,
            href: self.with_value(value),
        }
    }

    /// The first page of the list in the other order, under the same filter (FR-VIEW-053).
    #[must_use]
    pub const fn other_order(&self) -> FieldListUrl<'a> {
        self.url(self.filter, Some(self.at.other_order()))
    }

    /// The pagination block of the list of which `shown` is a page (FR-PLT-027).
    #[must_use]
    pub const fn block<T>(&self, shown: &ResultPage<T>) -> PageBlock<FieldListUrl<'a>> {
        PageBlock::list(self.path, self.filter, self.at, shown)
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
    /// The suggestions, with the field and the operator that they are of.
    pub suggestions: &'a FilterSuggestions,
}

crate::render_size!(FilterValues<'_>);
