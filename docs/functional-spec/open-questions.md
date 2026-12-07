---
title: Open questions
status: draft
last-reviewed: 2026-12-07
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093, OQ-094 and OQ-095 were resolved on 2026-12-03 and removed; OQ-096 to OQ-113 were resolved on 2026-12-04 and removed (see [Resolved on 2026-12-04](#resolved-on-2026-12-04)).

## Open items

### OQ-114: Confirm the provisional points of the agent-run API improvements (F1 to F8)

Context: the user decided F1 and F3 to F8 on 2026-12-07 (rmp #205, [cli-agent-run.md](../benchmarks/cli-agent-run.md)). Writing them into the specification needed the points below, which the decisions do not settle. Each is written into the files named with the recommended option, and stays provisional until the user confirms it or chooses the alternative.

1. Title filter and diacritics (FR-VIEW-031). a) (Recommended) Compare without regard to letter case only, as decided; accents and other diacritics count, so `versao` does not match `Versão`. b) Also ignore diacritics, as the name-uniqueness rules do (FR-SPR-016).
2. Title filter of only whitespace (FR-VIEW-031). a) (Recommended) Treat it as absent, so the filter is not applied (consistent with FR-PLT-006). b) Refuse the request.
3. Bulk assignment of a Work Item already in the target Sprint or Release (FR-SPR-025, FR-REL-022). a) (Recommended) Accept it and leave it unchanged, with no audit entry. b) Treat it as a failing item, so the whole operation is refused.
4. Bulk unassignment of a Work Item not assigned to the named Sprint or Release (FR-SPR-026, FR-REL-023). a) (Recommended) Treat it as a failing item, so the whole operation is refused. b) Accept it and leave it unchanged.
5. Refusal of a bulk operation (FR-SPR-027, FR-REL-024). a) (Recommended) Name every failing Work Item and its reason. b) Name the first failing Work Item only.
6. Scope of millisecond precision (FR-PLT-009, FR-WI-026). a) (Recommended) Work Item `starteddt` and `closeddt` and audit `createddt` only: Sprints have no state date-time and none is added; a Release's `releaseddt` stays a calendar date. b) Also add date-times of Sprint activation and close, with millisecond precision. c) Also make `releaseddt` a date-time with millisecond precision.
7. WEBSITE display of millisecond values (FR-PLT-009). a) (Recommended) Keep the WEBSITE format of FR-PLT-008, to the second; only the WEB API and the CLI return milliseconds. b) Show milliseconds on the WEBSITE too.
8. Long-text fields of the audit change details (FR-AUD-019). a) (Recommended) Besides the description, comment text and goal named in the decision, also a tag's `desc`, a user's `photo` and the card order of a board column (for which the entry names the column). b) Only the fields named in the decision (descriptions, comment `text`, Sprint `goal`); a user's `photo` and the card order of a column record previous and new values.
9. Audit entry of a card move (FR-AUD-021). a) (Recommended) Record the board column (board, source column, target column) besides the changed tags and `closeddt`. b) Record the changed tags and `closeddt` only, the column being derivable from the tags.
10. Parent filter (FR-VIEW-029). a) (Recommended) Keep it in the functional specification as written: it was offered by the WEB API and the CLI and named in the technical specification, but no functional requirement stated it until now. b) Remove FR-VIEW-029 and leave the parent filter to the technical specification.

## Resolved on 2026-12-04

Each answer was decided by the user on 2026-12-04 and is written into the files named.

- OQ-096: a new login on a device that already holds a token replaces it, and revokes the user's other active tokens for the same `DEVICE-ID` (FR-AUTH-048).
- OQ-097: the WEBSITE token list shows active tokens only (FR-AUTH-044).
- OQ-098: the list shows each token's last refresh, `refresheddt`, as its last use (FR-AUTH-044, FR-AUTH-049).
- OQ-099: there is no maximum number of active tokens per user (FR-AUTH-005).
- OQ-100: the consent page shows the `DEVICE-ID`, the user's name to display and a statement of the access granted: the user's access in every project where the user holds a role (FR-AUTH-032).
- OQ-101: the CLI detects whether a browser is usable, and also accepts an explicit option that forces the pasted-code mode (FR-AUTH-034, FR-AUTH-050). Superseded the same day by the single login command (FR-AUTH-054); FR-AUTH-034 and FR-AUTH-050 are deprecated.
- OQ-102: the login code is given through non-interactive invocations of the CLI, the second of which takes the code; command and option names are left to the technical specification (FR-AUTH-051). Superseded the same day: the code is pasted on the standard input of the single `planner auth login` invocation, or given to a separate invocation (FR-AUTH-054, FR-AUTH-055); FR-AUTH-051 is deprecated.
- OQ-103: a login code is single-use and valid for 10 minutes (FR-AUTH-052).
- OQ-104: logout always removes the token from the device, and reports whether the server revoked it (FR-AUTH-042).
- OQ-105: presenting a refresh credential that was already replaced revokes the whole token (FR-AUTH-053).
- OQ-106: the central audit log records the creation of a token by a login, its revocation by logout and its revocation by other means, with the token's `DEVICE-ID`; refreshes are not recorded. Recording refreshes too, and recording creation and revocation only, were rejected ([audit-log.md](audit-log.md) FR-AUD-005, FR-AUD-007, FR-AUD-016).
- OQ-107: a new login also revokes the replaced token, whoever its user is, so no token is left orphaned; the entry for that revocation is recorded in the central audit log with the token's `DEVICE-ID`. Leaving it active, and refusing the login until logout, were rejected (FR-AUTH-048; [audit-log.md](audit-log.md) FR-AUD-016).
- OQ-108: a login waits at most 10 minutes, both the first invocation and the pending login; when a separate invocation completes the login, the first invocation notices, reports success and ends (FR-AUTH-066, FR-AUTH-067).
- OQ-109: the 1-year validity of a setup token is 365 days (FR-AUTH-059).
- OQ-110: a setup token is bound to a `DEVICE-ID` generated for it alone and shown with it, and both are supplied through environment variables (FR-AUTH-058, FR-AUTH-060, FR-AUTH-061, FR-AUTH-014); the environment variables take precedence over the token kept on the device (FR-AUTH-061); a login never revokes a setup token (FR-AUTH-048); logout acts only on the token kept on the device (FR-AUTH-042); an expired setup token gives the hint to run `planner auth setup-token` (FR-AUTH-068).
- OQ-111: the token list shows no last use for a setup token (FR-AUTH-044).
- OQ-112: when a request is rejected because the token is revoked, the hint matches the token's kind: `planner auth login` for a token of kind `login`, `planner auth setup-token` for a setup token (FR-AUTH-069).
- OQ-113: `planner auth status` with a token that cannot be used succeeds and reports that the CLI is not logged in, with the token's `kind`, the reason and the command to run (FR-AUTH-064).
