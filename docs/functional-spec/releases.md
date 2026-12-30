---
title: Releases
status: draft
last-reviewed: 2026-12-29
related: [work-items.md, sprints.md, closing-rules.md, project-views.md, actors-and-roles.md, audit-log.md, overview.md, multi-project.md, cli.md]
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
- FR-REL-007: Work Items of every kind except `issue` MAY be assigned to a Release. IF a request would assign an Issue to a Release, THEN the system SHALL refuse it. WHERE the Release is also released (FR-REL-015), the request SHALL be refused under this requirement, for the `kind`, in every operation that assigns a Work Item to a Release: creation, modification, bulk assignment and bulk edit. Coordinator default (OQ-235).
- FR-REL-015: The assignments of a released Release SHALL be frozen. IF a request would assign a Work Item to a released Release, or remove or move a Work Item out of a released Release, THEN the system SHALL refuse it. A refusal because a Work Item would be removed or moved out of a released Release SHALL state this rule and name the `id` of the released Release to which the Work Item is assigned (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle. This freezing concerns a Work Item's `release` field only; it SHALL NOT prevent a change of the `assignee` of a Work Item assigned to a released Release (FR-WI-035), as decided by the user on 2026-12-09.

### Bulk assignment

Decided by the user on 2026-12-07, from friction F3 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): assigning N Work Items to a Release took N requests. On 2026-12-28 the user decided that it follows the rule of the bulk edit (OQ-239.2): it is no longer all-or-nothing. It is a shorter form of the [bulk edit](project-views.md#bulk-edit) that changes the Release only (OQ-241).

- FR-REL-022: The system SHALL allow a user to assign several Work Items, named by their `id`, to one Release in a single operation (a bulk assignment). Each named Work Item SHALL be subject to every rule that applies when it is assigned on its own, in particular FR-REL-007 and FR-REL-015, including FR-REL-015 for a Work Item currently assigned to a released Release. A named Work Item that is already assigned to that Release SHALL be accepted and left unchanged. Decided by the user on 2026-12-07 (OQ-114): treating such a Work Item as failing the operation was considered and rejected. WHERE the Release is released, each Work Item not already assigned to it SHALL be refused on its own.
- FR-REL-023: The system SHALL allow a user to unassign several Work Items, named by their `id`, from one Release in a single operation (a bulk unassignment), which clears their `release` field. Each named Work Item SHALL be subject to every rule that applies when it is unassigned on its own, in particular FR-REL-015. A named Work Item that is assigned to no Release SHALL be accepted and left unchanged, as FR-VIEW-100 states. IF a named Work Item is assigned to another Release, THEN that Work Item SHALL be refused on its own, and the refusal SHALL state that it is not assigned to the Release named. The case of no Release and that of another Release are coordinator defaults (OQ-241); the first amends the user's decision of 2026-12-07 (OQ-114.4), which refused both.
- FR-REL-024: A bulk assignment or bulk unassignment SHALL NOT be all-or-nothing: FR-VIEW-098 to FR-VIEW-102 SHALL apply to it. In particular, each Work Item SHALL be changed, left unchanged or refused on its own; the operation SHALL name at most 100 Work Items; a Work Item that does not exist SHALL be reported as refused; and IF the operation names no Work Item, more than 100 or one more than once, or a Release that does not exist, THEN the system SHALL refuse the whole operation and SHALL change no Work Item. Its result SHALL be that of FR-VIEW-105, and in the CLI also that of FR-CLI-025: each refused Work Item is reported with its reason. Decided by the user on 2026-12-28 (OQ-239.2), which reverses the user's decision of 2026-12-07 (OQ-114.5) that the operation is all-or-nothing.
- FR-REL-025: WHEN a bulk assignment or bulk unassignment is applied, the system SHALL append one `modify` entry with `entity` `workitem` for each Work Item whose `release` changed, and none for a Work Item left unchanged (FR-AUD-014, FR-AUD-017).
- FR-REL-026: Bulk assignment and bulk unassignment SHALL require the same permission as assigning a single Work Item (FR-REL-008). They SHALL NOT replace the assignment of a single Work Item through its `release` field, which remains available. Bulk assignment and bulk unassignment SHALL be offered through the WEB API and the CLI; on the WEBSITE, and also through the WEB API and the CLI, the bulk edit changes the `release` of several Work Items with the same rules (FR-VIEW-104). That the two operations stay beside the bulk edit is a coordinator default (OQ-241).

### Deletion

- FR-REL-016: IF a request would delete a Release to which any Work Item is assigned, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every Work Item assigned to the Release (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-REL-020: IF a request would delete a released Release, THEN the system SHALL refuse it, whether or not any Work Item is assigned to it.

### Release page

Derived from the user's directive of 2026-12-27 to adapt the milestone page of GitLab, as [sprints.md](sprints.md#sprint-page) states with the elements not adopted; the user did not decide each detail individually, except that every group is shown whole, without pagination (FR-SPR-033), which the user decided explicitly on 2026-12-27. The release page of GitLab shows only statistics of its milestones. Because planner has nothing between a Work Item and a Release, the page of a Release follows the milestone page too, with the same requirements as the page of a Sprint.

- FR-REL-027: On the WEBSITE, the item page of a Release (FR-PRJ-013) SHALL show every Work Item assigned to the Release in the groups "Unstarted", "Ongoing" and "Completed". FR-SPR-030 to FR-SPR-033 SHALL apply to these groups, with the Release in the place of the Sprint: the conditions and order of the groups, their names and counts, the message of an empty group, what is shown for each Work Item, and the showing of every group whole, with no pagination block.
- FR-REL-028: The item page of a Release SHALL show the progress of the Release, computed and shown as FR-SPR-034 states, from the Work Items assigned to the Release; and two links to the Work Item list, one filtered to the open Work Items of the Release (the tokens `release` `=` the Release's `id` and `state` `=` `open`) and one filtered to its closed Work Items (the tokens `release` `=` the Release's `id` and `state` `=` `closed`) ([project-views.md](project-views.md#work-item-filter), FR-VIEW-035, FR-VIEW-042).
- FR-REL-029: The groups, the progress and the links of FR-REL-027 and FR-REL-028 SHALL be shown to every user who can consult the project (FR-ACC-005, FR-ACC-006), whether the Release is unreleased or released. The groups SHALL be read-only: they SHALL NOT offer to assign, unassign or move a Work Item. The rules on assignment, including FR-REL-026, are unchanged.
- FR-REL-030: The groups, the progress and the links of FR-REL-027 and FR-REL-028 are a presentation of the WEBSITE only; the WEB API and the CLI are not required to offer them. Through the WEB API and the CLI, the same Work Items are obtained with the filter of FR-VIEW-035: the token `release` with the tokens `state` and `assignee`.

### Release list

Directed by the user on 2026-12-29 together with the list of Sprints (OQ-270); every other point is a coordinator default, for the user to confirm (OQ-271 to OQ-278).

- FR-REL-031: The WEBSITE, the WEB API and the CLI SHALL each offer the list of the Releases of a project, filterable by the filter of BR-REL-003. FR-SPR-038 and FR-SPR-039 SHALL apply to it, with the Release in the place of the Sprint and BR-REL-003 in the place of BR-SPR-004: who can consult it, the order by `id`, the total, the parameters `state` and `search`, and the refusals, which name the value refused and state the values `unreleased` and `released`.
- FR-REL-032: On the WEBSITE, FR-SPR-040 to FR-SPR-044 and FR-SPR-047 to FR-SPR-050 SHALL apply to the page of the Release list, with the Release in the place of the Sprint and FR-REL-008 in the place of FR-SPR-013, and with these differences:
  - the heading is `Releases`, the control that creates is `New Release`, and the entry of the project's navigation is `Releases`;
  - the state selector offers `Unreleased`, `Released` and `All`, in this order, for the `state` `unreleased`, the `state` `released` and no `state`; the number of `All` is the sum of the other two; and the filter bar offers the values `unreleased` and `released`;
  - the messages of an empty list are `No Releases yet` and `No Releases match this filter`;
  - the form that creates or edits a Release offers `name`, `desc` and `plandt`; the `releaseddt` is set by the action `Release`;
  - the operations of FR-SPR-050 are creation, edit, release and deletion.
- FR-REL-033: Each row of the Release list on the WEBSITE SHALL show its Release on two lines:
  - on the first line, the icon of the Releases, hidden from assistive technology, and the `name`, as a link to the Release's item page;
  - on the second line, its `id`, written `#<id>`; its `plandt` and its `releaseddt`, each WHERE it is set, in the format of FR-PLT-008 and with a visible word that tells which of the two it is (`Planned` or `Released`); and its `desc`, WHERE it has one, cut to one line, the whole `desc` being on the item page;
  - on the right, a badge that reads `released` or `unreleased` (FR-REL-004), so that colour is never the only information, and the actions of FR-REL-034.
- FR-REL-034: Each row SHALL offer, to the users who may manage Releases (FR-REL-008), WHILE its Release is unreleased, the actions `Edit`, `Release` and `Delete`; the row of a released Release SHALL offer none (FR-REL-019, FR-REL-020). `Release` SHALL keep its confirm step (FR-PLT-018), in which the user enters the `releaseddt` (FR-REL-013), and `Delete` its confirmation dialog (FR-PLT-019). Every rule on the operation, such as FR-REL-005, FR-REL-016 and FR-REL-018, SHALL still be checked when it is requested. Users with the `viewer` role SHALL be offered none of these actions, nor `New Release`; they SHALL see the same rows, numbers, filter and order.
- FR-REL-035: FR-REL-032 to FR-REL-034 SHALL apply to the WEBSITE only; the list itself, its filter and its order (FR-REL-031, BR-REL-003) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-027). They SHALL NOT change the item page of a Release, whose edit form still opens in the place of the values that it edits (FR-PLT-014).

### Permissions and audit

- FR-REL-008: Users with the `owner` or `member` role SHALL be able to create, modify and delete Releases, release them, and assign Work Items to them. Users with the `viewer` role SHALL NOT. Release management is not a project setting.
- FR-REL-009: The creation, modification and deletion of a Release SHALL be recorded in the project's audit log with `entity` `release` ([audit-log.md](audit-log.md)).

## Business Rules

- BR-REL-001: A Release can be released only when every Work Item assigned to it is closed.
- BR-REL-002: A released Release is final: it cannot be un-released, edited or deleted, and Work Items cannot be added to it or removed from it. Because its Work Items cannot be reopened (FR-CLS-006), every Work Item of a released Release stays closed.
- BR-REL-003: The list of Releases has one filter, with the same meaning on the WEBSITE, in the WEB API and in the CLI. It has two criteria, both optional: `state`, which is `unreleased` (the `releaseddt` is empty) or `released` (it is set) (FR-REL-004), in exactly this letter case; and one free text, `search`, over the `name` of the Release. The free text, the combination of the two criteria and the list without a filter follow BR-SPR-004, with the Release in the place of the Sprint. A Release has no field named `state`: the criterion is derived from its `releaseddt`. Coordinator default (OQ-271).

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
- Given an Issue and a released Release, when a user assigns the Issue to the Release by its `release` field, by a bulk assignment or by a bulk edit, or creates an Issue with that `release`, then each request refuses the Issue under FR-REL-007, for its `kind`, and not under FR-REL-015 (FR-REL-007).
- Given closed Task #12 assigned to the released Release with `id` 3 and the unreleased Release with `id` 4, when a user removes #12 from its Release or moves it to Release `id` 4, then the refusal states the rule of FR-REL-015 and names Release `id` 3 (FR-REL-015).
- Given an Issue, when a user assigns it to a Release, then the request is refused.
- Given a Release with one assigned Work Item, when a user deletes the Release, then the request is refused.
- Given an unreleased Release to which open Task #4 and closed Task #5 are assigned, when a user deletes the Release, then the refusal states the rule of FR-REL-016 and names #4 and #5 (FR-REL-016).
- Given a Release named `1.0.0`, when a user creates another Release named `1.0.0` in the same project, then the request is refused.
- Given a Release named `v1.0`, when a user creates another Release named `V1.0` in the same project, or renames another Release to `V1.0`, then the request is refused.
- Given a Release named `Versão 1`, when a user creates another Release named `Versao 1` in the same project, or renames another Release to `Versao 1`, then the request is refused.
- Given an unreleased Release `1.1.0`, open Feature #2, closed Task #3 and User Story #4 assigned to the unreleased Release `1.0.0`, when a `member` bulk-assigns #2, #3 and #4 to `1.1.0`, then all three are assigned to `1.1.0`, and three `modify` entries with `entity` `workitem` are appended, each recording the previous and the new `release` (FR-REL-022, FR-REL-025).
- Given an unreleased Release `1.1.0`, unassigned Tasks #3 and #5, and Issue #6, when a `member` bulk-assigns #3, #6 and #5 to `1.1.0`, then #3 and #5 are assigned to `1.1.0`, #6 is reported as refused with the reason that an Issue cannot be assigned to a Release, and two `modify` entries are appended, for #3 and #5 (FR-REL-007, FR-REL-024, FR-REL-025).
- Given a released Release `0.9.0` holding closed Task #7, unassigned Task #3 and an unreleased Release `1.1.0`, when a `member` bulk-assigns #3 and #7 to `1.1.0`, then #3 is assigned to `1.1.0`, and #7 stays in `0.9.0` and is reported as refused with the reason that names `0.9.0` by its `id` (FR-REL-015, FR-REL-024).
- Given Task #3 assigned to the unreleased Release `1.1.0`, Task #5 assigned to no Release and Task #8 assigned to the unreleased Release `1.2.0`, when a `member` bulk-unassigns #3, #5 and #8 from `1.1.0`, then #3 has no Release, #5 is reported as unchanged, and #8 stays in `1.2.0` and is reported as refused because it is not assigned to `1.1.0` (FR-REL-023, FR-REL-024).

## Acceptance Criteria

Release page. The criteria of the [Sprint page](sprints.md#acceptance-criteria) on `starteddt`, on a deactivated assignee and on descendant Tasks that are not assigned apply alike.

- Given a Release to which are assigned open Epic #1 with no assignee, open User Story #2 assigned to `ana`, closed Task #3 with no assignee and closed Defect #4 assigned to `ana`, when a user opens the Release's page, then "Unstarted" shows #1 with the count 1, "Ongoing" shows #2 with the count 1, "Completed" shows #3 and #4, in this order, with the count 2, and the progress shows `2/4`, 50 % and a progress bar half filled (FR-REL-027, FR-REL-028).
- Given a Release with 3 assigned Work Items of which 2 are closed, when a user opens the Release's page, then the progress shows `2/3` and 66 %; given 200 assigned Work Items of which 199 are closed, then it shows `199/200` and 99 % (FR-REL-028).
- Given a Release with 250 Work Items in "Ongoing" and 210 in "Completed", when a user opens the Release's page, then "Ongoing" shows all its 250 Work Items with the count 250, "Completed" shows all its 210 with the count 210, and no group has a pagination block (FR-REL-027).
- Given a Release with no assigned Work Item, when a user opens the Release's page, then each group shows the count 0 and the message "No Work Items", and the progress shows `0/0`, with neither a percentage nor a progress bar (FR-REL-027, FR-REL-028).
- Given the page of the Release with `id` 5, when a user follows the link to its open Work Items, then the Work Item list is shown with the tokens `release` `=` 5 and `state` `=` `open`; when the user follows the link to its closed Work Items, then it is shown with the tokens `release` `=` 5 and `state` `=` `closed` (FR-REL-028).
- Given a released Release with 4 assigned Work Items, when a user opens the Release's page, then "Unstarted" and "Ongoing" are empty, "Completed" shows the 4 Work Items, and the progress shows `4/4` and 100 % (FR-REL-029, BR-REL-002).
- Given a user with the `viewer` role in the project, when they open the page of a Release, then they see the same groups, progress and links as a `member`, and no group offers to assign, unassign or move a Work Item, to either of them (FR-REL-029).

Release list. The criteria of the [Sprint list](sprints.md#acceptance-criteria) on accents, choosing a row, the keyboard, the dialogs and the window apply alike.

- Given released Release #1 `1.0.0` and unreleased Releases #2 `1.1.0` and #3 `2.0.0`, when a user lists the Releases with the `state` `unreleased` through the WEBSITE, the WEB API or the CLI, then each gives #2 and #3 and the total 2; with the free text `1.`, #1 and #2; with both, #2 only; with the free text `#3`, #3 only; with no filter, all three, the lowest `id` first (BR-REL-003, FR-REL-031).
- Given a project, when a user lists its Releases with the `state` `Released` or `closed`, through the WEBSITE, the WEB API or the CLI, then each request is refused, and the refusal names `state` and the value given and states `unreleased` and `released` (FR-REL-031).
- Given the same three Releases, when a user chooses `Releases` in the project's navigation, then the address carries `order=desc` and no `state`, #3, #2 and #1 are shown in this order, and the state selector shows `Unreleased` 2, `Released` 1 and `All` 3, marked as current (FR-REL-032).
- Given Release #1 with `plandt` 2026-11-30 and `releaseddt` 2026-12-02, and Release #3 with neither, when a `member` opens the list, then the row of #1 shows both dates, each with the word that tells which it is, the badge `released` and no action; and the row of #3 shows no date, the badge `unreleased` and the actions `Edit`, `Release` and `Delete`; a `viewer` sees the same rows with no action and no `New Release` (FR-REL-033, FR-REL-034).
- Given the list filtered with the `state` `unreleased`, when a `member` chooses `Release` on the row of #2, whose Work Items are all closed, enters the current UTC date and confirms, then #2 leaves the list, the number of `Unreleased` falls by 1 and that of `Released` rises by 1; given open Task #7 assigned to #3, when the `member` releases #3, then the refusal of FR-REL-005, naming #7, is shown and the list is unchanged (FR-REL-032, FR-REL-034).
- Given a project with no Release, when a `member` opens the list from the navigation, then it shows `No Releases yet` and `New Release`; with the free text `x` applied, it shows `No Releases match this filter` and `Clear filter` (FR-REL-032).

## Inputs / Outputs

| Field | Description | Required |
|-------|-------------|----------|
| `id` | Automatic, increasing numeric identifier; never reused; may have gaps; unique among the project's Releases. | Yes (automatic) |
| `name` | Name of the Release, which is its version; unique within the project, ignoring letter case and diacritics (FR-REL-012). | Yes |
| `desc` | Description of the Release. | No |
| `plandt` | Planned release date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). | No |
| `releaseddt` | Release date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); entered by the user; not later than the current UTC date. Empty while unreleased. | Set by the user on release |

## Dependencies

[work-items.md](work-items.md), [closing-rules.md](closing-rules.md), [project-views.md](project-views.md) (filters and Gantt), [audit-log.md](audit-log.md). Groups and progress of the page: [sprints.md](sprints.md#sprint-page) (FR-SPR-030 to FR-SPR-034). Item pages: [multi-project.md](multi-project.md) (FR-PRJ-013). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010). Release list: [sprints.md](sprints.md#sprint-list) (FR-SPR-038 to FR-SPR-044, FR-SPR-047 to FR-SPR-050, BR-SPR-004), [overview.md](overview.md#website-forms) (FR-PLT-018, FR-PLT-019) and [cli.md](cli.md) (FR-CLI-027).

## Glossary References

[Release](glossary.md#release), [Sprint](glossary.md#sprint), [Work Item](glossary.md#work-item-wi), [Assignee](glossary.md#assignee), [Open](glossary.md#open), [Closed](glossary.md#closed), [Item page](glossary.md#item-page), [Paged list](glossary.md#paged-list), [Pagination block](glossary.md#pagination-block).
