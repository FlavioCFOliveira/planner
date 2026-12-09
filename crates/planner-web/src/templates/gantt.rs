//! The Gantt chart of `/projects/{p}/gantt`: the Sprint and Release filters and one inline SVG
//! drawn from the business `GanttView` (FR-VIEW-003…018, FR-PLT-008; business-outputs.md Gantt
//! view model; web-api.md W7).
//!
//! The view model carries every position as a whole number of UTC days from the axis start.
//! This module only scales them: a day offset times [`PX_PER_DAY`], and a row position from the
//! row index, in integers. It does no date arithmetic, reads no clock and filters nothing
//! (business-outputs.md Gantt view model). The marks are classes of `planner.css`; the SVG
//! carries geometry attributes only, no `style` (security.md SE7).

use askama::Template;
use planner_business_contracts::dto::{
    FilterOptions, GanttAxis, GanttSpan, GanttView, ProjectContext,
};

use super::filters;
use super::layout::PageCaller;

/// Horizontal scale: pixels per UTC day.
pub const PX_PER_DAY: u32 = 16;
/// Height of one Work Item row, in pixels.
pub const ROW_HEIGHT: u32 = 24;
/// Width of the row label column (`#<id> <title>`), in pixels.
pub const LABEL_WIDTH: u32 = 320;
/// Height of the header: month labels, then Sprint and Release labels, in pixels.
pub const HEADER_HEIGHT: u32 = 44;

/// The active filters of the Gantt chart: `sprint`, `release`; they select Work Items only
/// (FR-VIEW-006, FR-VIEW-017).
///
/// The values are the primitives of the request's query string: the presentation layer never
/// constructs a domain id from input (LA10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GanttFilters {
    /// The Sprint filter (a Sprint id).
    pub sprint: Option<u16>,
    /// The Release filter (a Release id).
    pub release: Option<u16>,
}

/// `gantt.html`: the Gantt chart page: the Sprint and Release filter form (FR-VIEW-006), then
/// either "Nothing to show for these filters" when `view.axis` is `None` (FR-VIEW-018) or the
/// chart and its legend (FR-VIEW-003…017).
#[derive(Debug, Template)]
#[template(path = "gantt.html")]
pub struct GanttPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Gantt view model.
    pub view: &'a GanttView,
    /// Every Sprint and Release of the project: the options of the filters.
    pub options: &'a FilterOptions,
    /// The active filters.
    pub filters: GanttFilters,
}

/// The left edge of the day `day` (an offset from the axis start), in pixels.
#[must_use]
pub const fn x(day: &u32) -> u32 {
    LABEL_WIDTH.saturating_add(day.saturating_mul(PX_PER_DAY))
}

/// The middle of the day `day`, in pixels: where a single-date mark is drawn.
#[must_use]
pub const fn mid(day: &u32) -> u32 {
    x(day).saturating_add(PX_PER_DAY / 2)
}

/// The width of a bar from `span.from` to `span.to`, both days included, in pixels.
#[must_use]
pub const fn bar_width(span: &GanttSpan) -> u32 {
    span.to
        .saturating_sub(span.from)
        .saturating_add(1)
        .saturating_mul(PX_PER_DAY)
}

/// The top of the row at `index` (0-based, in the view model's order), in pixels.
#[must_use]
pub fn row_y(index: &usize) -> u32 {
    let index = u32::try_from(*index).unwrap_or(u32::MAX);
    HEADER_HEIGHT.saturating_add(index.saturating_mul(ROW_HEIGHT))
}

/// The width of the chart: the label column and `axis.days` days, in pixels.
#[must_use]
pub const fn chart_width(axis: &GanttAxis) -> u32 {
    x(&axis.days)
}

/// The height of the chart: the header and `rows` rows, at least one so that Sprints and
/// Releases stay visible without rows, in pixels.
#[must_use]
pub fn chart_height(rows: usize) -> u32 {
    row_y(&rows.max(1))
}

crate::render_size!(GanttPage<'_>);
