---
title: CLI authentication and DEVICE-ID
status: draft
last-reviewed: 2026-12-04
related: [cli.md, actors-and-roles.md, users-and-identity.md, audit-log.md, multi-project.md]
---

# CLI authentication and DEVICE-ID

## Overview

The user logs in from the CLI. The CLI opens the user's browser on the WEBSITE; the user signs in, if not yet signed in, and authorises the CLI on a consent page; the WEBSITE then hands the authorisation back to the CLI automatically. Without a usable browser, the user opens the address the CLI prints and pastes back into the CLI the login code the WEBSITE displays.

A login creates a token for the user, bound to the device the CLI runs on, identified by its `DEVICE-ID`. A token is made of a short-lived access credential, which the CLI presents with every request, and a refresh credential, which the CLI uses on its own to obtain new access credentials. A token gives exactly the access its user has, at the time of each request, in every project where the user holds a role; it carries no per-project grants. Tokens are created only by logging in; the WEBSITE lists and revokes them, and logging out of the CLI revokes the CLI's current token. The `DEVICE-ID` also records the origin of every change in the audit log.

These rules were decided by the user on 2026-12-04, together with the answers to the open questions they raised (former OQ-096 to OQ-107), replacing tokens issued on the WEBSITE with per-project grants and an expiry chosen at issue. Withdrawn requirements are kept, marked deprecated, under [Deprecated requirements](#deprecated-requirements).

## Functional Requirements

### Login

- FR-AUTH-030: WHEN the user runs `planner auth login`, the CLI SHALL start a login: it SHALL open the user's browser on the WEBSITE's consent page and send its `DEVICE-ID` with the login, without the user entering it. A device-code flow, in which the user types on the WEBSITE a code shown by the CLI, was considered and rejected by the user on 2026-12-04.
- FR-AUTH-031: IF the user is not signed in to the WEBSITE when the login reaches it, THEN the WEBSITE SHALL first have the user sign in through the Identity Provider (FR-IDN-001) and SHALL then show the consent page.
- FR-AUTH-032: The consent page SHALL show the `DEVICE-ID` of the device that requests the authorisation, the signed-in user's name to display (FR-IDN-021, FR-IDN-030), and a statement that the client will have the user's access in every project where the user holds a role. It SHALL let the user either authorise the CLI or refuse.
- FR-AUTH-033: WHEN the user authorises the CLI on the consent page, the system SHALL create a token for the signed-in user, bound to the `DEVICE-ID` sent with the login (FR-AUTH-009), and the WEBSITE SHALL hand the authorisation back automatically to the CLI that started the login, on the same device, without the user copying anything. The CLI SHALL then keep the token on the device and report that the login succeeded.
- FR-AUTH-034: The CLI SHALL detect whether a browser is usable on the device. WHERE it is not (for example over SSH or on a machine without a graphical session), or WHERE the pasted-code mode is forced (FR-AUTH-050), the CLI SHALL use the pasted-code mode: it SHALL print the address of the consent page instead of opening it. The user SHALL be able to open that address in a browser on any device. WHEN the user authorises the CLI there, the WEBSITE SHALL display a login code, and the CLI SHALL accept that login code from the user and complete the login with it (FR-AUTH-051). The token created SHALL be bound to the `DEVICE-ID` of the CLI that started the login, not to the device where the browser runs.
- FR-AUTH-035: IF the user refuses on the consent page, THEN the system SHALL create no token, the WEBSITE SHALL display no login code, and the CLI that receives the refusal automatically SHALL report that the login was refused.
- FR-AUTH-036: IF the user who signs in is deactivated, THEN the login SHALL fail and no token SHALL be created (FR-IDN-014).
- FR-AUTH-050: The CLI SHALL accept an explicit option of `planner auth login` that forces the pasted-code mode (FR-AUTH-034) even where a browser is usable.
- FR-AUTH-051: In the pasted-code mode, the login SHALL take two non-interactive invocations of the CLI: the first SHALL print the address of the consent page and end without waiting for any input; a second invocation, given the login code, SHALL complete the login. Neither invocation SHALL prompt for input. The CLI SHALL keep the pending login on the device between the two invocations. The names of the commands and options are left to the technical specification.
- FR-AUTH-052: A login code SHALL complete at most one login, and SHALL be valid for 10 minutes from the moment the WEBSITE displays it. IF a login code that has already completed a login, or that was displayed 10 minutes ago or more, is given to the CLI, THEN the system SHALL refuse the login and create no token.
- FR-AUTH-048: WHEN a login completes on a device whose CLI already holds a token, the CLI SHALL replace that token with the new one, and the system SHALL revoke the replaced token, whoever its user is, and every other active token of the user who logged in that is bound to the same `DEVICE-ID`. No token is thereby left active without a CLI holding it. Leaving the replaced token of another user active, and refusing the login until `planner auth logout`, were considered and rejected by the user on 2026-12-04.

### Tokens and credentials

- FR-AUTH-037: A token SHALL consist of an access credential and a refresh credential. The CLI SHALL present the access credential with every request to the WEB API; it SHALL present the refresh credential only to obtain new credentials (FR-AUTH-038).
- FR-AUTH-025: WHEN a token is created by a login, the system SHALL set its `issueddt` to the UTC date and time of the login, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)).
- FR-AUTH-049: The system SHALL set a token's `refresheddt` to the UTC date and time of its creation by a login, and SHALL set it again to the UTC date and time of each successful refresh, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). `refresheddt` is the token's last use. It SHALL NOT be editable.
- FR-AUTH-002: An access credential SHALL be valid for 1 hour from its issue. It SHALL be expired from the moment the current UTC date-time reaches its issue date-time plus 1 hour.
- FR-AUTH-038: WHEN the CLI needs to send a request and its access credential has expired, or the server rejects it as expired, the CLI SHALL obtain a new access credential by presenting the refresh credential, without any action by the user.
- FR-AUTH-039: WHEN a refresh succeeds, the system SHALL issue a new access credential and a new refresh credential for the same token, and the refresh credential presented SHALL become invalid from that moment. Each refresh credential is therefore used at most once.
- FR-AUTH-026: A refresh credential SHALL expire after 30 days without use: because a used refresh credential is replaced (FR-AUTH-039), it SHALL be expired from the moment the current UTC date-time reaches its issue date-time plus 30 days. The token's `expiresdt` SHALL be that moment for its current refresh credential, that is, its `refresheddt` plus 30 days (FR-AUTH-049), persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)), and SHALL move forward at each refresh. A token is expired from the moment the current UTC date-time reaches its `expiresdt`. Neither `issueddt` nor `expiresdt` SHALL be editable. A token SHALL have no maximum lifetime: a token in use is refreshed indefinitely, and the 30 days count from its last use. A single long-lived token was considered and rejected by the user on 2026-12-04.
- FR-AUTH-040: IF a refresh presents a refresh credential that is expired, that has already been replaced, that belongs to a revoked token, or that is presented with a `DEVICE-ID` other than the token's, THEN the system SHALL refuse the refresh and issue no credential, and the CLI SHALL report that a new login (`planner auth login`) is needed.
- FR-AUTH-053: IF a refresh presents a refresh credential that has already been replaced, THEN, besides refusing the refresh (FR-AUTH-040), the system SHALL revoke the whole token.
- FR-AUTH-041: A token SHALL be active WHILE it is neither revoked nor expired.

### Revocation, logout and the token list

- FR-AUTH-042: WHEN the user runs `planner auth logout`, the CLI SHALL ask the server to revoke the CLI's current token and SHALL remove that token from the device in every case, including when the server cannot be reached or refuses the revocation. The CLI SHALL report whether the server revoked the token.
- FR-AUTH-004: The system SHALL allow the user to revoke, on the WEBSITE, any of their own tokens at any time.
- FR-AUTH-043: WHEN a token is revoked, by logout (FR-AUTH-042), on the WEBSITE (FR-AUTH-004), by a new login on the same device (FR-AUTH-048), by the reuse of a replaced refresh credential (FR-AUTH-053) or by the deactivation of its user (BR-AUTH-004), both its access credential and its refresh credential SHALL be invalid from that moment.
- FR-AUTH-044: The WEBSITE SHALL list the user's own tokens. The list SHALL hold the user's active tokens only, and SHALL show, for each token, its `DEVICE-ID`, its `issueddt`, its `refresheddt` as the token's last use (FR-AUTH-049) and its `expiresdt`.
- FR-AUTH-005: The system SHALL allow a user to have several active tokens at the same time, with no maximum number, and to revoke each one individually.
- FR-AUTH-045: Tokens SHALL be created only by a login from the CLI (FR-AUTH-030) or from another WEB API client (FR-AUTH-024). The WEBSITE SHALL NOT offer the issue of a token, and the CLI SHALL NOT accept a token or a credential entered by hand. Issuing tokens by hand on the WEBSITE was considered and rejected by the user on 2026-12-04.
- FR-AUTH-028: IF a request would revoke a token that is already revoked, THEN the system SHALL refuse it.

### Permissions

- FR-AUTH-008: WHEN a request is made with a token, the system SHALL give the token, in each project, exactly the permissions that the user's role in that project gives at the time of the request (FR-ACC-002 to FR-ACC-005); in a project where the user holds no role, the token SHALL give no permission. A token SHALL carry no per-project grant and no permission level of its own, and SHALL NOT be limited to part of the user's projects.
- FR-AUTH-046: WHERE the token's user is a platform administrator, the token SHALL give, in each project, only the permissions of the role the administrator holds in that project, and SHALL give no access to a project where the administrator holds no role. Administration remains available on the WEBSITE only (FR-CLI-006). Giving administrators full or read-only access through a token was considered and rejected by the user on 2026-12-04.
- FR-AUTH-047: A token SHALL NOT give access to any platform-level operation, including the operations excluded by FR-CLI-006, even when its user is a platform administrator. The only exception is FR-AUTH-027.
- FR-AUTH-027: The system SHALL allow any valid token (active, and presented with a valid access credential and its matching `DEVICE-ID`, FR-AUTH-011) to read the `photo` and the name to display of any user, whether or not that user holds a role in a project where the token's user holds a role. The name to display is the one FR-IDN-021 defines: the user's `displayname` when set, otherwise the user's `name`. This exception to FR-AUTH-047 is read-only and covers only those two values; it grants no other access to user profiles or to any project.

### Other WEB API clients

- FR-AUTH-024: Clients of the WEB API other than the CLI SHALL be allowed, under exactly the rules this file states for the CLI: a token created by the same login (FR-AUTH-030 to FR-AUTH-036) and bound to the client's own `DEVICE-ID` (FR-AUTH-023), the same login code rules (FR-AUTH-050 to FR-AUTH-052), the same token replacement (FR-AUTH-048), the same credentials, lifetimes and refresh (FR-AUTH-037 to FR-AUTH-041, FR-AUTH-049, FR-AUTH-053), the same permissions (FR-AUTH-008, FR-AUTH-046, FR-AUTH-047), the `DEVICE-ID` on every request, and no access to the operations excluded by FR-CLI-006.

### Device binding

- FR-AUTH-009: WHEN a token is created by a login, the system SHALL bind it to the `DEVICE-ID` the CLI sent with the login (FR-AUTH-030). The token SHALL remain bound to that `DEVICE-ID` for its whole life, across every refresh.
- FR-AUTH-010: WHEN the server receives a request or a refresh with a token's credential, it SHALL check that the `DEVICE-ID` sent with it matches the `DEVICE-ID` the token is bound to.
- FR-AUTH-011: IF a request presents an access credential that is expired or that belongs to a revoked or expired token, or presents it with a non-matching `DEVICE-ID`, THEN the server SHALL reject the request.
- FR-AUTH-029: WHEN the server receives a request with a token, it SHALL check the token itself (expiry, revocation and `DEVICE-ID`, FR-AUTH-011) before any check on the token's user, such as whether the user is deactivated. As a consequence, a request made with a token of a deactivated user SHALL be rejected under FR-AUTH-011 because the token is revoked (FR-IDN-012, BR-AUTH-004), and SHALL NOT be refused on the ground that the user is deactivated.

### DEVICE-ID

- FR-AUTH-012: WHEN the CLI runs and finds no `DEVICE-ID` on the device, the CLI SHALL generate one.
- FR-AUTH-021: WHEN the CLI runs and finds a `DEVICE-ID` on the device, the CLI SHALL reuse it, so that tokens bound to that `DEVICE-ID` remain valid.
- FR-AUTH-023: IF a `DEVICE-ID` sent with a login does not match `[A-Za-z0-9]{24}`, THEN the system SHALL refuse the login and create no token. As a consequence, no token can be bound to `GUI`.
- FR-AUTH-013: The CLI-generated `DEVICE-ID` SHALL be a random string of 24 characters drawn from uppercase letters, lowercase letters and digits, matching `[A-Za-z0-9]{24}`.
- FR-AUTH-014: The CLI SHALL send its `DEVICE-ID` with every request to the WEB API.
- FR-AUTH-015: Changes made through the WEBSITE SHALL use the fixed, reserved `DEVICE-ID` `GUI`, the same for all users.
- FR-AUTH-016: The CLI SHALL NOT use `GUI` as its `DEVICE-ID`.

### Deprecated requirements

The following identifiers are withdrawn and kept so that they are never reused.

- FR-AUTH-001 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-030, FR-AUTH-033 and FR-AUTH-045. It let the user issue a token on the WEBSITE.
- FR-AUTH-003 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-002 and FR-AUTH-026. It let the user choose a token expiry of 1 to 365 days at issue.
- FR-AUTH-006 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-008. It required a `read` or `read+write` level for each project a token covered.
- FR-AUTH-007 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-008. It limited a token to the permissions granted to it at issue.
- FR-AUTH-017 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-004, FR-AUTH-042, FR-AUTH-044 and FR-AUTH-045. It confined issuing, listing and revoking tokens to the WEBSITE.
- FR-AUTH-018 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-008. It defined the `read` and `read+write` levels.
- FR-AUTH-019 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-008 and FR-AUTH-047. It limited tokens to per-project permissions.
- FR-AUTH-020 (DEPRECATED 2026-12-04): No longer applicable: tokens carry no per-project permission to remove when a project is deleted. It removed every token permission for a deleted project.
- FR-AUTH-022 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-046. It gave an administrator's token exactly its per-project grant, whether or not the administrator held a role.

## Non-Functional Requirements

- NFR-SEC-001: Token validity (expiry and revocation of the token and of its credentials, and the `DEVICE-ID` binding) and the token's permissions SHALL always be checked server-side.

## Business Rules

- BR-AUTH-001: Every change, whether from the CLI or the WEBSITE, has a `DEVICE-ID`.
- BR-AUTH-002: Every change made through the CLI remains attributed to the user who created the token by logging in.
- BR-AUTH-003: The `DEVICE-ID` is recorded only in the project's audit log, never as a field of Work Items, comments or other domain entities ([audit-log.md](audit-log.md)).
- BR-AUTH-004: Deactivating a user revokes all of the user's tokens ([users-and-identity.md](users-and-identity.md#deactivation)). A later request with one of those tokens is rejected because the token is revoked, not because the user is deactivated (FR-AUTH-029).
- BR-AUTH-005: A token never gives more access than its user has in a project at the time of a request, and gives no access outside projects, apart from the reads of FR-AUTH-027. A change of the user's role in a project takes effect on the user's tokens at the next request.

## Use Cases

### UC-AUTH-001: Log in from the CLI

- Actor: user, through the CLI and the WEBSITE.
- Trigger: the user wants the CLI on a device to act on their behalf.
- Preconditions: the user is not deactivated; the CLI holds a `DEVICE-ID` on the device (FR-AUTH-012, FR-AUTH-021).
- Main flow:
  1. The user runs `planner auth login`.
  2. The CLI opens the user's browser on the WEBSITE's consent page, sending its `DEVICE-ID` (FR-AUTH-030).
  3. The WEBSITE shows the consent page with the `DEVICE-ID`, the user's name to display and the statement of the access granted (FR-AUTH-032).
  4. The user authorises the CLI.
  5. The system creates a token bound to the `DEVICE-ID`, and the WEBSITE hands the authorisation back to the CLI automatically (FR-AUTH-033).
  6. The CLI keeps the token on the device, replacing any token it held, and reports that the login succeeded; the system revokes the replaced token, whoever its user is, and the user's other active tokens bound to the same `DEVICE-ID` (FR-AUTH-048).
- Alternate flows:
  - 3a. The user is not signed in to the WEBSITE: the WEBSITE has the user sign in through the Identity Provider, then shows the consent page (FR-AUTH-031).
  - 2a. The CLI detects no usable browser, or the pasted-code mode is forced (FR-AUTH-050): the CLI prints the address of the consent page and ends; the user opens it in a browser on any device and authorises the CLI; the WEBSITE displays a login code; within 10 minutes, the user gives the code to a second invocation of the CLI, which completes the login (FR-AUTH-034, FR-AUTH-051, FR-AUTH-052).
  - 2b. The login code has already been used, or was displayed 10 minutes ago or more: the login is refused and no token is created (FR-AUTH-052).
  - 4a. The user refuses: no token is created and the WEBSITE displays no login code; the CLI that receives the refusal reports that the login was refused (FR-AUTH-035).
  - 3b. The user who signs in is deactivated: the login fails and no token is created (FR-AUTH-036).
- Postconditions: on success, an active token exists for the user, bound to the CLI's `DEVICE-ID`, with an `issueddt` and a `refresheddt` equal to the time of the login and an `expiresdt` 30 days after it (FR-AUTH-025, FR-AUTH-026, FR-AUTH-049), and the CLI holds its access and refresh credentials.

### UC-AUTH-002: Log out from the CLI

- Actor: user, through the CLI.
- Trigger: the user no longer wants the CLI on this device to act on their behalf.
- Preconditions: the CLI holds a token on the device.
- Main flow:
  1. The user runs `planner auth logout`.
  2. The CLI asks the server to revoke its current token, and the system revokes it, invalidating both credentials (FR-AUTH-042, FR-AUTH-043).
  3. The CLI removes the token from the device and reports that the server revoked it.
- Alternate flows:
  - 2a. The server cannot be reached or refuses the revocation: the CLI still removes the token from the device and reports that the server did not revoke it (FR-AUTH-042).
- Postconditions: the CLI holds no token on the device; the token is revoked, except in alternate flow 2a.

### UC-AUTH-003: Revoke a token on the WEBSITE

- Actor: user, on the WEBSITE.
- Trigger: the user wants to stop a device from acting on their behalf, for example a lost device.
- Preconditions: the user is signed in to the WEBSITE and has at least one active token.
- Main flow:
  1. The user opens the list of their active tokens, which shows each token's `DEVICE-ID`, `issueddt`, last use (`refresheddt`) and `expiresdt` (FR-AUTH-044).
  2. The user revokes one token (FR-AUTH-004).
  3. The system revokes it, invalidating both its credentials (FR-AUTH-043).
- Alternate flows:
  - 2a. The token is already revoked: the request is refused (FR-AUTH-028).
- Postconditions: the token is revoked; the user's other tokens are unchanged (FR-AUTH-005).

Acceptance criteria:

- Given a user signed in to the WEBSITE and a CLI with `DEVICE-ID` `A` on a device with a usable browser, when the user runs `planner auth login` and authorises the CLI on the consent page, then the consent page showed `A`, a token bound to `A` is created for the user, the CLI receives it without the user copying anything, and the CLI reports success.
- Given a user not signed in to the WEBSITE, when they run `planner auth login`, then the WEBSITE has them sign in through the Identity Provider before it shows the consent page.
- Given a CLI with `DEVICE-ID` `A` on a machine without a usable browser, when the user runs `planner auth login`, then the CLI prints the address of the consent page; when the user opens it on another device, authorises the CLI and pastes the displayed login code into the CLI, then a token bound to `A` is created and the CLI reports success.
- Given a user with `displayname` `ana` and a login in progress from a CLI with `DEVICE-ID` `A`, when the consent page is shown, then it shows `A`, `ana`, and a statement that the client will have the user's access in every project where the user holds a role.
- Given a device with a usable browser, when `planner auth login` is run with the option that forces the pasted-code mode, then the CLI prints the address of the consent page instead of opening the browser.
- Given the pasted-code mode, when `planner auth login` is run, then it prints the address and ends without waiting for input; when a second invocation is given the displayed login code, then the login completes without any prompt.
- Given a login code that has already completed a login, when it is given to the CLI again, then the login is refused and no token is created.
- Given a login code displayed at 10:00 UTC, when it is given to the CLI at 10:09 UTC, then the login completes; when it is given at 10:10 UTC or later, then the login is refused and no token is created.
- Given user `u` whose CLI on device `A` holds token `T1`, and another active token `T2` of `u` also bound to `A`, when `u` logs in again on that device, then the CLI holds the new token only, and `T1` and `T2` are revoked; `u`'s tokens bound to other devices are unchanged.
- Given a CLI on device `A` holding an active token `T1` of user `u`, when user `v` logs in on that device, then the CLI holds `v`'s new token only, `T1` is revoked and no longer appears in `u`'s token list, and an entry for the revocation of `T1`, with `deviceid` `A`, is appended to the central audit log (FR-AUD-016).
- Given a user with 50 active tokens, when they log in from another device, then the login succeeds.
- Given a login in progress, when the user refuses on the consent page, then no token is created, no login code is displayed, and the CLI that receives the refusal reports that the login was refused.
- Given a deactivated user, when they try to log in from the CLI, then the login fails and no token is created.
- Given a login whose `DEVICE-ID` is `GUI` or does not match `[A-Za-z0-9]{24}`, then the login is refused and no token is created.
- Given a token whose access credential was issued at 10:00 UTC, when it is presented at 11:00 UTC or later, then the server rejects it as expired.
- Given a CLI whose access credential has expired and whose refresh credential is valid, when an AI agent runs a command, then the CLI obtains a new access credential and a new refresh credential without any action by the user, and the command succeeds; the token's `expiresdt` becomes 30 days after that refresh.
- Given a token whose current refresh credential was issued 30 days ago or more and has not been used, when the CLI presents it, then the refresh is refused, no credential is issued, and the CLI reports that a new login is needed.
- Given a refresh credential that was used in a successful refresh, when it is presented again, then the refresh is refused, no credential is issued, and the whole token is revoked, so that a request or a refresh with the token's current credentials is also rejected.
- Given a token created 400 days ago and refreshed yesterday, when the CLI refreshes it today, then the refresh succeeds and the token's `expiresdt` becomes 30 days after today.
- Given a CLI holding an active token, when the user runs `planner auth logout`, then the token is revoked, the CLI holds no token on the device, the CLI reports that the server revoked it, and a request or a refresh with either of the token's former credentials is rejected.
- Given a CLI holding an active token and a server that cannot be reached, when the user runs `planner auth logout`, then the CLI holds no token on the device and reports that the server did not revoke the token, and the token still appears as active in the WEBSITE list.
- Given a user with active tokens bound to `A` and `B`, when they revoke the token bound to `A` on the WEBSITE, then requests and refreshes with that token's credentials are rejected, and the token bound to `B` still works.
- Given a user with one active token, one revoked token and one expired token, when they open the token list on the WEBSITE, then it holds only the active token, with its `DEVICE-ID`, `issueddt`, `refresheddt` and `expiresdt`; given that token was last refreshed at 09:15 UTC today, its `refresheddt` is 09:15 UTC today.
- Given a revoked token, when its user tries to revoke it again on the WEBSITE, then the request is refused (FR-AUTH-028).
- Given a user with an active token who is then deactivated, when the token is used to modify a Work Item or to refresh, then the server rejects the request because the token is revoked, not because the user is deactivated (FR-AUTH-029).
- Given a platform administrator with no role in project `p` and an active token, when the token is used to read or to modify anything in `p`, then the request is refused; when the administrator lists projects through the CLI, then `p` is not listed.
- Given a user with the `member` role in project `p` and an active token, when the token is used to modify a Work Item in `p`, then the request is accepted; when the user's role in `p` is then changed to `viewer`, a later attempt with the same token to modify a Work Item in `p` is rejected, and reading `p` is still accepted.
- Given a user with the `member` role in projects `p` and `q` and one active token, when the token is used to modify Work Items in `p` and in `q`, then both requests are accepted.
- Given an active token held by a `member`, when it is used to configure a Kanban board, then the request is rejected, because board configuration requires the `owner` role.
- Given a user with a role in project `p` and an active token, when an administrator deletes `p`, then the token remains active, any request with it on `p` is refused, and its access to the user's other projects is unchanged.
- Given a token bound to device `A`, when a request or a refresh presents one of its credentials with device `B`, then the server rejects it.
- Given a device with no `DEVICE-ID`, when the CLI runs, then it generates a `DEVICE-ID` matching `[A-Za-z0-9]{24}`.
- Given a device with an existing `DEVICE-ID` and an active token, when the CLI runs again, including after its binary is replaced, then it reuses that `DEVICE-ID` and the token remains valid.
- Given the WEBSITE, then it offers no way to issue a token; given the CLI, then it offers no way to enter a token or a credential by hand.
- Given a third-party client with its own `DEVICE-ID` that logged in through the same flow, when it calls the WEB API to create a Work Item in a project where its user holds the `member` role, then the request is accepted.
- Given a third-party client, when it tries to create a project, then the request is refused.
- Given a valid token of a user who holds a role only in project `p`, and a user with no role in `p` whose `displayname` is `ana`, when the token is used to read that user's `photo` and name to display, then the request is accepted and the name returned is `ana`; when it is used to change that user's `displayname` or to read their `email`, then the request is refused.
- Given a valid token of a user who holds a role only in project `p`, and a user with no role in `p`, `name` `Ana Silva` and no `displayname`, when the token is used to read that user's name to display, then the name returned is `Ana Silva`.

## Inputs / Outputs

Token:

| Field | Description | Required |
|-------|-------------|----------|
| User | The user who created the token by logging in (FR-AUTH-033). | Yes (automatic) |
| `DEVICE-ID` | The device the token is bound to, sent by the CLI with the login (FR-AUTH-009). | Yes (automatic) |
| `issueddt` | Date-time of the login that created the token, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); set by the system (FR-AUTH-025). | Yes (automatic) |
| `refresheddt` | Date-time of the token's last use: its creation or its latest successful refresh, UTC, persisted in UTC; set by the system (FR-AUTH-049). | Yes (automatic) |
| `expiresdt` | Date-time at which the current refresh credential expires: `refresheddt` plus 30 days, UTC, persisted in UTC; moves forward at each refresh (FR-AUTH-026). | Yes (automatic) |
| Access credential | Presented with every request; valid for 1 hour from its issue (FR-AUTH-002, FR-AUTH-037). | Yes (automatic) |
| Refresh credential | Presented only to refresh; replaced at each refresh; expires 30 days after its issue (FR-AUTH-026, FR-AUTH-039). | Yes (automatic) |
| Revocation state | Whether the token has been revoked (FR-AUTH-004, FR-AUTH-042, FR-AUTH-048, FR-AUTH-053, BR-AUTH-004). | Yes |

A token has no permission field: its permissions are the user's roles at the time of each request (FR-AUTH-008). The token list on the WEBSITE holds active tokens only and shows `DEVICE-ID`, `issueddt`, `refresheddt` and `expiresdt` (FR-AUTH-044).

## Glossary References

[Token](glossary.md#token), [Access credential](glossary.md#access-credential), [Refresh credential](glossary.md#refresh-credential), [Consent page](glossary.md#consent-page), [Login code](glossary.md#login-code), [`DEVICE-ID`](glossary.md#device-id), [Role](glossary.md#role), [Display name](glossary.md#display-name).

