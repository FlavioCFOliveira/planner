---
title: Open questions
status: draft
last-reviewed: 2026-12-04
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093, OQ-094 and OQ-095 were resolved on 2026-12-03 and removed; OQ-096 to OQ-107 were resolved on 2026-12-04 and removed (see [Resolved on 2026-12-04](#resolved-on-2026-12-04)).

## Open items

None.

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
- OQ-107: a new login also revokes the replaced token, whoever its user is, so no token is left orphaned; the entry for that revocation is recorded in the central audit log with the token's `DEVICE-ID`. Leaving it active, and refusing the login until logout, were rejected (FR-AUTH-048; [audit-log.md](audit-log.md) FR-AUD-016).
