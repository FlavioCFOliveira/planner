//! Heap allocations of the Gantt geometry (business-outputs.md, Gantt view model; rmp #59).
//!
//! `dhat::Alloc` is the global allocator of this test binary, and its one test function runs
//! the one testing-mode `Profiler` (dhat panics when two run at a time; testing.md T9). The
//! inputs are built before the count, so `HeapStats` counts the allocations of `gantt_view`
//! alone: one per output collection (rows, Sprint bands, Release markers, month labels), each at
//! its exact length, whatever the number of Work Items. The labels move from the inputs into
//! the output, so no row, band or marker allocates.

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

use planner_business::views::gantt_view;
use planner_domain::entities::{Release, Sprint, WorkItem};
use planner_domain::enums::{SprintState, WorkItemKind};
use planner_domain::ids::{ReleaseId, SprintId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{LongText, Name200, Title};
use time::{Date, Duration, Month, PrimitiveDateTime, Time};

/// The first day of the fixtures.
fn day(offset: i64) -> Date {
    Date::from_calendar_date(2026, Month::January, 1).expect("date") + Duration::days(offset)
}

fn at(offset: i64) -> UtcDateTimeMs {
    UtcDateTimeMs::from_millis(PrimitiveDateTime::new(day(offset), Time::MIDNIGHT))
        .expect("date-time")
}

/// `n` Work Items, by ascending id, cycling through the five row shapes: a plan bar and a
/// closed history bar, a plan marker and an open history bar, an inverted plan bar, a close
/// marker, nothing drawn.
fn items(n: u32) -> Vec<WorkItem> {
    (1..=n)
        .map(|id| {
            let o = i64::from(id % 600);
            let date = |offset: i64| Some(UtcDate::new(day(offset)));
            let (planstart, planend, starteddt, closeddt) = match id % 5 {
                0 => (date(o), date(o + 10), Some(at(o + 1)), Some(at(o + 12))),
                1 => (date(o), None, Some(at(o + 2)), None),
                2 => (date(o + 9), date(o), None, None),
                3 => (None, None, None, Some(at(o + 3))),
                _ => (None, None, None, None),
            };
            WorkItem::restore(
                WorkItemId::new(id).expect("id"),
                WorkItemKind::Task,
                Title::new(&format!("Work item {id}")).expect("title"),
                LongText::new("description").expect("desc"),
                None,
                planstart,
                planend,
                starteddt,
                closeddt,
                None,
                None,
                None,
            )
        })
        .collect()
}

fn sprints(n: u16) -> Vec<Sprint> {
    (1..=n)
        .map(|id| {
            let o = i64::from(id) * 14;
            Sprint::restore(
                SprintId::new(id),
                Name200::new(&format!("Sprint {id}")).expect("name"),
                None,
                UtcDate::new(day(o)),
                UtcDate::new(day(o + 13)),
                SprintState::Planned,
            )
        })
        .collect()
}

/// `n` Releases; one in four has no date and draws nothing.
fn releases(n: u16) -> Vec<Release> {
    (1..=n)
        .map(|id| {
            let o = i64::from(id) * 30;
            let date = |offset: i64| Some(UtcDate::new(day(offset)));
            let (plandt, releaseddt) = match id % 4 {
                0 => (None, None),
                1 => (date(o), None),
                2 => (None, date(o)),
                _ => (date(o), date(o + 3)),
            };
            Release::restore(
                ReleaseId::new(id),
                Name200::new(&format!("Release {id}")).expect("name"),
                None,
                plandt,
                releaseddt,
            )
        })
        .collect()
}

#[test]
fn the_gantt_geometry_allocates_each_output_once_at_its_exact_length() {
    let today = UtcDate::new(day(400));
    // The volumes of NFR-PERF-005 (10,000 rows), then a small chart: the count does not grow.
    let inputs = [
        (items(10_000), sprints(50), releases(20)),
        (items(10), sprints(2), releases(4)),
    ];
    let profiler = dhat::Profiler::builder().testing().build();
    // The counter sees an allocation: the checks below are not vacuous.
    let before = dhat::HeapStats::get();
    let probe: Vec<u8> = std::hint::black_box(Vec::with_capacity(8));
    let after = dhat::HeapStats::get();
    drop(probe);
    dhat::assert_eq!(after.total_blocks - before.total_blocks, 1);

    for (items, sprints, releases) in inputs {
        let drawn_rows = items.len() / 5 * 4;
        let (n_sprints, drawn_releases) = (sprints.len(), releases.len() / 4 * 3);
        let before = dhat::HeapStats::get();
        let view = gantt_view(items, sprints, releases, today);
        let after = dhat::HeapStats::get();
        let axis = view.axis.as_ref().expect("axis");
        println!(
            "gantt_view: {} allocation(s) for {} rows, {} Sprints, {} Releases, {} month labels",
            after.total_blocks - before.total_blocks,
            view.rows.len(),
            view.sprints.len(),
            view.releases.len(),
            axis.month_labels.len()
        );
        dhat::assert_eq!(after.total_blocks - before.total_blocks, 4);
        dhat::assert_eq!(
            (view.rows.len(), view.rows.capacity()),
            (drawn_rows, drawn_rows)
        );
        dhat::assert_eq!(
            (view.sprints.len(), view.sprints.capacity()),
            (n_sprints, n_sprints)
        );
        dhat::assert_eq!(
            (view.releases.len(), view.releases.capacity()),
            (drawn_releases, drawn_releases)
        );
        dhat::assert!(!axis.month_labels.is_empty());
        dhat::assert_eq!(axis.month_labels.len(), axis.month_labels.capacity());
        dhat::assert!(view.rows.is_sorted_by_key(|row| row.wiid));
    }
    drop(profiler);
}
