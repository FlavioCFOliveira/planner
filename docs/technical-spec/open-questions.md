---
title: Technical open questions
status: draft
last-reviewed: 2026-12-04
related: [README.md, business-outputs.md, web-api.md, security.md, cli.md, database-schema.md, testing.md, layered-architecture.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 to TOQ-045 were resolved on 2026-12-03 and removed.

## Open

### TOQ-046: How long replaced refresh credentials are kept

- Source: [security.md](security.md#refresh), [database-schema.md](database-schema.md#central-database-planner) `refresh_credentials`; FR-AUTH-026, FR-AUTH-053.
- Gap: reuse detection needs the hash of every replaced refresh credential. A `login` token has no maximum lifetime, so its replaced rows grow by one per refresh (at most one per 8 h of use) for as long as it is used. FR-AUTH-053 revokes the token whatever the age of the replaced credential.
- Options:
  1. Keep replaced rows while the token is active; the hourly task deletes all rows of a revoked or expired token. Trade-off: FR-AUTH-053 holds exactly; rows grow without bound for a token in use (about 1,100 per year at three refreshes a day).
  2. (Recommended) Also delete a replaced row 30 days after its `issueddt`, when it would have expired anyway. Trade-off: storage bounded to about 90 rows per token; a replaced credential older than 30 days is then refused as unknown (`REFRESH_INVALID`) and does not revoke the token, a narrowing of FR-AUTH-053 that the user must accept.

### TOQ-047: Revoke the token issued from a login code presented twice

- Source: [security.md](security.md#code-exchange); FR-AUTH-052; RFC 6749 §4.1.2 and RFC 9700 §4.2.4 [S135, S137].
- Gap: FR-AUTH-052 refuses a second use of a login code. Both RFCs say the server SHOULD also revoke the tokens issued from that code, since a second use suggests the code leaked. The functional specification does not ask for it, and doing it is visible to the user (the CLI that logged in loses its token).
- Options:
  1. (Recommended) Revoke: `auth_codes` gains `token_id`, and a second presentation revokes that token, audited `modify` `token`. Trade-off: follows both RFCs; needs a functional rule and an audit case in FR-AUD-016.
  2. Refuse only, as specified now. Trade-off: no change to the functional specification; a leaked code used after the legitimate exchange gains nothing, but one used first goes undetected.

### TOQ-048: Unverified claims of the CLI login

Claims this specification uses that are not confirmed in the official documentation; each needs a source or a local test.

| Claim | Where | Check |
|-------|-------|-------|
| macOS `/usr/bin/open <url>` opens the URL in the default browser and exits 0 on success | [cli.md](cli.md#browser-opening) (future scope) | Apple's documentation, or a test on macOS when macOS is supported |
| Windows OpenSSH sets `SSH_CONNECTION` or `SSH_TTY` in a remote session | [cli.md](cli.md#browser-opening) (unsupported) | Microsoft's OpenSSH documentation, when Windows is supported |
| `DROP TABLE` leaves the table-level grant on `token_grants` in `mysql.tables_priv` | [database-schema.md](database-schema.md#central-migration-2-cli_login) | A local test on MariaDB 11.8 during migration 2's integration test |
