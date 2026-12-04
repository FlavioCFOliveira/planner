---
title: Project views
status: draft
last-reviewed: 2026-12-03
related: [work-items.md, closing-rules.md, actors-and-roles.md, kanban-boards.md, sprints.md, releases.md, cli.md, multi-project.md]
---

# Project views

## Overview

The WEBSITE offers several ways of viewing a project. The CLI offers the same views for AI agents ([cli.md](cli.md)). Kanban boards are specified in [kanban-boards.md](kanban-boards.md).

In addition, the WEBSITE offers each project an Overview page, the project's home page, which shows the Work Item tree: the open Work Items arranged by the hierarchy of [work-items.md](work-items.md#hierarchy), with the progress of their Tasks ([Overview page](#overview-page)). The WEBSITE home shows the Overview page of the user's current project, and the project switcher moves the user between projects ([multi-project.md](multi-project.md#project-list-current-project-and-switcher)).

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

### Overview page

- FR-VIEW-019: The WEBSITE SHALL offer, for each project, an Overview page, which is the project's home page. The Overview page SHALL show the project's Work Item tree. The Overview page has no Sprint or Release filter. The Overview page and its Work Item tree SHALL be offered by the WEBSITE only: the CLI SHALL NOT offer them, and they are not among the views that FR-CLI-001 requires the CLI to provide.
- FR-VIEW-020: The Overview page SHALL be available to every user who can consult the project: users with the `viewer`, `member` or `owner` role in the project, and platform administrators (FR-ACC-005, FR-ACC-006).
- FR-VIEW-021: The Work Item tree SHALL show only open Work Items. It SHALL NOT show any closed Work Item, and SHALL NOT show any Issue, open or closed (BR-WI-013).
- FR-VIEW-022: The top level of the Work Item tree SHALL consist of:
  1. a root node for each open Epic, ordered by Work Item `id`, ascending;
  2. after the Epic root nodes, a root node for each open Defect, Refactoring and Spike, ordered together by Work Item `id`, ascending, whatever their `kind`;
  3. after all the root nodes, a group labelled "No parent", which SHALL hold a node for each open Feature, User Story and Task that has no parent, ordered by Work Item `id`, ascending. WHERE the project has no such Work Item, the tree SHALL NOT show the "No parent" group.
- FR-VIEW-023: Below each node, the Work Item tree SHALL show a node for each open child of its Work Item (BR-WI-014), ordered by Work Item `id`, ascending, and SHALL repeat this below each child node, to any depth.
- FR-VIEW-024: Each node of the Work Item tree SHALL show its Work Item's `kind`, its `id` written as `#<id>` and its `title` as a link to the Work Item. A node SHALL NOT show the Work Item's state, because the tree shows only open Work Items (FR-VIEW-021).
- FR-VIEW-025: WHERE the Work Item of a node has at least one descendant Task, open or closed, the node SHALL show the progress of that Work Item as `<closed>/<total>`, where `<total>` is the number of its descendant Tasks and `<closed>` is the number of those Tasks that are closed, together with a progress bar filled in the proportion `<closed>` divided by `<total>`. Descendant Tasks that the tree hides because they are closed (FR-VIEW-021) SHALL be counted. WHERE the Work Item of a node has no descendant Task, the node SHALL show neither progress nor a progress bar. The "No parent" group SHALL show neither progress nor a progress bar.
- FR-VIEW-026: The user SHALL be able to expand and collapse the "No parent" group and each node that has at least one child node in the tree. WHEN the Overview page is shown, the root nodes and the "No parent" group SHALL be expanded, so that their child nodes are visible, and every other node SHALL be collapsed.
- FR-VIEW-027: IF the Work Item tree has no node to show (FR-VIEW-021, FR-VIEW-022), THEN the Overview page SHALL show the message "No open Work Items" in place of the tree.

## Business Rules

- BR-VIEW-001: Every descendant of a closed Work Item is closed. This follows from the closing rules: a Work Item cannot be closed while it has open children (BR-CLS-001); a Work Item cannot be created or reopened under a closed parent (FR-CLS-002); and an open Work Item cannot be given a closed parent (FR-CLS-005). As a consequence, hiding closed Work Items in the Work Item tree (FR-VIEW-021) never hides an open Work Item, and every open Feature, User Story or Task that has a parent appears below that parent, never in the "No parent" group.
- BR-VIEW-002: Because a Task has no children (BR-WI-014), a Task node never shows progress (FR-VIEW-025). A Work Item's progress counts all its descendant Tasks, at any depth: for an Epic, the Tasks of the User Stories of its Features; for a Feature, the Tasks of its User Stories; for a User Story, Defect, Refactoring or Spike, its Tasks.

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
- Given an open Epic #1 with an open Feature #2, which has an open User Story #3 with Tasks #4 (closed), #5 (open) and #6 (open), when the Overview page is shown, then the tree shows the root node `#1` expanded, the node `#2` below it, the node `#3` below `#2`, and the nodes `#5` and `#6` below `#3`, not `#4`; and the nodes `#1`, `#2` and `#3` each show progress `1/3` with a progress bar one third filled, while the nodes `#5` and `#6` show no progress.
- Given the project of the previous scenario and no other Work Item, when the Overview page is shown, then the node `#2` and the node `#3` are collapsed and the user can expand and collapse each of them, and the tree shows no "No parent" group.
- Given an open Defect #10 with an open Task #11 and a closed Task #12, when the Overview page is shown, then the tree shows the root node `#10` with progress `1/2` and, below it, the node `#11` only.
- Given an open Spike #13 with no Task, when the Overview page is shown, then the tree shows the root node `#13` with neither progress nor a progress bar.
- Given an open Epic #20, an open Defect #15, an open Spike #12 and an open Refactoring #18, when the Overview page is shown, then the root nodes appear in the order `#20`, `#12`, `#15`, `#18`.
- Given an open parentless Feature #30, which has an open User Story #31, an open parentless User Story #32 and an open parentless Task #33, when the Overview page is shown, then the tree shows, after every root node, the "No parent" group holding the nodes `#30`, `#32` and `#33`, in that order, with the node `#31` below `#30`.
- Given an open User Story #40 whose Tasks #41 and #42 are both closed, when the Overview page is shown, then the node `#40` shows progress `2/2` with a full progress bar, has no child node and cannot be expanded.
- Given a closed Epic #50 whose Feature #51 is closed, when the Overview page is shown, then the tree shows neither `#50` nor `#51`.
- Given an open Issue #60 that blocks an open Task #61 of an open User Story #62, when the Overview page is shown, then the tree shows `#61` below `#62` and does not show `#60` anywhere.
- Given a project whose only Work Items are an open Issue and a closed Epic, when the Overview page is shown, then it shows "No open Work Items" in place of the tree.
- Given a project with no Work Item, when a user with the `viewer` role opens the Overview page, then it shows "No open Work Items" in place of the tree.

## Dependencies

[work-items.md](work-items.md) (date fields, hierarchy), [closing-rules.md](closing-rules.md), [actors-and-roles.md](actors-and-roles.md), [sprints.md](sprints.md), [releases.md](releases.md), [kanban-boards.md](kanban-boards.md), [cli.md](cli.md), [multi-project.md](multi-project.md) (WEBSITE home, project switcher).

## Glossary References

[Work Item](glossary.md#work-item-wi), [Overview page](glossary.md#overview-page), [Work Item tree](glossary.md#work-item-tree), [Descendant](glossary.md#descendant), [Child](glossary.md#child), [Open](glossary.md#open), [Closed](glossary.md#closed), [Kanban board](glossary.md#kanban-board), [Sprint](glossary.md#sprint), [Release](glossary.md#release).
