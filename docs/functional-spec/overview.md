---
title: Overview
status: draft
last-reviewed: 2026-12-10
related: [glossary.md, multi-project.md, cli.md, sprints.md, releases.md, actors-and-roles.md, tags.md, closing-rules.md, kanban-boards.md, work-items.md, project-views.md, users-and-identity.md, cli-authentication.md, comments.md]
---

# Overview

## Overview

planner is a simple platform for software agile management, from planning to release. Its goal is to manage the entire software development lifecycle, drawing inspiration from agile methodologies such as Scrum and Kanban.

The central element is the [Work Item](work-items.md). Work Items are classified with [tags](tags.md), documented through a per-project work log of [comments](comments.md), and presented through [project views](project-views.md) and [Kanban boards](kanban-boards.md). Every state change is recorded in an [audit log](audit-log.md).

## Scope

In scope:

- multiple, isolated projects ([multi-project.md](multi-project.md));
- Work Items of eight types, their hierarchy, blocking and closing rules;
- Sprints and Releases ([sprints.md](sprints.md), [releases.md](releases.md));
- tags, comments, project views (list, Kanban boards, Gantt chart);
- users authenticated through an external Identity Provider, per-project roles and a platform administrator;
- a command-line interface operated primarily by AI agents, authenticated by device-bound tokens;
- audit logs at project and platform level.

Future scope, not required now: the CLI on macOS and Windows ([FR-CLI-007](cli.md#functional-requirements)).

## Functional Requirements

- FR-PLT-001: The system SHALL offer three interfaces: the WEBSITE (GUI), the WEB API and the CLI.
- FR-PLT-002: The WEBSITE SHALL be the graphical user interface of the platform.
- FR-PLT-003: The WEB API SHALL be the application integration interface of the platform. Clients other than the CLI MAY use it under the rules of [cli-authentication.md](cli-authentication.md#other-web-api-clients).
- FR-PLT-004: The CLI SHALL be the client application of the WEB API.

- FR-PLT-005: All date-times SHALL be in UTC. Date-only fields SHALL be interpreted as UTC calendar dates, and "the current date" SHALL be the current UTC date. Persistence in UTC is governed separately by NFR-DATA-001.
- FR-PLT-006: Before validating and storing a text value entered by a user, the system SHALL remove its leading and trailing whitespace, where whitespace is any character with the Unicode `White_Space` property (see [glossary.md](glossary.md#whitespace)). A required text field that is empty after this removal SHALL be treated as missing. An optional text field that is empty after this removal SHALL be treated as absent (cleared) and SHALL NOT be stored as an empty string. Length limits SHALL be counted in Unicode code points on the trimmed value. Values copied from the Identity Provider are exempt (FR-IDN-023).
- FR-PLT-007: The WEBSITE and the CLI SHALL display every date-time in UTC and SHALL mark it as UTC. This is a presentation rule; it does not affect NFR-DATA-001. The WEBSITE formats are set by FR-PLT-008.
- FR-PLT-008: The WEBSITE SHALL display every date-time in the format `YYYY-MM-DD HH:MM:SS UTC`, where `HH` is the hour on the 24-hour clock, and every date-only value in the format `YYYY-MM-DD`. This is a presentation rule; it does not affect NFR-DATA-001.
- FR-PLT-009: The system SHALL record, in UTC (NFR-DATA-001), and the WEB API and the CLI SHALL return, with millisecond precision exactly these date-times: the Work Item state dates `starteddt` and `closeddt` (FR-WI-026), and `createddt` of every project audit log entry and of every central audit log entry (FR-AUD-020). Sprints have no state date-time (their state changes carry no date, FR-SPR-007), and a Release's `releaseddt` is a calendar date (FR-REL-017), so this requirement changes neither. Planning dates (`planstart`, `planend`, Sprint `startdt` and `enddt`, Release `plandt`) are unchanged, and so is every other date-time, for example comment `createddt` and token `issueddt`. The WEBSITE keeps the display format of FR-PLT-008. The scope of this requirement and the WEBSITE format were decided by the user on 2026-12-07 (OQ-114); adding date-times of Sprint activation and close, making `releaseddt` a date-time, and showing milliseconds on the WEBSITE were considered and rejected. Decided by the user on 2026-12-07, from friction F4 of [cli-agent-run.md](../benchmarks/cli-agent-run.md): a Task and its User Story closed in the same second must show their real order. Documenting the audit log order as the only order, and millisecond precision on every date-time, were considered and rejected.
- FR-PLT-010: Every refusal that the WEB API returns, and that the CLI reports, SHALL identify the specific rule or condition that caused it, so that refusals for different reasons are distinguishable. A refusal under a business rule or a uniqueness rule SHALL NOT be described only as a conflict with existing data. For example, the refusals of FR-SPR-021 (deleting a Sprint to which Work Items are assigned), FR-SPR-008 (activating a Sprint while another is active), FR-ACC-025 (adding to a project a user who already holds a role in it) and FR-TAG-007 (creating a tag whose `name` and `value` equal those of another tag) are each identified as such. Where a requirement states that a refusal names data, such as FR-WI-016, FR-WI-024, FR-CLS-001, FR-CLS-002, FR-CLS-003, FR-CLS-005, FR-CLS-006, FR-KBN-013, FR-KBN-025, FR-KBN-030, FR-KBN-031, FR-SPR-008, FR-SPR-009, FR-SPR-020, FR-SPR-021, FR-SPR-027, FR-REL-005, FR-REL-015, FR-REL-016, FR-ACC-023, FR-ACC-024, FR-ACC-025, FR-WI-030, FR-WI-031, FR-WI-039, FR-VIEW-036, FR-VIEW-038, FR-VIEW-044, FR-VIEW-045 and FR-KBN-036, the refusal SHALL carry that data: the identifiers or other data that the requesting user needs to act on the refusal. Decided by the user on 2026-12-08; the data named in FR-CLS-002 for a refused reopen, FR-CLS-003, FR-CLS-006, FR-KBN-025, FR-KBN-031, FR-SPR-008, FR-SPR-009, FR-REL-005, FR-ACC-023, FR-ACC-024, FR-ACC-025, FR-WI-030, FR-WI-031 and the refusal of an `assignee` value of no user in FR-VIEW-045 was decided by the user on 2026-12-09; the data named in FR-WI-039, FR-VIEW-036, FR-VIEW-038, FR-VIEW-044, the other cases of FR-VIEW-045 and FR-KBN-036 was added on 2026-12-10 under the user-approved FR-PLT-010 principle and the user's directive of that date. The data named in FR-CLS-002 for a refused creation, FR-CLS-005, FR-KBN-013, FR-WI-024, FR-SPR-020, FR-SPR-021, FR-REL-015 and FR-REL-016 was added on 2026-12-09 under the user-approved FR-PLT-010 principle; the user did not decide the content of each of these refusals individually.

### WEBSITE forms

FR-PLT-011 to FR-PLT-022 were decided by the user on 2026-12-10.

- FR-PLT-011: Every HTML form of the WEBSITE SHALL offer two actions: a confirm action, which performs the purpose of the form, and a Cancel action. This SHALL apply to every form with no exception, including create forms, edit forms, filter bars, single-action forms, the form that uploads a `photo` (FR-IDN-006), the form that changes a member's role (FR-ACC-009), the form that applies a tag to a Work Item, the form that adds a blocking link to a Work Item (FR-WI-009), the [consent page](glossary.md#consent-page) (FR-AUTH-032) and the form that signs the user out of the WEBSITE.
- FR-PLT-012: The control of the confirm action SHALL be labelled with the verb of the action it performs, for example `Save`, `Create`, `Add`, `Add comment`, `Filter`, `Upload`, `Close`, `Reopen`, `Activate`, `Release`, `Sign out` or `Authorise`. The control of the Cancel action SHALL be labelled `Cancel`. "Confirm action" (the OK action) names the role of the control, not its label.
- FR-PLT-013: The Cancel action SHALL NOT save or change anything and SHALL NOT send any request that changes state. It SHALL discard what the user entered and SHALL restore the view as it was before the form was opened or edited. FR-PLT-014 to FR-PLT-021 state what this means for each kind of form. The only exception is the consent page, where FR-PLT-022 applies.
- FR-PLT-014: WHERE an edit form replaces the read-only view of an item on the page (an inline edit form), the Cancel action SHALL restore the read-only view of that item, unchanged.
- FR-PLT-015: WHERE a create form is opened into a slot of the page by a "New …" control, the Cancel action SHALL close the form and leave the slot empty.
- FR-PLT-016: WHERE an add form is always visible, namely the form that adds a member to a project and the form that adds a blocking link to a Work Item, the Cancel action SHALL clear the input that the user entered.
- FR-PLT-017: On the filter bars of the Work Item list, the Kanban boards and the Gantt chart (FR-VIEW-001), the Cancel action SHALL reset the filter fields to the filter currently applied, which is the filter carried in the page's address (URL), and SHALL send no request. On the filter bar of the Work Item list and the Kanban boards (FR-VIEW-047), this SHALL restore the tokens and the free text that the address carries (FR-VIEW-048); the Cancel action differs from the control that clears the filter, which removes every token and the free text and applies the empty filter. On a board reached through the remembered board, the address carries the remembered filter (FR-KBN-061), so Cancel resets to it.
- FR-PLT-018: The WEBSITE SHALL perform each of the following operations through a confirm step: closing a Work Item; reopening a Work Item; activating a Sprint; closing a Sprint; releasing a Release; granting platform administrator status to a user (FR-ACC-013); reactivating a user (FR-IDN-015); signing out of the WEBSITE; and applying a tag to a Work Item. WHEN the user chooses the control of such an operation, the WEBSITE SHALL open a dialog that holds the control of the operation and the Cancel action, and SHALL perform the operation only when the user chooses the control of the operation in that dialog. The Cancel action SHALL dismiss the dialog without performing the operation. This is the same pattern as the confirmation dialogs of FR-PLT-019.
- FR-PLT-019: The confirmation dialogs that the WEBSITE shows before a Delete, Revoke, Deactivate or Remove operation SHALL keep their Cancel action, which SHALL dismiss the dialog without performing the operation.
- FR-PLT-020: The WEBSITE SHALL NOT submit the form that changes a member's role (FR-ACC-009) when the role selected in it changes. The form SHALL offer `Save` as its confirm action, which saves the role selected, and the Cancel action, which SHALL restore the role last saved.
- FR-PLT-021: The form that uploads a `photo` (FR-IDN-006) SHALL offer `Upload` as its confirm action and the Cancel action. The Cancel action SHALL clear the file chosen.
- FR-PLT-022: On the consent page (FR-AUTH-032), the action that refuses the authorisation SHALL be the Cancel action of the page and SHALL be labelled `Cancel`; it replaces the former label `Refuse`. Its behaviour SHALL be unchanged: it refuses the authorisation request, with the effects of FR-AUTH-035. FR-PLT-013 SHALL NOT apply to it.

## Non-Functional Requirements

- NFR-ARCH-001: The system SHALL follow a client/server architecture. The server is a web application that exposes the WEB API and the WEBSITE; the client is the CLI.
- NFR-ARCH-002: The server and the CLI SHALL be written in Rust.
- NFR-ARCH-003: The WEB API SHALL be a REST interface.
- NFR-ARCH-004: The server SHALL persist its data in MariaDB.
- NFR-DATA-001 (INVIOLABLE): Every date and every date-time MUST be persisted in UTC, regardless of the time zone in which it is presented, with no exception. This applies to every date and date-time field of every entity, present or future, including: Work Item `planstart`, `planend`, `starteddt` and `closeddt`; comment `createddt` and `editeddt`; Sprint `startdt` and `enddt`; Release `plandt` and `releaseddt`; token `issueddt` and `expiresdt`; audit log `createddt` in every project audit log and in the central audit log; and any date or date-time held in user profiles or projects. This requirement holds even if the presentation rules (FR-PLT-007) change.
- NFR-PERF-001: The platform SHALL support at least 500 registered users, at least 100 of them active at the same time, and at least 500 projects.
- NFR-PERF-002: The platform SHALL sustain a peak load of at least 200 requests per second, counting the requests of every client, AI agents included, while NFR-PERF-001 holds. Throughput SHALL be measured at the load: it is the number of requests per second that the load sends within the measurement window, each of which receives a response. A response that arrives just after the measurement window ends still counts for its request. The load is sustained only when, over the measurement window, the measured throughput is at least 200 requests per second and no request of the load is dropped: every request that the load calls for within the measurement window is sent and receives a response (0 % dropped). The load SHALL also run with no error (0 % errors): no request SHALL fail and no response SHALL be a server error. A response that refuses a request is an error, except when the load sends that request on purpose to be refused under the business rules, for example a conflict it provokes deliberately; such an expected refusal is not an error. Before the measurement window, the load MAY send preparation requests that establish the starting state of each simulated user. Preparation requests are outside the measurement window and count toward neither the throughput of this requirement nor the latency of NFR-PERF-003. Any error among the preparation requests, an unexpected refusal included, invalidates the run. The load SHALL have the distribution of NFR-PERF-006. Decided by the user on 2026-12-07.
- NFR-PERF-003: Under the load of NFR-PERF-002, with the users and projects of NFR-PERF-001 and the data volume of NFR-PERF-005, the WEB API SHALL answer every simple operation (NFR-PERF-004) with a 95th-percentile latency below 200 ms. Latency SHALL be measured at the server, from the receipt of a request to the sending of its response, and SHALL exclude network transit to and from the client.
- NFR-PERF-004: A simple operation is any WEB API operation that acts on a single object: reading, creating, modifying, closing, reopening or deleting a single Work Item, comment, tag, Sprint or Release, where that object supports the operation; activating or closing a single Sprint; releasing a single Release; and moving a single card on a Kanban board. List and filter operations are not simple operations; NFR-PERF-003 sets no latency target for them.
- NFR-PERF-005: NFR-PERF-003 SHALL be verified with every project holding 10,000 Work Items, 100,000 comments and 500,000 project audit log entries.
- NFR-PERF-006: The load that verifies NFR-PERF-002 and NFR-PERF-003 SHALL be spread uniformly over the measurement window. The simulated users SHALL NOT act in lockstep: each simulated user SHALL start at a random point of its cycle of operations, so that the mix of operations is uniform over the window. A reproducible random assignment that distributes the simulated users evenly over the steps of the cycle satisfies this requirement: for example, a seeded random permutation of a balanced assignment, in which the numbers of simulated users that start at any two steps differ by at most one. A load in which every simulated user runs the same cycle in step, which produces periodic bursts of writes, does not verify NFR-PERF-002 or NFR-PERF-003. Decided by the user on 2026-12-07.

## Acceptance Criteria

- Given a Work Item closed at 14:05:09 UTC on 30 November 2026, when its `closeddt` is shown on the WEBSITE, then it reads `2026-11-30 14:05:09 UTC`.
- Given a Work Item with `planstart` 1 December 2026, when it is shown on the WEBSITE, then `planstart` reads `2026-12-01`.
- Given a Work Item whose inline edit form is open with a changed `title`, when the user chooses Cancel, then no request that changes state is sent, the Work Item is unchanged, and its read-only view is shown again with the former `title` (FR-PLT-013, FR-PLT-014).
- Given the Work Item list filtered by the Sprint named in the page's address, when the user changes the Sprint field of the filter bar and chooses Cancel, then the field shows the Sprint of the address again and no request is sent (FR-PLT-017).
- Given an open Work Item, when the user chooses `Close`, then a dialog opens with `Close` and `Cancel`; when the user chooses `Cancel`, then the dialog is dismissed and the Work Item remains open (FR-PLT-018).
- Given a member whose saved role is `member`, when an owner selects `viewer` in the role-change form, then nothing is saved; when the owner then chooses Cancel, then the form shows `member` again; when the owner instead chooses `Save`, then the role becomes `viewer` (FR-PLT-020).
- Given a login in progress, when the user chooses `Cancel` on the consent page, then the authorisation is refused with the effects of FR-AUTH-035 (FR-PLT-022).

## Glossary References

[Work Item](glossary.md#work-item-wi), [WEBSITE](glossary.md#website-gui), [WEB API](glossary.md#web-api), [CLI](glossary.md#cli), [AI agent](glossary.md#ai-agent), [Kanban board](glossary.md#kanban-board), [Audit log](glossary.md#audit-log), [Consent page](glossary.md#consent-page), [Sprint](glossary.md#sprint), [Release](glossary.md#release), [Tag](glossary.md#tag), [Comment](glossary.md#comment).

