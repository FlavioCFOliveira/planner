---
title: Glossary
status: draft
last-reviewed: 2026-12-30
related: [README.md]
---

# Glossary

Terms are listed alphabetically. Each term is used with this meaning throughout the specification.

### Access credential

The part of a token that the CLI presents with every request to the WEB API: valid for 8 hours in a login token, and for 365 days in a setup token, which has no other credential. See [cli-authentication.md](cli-authentication.md#tokens-and-credentials).

### Activity

On the item page of a Work Item, the list that holds its comments and the history of its changes, taken from the project audit log, in the order of their date-times. See [project-views.md](project-views.md#activity).

### Administration pages

The WEBSITE pages on which platform administrators manage the platform and that belong to no project, among them the administration list of projects, the administration page of each project, the administration list of users and the central audit log. See [overview.md](overview.md#administration-pages-and-audit-logs).

### AI agent

An automated agent, such as Claude Code, that operates the CLI. AI agents are the primary user of the CLI. See [cli.md](cli.md).

### Assignee

The user responsible for a Work Item, recorded by user `id` in the Work Item's optional `assignee` field. A Work Item has at most one assignee; only a user who holds the `owner` or `member` role in the project can be assigned, and the assignee stays when that user later loses the role or is deactivated. Distinct from assigning a Work Item to a Sprint or a Release. See [work-items.md](work-items.md#assignee).

### Audit log

An append-only record of the state-changing operations performed by users. Each project has one; the central `planner` database has one for platform-level operations. See [audit-log.md](audit-log.md).

### Average velocity

The mean, over the last closed Sprints of a project, at most five, of the closed Work Items of each Sprint per day of its planned dates. See [project-views.md](project-views.md#totals) (FR-VIEW-120).

### Backlog

The open Work Items of a project that are assigned to no Sprint and whose type may be assigned to one, so neither Epics nor Features. See [project-views.md](project-views.md#totals) (FR-VIEW-119).

### Blocking

The many-to-many relationship by which an open Issue prevents another Work Item, including another Issue, from being closed. See [work-items.md](work-items.md#issue-blocking).

### Board

See Kanban board.

### Board switcher

The WEBSITE control at the top left of a board page that shows the board shown and lets the user search the project's boards and move to another one, keeping the filter applied. See [kanban-boards.md](kanban-boards.md#board-switcher).

### Bulk assignment

A single operation that assigns several Work Items to one Sprint or one Release, or unassigns them from it, offered through the WEB API and the CLI. It is a shorter form of a bulk edit and has the same rules: some Work Items can be refused while the others are changed. See [sprints.md](sprints.md#bulk-assignment) and [releases.md](releases.md#bulk-assignment).

### Bulk edit

The operation that applies the same changes (state, assignee, tags, Sprint, Release or parent) to several Work Items, at most 100: on the WEBSITE, those selected on the page shown of the Work Item list; through the WEB API and the CLI, those named by their `id`. Each Work Item is updated on its own, so some can be refused while the others are updated. See [project-views.md](project-views.md#bulk-edit).

### Card

The representation of a Work Item on a Kanban board.

### Central database

The database named `planner` that orchestrates the platform: projects, users, per-project permissions and the platform audit log. See [multi-project.md](multi-project.md).

### Change details

The `changes` of an audit log entry with `action` `modify`: the fields the operation changed, each with its previous and new value, or by name only for a long-text field. See [audit-log.md](audit-log.md#change-details).

### Child

A Work Item directly below another in the hierarchy (for example, a Task of a User Story). The Work Item above is its parent, recorded in the child's `parent` field. See [work-items.md](work-items.md#hierarchy).

### CLI

The command-line client application of the WEB API, designed primarily for AI agents. See [cli.md](cli.md).

### Closed

The state of a Work Item whose `closeddt` is set. See [closing-rules.md](closing-rules.md).

### Comment

An entry in a project's work log, belonging to exactly one Work Item and having one comment type. See [comments.md](comments.md).

### Comment type

The classification of a comment, for example `DECISION` or `PROGRESS`. See [comments.md](comments.md#comment-types).

### Consent page

The WEBSITE page on which a signed-in user authorises, or refuses, a login from the CLI or another WEB API client; it shows the `DEVICE-ID` of the requesting device. See [cli-authentication.md](cli-authentication.md#login).

### Current project

On the WEBSITE, the project the user is working in: the remembered project while the user can still consult it, otherwise the first project of the user's project list. A user whose project list is empty has none. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Deactivated user

A user whose tokens and project roles have been removed by a platform administrator. Users are deactivated, never deleted. See [users-and-identity.md](users-and-identity.md#deactivation).

### Defect

A Work Item type: a problem or failure that makes the software behave differently from what is expected.

### Descendant

A Work Item below another in the hierarchy at any depth: a child, a child of a child, and so on (for example, a Task of a User Story of a Feature is a descendant of that Feature and of its Epic). See [work-items.md](work-items.md#hierarchy).

### `DEVICE-ID`

An identifier of the origin of a request. The CLI generates a random one the first time it runs on a device and reuses it afterwards; the WEBSITE uses the reserved value `GUI`. See [cli-authentication.md](cli-authentication.md#device-id).

### Display name

The planner-only profile field `displayname`, distinct from the `name` copied from the Identity Provider. When set, it is shown instead of `name`. See [users-and-identity.md](users-and-identity.md#user-profile).

### Draft

Text that a user entered in the drawer or on the item page of a Work Item and did not save, kept by the browser and shown again to that user when the drawer or the item page next shows that Work Item. See [kanban-boards.md](kanban-boards.md#board-page-on-the-website) (FR-KBN-078) and [project-views.md](project-views.md#details-and-editing) (FR-VIEW-074).

### Drawer

On a WEBSITE board page and on the Work Item list of the WEBSITE, the panel that opens on the right side when the user chooses a card or a row, showing its Work Item while the board or the list stays usable. It shows and edits the main fields and the comments of the Work Item; the item page holds all the information of the Work Item, the history of its changes included. See [kanban-boards.md](kanban-boards.md#board-page-on-the-website) and [project-views.md](project-views.md#drawer-and-keyboard).

### Epic

A Work Item type: a large business initiative that cannot be delivered within a single Sprint.

### Error page

The WEBSITE page that reports that the requested page cannot be shown. It keeps a minimal frame and is the only page shown to a logged-in user without the project switcher. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Feature

A Work Item type: a software component that delivers clear value to the end user and usually fits within a single Release.

### Filter token

One condition of the filter shared by the Work Item list and Kanban boards: a field (such as `assignee` or `tag`), an operator (`=` is, `!=` is not one of, `||` is one of) and one or more values, which may be special values such as `None`, `Any`, `Me` or `Current`. A filter combines its tokens and an optional free text with AND. On the WEBSITE, the filter bars of the Sprint list and of the Release list also show their `state` as a token, and those of the tag list and of the member list their `type` and their `role`, that of the administration list of users its `state`, and those of the audit logs their `action` and the dates `from` and `to`; each is part of the filter of its own list, with its own values. See [project-views.md](project-views.md#work-item-filter), [sprints.md](sprints.md#sprint-list), [releases.md](releases.md#release-list), [tags.md](tags.md#tag-list), [actors-and-roles.md](actors-and-roles.md#member-list), [users-and-identity.md](users-and-identity.md#administration-list-of-users) and [audit-log.md](audit-log.md#audit-log-list).

### Focus mode

A state of a WEBSITE board page in which the WEBSITE's navigation, the project switcher and the page header are hidden so that the board fills the window; it is remembered for each browser. See [kanban-boards.md](kanban-boards.md#board-page-on-the-website).

### Identity Provider (IdP)

The external system that performs user registration and login through OpenID Connect. See [users-and-identity.md](users-and-identity.md).

### Inviolable requirement

A requirement marked `(INVIOLABLE)` after its identifier: it admits no exception and prevails over any conflicting requirement. See [README.md](README.md#inviolable-requirements).

### Issue

A Work Item type: an item that blocks the progress of the team's work. It is not part of the hierarchy.

### Item page

A project page that shows one entity of the project designated by its identifier, such as a Work Item, a board, a Sprint or a Release. A tag and a member have no item page. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher); for the item page of a Work Item, also called the Work Item page, see [project-views.md](project-views.md#work-item-page).

### Kanban board

A project view that arranges Work Items in columns, behaving like GitLab issue boards. See [kanban-boards.md](kanban-boards.md).

### Login code

The value the WEBSITE displays, with a means to copy it, after the user authorises a login whose authorisation is not handed back automatically. It combines the code with the identification of the login it answers; it completes at most one login and is valid for 10 minutes. The user pastes it on the standard input of `planner auth login`, or gives it to a separate invocation of the CLI. See [cli-authentication.md](cli-authentication.md#login).

### Long-text field

A field whose value an audit log entry does not record, only its name, when it changes; the list is in FR-AUD-019. See [audit-log.md](audit-log.md#change-details).

### My work

The block of the Overview page that holds the open Work Items of the project, of every type, whose assignee is the signed-in user: the overdue ones first, then those of the `active` Sprint, then the others. See [project-views.md](project-views.md#my-work).

### Offset

The number of elements that a request for a paged list skips from the start of the list, in the order of the list and after its filter. See [overview.md](overview.md#paged-lists).

### Open

The state of a Work Item whose `closeddt` is empty.

### Overdue

Said of an open Work Item whose `planend` is earlier than the current UTC date. See [kanban-boards.md](kanban-boards.md) (FR-KBN-040).

### Overview page

The home page of a project on the WEBSITE. It shows the totals of the project's Work Items, My work, the current Sprint, the open Issues and the project's description. It is distinct from the WEBSITE home. See [project-views.md](project-views.md#overview-page).

### Page size

The number of records that the WEBSITE shows per page of a paged list, which the user chooses in the pagination block; it is the limit of the paged list. See [overview.md](overview.md#paged-lists).

### Paged list

A list returned or shown in successive parts, each requested by a limit (the greatest number of elements to return) and an offset, with the total number of elements of the list. See [overview.md](overview.md#paged-lists).

### Pagination block

The block that the WEBSITE shows after the last element of a paged list: on the left, a summary with the total number of records and of pages; on the right, the page control, with the previous page, the page numbers and the next page, and, to its right, the dropdown that sets the page size. See [overview.md](overview.md#paged-lists).

### Parent

See Child.

### Platform administrator

A user with full privileges over the whole platform. See [actors-and-roles.md](actors-and-roles.md#platform-administrator).

### Project

An isolated workspace with its own Work Items, tags, comments, boards and audit log, stored in its own database. See [multi-project.md](multi-project.md).

### Project list

The projects a user can consult: those in which the user holds a role and, for a platform administrator, every project, ordered by project name, ascending. It is not the administration list of projects, which only platform administrators read. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Project page

A WEBSITE page that shows content of one project, such as its Overview page, its Work Item list or an item page. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Project settings

The part of a project that only users with the `owner` role (and platform administrators) may change: membership, Kanban board configuration and the project description. See [actors-and-roles.md](actors-and-roles.md).

### Project database

The database of one project, named `planner_<project>`.

### Project switcher

The WEBSITE control, present on every page shown to a logged-in user, that shows the current project and lets the user move to another project of their project list. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Refresh credential

The part of a token that the CLI presents, on its own, to obtain a new access credential. Each refresh replaces it; it expires after 30 days without use. See [cli-authentication.md](cli-authentication.md#tokens-and-credentials).

### Refactoring

A Work Item type: internal work to improve code quality, performance or architecture without changing user-visible behaviour (technical debt).

### Release

A version of the software that a project delivers, to which Work Items other than Issues may be assigned. A Release is released when its `releaseddt` is set. See [releases.md](releases.md).

### Remembered board

For each browser and each project, the board of that project last shown on that browser, with the filter applied to it, which the WEBSITE shows when the user opens the project's board list page at an address that carries nothing. An address that names a board always prevails over it. See [kanban-boards.md](kanban-boards.md#remembered-board).

### Remembered project

The project a user last used on a given browser, which the WEBSITE keeps across visits. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Reopen

To return a closed Work Item to the open state by clearing its `closeddt`.

### Role

A fixed set of permissions a user holds in a project: `owner`, `member` or `viewer`. See [actors-and-roles.md](actors-and-roles.md#roles).

### Scoped tag

A tag with a name and a sub-value, written `name::value`. A Work Item has at most one tag of each name, scoped or simple. See [tags.md](tags.md#one-tag-of-each-name-on-a-work-item).

### Setup token

A token of kind `setup-token`, created by `planner auth setup-token` through the same browser login as a login token, for continuous integration and other automation. It is a single access credential valid for 365 days, with no refresh credential, bound to a `DEVICE-ID` generated for it alone, shown once with that `DEVICE-ID`, and supplied to the CLI with it through environment variables. See [cli-authentication.md](cli-authentication.md#setup-tokens).

### Simple tag

A tag with a name only. On a Work Item, it cannot be together with a scoped tag of the same name. See [tags.md](tags.md#one-tag-of-each-name-on-a-work-item).

### Spike

A Work Item type: research or prototyping work done before the real work can be estimated.

### Sprint

An iteration of a project, with a start and an end, in the state `planned`, `active` or `closed`. At most one Sprint per project is active. See [sprints.md](sprints.md).

### Tag

A per-project label that classifies Work Items. See [tags.md](tags.md).

### Task

A Work Item type: the technical breakdown of a User Story, Defect, Refactoring or Spike into the actual work to be done.

### Token

The authorisation that a user's login from the CLI, or from another WEB API client, creates for one device, bound to its `DEVICE-ID`. It is of one of two kinds: a login token, created by `planner auth login` and made of an access credential and a refresh credential, or a setup token. Either kind gives exactly the user's access in every project where the user holds a role, at the time of each request. Tokens are created only through the CLI's browser login, and are listed and revoked on the WEBSITE. See [cli-authentication.md](cli-authentication.md).

### UTC

Coordinated Universal Time. Every date and date-time is persisted in UTC without exception (NFR-DATA-001), date-only fields are UTC calendar dates (FR-PLT-005), and every date-time is displayed in UTC (FR-PLT-007). See [overview.md](overview.md).

### User profile

The planner record of a user, created at the user's first successful login. It is designated by its planner user `id` and linked to the Identity Provider by the IdP user id, which stays internal. See [users-and-identity.md](users-and-identity.md#user-profile).

### User Story

A Work Item type: a user need described from that user's point of view (who, what, why); the basic unit of value in agile development.

### WEB API

The REST application integration interface exposed by the server.

### WEBSITE (GUI)

The graphical user interface exposed by the server.

### WEBSITE home

The WEBSITE's entry page. It shows the Overview page of the user's current project, or the project list page when the user has no current project. See [multi-project.md](multi-project.md#project-list-current-project-and-switcher).

### Whitespace

Any character that has the Unicode `White_Space` property. Leading and trailing whitespace is removed from text values entered by users before validation and storage (FR-PLT-006). See [overview.md](overview.md).

### WIP limit

An optional, advisory maximum number of cards set by an `owner` for a tag column of a board. The column's header shows its count against the limit and that the limit is exceeded; no operation is ever refused because of it. See [kanban-boards.md](kanban-boards.md#column-count-and-wip-limit).

### Work Item (WI)

The central entity of planner. Every Work Item has a type (`kind`) and the base data structure. See [work-items.md](work-items.md).

### Work log

The historical progression line of a project, formed by its comments.
