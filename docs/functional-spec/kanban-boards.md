---
title: Kanban boards
status: draft
last-reviewed: 2026-12-09
related: [tags.md, closing-rules.md, work-items.md, project-views.md, actors-and-roles.md, cli.md, overview.md, audit-log.md]
---

# Kanban boards

## Overview

Kanban boards arrange a project's Work Items in columns. They behave in every respect like GitLab issue boards. Columns between the first and the last are defined by [tags](tags.md); moving a card changes the Work Item's tags and, at the `closed` column, its open or closed state.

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
- FR-KBN-018: A board SHALL be filterable by Sprint and by Release ([project-views.md](project-views.md)), and by assignee (FR-VIEW-034).
- FR-KBN-032: WHERE the assignee filter of FR-VIEW-034 names a user, each column of a board SHALL show only the cards whose Work Item has that user as its `assignee`; WHERE it names no assignee, each column SHALL show only the cards whose Work Item has no `assignee`. This SHALL apply to every column, `open` and `closed` included, on the WEBSITE, the WEB API and the CLI. WHERE the assignee filter is given together with the Sprint filter, the Release filter or both, each column SHALL show only the cards whose Work Item satisfies every filter given. The refusal of FR-VIEW-034 for a user `id` that designates no user, and the CLI argument forms of FR-CLI-018, SHALL apply to the board filter as they apply to the Work Item list. Decided by the user on 2026-12-09 (the refusal and the CLI argument forms: OQ-121.a, OQ-121.d).
- FR-KBN-033: Each card SHALL show the assignee of its Work Item, or that it has none (FR-WI-037).

### Board list

- FR-KBN-027: WHEN the WEB API or the CLI lists a project's boards, it SHALL give, for each board, its columns in board order, and for each tag column the whole tag that defines it: at least its `name`, its `value` when set and its `color` when set ([tags.md](tags.md#inputs--outputs)), not only an identifier of the tag. The `open` and `closed` columns have no tag (BR-KBN-001) and SHALL be given by name. Decided by the user on 2026-12-07, from friction F5 of [cli-agent-run.md](../benchmarks/cli-agent-run.md).

### Card order

- FR-KBN-015: The system SHALL let users with the `owner` or `member` role, and platform administrators, order cards manually within each column of each board, and SHALL persist that order. Each manual reordering SHALL be recorded in the project audit log as a `modify` entry with `entity` `board`. A reordering follows FR-KBN-025; a request that names no card is not a reordering and is not recorded.
- FR-KBN-025: A request to reorder the cards of a column SHALL name a subset of that column's cards, in their new relative order. IF the request names no card, THEN the system SHALL change nothing, SHALL NOT renumber the column's positions, and SHALL append no audit entry; such a request is not a reordering. The system SHALL place the named cards, in that order, in the places in the column's order that those same cards already occupy, so that the set of places they occupy does not change, and every card of the column that the request does not name SHALL keep its place in the column's order. After the reorder, the system SHALL number the positions of the column's cards consecutively from 1 to n, where n is the number of cards in the column, following the column's order; the stored position number of a card that the request does not name can therefore change, while its place relative to the other cards that the request does not name does not. IF the request names a card that is not in the column, or names a card more than once, THEN the system SHALL refuse it. A refusal because the request names a card that is not in the column SHALL state that reason and name the Work Item `id` of every named card that is not in the column; a refusal because the request names a card more than once SHALL state that reason and name the Work Item `id` of every card named more than once (FR-PLT-010). The content of these refusals was decided by the user on 2026-12-09. This lets a client reorder a column it has loaded only in part.
- FR-KBN-021: WHEN a card enters a column, for any reason (a move, a new Work Item, a tag change or a change of state made outside the board), the system SHALL place it at the bottom of that column, unless a move names a position in its target column (FR-KBN-026). This automatic placement SHALL NOT be recorded as a change to the board; the change that caused it is recorded as a `modify` entry with `entity` `workitem` (FR-AUD-014).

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

## Business Rules

- BR-KBN-001: The `open` column has no tag. Moving a card removes the tag of the column it was in and adds the tag of the column it moves to.
- BR-KBN-002: Board behaviour follows GitLab issue boards in every respect.
- BR-KBN-003: Because a closed Work Item keeps the tags of columns other than the source column (FR-KBN-019), moving it from `closed` to `open` places it in each tag column whose tag it still has, not in `open` (FR-KBN-004, FR-KBN-005).
- BR-KBN-004: Every Work Item of the project appears in at least one column of every board of the project: a closed Work Item in `closed` only (FR-KBN-006); an open Work Item with none of the board's column tags in `open` only (FR-KBN-004); an open Work Item with one or more of the board's column tags in each of those tag columns (FR-KBN-005). Only an open Work Item with the tags of two or more columns of the board appears in more than one column, and only for such a card is an omitted source column ambiguous (FR-KBN-030).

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
- Given a board `open`, `doing`, `closed`, open Work Item #20 tagged `doing` and assigned to user `id` 7, open Work Item #21 tagged `doing` with no assignee, and closed Work Item #22 assigned to user `id` 7, when a user filters the board by the assignee user `id` 7, then `doing` shows #20 only and `closed` shows #22; when the filter names no assignee, then `doing` shows #21 only and `closed` shows no card (FR-KBN-032).
- Given Sprint `S1` holding open Work Items #20 and #21, both tagged `doing`, of which only #20 is assigned to user `id` 7, and open Work Item #25 tagged `doing`, assigned to user `id` 7 and in no Sprint, when an AI agent views the board through the CLI with the Sprint filter `S1` and the assignee filter user `id` 7, then `doing` shows #20 only (FR-KBN-032).
- Given open Work Item #20 assigned to user `id` 7, whose `displayname` is `ana`, when a user views a board on the WEBSITE, then the card of #20 shows `ana` (FR-KBN-033).
- Given a board `Delivery` whose only tag column is defined by the scoped tag `status::doing` with `color` `#1E90FF`, when an AI agent lists the project's boards through the CLI, then `Delivery` is listed with the columns `open`, the tag column and `closed`, in that order, and the tag column carries the tag's `name` `status`, `value` `doing` and `color` `#1E90FF` (FR-KBN-027).

## Inputs / Outputs

Board:

| Field | Description | Required |
|-------|-------------|----------|
| `name` | Name of the board, 1 to 200 characters, unique within the project, ignoring letter case and diacritics (FR-KBN-022). | Yes |
| Intermediate columns | Ordered list of tags, each defining one column; no tag twice (FR-KBN-020); at most 50 (FR-KBN-024). | No |

Card move:

| Field | Description | Required |
|-------|-------------|----------|
| Card | The card to move, identified by its Work Item. | Yes |
| Source column | The column the card is moved from (FR-KBN-007). When omitted, the system uses the column of the board in which the card appears, and refuses the move if that column is ambiguous (FR-KBN-029, FR-KBN-030). | No |
| Target column | The column the card is moved to. | Yes |
| Position | The neighbour, a card of the target column, and whether the moved card goes immediately before or immediately after it (FR-KBN-026). Without it, the card goes to the bottom of the target column (FR-KBN-021). | No |

## Dependencies

[tags.md](tags.md), [closing-rules.md](closing-rules.md), [work-items.md](work-items.md#dates). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010).

## Glossary References

[Kanban board](glossary.md#kanban-board), [Card](glossary.md#card), [Tag](glossary.md#tag), [Reopen](glossary.md#reopen), [Assignee](glossary.md#assignee).
