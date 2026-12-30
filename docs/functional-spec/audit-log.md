---
title: Audit log
status: draft
last-reviewed: 2026-12-30
related: [cli-authentication.md, multi-project.md, actors-and-roles.md, work-items.md, sprints.md, releases.md, kanban-boards.md, overview.md, project-views.md, tags.md, users-and-identity.md, cli.md]
---

# Audit log

## Overview

The audit log records which state changes users make, through the WEBSITE or the CLI. Each project has one audit log; the central `planner` database has another, with the same structure, for platform-level operations.

## Functional Requirements

- FR-AUD-001: Each project SHALL have an audit log, stored as a table in the project's database.
- FR-AUD-002: WHEN a user performs an operation that creates, modifies or deletes state in a project, through the WEBSITE or the CLI, the system SHALL append an entry to that project's audit log.
- FR-AUD-003: The system SHALL NOT record read operations in the audit log.
- FR-AUD-005: Each entry SHALL record the `DEVICE-ID` of the request: the CLI's `DEVICE-ID`, or `GUI` for the WEBSITE. The only exception is the entries for tokens, which record the token's `DEVICE-ID` (FR-AUD-016).
- FR-AUD-006: The system SHALL NOT allow audit log entries to be edited or deleted.
- FR-AUD-007: The central `planner` database SHALL have an audit log with the same structure (including `createddt` in UTC), recording every operation that creates, modifies or deletes platform-level data: projects (their creation and deletion, and any other platform-level project data, but not the project description `desc`, which is project data recorded in that project's audit log under FR-AUD-015), users (including deactivation and reactivation), platform administrator status, project roles and tokens. For tokens, only the operations of FR-AUD-016 SHALL be recorded.
- FR-AUD-008: The system SHALL derive readable descriptions of entries from their fields (for example `created work item #123`, `modified work item #44`, `created comment #555`). The entity label of a Work Item in these descriptions is `work item`, decided by the user on 2026-12-08.
- FR-AUD-009: The creation, modification and deletion of Sprints and Releases SHALL be recorded, with `entity` `sprint` and `release` respectively.
- FR-AUD-010: A project's audit log SHALL be readable by every user who holds a role in that project (`owner`, `member` or `viewer`) and by platform administrators.
- FR-AUD-011: The central audit log SHALL be readable only by platform administrators.
- FR-AUD-012: A project's audit log SHALL be readable through the WEBSITE and through the CLI. The central audit log SHALL be readable only through the WEBSITE, because platform operations are excluded from the CLI (FR-CLI-006). The list that each interface gives, with its filter, is specified in [Audit log list](#audit-log-list).
- FR-AUD-022: On the WEBSITE, the item page of a Work Item SHALL show the entries of the project's audit log with `entity` `workitem` whose `entityid` is that Work Item, as the history of its changes ([project-views.md](project-views.md#activity), FR-VIEW-079 to FR-VIEW-088). They SHALL be readable there by the users who may read the project's audit log (FR-AUD-010), and by no other. Reading them SHALL NOT be recorded (FR-AUD-003). The words of the history are those of FR-VIEW-085 and FR-VIEW-086; the history SHALL change neither the descriptions of FR-AUD-008 nor the page of the project audit log, which is specified in [Audit log list](#audit-log-list). This requirement SHALL apply to the WEBSITE only and SHALL change neither the WEB API nor the CLI. That the page includes the history was decided by the user on 2026-12-27 (OQ-203); the rest is a coordinator default (OQ-211, OQ-214).
- FR-AUD-014: The system SHALL record one entry for each object that an operation creates, modifies or deletes, including objects affected as a consequence of another object's change. This rule SHALL apply to project audit logs and to the central audit log alike. In particular:
  - deleting a Work Item records a `delete` entry for the Work Item, a `delete` entry for each of its comments, and a `modify` entry for each child whose `parent` is cleared and for each Work Item at the other end of a removed blocking link;
  - deleting a tag records a `delete` entry for the tag, a `modify` entry with `entity` `workitem` for each Work Item it is removed from, and a `modify` entry with `entity` `board` for each board that loses a column;
  - deleting a project records, in the central audit log, a `delete` entry for the project and one entry for each role removed (FR-PRJ-009);
  - deactivating a user records, in the central audit log, a `modify` entry for the user, one entry for each token revoked and one entry for each project role removed (FR-IDN-012);
  - among the changes of the order of a board's cards, only a manual reordering of cards (FR-KBN-015, FR-KBN-043) records a `modify` entry with `entity` `board`; a change of the board configuration, such as a WIP limit (FR-KBN-039), records its own `modify` entry with `entity` `board`; the placement of a card that enters a column, at the bottom of the column (FR-KBN-021) or at the position named by a move (FR-KBN-026), records no entry with `entity` `board`, because the change that caused it is already recorded as a `modify` entry with `entity` `workitem`.
- FR-AUD-015: WHEN a user edits a project's description (`desc`, FR-PRJ-010), the system SHALL append an entry with `entity` `project` to that project's audit log, and SHALL NOT record the edit in the central audit log.
- FR-AUD-016: The central audit log SHALL record, for tokens, exactly: the creation of a token of either kind (FR-AUTH-062) by a login; its revocation by logout; and its revocation by any other means (on the WEBSITE, by a new login on the same device, whoever the replaced token's user is (FR-AUTH-048), by the reuse of a replaced refresh credential, by the reuse of a login code that already completed a login (FR-AUTH-071), or by the deactivation of its user). Each such entry SHALL record the `DEVICE-ID` the token is bound to, whatever the origin of the request. A refresh SHALL NOT be recorded. Decided by the user on 2026-12-04 ([cli-authentication.md](cli-authentication.md)); recording refreshes too, and recording creation and revocation only, were considered and rejected.
- FR-AUD-013: WHEN a project is deleted, the system SHALL record the deletion in the central audit log. The project's own audit log is removed with the project's database ([multi-project.md](multi-project.md)).

### Change details

Decided by the user on 2026-12-07, from friction F7 of the AI-agent runs recorded in [cli-agent-run.md](../benchmarks/cli-agent-run.md): entries such as `modify workitem N` did not say what changed. Recording the names of the changed fields only, and recording previous and new values of every field including long texts, were considered and rejected.

- FR-AUD-017: Every entry with `action` `modify`, in every project audit log and in the central audit log, SHALL list, in its `changes`, each field of the affected object that the operation changed, and SHALL NOT list a field that the operation did not change. This SHALL apply equally to the entries recorded for objects affected as a consequence of another object's change (FR-AUD-014). Entries with `action` `create` or `delete` carry no `changes`.
- FR-AUD-018: For each field listed in `changes` that is not a long-text field (FR-AUD-019), the entry SHALL record the field's previous value and its new value, an absent value being recorded as absent. References to other objects SHALL be recorded as stored, by `id`. This applies in particular to: states (for example Sprint `state`, a Work Item's `closeddt` on close and reopen, a user's deactivation and reactivation, platform administrator status); dates and date-times; a Work Item's `sprint`, `release`, `parent` and `assignee` (FR-WI-036), the `assignee` being recorded by user `id`; a Work Item's tags, recorded as the previous and the new set of its tags, in one entry also WHERE applying a tag removes another with the same `name` (FR-TAG-016 in [tags.md](tags.md)); the board column of a moved card (FR-AUD-021); `kind`; `title`; roles; names (for example the `name` of a Sprint, Release, tag, board, project or user, and a user's `displayname`); and every other field that is not a long-text field, such as a tag's `value` and `color`, a board's columns, a Work Item's blocking links and a user's `email`.
- FR-AUD-019: The long-text fields are exactly: a Work Item's `desc`, a Release's `desc`, a project's `desc`, a tag's `desc`, a comment's `text`, a Sprint's `goal`, a user's `photo`, and the card order of a board column (FR-KBN-015). For a long-text field listed in `changes`, the entry SHALL record the field's name only, and SHALL NOT record its previous or its new value; for the card order of a column, it SHALL also name the column. Decided by the user on 2026-12-07 (OQ-114): limiting the long-text fields to the descriptions, comment `text` and Sprint `goal`, so that a user's `photo` and the card order of a column would record previous and new values, was considered and rejected.
- FR-AUD-020: The system SHALL record and return the `createddt` of every entry, in every project audit log and in the central audit log, with millisecond precision (FR-PLT-009).
- FR-AUD-021: WHEN a card is moved on a Kanban board (FR-KBN-007), the `modify` entry with `entity` `workitem` of the move SHALL list, in addition to the fields of the Work Item that the move changed (its tags and, on a close or reopen, its `closeddt`), the board column of the card, with the board, the source column as previous value and the target column as new value. Decided by the user on 2026-12-07 (OQ-114): recording only the changed tags and `closeddt`, the column being derivable from the tags, was considered and rejected.

### Audit log list

Directed by the user on 2026-12-30 with the lists of projects and of users (OQ-293). Every point of this subsection and of BR-AUD-003 beyond that directive is a coordinator default, for the user to confirm (OQ-294 to OQ-296, OQ-300, OQ-302). Who can read each audit log does not change (FR-AUD-010 to FR-AUD-012), nor does what an entry records.

- FR-AUD-023: The list of the entries of an audit log SHALL be filterable by the filter of BR-AUD-003: that of a project's audit log on the WEBSITE, in the WEB API and in the CLI, and that of the central audit log on the WEBSITE only (FR-AUD-012). It SHALL be a paged list (FR-PLT-023) ordered by the `id` of the entries, ascending (`asc`), which is the order WHERE none is given, on every interface, or descending (`desc`). Its total SHALL count the entries that satisfy the filter (FR-PLT-025). In the WEB API and in the address of the WEBSITE, the filter SHALL be carried by the parameters `action` and `search`, in the [address form](project-views.md#address-form) of the Work Item list.
- FR-AUD-024: FR-SPR-039 SHALL apply to the refusals of the list, with the field `action` in the place of `state`: they name the value refused and state the values `create`, `modify` and `delete`. For a project's audit log, the refusal SHALL be the same on the WEBSITE, in the WEB API and in the CLI (FR-PLT-034).
- FR-AUD-025: On the WEBSITE, FR-SPR-040 to FR-SPR-044 and FR-SPR-048 SHALL apply to the page of a project's audit log and to that of the central audit log, with the entry in the place of the Sprint and the `action` in the place of the `state`, and with these differences:
  - the heading is `Audit log` for a project and `Central audit log` for the central one, and the page has no control that creates;
  - the selector offers `Created`, `Modified`, `Deleted` and `All`, in this order, for the `action` `create`, `modify` and `delete` and for no `action`; the number of `All` is the sum of the other three; and the filter bar offers `action` as its only field, with the values `create`, `modify` and `delete`;
  - the order control shows `Newest first` (`order=desc`) or `Oldest first` (`order=asc`), by the `id` of the entries;
  - the entry `Audit log` of the project's navigation, that of the administration navigation and that of the administration menu in the header (FR-PLT-041) SHALL each open the log at an address that carries `order=desc` and no filter, that is, with every entry, the newest first. An address that carries no order still shows the oldest first (FR-AUD-023);
  - the messages of an empty list are `No entries yet` and `No entries match this filter`, the second with the control `Clear filter`.
- FR-AUD-026: Each row SHALL show its entry as follows:
  - on the first line, an icon that differs for each `action`, hidden from assistive technology, and the description of FR-AUD-008, unchanged, whose first word, `created`, `modified` or `deleted`, tells the `action` in text, so that neither the colour nor the icon is the only information;
  - on the second line, the `createddt` in the format of FR-PLT-008; the name to display of the user who performed the operation (FR-IDN-021, FR-IDN-030), whole, never cut; and `Device` followed by the `deviceid`, whole;
  - below them, WHERE the entry has `changes`, one line for each field changed, in the order in which the entry holds them (FR-AUD-017 to FR-AUD-019, FR-AUD-021): the name of the field with its previous and its new value, an absent value reading `none`; or, for a long-text field, its name followed by `changed`. Assistive technology SHALL be told which value is the previous one and which the new one. A colour SHALL be shown as a swatch with its value `#RRGGBB` in text. For the card order of a column, the line names the column.

  WHERE the changes of an entry take more than six lines, the row SHALL show the first six and a control `Full changes`, which shows them all and whose accessible name states the object of the entry.
- FR-AUD-027: The rows SHALL offer no action and no link: the objects that they name may no longer exist, and entries cannot be changed (FR-AUD-006). Choosing a row, with any button or key held, and pressing the Enter key WHILE it has the focus SHALL do nothing, for every user. The other rules of FR-SPR-047 SHALL apply to the rows: selecting text, reaching each row with the keyboard, the arrow keys, and the Enter key on a control of a row, such as `Full changes`.
- FR-AUD-028: WHEN the user comes back to the page with the Back or the Forward control of the browser, the rows and the numbers SHALL show the current data, as FR-SPR-050 states. Every user who may read the log (FR-AUD-010, FR-AUD-011) SHALL see the same rows, numbers, filter and order. Reading, filtering and paging the list SHALL NOT be recorded (FR-AUD-003).
- FR-AUD-029: FR-AUD-025 to FR-AUD-028 SHALL apply to the WEBSITE only; the list of a project's audit log, its filter and its order (FR-AUD-023, FR-AUD-024, BR-AUD-003) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-029).

### Deprecated requirements

- FR-AUD-004 (DEPRECATED 2026-12-07): Superseded by FR-AUD-017, FR-AUD-018 and FR-AUD-019. It required that the audit log store no changed data, no before or after values, and record only which change was made.

## Business Rules

- BR-AUD-001: The audit log is append-only. The sole exception is the deletion of a project, which removes that project's audit log with its database (FR-AUD-013).
- BR-AUD-002: The audit log is the only place where the `DEVICE-ID` is stored. See [cli-authentication.md](cli-authentication.md#device-id).
- BR-AUD-003: The list of the entries of an audit log has one filter, with the same meaning for a project's audit log and for the central one and, for the former, on the WEBSITE, in the WEB API and in the CLI. It has two criteria, both optional: `action`, which is `create`, `modify` or `delete`, in exactly this letter case; and one free text, `search`, trimmed (FR-PLT-006) and treated as absent when empty, with no minimum length:
  - `#` followed only by the digits `0` to `9` selects the entries whose `entityid` is that number, whatever their `entity`: `#44` selects those of Work Item #44, of comment #44 and of Sprint #44 alike;
  - any other text selects the entries of the users whose present name to display (FR-IDN-021) contains it, ignoring differences of letter case and of accents or other diacritics, as FR-ACC-020 does. These are the users who performed the operations, those deactivated or without a role in the project included. A text that matches no user gives no entry and is not refused.

  The `email` of a user is not searched, because the list does not show it and a reader of a project's audit log could otherwise test the `email` of a person who is not a member of the project. A user with neither a `displayname` nor a `name` has no name to display to search (FR-IDN-031), so the free text cannot select their entries. The descriptions, the values in `changes`, the `deviceid` and the date-times are not searched. WHERE both criteria are given, an entry is in the list only when it satisfies both. WHERE none is given, the list holds every entry. Coordinator default (OQ-295).

## Inputs / Outputs

| Field | Description |
|-------|-------------|
| `id` | Automatic, increasing numeric identifier; never reused; may have gaps. |
| `createddt` | Date-time of the operation, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)), with millisecond precision (FR-AUD-020); set by the system. |
| `user` | User who performed the operation, designated by the user `id` ([FR-IDN-026](users-and-identity.md#user-profile)). |
| `deviceid` | `DEVICE-ID` the request came from (`GUI` for the WEBSITE). |
| `action` | `create`, `modify` or `delete`. |
| `entity` | Type of object affected (for example `workitem`, `comment`, `tag`, `board`, `sprint`, `release`, `project`). |
| `entityid` | `id` of the object affected. |
| `changes` | For an entry with `action` `modify`, the fields the operation changed: for each, its name and, except for a long-text field, its previous and its new value (FR-AUD-017 to FR-AUD-019, FR-AUD-021). Absent from `create` and `delete` entries. |

## Acceptance Criteria

- Given a user reading a Work Item, then no audit entry is written.
- Given a user modifying Work Item #44 through the WEBSITE, then an entry with `action` `modify`, `entity` `workitem`, `entityid` 44 and `deviceid` `GUI` is appended.
- Given a Work Item with two comments, when it is deleted, then three `delete` entries are appended: one for the Work Item and one for each comment.
- Given a project with two roles referring to it, when an administrator deletes it, then three entries are appended to the central audit log: one for the project and one for each role.
- Given a user with two tokens and roles in two projects, when an administrator deactivates the user, then five entries are appended to the central audit log: one for the user, one for each token and one for each role.
- Given a CLI with `DEVICE-ID` `A`, when its user logs in, the CLI refreshes its token three times and the user then revokes the token on the WEBSITE, then exactly two entries are appended to the central audit log, one for the creation of the token and one for its revocation, both with `deviceid` `A`, and no entry is appended for the refreshes.
- Given a CLI with `DEVICE-ID` `A` holding an active token, when its user runs `planner auth logout`, then an entry for the revocation of the token, with `deviceid` `A`, is appended to the central audit log.
- Given a project, when an `owner` edits its `desc`, then an entry with `action` `modify` and `entity` `project` is appended to that project's audit log, and no entry is appended to the central audit log.
- Given a planned Sprint #2, when a `member` activates it, then a `modify` entry with `entity` `sprint` and `entityid` 2 is appended whose `changes` list `state` only, with previous value `planned` and new value `active` (FR-AUD-017, FR-AUD-018).
- Given an open Task #44 with no `sprint`, when a `member` closes it, then the `modify` entry for #44 lists `closeddt` with an absent previous value and the close date-time as new value; when the `member` then assigns #44 to Sprint #2, the next `modify` entry lists `sprint` only, with an absent previous value and new value 2 (FR-AUD-018).
- Given Task #20 with no assignee, when a `member` assigns it to user `id` 7, then the `modify` entry for #20 lists `assignee` only, with an absent previous value and new value 7 (FR-AUD-018, FR-WI-036).
- Given a Work Item #44, when a `member` edits its `desc`, then the `modify` entry for #44 lists `desc` by name only, with neither the previous nor the new text (FR-AUD-019).
- Given a Work Item #44 whose `title` and `desc` a `member` edits in one operation, then the `modify` entry lists `title` with its previous and new value and `desc` by name only, and lists no other field (FR-AUD-017 to FR-AUD-019).
- Given a comment #555, when its author edits its `text`, then the `modify` entry with `entity` `comment` lists `text` by name only (FR-AUD-019).
- Given a board with columns defined by the tags `doing` and `review` and an open Work Item #3 tagged `doing`, when a `member` moves its card from `doing` to `review`, then the `modify` entry for #3 lists its tags, with previous set `doing` and new set `review`, and its board column, naming the board, with previous value `doing` and new value `review` (FR-AUD-021).
- Given a Work Item #44 tagged `prioridade::1-critica`, when a `member` applies `prioridade::2-alta`, then exactly one `modify` entry is appended for #44, which lists its tags, with previous set `prioridade::1-critica` and new set `prioridade::2-alta` (FR-AUD-018, FR-TAG-016).
- Given an active user, when an administrator deactivates the user, then the `modify` entry for the user in the central audit log lists the user's deactivation, with previous value active and new value deactivated (FR-AUD-014, FR-AUD-018).
- Given an existing audit entry, when any user tries to edit or delete it, then the request is refused.
- Given a user with the `viewer` role, when they read the project audit log, then it is shown.
- Given a Work Item #44 with a `create` entry and two `modify` entries, and a comment on it with a `create` entry, when a `viewer` opens the item page of #44, then its history shows the three entries of #44 and not that of the comment, and no audit entry is written (FR-AUD-022, FR-AUD-003).
- Given a user who is not an administrator, when they try to read the central audit log, then the request is refused.

Audit log list:

- Given a project audit log with entry 1, `create` of Work Item #44 by `ana`; entry 2, `modify` of Work Item #44 by `José Ribeiro`; entry 3, `create` of Sprint #44 by `ana`; and entry 4, `delete` of comment #5 by `José Ribeiro`, when a user lists it with the `action` `modify` through the WEBSITE, the WEB API or the CLI, then each gives entry 2 only and the total 1; with the free text `#44`, entries 1, 2 and 3; with `JOSE`, entries 2 and 4; with ` ana ` and the `action` `create`, entries 1 and 3; with `#99`, `xyz`, `title` or an `email`, no entry and the total 0, and no refusal; with no filter and no order, the four, the lowest `id` first (BR-AUD-003, FR-AUD-023).
- Given an entry by a user who has since been deactivated, or who no longer holds a role in the project, when a `viewer` searches the log for that user's name to display, then the list holds the entry (BR-AUD-003).
- Given a project, when a user lists its audit log with the `action` `Create`, `created` or an empty one, through the WEBSITE, the WEB API or the CLI, then each request is refused, and the refusal names `action` and the value given and states `create`, `modify` and `delete`; when the request gives two free texts or the field `entity`, then it is refused in the same way on the three (FR-AUD-024).
- Given a user who holds no role in a project, when they list its audit log with an `action` that is not valid, then the request is refused for lack of permission, as it is with no filter (FR-AUD-010, FR-PLT-034).
- Given the same four entries, when a user chooses `Audit log` in the project's navigation, then the address carries `order=desc` and no filter, entries 4, 3, 2 and 1 are shown in this order, the order control reads `Newest first`, and the selector shows `Created` 2, `Modified` 1, `Deleted` 1 and `All` 4, marked as current; when the user then applies the free text `#44`, then it shows `Created` 2, `Modified` 1, `Deleted` 0 and `All` 3 (FR-AUD-025).
- Given a central audit log with the `create` entry of project #5, when an administrator opens it from the administration navigation, then the newest entries come first, and the free text `#5` shows the row `created project #5` with the other entries whose `entityid` is 5 (FR-AUD-025, FR-AUD-026).
- Given an entry of 30 December 2026 at 14:05:10.123 UTC by `ana` through the WEBSITE, which changed the `title` of Work Item #44 from `Login page` to `Sign-in page`, its `desc`, and its `sprint` from none to #2, when a user opens the log, then its row shows `modified work item #44`; `2026-12-30 14:05:10 UTC`, `ana` and `Device GUI`; and three lines, with `title`, `Login page` and `Sign-in page`, with `desc changed`, and with `sprint`, `none` and `#2`; the row of a `create` entry has no such line (FR-AUD-026).
- Given a `modify` entry whose changes take nine lines, when a user opens the log, then its row shows six of them and `Full changes`; when the user chooses that control, then the nine are shown; the row of an entry whose changes take six lines has no such control (FR-AUD-026).
- Given the page, when a user chooses a row, with or without Ctrl held, or presses Enter while it has the focus, then nothing opens; when the user presses Down, then the next row has the focus (FR-AUD-027).
- Given a project audit log with no entry, when a user opens it, then it shows `No entries yet`; given one with entries of which none is a deletion, when the user chooses `Deleted`, then it shows `No entries match this filter` and `Clear filter` (FR-AUD-025).

## Glossary References

[Audit log](glossary.md#audit-log), [`DEVICE-ID`](glossary.md#device-id), [Central database](glossary.md#central-database), [Activity](glossary.md#activity), [Administration pages](glossary.md#administration-pages).
