---
title: Technical open questions
status: draft
last-reviewed: 2026-12-29
related: [README.md, business-outputs.md, web-api.md, security.md, cli.md, database-schema.md, testing.md, layered-architecture.md, architecture.md, domain-model.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 to TOQ-045 were resolved on 2026-12-03 and removed; TOQ-046, TOQ-047 and TOQ-049 were resolved on 2026-12-04 and removed; TOQ-050 to TOQ-053 were resolved by the user on 2026-12-07 (option a of each) and removed: [web-api.md](web-api.md#website-routes) (Start date-time), [web-api.md](web-api.md#audit-entries), [domain-model.md](domain-model.md#change-capture), [web-api.md](web-api.md#work-item-filter); TOQ-058 was resolved by the user on 2026-12-27 (option a: the CLI honours `SSL_CERT_FILE` and `SSL_CERT_DIR` on macOS) and removed: [cli.md](cli.md#configuration-and-credentials) (Server certificate); TOQ-062 was resolved by the coordinator on 2026-12-29 (option a: the draft of a comment also keeps the page size) and removed: [architecture.md](architecture.md#drafts) (Value, Shown again).

## Open

### TOQ-048: Unverified claims of the CLI login

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test. The `DROP TABLE` grant claim was confirmed by local test [S147] and settled by a `REVOKE` step (U, 2026-12-04; [database-schema.md](database-schema.md#central-migration-2-cli_login)).

| Claim | Where | Check |
|-------|-------|-------|
| macOS `/usr/bin/open <url>` opens the URL in the default browser and exits 0 on success | [cli.md](cli.md#browser-opening) (not implemented yet, backlog #240) | Apple's documentation, or a test on macOS |
| Windows OpenSSH sets `SSH_CONNECTION` or `SSH_TTY` in a remote session | [cli.md](cli.md#browser-opening) (unsupported) | Microsoft's OpenSSH documentation, when Windows is supported |

### TOQ-054: Unverified claims of rmp #206

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| `utf8mb4_uca1400_nopad_as_ci` with `LIKE` matches the FR-VIEW-041 examples (case ignored, `Versão` ≠ `versao`) | [web-api.md](web-api.md#work-item-filter) | Integration test (Work Item filter) |
| A table-level `SELECT, INSERT` grant on `audit_log` covers the column `changes` added later | [database-schema.md](database-schema.md#central-migration-3-ms_dates_audit_changes) | Migration test as the runtime account |
| The `MODIFY … DATETIME(3)` and `ADD COLUMN` steps load on MariaDB 11.8 over tables with foreign keys and CHECKs, and keep every value | same | Migration test |
| The duration of the table rebuilds at NFR-PERF-005 volume for 500 projects | same, Cost | A run of the migration on the performance-test data (T11) |

### TOQ-055: Unverified claims of 2026-12-08 and 2026-12-09

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| An `email` containing `/`, sent as `%2F` in the `{user}` path segment, is routed to `/projects/{p}/members/{user}` and decoded to `/` by `axum` 0.8.9 `Path` ([S157] does not state it) | [web-api.md](web-api.md#member-designation) | Handler test with `a%2Fb@example.com` |
| Whether `reqwest` 0.13.5's default system proxies also read `NO_PROXY` / `no_proxy` ([S159] does not state it); if they do, FR-CLI-016 requires it in the top-level help | [cli.md](cli.md#help-content) | `reqwest` 0.13.5 source, or a local test |
| On MariaDB 11.8, an insert into `uq_sprints_one_active` waits for another transaction's gap lock taken by a locking read that found no row (MySQL documentation [S96] only) | [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement), FR-SPR-008 | Concurrency test: two activations at once |
| The source chain of the `reqwest` 0.13.5 blocking client's error reaches the `io::Error` that wraps the `rustls::Error` of a refused certificate | [cli.md](cli.md#server-certificate-failures) | End-to-end test with a CA the CLI does not trust |
| For `--user=35`, clap's `ContextKind::InvalidArg` holds `--user=35` or `--user` ([S161] does not say) | [cli.md](cli.md#usage-failures) | Unit test of the usage detail with both forms |
| MariaDB 11.8 uses `ix_work_items_assignee` for `assignee_id IS NULL` (MySQL's "IS NULL Optimization" page states it for MySQL; no MariaDB page found) (rmp #217) | [web-api.md](web-api.md#index-coverage) | `EXPLAIN` of the list with `no_assignee=true` in the migration test |
| A table-level grant on `work_items` covers the column `assignee_id` added later (as the `changes` row of TOQ-054) (rmp #217) | [database-schema.md](database-schema.md#project-migration-3-work_item_assignee) | Migration test as the runtime account |

### TOQ-056: Unverified claims of rmp #223

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| `form_urlencoded` 1.2.3, under `serde_html_form` 0.2.8, decodes `+` in a query value as a space, as the WHATWG parser does [S167] | [web-api.md](web-api.md#work-item-filter) | `planner-web` test with `search=a+b` |
| MariaDB 11.8 counts a column's cards from `ix_board_cards_order` alone for an unfiltered `COUNT(*) … WHERE column_id IN (…) GROUP BY column_id` | [web-api.md](web-api.md#index-coverage) | `EXPLAIN` in the repository test |
| The `ADD COLUMN` and `ADD CONSTRAINT` steps of project migration 4 load on MariaDB 11.8, and the runtime account's table-level grant on `board_columns` covers `wip_limit` | [database-schema.md](database-schema.md#project-migration-4-board_wip_limit) | Migration test as the runtime account |
| With `forceFallback: true`, SortableJS 1.15.7 lets `keydown` reach the page during a drag and accepts the element put back by `planner.js` before `onEnd` | [architecture.md](architecture.md#board-page) | Browser check ([testing.md](testing.md#website-render-tests)) |
| An `IntersectionObserver` with the implicit root fires `revealed` for a pager inside a column that scrolls on its own, as the specification's clipping rule [S168] implies, in the browsers of the floor | [architecture.md](architecture.md#board-page) | Browser check |

Verification (rmp #230, 2026-12-10). Each claim was checked by a local test; none is confirmed in official documentation, so the claims stand on these tests:

| Claim | Result | Evidence |
|-------|--------|----------|
| `+` as a space | Confirmed: `form_urlencoded` 1.2.3 under `serde_html_form` 0.2.8 decodes `search=a+b%2Bc` to `a b+c`, and `not%5btag%5D` (lower-case hex) to `not[tag]` | `planner-web/tests/api.rs` `w21_plus_is_a_space_and_the_api_never_redirects` |
| Unfiltered count from `ix_board_cards_order` | Confirmed on MariaDB 11.8.9: with 604 cards, `EXPLAIN` of the unfiltered `COUNT(*) … WHERE column_id IN (…) GROUP BY column_id` gives `type` `range`, `key` `ix_board_cards_order`, `Extra` `Using where; Using index` (index only) | `planner-data-mariadb/tests/integration/repo_work_item_query.rs` `fr_kbn_034_035_column_counts_and_card_pages_under_a_query` |
| Migration 4 and the runtime grant | Confirmed on MariaDB 11.8.9: both steps load, a resumption after each step is a no-op, the runtime account sets, reads and clears `wip_limit` (65,535 included) with no `columns_priv` row, and `ck_board_columns_wip` refuses `open`, `closed` and 0 | `planner-data-mariadb/tests/integration/migration_wip_limit.rs`; `schema.rs` `ck_board_columns_wip` |
| Esc under `forceFallback` | Confirmed in Chromium (Playwright 1.65.1): a card dragged into another column and a tag-column header dragged over others, then Esc, return to their places; the network log holds no write request | Browser check of rmp #230 (screenshot `esc-card-drag-in-progress.png`) |
| `revealed` in a scrolling column | Confirmed in Chromium (Playwright 1.65.1): with the pager of a 60-card column below the column's own scroll area, scrolling that list (not the window) loads the next page once (50 → 60 cards; the test predates the `offset` parameter). Not checked in Firefox or Safari | Browser check of rmp #230 (screenshot `revealed-column-page.png`) |

### TOQ-057: Unverified claims of rmp #232

Claims on pagination that are not confirmed in the official documentation; each needs a local test.

| Claim | Where | Check |
|-------|-------|-------|
| The `COUNT(*)` of the project audit log at 500,000 entries, on every full page, leaves NFR-PERF-003 met for the simple operations running beside it | [web-api.md](web-api.md#cost-of-an-offset) | Performance test at full volume with the `audit_list` step; if it fails, the target or FR-PLT-025 for the audit log is a decision for the user |
| MariaDB 11.8 counts an unfiltered `audit_log` or `work_items` from a secondary index, not from the whole rows | [web-api.md](web-api.md#index-coverage) | `EXPLAIN` in the repository test |
| MariaDB 11.8 accepts an `OFFSET` of 2⁶⁴ − 1 bound as an unsigned 64-bit parameter ([S171] states no range) | [web-api.md](web-api.md#pagination) | Repository test ([testing.md](testing.md#pagination-tests), Data) |
| The offset rule of a board column repeats and skips no card after drags, `Move to end` and drawer edits | [architecture.md](architecture.md#board-page) | Browser check ([testing.md](testing.md#pagination-tests)) |

Verification (rmp #233, 2026-12-27), on the `mariadb:11.8` image; neither confirmed claim is in the official documentation, so both stand on these tests:

| Claim | Result | Evidence |
|-------|--------|----------|
| `OFFSET` 2⁶⁴ − 1 | Confirmed: accepted as a bound unsigned 64-bit parameter; no items and the correct total, in both orders | `planner-data-mariadb/tests/integration/repo_pagination.rs` `assert_intervals` |
| Unfiltered counts from a secondary index | Confirmed at 5,000 rows per table: `EXPLAIN` reads only a secondary index, `uq_work_items_id_kind` for `work_items`, `ix_audit_log_entity` for the project and central `audit_log` | `planner-data-mariadb/tests/integration/repo_pagination.rs` `toq_057_the_unfiltered_counts_read_a_secondary_index` |
| Count of the audit log at 500,000 entries | Open: not measured | — |
| Offset rule of a board column | Open: browser check not done | — |

### TOQ-059: Random source of the server's secrets

Which generator must the server draw its secrets from? For the user to decide (found in rmp #242).

[architecture.md](architecture.md#decisions) A20 stated `OsRng` for every generated secret. The CLI does so (`SysRng`). The server does not, and did not before rmp #242: `random_32` (`planner-business` `internal/secrets.rs`: session ids, CSRF tokens, CLI credentials, `state`, `nonce`, PKCE verifier) and the photo keys (`identity.rs`) use `rand::fill`, the thread-local generator. [security.md](security.md) asks for "CSPRNG bytes" and names no source.

| Option | Consequence |
|--------|-------------|
| a) `SysRng` for every secret | The code changes to match the earlier text; each secret costs a system call, and a failure of the source becomes an error to handle |
| b) The thread-local generator on the server | The specification changes to match the code; `rand` describes it as cryptographic, not reseeded after a virtual machine snapshot is restored, and leaves its fitness to the user [S174] |

### TOQ-060: Positions of the cards with gaps

May the stored positions of a column have gaps after a reorder? For the user to decide, in the functional specification (found in rmp #303).

[FR-KBN-025](../functional-spec/kanban-boards.md), FR-KBN-026 and FR-KBN-043 require that, after a reorder or a move to a named position, the positions of the column's cards are numbered from 1 to n. No interface shows a position; only the order can be seen. The system writes the cards whose number changes: all those after the place for a card put near the start, thousands in the `closed` column of a large project.

| Option | Consequence |
|--------|-------------|
| a) Keep 1 to n | Nothing changes. The cost of a reorder grows with the cards after the place, under the lock of that column |
| b) Require the order only, not the numbers | A reorder writes one card, and now and then a few neighbours to make room; the three requirements and their acceptance criteria change |

### TOQ-061: A request cancelled while its transaction begins

Reported by the independent review of rmp #303, from the source of sqlx 0.9.1, and not reproduced: when a request is cancelled during `BEGIN`, its connection may go back to the pool with the transaction open. It does not depend on this work: `begin` and `begin_read_committed` are alike in it. To settle: reproduce it with a request dropped at that moment, then choose between a check when a connection is acquired, a correction in sqlx, or running the operation in a task that a cancelled request does not stop.

### TOQ-063: Unverified claims of rmp #307

Claims on the page size that are checked or measured only in part; what is open needs a local test.

| Claim | Where | Check |
|-------|-------|-------|
| The menu of the page size control is shown whole in the Work Item list, by the `:has()` rule of `planner.css`, and in the drawer | [architecture.md](architecture.md#pagination-block), Menu | Browser check ([testing.md](testing.md#pagination-tests)) in Firefox and Safari |
| A page of 1,000 rows is read, rendered and shown in an acceptable time and size; no requirement sets a target for a list (NFR-PERF-004) | [web-api.md](web-api.md#cost-of-an-offset) | Measurement on each list other than the Work Item list, the comments with many authors and the boards with many tags first |

Verification (rmp #308, 2026-12-29):

| Claim | Result | Evidence |
|-------|--------|----------|
| Menu shown whole | Confirmed in headless Chrome at 320, 768 and 1440 px, with 0 and 1 rows, and in the drawer. Other browsers: open | Browser check of rmp #308 |
| Page of 1,000 rows | Measured for the Work Item list, single runs of a debug build. Other lists: open | [web-api.md](web-api.md#cost-of-an-offset); `planner-server/tests/integration/board_read.rs` `nfr_perf_003_a_page_of_1000_rows` |

### TOQ-064: Unverified claims of the Overview page

| Claim | Where | Check |
|-------|-------|-------|
| The scroll timeline of `.planner-long` shows the control of a long text exactly when the clamp cuts the text, at every width, and the text can always be opened whole | [architecture.md](architecture.md#overview-page) | Browser check in Chrome, Firefox and Safari, with a short and a long text |

Verification (2026-12-29), signed in on the real server under the SE7 policy:

| Claim | Result | Evidence |
|-------|--------|----------|
| Control shown exactly when the clamp cuts the text | Confirmed in Chromium 159.0 (short, medium and long texts, at widths from 320 to 1920 px), Firefox 162.0 (short and long, at five widths from 500 to 1920 px) and WebKitGTK 2.52.6 (the same texts, at five widths from 320 to 1920 px) | Browser check: the control is visible if and only if the text is higher than its box |
| The text can always be opened whole | Confirmed in the three; by keyboard, with Enter and Space, in Chromium and Firefox. With the `@supports` block removed in Chromium, as in a browser without scroll timelines, the control always shows and opens the text | Browser check |
| Safari | Open: WebKitGTK shares its engine but is not Safari | Browser check in Safari on macOS and iOS |
