---
title: Technical open questions
status: draft
last-reviewed: 2026-12-07
related: [README.md, business-outputs.md, web-api.md, security.md, cli.md, database-schema.md, testing.md, layered-architecture.md, architecture.md, domain-model.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 to TOQ-045 were resolved on 2026-12-03 and removed; TOQ-046, TOQ-047 and TOQ-049 were resolved on 2026-12-04 and removed.

## Open

### TOQ-048: Unverified claims of the CLI login

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test. The `DROP TABLE` grant claim was confirmed by local test [S147] and settled by a `REVOKE` step (U, 2026-12-04; [database-schema.md](database-schema.md#central-migration-2-cli_login)).

| Claim | Where | Check |
|-------|-------|-------|
| macOS `/usr/bin/open <url>` opens the URL in the default browser and exits 0 on success | [cli.md](cli.md#browser-opening) (future scope) | Apple's documentation, or a test on macOS when macOS is supported |
| Windows OpenSSH sets `SSH_CONNECTION` or `SSH_TTY` in a remote session | [cli.md](cli.md#browser-opening) (unsupported) | Microsoft's OpenSSH documentation, when Windows is supported |

### TOQ-050: A WEBSITE edit of a `starteddt` that holds milliseconds

Context: the WEBSITE edits `starteddt` to the second ([architecture.md](architecture.md#date-times-and-audit-changes)); the edit form re-submits every field. A Work Item whose `starteddt` was set through the CLI with milliseconds (FR-WI-026) would lose them on any WEBSITE save, and the save would record a `starteddt` change (FR-AUD-017).

a) (Recommended) The edit form also carries the stored value in a hidden field; when the submitted value equals the stored one truncated to the second, the presentation layer sends the stored value, so the milliseconds stay and no change is recorded. A transport mapping, like `color_none` ([web-api.md](web-api.md#website-routes)).
b) The control uses `step="0.001"` and a value with milliseconds, so the browser shows them, against OQ-114.7.
c) Accept the loss: a WEBSITE save stores `.000` and records the change.

### TOQ-051: `changes` of `modify` entries written before the migration

Context: entries written before central migration 3 and project migration 2 ([database-schema.md](database-schema.md#central-migration-3-ms_dates_audit_changes)) recorded no change details (FR-AUD-004, deprecated); FR-AUD-017 now requires them on every `modify` entry.

a) (Recommended) `changes` is `null` for them: the WEB API and the CLI return `null`, the WEBSITE shows no change list.
b) `[]`, which reads as "no field changed".
c) `null` plus an extension member such as `"changes_recorded": false`.

### TOQ-052: A `modify` operation that changes no field

Context: with change capture an operation can find that it changed nothing, for example a `PATCH` that repeats the stored values. The Work Item update already writes its entry only "when something changed" (`planner-business` `work_items.rs`); the other units are not specified.

a) (Recommended) No entry: no state was modified (FR-AUD-002), as for the no-op requests of [web-api.md](web-api.md#resource-map).
b) An entry with `changes` `[]`.

### TOQ-053: What else the title filter ignores

Context: FR-VIEW-031 ignores letter case only. The specified comparison, `utf8mb4_uca1400_nopad_as_ci` with `LIKE` ([web-api.md](web-api.md#work-item-list-filters)), is accent-sensitive and case-insensitive [S6], but a UCA `_ci` collation may also equate other tertiary differences, such as full-width and normal-width letters, as D5's `_ai_ci` collation does [S22].

a) (Recommended) Accept those equalities, as D5 accepted them for names; the integration test records them.
b) Compare case only, for example `LOWER(title) LIKE LOWER(?)` on the binary column; its case mapping on MariaDB 11.8 is not confirmed in the official documentation and needs a local test.

### TOQ-054: Unverified claims of rmp #206

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| `utf8mb4_uca1400_nopad_as_ci` with `LIKE` matches the FR-VIEW-031 examples (case ignored, `Versão` ≠ `versao`) | [web-api.md](web-api.md#work-item-list-filters) | Integration test (Work Item list filters) |
| A table-level `SELECT, INSERT` grant on `audit_log` covers the column `changes` added later | [database-schema.md](database-schema.md#central-migration-3-ms_dates_audit_changes) | Migration test as the runtime account |
| The `MODIFY … DATETIME(3)` and `ADD COLUMN` steps load on MariaDB 11.8 over tables with foreign keys and CHECKs, and keep every value | same | Migration test |
| The duration of the table rebuilds at NFR-PERF-005 volume for 500 projects | same, Cost | A run of the migration on the performance-test data (T11) |
