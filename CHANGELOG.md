# Changelog

All notable changes to planner are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html). The version
is the `[workspace.package]` version of [`Cargo.toml`](Cargo.toml), shared by every crate and
reported by `planner --version` and `planner-server --version`.

## [Unreleased]

### Added

- WEBSITE: `Bulk edit` in the Work Item list changes several Work Items at once, as in GitLab:
  state, assignee, tags to add and to remove, Sprint, Release and parent. Each Work Item follows
  its own rules: one that is refused does not prevent the others, stays selected and is listed with
  the reason. A parent and its children, or a blocked Work Item and the Issue that blocks it, close
  together. At most 100 Work Items at a time (FR-VIEW-090 to FR-VIEW-103).
- WEB API and CLI: the same bulk edit, with the same rules, `POST /api/v1/projects/{p}/workitems/bulk`
  and `planner wi bulk-edit`. The result says whether all, some or none of the Work Items were
  accepted, and gives those changed, those unchanged, the tags replaced and each one refused with its
  reason (FR-VIEW-104, FR-VIEW-105, FR-CLI-024 to FR-CLI-026).
- WEB API and CLI: adding, removing and moving a single column of a board, which keeps the changes
  made meanwhile to the other columns: `POST …/boards/{id}/columns`,
  `DELETE …/columns/{column_id}` and `PUT …/columns/{column_id}/place`; `planner board add-column`,
  `remove-column` and `move-column` (FR-KBN-084).
- WEB API: a tag can be given by its written form, `name` or `name::value`, wherever its id can
  (FR-TAG-021).
- WEB API and CLI: `starteddt` also takes a whole minute, `YYYY-MM-DDTHH:MM` (FR-WI-012).
- WEBSITE: the pages of a Sprint and of a Release show every Work Item assigned to it, grouped as
  Unstarted, Ongoing and Completed with their counts, its progress, and links to its open and
  closed Work Items in the Work Item list (FR-SPR-030 to FR-SPR-037, FR-REL-027 to FR-REL-030).
- WEBSITE: a numbered pagination block at the end of every paged list, with the total number of
  records and of pages, the page numbers and the previous and next controls. The page shown is
  part of the list's address, with its filter. Kanban board columns have no block and keep
  loading cards on scroll (FR-PLT-027 to FR-PLT-033).
- CLI: macOS is officially supported, as Linux is (FR-CLI-007). `SSL_CERT_FILE` and `SSL_CERT_DIR`
  name the trusted server certificate roots on macOS as on Linux (FR-CLI-023). On macOS the CLI
  does not open the browser at login yet, and keeps its credentials in the configuration file.

### Changed

#### Breaking changes of the WEB API and the CLI

See also [Removed](#removed).

- **Breaking (WEB API and CLI):** assigning several Work Items to a Sprint or a Release, or taking
  them out, does what it can instead of all or nothing. The WEB API answers 200 with `outcome`
  (`all`, `some`, `none`), `changed`, `unchanged`, `replaced_tags` and `refused`, also when Work
  Items were refused: read `outcome`. The codes `SPR_BULK_REFUSED` and `REL_BULK_REFUSED` and the
  member `failures` are gone. At most 100 Work Items; one named twice refuses the whole request
  (400). Taking out a Work Item that has no Sprint or Release is accepted (FR-SPR-025 to FR-SPR-029,
  FR-REL-022 to FR-REL-026).
- **Breaking (CLI):** `planner sprint` and `planner release` `assign` and `unassign` end with the new
  exit code 9 when a Work Item is refused, with `WORK_ITEMS_REFUSED` and the whole result on stderr;
  the others stay changed. It was exit code 6, with nothing changed (FR-CLI-025).
- **Breaking (WEB API and CLI):** a change of the name of a board, or a replacement of its tag
  columns, states the configuration that it started from: `base` in
  `PATCH /projects/{p}/boards/{id}`, `--base` in `planner board update`. Without it the request is
  refused (`VALIDATION_FAILED`, `base`, `REQUIRED`); when the board changed meanwhile, too
  (`KBN_BOARD_CHANGED`, 409, exit code 6). Every board returned gives its `base` (FR-KBN-068,
  FR-KBN-083).
- **Breaking (WEB API):** a tag that the project does not have is 404 `NOT_FOUND` everywhere, with
  the new member `missing_tags`, the tags as given, as an array of texts and not of numbers. On a
  board it was 422 `REFERENCE_NOT_FOUND`, and for an id above 65,535 it was 400 `INVALID_REQUEST`
  (FR-TAG-021, FR-WI-039).
- **Breaking (WEB API):** a value that is not the number its field takes is refused with
  `VALIDATION_FAILED`, which names the field, instead of `INVALID_REQUEST`; the text of a number, such
  as `"12"`, is accepted. `wip_limit` too, where an empty text clears the limit, and `sprint` and
  `release` of the Gantt chart (FR-PLT-036, FR-KBN-036, FR-VIEW-006).
- **Breaking (CLI):** the CLI sends every value as given and the server judges it: a kind, a state, a
  role, an id or a limit that is not valid ends with `VALIDATION_FAILED` instead of `USAGE`, still with
  exit code 2. A caller who lacks the permission is told so first, also when the tag given does not
  exist (FR-PLT-034, FR-CLI-015).
- **Breaking (WEBSITE, WEB API and CLI):** a Work Item has at most one tag of each name, whatever
  the value, a simple tag included. Applying `prioridade::2-alta`, adding it in a bulk edit or
  moving a card to its column removes `prioridade` or `prioridade::1-critica` in the same
  operation, and the lists of tags show it with no reload. A creation or a bulk edit that names two tags
  of one name, and a new name of a tag that would give a Work Item two, are refused with
  `TAG_NAME_CONFLICT`, which names the tags or the Work Items. The answer to a tag applied, and
  `planner wi tag`, give the tags removed in `replaced_tags`. Tags already stored are not changed
  until one of their name is applied (FR-TAG-005, FR-TAG-016 to FR-TAG-020, FR-KBN-019,
  FR-VIEW-101, FR-VIEW-102, FR-CLI-024).
- **Breaking (WEB API):** `null` for a member that cannot be cleared is refused with
  `VALIDATION_FAILED`, `REQUIRED` on that member, as an empty text is. It was ignored, with the answer of
  a success: `kind`, `title` and `desc` of a Work Item, `text` of a comment, `name` of a tag, `name`,
  `startdt` and `enddt` of a Sprint, `name` of a Release, `name` and `base` of a board, and `state` of
  the bulk edit, which refuses the whole operation. A member left out still changes nothing, and `null`
  still clears the others (FR-PLT-038, FR-VIEW-102).
- **Breaking (WEB API):** every paged list, the cards of a board column included, is read by
  `limit` (1 to 200, default 50) and `offset` (default 0), and answers
  `{"items", "total", "limit", "offset"}`. An `offset` at or beyond `total` gives no items and
  the correct `total` (FR-PLT-023 to FR-PLT-026).
- **Breaking (WEB API):** a `limit` that is not a whole number is refused with
  `VALIDATION_FAILED` instead of `INVALID_REQUEST`. Every refused `limit` or `offset` is an
  `errors` entry with the `value` given and the requirement FR-PLT-024.
- **Breaking (WEB API):** a column order that gives `wiids` together with `wiid` or `place` is
  refused with `VALIDATION_FAILED` on `wiids` instead of `INVALID_REQUEST`, as on the WEBSITE
  (FR-KBN-043).
- **Breaking (CLI):** every command that returns a paged list takes `--limit` and `--offset`, and
  outputs `items`, `total`, `limit` and `offset` (FR-CLI-022).

#### Other changes

- Local development environment: `dev/compose.yaml` runs MariaDB only. The identity provider is the
  quality environment's, with a client and accounts asked of its administrator
  ([CONTRIBUTING.md](CONTRIBUTING.md#local-environment)). The automatic tests still start their own.
- WEB API and WEBSITE: a query parameter that a route does not have is refused with 400
  `INVALID_REQUEST` on every route. The WEB API ignored it on the routes that take none, and the
  WEBSITE on some of its pages; a page also took the first of a parameter given twice, and an upload
  of a photo any other field (FR-PLT-034, FR-PLT-035).
- WEBSITE: the search of the board switcher always asks the server, whatever the number of boards, and
  shows the `Recent` boards only without a search (FR-KBN-053, FR-KBN-054, FR-KBN-058).
- WEBSITE: the search of the tag lists, in the drawer, on the Work Item page and in the bulk edit,
  asks the server, a quarter of a second after the typing stops (FR-KBN-076, FR-VIEW-073,
  FR-VIEW-095).
- WEBSITE, WEB API and CLI: an Epic or a Feature sent to a closed Sprint, or an Issue sent to a
  released Release, is refused for its kind (`SPR_KIND_NOT_ALLOWED`, `REL_KIND_NOT_ALLOWED`) in
  every operation. The creation, the edit and the bulk edit named the closed Sprint or the released
  Release instead (FR-SPR-011, FR-REL-007).
- WEB API: the `detail` of `ID_SPACE_EXHAUSTED` names what cannot be created, such as "a new Work
  Item", instead of a database table.
- WEBSITE: on a Kanban board, the column titles are larger and bolder and start with a capital
  letter, and the Work Item titles on the cards are bold. The title of a tag column is plain text,
  no longer a coloured label: the tag's `value` when it has one, else its `name` (FR-KBN-065). A
  card in a tag column no longer shows the tag of that column, only its other tags (FR-KBN-040).
- WEBSITE: `Configure`, `Create list` and the form that creates a board open in a dialog, on the
  board page and on the board list. Cancel, the close button and Esc close it; a click outside does
  not. An error is shown in the dialog, which keeps what was entered. The columns are ordered by
  drag and drop, or with the arrow keys on their handle, in the place of the `Up` and `Down`
  buttons. Deleting the board is confirmed in the same dialog. After `Save` the board is shown as
  saved, with its filter and its horizontal position; after `Create list` the new column is in view
  (FR-KBN-066, FR-KBN-067, FR-KBN-069).
- WEBSITE: the `+` at the top of a board column opens the form that creates a Work Item in a
  dialog over the page, no longer inside the column, with the mandatory fields only: kind, title
  and description. The other fields are set afterwards, by editing the Work Item. The dialog
  closes and shows errors as the other board dialogs do (FR-KBN-042, FR-KBN-066, FR-KBN-067).
- WEBSITE: the board dialogs show every tag as a coloured label, as on the cards: the tags offered
  and the tag chosen in `Create list`, `Configure` and the form that creates a board, and the tag
  of the column in the title of the dialog that creates a Work Item (FR-KBN-072).
- WEBSITE: on a Kanban board, choosing the card whose Work Item is shown in the drawer, by click or
  with Enter, closes the drawer. Another card still replaces its content (FR-KBN-044, FR-KBN-052).
- WEBSITE: the board drawer shows what is needed to follow a Work Item from the board, in a fixed
  order and with names in the place of ids: its parent, title, state, description, progress,
  assignee, tags, planned end, Sprint, Release and comments, and a notice when an open Issue blocks
  it. The planned start, the start date-time and the choice of the parent are under `More details`.
  Blocking links and the list of children stay on the item page, one click away (FR-KBN-073 to
  FR-KBN-075).
- WEBSITE: in the board drawer, the assignee, the Sprint, the Release and the tags are saved as soon
  as they are chosen, and several tags can be chosen in a row from a list with a search. The title
  and description, the dates and the parent are edited in place, with `Save` and `Cancel`. Only what
  you changed is saved, so a new title does not undo a description that someone else saved in the
  meantime (FR-KBN-076, FR-KBN-077).
- WEBSITE: text typed in the board drawer and not saved is no longer lost when the drawer closes,
  shows another card or the page is left: it is kept as a draft in the browser and shown again with
  the Work Item. Signing out removes your drafts from that browser. If the browser cannot keep a
  draft, planner asks before it discards the text (FR-KBN-078).
- WEBSITE: when the board drawer closes, the cards move to the columns that match the changes made
  in it, and the counts follow, with no need to reload the board. The filter is kept (FR-KBN-079).
- WEBSITE: the board drawer grows with the window, from 400 to 672 pixels, and fills it on a phone.
  It opens at once and says that it is loading; a load that fails can be tried again in place
  (FR-KBN-080, FR-KBN-081).
- WEBSITE: the board drawer can be used with the keyboard alone: the focus enters it when it opens,
  Shift+Tab goes back to the card with the drawer still open, and closing it returns the focus to
  the card (FR-KBN-082).
- WEBSITE: the Work Item list takes the whole page, as the boards do. Each Work Item is a row with
  its main fields only: kind, title, id, Sprint, planned end, tags, open blocking Issues and
  assignee. `Open`, `Closed` and `All` show their counts and switch the list, one control switches
  between the newest and the oldest first, and the order is kept when the filter changes. Choosing
  a row opens the Work Item in the same drawer as on a board; the row follows each change at once,
  and the list and its counts when the drawer closes. `New Work Item` opens in a dialog, and
  `Work Items` in the navigation opens the list on the open Work Items, the newest first. The WEB
  API and the CLI do not change (FR-VIEW-049 to FR-VIEW-064).
- WEBSITE: the Work Item page takes the whole width of the window and shows everything about the
  Work Item: description, details, children with their progress, blocking links and activity, in
  up to three columns, with the details always in view. `Edit`, `Close`, `Reopen` and `Delete` are
  in the header (FR-VIEW-065 to FR-VIEW-072).
- WEBSITE: the new `Activity` of the Work Item page joins the comments and the history of changes:
  who changed what, and when. It can show only the comments or only the history, starts with the
  newest, and takes a new comment with no form to open (FR-VIEW-079 to FR-VIEW-088).
- WEBSITE: the Work Item page is edited in place, as the drawer: the assignee, the Sprint, the
  Release and the tags are saved as soon as they are chosen, and the other fields each have their
  own `Save`. The rest of the page follows each change with no reload, and unsaved text is kept as
  a draft, shared with the drawer (FR-VIEW-073 to FR-VIEW-075).
- WEBSITE: on the Work Item page, a blocking link is added by searching for the other Work Item by
  title or `#id`, and `New child` creates a Work Item with its parent filled in (FR-VIEW-076 to
  FR-VIEW-078).
- WEBSITE: the form that adds a comment opens with the type `NOTE` chosen, on the item page and in
  the board drawer, so a plain comment needs only its text (FR-CMT-015).
- WEBSITE: dragging a column, `Create list` and `Remove list` change only that column, so a change
  made to the other columns in the meantime is kept (FR-KBN-070). `Save` in the configuration of
  a board that has changed since the form was opened is refused (FR-KBN-068).
- Dependencies updated to their newest versions, except `tokio` (1.54.2; 1.55.0 has an open
  regression), `testcontainers` (0.28.0, tests only; a licence of 0.29 is not allowed) and `rsa`
  (0.9.10, required by `openidconnect` 4.1.0).
- WEBSITE: a refusal names what caused it, as the WEB API does: the open children, the blocking
  Issues, the closed Sprint, the role needed and the others, by their id (FR-PLT-010, FR-PLT-034).
- WEBSITE, WEB API and CLI: a WIP limit is a whole number in digits, as in every other field: `+5`,
  `1e2` and `5.0`, which were accepted, are refused with `MALFORMED`; so is a number beyond 64 bits,
  which was `OUT_OF_RANGE` (FR-KBN-036, FR-PLT-036).
- WEBSITE: an address with `no_assignee`, a parameter that only the WEB API ever had, is refused as an
  unknown field of the filter; `assignee=none` is still read (FR-VIEW-036, FR-VIEW-046).

### Removed

- **Breaking (WEB API and CLI):** keyset pagination: the `after` parameter, the `next` member, the
  `--after` option and the error code `BOARD_CURSOR_STALE`.
- WEBSITE: on the Work Item page, the form that edited all the fields together and the `Assign`
  form, replaced by editing in place (FR-VIEW-073).

### Fixed

- WEBSITE: a WIP limit that is not a number, such as `5-`, is refused, and the limit stays. The browser
  sent an empty text in its place, which removed the limit. An e-mail address of a profile is sent as
  typed; the browser rewrote one with letters such as `ü` in its domain (FR-KBN-036, FR-PLT-034).
- WEBSITE: the bulk edit, the deletion of a comment and the list of comments of the drawer give the
  refusal that the WEB API gives, with the same role named, also to a user without a role and in a
  project that does not exist (FR-PLT-034, FR-ACC-024).
- WEBSITE: an `order` with spaces around it in the address of a list is kept by the links of its pages,
  and the Work Item list applies it, as the WEB API does (FR-PLT-034).
- CLI: a tab or a line break in a value that goes into an address, such as the tag of `planner wi tag`,
  is sent, no longer removed; a number written with zeros before it, such as `007`, is named so in a
  refusal (FR-PLT-034).
- WEBSITE, WEB API and CLI: a date before 1000-01-01, such as `0026-12-01` for a year typed as 26, or
  after 9999-12-31 is refused in every field that takes a date, with `VALIDATION_FAILED` and
  `OUT_OF_RANGE`, instead of an internal error. The refusal names the field and states the dates
  accepted, in the new member `accepted` on the WEB API and the CLI (FR-PLT-037).
- WEBSITE: the values suggested for `parent` in the filter bar are the Work Items that the same text
  finds in the list: `#abc` and `#+5` are searched in the titles, and only `#` and digits is an id
  (FR-VIEW-041).
- WEBSITE, WEB API and CLI: naming cards in the order that they already have no longer writes an entry
  in the audit log (FR-KBN-025, FR-AUD-017).
- WEBSITE: `New Work Item` with a parent that admits no child says which kinds admit one (FR-WI-016).
- WEB API: the project read or changed has its own name in the answer, also when the address has spaces
  around it, and so do the addresses given in `Location`; on the WEBSITE, those it sends the browser to.
- WEBSITE: a column dragged beside one that someone else had removed, and a card moved while someone
  else changed the order of the cards, stayed where they were dropped until the page was loaded again;
  the board now takes the order that the server gives (FR-KBN-043, FR-KBN-070).
- WEBSITE: a space after the text no longer hides a board in the board switcher (FR-KBN-054).
- WEBSITE: a draft kept after a save no longer says that the stored text changed when the text saved
  ended in U+FEFF or U+0085 (FR-KBN-078).
- WEBSITE: the parts of a change in the audit log are apart: `state planned → active`, not
  `stateplanned→active`.
- WEBSITE: after a card is moved, the board shows what was stored: the columns that hold the card,
  its place and its tags, and the count and WIP limit state of every column. It was wrong for a
  Work Item with the tags of several columns, for a move out of `closed` and on a filtered board
  (FR-KBN-004 to FR-KBN-006, FR-KBN-019, FR-KBN-034, FR-KBN-035, FR-KBN-037).
- WEBSITE: confirmation dialogs opened in the board drawer can be used by mouse and touch, and Esc
  closes only the dialog.
- WEBSITE: an error of a change made in the board drawer is shown in the drawer, no longer at the
  top of the page, where it could go unseen.
- WEBSITE: a double click on `Add comment`, on the item page or in the board drawer, no longer stores
  the comment twice. The confirm button of every form that saves without a page load now waits for
  the answer.
- WEBSITE: a start date-time on the exact minute, such as 09:15, is accepted. It was refused, and
  blocked every later save in the edit form of that Work Item.
- WEBSITE: a Kanban board no longer makes the page scroll sideways on a phone.
- WEBSITE: icons are visible on every page when the system uses a high-contrast (forced colours)
  theme.
- WEBSITE: on the pages of a Sprint and of a Release, the table no longer makes the page scroll
  sideways on a phone, and a long name without spaces wraps in the heading.
- WEBSITE: on a Kanban board, the lists keep filling the window when an alert above them opens or
  closes; a refused drag shows its error instead of a whole page inside the board page; a WIP
  limit set or cleared changes the colour of its column at once; the focus returns to the control
  that opened a dialog; and the configuration offers only the tags that have no column yet, with
  buttons named after their tag for screen readers.
- WEBSITE: a double click on the confirm button of a dialog sends one request; dropping a card on a
  column that is no longer on the board says so; the focus returns to the user menu when the sign
  out dialog is dismissed, and to the card or the column when the alert of a refused drag is
  closed. The `NOT_FOUND` of a column that is not on the board cites a requirement on card moves
  and column orders, in the WEB API too (UC-KBN-001, FR-KBN-025).

### Security

- WEBSITE: a cookie named `%5F%5FHost-planner_session`, which a sibling subdomain can set, is no
  longer read as the session cookie `__Host-planner_session` (`cookie` 0.18.4).
- WEB API: a refresh credential that was already replaced revokes its token whatever the `DEVICE-ID`
  sent with it. Sent from another device it was refused, but the token stayed active. The answer is
  the same as before (FR-AUTH-053).

## [0.1.0] - 2026-12-09

First release of planner: a server (WEB API and WEBSITE) and an AI-agent-oriented CLI for agile
software management, from planning to release. Every entry below is new in this release; the
baseline is the first commit of the repository. Requirement identifiers (`FR-`, `NFR-`, `BR-`)
refer to the [functional specification](docs/functional-spec/README.md). Release notes:
[docs/releases/v0.1.0.md](docs/releases/v0.1.0.md).

### Added

#### Domain and business rules

- Work Items of eight kinds (Epic, Feature, User Story, Task, Defect, Refactoring, Spike, Issue)
  in a parent hierarchy with the allowed parent kinds of BR-WI-014, closing rules for parents
  with open children, Issue blocking links, plan dates and millisecond start and close
  date-times.
- Sprints (`planned`, `active`, `closed`; at most one active Sprint per project) and Releases
  (a plan date and a release date), with Work Item assignment, assignments frozen once a Sprint
  is closed or a Release released, and bulk assignment and unassignment through the WEB API and
  the CLI.
- Tags, simple and scoped (`scope::value`, GitLab-style), applied to Work Items and used as
  Kanban board columns.
- Typed comments forming a work log per Work Item, with fifteen comment types (`HYPOTHESIS`,
  `TEST`, `FINDING`, `DECISION`, `PROGRESS`, `UPDATE`, `NOTE`, `QUESTION`, `FOLLOW-UP`,
  `BLOCKER`, `HANDOFF`, `ASSUMPTION`, `RISK`, `REVIEW`, `DEBT`); a comment's type is fixed at
  creation.
- Kanban boards whose columns are defined by tags, with positioned card moves, column reordering,
  an inferred source column when none is named, and the moved Work Item returned.
- Views: the Work Item list (filters by Sprint, Release, parent, kind, title and state), Kanban
  boards, the Gantt chart, and, on the WEBSITE, the project Overview with its open Work Item tree
  and Task progress.
- Append-only audit log of every state-changing operation, per project and platform-wide, with a
  summary of the changed fields.
- Multiple projects, with the fixed project roles `owner`, `member` and `viewer` and platform
  administrators; adding, changing and removing members; user search.
- Refusals that identify the rule they enforce and name the entities that caused them
  (FR-PLT-010): open children, blocking Issues, closed items, the active Sprint, assigned items,
  the caller's role and the least role required, and others.

#### Server and WEB API

- REST WEB API under `/api/v1` with JSON bodies, keyset pagination (`{"items", "next"}`), and
  errors as RFC 9457 problem details carrying a stable `code`, the `requirement` enforced and a
  `request_id`.
- Membership operations that designate a user by user id or by email (W17).
- `GET /health` (process running) and `GET /ready` (startup complete and database reachable).
- Structured JSON logs on stdout with a request id, one request-log line per request, and no
  credential, cookie or token ever logged.
- In-memory rate limiting per client address, per token, for logins, for failed token
  authentications and for the OAuth token endpoint, answered with `429` and `Retry-After`.
- Client address and scheme taken from `X-Forwarded-For` and `X-Forwarded-Proto` only when sent
  by a configured trusted proxy.
- A startup sequence that takes a single-instance guard, applies pending schema migrations,
  recovers projects left half-provisioned or half-deleted and runs the periodic tasks before it
  listens.

#### WEBSITE

- Server-rendered GUI (askama templates, htmx 4.0.2, SortableJS 1.15.7) styled with Tabler 1.8.0
  in dark mode, with static assets embedded in the binary and precompressed.
- Pages for projects and their settings, membership, the Overview tree, Work Items, comments,
  tags, Sprints, Releases, Kanban boards with drag-and-drop card moves, the Gantt chart (SVG),
  the project audit log, user profiles and photos, the CLI tokens of the user, and administrator
  pages for projects and users.
- A project switcher in the header, with the last project remembered per browser.
- Field errors shown beside their controls, friendly error headings and messages per refusal
  code, and dismissible alerts.
- Content Security Policy on every WEBSITE and static response.

#### Authentication and security

- WEBSITE login through any standards-compliant OpenID Connect provider (authorization code flow
  with PKCE S256, discovery or explicit endpoints), with server-side sessions (idle timeout 8 h,
  absolute timeout 7 days), a single-use pre-login cookie with key rotation, and CSRF defence
  (`SameSite=Lax`, synchronizer token, `Origin` check).
- CLI login where planner is the OAuth 2.0 authorization server: authorization code grant with
  PKCE S256, a loopback redirect or a pasted `code#state`, a consent page on the WEBSITE,
  8-hour access credentials, refresh credentials rotated at every refresh with reuse detection,
  and 365-day setup tokens for unattended use.
- CLI credentials stored on the server only as SHA-256 digests, bound to a `DEVICE-ID`, with
  type prefixes (`plnr_at_`, `plnr_rt_`, `plnr_st_`, `plnr_ac_`) that make leaked values
  recognisable.
- User deactivation, which revokes all of the user's tokens and removes the user's project
  roles, and reactivation; the first administrator designated by the provider's `sub`.
- User photos uploaded through the WEBSITE (PNG, JPEG or WebP, at most 2 MiB), decoded with
  size limits, cropped and resized to 256 × 256 pixels, stored as lossless WebP without input
  metadata, and swept from the photo directory after a delay once unreferenced.

#### CLI (`planner`)

- A Linux command-line client of the WEB API designed to be operated by AI agents: JSON-only
  output on stdout and stderr, a failure object with a stable `code` and its `exit` code, and
  distinct exit codes for usage, authentication, permission, not found, business rule, network
  and local failures.
- Commands for projects, members, Work Items, comments, tags, Sprints, Releases, boards, the
  Gantt chart, the audit log, users, authentication (`auth login`, `auth setup-token`,
  `auth logout`, `auth status`), the device id and the configuration.
- `planner schema`, a machine-readable description of every command generated from the command
  definitions, scoped by group and subcommand, listing each command's exact failure codes.
- Tag arguments by id or written form, and membership arguments by user id or email.
- Help that states exit codes, environment variables and the recipe for a private certificate
  authority; usage failures that name the most specific help and list valid values.
- A configuration file with environment overrides and owner-only file permissions, an `https`
  server URL policy (plain `http` only on loopback), redaction of credentials in every output,
  and a server certificate the CLI cannot verify reported as a local network failure.

#### Data and migrations

- MariaDB persistence in a central database `planner` and one `planner_<project>` database per
  project, accessed through three database accounts (runtime, provisioning, migration).
- Versioned, checksummed schema migrations applied automatically at startup: central migrations
  1 to 3 and project migrations 1 and 2.
- Validation rules mirrored from the database `CHECK`, `UNIQUE` and foreign-key constraints, and
  locking reads with a consistent lock order and bounded retries on deadlock or lock timeout.
- Data-layer and business-layer bases generated at build time by tpl 0.1.3 from committed schema
  dumps, and compile-time checked SQL with committed SQLx offline metadata.

#### Deployment and operations

- OCI image (Debian stable-slim, non-root user `10001`, port `8080`, photo volume
  `/var/lib/planner/photos`) built from the repository's [`Dockerfile`](Dockerfile).
- Example systemd unit, Caddy reverse-proxy configuration, the required MariaDB server settings
  ([`deploy/mariadb/planner.cnf`](deploy/mariadb/planner.cnf)) and the database and accounts
  script ([`deploy/sql/accounts.sql`](deploy/sql/accounts.sql)).
- Operator runbook in [`deploy/README.md`](deploy/README.md).
- Configuration from environment variables, every secret also readable from a `*_FILE` file; the
  server refuses to start, with one JSON log line naming the variable, on an invalid value.
- [`Jenkinsfile`](Jenkinsfile) for the Jenkins job `planner`, which builds the image from a
  release tag `vX.Y.Z` on `main` whose version equals the workspace version, and pushes
  `registry.flavio.dev/planner:X.Y.Z` and `:latest`.
- Local development environment (MariaDB 11.8 and Keycloak 26.8.2 with a test realm) in
  [`dev/`](dev/).

#### Performance

- Server-side latency measurement from the request log (`perf/p95.sh`), a full-volume data
  seeder and a k6 load script (`perf/load.js`).
- Set-based board card reads, Gantt geometry built with one exact allocation per output, and
  WEBSITE pages rendered with one heap allocation each. Measured figures and their conditions are in
  [docs/benchmarks/](docs/benchmarks/performance.md) and summarised in the release notes.

#### Documentation and tooling

- Functional specification ([docs/functional-spec/](docs/functional-spec/README.md)) and
  technical specification ([docs/technical-spec/](docs/technical-spec/README.md)).
- [CONTRIBUTING.md](CONTRIBUTING.md) with the toolchain, the local environment and the gate
  commands, run locally through the [`Makefile`](Makefile) (`make gates`).
- Test suites: domain and data-layer unit and integration tests on MariaDB 11.8 containers,
  business-unit tests over in-memory fakes, WEB API contract and WEBSITE route tests, template
  snapshot tests, server rule, concurrency, OIDC and session tests, and end-to-end CLI tests
  against a real server, over HTTPS included.
- `cargo-deny` checks of advisories, licences and the crate-ban rules of the layered
  architecture.

### Security

- Advisory RUSTSEC-2023-0071 (`rsa` 0.9, reached through `openidconnect` 4.1.0) is accepted in
  [`deny.toml`](deny.toml): planner only verifies ID Token signatures with public keys and
  performs no RSA private-key operation. It is to be reviewed when an `openidconnect` release
  accepts a patched `rsa`.

### Known issues

- The CLI is supported on Linux only; macOS and Windows are future scope (FR-CLI-007). No
  prebuilt CLI binary is published: build it from source.
- The official full-volume performance run (500 projects, 15 minutes at 200 requests per second,
  on a Raspberry Pi 5) met the latency and zero-error criteria but dropped 241 of 180,001
  iterations (0.13 %) during two NVMe stalls of the test machine; the user accepted the result
  as a limit of that machine. No production-like machine has been measured.
- The WEBSITE shows dates to the second; only the WEB API and the CLI return milliseconds
  (FR-PLT-009).
