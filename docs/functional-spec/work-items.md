---
title: Work Items
status: draft
last-reviewed: 2026-12-28
related: [overview.md, closing-rules.md, tags.md, comments.md, sprints.md, releases.md, project-views.md, kanban-boards.md, actors-and-roles.md, users-and-identity.md, audit-log.md, cli.md]
---

# Work Items

## Overview

The Work Item (WI) is the central entity of planner. Every Work Item has a type, which distinguishes the nature of the work it addresses, and shares one base data structure with every other Work Item.

## Functional Requirements

### Types

- FR-WI-001: The system SHALL support exactly these Work Item types, recorded in `kind`: `epic`, `feature`, `userstory`, `task`, `defect`, `refactoring`, `spike`, `issue`.
- FR-WI-002: Every Work Item, regardless of its type, SHALL have the base data structure defined in [Inputs / Outputs](#inputs--outputs).
- FR-WI-010: The system SHALL NOT allow the `kind` of a Work Item to be changed after creation.

### Identifier

- FR-WI-003: WHEN a Work Item is created, the system SHALL assign it an automatic, increasing, numeric `id`. Ids SHALL never be reused and MAY have gaps.
- FR-WI-004: The `id` SHALL be unique across all Work Items of a project, whatever their type.

### Mandatory fields

- FR-WI-005: IF a Work Item is submitted without `kind`, `title` or `desc`, THEN the system SHALL reject it.
- FR-WI-025: `title` SHALL be 1 to 200 characters of any Unicode text. `desc` SHALL have no functional length limit; its technical maximum is left to the technical specification.

### Dates

- FR-WI-011: `planstart` and `planend` SHALL be calendar dates without a time of day, interpreted as UTC dates (FR-PLT-005) and persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)).
- FR-WI-012: `starteddt` SHALL be a date and time entered by the user, in UTC and persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); the user SHALL be able to set, change and clear it. The values accepted for `starteddt` SHALL be the same through every interface: the CLI SHALL accept every value that the WEB API accepts (FR-PLT-034); coordinator default (OQ-238).
- FR-WI-006: The `closeddt` of a Work Item SHALL be empty while the Work Item is open.
- FR-WI-007: WHEN a Work Item is closed, the system SHALL set its `closeddt` to the UTC date and time of the close operation, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). Closing a Work Item that is already closed is refused, except in a bulk edit (FR-CLS-007 in [closing-rules.md](closing-rules.md)).
- FR-WI-013: The system SHALL NOT allow a user to enter or edit `closeddt`.
- FR-WI-008: WHEN a Work Item is reopened, the system SHALL clear its `closeddt`. Reopening a Work Item that is open is refused, except in a bulk edit (FR-CLS-008 in [closing-rules.md](closing-rules.md)).
- FR-WI-026: The system SHALL record and return `starteddt` and `closeddt` with millisecond precision (FR-PLT-009). `closeddt` SHALL carry the milliseconds of the close operation, so that two Work Items closed within the same second keep the order of their closes. `planstart` and `planend` are unchanged. Decided by the user on 2026-12-07, from friction F4 of [cli-agent-run.md](../benchmarks/cli-agent-run.md).
- FR-WI-014: The system SHALL NOT validate the relative order of a Work Item's dates. For example, `planstart` may be later than `planend`, and `starteddt` may be later than `closeddt`.

### Hierarchy

- FR-WI-015: The system SHALL record a Work Item's parent in the optional field `parent`, which holds the `id` of the parent Work Item in the same project.
- FR-WI-016: IF a request would set a `parent` that violates BR-WI-014 or BR-WI-016, THEN the system SHALL refuse it. The refusal SHALL name the `kind` of the child and every `kind` allowed as its parent under BR-WI-014, or, for a `kind` that never has a parent (BR-WI-016), state that it allows no parent (FR-PLT-010). The content of the refusal was decided by the user on 2026-12-08.
- FR-WI-022: The system SHALL allow the `parent` of a Work Item to be changed or cleared after creation, subject to FR-WI-016 and FR-CLS-005.

### Issue blocking

- FR-WI-009: The system SHALL allow an Issue to block an Epic, Feature, User Story, Defect, Refactoring, Spike, Task or another Issue.
- FR-WI-017: Blocking SHALL be many-to-many: one Issue MAY block several Work Items, and one Work Item MAY be blocked by several Issues.
- FR-WI-040: On the WEBSITE, blocking links SHALL be shown, added and removed on the item page of a Work Item, as FR-VIEW-077 and FR-VIEW-078 state ([project-views.md](project-views.md#children-and-blocking-links)): the Work Item at the other end is found by its `title` or its `id`, and removing a link asks for confirmation. The drawer offers neither operation (FR-KBN-074). The WEB API and the CLI SHALL NOT change. Coordinator default of 2026-12-27 (OQ-210).
- FR-WI-023: IF a request would add a blocking link that creates a cycle, THEN the system SHALL refuse it. A cycle exists when an Issue would block itself, directly or through a chain of blocking links (for example, A blocks B and B blocks A, or A blocks B, B blocks C and C blocks A).

### Sprint and Release assignment

- FR-WI-018: A Work Item SHALL have an optional field `sprint`, which holds the `id` of the Sprint it is assigned to. Assignment rules, including bulk assignment, are in [sprints.md](sprints.md).
- FR-WI-019: A Work Item SHALL have an optional field `release`, which holds the `id` of the Release it is assigned to. Assignment rules, including bulk assignment, are in [releases.md](releases.md).

### Assignee

Decided by the user on 2026-12-09 (sprint "Assign users to Work Items"): every Work Item can have one responsible user, assigned and unassigned at any time.

- FR-WI-027: A Work Item SHALL have an optional field `assignee`, which holds the user `id` (FR-IDN-025) of the user responsible for the Work Item. A Work Item SHALL have at most one assignee.
- FR-WI-028: The system SHALL allow a user to assign a Work Item to a user, which sets its `assignee` to that user's user `id` and replaces any previous assignee, and to unassign a Work Item, which clears its `assignee`. Assigning and unassigning SHALL be offered through the WEBSITE, the WEB API and the CLI. Through the WEB API and the CLI, a request that designates the user to assign SHALL accept the user `id` or the user's `email`, as FR-CLI-018 to FR-CLI-020 state. A Work Item MAY also be given an `assignee` when it is created (FR-WI-038).
- FR-WI-029: Assigning and unassigning a Work Item SHALL require the same permission as modifying a Work Item: users with the `owner` or `member` role in the project, and platform administrators (FR-ACC-004, BR-ACC-003). IF a user with the `viewer` role, or a user who holds no role in the project, requests an assignment or an unassignment, THEN the system SHALL refuse it for lack of permission (FR-ACC-024) and SHALL change nothing.
- FR-WI-030: Only a user who holds the `owner` or `member` role in the project at the moment of the request SHALL be assignable. IF a request would assign a Work Item to a user who holds the `viewer` role in the project, who holds no role in it, or who is deactivated, THEN the system SHALL refuse it and SHALL change nothing, and the refusal SHALL state that only a user who holds the `owner` or `member` role in the project can be assigned and name the user `id` of the user given (FR-PLT-010). A deactivated user holds no role (FR-IDN-012); a platform administrator who holds no role in the project is not assignable in it.
- FR-WI-031: IF a request would assign a Work Item to a user `id` that is the user `id` of no user profile (FR-IDN-025), THEN the system SHALL refuse it as not found and SHALL change nothing, and the refusal SHALL state that no user has that user `id` and name the user `id` given (FR-PLT-010), as FR-ACC-023 states for a membership operation. The CLI SHALL report it as a not-found failure (FR-CLI-013).
- FR-WI-032: FR-WI-030 and FR-WI-031 SHALL apply only when the requesting user may assign the Work Item (FR-WI-029); otherwise the request SHALL be refused for lack of permission (FR-ACC-024), whether or not the user designated is assignable or exists, as FR-ACC-023 and FR-CLI-018 state for membership operations.
- FR-WI-033: WHEN the assignee of a Work Item is removed from the project, has their role changed to `viewer`, or is deactivated, the system SHALL keep the Work Item's `assignee` unchanged, and SHALL show the Work Item as assigned to that user until a user changes or clears its `assignee`.
- FR-WI-034: Assigning a Work Item to the user who is already its assignee SHALL be subject to FR-WI-030 like any other assignment: IF that user no longer holds the `owner` or `member` role in the project, or is deactivated, THEN the request SHALL be refused under FR-WI-030. WHERE that user still holds the `owner` or `member` role in the project, the system SHALL accept the request, SHALL change nothing and SHALL append no audit entry. Unassigning SHALL be allowed whatever the role or the state of the current assignee. WHEN a Work Item that has no assignee is unassigned, the system SHALL accept the request, SHALL change nothing and SHALL append no audit entry. The acceptance of the two requests that change nothing was decided by the user on 2026-12-09 (OQ-121.b, OQ-121.c); refusing them was considered and rejected.
- FR-WI-035: The system SHALL allow a Work Item of every kind to be assigned and unassigned at any moment: whether it is open or closed, and whether or not it is assigned to a closed Sprint or to a released Release. The freezing of the assignments and fields of a closed Sprint (FR-SPR-020, FR-SPR-022) and of a released Release (FR-REL-015, FR-REL-019) SHALL NOT apply to a Work Item's `assignee`.
- FR-WI-038: The system SHALL allow a Work Item to be created with an `assignee`. The assignee given SHALL be subject to the rules of an assignment: the permission to create the Work Item (FR-WI-029), FR-WI-030, FR-WI-031 and FR-WI-032. IF the assignee given cannot be assigned under FR-WI-030 or FR-WI-031, THEN the system SHALL refuse the creation, SHALL create nothing and SHALL append no audit entry, with the refusal that FR-WI-030 or FR-WI-031 states. Through the WEB API and the CLI, a creation that gives the assignee SHALL accept the user `id` or the user's `email`, as FR-CLI-018 to FR-CLI-020 state. The creation SHALL append one `create` entry, which carries no `changes`, as for every other field given at creation (FR-AUD-017); it SHALL NOT append a `modify` entry for the `assignee`. Decided by the user on 2026-12-09 (OQ-121.f); allowing the `assignee` to be set only after creation was considered and rejected.
- FR-WI-036: WHEN the `assignee` of a Work Item changes, the system SHALL append a `modify` entry with `entity` `workitem` to the project's audit log whose `changes` list `assignee` with its previous and its new value, each a user `id` or absent (FR-AUD-017, FR-AUD-018).
- FR-WI-037: The system SHALL show the assignee of a Work Item, or that it has none, on the Work Item's item page (FR-PRJ-013) and in the response that reads a single Work Item through the WEB API or the CLI, in the Work Item list (FR-VIEW-002) and on the Work Item's cards on Kanban boards (FR-KBN-040). The assignee SHALL be designated by the user `id` (FR-IDN-026) and shown by the name to display (FR-IDN-021, FR-IDN-030, FR-IDN-031), including when the assignee no longer holds a role in the project or is deactivated (FR-WI-033).

### Tags at creation

Decided on 2026-12-10 by the user's directive of that date, so that a Work Item created from a board column gets the column's tag in the same operation (OQ-135; FR-KBN-042). Applying a named tag once only was taken under that directive as the option closest to GitLab (OQ-146).

- FR-WI-039: The system SHALL allow a Work Item to be created with one or more tags, through the WEBSITE, the WEB API and the CLI, in one operation: either the Work Item is created with every tag given, or nothing is created. The creation SHALL require both the permission to create a Work Item and the permission to apply tags (FR-ACC-004, FR-TAG-011). IF a tag given does not exist in the project, THEN the system SHALL refuse the creation as not found, SHALL create nothing and SHALL append no audit entry, and the refusal SHALL name the tag given (FR-PLT-010); through the WEB API and the CLI, a tag is designated as FR-TAG-021 states, and in the CLI a written form that matches no tag also follows FR-CLI-015. A tag named more than once in the request SHALL be applied once. IF the request names two different tags with the same `name`, THEN the system SHALL refuse the creation under FR-TAG-017, SHALL create nothing and SHALL append no audit entry; coordinator default (OQ-227). The creation SHALL append one `create` entry, which carries no `changes` (FR-AUD-017), as FR-WI-038 states for the `assignee`.

### Deletion

- FR-WI-020: The system SHALL allow a Work Item to be deleted, except as FR-WI-024 states.
- FR-WI-024: IF a request would delete a Work Item assigned to a closed Sprint or to a released Release, THEN the system SHALL refuse it. The refusal SHALL state this rule and name the `id` of the closed Sprint, the `id` of the released Release, or both when both apply (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-WI-021: WHEN a Work Item is deleted, the system SHALL, in the same operation:
  - clear the `parent` field of each of its children, which become parentless;
  - delete its comments;
  - remove every blocking link in which it takes part, whether as the blocking Issue or as the blocked Work Item;
  - remove its tag assignments.

  The deleted Work Item's `assignee` is deleted with it; the assigned user is not changed. Decided by the user on 2026-12-09.

## Business Rules

### Type definitions

- BR-WI-001: An **Epic** is a large business initiative that cannot be delivered within a single iteration (Sprint). It is too big to be estimated accurately and must be broken down into smaller parts. Epics and Features are strategic planning types: they group large volumes of work and align development with business goals.
- BR-WI-002: A **Feature** is a software component that delivers clear value to the end user and usually fits within a single release cycle (Release).
- BR-WI-003: A **User Story** describes a user need from that user's point of view: who needs it, what they need, and why. It is the basic unit of value in agile development.
- BR-WI-004: A **Task** is the technical breakdown of a User Story, Defect, Refactoring or Spike. It represents the actual work that developers, testers or designers need to do.
- BR-WI-005: A **Defect** (error or bug) is a problem or failure in the software that causes it to behave differently from what is expected. It requires either immediate or planned correction.
- BR-WI-006: A **Refactoring** (technical debt) is internal work to improve code quality, performance or architecture without changing the behaviour visible to the user. It prevents the system from becoming slow or hard to maintain.
- BR-WI-007: A **Spike** (investigation) is research or the creation of a prototype, used when the team does not know how to implement something and must investigate before it can estimate the real work.
- BR-WI-008: An **Issue** is a Work Item that blocks the progress of the team's work.

### Hierarchy

- BR-WI-009: An Epic is composed of several Features.
- BR-WI-010: A Feature is composed of several User Stories.
- BR-WI-011: A User Story is decomposed into multiple Tasks.
- BR-WI-012: A Defect, a Refactoring and a Spike can each be decomposed into multiple Tasks.
- BR-WI-013: An Issue is not part of the hierarchy and is not decomposed into Tasks.
- BR-WI-019: BR-WI-009 to BR-WI-012 describe the intended decomposition and set no minimum. A Work Item may have any number of children, including none.
- BR-WI-014: The allowed parent and child combinations are exactly these; no other combination is allowed:

  | Parent `kind` | Child `kind` |
  |---------------|--------------|
  | `epic` | `feature` |
  | `feature` | `userstory` |
  | `userstory` | `task` |
  | `defect` | `task` |
  | `refactoring` | `task` |
  | `spike` | `task` |

- BR-WI-015: A Work Item has at most one parent. The hierarchy is a strict tree.
- BR-WI-016: An Epic and an Issue never have a parent. As a consequence of BR-WI-014, a Defect, a Refactoring and a Spike never have a parent either. A Feature, a User Story and a Task may have a parent or be parentless.
- BR-WI-017: Because a Feature, a User Story and a Task may be parentless (BR-WI-016), the children of a deleted Work Item remain valid after FR-WI-021 clears their `parent`.
- BR-WI-018: Sprint and Release assignments are independent of the hierarchy. For example, a Task may be in a different Sprint or Release from its User Story.

The resulting hierarchy:

```
Epic
└── Feature
    └── User Story
        └── Task

Defect | Refactoring | Spike
└── Task

Issue ──blocks──▶ Epic, Feature, User Story, Defect, Refactoring, Spike, Task, Issue
```

## Inputs / Outputs

Base data structure, shared by every Work Item:

| Field | Description | Required |
|-------|-------------|----------|
| `id` | Automatic, increasing numeric identifier; never reused; may have gaps; unique across all Work Items of a project, whatever their type. | Yes (automatic) |
| `kind` | Work Item type: `epic`, `feature`, `userstory`, `task`, `defect`, `refactoring`, `spike` or `issue`. Cannot be changed after creation. | Yes |
| `title` | Title that identifies the Work Item. | Yes |
| `desc` | Description of the work the Work Item is meant to address. | Yes |
| `parent` | `id` of the parent Work Item (BR-WI-014 to BR-WI-016). | No |
| `planstart` | Planned start date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). | No |
| `planend` | Planned end date: calendar date, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). | No |
| `starteddt` | Start date-time, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)), with millisecond precision (FR-WI-026); entered by the user. | No |
| `closeddt` | Date-time of the close operation, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)), with millisecond precision (FR-WI-026); set by the system. Empty while open; cleared on reopen. | Set by the system on close |
| `sprint` | `id` of the Sprint the Work Item is assigned to ([sprints.md](sprints.md)). | No |
| `release` | `id` of the Release the Work Item is assigned to ([releases.md](releases.md)). | No |
| `assignee` | User `id` (FR-IDN-025) of the user responsible for the Work Item; at most one (FR-WI-027 to FR-WI-038). | No |

## Dependencies

- Closing, reopening and the constraints on closed Work Items: [closing-rules.md](closing-rules.md).
- Classification: [tags.md](tags.md). Work log: [comments.md](comments.md).
- Iterations and delivery: [sprints.md](sprints.md), [releases.md](releases.md).
- Presentation: [project-views.md](project-views.md), in particular the item page, which shows all the information of a Work Item ([Work Item page](project-views.md#work-item-page), FR-VIEW-065 to FR-VIEW-089), and [kanban-boards.md](kanban-boards.md).
- Assignee: roles and permissions in [actors-and-roles.md](actors-and-roles.md), user `id` and deactivation in [users-and-identity.md](users-and-identity.md), audit entries in [audit-log.md](audit-log.md), the CLI user argument in [cli.md](cli.md#arguments-that-designate-a-user), the `assignee` token of the filter in [project-views.md](project-views.md#work-item-filter) (FR-VIEW-035 to FR-VIEW-040).

## Glossary References

[Work Item](glossary.md#work-item-wi), [Child](glossary.md#child), [Blocking](glossary.md#blocking), [Sprint](glossary.md#sprint), [Release](glossary.md#release), [Assignee](glossary.md#assignee), [Deactivated user](glossary.md#deactivated-user), [Role](glossary.md#role).

## Acceptance Criteria

- Given a Work Item of kind `task`, when a user tries to change its `kind` to `defect`, then the request is refused.
- Given an open Epic, when a user creates a Task with that Epic as parent, then the request is refused (BR-WI-014).
- Given a Defect, when a user tries to set a Feature as its parent, then the request is refused (BR-WI-016).
- Given an open Epic, when a user creates a Task with that Epic as parent, then the refusal names the child `kind` `task` and the allowed parent kinds `userstory`, `defect`, `refactoring` and `spike`; given a Defect, when a user sets a parent on it, then the refusal states that a `defect` allows no parent (FR-WI-016).
- Given a parentless open Task and an open User Story, when a user sets the User Story as the Task's parent, then the change is accepted.
- Given Issue A blocking Issue B, when a user adds a link by which B blocks A, then the request is refused.
- Given the item page of Task #20 and open Issue #54 titled `Broken build`, when a `member` chooses `Add` in the blocking links, searches for `broken`, chooses #54 and confirms, then #54 blocks #20 (FR-WI-040).
- Given Issue A, when a user adds a link by which A blocks A, then the request is refused.
- Given a User Story with two Tasks, three comments, one tag and one blocking Issue, when the User Story is deleted, then the Tasks become parentless, the comments are deleted, and the tag assignment and the blocking link are removed.
- Given a Work Item with `planstart` later than `planend`, when it is saved, then it is accepted.
- Given an open Task, when an AI agent sets its `starteddt` to 2026-12-07 09:00:00.250 UTC through the CLI, then reading the Task returns that `starteddt` with its 250 milliseconds (FR-WI-026).
- Given a value of `starteddt` that the WEB API accepts, when an AI agent gives the same value through the CLI, then it is accepted and the same date-time is stored (FR-WI-012).
- Given a closed Task assigned to a closed Sprint, when a user deletes it, then the request is refused.
- Given a closed Task #30 assigned to the closed Sprint with `id` 2 and to the unreleased Release with `id` 5, when a user deletes #30, then the refusal states the rule of FR-WI-024 and names Sprint `id` 2 and no Release; given a closed Task #31 assigned to the closed Sprint with `id` 2 and to the released Release with `id` 4, when a user deletes #31, then the refusal names Sprint `id` 2 and Release `id` 4 (FR-WI-024).
- Given an Epic with no Features that is not blocked by an open Issue, when a user closes it, then it is closed.
- Given a User Story #4 whose only open Task is #6, when an AI agent closes #6 at 2026-12-07 10:15:30.120 UTC and then closes #4 at 2026-12-07 10:15:30.480 UTC, then the WEB API and the CLI return `closeddt` `2026-12-07T10:15:30.120Z` for #6 and `2026-12-07T10:15:30.480Z` for #4, so that #4's `closeddt` is later than #6's, and the audit entries of the two closes carry `createddt` values in the same order (FR-WI-026, FR-AUD-020). The textual form of the values is illustrative; the format is left to the technical specification.
- Given an open Task #20 with no assignee and a user with user `id` 7 who holds the `member` role in the project, when a `member` assigns #20 to user `id` 7 through the WEBSITE, then the `assignee` of #20 is 7 (FR-WI-027, FR-WI-028).
- Given Task #20 assigned to user `id` 7 and a user with user `id` 8 who holds the `owner` role in the project, when a `member` assigns #20 to user `id` 8 through the WEB API, then the `assignee` of #20 is 8 and user `id` 7 is no longer its assignee (FR-WI-028).
- Given Task #20 assigned to user `id` 7, when a `member` unassigns #20 through the CLI, then #20 has no assignee (FR-WI-028).
- Given Task #20 with no assignee and a user with user `id` 7 who holds the `member` role, when a user with the `viewer` role assigns #20 to user `id` 7, then the request is refused for lack of permission, the refusal names the role `viewer` and the least role `member` (FR-ACC-024), and #20 has no assignee; when that `viewer` unassigns a Work Item that has an assignee, then the request is refused in the same way and the assignee is unchanged (FR-WI-029).
- Given Task #20 with no assignee, a user with user `id` 9 who holds the `viewer` role in the project, a user with user `id` 10 who holds no role in it, and a deactivated user with user `id` 11, when a `member` assigns #20 to user `id` 9, to user `id` 10 or to user `id` 11, then each request is refused, the refusal states that only a user who holds the `owner` or `member` role in the project can be assigned and names the user `id` given, and #20 has no assignee (FR-WI-030).
- Given Task #20 and no user profile with user `id` 35, when a `member` assigns #20 to user `id` 35, then the request is refused as not found, the refusal states that no user has user `id` 35, and #20 is unchanged; when a `viewer` makes the same request, then it is refused for lack of permission (FR-WI-031, FR-WI-032).
- Given a closed Task #21 assigned to the closed Sprint with `id` 2 and to the released Release with `id` 4, and a user with user `id` 7 who holds the `member` role, when a `member` assigns #21 to user `id` 7 and later unassigns it, then both requests are accepted, #21 stays closed and keeps its `sprint` and `release` (FR-WI-035).
- Given an open Epic #1 and an open Issue #2, when a `member` assigns each to a user who holds the `member` role, then both requests are accepted (FR-WI-035).
- Given Task #20 assigned to user `id` 7, who holds the `member` role, when an `owner` changes user `id` 7's role to `viewer`, or removes user `id` 7 from the project, or a platform administrator deactivates user `id` 7, then the `assignee` of #20 stays 7 and #20 is shown as assigned to that user (FR-WI-033, FR-WI-037).
- Given Task #20 assigned to user `id` 7, who has since been changed to the `viewer` role or deactivated, when a `member` assigns #20 to user `id` 7 again, then the request is refused under FR-WI-030 and the `assignee` of #20 stays 7; when the `member` unassigns #20, then #20 has no assignee (FR-WI-034).
- Given Task #20 assigned to user `id` 7, when a `member` assigns #20 to user `id` 8, who holds the `member` role, then a `modify` entry with `entity` `workitem` and `entityid` 20 is appended whose `changes` list `assignee` only, with previous value 7 and new value 8; when the `member` then unassigns #20, the next `modify` entry lists `assignee` with previous value 8 and an absent new value (FR-WI-036).
- Given Task #20 assigned to user `id` 7, whose `displayname` is `ana`, when a user opens the item page of #20, lists the Work Items, or views a board on which #20 has a card, then each shows `ana` as the assignee of #20; when an AI agent reads #20 through the CLI, then the response designates the assignee by user `id` 7 (FR-WI-037).
- Given Task #20 assigned to user `id` 7, who still holds the `member` role, when a `member` assigns #20 to user `id` 7, then the request is accepted, the `assignee` of #20 stays 7 and no audit entry is appended (FR-WI-034).
- Given Task #20 with no assignee, when a `member` unassigns #20, then the request is accepted, #20 still has no assignee and no audit entry is appended (FR-WI-034).
- Given a user with user `id` 7 who holds the `member` role, when a `member` creates a Task with `assignee` 7, then the Task is created with `assignee` 7, and exactly one entry, a `create` entry with no `changes`, is appended for it (FR-WI-038).
- Given a user with user `id` 9 who holds the `viewer` role and no user profile with user `id` 35, when a `member` creates a Task with `assignee` 9, then the creation is refused under FR-WI-030, naming user `id` 9; with `assignee` 35, it is refused as not found under FR-WI-031; in both cases no Work Item is created and no audit entry is appended (FR-WI-038).
- Given tags `doing` and `frontend` in the project, when a `member` creates a Task with the tags `doing`, `frontend` and `doing`, then the Task is created with exactly the tags `doing` and `frontend`, and exactly one entry, a `create` entry with no `changes`, is appended for it; when a `member` creates a Task with the tags `doing` and `nosuchtag`, then the creation is refused as not found, naming `nosuchtag`, and no Work Item is created; when a `viewer` creates a Task with the tag `doing`, then the request is refused for lack of permission (FR-WI-039).
- Given tags `prioridade`, `prioridade::1-critica` and `prioridade::2-alta` in the project, when a `member` creates a Task with two of them, then the creation is refused, the refusal names those two tags, no Work Item is created and no audit entry is appended; when a `member` creates a Task with `prioridade::1-critica` given twice, then it is created with that tag (FR-WI-039, FR-TAG-017).
- Given Task #20 assigned to user `id` 7, when a `member` deletes #20, then #20 and its `assignee` are deleted and user `id` 7 is not changed (FR-WI-021).
