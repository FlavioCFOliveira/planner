---
title: Sprints
status: draft
last-reviewed: 2026-12-09
related: [work-items.md, releases.md, closing-rules.md, project-views.md, actors-and-roles.md, audit-log.md, overview.md]
---

# Sprints

## Overview

A Sprint is an iteration of a project. Work Items are assigned to Sprints. Sprints are independent of [Releases](releases.md): the two have no direct link and relate only through the Work Items assigned to them. Sprint assignments are independent of the Work Item hierarchy (BR-WI-018).

## Functional Requirements

### Sprints

- FR-SPR-001: Each project SHALL have its own set of Sprints.
- FR-SPR-002: Every Sprint SHALL have the fields defined in [Inputs / Outputs](#inputs--outputs).
- FR-SPR-015: WHEN a Sprint is created, the system SHALL assign it an automatic, increasing, numeric `id`, unique among the Sprints of the project. Ids SHALL never be reused and MAY have gaps.
- FR-SPR-003: IF a Sprint is submitted without `name`, `startdt` or `enddt`, THEN the system SHALL reject it.
- FR-SPR-016: IF a Sprint is created or edited so that its `name` equals the `name` of another Sprint of the same project, THEN the system SHALL refuse the request. Two names that differ only in letter case, or only in accents or other diacritics, SHALL be treated as equal (for example, `S1` and `s1`, or `Versão` and `Versao`).
- FR-SPR-017: IF a Sprint is created or edited so that its `enddt` is earlier than its `startdt`, THEN the system SHALL refuse the request.
- FR-SPR-024: `name` SHALL be 1 to 200 characters of any Unicode text. `goal` SHALL have no functional length limit. `startdt` and `enddt` SHALL be calendar dates without a time of day, interpreted as UTC dates (FR-PLT-005) and persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)).
- FR-SPR-018: The date ranges of different Sprints of the same project MAY overlap.
- FR-SPR-004: The system SHALL NOT link a Sprint directly to a Release.

### State

- FR-SPR-005: The `state` of a Sprint SHALL be one of `planned`, `active` or `closed`.
- FR-SPR-006: WHEN a Sprint is created, the system SHALL set its `state` to `planned`.
- FR-SPR-007: The `state` of a Sprint SHALL change only by explicit user action, and only from `planned` to `active` or from `active` to `closed`. The system SHALL refuse every other change of `state`, including `planned` to `closed` and any change out of `closed`.
- FR-SPR-008: IF a request would make a Sprint `active` while another Sprint of the same project is `active`, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of the Sprint that is `active` (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-09.
- FR-SPR-009: IF a request would change a Sprint to `closed` while any Work Item assigned to it is open, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every open Work Item assigned to the Sprint, and of no closed one (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-09.

### Assignment

- FR-SPR-010: A Work Item SHALL be assigned to at most one Sprint, through its optional `sprint` field, which holds the Sprint's `id` ([work-items.md](work-items.md)).
- FR-SPR-011: Only Work Items of kind `userstory`, `defect`, `refactoring`, `spike`, `task` or `issue` MAY be assigned to a Sprint. IF a request would assign an Epic or a Feature to a Sprint, THEN the system SHALL refuse it.
- FR-SPR-019: The system SHALL allow both open and closed Work Items to be assigned to a `planned` or `active` Sprint.
- FR-SPR-020: The assignments of a closed Sprint SHALL be frozen. IF a request would assign a Work Item to a closed Sprint, or remove or move a Work Item out of a closed Sprint, THEN the system SHALL refuse it. A refusal because a Work Item would be removed or moved out of a closed Sprint SHALL state this rule and name the `id` of the closed Sprint to which the Work Item is assigned (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle. This freezing concerns a Work Item's `sprint` field only; it SHALL NOT prevent a change of the `assignee` of a Work Item assigned to a closed Sprint (FR-WI-035), as decided by the user on 2026-12-09.
- FR-SPR-022: A closed Sprint SHALL be fully frozen. IF a request would edit any field of a closed Sprint, THEN the system SHALL refuse it. The fields of its Work Items are not fields of the Sprint; in particular, their `assignee` may change (FR-WI-035).
- FR-SPR-012: Moving a Work Item from one Sprint to another SHALL consist of changing its `sprint` field. The audit entry of the change records the previous and the new `sprint` (FR-AUD-017, FR-AUD-018). Amended on 2026-12-07: it previously stated that the audit log did not record which Sprints were involved.

### Bulk assignment

Decided by the user on 2026-12-07, from friction F3 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): assigning N Work Items to a Sprint took N requests. Accepting several Work Item ids on the generic Work Item update was considered and rejected.

- FR-SPR-025: The system SHALL allow a user to assign several Work Items, named by their `id`, to one Sprint in a single operation (a bulk assignment). Each named Work Item SHALL be subject to every rule that applies when it is assigned on its own, in particular FR-SPR-011, FR-SPR-019 and FR-SPR-020, including FR-SPR-020 for a Work Item currently assigned to a closed Sprint. A named Work Item that is already assigned to that Sprint SHALL be accepted and left unchanged. Decided by the user on 2026-12-07 (OQ-114): treating such a Work Item as failing the operation was considered and rejected.
- FR-SPR-026: The system SHALL allow a user to unassign several Work Items, named by their `id`, from one Sprint in a single operation (a bulk unassignment), which clears their `sprint` field. Each named Work Item SHALL be subject to every rule that applies when it is unassigned on its own, in particular FR-SPR-020. IF a named Work Item is not assigned to that Sprint, THEN that Work Item SHALL fail the operation. Decided by the user on 2026-12-07 (OQ-114): accepting such a Work Item and leaving it unchanged was considered and rejected.
- FR-SPR-027: A bulk assignment or bulk unassignment SHALL be all-or-nothing. IF any named Work Item cannot be assigned or unassigned under FR-SPR-025 or FR-SPR-026, does not exist in the project, or is named more than once, THEN the system SHALL refuse the whole operation, SHALL change no Work Item and SHALL append no audit entry; the refusal SHALL name each Work Item that fails and the reason it fails. IF the operation names no Work Item, THEN the system SHALL refuse it. Decided by the user on 2026-12-07 (OQ-114): naming only the first failing Work Item in the refusal was considered and rejected.
- FR-SPR-028: WHEN a bulk assignment or bulk unassignment is applied, the system SHALL append one `modify` entry with `entity` `workitem` for each Work Item whose `sprint` changed, and none for a Work Item left unchanged (FR-AUD-014, FR-AUD-017).
- FR-SPR-029: Bulk assignment and bulk unassignment SHALL require the same permission as assigning a single Work Item (FR-SPR-013). They SHALL NOT replace the assignment of a single Work Item through its `sprint` field (FR-SPR-010), which remains available. Bulk assignment and bulk unassignment SHALL be offered through the WEB API and the CLI only; the WEBSITE SHALL NOT offer them, as with the Work Item list filters of FR-VIEW-028. Decided by the user on 2026-12-07: a WEBSITE selection of several Work Items with an assign action was considered and rejected.

### Deletion

- FR-SPR-021: IF a request would delete a Sprint to which any Work Item is assigned, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every Work Item assigned to the Sprint (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-SPR-023: IF a request would delete a closed Sprint, THEN the system SHALL refuse it, whether or not any Work Item is assigned to it.

### Permissions and audit

- FR-SPR-013: Users with the `owner` or `member` role SHALL be able to create, modify and delete Sprints, change their state, and assign Work Items to them. Users with the `viewer` role SHALL NOT. Sprint management is not a project setting.
- FR-SPR-014: The creation, modification and deletion of a Sprint SHALL be recorded in the project's audit log with `entity` `sprint` ([audit-log.md](audit-log.md)).

## Business Rules

- BR-SPR-001: At most one Sprint per project is `active` at any time.
- BR-SPR-002: A Sprint can be closed only when every Work Item assigned to it is closed. Because a closed Sprint's assignments are frozen (FR-SPR-020) and its Work Items cannot be reopened (FR-CLS-006), every Work Item of a closed Sprint stays closed.
- BR-SPR-003: A closed Sprint is final: it cannot be reopened, edited or deleted, and its assignments cannot change. The assignments meant are the Work Items' `sprint` fields; the `assignee` of its Work Items can still change (FR-WI-035).

## Use Cases

### UC-SPR-001: Close a Sprint

- Actor: user with the `owner` or `member` role, through the WEBSITE, or AI agent, through the CLI.
- Trigger: the actor requests that the active Sprint be closed.
- Preconditions: the Sprint is `active`.
- Main flow:
  1. The system checks that every Work Item assigned to the Sprint is closed.
  2. The system sets the Sprint's `state` to `closed`.
- Alternate flows:
  - 1a. At least one assigned Work Item is open: the system refuses the request, naming the open assigned Work Items (FR-SPR-009), and the Sprint stays `active`.
- Postconditions: the Sprint is `closed`, or unchanged if refused.

Acceptance criteria:

- Given an active Sprint with one open assigned Task, when a user closes the Sprint, then the request is refused.
- Given an active Sprint whose assigned Work Items are all closed, when a user closes the Sprint, then its `state` becomes `closed`.
- Given an active Sprint, when a user activates a second Sprint of the same project, then the request is refused.
- Given an active Sprint `S2` with open Tasks #4 and #5 and closed Task #6 assigned to it, when a user closes `S2`, then the refusal states the rule of FR-SPR-009 and names #4 and #5, and not #6, and `S2` stays `active` (FR-SPR-009).
- Given an active Sprint with `id` 3 and a planned Sprint with `id` 4 in the same project, when a user activates Sprint 4, then the refusal states the rule of FR-SPR-008 and names Sprint `id` 3, and Sprint 4 stays `planned` (FR-SPR-008).
- Given a planned Sprint, when a user changes its state to `closed`, then the request is refused.
- Given a closed Sprint, when a user changes its state to `active`, then the request is refused.
- Given a Feature, when a user assigns it to a Sprint, then the request is refused.
- Given a closed Task, when a user assigns it to an active Sprint, then the assignment is accepted.
- Given a closed Sprint, when a user assigns a Work Item to it or removes one from it, then the request is refused.
- Given Task #12 assigned to the closed Sprint with `id` 3 and the active Sprint with `id` 4, when a user removes #12 from its Sprint or moves it to Sprint `id` 4, then the refusal states the rule of FR-SPR-020 and names Sprint `id` 3 (FR-SPR-020).
- Given a closed Sprint, when a user edits its `goal`, then the request is refused.
- Given a closed Sprint with no assigned Work Items, when a user deletes it, then the request is refused.
- Given a Sprint with one assigned Work Item, when a user deletes the Sprint, then the request is refused.
- Given a planned Sprint to which open Task #4 and closed Task #5 are assigned, when a user deletes the Sprint, then the refusal states the rule of FR-SPR-021 and names #4 and #5 (FR-SPR-021).
- Given a Sprint named `S1`, when a user creates another Sprint named `S1` in the same project, then the request is refused.
- Given a Sprint named `S1`, when a user creates another Sprint named `s1` in the same project, or renames another Sprint to `s1`, then the request is refused.
- Given a Sprint named `Versão`, when a user creates another Sprint named `Versao` in the same project, or renames another Sprint to `Versao`, then the request is refused.
- Given a new Sprint with `enddt` earlier than `startdt`, when it is submitted, then it is rejected.
- Given a Sprint from 2026-01-01 to 2026-01-14, when a user creates a Sprint from 2026-01-10 to 2026-01-24, then it is accepted.
- Given an active Sprint `S2`, open Task #4, closed Defect #5 and User Story #6 assigned to the planned Sprint `S1`, when a `member` bulk-assigns #4, #5 and #6 to `S2`, then all three are assigned to `S2`, and three `modify` entries with `entity` `workitem` are appended, each recording the previous and the new `sprint` (FR-SPR-025, FR-SPR-028).
- Given an active Sprint `S2`, unassigned Tasks #4 and #5, and Feature #7, when a `member` bulk-assigns #4, #7 and #5 to `S2`, then the operation is refused, the refusal names #7 and the reason that a Feature cannot be assigned to a Sprint, none of #4, #5 and #7 is assigned to `S2`, and no audit entry is appended (FR-SPR-011, FR-SPR-027).
- Given an active Sprint `S2`, unassigned Task #4, and Task #8 assigned to the closed Sprint `S0`, when a `member` bulk-assigns #4 and #8 to `S2`, then the operation is refused, the refusal names #8 and the reason that its Sprint is closed, and #4 stays unassigned (FR-SPR-020, FR-SPR-027).
- Given Tasks #4 and #5 assigned to the active Sprint `S2` and Task #9 assigned to no Sprint, when a `member` bulk-unassigns #4, #5 and #9 from `S2`, then the operation is refused, the refusal names #9, and #4 and #5 stay assigned to `S2`; when the `member` bulk-unassigns #4 and #5 only, then both are unassigned (FR-SPR-026, FR-SPR-027).
- Given an active Sprint `S2`, when a user with the `viewer` role bulk-assigns any Work Items to it, then the request is refused (FR-SPR-029).

## Inputs / Outputs

| Field | Description | Required |
|-------|-------------|----------|
| `id` | Automatic, increasing numeric identifier; never reused; may have gaps; unique among the project's Sprints. | Yes (automatic) |
| `name` | Name of the Sprint, unique within the project, ignoring letter case and diacritics (FR-SPR-016). | Yes |
| `goal` | Goal of the Sprint. | No |
| `startdt` | Start date of the Sprint: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). | Yes |
| `enddt` | End date of the Sprint: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); not earlier than `startdt`. | Yes |
| `state` | `planned`, `active` or `closed`. | Yes (set to `planned` on creation) |

## Dependencies

[work-items.md](work-items.md), [closing-rules.md](closing-rules.md), [project-views.md](project-views.md) (filters and Gantt), [audit-log.md](audit-log.md). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010).

## Glossary References

[Sprint](glossary.md#sprint), [Release](glossary.md#release), [Work Item](glossary.md#work-item-wi).
