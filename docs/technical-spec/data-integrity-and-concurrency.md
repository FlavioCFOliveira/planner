---
title: Data integrity and concurrency
status: draft
last-reviewed: 2026-12-09
related: [database-schema.md, domain-model.md, architecture.md, security.md, web-api.md, open-questions.md, ../functional-spec/closing-rules.md, ../functional-spec/kanban-boards.md, ../functional-spec/audit-log.md, ../functional-spec/sprints.md, ../functional-spec/releases.md, ../functional-spec/actors-and-roles.md, ../functional-spec/work-items.md]
---

# Data integrity and concurrency

## Overview

Row-local rules are declarative ([database-schema.md](database-schema.md)). A rule that spans rows is enforced by the application's business layer, in the same transaction as the write, under explicit row locks that it takes through the repositories' locking methods; the data layer executes the locking reads and never decides whether a write is allowed ([layered-architecture.md](layered-architecture.md#placement-of-existing-mechanisms)). "App" below means the business layer. Two concurrent requests therefore cannot both pass a check that only one of them may pass. One connection reaches every database by fully qualified names, so one InnoDB transaction can lock and write rows of `planner` and of a `planner_<project>` together ([architecture.md](architecture.md#database-access)). Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Locking protocol

| # | Rule |
|---|------|
| L1 | Every check that decides whether a write is allowed reads with a locking read: `SELECT … FOR UPDATE` (X) or `SELECT … LOCK IN SHARE MODE` (S) [S15]. The check and the write run in one transaction. A plain consistent read never decides a write. |
| L2 | A transaction that changes the state another rule depends on takes X on that row. A transaction whose validity depends on a row's state takes at least S on it. |
| L3 | Global lock order, to reduce deadlocks. Central rows first: `planner`.`projects` rows → `users` rows → `project_roles` rows → `tokens` rows → `refresh_credentials` rows → `auth_codes` rows → `sessions` rows, each table by ascending primary key. Then project rows: `boards` rows, with their `board_columns` rows in the same step (S on every board and X on every column for an operation that maintains cards, S on both for a Work Item deletion, S on the board and X on its columns for a column reorder, X on both for a board configuration change and on every board for a tag deletion; never S on a column first) → `sprints` → `releases` rows → Work Item rows (the Work Item written first, X; then the others in the mode needed, each locking read by ascending id) → `comments`, `blockings` rows → `tags` rows → `work_item_tags` rows → `board_cards` rows → `project_settings` row. Under X on a board and its columns, that board's columns and cards, S on `work_item_tags`, and the S locks of foreign-key checks on `tags` and `work_items` [S96] may follow in any order [S96, S101]. Rows a transaction inserts are outside the order: an `INSERT` locks the inserted index record without a gap lock [S96, S101]. A transaction that needs X on a row locks it X at its first lock, never S first and X later: two holders of S both waiting for X would deadlock [S95, S98]. Cycles between operations whose target Work Items are linked (parent, blocking) are resolved by L4. A locking read locks every index record it visits, and at REPEATABLE READ the gap before each, so a condition on a column without an index locks every row of the table and every gap [S95, S96]. (Extension to central rows: U. Ordering within the central tables: B. Project rows, modes and exceptions: U, 2026-12-02.) |
| L4 | On deadlock (error 1213), snapshot conflict (error 1020, `ER_CHECKREAD`, raised when `innodb_snapshot_isolation=ON` [S14]) or lock wait timeout (error 1205, after the 5 s session `innodb_lock_wait_timeout` of [database-schema.md](database-schema.md#required-server-settings)) [S26], the business layer rolls back the whole transaction and retries it, at most 3 times; the data layer reports these errors as `DataError::Retryable` ([layered-architecture.md](layered-architecture.md#errors)). A 1205 rolls back only the statement [S14], so the explicit rollback is required. Delay before retry *n* (full jitter): uniform in [0, 10·4ⁿ⁻¹] ms, that is up to 10, 40 and 160 ms. When the retries are exhausted the request fails with HTTP 503 ([web-api.md](web-api.md#errors)). (U) |
| L5 | The audit entries of an operation (FR-AUD-002, FR-AUD-014) are inserted in the operation's transaction, all with one `createddt`. |
| L6 | A transaction that holds row locks awaits nothing but the database: no IdP call, no file I/O, no client I/O. Locks and pool connections are then held only for database time. (B) |
| L8 | The `before` values of a `modify` entry's `changes` ([domain-model.md](domain-model.md#change-capture)) come from reads the transaction holds locked until it commits: the entity row under the X lock the write takes (L2), or, for an association set of a Work Item (its `work_item_tags` rows, its `blockings` rows as blocker and as blocked), a locking read of that set's index range (`work_item_tags` primary key prefix `work_item_id`; `blockings` primary key prefix `blocker_id` and `ix_blockings_blocked`), at its table's place in L3. At REPEATABLE READ such a read locks the records and the gaps of the range, so no other transaction inserts into it or deletes from it until the commit [S95, S97]: the set read is exact, and `after` is it with the operation's own change applied. A transaction that already holds X on those rows reads them under it. (P, rmp #206) |
| L9 | An operation reads its one instant (L5, DM8) from the clock after the locking reads that decide its write (L1), not before them. An operation that waited for another's lock (for example a User Story's close waiting, under BR-CLS-001, on its last open Task's close) therefore records a `closeddt` and an audit `createddt` no earlier than the other's, so the millisecond values keep the order of dependent operations (FR-WI-026, FR-AUD-020). A backward step of the host clock between the two can still invert them; nothing guards against it. (P, rmp #206) |
| L7 | Data that decides a write, read after the transaction has taken a lock, is read with a locking read, which reads the latest version of each record [S95]; never with a plain read, which at REPEATABLE READ reads the snapshot established by the first consistent read of the transaction [S97] and can therefore predate the lock. (U, 2026-12-02) |

## Permission check in writes

Every write to a project re-checks the caller's permission in the write's own transaction, under S locks, so a role, token or project removed concurrently cannot let the write through (FR-AUTH-008, FR-AUTH-011, FR-AUTH-046, NFR-SEC-001). Order per L3. (U)

| Row | Lock | Write refused unless |
|-----|------|----------------------|
| `planner`.`projects` row of the target project | S | `state = 'active'` |
| `planner`.`users` row of the acting user | S | `is_deactivated = 0`, otherwise refused with 403 `FORBIDDEN`, administrator or not (for example a request already in flight when the user was deactivated; U, 2026-12-02); `is_admin` is read here |
| `planner`.`project_roles` row (`project_id`, `user_id`) via `uq_project_roles` | S | the role permits the operation, or, for a session caller only, the user is an administrator (a token gives an administrator only the role, FR-AUTH-046). A missing row is locked as a gap, which blocks a concurrent insert [S48]. |
| `planner`.`tokens` row (token requests only) | S | not revoked, `access_expiresdt` and `expiresdt` in the future, `deviceid` equals the request's `X-Device-Id` ([security.md](security.md#request-authentication)) |

- An operation that itself needs X on one of these rows (membership change, user deactivation) takes X there instead of S (L3).
- Read requests check permission with plain consistent reads (L1 applies to writes only); a deactivated acting user is refused there too with 403 `FORBIDDEN` (U, 2026-12-02).
- Evaluation of the effective permission: [security.md](security.md#authorisation).

## Rule enforcement

"Decl." = declarative constraint. "App" = application check under L1.

| Rule | Enforced by | Locks taken (L1–L3) |
|------|-------------|---------------------|
| BR-CLS-001: no close with open children (refused under FR-CLS-001) | App | X on the WI. S on its children via `ix_work_items_parent` (`parent_id = ? AND closeddt IS NULL`); the ids read are the refusal's `open_children` ([web-api.md](web-api.md#errors)). |
| BR-CLS-002: no close while blocked by an open Issue | App | X on the WI. S on each `blockings` row and its blocking Issue, in join order (`blockings` → `work_items`). (U, 2026-12-02) |
| FR-CLS-002: no create or reopen under a closed parent | App | Create: S on the Sprint/Release, then S on the parent. Reopen: X on the WI, then S on the parent. (U, 2026-12-02) The parent's id read is the refusal's `parent` ([web-api.md](web-api.md#errors)). |
| FR-CLS-003: no create or reopen of an Issue blocking a closed WI | App | X on the Issue; S on its `blockings` rows; S on the blocked WIs, ascending. (U, 2026-12-02) |
| FR-CLS-004: no link from an open Issue to a closed WI | App | S on the Issue and on the blocked WI. |
| FR-CLS-005: no parent set to a closed WI | App | X on the child. S on the new parent, whose id is the refusal's `parent`. |
| FR-CLS-006 / FR-WI-024: no reopen or delete in a closed Sprint or released Release | App | S on the WI's Sprint and Release, then X on the WI. (U, 2026-12-02) The ids of the closed Sprint and the released Release read are the refusal's `closed_sprint` and `released_release`. |
| FR-WI-023: no blocking cycle | App: `WITH RECURSIVE` over `blockings` from the blocked id, looking for the blocker | X on `project_settings` (id 1), the per-project serialisation point for link insertion. Two concurrent inserts (A→B, B→A) would otherwise both pass. |
| BR-WI-014/015/016, FR-WI-016 | App (type check, refusal code per [web-api.md](web-api.md#business-rule-codes)); Decl. (composite FK + CHECK) as safety net ([layered-architecture.md](layered-architecture.md#decisions) LA22) | none beyond the implicit FK check |
| FR-SPR-011, FR-REL-007 | App (type check, refusal code per [web-api.md](web-api.md#business-rule-codes)); Decl. (CHECK) as safety net (LA22) | none |
| FR-SPR-008 / BR-SPR-001 | App, with Decl. (`uq_sprints_one_active`) as safety net | Activation: an S locking read of `sprints` through `uq_sprints_one_active` (`active_marker = 1`), then X on the Sprint to activate. A match is refused with `SPR_ALREADY_ACTIVE` and its id as `active_sprint` (FR-SPR-008). With no match the read locks the gap [S95], so a concurrent activation's insert into the index waits (MySQL documentation [S96]; not confirmed in the MariaDB documentation, TOQ-055); two such activations deadlock and L4 retries one, which then finds the other active. The read through the index before the X on the target is an exception to the by-primary-key order within `sprints` (L3), resolved by L4. The 1062 path stays as safety net ([web-api.md](web-api.md#constraint-refusal-details)). (P, 2026-12-09) |
| FR-SPR-007: state transitions | App | X on the Sprint. |
| FR-SPR-009 / BR-SPR-002: close only when all assigned WIs are closed | App | X on the Sprint. S on assigned open WIs (`ix_work_items_sprint`). |
| FR-SPR-020 / FR-REL-015: frozen assignments | App | S on the Sprint and Release (source and target, ascending), then X on the WI. (U, 2026-12-02) The source's id, when it is the closed Sprint or released Release, is the refusal's `closed_sprint` or `released_release`. |
| FR-SPR-022 / FR-REL-019: frozen fields | App | X on the Sprint/Release. |
| FR-SPR-021 / FR-REL-016: no delete with assignments | App, with Decl. (FK RESTRICT) as safety net | X on the Sprint/Release, the lock its FR-SPR-023 / FR-REL-020 check already takes; then an S locking read of every WI assigned to it, open and closed: `IReadRepository::list_locked` with `WorkItemFilter { sprint }` / `{ release }` ([layered-architecture.md](layered-architecture.md#repository-catalogue)), through `ix_work_items_sprint` / `ix_work_items_release`. The ids read are the refusal's `assigned_items`. Every assignment of a WI to the Sprint/Release, a creation included, holds S on that row (FR-SPR-020 / FR-REL-015 above, FR-CLS-002), so it serialises with the X and the set read is exact. The 1451 path stays as safety net ([web-api.md](web-api.md#constraint-refusal-details)). (P, 2026-12-09) |
| FR-SPR-023 / FR-REL-020: no delete when closed/released | App | X on the Sprint/Release. |
| FR-REL-005 / BR-REL-001: release only when all assigned WIs are closed | App | X on the Release. S on assigned open WIs. |
| FR-REL-014 / FR-REL-018: no un-release; `releaseddt` ≤ `UTC_DATE` | App | X on the Release. |
| FR-TAG-006/007, FR-KBN-020, FR-KBN-002 (at most one each) | Decl. (PK/UNIQUE) | none |
| FR-ACC-025 / FR-ACC-002: no add of a user who already holds a role | App, with Decl. (`uq_project_roles`) as safety net | The add's locks (X on the `projects` row, which serialises every membership change of the project; S on the acting and target `users` rows), then, after the permission check and the FR-ACC-023 and FR-ACC-022 checks, an S locking read of `project_roles` through `uq_project_roles` (`project_id`, `user_id`) before the insert (L3: `users` → `project_roles`). A row found is refused with `ACC_ALREADY_MEMBER` and its `role` as `current_role`; none locks the gap, which the add's own insert may fill [S95]. The 1062 path stays as safety net ([web-api.md](web-api.md#constraint-refusal-details)). (P, 2026-12-09) |
| FR-ACC-014: last owner | App | X on the `projects` row (serialises all membership changes of the project). |
| FR-IDN-018: no deactivation of a last owner | App | A plain read of the user's owner roles only chooses the `projects` rows to lock: X on each, ascending `id`. X on the user. Then, after those locks, an X locking read of the user's `project_roles` rows (L7; X because they are deleted, L3); the rule is checked on the owner roles of that set, with S on each such project's `project_roles` rows. An owner role on a project not locked above (the user became its owner meanwhile) makes the transaction re-run (L4), which locks it in L3 order. (Re-read and re-run: U, 2026-12-02) |
| FR-ACC-016 / FR-IDN-020: last active administrator | App | X on every `users` row: the `is_admin = 1` read has no index and locks every row and gap [S95, S96]. (U, 2026-12-02) |
| FR-ACC-018, FR-ACC-022, FR-IDN-012, FR-IDN-018: a role is granted only to an active user; deactivation removes every role | App | Role grant: S on the target user's `users` row, which must be active, before the `project_roles` insert; a deactivated user is refused with `ACC_USER_DEACTIVATED` ([web-api.md](web-api.md#business-rule-codes)). Deactivation: X on the user's `users` row before its locking read and deletion of the user's `project_roles` rows. The grant and the deactivation therefore serialise (L3: `users` before `project_roles`). (U, 2026-12-02) |
| FR-ACC-012: first administrator, at any login of the configured `sub` | App ([security.md](security.md#first-administrator)) | Existing profile: X on every `users` row: the `is_admin = 1` read has no index and locks every row and gap, own row included [S95, S96] (U, 2026-12-02). New profile: S on all `users` rows with `is_admin = 1`, which blocks a concurrent grant [S48]; the insert is serialised by `uq_users_idp_subject`. |
| FR-KBN-024: at most 50 tag columns; adding, removing or reordering a board's columns (FR-KBN-003, FR-KBN-016, FR-KBN-023) | App ([domain-model.md](domain-model.md#board-aggregate-with-columns) `Board`) | X on the `boards` row (`FOR UPDATE`), with X on its `board_columns` rows in the same step, before reading its columns, so concurrent column changes of one board serialise. (U, 2026-11-30) A tag deletion takes X on every board and column before the tag. (U, 2026-12-02) |
| FR-KBN-021 / FR-KBN-015 / FR-KBN-026: append at bottom, reorder, positioned move | App | X on the `board_columns` row, taken with the boards lock (L3), never after S on it, before computing `MAX(position) + 1` or renumbering, a positioned move's renumbering included (FR-KBN-026). (U, 2026-12-02) |
| FR-KBN-029 / FR-KBN-030: source column of a move that omits it | App | Under the move's S on every board and X on every column, and X on the WI: an X locking read of the WI's `board_cards` rows (`ix_board_cards_work_item`) in that board's columns ([Other composite operations](#other-composite-operations), Card move). (P, rmp #206) |
| FR-SPR-025…027 / FR-REL-022…024: bulk assignment, all-or-nothing | App | S on the target and on each current Sprint / Release of the named WIs, ascending; X on each named WI, ascending ([Other composite operations](#other-composite-operations), Bulk assignment). (P, rmp #206) |
| FR-AUD-006 / BR-AUD-001 | Decl. (privileges) | none |

Insertions under a parent, Sprint or Release take S on that row. A close or state change takes X on it. Conflicting operations therefore serialise. Where both sides hold one lock and wait on the other, L4 resolves the deadlock by retrying.

## Work Item deletion

Requirements: FR-WI-020, FR-WI-021, FR-WI-024, FR-AUD-014. One transaction:

1. S on every board and column; S on the WI's Sprint and Release; X on the WI (L3; U, 2026-12-02). Refuse if the Sprint or Release is frozen (FR-WI-024), naming both as `closed_sprint` and `released_release` ([web-api.md](web-api.md#errors)).
2. Read, with locks, for the audit, through the generic `IReadRepository::list_locked(tx, scope, filter, mode)` ([layered-architecture.md](layered-architecture.md#capability-traits) R5): every child, open and closed (`IWorkItemRepository`, `WorkItemFilter { parent }`); the comments (`ICommentRepository`, `CommentFilter { work_item }`); the blocking links in both directions (`IBlockingRepository`, `BlockingFilter { involving }`), whose other end gives each counterpart. (U, 2026-11-30)
3. `UPDATE work_items SET parent_id = NULL, parent_kind = NULL WHERE parent_id = ?`. This step is required: the parent FK is `ON DELETE RESTRICT` ([database-schema.md](database-schema.md#project-database-planner_project)).
4. `DELETE` the WI. FK cascades remove its comments, blocking links, tag assignments and board cards.
5. Insert the audit entries: `delete` for the WI and each comment; `modify` for each child and each blocking counterpart.

## Tag deletion

Requirements: FR-TAG-010, FR-KBN-017, FR-AUD-014. One transaction:

1. X on every board and column; X on the tag; X on its assignments, which give the WIs carrying it (L3; U, 2026-12-02). Read the `board_columns` the tag defines.
2. For each such board: compute the open WIs that, without that column, carry none of the board's remaining column tags. Each must enter the `open` column (FR-KBN-004).
3. `DELETE` the tag. Cascades remove its assignments, its columns and those columns' cards.
4. Append the step-2 WIs to `open` ([below](#board-card-maintenance)).
5. Audit: `delete` `tag`; `modify` `workitem` for each WI that lost it; `modify` `board` for each board that lost a column.

## Board card maintenance

Invariant: the `board_cards` rows of every column equal the contents defined by FR-KBN-004…006.

- Cards are maintained eagerly, in the transaction of every change that moves a WI into or out of a column: WI create or delete, close or reopen, tag applied or removed, column added or removed, card move (UC-KBN-001).
- The boards and columns step of L3 is taken before any Sprint, Release or Work Item lock. (U, 2026-12-02)
- A WI entering a column is inserted at `MAX(position) + 1` (FR-KBN-021). The business layer reads `MAX(position)` of the column under the X lock on its `board_columns` row ([Rule enforcement](#rule-enforcement)) and refuses the operation with `KBN_POSITION_EXHAUSTED` ([web-api.md](web-api.md#business-rule-codes)) when the next position would exceed 4,294,967,295, the maximum of `board_cards.position` (`INT UNSIGNED`, [database-schema.md](database-schema.md#project-database-planner_project)). The data layer's range check (LA19) and strict mode are safety nets behind this check (LA22). (U, 2026-11-30) A WI leaving a column has its row deleted. The positions of other cards are unchanged.
- When a column is added, the matching WIs already present are appended in ascending `id`. When a column is removed, WIs that newly qualify for `open` are appended there in ascending `id`. FR-KBN-021 does not order simultaneous entries, so this order is a technical choice.
- Creating a board inserts its `open` and `closed` columns, and their cards in ascending `id`, in the same transaction.
- A move that names a position (FR-KBN-026; fields in [web-api.md](web-api.md#board-column-pages)) is placed in the move's transaction, after the move's card maintenance has inserted, deleted or kept the rows of every column, so a card entering the target column is first appended at `MAX(position) + 1` as above, and `KBN_POSITION_EXHAUSTED` still applies to that append:
  1. Under the X lock on the target column's `board_columns` row, already held by the move (L3), an X locking read of that column's `board_cards` rows (L7, as the reorder), ordered by `(position, work_item_id)`.
  2. If the moved card is not among them (BR-KBN-003), the position has no effect: stop.
  3. Remove the moved card from that order. If `anchor` names a card of the order, insert the moved card immediately before or after it, per `place`; otherwise (absent, or the moved card itself) append it at the end.
  4. Renumber the column `1…n` in that order through `IBoardCardRepository::renumber`, as the reorder does ([layered-architecture.md](layered-architecture.md#repository-catalogue)). `position` is not unique ([database-schema.md](database-schema.md#project-database-planner_project)), so the update order of the rows is free. No position then exceeds the column's card count, so the renumbering cannot raise `KBN_POSITION_EXHAUSTED`.
  5. No `board` audit entry: the move's one `modify` `workitem` entry covers it (FR-KBN-026, FR-AUD-014).

  A move without a position never renumbers: an entering card is appended, a card already in the target column keeps its place. A refused move rolls back with its transaction, so no position changes (FR-KBN-026). An L4 retry re-runs the whole move, placement included.
- A manual reorder (FR-KBN-015) rewrites positions within one column. It is audited as `modify` `board`. Automatic placement records no `board` entry (FR-KBN-015, FR-KBN-021).
- Cost: every board holds one row per WI in its `closed` or `open` column, so storage is about boards × WIs.

## Project provisioning and deletion

`CREATE`/`DROP DATABASE`, `CREATE TABLE` and `GRANT`/`REVOKE` commit implicitly [S13]. `DROP DATABASE` is crash-safe but not atomic as a whole [S13]. `projects.state` makes the sequences recoverable. Steps 2 of creation and deletion are `IProjectProvisioner` operations (create; revoke grants, drop), each on its own short-lived provisioning connection, at most one open at a time ([architecture.md](architecture.md#database-access) DA1). Only `active` projects are visible to any API operation or token check.

Creation (FR-PRJ-008, FR-ACC-015):

1. Central transaction: `INSERT projects (name, state='provisioning')`. The UNIQUE name reserves the name (FR-PRJ-006).
2. `CREATE DATABASE planner_<name>`, the tables, the `schema_version` row, the `project_settings` row (id 1), and the application's table-level grants ([Privileges](database-schema.md#privileges)).
3. Central transaction: set `state='active'`, insert the owner `project_roles`, and insert the audit entries (`create` `project`, `create` `role` per owner).

Deletion (FR-PRJ-009, FR-AUD-013):

1. Central transaction: X on the `projects` row, `state='deleting'`, audit `delete` `project`, and `delete` `role` per role (FR-AUD-014). Tokens are unaffected: they carry no grant, and a request on the deleted project is refused as not found. The audit entries are written here because the decision is irreversible from this point, and recovery does not know the actor.
2. `REVOKE` the application's grants on the project database ([Privileges](database-schema.md#privileges)). `DROP DATABASE IF EXISTS planner_<name>`.
3. Central transaction: `DELETE` the `projects` row. The cascade removes the roles.

Recovery: a project left in `provisioning` is rolled back (revoke any grants, drop its database if it exists, delete the row, no audit entry). A project left in `deleting` is completed from step 2. Every step is idempotent. Recovery runs at server startup, before requests are accepted ([architecture.md](architecture.md#startup-sequence)). One server instance runs at a time (U), so every project found in `provisioning` or `deleting` at startup belongs to a crashed sequence; no cross-instance coordination exists.

## Other composite operations

| Operation | Transaction content |
|-----------|---------------------|
| User deactivation (FR-IDN-010, FR-IDN-012, FR-IDN-014) | Locks per [the enforcement table](#rule-enforcement), in L3 order. Set `is_deactivated`; delete all the user's `project_roles`; set `revoked = 1` on the user's tokens not yet revoked (`ITokenRepository::revoke_all_of_user` in the deactivation transaction, which locks those tokens and returns their ids, [layered-architecture.md](layered-architecture.md#repository-catalogue); FR-AUTH-028 does not apply); delete all the user's `sessions` (U). Audit: `modify` `user`; `delete` `role` per role removed; `modify` `token` per token revoked (FR-AUD-014; mapping in [database-schema.md](database-schema.md#central-database-planner)). Session deletion is not audited. |
| Logout | Delete the session row. Not audited. |
| Photo replacement | File and row order in [architecture.md](architecture.md#user-photo-storage). |
| Card move (UC-KBN-001) | Locks in L3 order: S on every board and X on every column; S on the WI's Sprint and Release; X on the WI, then the Work Item locks of a close or reopen with their checks (FR-KBN-013, FR-KBN-014); S on the target column's tag; the tag changes on `work_item_tags` (FR-KBN-008…012, FR-KBN-019); card maintenance on `board_cards`; with a position, the placement of [Board card maintenance](#board-card-maintenance) (FR-KBN-026). One `modify` `workitem` entry, with `tags`, `closeddt` when it changed, and `board_column` (FR-AUD-021); its `before` tag set is read under L8 before the tag changes. The response's Work Item is read last, in the same transaction (FR-KBN-028). (Order: U, 2026-12-02; `changes` and response: P, rmp #206) |
| Card move without `from` (FR-KBN-029, FR-KBN-030) | After the locks above up to X on the WI, and before any check or write: an X locking read of the WI's `board_cards` rows whose `column_id` is a column of the board, the mode the `from` lookup already uses for the card the move may delete. Every operation that inserts or deletes `board_cards` rows maintains cards, so it holds X on every column of every board (L3); the move holds those X locks, so the set of columns holding the card cannot change before the commit, and the inferred source is the card's column when the move applies. One row: that column is the source, and the move continues as with `from`. Two or more: `KBN_SOURCE_AMBIGUOUS` with those columns; none: `KBN_CARD_NOT_ON_BOARD` ([web-api.md](web-api.md#card-move)); the transaction rolls back, nothing changes. `board_cards` is read rather than tags and `closeddt` because it is the persisted form of FR-KBN-004…006 ([Board card maintenance](#board-card-maintenance), invariant). An L4 retry infers again. (P, rmp #206) |
| Bulk assignment (FR-SPR-025…028, FR-REL-022…025) | One transaction; the permission check first ([above](#permission-check-in-writes)). Assign to `{id}`: (1) a plain read of the named WIs' `sprint_id` (`release_id`) only chooses the rows to lock; (2) S on the target and on every current Sprint (Release) found, one locking read each, ascending id (L3 `sprints` → `releases`); (3) X on each named WI that exists, ascending id, locking reads (L7); a WI whose `sprint_id` (`release_id`) now names a Sprint (Release) not locked in (2) makes the transaction re-run (L4), which locks it in L3 order, as in FR-IDN-018; (4) every item is checked ([web-api.md](web-api.md#bulk-assignment)), and any failure rolls the transaction back with the problem listing them all; (5) otherwise the changed WIs are updated and one `modify` `workitem` entry per changed WI is inserted, all with one instant (L5, L9), each `changes` = `sprint` (`release`) before and after (L8: the value read in (3)). Unassign from `{id}`: S on `{id}` only, then (3)–(5); a WI in another Sprint (Release) fails, so no other is locked. No board or column lock: the `sprint` and `release` fields move no card (FR-KBN-004…006). The modes are those of a single assignment (FR-SPR-020 / FR-REL-015 above): a Sprint close or Release release takes X on its row and S on its open WIs, so it and a bulk assignment serialise. (P, rmp #206) |
| Role change | Update `project_roles.role` in place, so `entityid` stays stable. Audit `modify` `role`. |
