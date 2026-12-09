---
title: Technical open questions
status: draft
last-reviewed: 2026-12-09
related: [README.md, business-outputs.md, web-api.md, security.md, cli.md, database-schema.md, testing.md, layered-architecture.md, architecture.md, domain-model.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 to TOQ-045 were resolved on 2026-12-03 and removed; TOQ-046, TOQ-047 and TOQ-049 were resolved on 2026-12-04 and removed; TOQ-050 to TOQ-053 were resolved by the user on 2026-12-07 (option a of each) and removed: [web-api.md](web-api.md#website-routes) (Start date-time), [web-api.md](web-api.md#audit-entries), [domain-model.md](domain-model.md#change-capture), [web-api.md](web-api.md#work-item-list-filters).

## Open

### TOQ-048: Unverified claims of the CLI login

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test. The `DROP TABLE` grant claim was confirmed by local test [S147] and settled by a `REVOKE` step (U, 2026-12-04; [database-schema.md](database-schema.md#central-migration-2-cli_login)).

| Claim | Where | Check |
|-------|-------|-------|
| macOS `/usr/bin/open <url>` opens the URL in the default browser and exits 0 on success | [cli.md](cli.md#browser-opening) (future scope) | Apple's documentation, or a test on macOS when macOS is supported |
| Windows OpenSSH sets `SSH_CONNECTION` or `SSH_TTY` in a remote session | [cli.md](cli.md#browser-opening) (unsupported) | Microsoft's OpenSSH documentation, when Windows is supported |

### TOQ-054: Unverified claims of rmp #206

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| `utf8mb4_uca1400_nopad_as_ci` with `LIKE` matches the FR-VIEW-031 examples (case ignored, `Versão` ≠ `versao`) | [web-api.md](web-api.md#work-item-list-filters) | Integration test (Work Item list filters) |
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
