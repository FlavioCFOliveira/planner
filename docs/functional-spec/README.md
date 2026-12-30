---
title: planner functional specification
status: draft
last-reviewed: 2026-12-30
related: []
---

# planner functional specification

## Overview

This folder is the single source of truth for what planner does: its requirements, business rules, actors, use cases and vocabulary. It states *what* the system does, not *how* it is built. Technical design, architecture decisions and code are out of scope.

The specification was bootstrapped on 2026-11-23 from the functional description then held in the repository's `README.md` and `CLAUDE.md`. Every requirement here traces either to that description or to a decision the user made in answer to the open questions raised during and after the bootstrap (decisions of 2026-11-23 and later, the latest dated 2026-12-30, which directed that the lists of projects, of users and of the audit log take the style of the Work Item list and of the other lists, each adapted to its domain, and occupy the available space completely, that all the lists be coherent in design and usability, that the audit logs can be filtered by dates and show the newest entries first on the WEBSITE, and that the project list page, the board list page and the list of the user's tokens take the same style, their other points being coordinator defaults, of which the user confirmed some on the same date (OQ-293 to OQ-309), and that each project have an administration page on which its data can be updated (OQ-310 to OQ-312); those of 2026-12-29 added to the pagination block of the WEBSITE the control that sets the number of records per page, set that the header of the WEBSITE shows the signed-in user's photo, set that the activity of a Work Item on its item page shows the oldest items first, and gave the Overview page of a project the blocks Totals (four cards with the open, completed and backlog Work Items and the average velocity), My work, Current Sprint, Open Issues and Description, in the place of the Work Item tree, their other points being coordinator defaults, of which the user confirmed on the same date those of the Overview page that OQ-264, OQ-267 and OQ-268 record, and directed that the lists of Sprints and Releases on the WEBSITE take the style of the Work Item list, its search features included, and the whole content area, their other points being coordinator defaults, for the user to confirm (OQ-270 to OQ-278), and directed that the lists of tags and members receive the same changes, adapted to what they are, a tag being created and edited, and a member added and edited, in a modal dialog, the role `viewer` being already chosen when a member is added (OQ-245), the members being ordered alphabetically by name and the tags by `name` and then by `value`, their other points being coordinator defaults, for the user to confirm (OQ-279 to OQ-292); those of 2026-12-28 gave the WEB API and the CLI the bulk edit and the rules of the WEBSITE on bulk assignment and on board configuration, and kept the other differences between the interfaces; those of 2026-12-27 set the pagination of every list, the support of the CLI on macOS, the Work Items shown on the Sprint and Release pages, the column titles and the tags on cards of the WEBSITE board page, the dialogs and concurrent changes of the board configuration on the WEBSITE, the dialog and fields of the form that creates a Work Item from a board column, the tags shown as coloured labels in the board dialogs, the closing of the board drawer by choosing its card again, the content, saving (concurrent saves included), drafts and keyboard use of that drawer, the comment type chosen in advance on the WEBSITE, and that the Work Item list on the WEBSITE takes the whole content area, follows GitLab as well as possible and shows only the main fields in its rows, its other points being coordinator defaults, and that the item page of a Work Item takes the whole content area, includes the history of changes from the audit log, as GitLab does, is easy and intuitive and contains all the information of a Work Item, its other points being coordinator defaults, and that several Work Items can be edited in bulk in the Work Item list on the WEBSITE with the rules of GitLab, the points where planner differs being coordinator defaults, and that a Work Item has at most one tag of each name, whatever the values, the way each operation keeps the rule being coordinator defaults, and that an operation has the same business rules on the WEBSITE, in the WEB API and in the CLI, the points drawn from it being coordinator defaults; those of 2026-12-10 added the confirm and Cancel actions of every WEBSITE form and adapted the Kanban board interface from GitLab issue boards, with the filter shared by the Work Item list and the boards). Remaining gaps are recorded in [open-questions.md](open-questions.md), not resolved.

## Index

| File | Purpose |
|------|---------|
| [overview.md](overview.md) | Product goal, scope, interfaces and technology constraints, the confirm and Cancel actions of every WEBSITE form, paged lists (limit, offset, total, and the WEBSITE pagination block with its page size control), the rule that an operation is the same on every interface, with its exceptions, the dates accepted, the refusal of a change that gives no value for a field that cannot be cleared, the coherence of all the lists of the WEBSITE, and its administration navigation. |
| [glossary.md](glossary.md) | Definitions of every domain term used in the specification. |
| [actors-and-roles.md](actors-and-roles.md) | Actors, per-project roles and the platform administrator, and the member list, with its filter by role and free text and its page and dialogs on the WEBSITE. |
| [users-and-identity.md](users-and-identity.md) | OIDC delegation and the planner user profile, the user's photo in the header of the WEBSITE, and the administration list of users, with its filter by state and free text and its actions. |
| [work-items.md](work-items.md) | Work Item types, base data structure, hierarchy, assignee, tags at creation and Issue blocking. |
| [closing-rules.md](closing-rules.md) | When a Work Item may be closed, and what closing and reopening do. |
| [tags.md](tags.md) | Simple and scoped tags, their fields and uniqueness rules, how a request designates a tag, the rule of one tag of each name on a Work Item, and the tag list, with its filter by type and free text and its page and dialogs on the WEBSITE. |
| [comments.md](comments.md) | The per-project work log: comment fields and comment types, the type chosen in advance on the WEBSITE, and where the WEBSITE shows comments. |
| [sprints.md](sprints.md) | Sprints: fields, states, Work Item assignment and bulk assignment, closing rule, the Work Items and progress shown on the Sprint page, and the Sprint list: its filter by state and free text on every interface and its page on the WEBSITE, whose rules the lists of Releases, tags and members, the administration lists and the audit logs share. |
| [releases.md](releases.md) | Releases: fields, Work Item assignment and bulk assignment, release rule, the Work Items and progress shown on the Release page, and the Release list, with its filter by state and free text and its page on the WEBSITE. |
| [project-views.md](project-views.md) | Work Item list and Gantt chart views; the Work Item list on the WEBSITE (state selector, order, address, rows, drawer, keyboard, empty list, creation in a dialog, bulk edit); the rules of the bulk edit on every interface; the Work Item page on the WEBSITE (layout, header, editing, children, blocking links, and the activity with comments and the history of changes); the filter shared by the Work Item list and the Kanban boards on the WEBSITE, the WEB API and the CLI (tokens, operators, special values, free text, limits, refusals and address form); the Sprint and Release filters of the Gantt chart; and the project Overview page (the totals of the Work Items with the average velocity, the signed-in user's open Work Items, the current Sprint, the open Issues and the project description). |
| [kanban-boards.md](kanban-boards.md) | Boards, columns, the board filter, column counts and WIP limits, card contents, card order and card-move semantics, creating a Work Item from a column, the WEBSITE board page (column titles, the drawer with its content, saving and drafts, collapsed columns, focus mode, column management, configuration dialogs and concurrent changes, keyboard), the board list with its search, its order and its page, the board switcher and the remembered board, and what is deferred from GitLab issue boards. |
| [audit-log.md](audit-log.md) | Project and platform audit logs, the change details of their `modify` entries, the history shown on the Work Item page, and the list of entries, with its filter by action, dates and free text and its page on the WEBSITE. |
| [cli.md](cli.md) | The AI-agent-oriented command-line interface: its machine-readable command description, failure output, the filter options of the lists of Sprints, Releases, tags, members, projects, boards and audit log entries, bulk operations, tag and user arguments, and help content. |
| [cli-authentication.md](cli-authentication.md) | CLI login through the WEBSITE, user-wide login tokens with access and refresh credentials, setup tokens for automation, status, logout and revocation, the page of the user's own tokens on the WEBSITE, and the `DEVICE-ID`. |
| [multi-project.md](multi-project.md) | Multiple projects and the central platform database; the project list, with its search and its page, and on the WEBSITE the current project, the project switcher and the WEBSITE home; and the administration list of projects, with its search and the creation and deletion of a project, and the administration page of a project, on which its description and members are updated. |
| [open-questions.md](open-questions.md) | Unresolved gaps and decisions pending. |

## Conventions

### Requirement language

The key words MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be interpreted as described in RFC 2119 and RFC 8174 when, and only when, they appear in all capitals.

Functional requirements use the EARS patterns: "The system SHALL ..."; "WHEN <event>, the system SHALL ..."; "WHILE <state>, ..."; "IF <condition>, THEN ..."; "WHERE <feature>, ...". Acceptance criteria use Given/When/Then.

### Identifiers

Each requirement, rule, use case and open question has a stable identifier. Identifiers are never renumbered or reused; a withdrawn item keeps its identifier and is marked deprecated.

A deprecated item stays in its file, in a subsection named "Deprecated requirements" at the end of the section that held it, one line per item, in this form: `- <ID> (DEPRECATED <YYYY-MM-DD>): Superseded by <IDs>. It <one sentence stating what the item required>.` Where nothing supersedes the item, `Superseded by <IDs>.` is replaced by `No longer applicable: <reason>.` References elsewhere in the specification point to the superseding items, never to a deprecated one.

| Prefix | Meaning | Format |
|--------|---------|--------|
| `FR` | Functional requirement | `FR-<MODULE>-<NNN>` |
| `NFR` | Non-functional requirement or constraint | `NFR-<CATEGORY>-<NNN>` |
| `BR` | Business rule | `BR-<MODULE>-<NNN>` |
| `UC` | Use case | `UC-<MODULE>-<NNN>` |
| `OQ` | Open question | `OQ-<NNN>` |

Module codes:

| Code | Area | File |
|------|------|------|
| `PLT` | Platform interfaces | [overview.md](overview.md) |
| `ACC` | Access control (roles, administrator) | [actors-and-roles.md](actors-and-roles.md) |
| `IDN` | Identity and user profile | [users-and-identity.md](users-and-identity.md) |
| `WI` | Work Items | [work-items.md](work-items.md) |
| `CLS` | Closing and reopening | [closing-rules.md](closing-rules.md) |
| `TAG` | Tags | [tags.md](tags.md) |
| `CMT` | Comments | [comments.md](comments.md) |
| `SPR` | Sprints | [sprints.md](sprints.md) |
| `REL` | Releases | [releases.md](releases.md) |
| `VIEW` | Project views (list, Work Item page, Gantt, Overview page) | [project-views.md](project-views.md) |
| `KBN` | Kanban boards | [kanban-boards.md](kanban-boards.md) |
| `AUD` | Audit log | [audit-log.md](audit-log.md) |
| `CLI` | Command-line interface | [cli.md](cli.md) |
| `AUTH` | CLI login, tokens and `DEVICE-ID` | [cli-authentication.md](cli-authentication.md) |
| `PRJ` | Projects and tenancy | [multi-project.md](multi-project.md) |

NFR categories: `ARCH` (architecture and technology constraints, in [overview.md](overview.md)), `DATA` (data persistence constraints, in [overview.md](overview.md)), `PERF` (capacity and performance, in [overview.md](overview.md)), `SEC` (security, in [cli-authentication.md](cli-authentication.md)), `USE` (usability, in [cli.md](cli.md)).

### Inviolable requirements

A requirement marked `(INVIOLABLE)` immediately after its identifier (for example `NFR-DATA-001 (INVIOLABLE)`) uses MUST, admits no exception, and prevails over every other requirement that conflicts with it. It can be changed or withdrawn only by an explicit decision of the user.

### File structure

Each file carries YAML frontmatter with `title`, `status` (`draft` | `approved` | `deprecated`), `last-reviewed` and `related`. Sections follow this order and are omitted when empty: Overview, Scope, Actors, Functional Requirements, Non-Functional Requirements, Business Rules, Use Cases, Acceptance Criteria (for rules not covered by a use case), Inputs / Outputs, Dependencies, Constraints, Glossary References, Open Questions.

Field names of data structures (for example `planstart`, `closeddt`) are written in code format and are part of the specification. Example values in the source description (for example `prioridade::1-critica`) are kept verbatim.

## Status

All files are `draft`. One open question is pending: OQ-256, a draft of a comment written on the item page that the drawer does not show ([open-questions.md](open-questions.md#open-items)).
