---
title: Project views
status: draft
last-reviewed: 2026-12-09
related: [work-items.md, closing-rules.md, actors-and-roles.md, kanban-boards.md, sprints.md, releases.md, cli.md, multi-project.md]
---

# Project views

## Overview

The WEBSITE offers several ways of viewing a project. The CLI offers the same views for AI agents ([cli.md](cli.md)). Kanban boards are specified in [kanban-boards.md](kanban-boards.md). The Work Item list and Kanban boards can also be filtered by assignee ([Assignee filter](#assignee-filter)).

In addition, the WEBSITE offers each project an Overview page, the project's home page, which shows the Work Item tree: the open Work Items arranged by the hierarchy of [work-items.md](work-items.md#hierarchy), with the progress of their Tasks ([Overview page](#overview-page)). The WEBSITE home shows the Overview page of the user's current project, and the project switcher moves the user between projects ([multi-project.md](multi-project.md#project-list-current-project-and-switcher)).

## Functional Requirements

- FR-VIEW-001: The WEBSITE SHALL offer three views of a project: the Work Item list, Kanban boards and the Gantt chart.
- FR-VIEW-002: The Work Item list SHALL list the project's Work Items, showing the assignee of each, or that it has none (FR-WI-037).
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

### Work Item list filters of the WEB API and the CLI

The filters below were decided by the user on 2026-12-07, from friction F1 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): without them, finding one Work Item meant listing every Work Item. A kind and title filter without a state filter was considered and rejected. FR-VIEW-001 to FR-VIEW-006 do not require the WEBSITE to offer these filters, so they are required of the WEB API and the CLI only.

- FR-VIEW-028: The WEB API and the CLI SHALL offer, on the Work Item list, the parent filter of FR-VIEW-029, the kind filter of FR-VIEW-030, the title filter of FR-VIEW-031 and the state filter of FR-VIEW-032, in addition to the Sprint and Release filters of FR-VIEW-006. Each of these filters is optional. The WEBSITE is not required to offer the filters of FR-VIEW-029 to FR-VIEW-032.
- FR-VIEW-029: WHERE the parent filter names a Work Item, the Work Item list SHALL show only the children of that Work Item (the Work Items whose `parent` is that Work Item's `id`, FR-WI-015). This filter was already offered by the WEB API and the CLI, and the user referred to it as existing on 2026-12-07; it is recorded here so that FR-VIEW-033 can combine it. Decided by the user on 2026-12-07 (OQ-114): leaving the parent filter to the technical specification alone was considered and rejected.
- FR-VIEW-030: WHERE the kind filter names one or more Work Item types (FR-WI-001), the Work Item list SHALL show only the Work Items whose `kind` is one of the named types. IF the kind filter names a value that is not a Work Item type, THEN the system SHALL refuse the request and SHALL name that value in the refusal.
- FR-VIEW-031: WHERE the title filter gives a text, the Work Item list SHALL show only the Work Items whose `title` contains that text, compared without regard to letter case (for example, the text `password reset` matches the title `Password Reset form`). Differences in accents or other diacritics SHALL NOT be ignored by this comparison. The system SHALL remove the leading and trailing whitespace of the text (FR-PLT-006); a text that is empty after this removal SHALL be treated as absent, so that the title filter is not applied. Decided by the user on 2026-12-07 (OQ-114): ignoring diacritics as well, as the name-uniqueness rules do, and refusing a text of only whitespace, were considered and rejected.
- FR-VIEW-032: WHERE the state filter is `open`, the Work Item list SHALL show only open Work Items (empty `closeddt`); WHERE it is `closed`, only closed Work Items (`closeddt` set). IF the state filter has any other value, THEN the system SHALL refuse the request.
- FR-VIEW-033: WHERE several of the filters of FR-VIEW-006, FR-VIEW-029 to FR-VIEW-032 and FR-VIEW-034 are given together, the Work Item list SHALL show only the Work Items that satisfy every one of them.

### Assignee filter

Decided by the user on 2026-12-09 (sprint "Assign users to Work Items"). Unlike the filters of FR-VIEW-029 to FR-VIEW-032, the assignee filter is required of the WEBSITE as well.

- FR-VIEW-034: The Work Item list and Kanban boards SHALL be filterable by assignee (FR-WI-027), through the WEBSITE, the WEB API and the CLI. The assignee filter is optional; when given, it names either one user, designated by the user `id` (FR-IDN-026), or no assignee. WHERE it names a user, the Work Item list SHALL show only the Work Items whose `assignee` is that user, including when that user no longer holds a role in the project or is deactivated (FR-WI-033). WHERE it names no assignee, the Work Item list SHALL show only the Work Items that have no `assignee`. IF the filter names a user `id` that is the user `id` of no user profile (FR-IDN-025), THEN the system SHALL refuse the request as not found, and the refusal SHALL state that no user has that user `id` and name the user `id` given (FR-PLT-010); the CLI SHALL report it as a not-found failure (FR-CLI-013). Decided by the user on 2026-12-09 (OQ-121.a); returning an empty result was considered and rejected. In the CLI, the argument of the filter SHALL accept the user `id` or the user's `email`, as FR-CLI-018 to FR-CLI-020 state (OQ-121.d). WHERE the assignee filter is given together with other filters of the Work Item list, the list SHALL show only the Work Items that satisfy every one of them (FR-VIEW-033). On Kanban boards the filter follows FR-KBN-032. The Gantt chart is not required to offer the assignee filter.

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
- Given a project with Feature #1, User Story #2, Task #3 and Defect #4, when an AI agent lists Work Items through the CLI with the kind filter `userstory` and `defect`, then the list holds #2 and #4 only (FR-VIEW-030).
- Given a project, when an AI agent lists Work Items with the kind filter `story`, then the request is refused and the refusal names `story` (FR-VIEW-030).
- Given Work Items titled `Password reset`, `PASSWORD RESET form` and `Login page`, when an AI agent lists Work Items with the title filter `password reset`, then the list holds the first two only (FR-VIEW-031).
- Given Work Items titled `Versão 2` and `Versao 2`, when an AI agent lists Work Items with the title filter `versao`, then the list holds `Versao 2` only (FR-VIEW-031).
- Given a project with any Work Items, when an AI agent lists Work Items with a title filter of only spaces, then the list is the same as with no title filter (FR-VIEW-031).
- Given open Task #5 and closed Task #6, when an AI agent lists Work Items with the state filter `open`, then the list holds #5 and not #6; with the state filter `closed`, it holds #6 and not #5 (FR-VIEW-032).
- Given Sprint `S1` holding open Task #7 titled `Reset email`, closed Task #8 titled `Reset email`, and open Defect #9 titled `Reset email`, and Sprint `S2` holding open Task #10 titled `Reset email`, when an AI agent lists Work Items with the Sprint filter `S1`, the kind filter `task`, the title filter `reset` and the state filter `open`, then the list holds #7 only (FR-VIEW-033).
- Given Task #20 assigned to user `id` 7, Task #21 assigned to user `id` 8 and Task #22 with no assignee, when a user filters the Work Item list by the assignee user `id` 7, through the WEBSITE, the WEB API or the CLI, then the list holds #20 only; when the filter names no assignee, then the list holds #22 only (FR-VIEW-034).
- Given Task #20 assigned to user `id` 7, who has since been removed from the project, when an AI agent filters the Work Item list by the assignee user `id` 7, then the list holds #20 (FR-VIEW-034).
- Given a project and no user profile with user `id` 35, when an AI agent filters the Work Item list or a board by the assignee user `id` 35, then the request is refused as not found, the refusal states that no user has user `id` 35, and the CLI reports a not-found failure (FR-VIEW-034).
- Given Task #20 assigned to an active user with user `id` 7 and `email` `Ana@Example.com`, when an AI agent filters the Work Item list through the CLI by the assignee `ana@example.com`, then the result is the same as with the assignee user `id` 7 (FR-VIEW-034, FR-CLI-018).
- Given open Task #20 and closed Task #23, both assigned to user `id` 7, and open Task #24 with no assignee, when an AI agent lists Work Items with the assignee filter user `id` 7 and the state filter `open`, then the list holds #20 only; with the Sprint filter of a Sprint holding #23 and #24 and the assignee filter naming no assignee, then the list holds #24 only (FR-VIEW-033, FR-VIEW-034).
- Given User Story #11 with open Task #12 titled `Write tests` and closed Task #13 titled `Write tests`, and open parentless Task #14 titled `Write tests`, when an AI agent lists Work Items with the parent filter #11 and the state filter `open`, then the list holds #12 only (FR-VIEW-029, FR-VIEW-033).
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

[Work Item](glossary.md#work-item-wi), [Overview page](glossary.md#overview-page), [Work Item tree](glossary.md#work-item-tree), [Descendant](glossary.md#descendant), [Child](glossary.md#child), [Open](glossary.md#open), [Closed](glossary.md#closed), [Kanban board](glossary.md#kanban-board), [Sprint](glossary.md#sprint), [Release](glossary.md#release), [Assignee](glossary.md#assignee).
