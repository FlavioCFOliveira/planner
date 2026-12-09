---
title: Releases
status: draft
last-reviewed: 2026-12-09
related: [work-items.md, sprints.md, closing-rules.md, project-views.md, actors-and-roles.md, audit-log.md, overview.md]
---

# Releases

## Overview

A Release is a version of the software that a project delivers. Work Items are assigned to Releases. Releases are independent of [Sprints](sprints.md): the two have no direct link and relate only through the Work Items assigned to them. Release assignments are independent of the Work Item hierarchy (BR-WI-018).

## Functional Requirements

### Releases

- FR-REL-001: Each project SHALL have its own set of Releases.
- FR-REL-002: Every Release SHALL have the fields defined in [Inputs / Outputs](#inputs--outputs).
- FR-REL-010: WHEN a Release is created, the system SHALL assign it an automatic, increasing, numeric `id`, unique among the Releases of the project. Ids SHALL never be reused and MAY have gaps.
- FR-REL-011: IF a Release is submitted without `name`, THEN the system SHALL reject it.
- FR-REL-012: IF a Release is created or edited so that its `name` equals the `name` of another Release of the same project, THEN the system SHALL refuse the request. Two names that differ only in letter case, or only in accents or other diacritics, SHALL be treated as equal (for example, `v1.0` and `V1.0`, or `Versão 1` and `Versao 1`).
- FR-REL-021: `name` SHALL be 1 to 200 characters of any Unicode text. `desc` SHALL have no functional length limit. `plandt` and `releaseddt` SHALL be interpreted as UTC dates (FR-PLT-005) and persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)).
- FR-REL-003: The system SHALL NOT link a Release directly to a Sprint.

### Released state

- FR-REL-004: A Release SHALL be released when its `releaseddt` is set, and unreleased while `releaseddt` is empty.
- FR-REL-013: The `releaseddt` SHALL be entered by the user. Releasing a Release consists of the user setting its `releaseddt`.
- FR-REL-005: IF a request would set `releaseddt` while any Work Item assigned to the Release is open, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every open Work Item assigned to the Release, and of no closed one (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-09.
- FR-REL-014: IF a request would clear the `releaseddt` of a released Release, THEN the system SHALL refuse it.
- FR-REL-017: `plandt` and `releaseddt` SHALL be calendar dates without a time of day.
- FR-REL-018: IF a request would set `releaseddt` to a date later than the current UTC date, THEN the system SHALL refuse it.
- FR-REL-019: A released Release SHALL be fully frozen. IF a request would edit any field of a released Release, including changing `releaseddt` to another date, THEN the system SHALL refuse it. The fields of its Work Items are not fields of the Release; in particular, their `assignee` may change (FR-WI-035).

### Assignment

- FR-REL-006: A Work Item SHALL be assigned to at most one Release, through its optional `release` field, which holds the Release's `id` ([work-items.md](work-items.md)).
- FR-REL-007: Work Items of every kind except `issue` MAY be assigned to a Release. IF a request would assign an Issue to a Release, THEN the system SHALL refuse it.
- FR-REL-015: The assignments of a released Release SHALL be frozen. IF a request would assign a Work Item to a released Release, or remove or move a Work Item out of a released Release, THEN the system SHALL refuse it. A refusal because a Work Item would be removed or moved out of a released Release SHALL state this rule and name the `id` of the released Release to which the Work Item is assigned (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle. This freezing concerns a Work Item's `release` field only; it SHALL NOT prevent a change of the `assignee` of a Work Item assigned to a released Release (FR-WI-035), as decided by the user on 2026-12-09.

### Bulk assignment

Decided by the user on 2026-12-07, from friction F3 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): assigning N Work Items to a Release took N requests. Accepting several Work Item ids on the generic Work Item update was considered and rejected.

- FR-REL-022: The system SHALL allow a user to assign several Work Items, named by their `id`, to one Release in a single operation (a bulk assignment). Each named Work Item SHALL be subject to every rule that applies when it is assigned on its own, in particular FR-REL-007 and FR-REL-015, including FR-REL-015 for a Work Item currently assigned to a released Release. A named Work Item that is already assigned to that Release SHALL be accepted and left unchanged. Decided by the user on 2026-12-07 (OQ-114): treating such a Work Item as failing the operation was considered and rejected.
- FR-REL-023: The system SHALL allow a user to unassign several Work Items, named by their `id`, from one Release in a single operation (a bulk unassignment), which clears their `release` field. Each named Work Item SHALL be subject to every rule that applies when it is unassigned on its own, in particular FR-REL-015. IF a named Work Item is not assigned to that Release, THEN that Work Item SHALL fail the operation. Decided by the user on 2026-12-07 (OQ-114): accepting such a Work Item and leaving it unchanged was considered and rejected.
- FR-REL-024: A bulk assignment or bulk unassignment SHALL be all-or-nothing. IF any named Work Item cannot be assigned or unassigned under FR-REL-022 or FR-REL-023, does not exist in the project, or is named more than once, THEN the system SHALL refuse the whole operation, SHALL change no Work Item and SHALL append no audit entry; the refusal SHALL name each Work Item that fails and the reason it fails. IF the operation names no Work Item, THEN the system SHALL refuse it. Decided by the user on 2026-12-07 (OQ-114): naming only the first failing Work Item in the refusal was considered and rejected.
- FR-REL-025: WHEN a bulk assignment or bulk unassignment is applied, the system SHALL append one `modify` entry with `entity` `workitem` for each Work Item whose `release` changed, and none for a Work Item left unchanged (FR-AUD-014, FR-AUD-017).
- FR-REL-026: Bulk assignment and bulk unassignment SHALL require the same permission as assigning a single Work Item (FR-REL-008). They SHALL NOT replace the assignment of a single Work Item through its `release` field (FR-REL-006), which remains available. Bulk assignment and bulk unassignment SHALL be offered through the WEB API and the CLI only; the WEBSITE SHALL NOT offer them, as with the Work Item list filters of FR-VIEW-028. Decided by the user on 2026-12-07: a WEBSITE selection of several Work Items with an assign action was considered and rejected.

### Deletion

- FR-REL-016: IF a request would delete a Release to which any Work Item is assigned, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every Work Item assigned to the Release (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-REL-020: IF a request would delete a released Release, THEN the system SHALL refuse it, whether or not any Work Item is assigned to it.

### Permissions and audit

- FR-REL-008: Users with the `owner` or `member` role SHALL be able to create, modify and delete Releases, release them, and assign Work Items to them. Users with the `viewer` role SHALL NOT. Release management is not a project setting.
- FR-REL-009: The creation, modification and deletion of a Release SHALL be recorded in the project's audit log with `entity` `release` ([audit-log.md](audit-log.md)).

## Business Rules

- BR-REL-001: A Release can be released only when every Work Item assigned to it is closed.
- BR-REL-002: A released Release is final: it cannot be un-released, edited or deleted, and Work Items cannot be added to it or removed from it. Because its Work Items cannot be reopened (FR-CLS-006), every Work Item of a released Release stays closed.

## Use Cases

### UC-REL-001: Release a Release

- Actor: user with the `owner` or `member` role, through the WEBSITE, or AI agent, through the CLI.
- Trigger: the actor enters a `releaseddt` for an unreleased Release.
- Preconditions: the Release's `releaseddt` is empty.
- Main flow:
  1. The system checks that every Work Item assigned to the Release is closed.
  2. The system stores the entered `releaseddt`.
- Alternate flows:
  - 1a. At least one assigned Work Item is open: the system refuses the request, naming the open assigned Work Items (FR-REL-005), and the Release stays unreleased.
- Postconditions: the Release is released, or unchanged if refused.

Acceptance criteria:

- Given a Release with one open assigned User Story, when a user sets its `releaseddt`, then the request is refused.
- Given an unreleased Release `1.0.0` with open User Story #2, open Task #3 and closed Task #4 assigned to it, when a user sets its `releaseddt`, then the refusal states the rule of FR-REL-005 and names #2 and #3, and not #4, and `1.0.0` stays unreleased (FR-REL-005).
- Given a Release whose assigned Work Items are all closed, when a user sets its `releaseddt`, then the Release is released.
- Given a released Release, when a user clears its `releaseddt`, then the request is refused.
- Given a released Release, when a user edits its `desc` or changes its `releaseddt`, then the request is refused.
- Given a released Release with no assigned Work Items, when a user deletes it, then the request is refused.
- Given an unreleased Release whose Work Items are all closed, when a user sets its `releaseddt` to the day after the current UTC date, then the request is refused.
- Given a released Release, when a user assigns a Work Item to it or removes one from it, then the request is refused.
- Given closed Task #12 assigned to the released Release with `id` 3 and the unreleased Release with `id` 4, when a user removes #12 from its Release or moves it to Release `id` 4, then the refusal states the rule of FR-REL-015 and names Release `id` 3 (FR-REL-015).
- Given an Issue, when a user assigns it to a Release, then the request is refused.
- Given a Release with one assigned Work Item, when a user deletes the Release, then the request is refused.
- Given an unreleased Release to which open Task #4 and closed Task #5 are assigned, when a user deletes the Release, then the refusal states the rule of FR-REL-016 and names #4 and #5 (FR-REL-016).
- Given a Release named `1.0.0`, when a user creates another Release named `1.0.0` in the same project, then the request is refused.
- Given a Release named `v1.0`, when a user creates another Release named `V1.0` in the same project, or renames another Release to `V1.0`, then the request is refused.
- Given a Release named `Versão 1`, when a user creates another Release named `Versao 1` in the same project, or renames another Release to `Versao 1`, then the request is refused.
- Given an unreleased Release `1.1.0`, open Feature #2, closed Task #3 and User Story #4 assigned to the unreleased Release `1.0.0`, when a `member` bulk-assigns #2, #3 and #4 to `1.1.0`, then all three are assigned to `1.1.0`, and three `modify` entries with `entity` `workitem` are appended, each recording the previous and the new `release` (FR-REL-022, FR-REL-025).
- Given an unreleased Release `1.1.0`, unassigned Tasks #3 and #5, and Issue #6, when a `member` bulk-assigns #3, #6 and #5 to `1.1.0`, then the operation is refused, the refusal names #6 and the reason that an Issue cannot be assigned to a Release, none of #3, #5 and #6 is assigned to `1.1.0`, and no audit entry is appended (FR-REL-007, FR-REL-024).
- Given a released Release `0.9.0` holding closed Task #7, and an unreleased Release `1.1.0`, when a `member` bulk-assigns #3 and #7 to `1.1.0`, then the operation is refused, the refusal names #7 and the reason that its Release is released, and #3 is not assigned to `1.1.0` (FR-REL-015, FR-REL-024).
- Given Tasks #3 and #5 assigned to the unreleased Release `1.1.0`, when a `member` bulk-unassigns #3 and #5 from `1.1.0`, then neither is assigned to a Release (FR-REL-023).

## Inputs / Outputs

| Field | Description | Required |
|-------|-------------|----------|
| `id` | Automatic, increasing numeric identifier; never reused; may have gaps; unique among the project's Releases. | Yes (automatic) |
| `name` | Name of the Release, which is its version; unique within the project, ignoring letter case and diacritics (FR-REL-012). | Yes |
| `desc` | Description of the Release. | No |
| `plandt` | Planned release date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). | No |
| `releaseddt` | Release date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); entered by the user; not later than the current UTC date. Empty while unreleased. | Set by the user on release |

## Dependencies

[work-items.md](work-items.md), [closing-rules.md](closing-rules.md), [project-views.md](project-views.md) (filters and Gantt), [audit-log.md](audit-log.md). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010).

## Glossary References

[Release](glossary.md#release), [Sprint](glossary.md#sprint), [Work Item](glossary.md#work-item-wi).
