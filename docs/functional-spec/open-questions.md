---
title: Open questions
status: draft
last-reviewed: 2026-12-04
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093, OQ-094 and OQ-095 were resolved on 2026-12-03 and removed.

## Open items

The items below arose from the user's decisions of 2026-12-04 on CLI login and user-wide tokens ([cli-authentication.md](cli-authentication.md)). None of them is written into the specification; each acceptance criterion there holds whatever the decision.

### OQ-096: A second login on a device that already holds a token

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-005, FR-AUTH-033, FR-AUTH-042.
- Gap: the specification does not say what happens when `planner auth login` runs on a device whose CLI already holds a token, active or not. `planner auth logout` revokes "the CLI's current token", which implies the CLI holds one token, but nothing says what becomes of the previous token of the same `DEVICE-ID`.
- Options:
  1. (Recommended) The new login replaces the CLI's current token, and the system revokes every other active token of that user bound to the same `DEVICE-ID`. Trade-off: at most one active token per user and device, so the WEBSITE list stays meaningful; a forgotten token cannot linger.
  2. The new login replaces the CLI's current token on the device; the previous token stays active until it expires or is revoked. Trade-off: simplest; leaves orphan tokens that the CLI can no longer log out of.
  3. The CLI refuses to log in while it holds an active token, and asks for `planner auth logout` first. Trade-off: explicit; adds a step, which an AI agent must handle.

### OQ-097: Which tokens the WEBSITE token list holds

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-044, FR-AUTH-028.
- Gap: FR-AUTH-044 requires the list to hold every active token. It does not say whether revoked or expired tokens also appear, nor for how long.
- Options:
  1. (Recommended) Active tokens only. Trade-off: short, actionable list; a revoked or expired token can no longer be acted on, and the central audit log keeps its history.
  2. Active tokens, and revoked or expired tokens for a fixed period (for example 30 days), marked as such. Trade-off: helps the user see what happened; needs a period and a marking.
  3. Every token ever created, marked by state. Trade-off: complete history; the list grows without limit.

### OQ-098: Whether the token list shows the last use of each token

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-044.
- Gap: the decision lists device and dates, and leaves last use to the specification. Nothing in the decisions requires it.
- Options:
  1. (Recommended) Show the UTC date-time of the token's last refresh. Trade-off: no new data to keep, since each refresh already moves `expiresdt` (FR-AUTH-026); precise to within 1 hour of the last request, because access credentials last 1 hour.
  2. Show the UTC date-time of the last request made with the token. Trade-off: exact; requires a write on every request.
  3. Show no last use. Trade-off: simplest; the user cannot tell a dormant device from an active one, except by `expiresdt`.

### OQ-099: Maximum number of active tokens per user

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-005.
- Gap: FR-AUTH-005 allows several active tokens; no maximum is stated.
- Options:
  1. (Recommended) No maximum. Trade-off: no failure mode to specify; tokens expire after 30 days without use (FR-AUTH-026), which bounds their number in practice.
  2. A fixed maximum (for example 20), beyond which a login is refused until the user revokes a token. Trade-off: bounds the list; a login can fail.
  3. A fixed maximum, beyond which a login revokes the user's least recently refreshed token. Trade-off: logins never fail; a device can lose its token without warning.

### OQ-100: What the consent page shows besides the DEVICE-ID

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-032.
- Gap: the decision requires the consent page to show the device. FR-AUTH-032 requires the `DEVICE-ID`; it does not say whether the page shows anything else.
- Options:
  1. (Recommended) The `DEVICE-ID`, the signed-in user's name to display, and a statement that the client will have the user's access in every project where the user holds a role, outside administration. Trade-off: the user knows whose access is granted and how much; the `DEVICE-ID` alone is opaque.
  2. Option 1 plus the kind of client and the device's host name and operating system as the client reports them. Trade-off: easier to recognise the device; reported values cannot be verified.
  3. The `DEVICE-ID` only. Trade-off: minimal; the user cannot easily tell which device is asking.

### OQ-101: How the CLI chooses between the browser and the pasted code

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-030, FR-AUTH-034.
- Gap: FR-AUTH-034 applies "where the CLI cannot use a browser". The specification does not say how the CLI decides that, nor whether the user or an AI agent can ask for the pasted-code login explicitly.
- Options:
  1. (Recommended) The CLI detects whether it can open a browser and falls back to printing the address; it also accepts an explicit option that asks for the pasted-code login. Trade-off: works unattended where possible; an AI agent or a user on SSH can force the path that suits them.
  2. Detection only. Trade-off: one path less; detection can be wrong (for example a forwarded display), with no way round it.
  3. The CLI always prints the address and also tries to open the browser, accepting whichever completes first: the automatic hand-back or a pasted code. Trade-off: no detection needed; the CLI waits for two inputs at once.

### OQ-102: How the login code is given to the CLI

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-034; [cli.md](cli.md) NFR-USE-001.
- Gap: FR-AUTH-034 says the CLI accepts the pasted login code, not how. The CLI is designed for AI agents, which may not answer an interactive prompt.
- Options:
  1. (Recommended) Two steps: `planner auth login` prints the address and exits; a second invocation, for example `planner auth login --code <code>`, completes the login. Trade-off: each step is a single non-interactive command, suited to AI agents; the CLI must keep the pending login between the two invocations.
  2. An interactive prompt in the same `planner auth login` run. Trade-off: familiar to people; an AI agent must hold the process open and write to its input.
  3. Both. Trade-off: suits both users; two forms to specify and test.

### OQ-103: Validity of a login code

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-034.
- Gap: the specification does not say how many times a login code can be used, how long it stays valid, or whether it is valid only for the CLI and `DEVICE-ID` that started the login.
- Options:
  1. (Recommended) A login code completes at most one login, only for the login that produced it, and expires 10 minutes after it is displayed. Trade-off: a leaked or old code is of little use; the user must paste it promptly.
  2. Single use, valid for the login that produced it, with a longer lifetime (for example 1 hour). Trade-off: more forgiving; a leaked code is useful for longer.
  3. Leave the lifetime to the technical specification and require only single use. Trade-off: fewer functional rules; the lifetime the user sees is then not specified here.

### OQ-104: Logout when the token cannot be revoked

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-042.
- Gap: FR-AUTH-042 has the CLI ask the server to revoke its token and then remove it from the device. It does not say what happens when the server cannot be reached, or refuses because the token is already revoked or expired (FR-AUTH-028).
- Options:
  1. (Recommended) The CLI removes the token from the device in every case, and reports whether the server revoked it. Trade-off: the device is always logged out; a token that could not be revoked stays active until it expires or is revoked on the WEBSITE, and the report says so.
  2. The CLI removes the token only when the server confirms the revocation, or reports it already revoked or expired; otherwise it keeps the token and reports the failure. Trade-off: no active token is ever orphaned; the device stays logged in while the server is unreachable.

### OQ-105: Consequence of presenting a replaced refresh credential

- Source: [cli-authentication.md](cli-authentication.md) FR-AUTH-039, FR-AUTH-040.
- Gap: FR-AUTH-040 refuses a refresh with a refresh credential that has already been replaced. It does not say whether that attempt, a sign that the credential may have been copied, also affects the token.
- Options:
  1. (Recommended) The system also revokes the whole token, so both the legitimate holder and the copy must log in again. Trade-off: limits the damage of a stolen refresh credential; a CLI that loses the response of a refresh is logged out.
  2. The system only refuses the refresh; the token stays active. Trade-off: no unexpected logout; a copied credential goes unnoticed.

### OQ-106: Central audit log entries for logins, refreshes and logouts

- Source: [audit-log.md](audit-log.md) FR-AUD-005, FR-AUD-007; [cli-authentication.md](cli-authentication.md) FR-AUTH-033, FR-AUTH-039, FR-AUTH-042.
- Gap: FR-AUD-007 records in the central audit log every operation that creates, modifies or deletes tokens. Read literally, each refresh, which issues new credentials and moves `expiresdt`, is a modification and would be recorded about once an hour for each active CLI. The specification also does not say which `DEVICE-ID` the entries record when a login is authorised on the WEBSITE or a token is revoked by logout.
  - a. Refreshes. Options: 1. (Recommended) Not recorded; only the creation and the revocation of a token are recorded. 2. Recorded, as FR-AUD-007 now implies.
  - b. `DEVICE-ID` of the entries. Options: 1. (Recommended) The creation of a token records the `DEVICE-ID` the token is bound to; a revocation by logout records the CLI's `DEVICE-ID`; a revocation on the WEBSITE records `GUI`. 2. Every token creation and revocation records `GUI`, because the WEBSITE or the server performs it.
