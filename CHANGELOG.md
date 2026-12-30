# Changelog

All notable changes to planner are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html). The version
is the `[workspace.package]` version of [`Cargo.toml`](Cargo.toml), shared by every crate and
reported by `planner --version` and `planner-server --version`.

## [Unreleased]

### Added

- WEB API: `GET /api/v1/projects/{project}/sprints` and `GET /api/v1/projects/{project}/releases` take
  a filter: `state` (`planned`, `active` or `closed` for the Sprints, `unreleased` or `released` for
  the Releases) and `search`, a text contained in the name, or `#` followed by an id. The `total`
  counts what the filter selects. Without them the lists are as before (FR-SPR-038, FR-SPR-039,
  FR-REL-031).
- CLI: `planner sprint list` and `planner release list` take `--state` and `--search`, with the same
  meaning (FR-CLI-027).
- WEB API: `GET /api/v1/projects/{project}/tags` takes the filter `type` (`simple` or `scoped`) and
  `search`, and `GET /api/v1/projects/{project}/members` takes `role` (`owner`, `member` or `viewer`)
  and `search`. The `total` counts what the filter selects. Without them the lists hold every
  tag and every member (FR-TAG-022, FR-ACC-028).
- CLI: `planner tag list` takes `--type` and `--search`, and `planner member list` takes `--role` and
  `--search`, with the same meaning (FR-CLI-028).
- WEB API: `GET /api/v1/projects/{project}/audit` takes a filter: `action` (`create`, `modify` or
  `delete`), `from` and `to` (UTC dates, both included) and `search`, a text contained in the name of the
  user who performed the operation, or `#` followed by the id of an object. The `total` counts what the
  filter selects. Without them the list is as before, the oldest first (FR-AUD-023, FR-AUD-024).
- WEB API: `GET /api/v1/projects` and `GET /api/v1/projects/{project}/boards` take `search`, a text
  contained in the name; for the boards also `#` followed by an id (FR-PRJ-032, FR-KBN-085).
- CLI: `planner audit list` takes `--action`, `--from`, `--to` and `--search`, and `planner project
  list` and `planner board list` take `--search`, with the same meaning (FR-CLI-029, FR-CLI-030).
- Database: central migration 4 and project migration 6 add the indexes of the filter of the audit logs
  and divide the stored number of entries by action. The server applies them at its first start.
- WEBSITE: the lists of Sprints and Releases have a filter bar with search, a state selector with the
  number of Sprints or Releases in each state, and an order control. The filter, the order and the page
  are in the address (FR-SPR-041 to FR-SPR-044, FR-REL-032). The lists of tags and members have the
  same, with a selector of the type and of the role (FR-TAG-023, FR-ACC-029).
- WEBSITE: the lists of projects and of boards have a search and an order control; the administration
  list of users has also a selector of the state; and the audit log of a project and the central one
  have a selector of the action, a range of days and a search by the name of the user or by `#` and an
  id. A filter that is refused is said on the same page of the audit log, which keeps what was typed
  (FR-PRJ-026, FR-PRJ-033, FR-KBN-086, FR-IDN-036, FR-AUD-025, FR-AUD-030, FR-AUD-031).
- WEBSITE: the administration list of projects shows the number of members and the owners of each
  project (FR-PRJ-028).
- WEBSITE: each project has an administration page, at `/admin/projects/{project}`, for platform
  administrators only, whatever their role in the project. It shows the name, the id, the description and
  the members; the description and the members are edited there, and the project is deleted there or in
  the list. A row of the administration list of projects opens it, no longer the Overview page, which
  `Open project` opens (FR-PRJ-036 to FR-PRJ-041).

### Changed

- WEBSITE: the lists of Sprints and Releases have the look and the behaviour of the Work Item list: they
  fill the whole width, each Sprint or Release is a row of two lines that opens its page, and the menu
  opens them with the newest first. A Sprint or a Release is created and edited from the list in a
  dialog; after a change the list is shown again at the same address. The pages of a Sprint and of a
  Release still edit in place (FR-SPR-040 to FR-SPR-051, FR-REL-032 to FR-REL-035).
- WEBSITE: the lists of tags and members have the same look. A tag is created and edited, and a member
  added and their role changed, in a dialog; a click on a row opens the dialog that edits it, for who
  may do it. The rows of the members show the photo (FR-TAG-023 to FR-TAG-026, FR-ACC-029 to
  FR-ACC-034).
- WEBSITE: the lists of the administration (projects, users, audit log), the audit log of a project, the
  projects, the boards and the CLI tokens have the same look too: they fill the whole width, in rows of
  two lines. A project is created in a dialog, in which the owners chosen stay visible; the actions of a
  user and the revocation of a token ask for a confirmation; and after a change the list is shown again
  at the same address (FR-PLT-041 to FR-PLT-044, FR-PRJ-024 to FR-PRJ-035, FR-IDN-035 to FR-IDN-040,
  FR-AUD-025 to FR-AUD-029, FR-KBN-086 to FR-KBN-089, FR-AUTH-072 to FR-AUTH-074).
- WEBSITE: the audit logs show the newest entries first when no order is chosen; before, they showed the
  oldest first. The WEB API and the CLI still give the oldest first. A saved address with a page and no
  order now counts that page from the newest (FR-AUD-023).
- WEBSITE: the CLI tokens are listed with the newest first (FR-AUTH-072).
- WEBSITE: the page on which an administrator edits the profile of a user shows the navigation of the
  administration, with `Users` as the current entry (FR-PLT-041, FR-IDN-038).
- WEBSITE: only a platform administrator can open the administration list of projects; any other user is
  refused, as in the other pages of the administration (FR-PRJ-024).
- WEBSITE, WEB API and CLI: the list of the members of a project is ordered by name, without letter
  case and accents, no longer by the order in which they were added; the list of tags is ordered by
  name and then by value, a tag without a value first, no longer by id. `order=desc` reverses both.
  A saved address of a page of these lists can show other items (FR-ACC-028, FR-TAG-022).
- WEBSITE, WEB API and CLI: the boards of a project are listed by name, without letter case, no longer
  by id. `order=desc` reverses it (FR-KBN-085).
- WEBSITE: in the lists of Sprints, Releases, tags and members, the place in the list and the row with
  the focus are kept after a change and with Back and Forward; a dialog that asks for a confirmation
  names the item; and a dialog that creates or edits opens on its first field. After a creation the
  focus goes to the new row.
- WEBSITE: the form that adds a member opens with the role `viewer` chosen, no longer `owner`. The
  WEB API and the CLI still require the role (FR-ACC-032).
- WEBSITE: the activity of the Work Item page shows the oldest first when no order is chosen; before,
  it showed the newest first. The order control still offers both, and the address carries
  `activity_order=desc` for the newest first. A saved address with a page of the activity and no order
  now counts that page from the oldest, so it shows other items; one with `activity_order=asc` shows
  the same items as before (FR-VIEW-082, FR-VIEW-083).

### Fixed

- WEBSITE: on the Work Item page, with the oldest first, the pagination block of the activity stood
  after the form that adds a comment. It now stands at the end of the list, before the form
  (FR-PLT-027, FR-VIEW-084).
- WEBSITE: a project named `new` could not be deleted, because its address was that of the form that
  creates a project. That form has now an address of its own (FR-PRJ-036).

## [0.2.1] - 2026-12-29

Faster work of many users on one project, faster lists of large projects and a CLI that starts with
much less CPU. No operation, option or answer of the WEBSITE, the WEB API or the CLI changes. The
server migrates every project database at its first start; take a backup before. Release notes, with
the costs and the upgrade steps: [docs/releases/v0.2.1.md](docs/releases/v0.2.1.md).

### Changed

- Server: many users can move, create, close and tag the Work Items of one project at the same time;
  before, each of these operations waited for the one before it to end. An operation now locks only the
  board columns that its card enters or whose cards it orders, at its end. Creating, changing or
  deleting a board, its columns and their WIP limits included, deleting a tag and changing the name or
  the value of a tag now run alone in the project: they wait for the writes in progress, and the next
  writes wait for them (rmp #303).
- Server: the lists of a large project answer sooner, with the same exact totals: the audit log, the
  open Work Items, a filtered board, the Gantt chart and the members. The server migrates every
  project database at its first start (project migration 5) (rmp #304).
- CLI: a command that connects over `https` uses much less CPU: 4.8 ms instead of 62.5 ms on a
  Raspberry Pi 5. The checks of the server certificate, the TLS versions and the key exchange are
  unchanged (rmp #305).

### Fixed

- WEB API, CLI and WEBSITE: the order of the cards of a column could not be changed while other users
  worked on the board: the request ended in 503 `RETRY_EXHAUSTED`. It now waits its turn and succeeds
  (rmp #303, FR-KBN-025, FR-KBN-043).
- Server: two users who added blocking links at the same time could stop each other in the database,
  which the server resolved by doing the work again. The second one now waits. The same is corrected
  between the close of a Work Item and the deletion of its Sprint or Release, and between the change or
  deletion of a comment and the deletion of its Work Item (rmp #303, #306, FR-WI-023).

### Security

- CLI and server: the random generator of the TLS library takes its seed from the operating system
  only. Before, it also measured the timing of the processor at each start. On a processor without a
  random number instruction, such as that of a Raspberry Pi 5, the seed no longer has two independent
  sources ([security.md](docs/technical-spec/security.md#random-source-of-tls)) (rmp #305).

## [0.2.0] - 2026-12-28

Work Item assignees, GitLab-style Kanban boards, Work Item list and Work Item page, a filter shared by
the list and the boards, bulk edit, and numbered pagination. The WEB API and the CLI have breaking
changes: upgrade the server and every CLI together. The server migrates every project database at its
first start; take a backup before. Release notes, with the upgrade steps:
[docs/releases/v0.2.0.md](docs/releases/v0.2.0.md).

### Added

- WEBSITE, WEB API and CLI: a Work Item can have an assignee: a user who holds the `owner` or
  `member` role in the project. It can be given when the Work Item is created, and changed or cleared
  at any moment, also on a closed Work Item. A user who loses the role or is deactivated stays the
  assignee until someone changes it. The WEB API takes and gives `assignee`, a user id or an e-mail
  address on input; the CLI has `planner wi assign`, `planner wi unassign` and
  `planner wi create --assignee`. A user who cannot be assigned is refused with
  `WI_ASSIGNEE_INELIGIBLE` (FR-WI-027 to FR-WI-038, FR-ACC-026).
- WEBSITE, WEB API and CLI: one filter for the Work Item list and the Kanban boards, by assignee, tag,
  Sprint, Release, kind and parent, by state on the list, and by a free text in the title. A field can
  be, not be or be one of the values given, and special values such as `None`, `Any`, `Me`, `Current`,
  `Unreleased` and `Released` are read. The WEBSITE has a filter bar as in GitLab, and keeps the
  filter in the address of the page; the WEB API takes `<field>`, `not[<field>]`, `or[<field>]` and
  `search`; the CLI takes `--<field>`, `--not-<field>`, `--or-<field>` and `--search` in
  `planner wi list`, `planner board show` and `planner board cards` (FR-VIEW-035 to FR-VIEW-048,
  FR-KBN-034).
- WEBSITE, WEB API and CLI: a tag column of a Kanban board can have a WIP limit, a whole number from 1
  to 65,535. It is advisory: a column above it is highlighted and nothing is refused. Every column
  gives the number of its cards. `PATCH …/boards/{id}/columns/{column_id}` and
  `planner board wip-limit` set and clear it (FR-KBN-035 to FR-KBN-039).
- WEBSITE: Kanban boards work as in GitLab: a board switcher with a search and the recent boards;
  columns that collapse, that are moved by dragging their header and that load more cards on scroll;
  `Create list` and `Remove list`, which change only that column and keep the changes made meanwhile
  to the others; a focus mode; cards that can be reached and moved between with the keyboard; a
  choice of a tag on a card that filters by it; and Esc, which cancels a drag. The browser remembers,
  for each project, the last board and its filter, and `Boards` opens it (FR-KBN-040, FR-KBN-041,
  FR-KBN-045 to FR-KBN-064, FR-KBN-070).
- WEBSITE: choosing a card of a board opens its Work Item in a drawer beside the board: its parent,
  title, state, description, progress, assignee, tags, planned end, Sprint, Release and comments, and
  a notice when an open Issue blocks it. The assignee, the Sprint, the Release and the tags are saved
  as soon as they are chosen; the other fields each have their own `Save`, and only what was changed
  is saved. Text not saved is kept as a draft in the browser until the user signs out. When the drawer
  closes, the board follows the changes with no reload. It can be used with the keyboard alone, and
  fills the window on a phone (FR-KBN-044, FR-KBN-052, FR-KBN-073 to FR-KBN-082).
- WEBSITE: a `+` at the top of every board column except `closed` creates a Work Item in that column,
  in a dialog with the mandatory fields only: kind, title and description (FR-KBN-042, FR-KBN-066,
  FR-KBN-067).
- WEB API and CLI: a Work Item can be created with its tags, `tags` and `planner wi create --tag`, all
  or nothing (FR-WI-039); a card can be sent to the start or the end of its column, `wiid` with
  `place`, and `planner board reorder --place` (FR-KBN-043).
- WEBSITE, WEB API and CLI: the list of the members of a project gives the e-mail address of each
  (FR-ACC-027).
- WEBSITE: every form has a `Cancel` action, and closing or reopening a Work Item, activating or
  closing a Sprint, releasing a Release, making a user an administrator, reactivating a user and
  signing out ask for a confirmation. The role of a member is saved with `Save`, no longer when it is
  selected (FR-PLT-011 to FR-PLT-022).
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

- **Breaking (WEB API):** the parameter `title` of the Work Item list is now `search`; `title` is
  refused with 400 `VALIDATION_FAILED`, `UNKNOWN_FIELD`. `planner wi list --title` is still read, as
  `--search`, where `#` and digits select the Work Item of that id (FR-VIEW-041).
- **Breaking (WEB API and CLI):** a filter of the Work Item list or of a board that names a Sprint, a
  Release or a parent that the project does not have is refused with 404 `NOT_FOUND`, with
  `filter_value`, instead of giving an empty result (FR-VIEW-045).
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
  as `"12"`, is accepted. So it is for `sprint` and `release` of the Gantt chart (FR-PLT-036,
  FR-VIEW-006).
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
  a success: `role` of a member of a project, `kind`, `title` and `desc` of a Work Item, `text` of a
  comment, `name` of a tag, `name`, `startdt` and `enddt` of a Sprint, and `name` of a Release and of a
  board. A member left out still changes nothing, and `null` still clears the others (FR-PLT-038).
- **Breaking (WEB API):** every paged list, the cards of a board column included, is read by
  `limit` (1 to 200, default 50) and `offset` (default 0), and answers
  `{"items", "total", "limit", "offset"}`. An `offset` at or beyond `total` gives no items and
  the correct `total` (FR-PLT-023 to FR-PLT-026).
- **Breaking (WEB API):** a `limit` that is not a whole number is refused with
  `VALIDATION_FAILED` instead of `INVALID_REQUEST`. Every refused `limit` or `offset` is an
  `errors` entry with the `value` given and the requirement FR-PLT-024.
- **Breaking (CLI):** every command that returns a paged list takes `--limit` and `--offset`, and
  outputs `items`, `total`, `limit` and `offset` (FR-CLI-022).

#### Other changes

- Local development environment: `dev/compose.yaml` runs MariaDB only, no longer Keycloak. The identity
  provider is the quality environment's, with a client and accounts asked of its administrator
  ([CONTRIBUTING.md](CONTRIBUTING.md#local-environment)). The automatic tests start their own.
- The image builds with `lld`, which the `Dockerfile` installs; a build on aarch64 Linux outside the
  image needs it on the machine.
- WEB API and WEBSITE: a query parameter that a route does not have is refused with 400
  `INVALID_REQUEST` on every route. The WEB API ignored it on the routes that take none, and the
  WEBSITE on some of its pages; a page also took the first of a parameter given twice, and an upload
  of a photo any other field (FR-PLT-034, FR-PLT-035).
- WEBSITE, WEB API and CLI: an Epic or a Feature sent to a closed Sprint, or an Issue sent to a
  released Release, is refused for its kind (`SPR_KIND_NOT_ALLOWED`, `REL_KIND_NOT_ALLOWED`) in
  every operation. The creation and the edit named the closed Sprint or the released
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
- WEBSITE: the board dialogs show every tag as a coloured label, as on the cards: the tags offered
  and the tag chosen in `Create list`, `Configure` and the form that creates a board, and the tag
  of the column in the title of the dialog that creates a Work Item (FR-KBN-072).
- WEBSITE: the Work Item list takes the whole page, as the boards do. Each Work Item is a row with
  its main fields only: kind, title, id, Sprint, planned end, tags, open blocking Issues and
  assignee. `Open`, `Closed` and `All` show their counts and switch the list, one control switches
  between the newest and the oldest first, and the order is kept when the filter changes. Choosing
  a row opens the Work Item in the same drawer as on a board; the row follows each change at once,
  and the list and its counts when the drawer closes. `New Work Item` opens in a dialog, and
  `Work Items` in the navigation opens the list on the open Work Items, the newest first
  (FR-VIEW-049 to FR-VIEW-064).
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
- Dependencies updated to their newest versions, except `tokio` (1.54.2; 1.55.0 has an open
  regression), `testcontainers` (0.28.0, tests only; a licence of 0.29 is not allowed), `rsa`
  (0.9.10, required by `openidconnect` 4.1.0) and the indirect `generic-array` and `matchit`.
- WEBSITE: a refusal names what caused it, as the WEB API does: the open children, the blocking
  Issues, the closed Sprint, the role needed and the others, by their id (FR-PLT-010, FR-PLT-034).

### Removed

- **Breaking (WEB API and CLI):** keyset pagination: the `after` parameter, the `next` member, the
  `--after` option and the error code `BOARD_CURSOR_STALE`.
- WEBSITE: on the Work Item page, the form that edited all the fields together, replaced by editing in
  place (FR-VIEW-073).

### Fixed

- WEBSITE: an e-mail address of a profile is sent as typed; the browser rewrote one with letters such as
  `ü` in its domain (FR-PLT-034).
- WEBSITE: the deletion of a comment and the list of comments give the refusal that the WEB API gives,
  with the same role named, also to a user without a role and in a project that does not exist
  (FR-PLT-034, FR-ACC-024).
- WEBSITE: an `order` with spaces around it in the address of a list is kept by the links of its pages,
  and the Work Item list applies it, as the WEB API does (FR-PLT-034).
- CLI: a tab or a line break in a value that goes into an address, such as the tag of `planner wi tag`,
  is sent, no longer removed; a number written with zeros before it, such as `007`, is named so in a
  refusal (FR-PLT-034).
- WEBSITE, WEB API and CLI: a date before 1000-01-01, such as `0026-12-01` for a year typed as 26, or
  after 9999-12-31 is refused in every field that takes a date, with `VALIDATION_FAILED` and
  `OUT_OF_RANGE`, instead of an internal error. The refusal names the field and states the dates
  accepted, in the new member `accepted` on the WEB API and the CLI (FR-PLT-037).
- WEBSITE, WEB API and CLI: naming cards in the order that they already have no longer writes an entry
  in the audit log (FR-KBN-025, FR-AUD-017).
- WEBSITE: `New Work Item` with a parent that admits no child says which kinds admit one (FR-WI-016).
- WEB API: the project read or changed has its own name in the answer, also when the address has spaces
  around it, and so do the addresses given in `Location`; on the WEBSITE, those it sends the browser to.
- WEBSITE: a card moved while someone else changed the order of the cards stayed where it was dropped
  until the page was loaded again; the board now takes the order that the server gives (FR-KBN-043).
- WEBSITE: the parts of a change in the audit log are apart: `state planned → active`, not
  `stateplanned→active`.
- WEBSITE: after a card is moved, the board shows what was stored: the columns that hold the card, its
  place and its tags. It was wrong for a Work Item with the tags of several columns, for a move out of
  `closed` and on a filtered board (FR-KBN-004 to FR-KBN-006, FR-KBN-019, FR-KBN-034).
- WEBSITE: a double click on `Add comment` no longer stores
  the comment twice. The confirm button of every form that saves without a page load now waits for
  the answer.
- WEBSITE: a start date-time on the exact minute, such as 09:15, is accepted. It was refused, and
  blocked every later save in the edit form of that Work Item.
- WEBSITE: a Kanban board no longer makes the page scroll sideways on a phone.
- WEBSITE: icons are visible on every page when the system uses a high-contrast (forced colours)
  theme.
- WEBSITE: on the pages of a Sprint and of a Release, the table no longer makes the page scroll
  sideways on a phone, and a long name without spaces wraps in the heading.
- WEBSITE: a refused drag on a Kanban board shows its error instead of a whole page inside the board
  page.
- WEBSITE: a double click on the confirm button of a dialog sends one request, and dropping a card on a
  column that is no longer on the board says so. The `NOT_FOUND` of a column that is not on the board
  cites a requirement on card moves and column orders, in the WEB API too (UC-KBN-001, FR-KBN-025).

### Security

- WEBSITE: with OpenID Connect Discovery, an ID token signed with a symmetric algorithm (HS256, HS384
  or HS512) is always refused, also when the identity provider advertises it. The algorithms accepted
  are RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA, among those advertised; with
  endpoints configured by hand, where only RS256 was accepted, all of them are (FR-IDN-024).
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
- Views: the Work Item list (filters by Sprint, Release and parent and, in the WEB API and the CLI
  only, by kind, title and state), Kanban boards, the Gantt chart, and, on the WEBSITE, the project
  Overview with its open Work Item tree and Task progress.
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
