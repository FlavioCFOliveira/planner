---
title: Kanban boards
status: draft
last-reviewed: 2026-12-27
related: [tags.md, closing-rules.md, work-items.md, project-views.md, actors-and-roles.md, cli.md, overview.md, audit-log.md, multi-project.md, users-and-identity.md, sprints.md, releases.md]
---

# Kanban boards

## Overview

Kanban boards arrange a project's Work Items in columns. They follow GitLab issue boards, in look and behaviour, as far as the planner domain allows (BR-KBN-002, [Scope](#scope)). Columns between the first and the last are defined by [tags](tags.md); moving a card changes the Work Item's tags and, at the `closed` column, its open or closed state. On the WEBSITE, a board switcher moves between the boards of a project, and the WEBSITE remembers, for each browser and each project, the board last shown and its filter.

## Scope

In scope: the boards, columns, card moves and card order of this file, and, on the WEBSITE, a board interface adapted from GitLab issue boards with the same look and behaviour as far as the planner domain allows, decided by the user on 2026-12-10 (OQ-122 to OQ-138): the board switcher and the remembered board; the shared filter of the Work Item list and Kanban boards ([project-views.md](project-views.md#work-item-filter)); per-column counts and WIP limits; the content of cards; creating a Work Item from a column; moving a card to the start or the end of its column; the drawer; collapsed columns and focus mode; reordering, creating and removing columns from the board; loading further cards on scroll; and keyboard operation.

Out of scope, deferred by the user's directive of 2026-12-10: board scope, that is, a board configured to show only the Work Items of a Sprint, a Release, an assignee, a kind or a set of tags, as GitLab's configurable boards do (OQ-130); columns defined by an assignee, a Sprint or a Release, as GitLab's assignee, iteration and milestone lists (OQ-132); swimlanes; and dragging several cards at once. Not adopted: hiding the `open` or the `closed` column (OQ-131; BR-KBN-004 is kept), and a history of recent searches (OQ-127). GitLab features with no planner counterpart, such as weights, group boards and status lists, are not applicable.

## Functional Requirements

### Boards and columns

- FR-KBN-001: The system SHALL allow a project to have multiple Kanban boards, each configured with its own columns.
- FR-KBN-002: Every board SHALL have the column `open` as its first column and the column `closed` as its last column.
- FR-KBN-003: The system SHALL allow the users named in FR-KBN-016 to choose the intermediate columns of a board, each defined by one tag (for example `open`, `tag1`, `tag2`, `closed`).
- FR-KBN-022: Every board SHALL have a `name` of 1 to 200 characters of any Unicode text. IF a board is created or edited without a `name`, or with the `name` of another board of the same project, THEN the system SHALL refuse the request. Two names that differ only in letter case, or only in accents or other diacritics, SHALL be treated as equal (for example, `Delivery` and `delivery`, or `Versão` and `Versao`).
- FR-KBN-023: Users with the `owner` role and platform administrators SHALL set the order of a board's intermediate columns.
- FR-KBN-016: Board configuration (creating, changing and deleting boards and their columns) is a project setting; only users with the `owner` role and platform administrators SHALL be able to perform it ([actors-and-roles.md](actors-and-roles.md)).
- FR-KBN-020: IF a request would give a board two columns defined by the same tag, THEN the system SHALL refuse it.
- FR-KBN-024: A board SHALL have at most 50 tag columns (the intermediate columns of FR-KBN-003), in addition to the `open` and `closed` columns. IF a request would give a board more than 50 tag columns, THEN the system SHALL refuse it.
- FR-KBN-017: WHEN the tag that defines a column is deleted, the system SHALL remove that column from its board ([tags.md](tags.md)). WHEN that tag is edited, the column SHALL remain.

### Column contents

- FR-KBN-004: The `open` column SHALL show the open Work Items (empty `closeddt`) that have none of the board's column tags.
- FR-KBN-005: Each tag column SHALL show every open Work Item that has that column's tag. An open Work Item that has the tags of several columns of the same board SHALL appear in each of those columns.
- FR-KBN-006: The `closed` column SHALL show the closed Work Items.
- FR-KBN-034: A board SHALL be filterable by the filter of FR-VIEW-035 to FR-VIEW-048, without its `state` field (FR-VIEW-042), through the WEBSITE, the WEB API and the CLI. WHERE a filter is applied, each column, `open` and `closed` included, SHALL show only the cards that it shows without the filter (FR-KBN-004 to FR-KBN-006) and whose Work Item satisfies the filter. The filter SHALL apply to every load of the cards of a column (FR-KBN-050) and to the count of each column (FR-KBN-035). A filter SHALL change only which cards the board shows (BR-KBN-006). Decided on 2026-12-10 by the user's directive of that date (OQ-123).

### Board list

- FR-KBN-027: WHEN the WEB API or the CLI lists a project's boards, it SHALL give, for each board, its columns in board order, and for each tag column the whole tag that defines it: at least its `name`, its `value` when set and its `color` when set ([tags.md](tags.md#inputs--outputs)), not only an identifier of the tag. The `open` and `closed` columns have no tag (BR-KBN-001) and SHALL be given by name. Decided by the user on 2026-12-07, from friction F5 of [cli-agent-run.md](../benchmarks/cli-agent-run.md).

### Card order

- FR-KBN-015: The system SHALL let users with the `owner` or `member` role, and platform administrators, order cards manually within each column of each board, and SHALL persist that order. Each manual reordering SHALL be recorded in the project audit log as a `modify` entry with `entity` `board`. A reordering follows FR-KBN-025; a request that names no card is not a reordering and is not recorded.
- FR-KBN-025: A request to reorder the cards of a column SHALL name a subset of that column's cards, in their new relative order. IF the request names no card, THEN the system SHALL change nothing, SHALL NOT renumber the column's positions, and SHALL append no audit entry; such a request is not a reordering. The system SHALL place the named cards, in that order, in the places in the column's order that those same cards already occupy, so that the set of places they occupy does not change, and every card of the column that the request does not name SHALL keep its place in the column's order. After the reorder, the system SHALL number the positions of the column's cards consecutively from 1 to n, where n is the number of cards in the column, following the column's order; the stored position number of a card that the request does not name can therefore change, while its place relative to the other cards that the request does not name does not. IF the request names a card that is not in the column, or names a card more than once, THEN the system SHALL refuse it. A refusal because the request names a card that is not in the column SHALL state that reason and name the Work Item `id` of every named card that is not in the column; a refusal because the request names a card more than once SHALL state that reason and name the Work Item `id` of every card named more than once (FR-PLT-010). The content of these refusals was decided by the user on 2026-12-09. This lets a client reorder a column it has loaded only in part.
- FR-KBN-021: WHEN a card enters a column, for any reason (a move, a new Work Item, a tag change or a change of state made outside the board), the system SHALL place it at the bottom of that column, unless a move names a position in its target column (FR-KBN-026). This automatic placement SHALL NOT be recorded as a change to the board; the change that caused it is recorded as a `modify` entry with `entity` `workitem` (FR-AUD-014).
- FR-KBN-043: A request to reorder the cards of a column MAY, instead of naming cards in their new order (FR-KBN-025), name one card of the column and either `start` or `end`. The system SHALL then place that card first (`start`) or last (`end`) in the column's order, whether or not the client has loaded the whole column, every other card of the column keeping its place relative to the others, and SHALL number the positions of the column's cards consecutively from 1 to n. Such a request is a manual reordering under FR-KBN-015: it requires the same permission and is recorded in the same way. WHERE the card named is already first (`start`) or last (`end`), the system SHALL change nothing and SHALL append no audit entry. IF the card named is not in the column, THEN the system SHALL refuse the request as FR-KBN-025 states for a card that is not in the column. The WEBSITE SHALL offer `Move to start` and `Move to end` on each card to the users who may reorder cards; the WEB API and the CLI SHALL offer the same request (FR-CLI-005). Decided on 2026-12-10 by the user's directive of that date (OQ-134); the absence of change when the card is already in place follows FR-WI-034.

### Moving cards

- FR-KBN-007: The system SHALL allow a card to be moved from any column to any other column. The source column is the column the card is moved from: the column the move request names, or, when the request names none, the column determined by FR-KBN-029.
- FR-KBN-008: WHEN a card is moved from a tag column to another tag column, the system SHALL remove the source column's tag and add the target column's tag.
- FR-KBN-009: WHEN a card is moved from `open` to a tag column, the system SHALL add the target column's tag.
- FR-KBN-010: WHEN a card is moved from a tag column to `open`, the system SHALL remove the source column's tag.
- FR-KBN-011: WHEN a card is moved from any column to `closed`, the system SHALL remove the source column's tag, if any, and close the Work Item, which sets `closeddt` to the UTC date and time of the move (FR-WI-007).
- FR-KBN-012: WHEN a card is moved from `closed` to any column, the system SHALL reopen the Work Item (clear its `closeddt`) and add the target column's tag, if any.
- FR-KBN-013: IF a card is moved to `closed` and the Work Item cannot be closed under [closing-rules.md](closing-rules.md), THEN the system SHALL refuse the move. The refusal SHALL carry the data that FR-CLS-001 names for a refused close: the `id` of every open child of the Work Item under BR-CLS-001, or the `id` of every open Issue that blocks it under BR-CLS-002 (FR-PLT-010). The content of the refusal was added on 2026-12-09 under the user-approved FR-PLT-010 principle.
- FR-KBN-014: IF a card is moved out of `closed` and the Work Item cannot be reopened under FR-CLS-002, FR-CLS-003 or FR-CLS-006, THEN the system SHALL refuse the move. A refusal under FR-CLS-002, FR-CLS-003 or FR-CLS-006 SHALL carry the data that requirement names for a refused reopen.
- FR-KBN-019: A move SHALL change only the tags named in FR-KBN-008 to FR-KBN-012. Every other tag of the Work Item, including the tags of other columns of the same board, SHALL remain.
- FR-KBN-026: A request to move a card MAY name a position in the target column, for any target column, `open` and `closed` included. A position SHALL name one card of the target column, the neighbour, and whether the moved card goes immediately before or immediately after it. WHEN a move that names a position makes the card enter the target column, or is made to a target column in which the card already appears (FR-KBN-005), the system SHALL place the card at that position as part of the move, and the other cards of the target column SHALL keep their order. IF, when the move is applied, the neighbour is not a card of the target column, or is the moved card itself, THEN the system SHALL apply the move all the same and SHALL place the card at the bottom of the target column; it SHALL NOT refuse the move for that reason. After the placement, the system SHALL number the positions of the target column's cards consecutively from 1 to n, where n is the number of cards in the column, following the column's order. The placement is part of the move: it SHALL NOT be recorded as a change to the board, and the move is recorded as a `modify` entry with `entity` `workitem` (FR-AUD-014). Naming a position SHALL require no permission beyond the permission to move the card. A move without a position to a target column in which the card already appears SHALL leave the card's place in that column unchanged. A refused move (FR-KBN-013, FR-KBN-014) SHALL change no position. The position applies to the target column only: any other column the card enters as a consequence of the move follows FR-KBN-021, and IF the card is not in the target column after the move (BR-KBN-003), THEN the position SHALL have no effect. Because the neighbour is a card rather than an absolute index, a client that has loaded the target column only in part can name a position (as with FR-KBN-025).
- FR-KBN-028: WHEN a move is applied through the WEB API or the CLI, the response SHALL return the moved card's Work Item as it stands after the move, with the same content as reading that single Work Item, tags and `closeddt` included. Decided by the user on 2026-12-07, from friction F6 of [cli-agent-run.md](../benchmarks/cli-agent-run.md).
- FR-KBN-029: A request to move a card MAY omit the source column. WHEN it does, the system SHALL use as source column the column of that board in which the card appears (FR-KBN-004 to FR-KBN-006). Decided by the user on 2026-12-07, from friction F8 of [cli-agent-run.md](../benchmarks/cli-agent-run.md).
- FR-KBN-030: IF a move request omits the source column and the card appears in more than one column of that board (FR-KBN-005), THEN the system SHALL refuse the move, SHALL change nothing, and the refusal SHALL state that the source column is ambiguous and name the columns in which the card appears. IF a move request omits the source column and the card appears in no column of that board, THEN the system SHALL refuse the move, SHALL change nothing, and the refusal SHALL state that the card is in no column of that board. Under BR-KBN-004 the second case does not arise for a Work Item of the project; the rule was decided by the user on 2026-12-07 and is kept as a safeguard.
- FR-KBN-031: IF a move request names a source column in which the card does not appear (FR-KBN-004 to FR-KBN-006), THEN the system SHALL refuse the move and SHALL change nothing, and the refusal SHALL state that the card is not in that column and name the Work Item `id` of the card (FR-PLT-010). The refusal and its content were decided by the user on 2026-12-09 (OQ-116); it makes explicit the precondition of UC-KBN-001. Ignoring the named source column and using the column of FR-KBN-029 instead was considered and rejected.

### Column count and WIP limit

Decided on 2026-12-10 by the user's directive of that date (OQ-129); the points that the directive did not settle were taken under it as the option closest to GitLab (OQ-143, OQ-149).

- FR-KBN-035: The header of each column of a board SHALL show the number of cards that the column holds after the filter of FR-KBN-034, counting every such card, whether or not the WEBSITE has loaded it (FR-KBN-050). The WEB API and the CLI SHALL give this number for each column of a board that they return.
- FR-KBN-036: The users named in FR-KBN-016 SHALL be able to set, change and clear a WIP limit for each tag column of a board, through the WEBSITE, the WEB API and the CLI. A WIP limit SHALL be a whole number of at least 1; its technical maximum is left to the technical specification. A tag column SHALL have no WIP limit until one is set. IF a request would set a WIP limit on the `open` or the `closed` column, or a WIP limit that is not a whole number of at least 1, THEN the system SHALL refuse it, and the refusal SHALL state the rule broken (FR-PLT-010). The WIP limit is part of the board configuration (FR-KBN-016, FR-ACC-008). WHEN a tag column is removed (FR-KBN-017, FR-KBN-049), its WIP limit SHALL be removed with it.
- FR-KBN-037: WHERE a tag column has a WIP limit, its header SHALL show the count of FR-KBN-035 together with the limit, written `<count>/<limit>` (for example `4/5`). WHERE the count is greater than the limit, the header SHALL show that the WIP limit is exceeded, highlighted in red on the WEBSITE and stated in text. The comparison SHALL use the count after the filter (FR-KBN-035). The WEB API and the CLI SHALL give, for each tag column of a board that they return or list (FR-KBN-027), its WIP limit or that it has none, and whether its count exceeds it.
- FR-KBN-038: A WIP limit SHALL be advisory. The system SHALL NOT refuse, alter or delay a move, a reorder, the creation of a Work Item, a change of tags or any other operation because the operation makes, or leaves, the count of a column greater than its WIP limit (BR-KBN-005).
- FR-KBN-039: WHEN a WIP limit is set, changed or cleared, the system SHALL append to the project audit log a `modify` entry with `entity` `board`, whose `changes` list the WIP limit of that column, naming the tag that defines the column, with its previous and its new value, an absent value standing for no WIP limit (FR-AUD-017, FR-AUD-018).

### Cards

Decided on 2026-12-10 by the user's directive of that date (OQ-133).

- FR-KBN-040: On the WEBSITE, each card SHALL show, for its Work Item: its `id`, written `#<id>`; its `kind`, as an icon whose text alternative is the `kind`; its `title`, as a link to the Work Item's item page (FR-PRJ-013); each of its tags, shown as the tag's written form in the tag's `color` when set; its assignee, as the user's `photo`, or a placeholder when the user has none, with the name to display (FR-IDN-021) as its text, or that it has no assignee (FR-WI-037); the `name` of its Sprint, when it has one; the `name` of its Release, when it has one; its `planend`, when set, shown as overdue, in red and stated in text, WHERE `planend` is earlier than the current UTC date (FR-PLT-005) and the Work Item is open; WHERE at least one open Issue blocks it (FR-WI-009), that it is blocked, with the number of open Issues that block it; and WHERE it has at least one child (FR-WI-015), its child progress, written `<closed>/<total>`, where `<total>` is the number of its children and `<closed>` the number of those children that are closed. A card SHALL NOT show an element whose field its Work Item lacks, except the assignee, which follows FR-WI-037.
- FR-KBN-041: WHEN the user chooses a tag shown on a card, the WEBSITE SHALL show the same board with the token `tag` `=` that tag's written form added to the filter applied, keeping every other token and the free text of that filter (FR-VIEW-035). WHERE the filter already holds that token, the WEBSITE SHALL show the board with the filter unchanged.

### Creating a Work Item from a column

Decided on 2026-12-10 by the user's directive of that date (OQ-135).

- FR-KBN-042: On the WEBSITE, each column of a board except `closed` SHALL offer, to the users who may create Work Items (FR-ACC-004, BR-ACC-003), a control that opens, in that column, a form to create a Work Item. The form SHALL ask for every field that a creation requires (FR-WI-005) and SHALL offer the confirm action and the Cancel action of FR-PLT-015. WHEN the form is confirmed in a tag column, the system SHALL create the Work Item with the tag that defines that column, in the same operation, under FR-WI-039; WHEN it is confirmed in `open`, the system SHALL create the Work Item with no tag. IF the creation is refused, including because the column's tag no longer exists, THEN the system SHALL create nothing. The card of the new Work Item enters the column under FR-KBN-021. Users with the `viewer` role SHALL NOT be offered the control. The `closed` column offers no such control, because a Work Item is created open.

### Board page on the WEBSITE

Decided on 2026-12-10 by the user's directive of that date (OQ-128, OQ-137, OQ-138, and the board interface items of the directive); the points that the directive did not settle were taken under it as the option closest to GitLab (OQ-147, OQ-148).

- FR-KBN-044: On the WEBSITE, WHEN the user chooses a card anywhere other than on its title, its tags or its other controls, the WEBSITE SHALL open a drawer on the right side of the board that shows the card's Work Item with the content and the editing controls of its item page (FR-PRJ-013), each control offered within the user's permissions. While the drawer is open, the board SHALL stay visible and usable; choosing another card SHALL show that card's Work Item in the drawer. The drawer SHALL close through its close control and through the Esc key. The title of a card SHALL open the Work Item's item page (FR-KBN-040). WHEN a change made in the drawer is saved, the WEBSITE SHALL update the content of that Work Item's cards on the board; a change that alters the columns in which the Work Item appears SHALL take effect on the board when the board is next shown.
- FR-KBN-045: On the WEBSITE, the user SHALL be able to collapse each column of a board to a narrow strip that shows only the column's title and its count (FR-KBN-035, FR-KBN-037), and to expand it again. The WEBSITE SHALL remember, for each browser, which columns of each board are collapsed, and SHALL show those columns collapsed whenever the board is shown on that browser. Collapsing or expanding a column SHALL change nothing on the server and SHALL NOT be recorded in the audit log.
- FR-KBN-046: Each board page of the WEBSITE SHALL offer a focus mode control. WHILE focus mode is on, the board page SHALL hide the WEBSITE's navigation, the project switcher and the page header, so that the board, the board switcher, the filter bar and the focus mode control fill the window. The WEBSITE SHALL remember, for each browser, whether focus mode is on, and SHALL apply it to every board page shown on that browser until the user turns it off. Focus mode SHALL change nothing on the server.
- FR-KBN-047: On the WEBSITE, the users named in FR-KBN-016 SHALL be able to change the order of the tag columns of a board by dragging the header of a tag column to another place among the tag columns. The new order SHALL be saved as the order of FR-KBN-023, as a change of the board configuration. The `open` and `closed` columns SHALL NOT be draggable and SHALL stay first and last (FR-KBN-002). Other users SHALL NOT be able to drag columns.
- FR-KBN-048: Each board page of the WEBSITE SHALL offer, to the users named in FR-KBN-016, a `Create list` control, which lets them choose a tag of the project that defines no column of the board and adds a tag column defined by that tag after the last tag column of the board. FR-KBN-020 and FR-KBN-024 SHALL apply.
- FR-KBN-049: On the WEBSITE, each tag column SHALL offer, to the users named in FR-KBN-016, a `Remove list` action, which removes that column from the board after the confirmation dialog of FR-PLT-019. Removing a column SHALL NOT delete its tag and SHALL NOT remove the tag from any Work Item; the open Work Items that have none of the board's remaining column tags then appear in `open` (FR-KBN-004). The `open` and `closed` columns SHALL NOT offer this action (FR-KBN-002).
- FR-KBN-050: WHERE a column holds more cards than the WEBSITE shows at first, the WEBSITE SHALL load the next cards of that column automatically when the user scrolls to the end of the cards shown, and SHALL keep a control that loads them on request. The number of cards loaded at a time is left to the technical specification. Each load SHALL be a request with a limit and an offset in the card order of the column, and a column SHALL have no pagination block (FR-PLT-033). Amended by the user's decision of 2026-12-27 (OQ-152, OQ-153), which keeps loading on scroll.
- FR-KBN-051: WHILE the user drags a card or a column on the WEBSITE, the Esc key SHALL cancel the drag: the card or the column SHALL return to the place it had before the drag, and the WEBSITE SHALL send no request that changes state.
- FR-KBN-052: On the WEBSITE, each card SHALL be reachable with the keyboard. WHILE a card has the keyboard focus, the Up and Down arrow keys SHALL move the focus to the previous and to the next card of the same column; the Left and Right arrow keys SHALL move it to a card of the nearest column to the left and to the right that shows cards, at the same place in that column or, WHERE that column holds fewer cards, its last card; and the Enter key SHALL open the drawer of the focused card (FR-KBN-044).

### Board switcher

Decided on 2026-12-10 by the user's directive of that date (OQ-136); the points that the directive did not settle were taken under it as the option closest to GitLab (OQ-144, OQ-145).

- FR-KBN-053: Every board page of the WEBSITE SHALL offer a board switcher at the top left of the board, which shows the `name` of the board shown. When opened, the board switcher SHALL list the boards of the project, ordered by `name` compared without regard to letter case, with the board shown marked as the current board, and SHALL offer a search input that restricts the list to the boards whose `name` contains the text typed, compared without regard to letter case.
- FR-KBN-054: WHERE the project has more than 200 boards, the board switcher SHALL list the first 200 boards in the order of FR-KBN-053, and its search SHALL find the matching boards among all the boards of the project.
- FR-KBN-055: WHEN the user chooses a board in the board switcher, the WEBSITE SHALL show that board with the filter applied to the board the user leaves, unchanged. Every value of a filter designates an entity of the project (FR-VIEW-040), so the filter is valid on every board of the project.
- FR-KBN-056: The board switcher SHALL offer, after the list of boards and to the users named in FR-KBN-016 only, a `Create new board` entry, which opens the form that creates a board (FR-KBN-022).
- FR-KBN-057: The board switcher SHALL offer an `All boards` entry, which opens the board list page of the project; FR-KBN-061 SHALL NOT replace that page by the remembered board.
- FR-KBN-058: WHERE the project has more than 10 boards, the board switcher SHALL show, before the list of FR-KBN-053, a `Recent` section that lists up to 4 boards of the project, those last shown on that browser, the most recently shown first. A board that no longer exists SHALL NOT be listed.

### Remembered board

Decided on 2026-12-10 by the user's directive of that date (OQ-122). The form in which the browser keeps the remembered board is left to the technical specification.

- FR-KBN-059: The WEBSITE SHALL remember, for each browser and separately for each project, the remembered board: the board of that project last shown on that browser, together with the filter applied to it (FR-KBN-034). The WEBSITE SHALL keep it across visits and logins on the same browser, for one year after it was last updated. The remembered board SHALL be offered by the WEBSITE only: the WEB API and the CLI SHALL NOT use it (FR-CLI-006).
- FR-KBN-060: WHEN the WEBSITE shows a board page, including after the user applies, changes or clears the board's filter, it SHALL make that board, with the filter applied, the remembered board of that board's project. Loading further cards of a column, a move, a reorder, a refused request and an error SHALL NOT change the remembered board.
- FR-KBN-061: WHEN the user opens the board list page of a project (FR-PRJ-013), by any means other than the `All boards` entry of FR-KBN-057, including the project's navigation, the project switcher (FR-PRJ-019) and an address typed in the browser, and a board is remembered for that project on that browser, the WEBSITE SHALL show that board with the remembered filter instead, at an address that carries that filter (FR-VIEW-048). WHERE no board is remembered for the project, the WEBSITE SHALL show the board list page. Choosing a page in the page control of the board list page, or opening an address of the board list page that carries a page (FR-PLT-030), SHALL show that page, not the remembered board. This last rule was added on 2026-12-27 as a consequence of OQ-151 and OQ-157.
- FR-KBN-062: The address SHALL always prevail over the remembered board. WHEN the user opens the address of a board, the WEBSITE SHALL show that board with exactly the filter that the address carries, and with no filter WHERE the address carries none, whatever board and filter are remembered; that board and filter then become the remembered board (FR-KBN-060).
- FR-KBN-063: IF the remembered board no longer exists, or the user may not open it, THEN FR-KBN-061 SHALL show the board list page. IF a token of the remembered filter names a value that no longer designates an entity of the project (for example a deleted Sprint, Release, tag or Work Item), or is no longer valid under FR-VIEW-036 to FR-VIEW-044, THEN the WEBSITE SHALL drop that token without reporting it, SHALL show the board with the other tokens and the free text, and the address shown SHALL carry only those. FR-VIEW-045 SHALL NOT apply to a remembered filter.
- FR-KBN-064: IF the board shown and its filter would take more than 2,048 bytes in the form in which the technical specification has the browser keep them, THEN the WEBSITE SHALL remember the board without its filter, and SHALL NOT remember a shortened filter.

### Deprecated requirements

- FR-KBN-018 (DEPRECATED 2026-12-10): Superseded by FR-KBN-034. It required a board to be filterable by Sprint, by Release and by assignee.
- FR-KBN-032 (DEPRECATED 2026-12-10): Superseded by FR-KBN-034 and FR-VIEW-035 to FR-VIEW-045. It required the assignee filter, naming one user `id` or no assignee, to apply to every column of a board, combined with the Sprint and Release filters.
- FR-KBN-033 (DEPRECATED 2026-12-10): Superseded by FR-KBN-040. It required each card to show the assignee of its Work Item, or that it has none.

## Business Rules

- BR-KBN-001: The `open` column has no tag. Moving a card removes the tag of the column it was in and adds the tag of the column it moves to.
- BR-KBN-002: Board behaviour follows GitLab issue boards, in look and behaviour, as far as the planner domain allows; the deliberate differences are listed in [Scope](#scope). Amended on 2026-12-10 under the user's directive of that date; it previously stated that boards follow GitLab issue boards in every respect.
- BR-KBN-003: Because a closed Work Item keeps the tags of columns other than the source column (FR-KBN-019), moving it from `closed` to `open` places it in each tag column whose tag it still has, not in `open` (FR-KBN-004, FR-KBN-005).
- BR-KBN-004: Without a filter (FR-KBN-034), every Work Item of the project appears in at least one column of every board of the project: a closed Work Item in `closed` only (FR-KBN-006); an open Work Item with none of the board's column tags in `open` only (FR-KBN-004); an open Work Item with one or more of the board's column tags in each of those tag columns (FR-KBN-005). Only an open Work Item with the tags of two or more columns of the board appears in more than one column, and only for such a card is an omitted source column ambiguous (FR-KBN-030).
- BR-KBN-005: A WIP limit signals that a column holds more work than the team intends; it never prevents work from entering the column (FR-KBN-038), as in GitLab.
- BR-KBN-006: A filter is a view. The columns in which a Work Item appears, the transitions of a move, the source column determined for a move that omits it (FR-KBN-029, FR-KBN-030) and the order of the cards are those of the unfiltered board, so a move or a reorder made on a filtered board has the same effect as on the unfiltered board.
- BR-KBN-007: The remembered board and the boards of the `Recent` section only select among the boards and filter values that the user may see; they never grant access to a project or a board, and they never change a page whose address names a board (FR-KBN-062). Users who share a browser share its remembered boards; each of them is shown a remembered board only in a project that they can open, with stale tokens dropped (FR-KBN-063).

## Use Cases

### UC-KBN-001: Move a card

- Actor: user with the `owner` or `member` role, through the WEBSITE, or AI agent, through the CLI.
- Trigger: the actor moves a card to a target column, naming the source column or omitting it (FR-KBN-029), and optionally naming the position in the target column where the card is dropped (FR-KBN-026).
- Preconditions: the board exists and shows the card in the source column, when the source column is named.
- Main flow:
  1. WHEN the source column is omitted, the system determines it as the column of the board in which the card appears (FR-KBN-029).
  2. The system applies the transition rule for the source and target columns (FR-KBN-008 to FR-KBN-012).
  3. The card appears in the target column at the named position (FR-KBN-026), or at the bottom of the target column when the move names no position (FR-KBN-021).
  4. Through the WEB API or the CLI, the system returns the moved card's Work Item as it stands after the move (FR-KBN-028).
- Alternate flows:
  - 1a. The source column is omitted and the card appears in more than one column of the board: the system refuses the move, naming those columns, and nothing changes (FR-KBN-030).
  - 1b. The source column is named and the card does not appear in it: the system refuses the move, naming the card's Work Item `id`, and nothing changes (FR-KBN-031).
  - 2a. The target is `closed` and the closing rules are not met: the system refuses the move, naming the open children or the open blocking Issues, and nothing changes (FR-KBN-013).
  - 2b. The source is `closed` and the Work Item cannot be reopened: the system refuses the move and nothing changes (FR-KBN-014).
  - 3a. The named neighbour is no longer a card of the target column, or is the moved card itself: the system applies the move and places the card at the bottom of the target column (FR-KBN-026).
  - 3b. The card already appears in the target column: with a position, the card is placed at that position; without one, it keeps its place (FR-KBN-026).
- Postconditions: the Work Item's tags and state match the target column, and the target column's positions are numbered 1 to n when the move named a position.

Acceptance criteria:

- Given a board `open`, `doing`, `review`, `closed` and an open Work Item tagged `doing`, when its card is moved to `review`, then the Work Item loses `doing` and gains `review`.
- Given an open Work Item with none of the board's column tags, when its card is moved to `doing`, then it gains `doing`.
- Given an open Work Item tagged `review`, when its card is moved to `open`, then it loses `review`.
- Given an open Work Item tagged `doing` that meets the closing rules, when its card is moved to `closed`, then it loses `doing` and its `closeddt` is set to the UTC date and time of the move.
- Given a closed Work Item, when its card is moved to `review`, then its `closeddt` is cleared and it gains `review`.
- Given an open User Story with an open Task, when its card is moved to `closed`, then the move is refused and nothing changes.
- Given an open User Story #40 with open Tasks #41 and #42 and closed Task #43, when its card is moved to `closed`, then the refusal states BR-CLS-001 and names #41 and #42, and not #43; given an open Task #50 blocked by open Issue #51 and closed Issue #52, when its card is moved to `closed`, then the refusal states BR-CLS-002 and names #51, and not #52 (FR-KBN-013).
- Given an open Work Item tagged `doing` and `review`, then its card appears in both columns; when it is moved from `doing` to `closed`, then it loses `doing`, keeps `review` and is closed.
- Given a closed Task whose parent User Story is closed, when its card is moved to `open`, then the move is refused.
- Given a closed Task #11 whose parent User Story #10 is closed, when its card is moved to `open`, then the refusal states the rule of FR-CLS-002 and names #10 (FR-KBN-014).
- Given a board with a column defined by `doing`, when the owner adds a second column defined by `doing`, then the request is refused.
- Given a board with 50 tag columns besides `open` and `closed`, when the owner adds a 51st tag column, then the request is refused (FR-KBN-024).
- Given a column with three cards, when a fourth card is moved into it without a position, then it is placed at the bottom, and no audit entry with `entity` `board` is appended.
- Given a column with three cards, when a `member` manually moves the bottom card to the top, then an entry with `action` `modify` and `entity` `board` is appended.
- Given a user with the `member` role, when they add a column to a board, then the request is refused.
- Given a board named `Delivery`, when the owner creates another board named `Delivery` in the same project, then the request is refused.
- Given a board named `Delivery`, when the owner creates another board named `delivery` in the same project, or renames another board to `delivery`, then the request is refused.
- Given a board named `Versão`, when the owner creates another board named `Versao` in the same project, or renames another board to `Versao`, then the request is refused.
- Given a board `open`, `doing`, `review`, `closed`, when the owner reorders the intermediate columns, then the board shows `open`, `review`, `doing`, `closed`.
- Given a column holding cards A, B, C, D, E in that order, when a `member` reorders it naming only E, B in that order, then the column holds A, E, C, D, B (FR-KBN-025).
- Given a column holding cards A, B, C, D, E in that order, when a `member` reorders it naming only E, B in that order, then A, E, C, D, B hold positions 1, 2, 3, 4, 5 respectively, and A, C, D keep their places in the column's order (FR-KBN-025).
- Given a column holding cards A, B, C, when a `member` reorders it naming C, B, A, then the column holds C, B, A.
- Given a column holding cards A, B, C and a card X in another column, when a `member` reorders the column naming A, X, then the request is refused; when they name A, A, then the request is refused.
- Given a `doing` column holding Work Items #1, #2 and #3, and Work Items #7 and #8 in other columns, when a `member` reorders `doing` naming #2, #7, #8, then the request is refused, the refusal states that the named cards are not in the column and names #7 and #8, and not #2, and the column keeps its order; when the `member` reorders `doing` naming #3, #1, #3, then the request is refused, the refusal states that a card is named more than once and names #3, and not #1, and the column keeps its order (FR-KBN-025).
- Given a board `open`, `doing`, `review`, `closed` and an open Work Item #3 tagged `doing` only, when an AI agent moves its card from `review` to `closed`, then the move is refused, the refusal states that the card is not in `review` and names #3, and #3 keeps `doing` and stays open (FR-KBN-031).
- Given a column holding cards A, B, C, when a `member` sends a reorder request for it that names no card, then the column still holds A, B, C with unchanged positions, and no audit entry with `entity` `board` is appended (FR-KBN-015, FR-KBN-025).
- Given a board `open`, `doing`, `review`, `closed`, a `review` column holding cards A, B, C in that order, and an open Work Item X tagged `doing`, when X's card is moved to `review` immediately before A, then X loses `doing` and gains `review`, X, A, B, C hold positions 1, 2, 3, 4 respectively, and the only audit entry appended is a `modify` entry with `entity` `workitem` (FR-KBN-026).
- Given a `review` column holding cards A, B, C in that order and an open Work Item X tagged `doing`, when X's card is moved to `review` immediately after A, then the column holds A, X, B, C with positions 1, 2, 3, 4 (FR-KBN-026).
- Given a `review` column holding cards A, B, C, D, E in that order, of which a client has loaded only A, B, C, when X's card is moved to `review` immediately after C, then the column holds A, B, C, X, D, E with positions 1 to 6 (FR-KBN-026).
- Given a `review` column holding cards A, B, C in that order, when X's card is moved to `review` without a position, then the column holds A, B, C, X (FR-KBN-021).
- Given a `review` column holding cards A, B, C in that order, and card B moved out of `review` by another user before X's move is applied, when X's card is moved to `review` immediately before B, then the move is applied, X gains `review`, and the column holds A, C, X with positions 1, 2, 3 (FR-KBN-026).
- Given a `closed` column holding cards A, B and an open User Story with an open Task, when the User Story's card is moved to `closed` immediately before A, then the move is refused and the `closed` column still holds A, B with unchanged positions (FR-KBN-013, FR-KBN-026).
- Given a board `open`, `doing`, `review`, `closed`, a `review` column holding cards A, X, B, C in that order, and an open Work Item X tagged `doing` and `review`, when X's card is moved from `doing` to `review` immediately after C, then X loses `doing`, the `review` column holds A, B, C, X with positions 1, 2, 3, 4, and no audit entry with `entity` `board` is appended (FR-KBN-026).
- Given a `review` column holding cards A, X, B, C in that order, and an open Work Item X tagged `doing` and `review`, when X's card is moved from `doing` to `review` without a position, then X loses `doing` and the `review` column still holds A, X, B, C (FR-KBN-026).
- Given a board `open`, `doing`, `review`, `closed` and an open Work Item #3 tagged `doing` only, when an AI agent moves its card to `review` without naming a source column, then the system uses `doing` as source, #3 loses `doing` and gains `review` (FR-KBN-029).
- Given a board `open`, `doing`, `review`, `closed` and an open Work Item #3 with none of the board's column tags, when an AI agent moves its card to `doing` without naming a source column, then the system uses `open` as source and #3 gains `doing`; given a closed Work Item #4, when its card is moved to `open` without a source column, then the system uses `closed` as source and #4 is reopened (FR-KBN-029, BR-KBN-004).
- Given a board `open`, `doing`, `review`, `closed` and an open Work Item #5 tagged `doing` and `review`, when an AI agent moves its card to `closed` without naming a source column, then the move is refused, the refusal states that the source column is ambiguous and names `doing` and `review`, and #5 keeps both tags and stays open (FR-KBN-030).
- Given a board `open`, `doing`, `closed` and an open Work Item #3 tagged `doing`, when an AI agent moves its card to `closed` through the CLI, then the response holds Work Item #3 as reading it returns it after the move: without `doing` and with its `closeddt` set (FR-KBN-028).
- Given open Work Item #20 assigned to user `id` 7, whose `displayname` is `ana`, when a user views a board on the WEBSITE, then the card of #20 shows `ana` (FR-KBN-040).
- Given a board `Delivery` whose only tag column is defined by the scoped tag `status::doing` with `color` `#1E90FF`, when an AI agent lists the project's boards through the CLI, then `Delivery` is listed with the columns `open`, the tag column and `closed`, in that order, and the tag column carries the tag's `name` `status`, `value` `doing` and `color` `#1E90FF` (FR-KBN-027).


### UC-KBN-002: Open the boards of a project

- Actor: logged-in user, through the WEBSITE.
- Trigger: the user opens the board list page of a project through the project's navigation, the project switcher (FR-PRJ-019) or its address.
- Preconditions: the user can consult the project.
- Main flow:
  1. The WEBSITE looks up the board remembered for the project on that browser (FR-KBN-059).
  2. The board exists and the user may open it: the WEBSITE shows it with the remembered filter, at an address that carries that filter (FR-KBN-061).
  3. The board and filter shown become the remembered board (FR-KBN-060).
- Alternate flows:
  - 1a. No board is remembered for the project: the WEBSITE shows the board list page (FR-KBN-061).
  - 2a. The remembered board no longer exists: the WEBSITE shows the board list page (FR-KBN-063).
  - 2b. A token of the remembered filter names a value that no longer exists: the WEBSITE drops that token without reporting it and shows the board with the other tokens (FR-KBN-063).
  - 0a. The user opens the address of a board instead: the WEBSITE shows that board with the filter of the address, or with none (FR-KBN-062).
- Postconditions: the user sees a board of the project, or the board list page.

### UC-KBN-003: Filter a board

- Actor: user with any role, through the WEBSITE, or AI agent, through the CLI.
- Trigger: the actor adds, changes or removes tokens or the free text of the board's filter and applies it, or, on the WEBSITE, chooses a tag on a card (FR-KBN-041).
- Preconditions: the board exists.
- Main flow:
  1. The system validates the filter (FR-VIEW-036 to FR-VIEW-045).
  2. Each column shows only its cards whose Work Item satisfies the filter, and the count of each column reflects the filter (FR-KBN-034, FR-KBN-035, FR-KBN-037).
  3. On the WEBSITE, the page's address carries the filter (FR-VIEW-048), and the board with that filter becomes the remembered board (FR-KBN-060).
- Alternate flows:
  - 1a. The filter breaks a rule of FR-VIEW-036 to FR-VIEW-044, or names a value that designates no entity: the system refuses the request, naming the token and the reason (FR-VIEW-036, FR-VIEW-045).
  - 0a. On the WEBSITE, the user chooses Cancel before applying: the filter bar shows the filter of the address again and no request is sent (FR-PLT-017).
  - 0b. On the WEBSITE, the user clears the filter: the board is shown with no filter (FR-VIEW-047).
- Postconditions: the board shows the filtered view; nothing in the project has changed (BR-KBN-006).

### UC-KBN-004: Switch board

- Actor: logged-in user, through the WEBSITE.
- Trigger: the user opens the board switcher (FR-KBN-053) on a board page.
- Preconditions: the user is on a board page of the project.
- Main flow:
  1. The user optionally types a text in the switcher's search, which restricts the list (FR-KBN-053, FR-KBN-054).
  2. The user chooses a board.
  3. The WEBSITE shows that board with the filter of the board left (FR-KBN-055), and it becomes the remembered board (FR-KBN-060).
- Alternate flows:
  - 2a. A user named in FR-KBN-016 chooses `Create new board`: the WEBSITE opens the form that creates a board (FR-KBN-056).
  - 2b. The user chooses `All boards`: the WEBSITE shows the board list page (FR-KBN-057).
- Postconditions: the user sees the chosen board, or the board list page, or the create form.

### UC-KBN-005: Create a Work Item from a column

- Actor: user with the `owner` or `member` role, or platform administrator, through the WEBSITE.
- Trigger: the actor chooses the create control of a column other than `closed` (FR-KBN-042).
- Preconditions: the board exists.
- Main flow:
  1. The WEBSITE opens a create form in the column.
  2. The actor enters the required fields and confirms.
  3. The system creates the Work Item, with the column's tag when the column is a tag column, in one operation (FR-WI-039), and its card enters the column (FR-KBN-021).
- Alternate flows:
  - 2a. The actor chooses Cancel: the form closes and nothing is created (FR-PLT-015).
  - 3a. The creation is refused, for example because a required field is missing or the column's tag no longer exists: nothing is created (FR-KBN-042).
- Postconditions: the new Work Item exists, carries the column's tag when the column is a tag column, and appears in that column.

## Acceptance Criteria

Criteria for the requirements added on 2026-12-10, including those of UC-KBN-002 to UC-KBN-005:

- Given a board `open`, `doing`, `closed`, open Work Item #20 tagged `doing` and assigned to user `id` 7, open Work Item #21 tagged `doing` with no assignee, and closed Work Item #22 assigned to user `id` 7, when a user filters the board with the token `assignee` `=` 7, then `doing` shows #20 only and `closed` shows #22; with `assignee` `=` `None`, then `doing` shows #21 only and `closed` shows no card (FR-KBN-034).
- Given Sprint `S1` holding open Work Items #20 and #21, both tagged `doing`, of which only #20 is assigned to user `id` 7, and open Work Item #25 tagged `doing`, assigned to user `id` 7 and in no Sprint, when an AI agent views the board through the CLI with the tokens `sprint` `=` the `id` of `S1` and `assignee` `=` 7, then `doing` shows #20 only (FR-KBN-034).
- Given a board `open`, `doing`, `closed` and open Work Items #1 and #2 tagged `doing`, of which only #1 is tagged `frontend`, when a user filters the board with the token `tag` `=` `frontend`, then `doing` shows #1 only and its count is 1; when the user then moves #1 to `closed` on the filtered board, then the move has the same effect as on the unfiltered board (FR-KBN-034, FR-KBN-035, BR-KBN-006).
- Given a board column holding 30 cards of which the WEBSITE has loaded 20, when the board is shown, then the column's header shows the count 30; when the user scrolls to the end of the 20 cards, then the next cards, from offset 20 in the card order of the column, are loaded without any other action, and the column shows no page numbers (FR-KBN-035, FR-KBN-050, FR-PLT-033).
- Given a project with more boards than one page holds and a board remembered for it on the browser, when the user chooses `All boards` and then page 2 in the page control, then page 2 of the board list is shown, not the remembered board (FR-KBN-061, FR-PLT-030).
- Given a tag column `doing` with the WIP limit 3 holding 4 cards, when the board is shown, then the header of `doing` shows `4/3` and states that the WIP limit is exceeded; when a `member` moves a fifth card into `doing`, then the move is applied and the header shows `5/3` (FR-KBN-037, FR-KBN-038).
- Given a tag column `doing` with the WIP limit 3 holding 4 cards, of which only 2 satisfy the filter applied, when the board is shown with that filter, then the header shows `2/3` and does not state that the WIP limit is exceeded (FR-KBN-037).
- Given a board, when an `owner` sets the WIP limit of the tag column `doing` to 5, then the column has the WIP limit 5 and a `modify` entry with `entity` `board` lists the WIP limit of the `doing` column with an absent previous value and the new value 5; when a `member` sets a WIP limit, then the request is refused; when the `owner` sets a WIP limit on `closed`, or the WIP limit 0, then the request is refused (FR-KBN-036, FR-KBN-039).
- Given a tag column `doing` with the WIP limit 5, when an AI agent views the board through the CLI, then the output gives, for `doing`, its count, the WIP limit 5 and whether the count exceeds it, and, for `open` and `closed`, their counts and no WIP limit (FR-KBN-035, FR-KBN-037).
- Given open Work Item #20 of kind `task`, assigned to user `id` 7, whose `displayname` is `ana`, tagged `doing` and `frontend`, in Sprint `S2` and Release `1.2.0`, with `planend` 2026-12-01, blocked by open Issues #30 and #31 and by closed Issue #32, when a user views the board on the WEBSITE on 2026-12-10 (UTC), then the card of #20 shows `#20`, the kind `task`, its `title`, the tags `doing` and `frontend`, `ana`, `S2`, `1.2.0`, `2026-12-01` shown as overdue, and that it is blocked by 2 open Issues (FR-KBN-040).
- Given open User Story #40 with Tasks #41 (closed), #42 (open) and #43 (open), and open Task #44 with no assignee, no Sprint, no Release, no `planend` and no child, when a user views the board, then the card of #40 shows the child progress `1/3`, and the card of #44 shows that it has no assignee and shows no Sprint, Release, `planend`, blocked indication or child progress (FR-KBN-040).
- Given a board filtered with the token `assignee` `=` 7, when the user chooses the tag `frontend` on a card, then the board is shown filtered with `assignee` `=` 7 and `tag` `=` `frontend`; when the user chooses `frontend` again, then the filter is unchanged (FR-KBN-041).
- Given a board `open`, `doing`, `closed`, when a `member` creates a Work Item from the `doing` column, then the Work Item is created tagged `doing`, its card appears at the bottom of `doing`, and the only audit entry appended for it is one `create` entry; when a `member` creates one from `open`, then it is created with no tag; `closed` offers no create control, and a `viewer` is offered none (FR-KBN-042, FR-WI-039).
- Given the create form opened in the `doing` column, when the tag `doing` is deleted before the form is confirmed and the form is then confirmed, then the creation is refused and no Work Item is created (FR-KBN-042).
- Given a column holding cards A, B, C, D, E in that order, of which a client has loaded only A, B, C, when a `member` moves B to the end, then the column holds A, C, D, E, B with positions 1 to 5 and a `modify` entry with `entity` `board` is appended; when the `member` moves D to the start, then the column holds D, A, C, E, B; when the `member` moves D to the start again, then nothing changes and no audit entry is appended (FR-KBN-043).
- Given a board, when a user chooses the body of the card of #20, then a drawer opens at the right with #20's content and the editing controls that the user's role permits, and the board stays usable; when the user presses Esc, then the drawer closes; when the user chooses the title of the card, then the item page of #20 opens (FR-KBN-044).
- Given the drawer of #20 open, when a `member` changes the `title` of #20 in the drawer and saves it, then the cards of #20 on the board show the new `title` (FR-KBN-044).
- Given a board on which the user collapses the column `doing`, when the user opens that board again later on the same browser, then `doing` is shown collapsed, with its title and count; on another browser it is shown expanded (FR-KBN-045).
- Given a board page, when the user turns focus mode on, then the WEBSITE's navigation, the project switcher and the page header are hidden; when the user then opens another board on the same browser, then focus mode is still on (FR-KBN-046).
- Given a board `open`, `doing`, `review`, `closed`, when an `owner` drags the header of `review` before `doing`, then the board shows `open`, `review`, `doing`, `closed`; a `member` cannot drag a column, and nobody can drag `open` or `closed` (FR-KBN-047).
- Given a board `open`, `doing`, `closed` and a tag `review` that defines no column of it, when an `owner` chooses `Create list` and the tag `review`, then the board shows `open`, `doing`, `review`, `closed`; the tag `doing` is not offered (FR-KBN-048, FR-KBN-020).
- Given a board `open`, `doing`, `closed` and an open Work Item #3 tagged `doing` only, when an `owner` chooses `Remove list` on `doing` and confirms, then the column is removed, #3 keeps the tag `doing` and appears in `open`; when the `owner` chooses Cancel in the confirmation dialog, then the column remains (FR-KBN-049, FR-PLT-019).
- Given a user dragging a card from `doing` towards `review`, when the user presses Esc before dropping it, then the card returns to its place in `doing` and nothing changes (FR-KBN-051).
- Given a card that has the keyboard focus, when the user presses the Down arrow key, then the focus moves to the next card of the same column; when the user presses the Right arrow key, then it moves to a card of the next column that shows cards; when the user presses Enter, then the drawer of the focused card opens (FR-KBN-052).
- Given a project with boards `delivery`, `Backlog` and `design`, when a user opens the board switcher, then it lists `Backlog`, `delivery`, `design` in that order with the board shown marked as current; when the user types `DE`, then it lists `delivery` and `design` only (FR-KBN-053).
- Given a project with 250 boards, when a user opens the board switcher, then it lists the first 200 boards; when the user searches for the `name` of the 250th board, then that board is found (FR-KBN-054).
- Given board `Delivery` filtered with the token `assignee` `=` `Me`, when the user chooses board `Design` in the board switcher, then `Design` is shown filtered with `assignee` `=` `Me` (FR-KBN-055).
- Given a user with the `member` role, when they open the board switcher, then it offers `All boards` and no `Create new board` entry; given an `owner`, it offers both (FR-KBN-056, FR-KBN-057).
- Given a project with 12 boards, of which the user last showed `B5`, then `B2`, then `B9` on this browser, when the user opens the board switcher, then the `Recent` section lists `B9`, `B2`, `B5`; given a project with 10 boards, the switcher shows no `Recent` section (FR-KBN-058).
- Given a user who last showed board `Delivery` of project `web` filtered with the token `assignee` `=` 7, when, later on the same browser and after logging out and in again, the user opens the board list page of `web` from the project's navigation, then the WEBSITE shows `Delivery` filtered with `assignee` `=` 7, at an address that carries `assignee=7` (FR-KBN-059, FR-KBN-061).
- Given board `Delivery` remembered for project `web` with the token `assignee` `=` 7, when the user opens the address of board `Design` of `web` with no filter, then `Design` is shown with no filter and becomes the remembered board, with no filter; when the user opens the address of `Delivery` with no filter, then `Delivery` is shown with no filter (FR-KBN-062).
- Given board `Delivery` remembered for project `web` and board `Roadmap` remembered for project `api` on the same browser, when the user opens the board list page of `api`, then `Roadmap` is shown (FR-KBN-059).
- Given board `Delivery` remembered for project `web`, when `Delivery` is deleted and the user opens the board list page of `web`, then the board list page is shown; given a user who chooses `All boards` in the board switcher, then the board list page is shown although a board is remembered (FR-KBN-057, FR-KBN-063).
- Given board `Delivery` remembered with the tokens `sprint` `=` 4 and `assignee` `=` 7, when Sprint 4 is deleted and the user opens the board list page, then `Delivery` is shown filtered with `assignee` `=` 7 only, no refusal is shown, and the address carries `assignee=7` and no `sprint`; when the user opens an address of `Delivery` that carries `sprint=4`, then the request is refused as not found (FR-KBN-063, FR-VIEW-045).
- Given a board shown with a filter so long that the board and its filter would take more than 2,048 bytes in the form of FR-KBN-064, when the user later opens the board list page of the project, then that board is shown with no filter (FR-KBN-064).
- Given an AI agent that views a board through the CLI, when it views the board list, then no remembered board of any browser has an effect (FR-KBN-059).

## Inputs / Outputs

Board:

| Field | Description | Required |
|-------|-------------|----------|
| `name` | Name of the board, 1 to 200 characters, unique within the project, ignoring letter case and diacritics (FR-KBN-022). | Yes |
| Intermediate columns | Ordered list of tags, each defining one column; no tag twice (FR-KBN-020); at most 50 (FR-KBN-024). | No |
| WIP limit | For each tag column, a whole number of at least 1, or none (FR-KBN-036). | No |

Card move:

| Field | Description | Required |
|-------|-------------|----------|
| Card | The card to move, identified by its Work Item. | Yes |
| Source column | The column the card is moved from (FR-KBN-007). When omitted, the system uses the column of the board in which the card appears, and refuses the move if that column is ambiguous (FR-KBN-029, FR-KBN-030). | No |
| Target column | The column the card is moved to. | Yes |
| Position | The neighbour, a card of the target column, and whether the moved card goes immediately before or immediately after it (FR-KBN-026). Without it, the card goes to the bottom of the target column (FR-KBN-021). | No |

Card reorder:

| Field | Description | Required |
|-------|-------------|----------|
| Cards | The cards of the column named, in their new relative order (FR-KBN-025). | One of Cards or Card and place |
| Card and place | One card of the column and `start` or `end` (FR-KBN-043). | One of Cards or Card and place |

Board filter: the filter of [project-views.md](project-views.md#work-item-filter), without the `state` field (FR-KBN-034).

## Dependencies

[tags.md](tags.md), [closing-rules.md](closing-rules.md), [work-items.md](work-items.md#dates). The filter: [project-views.md](project-views.md#work-item-filter). Creating a Work Item with tags: [work-items.md](work-items.md) (FR-WI-039). Confirm and Cancel actions: [overview.md](overview.md) (FR-PLT-011 to FR-PLT-019). Paged lists: [overview.md](overview.md#paged-lists) (FR-PLT-023 to FR-PLT-033). Board list page, project switcher and remembered project: [multi-project.md](multi-project.md). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010).

## Glossary References

[Kanban board](glossary.md#kanban-board), [Card](glossary.md#card), [Tag](glossary.md#tag), [Reopen](glossary.md#reopen), [Assignee](glossary.md#assignee), [Board switcher](glossary.md#board-switcher), [Remembered board](glossary.md#remembered-board), [Filter token](glossary.md#filter-token), [WIP limit](glossary.md#wip-limit), [Drawer](glossary.md#drawer), [Focus mode](glossary.md#focus-mode).
