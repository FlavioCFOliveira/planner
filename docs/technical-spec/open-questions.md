---
title: Technical open questions
status: draft
last-reviewed: 2026-12-04
related: [README.md, business-outputs.md, web-api.md, security.md, cli.md, database-schema.md, testing.md, layered-architecture.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 to TOQ-045 were resolved on 2026-12-03 and removed; TOQ-046 and TOQ-047 were resolved on 2026-12-04 and removed.

## Open

### TOQ-048: Unverified claims of the CLI login

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test. The `DROP TABLE` grant claim was confirmed by local test [S147] and settled by a `REVOKE` step (U, 2026-12-04; [database-schema.md](database-schema.md#central-migration-2-cli_login)).

| Claim | Where | Check |
|-------|-------|-------|
| macOS `/usr/bin/open <url>` opens the URL in the default browser and exits 0 on success | [cli.md](cli.md#browser-opening) (future scope) | Apple's documentation, or a test on macOS when macOS is supported |
| Windows OpenSSH sets `SSH_CONNECTION` or `SSH_TTY` in a remote session | [cli.md](cli.md#browser-opening) (unsupported) | Microsoft's OpenSSH documentation, when Windows is supported |

### TOQ-049: Step kind of migration 2's REVOKE

Step 2 of [central migration 2](database-schema.md#central-migration-2-cli_login) (U, 2026-12-04) fits none of the step kinds of D20 (DDL, GRANT, DML), and the checksum layout tags only those three ([database-schema.md](database-schema.md#catalogue)). A `REVOKE` of a grant the account does not hold fails with error 1147, `ER_NONEXISTING_TABLE_GRANT`, "There is no such grant defined for user '%s' on host '%s' on table '%s'" [S148], which `ProjectProvisioner` already ignores (`REVOKE_MISSING_GRANT_ERROR` in `crates/planner-data-mariadb/src/catalogue.rs`); without that, a re-run after a crash between the statement and the step counter update would fail. `REVOKE` commits implicitly [S13]. Options:

- a) A fourth step variant `REVOKE`, checksum tag `REVOKE`, one statement, error 1147 ignored, counter update as for GRANT. Recommended: it mirrors GRANT and keeps the re-run safe. The implementation in progress for rmp #202 (uncommitted on 2026-12-04) does this, with `Step::Revoke` reported as `StepKind::Grant`.
- b) A DML-kind step: not possible, because D20 forbids an implicit commit in a DML step.
- c) A GRANT-kind step whose template is a `REVOKE`: no new tag, but the kind would misname the statement and the 1147 handling would still be needed.
