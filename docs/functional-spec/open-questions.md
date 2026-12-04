---
title: Open questions
status: draft
last-reviewed: 2026-12-04
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093, OQ-094 and OQ-095 were resolved on 2026-12-03 and removed; OQ-096 to OQ-106 were resolved on 2026-12-04 and removed (see [Resolved on 2026-12-04](#resolved-on-2026-12-04)).

## Open items

### OQ-107: A new login on a device whose token belongs to another user

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-048, FR-AUTH-043; [audit-log.md](audit-log.md) FR-AUD-016.
- Gap: FR-AUTH-048, decided on 2026-12-04, has a new login replace the token the CLI holds and revoke the other active tokens of the same user bound to the same `DEVICE-ID`. When the token the CLI holds belongs to a different user, it is replaced on the device but is not among the new user's tokens, so nothing revokes it: it stays active, held by no CLI, until it expires or its owner revokes it on the WEBSITE.
- Options:
  1. (Recommended) The system also revokes the replaced token, whatever its user. Trade-off: no token is left active without a CLI to use or log out of it; one user's login ends another user's token on that device, which that user then sees disappear from their list.
  2. The replaced token stays active until it expires or its owner revokes it. Trade-off: one user's action never touches another user's token; leaves an orphan token for up to 30 days.
  3. The CLI refuses the login while it holds another user's active token, and asks for `planner auth logout` first. Trade-off: explicit and touches no one's token silently; adds a step, which an AI agent must handle.

## Resolved on 2026-12-04

Each answer was decided by the user on 2026-12-04 and is written into the files named.

- OQ-096: a new login on a device that already holds a token replaces it, and revokes the user's other active tokens for the same `DEVICE-ID` (FR-AUTH-048).
- OQ-097: the WEBSITE token list shows active tokens only (FR-AUTH-044).
- OQ-098: the list shows each token's last refresh, `refresheddt`, as its last use (FR-AUTH-044, FR-AUTH-049).
- OQ-099: there is no maximum number of active tokens per user (FR-AUTH-005).
- OQ-100: the consent page shows the `DEVICE-ID`, the user's name to display and a statement of the access granted: the user's access in every project where the user holds a role (FR-AUTH-032).
- OQ-101: the CLI detects whether a browser is usable, and also accepts an explicit option that forces the pasted-code mode (FR-AUTH-034, FR-AUTH-050).
- OQ-102: the login code is given through non-interactive invocations of the CLI, the second of which takes the code; command and option names are left to the technical specification (FR-AUTH-051).
- OQ-103: a login code is single-use and valid for 10 minutes (FR-AUTH-052).
- OQ-104: logout always removes the token from the device, and reports whether the server revoked it (FR-AUTH-042).
- OQ-105: presenting a refresh credential that was already replaced revokes the whole token (FR-AUTH-053).
- OQ-106: the central audit log records the creation of a token by a login, its revocation by logout and its revocation by other means, with the token's `DEVICE-ID`; refreshes are not recorded. Recording refreshes too, and recording creation and revocation only, were rejected ([audit-log.md](audit-log.md) FR-AUD-005, FR-AUD-007, FR-AUD-016).
