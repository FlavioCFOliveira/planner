---
title: Sprints
status: draft
last-reviewed: 2026-12-30
related: [work-items.md, releases.md, closing-rules.md, project-views.md, actors-and-roles.md, audit-log.md, overview.md, multi-project.md, kanban-boards.md, cli.md, tags.md, users-and-identity.md]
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
- FR-SPR-011: Only Work Items of kind `userstory`, `defect`, `refactoring`, `spike`, `task` or `issue` MAY be assigned to a Sprint. IF a request would assign an Epic or a Feature to a Sprint, THEN the system SHALL refuse it. WHERE the Sprint is also closed (FR-SPR-020), the request SHALL be refused under this requirement, for the `kind`, in every operation that assigns a Work Item to a Sprint: creation, modification, bulk assignment and bulk edit. Coordinator default (OQ-235).
- FR-SPR-019: The system SHALL allow both open and closed Work Items to be assigned to a `planned` or `active` Sprint.
- FR-SPR-020: The assignments of a closed Sprint SHALL be frozen. IF a request would assign a Work Item to a closed Sprint, or remove or move a Work Item out of a closed Sprint, THEN the system SHALL refuse it. A refusal because a Work Item would be removed or moved out of a closed Sprint SHALL state this rule and name the `id` of the closed Sprint to which the Work Item is assigned (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle. This freezing concerns a Work Item's `sprint` field only; it SHALL NOT prevent a change of the `assignee` of a Work Item assigned to a closed Sprint (FR-WI-035), as decided by the user on 2026-12-09.
- FR-SPR-022: A closed Sprint SHALL be fully frozen. IF a request would edit any field of a closed Sprint, THEN the system SHALL refuse it. The fields of its Work Items are not fields of the Sprint; in particular, their `assignee` may change (FR-WI-035).
- FR-SPR-012: Moving a Work Item from one Sprint to another SHALL consist of changing its `sprint` field. The audit entry of the change records the previous and the new `sprint` (FR-AUD-017, FR-AUD-018). Amended on 2026-12-07: it previously stated that the audit log did not record which Sprints were involved.

### Bulk assignment

Decided by the user on 2026-12-07, from friction F3 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): assigning N Work Items to a Sprint took N requests. On 2026-12-28 the user decided that it follows the rule of the bulk edit (OQ-239.2): it is no longer all-or-nothing. It is a shorter form of the [bulk edit](project-views.md#bulk-edit) that changes the Sprint only (OQ-241).

- FR-SPR-025: The system SHALL allow a user to assign several Work Items, named by their `id`, to one Sprint in a single operation (a bulk assignment). Each named Work Item SHALL be subject to every rule that applies when it is assigned on its own, in particular FR-SPR-011, FR-SPR-019 and FR-SPR-020, including FR-SPR-020 for a Work Item currently assigned to a closed Sprint. A named Work Item that is already assigned to that Sprint SHALL be accepted and left unchanged. Decided by the user on 2026-12-07 (OQ-114): treating such a Work Item as failing the operation was considered and rejected. WHERE the Sprint is closed, each Work Item not already assigned to it SHALL be refused on its own.
- FR-SPR-026: The system SHALL allow a user to unassign several Work Items, named by their `id`, from one Sprint in a single operation (a bulk unassignment), which clears their `sprint` field. Each named Work Item SHALL be subject to every rule that applies when it is unassigned on its own, in particular FR-SPR-020. A named Work Item that is assigned to no Sprint SHALL be accepted and left unchanged, as FR-VIEW-100 states. IF a named Work Item is assigned to another Sprint, THEN that Work Item SHALL be refused on its own, and the refusal SHALL state that it is not assigned to the Sprint named. The case of no Sprint and that of another Sprint are coordinator defaults (OQ-241); the first amends the user's decision of 2026-12-07 (OQ-114.4), which refused both.
- FR-SPR-027: A bulk assignment or bulk unassignment SHALL NOT be all-or-nothing: FR-VIEW-098 to FR-VIEW-102 SHALL apply to it. In particular, each Work Item SHALL be changed, left unchanged or refused on its own; the operation SHALL name at most 100 Work Items; a Work Item that does not exist SHALL be reported as refused; and IF the operation names no Work Item, more than 100 or one more than once, or a Sprint that does not exist, THEN the system SHALL refuse the whole operation and SHALL change no Work Item. Its result SHALL be that of FR-VIEW-105, and in the CLI also that of FR-CLI-025: each refused Work Item is reported with its reason. Decided by the user on 2026-12-28 (OQ-239.2), which reverses the user's decision of 2026-12-07 (OQ-114.5) that the operation is all-or-nothing.
- FR-SPR-028: WHEN a bulk assignment or bulk unassignment is applied, the system SHALL append one `modify` entry with `entity` `workitem` for each Work Item whose `sprint` changed, and none for a Work Item left unchanged (FR-AUD-014, FR-AUD-017).
- FR-SPR-029: Bulk assignment and bulk unassignment SHALL require the same permission as assigning a single Work Item (FR-SPR-013). They SHALL NOT replace the assignment of a single Work Item through its `sprint` field, which remains available. Bulk assignment and bulk unassignment SHALL be offered through the WEB API and the CLI; on the WEBSITE, and also through the WEB API and the CLI, the bulk edit changes the `sprint` of several Work Items with the same rules (FR-VIEW-104). That the two operations stay beside the bulk edit is a coordinator default (OQ-241).

### Deletion

- FR-SPR-021: IF a request would delete a Sprint to which any Work Item is assigned, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of every Work Item assigned to the Sprint (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-SPR-023: IF a request would delete a closed Sprint, THEN the system SHALL refuse it, whether or not any Work Item is assigned to it.

### Sprint page

The user directed on 2026-12-27 that the page of a Sprint and the page of a Release show which Work Items belong to each, by studying the milestone page of the Free tier of GitLab and adapting it to planner. The requirements of this subsection are derived from that directive; the user did not decide each detail individually, except FR-SPR-033, which is an explicit decision of the user. The following elements of the GitLab milestone page are not adopted: weight, time tracking, the burndown chart, and the tabs for merge requests, participants and labels. The groups do not show the tags of the Work Items in this version. The page of a Release follows the same requirements ([releases.md](releases.md#release-page)).

- FR-SPR-030: On the WEBSITE, the item page of a Sprint (FR-PRJ-013) SHALL show every Work Item assigned to the Sprint, in three groups, in this order:
  1. "Unstarted": the open Work Items that have no assignee;
  2. "Ongoing": the open Work Items that have an assignee;
  3. "Completed": the closed Work Items, with or without an assignee.

  Each assigned Work Item SHALL be in exactly one group. The grouping SHALL depend only on whether the Work Item is open or closed and on whether its `assignee` is set, including when the assignee no longer holds a role in the project or is deactivated (FR-WI-033). It SHALL NOT depend on `starteddt`.
- FR-SPR-031: Each group SHALL show its name, the condition that its Work Items satisfy (FR-SPR-030) and its count, which is the number of Work Items of the group. The three groups SHALL be shown even when they are empty. WHERE a group has no Work Item, it SHALL show the message "No Work Items" in place of its Work Items.
- FR-SPR-032: For each Work Item, a group SHALL show its `kind`, its `id` written as `#<id>`, its `title` as a link to the Work Item's item page, and its assignee, or that it has none, as FR-WI-037 states. Each group SHALL be ordered by Work Item `id`, ascending.
- FR-SPR-033: Each group SHALL be shown whole: the page SHALL show every Work Item of the group, whatever their number, with no pagination block, no limit and no truncation. The groups are not paged lists (FR-PLT-023), so FR-PLT-027 does not apply to them. Decided by the user on 2026-12-27, for the page of a Sprint and the page of a Release.
- FR-SPR-034: The item page of a Sprint SHALL show the progress of the Sprint as `<closed>/<total>`, where `<total>` is the number of Work Items assigned to the Sprint and `<closed>` is the number of those that are closed. WHERE at least one Work Item is assigned to the Sprint, the page SHALL also show the percentage that `<closed>` is of `<total>`, rounded down to a whole number, so that 100 % is shown only when every assigned Work Item is closed, and a progress bar filled in the proportion `<closed>` divided by `<total>`. WHERE no Work Item is assigned, the page SHALL show neither the percentage nor the progress bar. This progress counts the assigned Work Items of every `kind`, and only them: it does not count the descendant Tasks of an assigned Work Item that are not assigned to the Sprint themselves.
- FR-SPR-035: The item page of a Sprint SHALL offer two links to the Work Item list: one filtered to the open Work Items of the Sprint (the tokens `sprint` `=` the Sprint's `id` and `state` `=` `open`), and one filtered to its closed Work Items (the tokens `sprint` `=` the Sprint's `id` and `state` `=` `closed`) ([project-views.md](project-views.md#work-item-filter), FR-VIEW-035, FR-VIEW-042).
- FR-SPR-036: The groups, the progress and the links of FR-SPR-030 to FR-SPR-035 SHALL be shown to every user who can consult the project (FR-ACC-005, FR-ACC-006), and in every `state` of the Sprint, `closed` included. The groups SHALL be read-only: they SHALL NOT offer to assign, unassign or move a Work Item. The rules on assignment, including FR-SPR-029, are unchanged.
- FR-SPR-037: The groups, the progress and the links of FR-SPR-030 to FR-SPR-035 are a presentation of the WEBSITE only; the WEB API and the CLI are not required to offer them. Through the WEB API and the CLI, the same Work Items are obtained with the filter of FR-VIEW-035: the token `sprint` with the tokens `state` and `assignee`.

### Sprint list

On 2026-12-29 the user directed that the lists of Sprints and of Releases take the style of the Work Item list, its search features included, and the whole content area (OQ-270). Every other point of this subsection, of [Sprint list on the WEBSITE](#sprint-list-on-the-website) and of BR-SPR-004 is a coordinator default, for the user to confirm (OQ-271 to OQ-278). The list of Releases follows the same requirements ([releases.md](releases.md#release-list)), and so, with their differences, do the lists of tags ([tags.md](tags.md#tag-list)) and of members ([actors-and-roles.md](actors-and-roles.md#member-list)). Since 2026-12-30 (OQ-293, OQ-303) so do, with their differences, the administration lists of projects ([multi-project.md](multi-project.md#administration-list-of-projects)) and of users ([users-and-identity.md](users-and-identity.md#administration-list-of-users)), the lists of the audit logs ([audit-log.md](audit-log.md#audit-log-list)), the project list page ([multi-project.md](multi-project.md#project-list-filter-and-page)), the board list page ([kanban-boards.md](kanban-boards.md#board-list)) and the page of the user's own tokens ([cli-authentication.md](cli-authentication.md#revocation-logout-and-the-token-list)).

- FR-SPR-038: The WEBSITE, the WEB API and the CLI SHALL each offer the list of the Sprints of a project, filterable by the filter of BR-SPR-004, to every user who can consult the project (FR-ACC-005, FR-ACC-006). The list SHALL be a paged list (FR-PLT-023) ordered by `id`, ascending (`asc`), which is the order WHERE none is given, or descending (`desc`). Its total SHALL count the Sprints that satisfy the filter (FR-PLT-025). In the WEB API and in the address of the WEBSITE, the filter SHALL be carried by the parameters `state` and `search`, in the [address form](project-views.md#address-form) of the Work Item list.
- FR-SPR-039: IF a request gives the list a `state` that is not one of the values of BR-SPR-004, one written in another letter case or an empty one included, THEN the system SHALL refuse the request, and the refusal SHALL name the field `state` and the value refused and state the values accepted (FR-PLT-010). IF a request gives more than one `state` or more than one free text, another field, or an operator other than `=`, THEN the system SHALL refuse the request, as the Work Item list does (FR-VIEW-036, FR-VIEW-041, FR-VIEW-042), and the refusal SHALL name the field, the operator or the free text concerned (FR-PLT-010). The refusal SHALL be the same on the WEBSITE, in the WEB API and in the CLI (FR-PLT-034).

### Sprint list on the WEBSITE

The model is the [Work Item list on the WEBSITE](project-views.md#work-item-list-on-the-website). Not offered on this list (OQ-277): the drawer, the bulk edit, the progress of a Sprint in its row, sorting by a field other than `id`, and filters by date.

- FR-SPR-040: On the WEBSITE, the page of the Sprint list SHALL take the whole content area and show no page header, as FR-VIEW-049 states, with the heading `Sprints` available to assistive technology. FR-VIEW-051 SHALL apply to it: in a window at least 768 CSS pixels wide and at least 500 high, the rows scroll inside the list, while the bar of FR-SPR-041 above them and the pagination block below them stay in place.
- FR-SPR-041: The page SHALL show above the rows, whatever the number of rows, a bar that holds, in this order: the state selector (FR-SPR-042); the filter bar (FR-SPR-043), which takes the width left free; the order control, which follows FR-VIEW-053 with the `id` of the Sprint; and, for the users who may create Sprints (FR-SPR-013), the control `New Sprint` (FR-SPR-049). WHERE the window is too narrow for one line, the bar SHALL continue on further lines and SHALL hide none of these controls.
- FR-SPR-042: The state selector SHALL offer `Active`, `Planned`, `Closed` and `All`, in this order, each with the number of Sprints that it shows. The numbers SHALL be counted under the filter applied with its `state` left out, so that the number of `All` is the sum of the other three. WHEN the user chooses `Active`, `Planned` or `Closed`, the WEBSITE SHALL show the list with the `state` `active`, `planned` or `closed` in the place of any `state` applied; WHEN the user chooses `All`, it SHALL show the list with no `state`. In each case the WEBSITE SHALL keep the free text, the order and the page size, and SHALL show the first page. The choice that corresponds to the filter applied SHALL be marked as the current one, also for assistive technology.
- FR-SPR-043: The page SHALL offer the filter bar of FR-VIEW-047, with `state` as its only field, `=` as its only operator and `planned`, `active` and `closed` as its values; the remaining text is the free text of BR-SPR-004. It SHALL hold, as on the Work Item list, the control that clears the filter, the confirm action `Filter` and the Cancel action, which follows FR-PLT-017.
- FR-SPR-044: The address of the page SHALL carry the filter applied, in a canonical form, the order, the page and the page size, as FR-VIEW-048, FR-VIEW-054, FR-PLT-030 and FR-PLT-040 state for the Work Item list. An address that carries no filter and no order SHALL show every Sprint, the oldest first. The entry `Sprints` of the project's navigation SHALL open the list at an address that carries `order=desc` and no filter, that is, with the Sprints of every `state`, the newest first; the user can change that order.
- FR-SPR-045: Each row SHALL show its Sprint on two lines:
  - on the first line, the icon of the Sprints, hidden from assistive technology, and the `name`, as a link to the Sprint's item page;
  - on the second line, its `id`, written `#<id>`; its `startdt` and its `enddt`, written `<startdt> to <enddt>` in the format of FR-PLT-008; and its `goal`, WHERE it has one, cut to one line, the whole `goal` being on the item page;
  - on the right, its `state`, as a badge that holds the state in text, so that colour is never the only information, and the actions of FR-SPR-046.
- FR-SPR-046: Each row SHALL offer, to the users who may manage Sprints (FR-SPR-013), the actions that the `state` of its Sprint allows: `Edit` and `Delete` WHILE it is not `closed` (FR-SPR-022, FR-SPR-023), `Activate` WHILE it is `planned` and `Close` WHILE it is `active` (FR-SPR-007). `Activate` and `Close` SHALL keep their confirm step (FR-PLT-018) and `Delete` its confirmation dialog (FR-PLT-019). Every rule on the operation, such as FR-SPR-008, FR-SPR-009 and FR-SPR-021, SHALL still be checked when it is requested. Users with the `viewer` role SHALL be offered none of these actions, nor `New Sprint`; they SHALL see the same rows, numbers, filter and order.
- FR-SPR-047: WHEN the user chooses a row anywhere other than on its links or its other controls, the WEBSITE SHALL open the item page of its Sprint; WHEN the user does so with the Ctrl, Cmd or Shift key held, or with the middle button of the pointer, it SHALL open that page in a new browser tab. Releasing the pointer after selecting text in a row SHALL NOT count as choosing the row. Each row SHALL be reachable with the keyboard. WHILE a row has the keyboard focus, the Up and Down arrow keys SHALL move the focus to the previous and to the next row shown, the Enter key SHALL open the item page of its Sprint, and the Left and Right arrow keys SHALL do nothing. WHILE the focus is on a link or another control of a row, the Enter key SHALL act on that link or control only.
- FR-SPR-048: WHERE the list has no row to show, the WEBSITE SHALL show in the place of the rows:
  1. WHERE no filter is applied, the message `No Sprints yet` and, for the users who may create Sprints, the control `New Sprint`;
  2. WHERE any filter is applied, the message `No Sprints match this filter` and the control `Clear filter`, which clears the filter as FR-VIEW-047 and FR-VIEW-054 state.

  The pagination block SHALL stay (FR-PLT-031).
- FR-SPR-049: WHEN the user chooses `New Sprint`, or `Edit` on a row, the WEBSITE SHALL open the form that creates or edits the Sprint in a modal dialog over the page. The form SHALL offer `name`, `goal`, `startdt` and `enddt`. FR-KBN-067 SHALL apply to the dialog, reading "list" for "board": in particular, IF the request is refused, THEN the dialog SHALL stay open, SHALL show the error and SHALL keep what the user entered.
- FR-SPR-050: WHEN a creation, an edit, an activation, a close or a deletion made on the list succeeds, the dialog SHALL close and the WEBSITE SHALL show the list again at its address, with the same filter, order, page and page size, and with the rows, the numbers of the state selector and the pagination block up to date. The Sprint concerned appears in it only WHERE it exists, satisfies the filter and belongs to the page shown. IF that page no longer exists, THEN FR-PLT-032 SHALL apply. IF an activation, a close or a deletion is refused, THEN the WEBSITE SHALL show the refusal with the data that it names (FR-PLT-010), and the list SHALL stay as it was. WHEN the user comes back to the list with the Back or the Forward control of the browser, the rows and the numbers SHALL show the current data.
- FR-SPR-051: FR-SPR-040 to FR-SPR-050 SHALL apply to the WEBSITE only; the list itself, its filter and its order (FR-SPR-038, FR-SPR-039, BR-SPR-004) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-027). They SHALL NOT change the item page of a Sprint, whose edit form still opens in the place of the values that it edits (FR-PLT-014).

### Permissions and audit

- FR-SPR-013: Users with the `owner` or `member` role SHALL be able to create, modify and delete Sprints, change their state, and assign Work Items to them. Users with the `viewer` role SHALL NOT. Sprint management is not a project setting.
- FR-SPR-014: The creation, modification and deletion of a Sprint SHALL be recorded in the project's audit log with `entity` `sprint` ([audit-log.md](audit-log.md)).

## Business Rules

- BR-SPR-001: At most one Sprint per project is `active` at any time.
- BR-SPR-002: A Sprint can be closed only when every Work Item assigned to it is closed. Because a closed Sprint's assignments are frozen (FR-SPR-020) and its Work Items cannot be reopened (FR-CLS-006), every Work Item of a closed Sprint stays closed.
- BR-SPR-003: A closed Sprint is final: it cannot be reopened, edited or deleted, and its assignments cannot change. The assignments meant are the Work Items' `sprint` fields; the `assignee` of its Work Items can still change (FR-WI-035).
- BR-SPR-004: The list of Sprints has one filter, with the same meaning on the WEBSITE, in the WEB API and in the CLI. It has two criteria, both optional: `state`, which is one of `planned`, `active` or `closed`, in exactly this letter case, and selects the Sprints in that `state`; and one free text, `search`, which selects the Sprints whose `name` contains it, under the rules of FR-VIEW-041 with `name` in the place of `title`. Thus the text is trimmed, an empty text is treated as absent, letter case is ignored, differences in accents or other diacritics are not, and `#` followed only by digits selects instead only the Sprint with that `id`. WHERE both criteria are given, a Sprint is in the list only when it satisfies both. WHERE none is given, the list holds every Sprint of the project. Coordinator default (OQ-271).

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
- Given an Epic and a closed Sprint, when a user assigns the Epic to the Sprint by its `sprint` field, by a bulk assignment or by a bulk edit, or creates an Epic with that `sprint`, then each request refuses the Epic under FR-SPR-011, for its `kind`, and not under FR-SPR-020 (FR-SPR-011).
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
- Given an active Sprint `S2`, unassigned Tasks #4 and #5, and Feature #7, when a `member` bulk-assigns #4, #7 and #5 to `S2`, then #4 and #5 are assigned to `S2`, #7 is reported as refused with the reason that a Feature cannot be assigned to a Sprint, and two `modify` entries are appended, for #4 and #5 (FR-SPR-011, FR-SPR-027, FR-SPR-028).
- Given an active Sprint `S2`, unassigned Task #4, and Task #8 assigned to the closed Sprint `S0`, when a `member` bulk-assigns #4 and #8 to `S2`, then #4 is assigned to `S2`, and #8 stays in `S0` and is reported as refused with the reason that names `S0` by its `id` (FR-SPR-020, FR-SPR-027).
- Given Task #4 assigned to the active Sprint `S2`, Task #9 assigned to no Sprint and Task #10 assigned to the planned Sprint `S3`, when a `member` bulk-unassigns #4, #9 and #10 from `S2`, then #4 has no Sprint, #9 is reported as unchanged, and #10 stays in `S3` and is reported as refused because it is not assigned to `S2` (FR-SPR-026, FR-SPR-027).
- Given an active Sprint `S2`, when a `member` names 101 Work Items, or #4 twice, in a bulk assignment to `S2`, then the whole operation is refused and no Work Item changes (FR-SPR-027).
- Given an active Sprint `S2`, when a user with the `viewer` role bulk-assigns any Work Items to it, then the request is refused (FR-SPR-029).

## Acceptance Criteria

Sprint page:

- Given a Sprint to which are assigned open Task #4 with no assignee, open Defect #5 assigned to `ana`, closed Task #6 with no assignee and closed Spike #7 assigned to `ana`, when a user opens the Sprint's page, then "Unstarted" shows #4 with the count 1, "Ongoing" shows #5 with the count 1, and "Completed" shows #6 and #7, in this order, with the count 2; and each Work Item shows its `kind`, its `title` as a link, and its assignee or that it has none (FR-SPR-030 to FR-SPR-032).
- Given an open Task with a `starteddt` and no assignee, and an open Task with an assignee and no `starteddt`, both assigned to a Sprint, when a user opens the Sprint's page, then the first is in "Unstarted" and the second in "Ongoing" (FR-SPR-030).
- Given an open Task assigned to a Sprint and to a user who has since been deactivated, when a user opens the Sprint's page, then the Task is in "Ongoing" (FR-SPR-030, FR-WI-033).
- Given a Sprint with 250 Work Items in "Unstarted" and 210 in "Completed", when a user opens the Sprint's page, then "Unstarted" shows all its 250 Work Items with the count 250, "Completed" shows all its 210 with the count 210, and no group has a pagination block (FR-SPR-031, FR-SPR-033).
- Given a Sprint with 3 assigned Work Items of which 2 are closed, when a user opens the Sprint's page, then the progress shows `2/3`, 66 % and a progress bar two thirds filled; given 200 assigned Work Items of which 199 are closed, then it shows `199/200` and 99 %; given 200 of which all are closed, then it shows `200/200`, 100 % and a full progress bar (FR-SPR-034).
- Given a Sprint whose only assigned Work Item is an open User Story with two closed Tasks that are not assigned to the Sprint, when a user opens the Sprint's page, then the progress shows `0/1` and 0 % (FR-SPR-034).
- Given a Sprint with no assigned Work Item, when a user opens the Sprint's page, then each group shows the count 0 and the message "No Work Items", and the progress shows `0/0`, with neither a percentage nor a progress bar (FR-SPR-031, FR-SPR-034).
- Given the page of the Sprint with `id` 3, when a user follows the link to its open Work Items, then the Work Item list is shown with the tokens `sprint` `=` 3 and `state` `=` `open`; when the user follows the link to its closed Work Items, then it is shown with the tokens `sprint` `=` 3 and `state` `=` `closed` (FR-SPR-035).
- Given a closed Sprint with 4 assigned Work Items, when a user opens the Sprint's page, then "Unstarted" and "Ongoing" are empty, "Completed" shows the 4 Work Items, and the progress shows `4/4` and 100 % (FR-SPR-034, FR-SPR-036, BR-SPR-002).
- Given a user with the `viewer` role in the project, when they open the page of a Sprint, then they see the same groups, progress and links as a `member`, and no group offers to assign, unassign or move a Work Item, to either of them (FR-SPR-036).

Sprint list:

- Given closed Sprint #1 `Alpha 1`, active Sprint #2 `Alpha 2` and planned Sprint #3 `Beta 1`, when a user lists the Sprints with the `state` `active` through the WEBSITE, the WEB API or the CLI, then each gives #2 only and the total 1; with the free text ` ALPHA `, #1 and #2 and the total 2; with both, #2 only; with the free text `#3`, #3 only; with `#99`, no Sprint and the total 0, and no refusal; with a free text of only whitespace, or no filter, all three, the lowest `id` first (BR-SPR-004, FR-SPR-038).
- Given a Sprint named `Versão 1`, when a user searches for `versão`, then the list holds it; when the user searches for `versao`, then it does not (BR-SPR-004).
- Given a project, when a user lists its Sprints with the `state` `Active`, `open` or an empty one, through the WEBSITE, the WEB API or the CLI, then each request is refused, and the refusal names `state` and the value given and states `planned`, `active` and `closed` (FR-SPR-039).
- Given 1 active, 2 planned and 4 closed Sprints, when a user chooses `Sprints` in the project's navigation, then the address carries `order=desc` and no `state`, the 7 Sprints are shown, the highest `id` first, and the state selector shows `Active` 1, `Planned` 2, `Closed` 4 and `All` 7, marked as current; when the user then chooses `Closed`, then the 4 closed ones are shown, newest first, the address carries `state=closed` and `order=desc`, and the numbers are the same (FR-SPR-042, FR-SPR-044).
- Given the list filtered with the free text `alpha`, which 1 active and 1 closed Sprint satisfy, then the state selector shows `Active` 1, `Planned` 0, `Closed` 1 and `All` 2; when the user clears the filter, then every Sprint is shown and the order and the page size are kept (FR-SPR-042, FR-SPR-044).
- Given planned Sprint #3 `Beta 1` from 2026-12-01 to 2026-12-14 with a `goal` of three lines, when a `member` opens the list, then its row shows `Beta 1`, `#3`, `2026-12-01 to 2026-12-14`, the `goal` cut to one line, the badge `planned` and the actions `Edit`, `Activate` and `Delete`, and not `Close`; the row of a closed Sprint shows no action; a `viewer` sees the same rows with no action and no `New Sprint` (FR-SPR-045, FR-SPR-046).
- Given the list, when the user chooses the row of #3 outside its links and controls, then the item page of #3 opens; with Ctrl held, or with the middle button, then it opens in a new browser tab; when the user selects part of the text of the row, then nothing opens; given the focus on the row of #3, when the user presses Down, then the next row has the focus, and when the user presses Enter on it, then its item page opens (FR-SPR-047).
- Given a project with no Sprint, when a `member` opens the list from the navigation, then it shows `No Sprints yet` and `New Sprint`, and the pagination block states 0 records and 0 pages; a `viewer` sees the message without the control; with the `state` `active` applied, the list shows `No Sprints match this filter` and `Clear filter` (FR-SPR-048).
- Given the list, when a `member` chooses `New Sprint` and confirms the form with the `name` of another Sprint, then the dialog stays open, shows the error and keeps what was entered; when the `member` corrects the `name` and confirms, then the dialog closes and the list is shown again at the same address, with the numbers up to date; when the `member` instead chooses Cancel, then nothing is created and the list is unchanged (FR-SPR-049, FR-SPR-050).
- Given the list filtered with the `state` `planned` and no active Sprint, when a `member` activates Sprint #3 on its row and confirms, then #3 leaves the list, the number of `Planned` falls by 1 and that of `Active` rises by 1; given page 2 of the list holding one Sprint only, when that Sprint is deleted, then page 1 is shown (FR-SPR-050).
- Given an active Sprint #2 with open Task #4, when a `member` chooses `Close` on its row and confirms, then the refusal of FR-SPR-009, naming #4, is shown, and the list and its numbers are unchanged (FR-SPR-046, FR-SPR-050).
- Given a window 1,440 CSS pixels wide and 900 high and more rows than fit, when the user scrolls the rows, then the bar and the pagination block stay in place, and the page shows no page header; given a window 390 wide, then the page scrolls as a whole (FR-SPR-040).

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

[work-items.md](work-items.md), [closing-rules.md](closing-rules.md), [project-views.md](project-views.md) (filters and Gantt), [audit-log.md](audit-log.md). Views shown whole, which are not paged lists: [overview.md](overview.md#paged-lists) (FR-PLT-023). Item pages: [multi-project.md](multi-project.md) (FR-PRJ-013). Assignee: [work-items.md](work-items.md#assignee) (FR-WI-033, FR-WI-037). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010). Style and rules of the Sprint list: [project-views.md](project-views.md#work-item-list-on-the-website) (FR-VIEW-036, FR-VIEW-041, FR-VIEW-042, FR-VIEW-047 to FR-VIEW-049, FR-VIEW-051, FR-VIEW-053, FR-VIEW-054), [kanban-boards.md](kanban-boards.md) (dialogs, FR-KBN-067), [overview.md](overview.md#paged-lists) (FR-PLT-030 to FR-PLT-032, FR-PLT-040) and [cli.md](cli.md) (FR-CLI-027).

## Glossary References

[Sprint](glossary.md#sprint), [Release](glossary.md#release), [Work Item](glossary.md#work-item-wi), [Assignee](glossary.md#assignee), [Open](glossary.md#open), [Closed](glossary.md#closed), [Item page](glossary.md#item-page), [Paged list](glossary.md#paged-list), [Pagination block](glossary.md#pagination-block).
