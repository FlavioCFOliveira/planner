---
title: Closing rules
status: draft
last-reviewed: 2026-12-28
related: [overview.md, work-items.md, kanban-boards.md, sprints.md, releases.md, cli.md, project-views.md]
---

# Closing rules

## Overview

This file states when a Work Item may be closed, and which actions are refused because they would place an open Work Item under a closed parent or block a closed Work Item. The effect of closing and reopening on `closeddt` is in [work-items.md](work-items.md#dates). The Kanban moves that close or reopen a Work Item are in [kanban-boards.md](kanban-boards.md). Closing a Sprint and releasing a Release have their own rules in [sprints.md](sprints.md) and [releases.md](releases.md).

## Scope

The rules apply wherever the action is requested: the WEBSITE, Kanban boards and the CLI.

## Functional Requirements

- FR-CLS-001: IF a request to close a Work Item violates BR-CLS-001 or BR-CLS-002, THEN the system SHALL refuse it. A refusal under BR-CLS-001 SHALL state that rule and name the `id` of every open child of the Work Item. A refusal under BR-CLS-002 SHALL state that rule and name the `id` of every open Issue that blocks the Work Item (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-08.
- FR-CLS-002: IF a request would create a Work Item whose parent is closed, or reopen a Work Item whose parent is closed, THEN the system SHALL refuse it. A refusal of a reopen under this requirement SHALL state this rule and name the `id` of the closed parent (FR-PLT-010). A refusal of a creation under this requirement SHALL state this rule and name the `id` of the closed parent (FR-PLT-010). The content of the refusal of a reopen was decided by the user on 2026-12-09; the content of the refusal of a creation was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-CLS-003: IF a request would create or reopen an Issue that blocks a closed Work Item, THEN the system SHALL refuse it. A refusal of a reopen under this requirement SHALL state this rule and name the `id` of every closed Work Item that the Issue blocks, and of no open one (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-09.
- FR-CLS-004: IF a request would add a blocking link from an open Issue to a closed Work Item, THEN the system SHALL refuse it.
- FR-CLS-005: IF a request would set the `parent` of an open Work Item to a closed Work Item, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of the closed Work Item given as parent (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-CLS-006: IF a request would reopen a Work Item that is assigned to a closed Sprint or to a released Release, THEN the system SHALL refuse it ([sprints.md](sprints.md), [releases.md](releases.md)). The refusal SHALL state this rule and name the `id` of the closed Sprint, the `id` of the released Release, or both when both apply (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-09.
- FR-CLS-007: IF a request would close a Work Item that is already closed, THEN the system SHALL refuse it and SHALL leave its `closeddt` unchanged (FR-WI-007). In a bulk edit, on every interface, the request SHALL instead be accepted and SHALL change nothing (FR-VIEW-100).
- FR-CLS-008: IF a request would reopen a Work Item that is open, THEN the system SHALL refuse it (FR-WI-008), except in a bulk edit, on every interface, where it SHALL be accepted and SHALL change nothing (FR-VIEW-100).

## Business Rules

- BR-CLS-001: A Work Item cannot be closed while it has open children in the hierarchy:
  - an Epic with open Features;
  - a Feature with open User Stories;
  - a User Story, Defect, Refactoring or Spike with open Tasks.
- BR-CLS-002: A Work Item cannot be closed while it is blocked by an open Issue. This applies to every type, including an Issue blocked by another Issue.
- BR-CLS-003: As a consequence of BR-CLS-001, a User Story, Defect, Refactoring or Spike is only done when all of its Tasks are finished.

## Use Cases

### UC-CLS-001: Close a Work Item

- Actor: user, through the WEBSITE or a Kanban board, or AI agent, through the CLI.
- Trigger: the actor requests that an open Work Item be closed.
- Preconditions: the Work Item is open.
- Main flow:
  1. The system checks BR-CLS-001 and BR-CLS-002.
  2. The system sets `closeddt` to the UTC date and time of the operation, persisted in UTC (FR-WI-007, [NFR-DATA-001](overview.md#non-functional-requirements)).
- Alternate flows:
  - 1a. A rule is violated: the system refuses the request, naming the open children or the open blocking Issues (FR-CLS-001), and the Work Item stays open.
- Postconditions: the Work Item is closed, or unchanged if refused.

Acceptance criteria:

- Given a User Story with one open Task, when a user tries to close the User Story, then the request is refused.
- Given a User Story with open Tasks #4 and #5 and closed Task #6, when a user tries to close the User Story, then the refusal states BR-CLS-001 and names #4 and #5, and not #6 (FR-CLS-001).
- Given a Task blocked by open Issues #7 and #8 and by closed Issue #9, when a user tries to close the Task, then the refusal states BR-CLS-002 and names #7 and #8, and not #9 (FR-CLS-001).
- Given a Task blocked by an open Issue, when a user tries to close the Task, then the request is refused.
- Given an Issue blocked by another open Issue, when a user tries to close the first Issue, then the request is refused.
- Given a Feature whose User Stories are all closed and which is not blocked by an open Issue, when a user closes it, then its `closeddt` is set to the UTC date and time of the operation.
- Given a closed User Story, when a user creates a Task with that User Story as parent, then the request is refused.
- Given a closed User Story #10, when a user creates a Task with #10 as parent, then the refusal states the rule of FR-CLS-002 and names #10 as the closed parent (FR-CLS-002).
- Given a closed User Story with a closed Task, when a user reopens the Task, then the request is refused.
- Given a closed Task and a closed Issue that blocks it, when a user reopens the Issue, then the request is refused.
- Given a closed User Story #10 with a closed Task #11, when a user reopens #11, then the refusal states the rule of FR-CLS-002 and names #10 as the closed parent (FR-CLS-002).
- Given a closed Issue #20 that blocks closed Tasks #21 and #22 and open Task #23, when a user reopens #20, then the refusal states the rule of FR-CLS-003 and names #21 and #22, and not #23 (FR-CLS-003).
- Given a closed Task and an open Issue, when a user adds a link by which the Issue blocks the Task, then the request is refused.
- Given an open Task and a closed User Story, when a user sets the User Story as the Task's parent, then the request is refused.
- Given an open Task #12 and a closed User Story #10, when a user sets #10 as the parent of #12, then the refusal states the rule of FR-CLS-005 and names #10 as the closed parent (FR-CLS-005).
- Given a closed Task assigned to a closed Sprint, when a user reopens the Task, then the request is refused.
- Given a closed Task assigned to a released Release, when a user reopens the Task, then the request is refused.
- Given a closed Task #30 assigned to the closed Sprint with `id` 2 and to the unreleased Release with `id` 5, when a user reopens #30, then the refusal states the rule of FR-CLS-006 and names Sprint `id` 2 and no Release; given a closed Task #31 assigned to the closed Sprint with `id` 2 and to the released Release with `id` 4, when a user reopens #31, then the refusal names Sprint `id` 2 and Release `id` 4 (FR-CLS-006).
- Given a closed Task, when a user tries to close it again, then the request is refused and its `closeddt` is unchanged (FR-CLS-007).
- Given an open Task, when a user tries to reopen it, then the request is refused (FR-CLS-008).

## Dependencies

[work-items.md](work-items.md), [kanban-boards.md](kanban-boards.md). Bulk edit: [project-views.md](project-views.md#bulk-edit) (FR-VIEW-099 to FR-VIEW-101). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010).

## Glossary References

[Closed](glossary.md#closed), [Open](glossary.md#open), [Child](glossary.md#child), [Blocking](glossary.md#blocking), [Reopen](glossary.md#reopen).
