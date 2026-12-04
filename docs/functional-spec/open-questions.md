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

The items below arose from the user's decisions of 2026-12-04 on fidelity to Claude Code's login ([cli-authentication.md](cli-authentication.md)). None of them is written into the specification; each acceptance criterion there holds whatever the decision.

### OQ-108: How long a login waits, and what happens to the first invocation

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-054, FR-AUTH-055.
- Gap: the specification does not say how long `planner auth login` waits for the hand-back or a pasted code before it gives up, how long a pending login stays completable by a separate invocation (FR-AUTH-055), nor what the first invocation does when a separate invocation completes the login while it is still running.
  - a. Waiting time. Options: 1. (Recommended) The first invocation and the pending login both end 10 minutes after the start of the login, matching the validity of a login code (FR-AUTH-052); the invocation then fails and reports that the login timed out. 2. The first invocation waits until it is stopped; the pending login ends 10 minutes after the start. 3. A longer period, for example 30 minutes, for both.
  - b. Completion by a separate invocation. Options: 1. (Recommended) The first invocation notices the completion, reports success and ends. 2. The first invocation keeps waiting until it times out or is stopped, then reports that the login was completed elsewhere.

### OQ-109: What "1 year" means for a setup token

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-059.
- Gap: a setup token is valid for 1 year. The specification does not say whether that is 365 days or the same UTC date-time one calendar year later, which differ across 29 February.
- Options:
  1. (Recommended) 365 days. Trade-off: one exact duration, consistent with the other lifetimes, which are stated in days and hours.
  2. The same UTC date-time one calendar year later, and 28 February for a token created on 29 February. Trade-off: matches the everyday meaning; needs the leap-day rule.

### OQ-110: Using a setup token through an environment variable

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-009, FR-AUTH-048, FR-AUTH-058 to FR-AUTH-063, FR-AUTH-042.
- Gap: a setup token is bound to a `DEVICE-ID` and used through an environment variable, typically on a machine of continuous integration that is not the device where `planner auth setup-token` ran. The specification does not settle the following points:
  - a. Which `DEVICE-ID` the setup token is bound to, and how the automation presents it. Options: 1. (Recommended) `planner auth setup-token` binds the token to a new `DEVICE-ID` generated for it alone, shows it once with the credential, and the CLI takes both from environment variables. 2. The token is bound to the `DEVICE-ID` of the device where the command ran; the automation supplies that `DEVICE-ID` through an environment variable. 3. As option 2, and the automation must run on that device.
  - b. Precedence. Options: 1. (Recommended) WHERE the environment variable is set, the CLI uses the setup token and ignores any token kept on the device. 2. A token kept on the device takes precedence over the environment variable.
  - c. FR-AUTH-048, read literally, makes a later `planner auth login` revoke every other active token of the user bound to the same `DEVICE-ID`, which includes a setup token bound to that `DEVICE-ID`. Options: 1. (Recommended) FR-AUTH-048 applies to tokens of kind `login` only; a login never revokes a setup token. 2. A login also revokes setup tokens bound to the same `DEVICE-ID`.
  - d. `planner auth logout` while a setup token is supplied through the environment variable. Options: 1. (Recommended) Logout acts only on the token kept on the device and leaves the setup token untouched; setup tokens are revoked on the WEBSITE. 2. Logout revokes the setup token.
  - e. Problem reported when a setup token is expired or revoked. Options: 1. (Recommended) The authentication failure tells the user to create a new one with `planner auth setup-token`. 2. The same message as FR-AUTH-063, telling the user to run `planner auth login`.

### OQ-111: Last use of a setup token in the token list

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-044, FR-AUTH-049.
- Gap: the token list shows `refresheddt` as each token's last use. A setup token is never refreshed, so its `refresheddt` stays equal to its `issueddt` and says nothing about its use.
- Options:
  1. (Recommended) For a setup token, the list shows no last use. Trade-off: nothing misleading is shown; no new data to keep.
  2. For a setup token, the system records the UTC date-time of the last request made with it, and the list shows it. Trade-off: useful for spotting an unused automation token; requires a write on requests made with setup tokens.
  3. Show `refresheddt` as for any token. Trade-off: uniform; shows the creation date as last use.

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
