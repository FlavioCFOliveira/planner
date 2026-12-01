---
title: Project views
status: draft
last-reviewed: 2026-12-01
related: [work-items.md, kanban-boards.md, sprints.md, releases.md, cli.md]
---

# Project views

## Overview

The WEBSITE offers several ways of viewing a project. The CLI offers the same views for AI agents ([cli.md](cli.md)). Kanban boards are specified in [kanban-boards.md](kanban-boards.md).

## Functional Requirements

- FR-VIEW-001: The WEBSITE SHALL offer three views of a project: the Work Item list, Kanban boards and the Gantt chart.
- FR-VIEW-002: The Work Item list SHALL list the project's Work Items.
- FR-VIEW-003: The Gantt chart SHALL show a timeline of the project.
- FR-VIEW-004: The Gantt chart SHALL show planning from each Work Item's `planstart` and `planend`. WHERE a Work Item has both `planstart` and `planend`, the Gantt chart SHALL show a planned bar for it; WHERE it lacks either date, the Gantt chart SHALL NOT show a planned bar for it (FR-VIEW-011).
- FR-VIEW-011: WHERE a Work Item has exactly one of `planstart` and `planend`, the Gantt chart SHALL show a single-date marker for it on that date, and no planned bar.
- FR-VIEW-005: The Gantt chart SHALL show history from each Work Item's `starteddt` and `closeddt`. WHERE a Work Item is closed and has a `starteddt`, the Gantt chart SHALL show a history bar for it between its `starteddt` and its `closeddt`.
- FR-VIEW-013: WHERE a Work Item is closed and has no `starteddt`, the Gantt chart SHALL show a single-date marker for it on the date of its `closeddt`, and no history bar.
- FR-VIEW-014: WHERE the start of a history bar or a planned bar is later than its end (FR-WI-014), the Gantt chart SHALL draw the bar from the earlier date to the later date and SHALL mark it with an indication that its dates are inverted.
- FR-VIEW-012: WHERE a Work Item is open (empty `closeddt`) and has a `starteddt`, the Gantt chart SHALL show a history bar for it from its `starteddt` up to the current UTC date (FR-PLT-005), visually marked as still open. WHERE an open Work Item has no `starteddt`, the Gantt chart SHALL NOT show a history bar for it.
- FR-VIEW-006: The Work Item list, Kanban boards and the Gantt chart SHALL each be filterable by Sprint and by Release. On the Gantt chart, these filters SHALL select Work Items only (FR-VIEW-017).
- FR-VIEW-015: The Gantt chart SHALL show one row for each Work Item that, after the filters of FR-VIEW-006, has at least one history bar, planned bar or single-date marker, and SHALL show no row for any other Work Item. The rows SHALL be ordered by Work Item `id`, ascending. Each row SHALL be labelled `#<id> <title>`, where `<id>` is the Work Item `id` and `<title>` its `title`.
- FR-VIEW-016: The time axis of the Gantt chart SHALL span from the earliest to the latest date of any element it draws, including the current UTC date WHEN an open Work Item's history bar is drawn (FR-VIEW-012). The axis SHALL have a grid line for each day and SHALL show a date label on the first day of each month.
- FR-VIEW-017: The Gantt chart SHALL always show every Sprint (FR-VIEW-007) and every Release (FR-VIEW-008, FR-VIEW-009) of the project, whatever Sprint or Release filter is applied.
- FR-VIEW-018: IF, after the filters of FR-VIEW-006, the Gantt chart has no Work Item row (FR-VIEW-015) and no Sprint or Release to draw, THEN it SHALL show the message "Nothing to show for these filters" and SHALL NOT show a time axis.
- FR-VIEW-007: The Gantt chart SHALL show each Sprint as an interval (a band) from its `startdt` to its `enddt`.
- FR-VIEW-008: The Gantt chart SHALL show each Release as a milestone at its `plandt`, when `plandt` is set.
- FR-VIEW-010: The Gantt chart SHALL position every element from the stored UTC values of the fields above ([NFR-DATA-001](overview.md#non-functional-requirements), FR-PLT-005) and SHALL display them in UTC (FR-PLT-007).
- FR-VIEW-009: The Gantt chart SHALL show a second marker for each Release at its `releaseddt`, when `releaseddt` is set.

## Acceptance Criteria

- Given a Work Item with `planstart` 2026-12-01 and `planend` 2026-12-10, when the Gantt chart is shown, then it shows a planned bar for that Work Item from 2026-12-01 to 2026-12-10.
- Given a Work Item with `planstart` 2026-12-01 and no `planend`, when the Gantt chart is shown, then it shows a single-date marker for that Work Item on 2026-12-01 and no planned bar.
- Given a Work Item with `planend` 2026-12-10 and no `planstart`, when the Gantt chart is shown, then it shows a single-date marker for that Work Item on 2026-12-10 and no planned bar.
- Given a Work Item with neither `planstart` nor `planend`, when the Gantt chart is shown, then it shows neither a planned bar nor a single-date marker for that Work Item.
- Given an open Work Item with `starteddt` 2026-11-20 10:00:00 UTC, when the Gantt chart is shown on 2026-12-01 (UTC), then it shows a history bar for that Work Item from 2026-11-20 to 2026-12-01, marked as still open.
- Given an open Work Item with no `starteddt`, when the Gantt chart is shown, then it shows no history bar for that Work Item.
- Given a Work Item that is reopened after being closed, when the Gantt chart is shown, then its history bar, if it has a `starteddt`, runs to the current UTC date and is marked as still open.
- Given a closed Work Item with no `starteddt` and `closeddt` 2026-11-28 09:30:00 UTC, when the Gantt chart is shown, then it shows a single-date marker for that Work Item on 2026-11-28 and no history bar.
- Given a closed Work Item with `starteddt` 2026-11-25 08:00:00 UTC and `closeddt` 2026-11-20 17:00:00 UTC, when the Gantt chart is shown, then its history bar runs from 2026-11-20 to 2026-11-25 and is marked as having inverted dates.
- Given a Work Item with `planstart` 2026-12-10 and `planend` 2026-12-01, when the Gantt chart is shown, then its planned bar runs from 2026-12-01 to 2026-12-10 and is marked as having inverted dates.
- Given Work Items #7 and #3, each with a planned bar, and Work Item #5 with no dates and open, when the Gantt chart is shown, then it shows the rows `#3 <title of #3>` and `#7 <title of #7>`, in that order, and no row for #5.
- Given Work Item #4 assigned to Sprint A and Work Item #6 assigned to Sprint B, both with planned bars, when the Gantt chart is filtered by Sprint A, then it shows a row for #4 and no row for #6, and it still shows both Sprint A and Sprint B and every Release of the project.
- Given, as the only drawn elements, a Sprint from 2026-10-15 to 2026-10-28 and an open Work Item with `starteddt` 2026-11-03 10:00:00 UTC, when the Gantt chart is shown on 2026-12-01 (UTC), then the time axis spans from 2026-10-15 to 2026-12-01, with a grid line for each day and date labels on 2026-11-01 and 2026-12-01.
- Given a project with no Sprint and no Release, filtered so that no Work Item has a bar or marker, when the Gantt chart is shown, then it shows "Nothing to show for these filters" and no time axis.

## Dependencies

[work-items.md](work-items.md) (date fields), [sprints.md](sprints.md), [releases.md](releases.md), [kanban-boards.md](kanban-boards.md), [cli.md](cli.md).

## Glossary References

[Work Item](glossary.md#work-item-wi), [Kanban board](glossary.md#kanban-board), [Sprint](glossary.md#sprint), [Release](glossary.md#release).
