//! The `Views` unit: the Gantt view model, and the unpaged `FilterOptions` and `TagOptions`
//! (layered-architecture.md, Business units; project-views.md; business-outputs.md, Gantt view
//! model, Sprints and Releases).
//!
//! Every operation is a read that decides nothing, so it runs with plain reads after the plain
//! permission check (layered-architecture.md, Transactions). The Gantt geometry is computed
//! here, in whole UTC calendar days with integer arithmetic only; the presentation layer only
//! scales day offsets to pixels (business-outputs.md, Gantt view model).

use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    FilterInput, FilterOptions, GanttAxis, GanttHistory, GanttLabel, GanttRelease, GanttRow,
    GanttSpan, GanttSprint, GanttView, ReleaseOption, SprintOption, TagOptions,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::views::IViewService;
use planner_data::backend::IDataBackend;
use planner_data::repositories::{TagFilter, WorkItemFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{Release, Sprint, WorkItem};
use planner_domain::ids::{ReleaseId, SprintId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTime};
use planner_domain::values::Title;
use time::Date;

use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::permission::Need;
use crate::internal::plumbing::project::tags;
use crate::internal::refusal::from_op;
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::unit::{ProjectDeps, all_pages};

/// The `Views` unit (LA2 naming: `IViewService` / `ViewService`), over the data source `D`, the
/// clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct ViewService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> ViewService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

impl<B, D, C, R, P> IViewService for ViewService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn gantt(
        &self,
        caller: &Caller,
        project: &str,
        filter: &FilterInput,
    ) -> Result<GanttView, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        // The filters select Work Items only; every Sprint and Release is drawn whatever the
        // filters (FR-VIEW-006, FR-VIEW-017).
        let filter = WorkItemFilter {
            sprint: filter.sprint.map(SprintId::new),
            release: filter.release.map(ReleaseId::new),
            ..WorkItemFilter::default()
        };
        let items =
            calls::all_work_items::<B, P::WorkItems>(repositories.work_items(), name, &filter)
                .await
                .map_err(from_op)?;
        let sprints = calls::all_sprints::<B, P::Sprints>(repositories.sprints(), name)
            .await
            .map_err(from_op)?;
        let releases = calls::all_releases::<B, P::Releases>(repositories.releases(), name)
            .await
            .map_err(from_op)?;
        Ok(gantt_view(
            &items,
            &sprints,
            &releases,
            self.deps.clock.today(),
        ))
    }

    async fn filter_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<FilterOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        let sprints = calls::all_sprints::<B, P::Sprints>(repositories.sprints(), name)
            .await
            .map_err(from_op)?;
        let releases = calls::all_releases::<B, P::Releases>(repositories.releases(), name)
            .await
            .map_err(from_op)?;
        Ok(FilterOptions {
            sprints: sprints
                .iter()
                .map(|s| SprintOption {
                    id: s.id,
                    name: s.name().clone(),
                })
                .collect(),
            releases: releases
                .iter()
                .map(|r| ReleaseOption {
                    id: r.id,
                    name: r.name().clone(),
                })
                .collect(),
        })
    }

    async fn tag_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<TagOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repository = self.deps.project.tags();
        let filter = TagFilter {};
        let tags = all_pages(|request| {
            let filter = &filter;
            async move { tags::list::<B, P::Tags>(repository, None, name, filter, &request).await }
        })
        .await
        .map_err(from_op)?;
        Ok(TagOptions { tags })
    }
}

// ---------------------------------------------------------------------------------------------
// Gantt geometry
// ---------------------------------------------------------------------------------------------

/// A bar between the date of the field that starts it and the date of the field that ends it,
/// before the axis is known.
#[derive(Debug, Clone, Copy)]
struct Bar {
    start: Date,
    end: Date,
}

impl Bar {
    const fn new(start: Date, end: Date) -> Self {
        Self { start, end }
    }

    /// The earlier and the later of the two dates.
    fn bounds(self) -> (Date, Date) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }
}

/// A Gantt row in dates, before the axis is known (business-outputs.md, Gantt view model).
#[derive(Debug)]
struct RowDates {
    wiid: WorkItemId,
    title: Title,
    plan: Option<Bar>,
    plan_marker: Option<Date>,
    /// The history bar and whether the Work Item is open.
    history: Option<(Bar, bool)>,
    close_marker: Option<Date>,
}

impl RowDates {
    /// The row of `item`, `today` being the current UTC date (FR-VIEW-004, FR-VIEW-005,
    /// FR-VIEW-011…014).
    fn of(item: &WorkItem, today: Date) -> Self {
        let (plan, plan_marker) = match (item.planstart, item.planend) {
            (Some(start), Some(end)) => (Some(Bar::new(start.get(), end.get())), None),
            (Some(one), None) | (None, Some(one)) => (None, Some(one.get())),
            (None, None) => (None, None),
        };
        let closed = item.closeddt().map(date_of);
        let (history, close_marker) = match (item.starteddt.map(date_of), closed) {
            (Some(started), Some(closed)) => (Some((Bar::new(started, closed), false)), None),
            (Some(started), None) => (Some((Bar::new(started, today), true)), None),
            (None, Some(closed)) => (None, Some(closed)),
            (None, None) => (None, None),
        };
        Self {
            wiid: item.id,
            title: item.title.clone(),
            plan,
            plan_marker,
            history,
            close_marker,
        }
    }

    /// True when the row draws at least one bar or marker (FR-VIEW-015).
    const fn is_drawn(&self) -> bool {
        self.plan.is_some()
            || self.plan_marker.is_some()
            || self.history.is_some()
            || self.close_marker.is_some()
    }

    /// Every date the row draws.
    fn dates(&self) -> impl Iterator<Item = Date> {
        let bar = |b: Bar| [b.start, b.end];
        self.plan
            .map(bar)
            .into_iter()
            .flatten()
            .chain(self.history.map(|(b, _)| bar(b)).into_iter().flatten())
            .chain(self.plan_marker)
            .chain(self.close_marker)
    }
}

/// The UTC date of a date-time (business-outputs.md: a date-time contributes its UTC date).
const fn date_of(value: UtcDateTime) -> Date {
    value.get().date()
}

/// The earliest and the latest drawn date (FR-VIEW-016).
#[derive(Debug, Default)]
struct Extent(Option<(Date, Date)>);

impl Extent {
    fn include(&mut self, date: Date) {
        self.0 = Some(match self.0 {
            None => (date, date),
            Some((first, last)) => (first.min(date), last.max(date)),
        });
    }
}

/// The axis over `first ..= last`: its start, its length in days and the first day of every
/// month within it (FR-VIEW-016).
fn axis(first: Date, last: Date) -> GanttAxis {
    let start = first.to_julian_day();
    let end = last.to_julian_day();
    // The first day of the month that starts on or after `first`.
    let mut month = if first.day() == 1 {
        start
    } else {
        start - i32::from(first.day() - 1) + i32::from(first.month().length(first.year()))
    };
    let mut month_labels = Vec::new();
    while month <= end {
        let Ok(date) = Date::from_julian_day(month) else {
            break;
        };
        month_labels.push(GanttLabel {
            day: month.abs_diff(start),
            date: UtcDate::new(date),
        });
        month += i32::from(date.month().length(date.year()));
    }
    GanttAxis {
        start: UtcDate::new(first),
        days: end.abs_diff(start) + 1,
        month_labels,
    }
}

/// The Gantt view model of the Work Items selected by the filters, every Sprint and every
/// Release, `today` being the current UTC date from the business clock (business-outputs.md,
/// Gantt view model; FR-VIEW-003…018). Every position is a whole number of days from the axis
/// start, computed with integer arithmetic on Julian day numbers.
fn gantt_view(
    items: &[WorkItem],
    sprints: &[Sprint],
    releases: &[Release],
    today: UtcDate,
) -> GanttView {
    let today = today.get();
    let mut rows: Vec<RowDates> = items
        .iter()
        .map(|item| RowDates::of(item, today))
        .filter(RowDates::is_drawn)
        .collect();
    rows.sort_by_key(|r| r.wiid);
    let releases: Vec<&Release> = releases
        .iter()
        .filter(|r| r.plandt().is_some() || r.releaseddt().is_some())
        .collect();

    let mut extent = Extent::default();
    for date in rows.iter().flat_map(RowDates::dates) {
        extent.include(date);
    }
    for sprint in sprints {
        extent.include(sprint.startdt().get());
        extent.include(sprint.enddt().get());
    }
    for date in releases
        .iter()
        .flat_map(|r| r.plandt().into_iter().chain(r.releaseddt()))
    {
        extent.include(date.get());
    }
    // Nothing drawn: no row, no Sprint and no Release (FR-VIEW-018).
    let Extent(Some((first, last))) = extent else {
        return GanttView {
            axis: None,
            rows: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
        };
    };

    let origin = first.to_julian_day();
    let offset = |date: Date| date.to_julian_day().abs_diff(origin);
    let span = |bar: Bar| {
        let (from, to) = bar.bounds();
        GanttSpan {
            from: offset(from),
            to: offset(to),
            inverted: bar.start > bar.end,
        }
    };
    GanttView {
        axis: Some(axis(first, last)),
        rows: rows
            .into_iter()
            .map(|row| GanttRow {
                wiid: row.wiid,
                title: row.title,
                plan: row.plan.map(span),
                plan_marker: row.plan_marker.map(offset),
                history: row.history.map(|(bar, open)| GanttHistory {
                    span: span(bar),
                    open,
                }),
                close_marker: row.close_marker.map(offset),
            })
            .collect(),
        sprints: sprints
            .iter()
            .map(|s| GanttSprint {
                id: s.id,
                name: s.name().clone(),
                span: span(Bar::new(s.startdt().get(), s.enddt().get())),
            })
            .collect(),
        releases: releases
            .into_iter()
            .map(|r| GanttRelease {
                id: r.id,
                name: r.name().clone(),
                planned: r.plandt().map(|d| offset(d.get())),
                released: r.releaseddt().map(|d| offset(d.get())),
            })
            .collect(),
    }
}
