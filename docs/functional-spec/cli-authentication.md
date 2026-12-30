---
title: CLI authentication and DEVICE-ID
status: draft
last-reviewed: 2026-12-30
related: [overview.md, cli.md, actors-and-roles.md, users-and-identity.md, audit-log.md, multi-project.md, open-questions.md, sprints.md]
---

# CLI authentication and DEVICE-ID

## Overview

The user logs in from the CLI, as with Claude Code. One `planner auth login` invocation opens the user's browser on the WEBSITE when it can, gives the address of the consent page to the user or AI agent, and accepts a login code pasted on its standard input, all at the same time. The user signs in, if not yet signed in, and authorises the CLI on the consent page. When the browser runs on the CLI's device, the WEBSITE hands the authorisation back to the CLI automatically and shows a success page; otherwise the WEBSITE displays a login code, which the user pastes into the CLI, or gives to a separate invocation of the CLI. Whichever arrives first completes the login.

A login creates a token for the user, bound to the device the CLI runs on, identified by its `DEVICE-ID`. A token is of one of two kinds. A login token, created by `planner auth login`, is made of an access credential valid for 8 hours, which the CLI presents with every request, and a refresh credential, which the CLI uses on its own to obtain new access credentials. A setup token, created by `planner auth setup-token` for continuous integration and automation, is a single credential valid for 365 days, with no refresh, bound to a `DEVICE-ID` of its own, shown once with that `DEVICE-ID`, and supplied to the CLI with it through environment variables. A token gives exactly the access its user has, at the time of each request, in every project where the user holds a role; it carries no per-project grants. Tokens are created only by logging in from the CLI; the WEBSITE lists and revokes them, and logging out of the CLI revokes the CLI's current token. The `DEVICE-ID` also records the origin of every change in the audit log.

These rules were decided by the user on 2026-12-04, together with the answers to the open questions they raised (former OQ-096 to OQ-113), and revised the same day for fidelity to Claude Code's login (a single login command, an 8-hour access credential and the setup token), replacing tokens issued on the WEBSITE with per-project grants and an expiry chosen at issue. Withdrawn requirements are kept, marked deprecated, under [Deprecated requirements](#deprecated-requirements).

## Functional Requirements

### Login

- FR-AUTH-030: WHEN the user runs `planner auth login` or `planner auth setup-token`, the CLI SHALL start a login (FR-AUTH-054) and send with it, without the user entering it, its `DEVICE-ID` for `planner auth login`, or the `DEVICE-ID` generated for the setup token for `planner auth setup-token` (FR-AUTH-058). A device-code flow, in which the user types on the WEBSITE a code shown by the CLI, was considered and rejected by the user on 2026-12-04.
- FR-AUTH-031: IF the user is not signed in to the WEBSITE when the login reaches it, THEN the WEBSITE SHALL first have the user sign in through the Identity Provider (FR-IDN-001) and SHALL then show the consent page.
- FR-AUTH-032: The consent page SHALL show the `DEVICE-ID` of the device that requests the authorisation, the signed-in user's name to display (FR-IDN-021, FR-IDN-030), and a statement that the client will have the user's access in every project where the user holds a role. It SHALL let the user either authorise the CLI or refuse. The action that refuses is the page's Cancel action, labelled `Cancel` ([FR-PLT-022](overview.md#website-forms)).
- FR-AUTH-033: WHEN the user authorises the CLI on the consent page and WHERE the browser runs on the CLI's device, the WEBSITE SHALL hand the authorisation back automatically to the CLI that started the login, without the user copying anything. WHEN the CLI completes the login, by that hand-back or by exchanging a login code (FR-AUTH-054 to FR-AUTH-056), the system SHALL create a token for the signed-in user, of the kind the command asks for (FR-AUTH-062), bound to the `DEVICE-ID` sent with the login (FR-AUTH-009). Under the code flow, the token is therefore created when the CLI exchanges the code, a moment after the user authorises; a login code that is never exchanged SHALL create no token. For `planner auth login`, the CLI SHALL then keep the token on the device (FR-AUTH-065) and report that the login succeeded; for `planner auth setup-token`, FR-AUTH-060 applies.
- FR-AUTH-035: IF the user refuses on the consent page, THEN the system SHALL create no token, the WEBSITE SHALL display no login code, and the CLI that receives the refusal automatically SHALL report that the login was refused.
- FR-AUTH-036: IF the user who signs in is deactivated, THEN the login SHALL fail and no token SHALL be created (FR-IDN-014).
- FR-AUTH-054: A single invocation of `planner auth login` SHALL, at the same time: open the user's browser on the WEBSITE's consent page when it can, and wait for the automatic hand-back (FR-AUTH-033); give, at the start of the login and before the command's result, the address of the consent page to the user or AI agent, as JSON (FR-CLI-002), so that it can be opened in a browser on any device; and accept a login code pasted on its standard input (FR-AUTH-056). Whichever of the hand-back and a pasted login code arrives first SHALL complete the login, and the CLI SHALL then stop waiting for the other. The token created SHALL be bound to the `DEVICE-ID` of the CLI that started the login, not to the device where the browser runs. Reading a pasted login code on standard input is not a question put to the user. An earlier design of 2026-12-04, in which the CLI chose one path by detecting a usable browser or by an explicit option, and a pasted code needed a second invocation, was superseded the same day and rejected.
- FR-AUTH-055: A separate invocation of the CLI on the same device, given the login code, SHALL also complete a login started by `planner auth login` that is still pending, for AI agents that cannot keep the first invocation running. The CLI SHALL keep the pending login on the device for that purpose. The names of the commands and options are left to the technical specification.
- FR-AUTH-056: WHERE the authorisation is not handed back automatically, the WEBSITE SHALL display, after the user authorises the CLI, a single value that combines the login code with the identification of the login it answers, together with a means to copy that value. The CLI SHALL verify that the identification matches its pending login before it uses the code; IF it does not match, THEN the CLI SHALL refuse the login and no token SHALL be created. The format of the value is left to the technical specification.
- FR-AUTH-057: WHEN the WEBSITE has handed the authorisation back automatically (FR-AUTH-033), the browser SHALL show a WEBSITE success page stating that the CLI was authorised on the device with the token's `DEVICE-ID`.
- FR-AUTH-066: A login SHALL wait at most 10 minutes from its start. IF neither the hand-back nor a valid login code has completed it within 10 minutes, THEN the invocation of `planner auth login` or `planner auth setup-token` SHALL end, failing and reporting that the login timed out, and the pending login SHALL end, so that a separate invocation can no longer complete it (FR-AUTH-055).
- FR-AUTH-067: WHEN a separate invocation completes a pending login (FR-AUTH-055) while the invocation that started it is still running, the first invocation SHALL notice the completion, report that the login succeeded and end.
- FR-AUTH-052: A login code SHALL complete at most one login, and SHALL be valid for 10 minutes from the moment the WEBSITE displays it. IF a login code that has already completed a login, or that was displayed 10 minutes ago or more, is given to the CLI, on its standard input or through a separate invocation (FR-AUTH-054, FR-AUTH-055), THEN the system SHALL refuse the login and create no token. A login code presented again after it completed a login is also subject to FR-AUTH-071.
- FR-AUTH-071: IF a login code that has already completed a login is presented again, THEN, besides refusing the login (FR-AUTH-052), the system SHALL revoke the token that the code produced, when that token is still active. Refusing the login without revoking that token was considered and rejected by the user on 2026-12-04.
- FR-AUTH-048: WHEN a login by `planner auth login` completes on a device whose CLI already holds a token, the CLI SHALL replace that token with the new one, and the system SHALL revoke the replaced token, whoever its user is, and every other active token of kind `login` of the user who logged in that is bound to the same `DEVICE-ID`. No token is thereby left active without a CLI holding it. A login SHALL NOT revoke a setup token, even one bound to the same `DEVICE-ID`. Leaving the replaced token of another user active, and refusing the login until `planner auth logout`, were considered and rejected by the user on 2026-12-04.

### Tokens and credentials

- FR-AUTH-062: Every token SHALL have a `kind`, set at its creation and never changed: `login` for a token created by `planner auth login`, or `setup-token` for a token created by `planner auth setup-token`. Both kinds are created by the same browser login (FR-AUTH-030 to FR-AUTH-036, FR-AUTH-052, FR-AUTH-054 to FR-AUTH-057) and follow the same rules of device binding, permissions and revocation; they differ only as this file states.
- FR-AUTH-037: A token of kind `login` SHALL consist of an access credential and a refresh credential; a token of kind `setup-token` SHALL consist of an access credential only (FR-AUTH-059). The CLI SHALL present the access credential with every request to the WEB API; it SHALL present the refresh credential only to obtain new credentials (FR-AUTH-038).
- FR-AUTH-025: WHEN a token is created by a login, the system SHALL set its `issueddt` to the UTC date and time of the login, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)).
- FR-AUTH-049: The system SHALL set a token's `refresheddt` to the UTC date and time of its creation by a login, and SHALL set it again to the UTC date and time of each successful refresh, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)). `refresheddt` is the token's last use. It SHALL NOT be editable.
- FR-AUTH-002: The access credential of a token of kind `login` SHALL be valid for 8 hours from its issue. It SHALL be expired from the moment the current UTC date-time reaches its issue date-time plus 8 hours. A validity of 1 hour, decided earlier on 2026-12-04, was superseded the same day and rejected.
- FR-AUTH-038: WHEN the CLI needs to send a request and its access credential has expired, or the server rejects it as expired, the CLI SHALL obtain a new access credential by presenting the refresh credential, without any action by the user.
- FR-AUTH-039: WHEN a refresh succeeds, the system SHALL issue a new access credential and a new refresh credential for the same token, and the refresh credential presented SHALL become invalid from that moment. Each refresh credential is therefore used at most once.
- FR-AUTH-026: For a token of kind `login`, a refresh credential SHALL expire after 30 days without use: because a used refresh credential is replaced (FR-AUTH-039), it SHALL be expired from the moment the current UTC date-time reaches its issue date-time plus 30 days. The token's `expiresdt` SHALL be that moment for its current refresh credential, that is, its `refresheddt` plus 30 days (FR-AUTH-049), persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)), and SHALL move forward at each refresh. A token is expired from the moment the current UTC date-time reaches its `expiresdt`. Neither `issueddt` nor `expiresdt` SHALL be editable. A token of kind `login` SHALL have no maximum lifetime: a token in use is refreshed indefinitely, and the 30 days count from its last use. A single long-lived token was considered and rejected by the user on 2026-12-04.
- FR-AUTH-040: IF a refresh presents a refresh credential that is expired, that has already been replaced, that belongs to a revoked token, that the system does not know (FR-AUTH-070), or that is presented with a `DEVICE-ID` other than the token's, THEN the system SHALL refuse the refresh and issue no credential (FR-AUTH-063).
- FR-AUTH-070: The system SHALL keep a replaced refresh credential for 30 days after its issue, and SHALL then delete it. IF a refresh presents a refresh credential that the system does not know, including a replaced credential already deleted under this rule, THEN the system SHALL refuse the refresh as unknown, issue no credential, and revoke no token. Keeping replaced refresh credentials for as long as their token is active was considered and rejected by the user on 2026-12-04.
- FR-AUTH-053: IF a refresh presents a refresh credential that has already been replaced and that the system still keeps (FR-AUTH-070), THEN, besides refusing the refresh (FR-AUTH-040), the system SHALL revoke the whole token.
- FR-AUTH-041: A token SHALL be active WHILE it is neither revoked nor expired.
- FR-AUTH-063: IF the CLI holds no token, or its refresh is refused (FR-AUTH-040), THEN the command SHALL fail as an authentication failure, and the problem it reports SHALL tell the user to run `planner auth login`. The CLI SHALL NOT start a login on its own. The only exception is `planner auth status`, which succeeds without a usable token (FR-AUTH-064), in every case FR-AUTH-064 lists, including a setup token whose `DEVICE-ID` is malformed or is not the setup token's.
- FR-AUTH-065: The CLI SHALL keep a token of kind `login` on the device so that it is readable only by the operating-system user who ran the login. Where and how it is kept is left to the technical specification.

### Setup tokens

- FR-AUTH-058: WHEN the user runs `planner auth setup-token`, the CLI SHALL generate a new `DEVICE-ID` for the setup token alone, under FR-AUTH-013, distinct from the device's own; it SHALL perform the same browser login as `planner auth login` (FR-AUTH-030) with that `DEVICE-ID`, and the system SHALL create a token of kind `setup-token` (FR-AUTH-062) bound to it, for continuous integration and other automation. The CLI SHALL NOT keep that `DEVICE-ID` on the device. Binding the setup token to the `DEVICE-ID` of the device where the command runs was considered and rejected by the user on 2026-12-04.
- FR-AUTH-059: A setup token SHALL consist of a single access credential, valid for 1 year, that is, 365 days, from its creation, and SHALL have no refresh credential; it SHALL NOT be refreshed. Its `expiresdt` SHALL be its `issueddt` plus 365 days, and it SHALL be expired from the moment the current UTC date-time reaches its `expiresdt`.
- FR-AUTH-060: The CLI SHALL show the setup token's credential once, together with the `DEVICE-ID` it is bound to (FR-AUTH-058), in the result of `planner auth setup-token`. The system SHALL never show it again, and the CLI SHALL NOT keep it on the device.
- FR-AUTH-061: WHERE a setup token's credential and its `DEVICE-ID` are supplied to the CLI through environment variables, the CLI SHALL use that credential to authenticate its requests and SHALL send that `DEVICE-ID` with them, in place of the device's own (FR-AUTH-014). The setup token SHALL then take precedence over any token kept on the device, which the CLI SHALL ignore. The names of the variables are left to the technical specification.
- FR-AUTH-068: IF a request made with a setup token supplied through the environment variables is rejected because the setup token is expired, THEN the command SHALL fail as an authentication failure, and the problem it reports SHALL tell the user to run `planner auth setup-token`. The only exception is `planner auth status` (FR-AUTH-064).
- FR-AUTH-069: IF a request is rejected because its token is revoked (FR-AUTH-011), THEN the command SHALL fail as an authentication failure, and the problem it reports SHALL tell the user to run `planner auth login` for a token of kind `login`, or `planner auth setup-token` for a setup token. The only exception is `planner auth status` (FR-AUTH-064).

### Status

- FR-AUTH-064: WHEN the user runs `planner auth status`, the CLI SHALL show: the server it uses; its `DEVICE-ID`; the user `id`, `name`, `displayname` and `email` of the token's user; the expiry of the access credential; the expiry of the refresh credential, for a token of kind `login`; and the token's `kind`. Reading the user's own `email` here does not widen FR-AUTH-027, which gives no access to the `email` of other users. WHEN the CLI holds no token and no setup token is supplied through the environment variables, `planner auth status` SHALL succeed and report that the CLI is not logged in, with the server it uses and its `DEVICE-ID`. WHEN the CLI holds a token that cannot be used, because its refresh is refused (FR-AUTH-040) or because it is a setup token that is expired or revoked, or a token of kind `login` that is revoked, or because the setup token's `DEVICE-ID` supplied through the environment variables (FR-AUTH-061) does not match `[A-Za-z0-9]{24}` (FR-AUTH-013) or is not the `DEVICE-ID` the setup token is bound to (FR-AUTH-011), `planner auth status` SHALL succeed and report that the CLI is not logged in, with the server it uses, the `DEVICE-ID`, the token's `kind`, the reason why the token cannot be used, and the command to run: `planner auth login` for a token of kind `login`, `planner auth setup-token` for a setup token. For a `DEVICE-ID` that is malformed or is not the setup token's, the reason SHALL say which, and the remedy SHALL be to correct the environment variable that supplies the `DEVICE-ID` or to run `planner auth setup-token`; the case was decided by the user on 2026-12-09 (OQ-118), and failing as a configuration failure was considered and rejected. Making `planner auth status` fail with an authentication failure, without a token or with one that cannot be used, was considered and rejected by the user on 2026-12-04.

### Revocation, logout and the token list

- FR-AUTH-042: WHEN the user runs `planner auth logout`, the CLI SHALL ask the server to revoke the token kept on the device and SHALL remove that token from the device in every case, including when the server cannot be reached or refuses the revocation. The CLI SHALL report whether the server revoked the token. Logout SHALL act only on the token kept on the device; it SHALL NOT revoke or otherwise affect a setup token supplied through the environment variables.
- FR-AUTH-004: The system SHALL allow the user to revoke, on the WEBSITE, any of their own tokens at any time.
- FR-AUTH-043: WHEN a token is revoked, by logout (FR-AUTH-042), on the WEBSITE (FR-AUTH-004), by a new login on the same device (FR-AUTH-048), by the reuse of a replaced refresh credential (FR-AUTH-053), by the reuse of a login code (FR-AUTH-071) or by the deactivation of its user (BR-AUTH-004), its access credential and, for a token of kind `login`, its refresh credential SHALL be invalid from that moment.
- FR-AUTH-044: The WEBSITE SHALL list the user's own tokens. The list SHALL hold the user's active tokens only, and SHALL show, for each token, its `kind` (FR-AUTH-062), its `DEVICE-ID`, its `issueddt`, for a token of kind `login`, its `refresheddt` as the token's last use (FR-AUTH-049), and its `expiresdt`. A setup token SHALL show no last use. The page of the list is specified in FR-AUTH-072 to FR-AUTH-074.
- FR-AUTH-072: On 2026-12-30 the user directed that the list of the user's own tokens take the style of the other lists (OQ-303, FR-PLT-043); every other point of FR-AUTH-072 to FR-AUTH-074 is a coordinator default, for the user to confirm (OQ-307). FR-SPR-040 SHALL apply to the page of that list on the WEBSITE, with the token in the place of the Sprint and with these differences:
  - the heading is `CLI tokens`;
  - in the place of the bar of FR-SPR-041, the page SHALL state that tokens are created by logging in from the CLI, with `planner auth login`, or `planner auth setup-token` for automation. It has no selector, no filter, no order control and no control that creates (FR-AUTH-045);
  - the list SHALL show the token created last first, by descending token `id`. An address MAY carry the other order (`order=asc`); the page offers no control for it;
  - WHERE the user has no active token, the page SHALL show `No active tokens` in the place of the rows.

  The list is a paged list and keeps the pagination block (FR-PLT-027, FR-PLT-031).
- FR-AUTH-073: Each row of that list SHALL show its token on two lines: on the first, the icon of the tokens, hidden from assistive technology, and `Device` followed by the `DEVICE-ID`, whole; on the second, the token `id`, written `#<id>`, by which the central audit log designates it (FR-AUD-016), and, each with a word that tells which it is and in the format of FR-PLT-008, the `issueddt`, the last use (`refresheddt`), WHERE FR-AUTH-044 shows one, and the `expiresdt`; on the right, the `kind`, in text, so that colour is never the only information, and the action `Revoke`. A token has no page: choosing a row, with any button or key held, and pressing the Enter key WHILE it has the focus SHALL do nothing. The other rules of FR-SPR-047 SHALL apply to the rows: selecting text, reaching each row with the keyboard, the arrow keys, and the Enter key on `Revoke`.
- FR-AUTH-074: `Revoke` SHALL keep its confirmation dialog (FR-PLT-019), which SHALL name the token by its `DEVICE-ID` and its `id` and SHALL state the effect: for a token of kind `login`, that the CLI on that device can no longer use it, and that `planner auth login` run there creates another; for a setup token, that the automation that uses it stops working, and that `planner auth setup-token` creates another. FR-SPR-050 SHALL apply to the list after a revocation and to a refused one (FR-AUTH-028), with the token in the place of the Sprint: the token revoked leaves the list at once, since the list holds active tokens only.
- FR-AUTH-005: The system SHALL allow a user to have several active tokens at the same time, with no maximum number, and to revoke each one individually.
- FR-AUTH-045: Tokens SHALL be created only through the browser login started by the CLI (FR-AUTH-030), or by another WEB API client under FR-AUTH-024, in the two kinds of FR-AUTH-062: `login` and `setup-token`. The WEBSITE SHALL NOT offer the issue of a token by hand. The CLI SHALL NOT accept a token or a credential entered by hand, except a setup token supplied through the environment variable of FR-AUTH-061. Issuing tokens by hand on the WEBSITE was considered and rejected by the user on 2026-12-04.
- FR-AUTH-028: IF a request would revoke a token that is already revoked, THEN the system SHALL refuse it.

### Permissions

- FR-AUTH-008: WHEN a request is made with a token, the system SHALL give the token, in each project, exactly the permissions that the user's role in that project gives at the time of the request (FR-ACC-002 to FR-ACC-005); in a project where the user holds no role, the token SHALL give no permission. A token SHALL carry no per-project grant and no permission level of its own, and SHALL NOT be limited to part of the user's projects.
- FR-AUTH-046: WHERE the token's user is a platform administrator, the token SHALL give, in each project, only the permissions of the role the administrator holds in that project, and SHALL give no access to a project where the administrator holds no role. Administration remains available on the WEBSITE only (FR-CLI-006). Giving administrators full or read-only access through a token was considered and rejected by the user on 2026-12-04.
- FR-AUTH-047: A token SHALL NOT give access to any platform-level operation, including the operations excluded by FR-CLI-006, even when its user is a platform administrator. The only exception is FR-AUTH-027.
- FR-AUTH-027: The system SHALL allow any valid token (active, and presented with a valid access credential and its matching `DEVICE-ID`, FR-AUTH-011) to read the `photo` and the name to display of any user, whether or not that user holds a role in a project where the token's user holds a role. The name to display is the one FR-IDN-021 defines: the user's `displayname` when set, otherwise the user's `name`. This exception to FR-AUTH-047 is read-only and covers only those two values; it grants no other access to user profiles or to any project.

### Other WEB API clients

- FR-AUTH-024: Clients of the WEB API other than the CLI SHALL be allowed, under exactly the rules this file states for the CLI: a token created by the same login (FR-AUTH-030 to FR-AUTH-036, FR-AUTH-054 to FR-AUTH-057) and bound to the client's own `DEVICE-ID` (FR-AUTH-023), the same login code rules (FR-AUTH-052), the same token replacement (FR-AUTH-048), the same two kinds of token, credentials, lifetimes and refresh (FR-AUTH-037 to FR-AUTH-041, FR-AUTH-049, FR-AUTH-053, FR-AUTH-058 to FR-AUTH-062), the same permissions (FR-AUTH-008, FR-AUTH-046, FR-AUTH-047), the `DEVICE-ID` on every request, and no access to the operations excluded by FR-CLI-006.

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
- FR-AUTH-014: The CLI SHALL send its `DEVICE-ID` with every request to the WEB API, or, WHERE a setup token is supplied through the environment variables, the setup token's `DEVICE-ID` (FR-AUTH-061).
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
- FR-AUTH-034 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-054 and FR-AUTH-056. It had the CLI detect whether a browser was usable and, if not or if forced, print the address and accept a pasted login code instead of opening the browser.
- FR-AUTH-050 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-054. It offered an explicit option of `planner auth login` that forced the pasted-code mode.
- FR-AUTH-051 (DEPRECATED 2026-12-04): Superseded by FR-AUTH-054 and FR-AUTH-055. It required the pasted-code login to take two non-interactive invocations, the first ending without waiting for input.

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
  2. The CLI gives the address of the consent page, opens the user's browser on it, and waits both for the automatic hand-back and for a login code on its standard input; it sends its `DEVICE-ID` with the login (FR-AUTH-030, FR-AUTH-054).
  3. The WEBSITE shows the consent page with the `DEVICE-ID`, the user's name to display and the statement of the access granted (FR-AUTH-032).
  4. The user authorises the CLI.
  5. The system creates a token of kind `login` bound to the `DEVICE-ID`; the WEBSITE hands the authorisation back to the CLI automatically and shows the success page (FR-AUTH-033, FR-AUTH-057).
  6. The CLI keeps the token on the device, replacing any token it held, and reports that the login succeeded; the system revokes the replaced token, whoever its user is, and the user's other active tokens bound to the same `DEVICE-ID` (FR-AUTH-048).
- Alternate flows:
  - 3a. The user is not signed in to the WEBSITE: the WEBSITE has the user sign in through the Identity Provider, then shows the consent page (FR-AUTH-031).
  - 2a. The CLI cannot open a browser, or the browser runs on another device: the user or AI agent opens the address in a browser on any device and authorises the CLI; the WEBSITE displays the login code with a means to copy it (FR-AUTH-056); within 10 minutes, the user pastes it on the CLI's standard input, and the CLI verifies it and completes the login (FR-AUTH-052, FR-AUTH-054).
  - 2b. The first invocation is no longer running: within 10 minutes, the login code is given to a separate invocation of the CLI on the same device, which completes the pending login (FR-AUTH-055).
  - 2c. The login code has already been used, was displayed 10 minutes ago or more, or does not match the pending login: the login is refused and no token is created (FR-AUTH-052, FR-AUTH-056).
  - 4a. The user refuses: no token is created and the WEBSITE displays no login code; the CLI that receives the refusal reports that the login was refused (FR-AUTH-035).
  - 3b. The user who signs in is deactivated: the login fails and no token is created (FR-AUTH-036).
  - 2d. Nothing completes the login within 10 minutes: the invocation fails, reporting that the login timed out, and the pending login ends (FR-AUTH-066).
  - 2e. A separate invocation completes the login while the first is still running: the first invocation reports success and ends (FR-AUTH-067).
- Postconditions: on success, an active token exists for the user, bound to the CLI's `DEVICE-ID`, with an `issueddt` and a `refresheddt` equal to the time of the login and an `expiresdt` 30 days after it (FR-AUTH-025, FR-AUTH-026, FR-AUTH-049), and the CLI holds its access and refresh credentials, readable only by the operating-system user (FR-AUTH-065).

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

### UC-AUTH-004: Create a setup token

- Actor: user, through the CLI and the WEBSITE.
- Trigger: the user wants a pipeline of continuous integration or another automation to act on their behalf.
- Preconditions: the user is not deactivated; the CLI holds a `DEVICE-ID` on the device.
- Main flow:
  1. The user runs `planner auth setup-token`.
  2. The CLI generates a new `DEVICE-ID` for the setup token, and the login proceeds with it as in UC-AUTH-001, steps 2 to 5, including its alternate flows (FR-AUTH-058).
  3. The system creates a token of kind `setup-token` bound to that `DEVICE-ID`, valid for 365 days, with no refresh credential (FR-AUTH-059).
  4. The CLI shows the token's credential and its `DEVICE-ID` once, and keeps neither on the device (FR-AUTH-058, FR-AUTH-060).
  5. The user stores both in the automation, which supplies them to the CLI through environment variables (FR-AUTH-061).
- Postconditions: an active setup token exists for the user, listed on the WEBSITE with its `kind` and revocable like any token (FR-AUTH-004, FR-AUTH-044).

Acceptance criteria:

- Given a user signed in to the WEBSITE and a CLI with `DEVICE-ID` `A` on a device with a usable browser, when the user runs `planner auth login` and authorises the CLI on the consent page, then the CLI gave the address of the consent page as JSON at the start, the consent page showed `A`, a token of kind `login` bound to `A` is created for the user, the CLI receives it without the user copying anything, the browser shows a success page stating that the CLI was authorised on device `A`, and the CLI reports success.
- Given a user not signed in to the WEBSITE, when they run `planner auth login`, then the WEBSITE has them sign in through the Identity Provider before it shows the consent page.
- Given a CLI with `DEVICE-ID` `A` on a machine without a usable browser, when the user runs `planner auth login`, then the CLI gives the address of the consent page and keeps running; when the user opens it on another device and authorises the CLI, then the WEBSITE displays a single value combining the login code and the identification of the login, with a means to copy it; when that value is pasted on the CLI's standard input, then a token bound to `A` is created and the same invocation reports success, without having put any question to the user.
- Given a user with `displayname` `ana` and a login in progress from a CLI with `DEVICE-ID` `A`, when the consent page is shown, then it shows `A`, `ana`, and a statement that the client will have the user's access in every project where the user holds a role.
- Given a device with a usable browser, when `planner auth login` is run, then the CLI both opens the browser and gives the address of the consent page; when the user authorises the CLI in a browser on another device and pastes the displayed value on the CLI's standard input before any hand-back, then the pasted code completes the login and the CLI stops waiting for the hand-back.
- Given a login started by `planner auth login` whose invocation is no longer running, when a separate invocation of the CLI on the same device is given the displayed login code within 10 minutes, then the pending login completes and a token bound to the device's `DEVICE-ID` is created.
- Given a pending login, when the CLI is given a value whose identification does not match that login, then the login is refused and no token is created.
- Given a login code that has already completed a login and produced token `T`, when it is presented again, then the login is refused, no token is created, `T` is revoked, and an entry for the revocation of `T`, with `T`'s `DEVICE-ID`, is appended to the central audit log.
- Given a user who authorises the CLI on the consent page under the code flow, when the displayed login code is never given to the CLI, then no token is created and the user's token list does not change.
- Given a login code displayed at 10:00 UTC, when it is given to the CLI at 10:09 UTC, then the login completes; when it is given at 10:10 UTC or later, then the login is refused and no token is created.
- Given user `u` whose CLI on device `A` holds token `T1`, and another active token `T2` of `u` also bound to `A`, when `u` logs in again on that device, then the CLI holds the new token only, and `T1` and `T2` are revoked; `u`'s tokens bound to other devices are unchanged.
- Given a CLI on device `A` holding an active token `T1` of user `u`, when user `v` logs in on that device, then the CLI holds `v`'s new token only, `T1` is revoked and no longer appears in `u`'s token list, and an entry for the revocation of `T1`, with `deviceid` `A`, is appended to the central audit log (FR-AUD-016).
- Given a user with 50 active tokens, when they log in from another device, then the login succeeds.
- Given a login in progress, when the user refuses on the consent page, then no token is created, no login code is displayed, and the CLI that receives the refusal reports that the login was refused.
- Given a deactivated user, when they try to log in from the CLI, then the login fails and no token is created.
- Given a login whose `DEVICE-ID` is `GUI` or does not match `[A-Za-z0-9]{24}`, then the login is refused and no token is created.
- Given a token of kind `login` whose access credential was issued at 10:00 UTC, when it is presented at 17:59 UTC, then it is accepted; when it is presented at 18:00 UTC or later, then the server rejects it as expired.
- Given a CLI whose access credential has expired and whose refresh credential is valid, when an AI agent runs a command, then the CLI obtains a new access credential and a new refresh credential without any action by the user, and the command succeeds; the token's `expiresdt` becomes 30 days after that refresh.
- Given a token whose current refresh credential was issued 30 days ago or more and has not been used, when the CLI presents it, then the refresh is refused, no credential is issued, the command fails as an authentication failure whose problem tells the user to run `planner auth login`, and the CLI does not start a login on its own.
- Given a device whose CLI holds no token and no setup token in the environment, when an AI agent runs a command that calls the WEB API, then the command fails as an authentication failure whose problem tells the user to run `planner auth login`, and no login is started.
- Given a refresh credential issued less than 30 days ago that was used in a successful refresh, when it is presented again, then the refresh is refused, no credential is issued, and the whole token is revoked, so that a request or a refresh with the token's current credentials is also rejected.
- Given a refresh credential issued 31 days ago and replaced in a successful refresh, when it is presented, then the refresh is refused as unknown, no credential is issued, and the token is not revoked.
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
- Given the WEBSITE, then it offers no way to issue a token; given the CLI, then it offers no way to enter a token or a credential by hand, other than a setup token supplied through the environment variable.
- Given a CLI with `DEVICE-ID` `A`, when the user runs `planner auth setup-token` and authorises the CLI on the consent page, then a token of kind `setup-token` is created, bound to a new `DEVICE-ID` `S` different from `A`, with an `expiresdt` 365 days after its `issueddt`; the consent page showed `S`; the CLI shows the credential and `S` once, and keeps neither on the device; the CLI's own `DEVICE-ID` is still `A`.
- Given a setup token bound to `DEVICE-ID` `S`, supplied with `S` to the CLI through the environment variables on a machine whose own `DEVICE-ID` is `C`, when an AI agent runs a command within the user's role, then the request is sent with `S` and is accepted; when 9 hours have passed since its creation, then the request is still accepted, and no refresh takes place.
- Given a setup token created 364 days ago, when it is used, then the request is accepted; given one created 365 days ago or more, when it is used, then the server rejects it as expired, and the command fails as an authentication failure whose problem tells the user to run `planner auth setup-token`.
- Given a device whose CLI keeps a token of user `u` and a setup token of user `v` supplied through the environment variables, when an AI agent runs a command, then the request is made with `v`'s setup token.
- Given a user with a setup token bound to `DEVICE-ID` `S`, when the user runs `planner auth login` on any device, including one whose CLI uses `S`, then the setup token remains active.
- Given a CLI keeping a token of kind `login` and a setup token supplied through the environment variables, when the user runs `planner auth logout`, then the kept token is revoked and removed from the device, and the setup token remains active.
- Given a login started by `planner auth login` at 10:00 UTC, when neither the hand-back nor a login code has completed it by 10:10 UTC, then the invocation fails, reporting that the login timed out, and a later separate invocation given a login code for it is refused.
- Given a login started by `planner auth login` whose invocation is still running, when a separate invocation completes it with the login code, then the first invocation reports that the login succeeded and ends.
- Given a user with one token of kind `login` and one of kind `setup-token`, when they open the token list on the WEBSITE, then both are listed, each marked with its `kind`, the token of kind `login` with its last use (`refresheddt`) and the setup token with no last use; when they revoke the setup token, then a request with its credential is rejected and the token of kind `login` still works.
- Given a CLI holding a token of kind `login` of a user with user `id` 7, `name` `Ana Silva`, `displayname` `ana` and `email` `ana@example.com`, when the user runs `planner auth status`, then the result holds the server, the CLI's `DEVICE-ID`, user `id` 7, `Ana Silva`, `ana`, `ana@example.com`, the expiry of the access credential, the expiry of the refresh credential and the `kind` `login`.
- Given a device whose CLI holds no token and no setup token supplied through the environment variables, when `planner auth status` is run, then it succeeds and reports that the CLI is not logged in, with the server and the CLI's `DEVICE-ID`; when any other command that calls the WEB API is run, then it fails as an authentication failure.
- Given a CLI whose token of kind `login` was revoked on the WEBSITE while its access credential was still valid, when an AI agent runs a command, then it fails as an authentication failure whose problem tells the user to run `planner auth login`; given a revoked setup token supplied through the environment variables, the problem tells the user to run `planner auth setup-token`.
- Given a CLI whose refresh is refused, when `planner auth status` is run, then it succeeds and reports that the CLI is not logged in, with the server, the `DEVICE-ID`, the `kind` `login`, the reason and `planner auth login`; given an expired setup token supplied through the environment variables, it reports the `kind` `setup-token`, the reason and `planner auth setup-token`.
- Given a setup token supplied through the environment variables with a `DEVICE-ID` of 23 characters, or with a well-formed `DEVICE-ID` other than the one the setup token is bound to, when `planner auth status` is run, then it succeeds and reports that the CLI is not logged in, with the server, the `DEVICE-ID` supplied, the `kind` `setup-token`, the reason (malformed, or not the token's, respectively) and the remedy of correcting the environment variable or running `planner auth setup-token` (FR-AUTH-064).
- Given a setup token supplied through the environment variables, when `planner auth status` is run, then the result shows the `kind` `setup-token` and the expiry of its access credential, and no expiry of a refresh credential.
- Given a third-party client with its own `DEVICE-ID` that logged in through the same flow, when it calls the WEB API to create a Work Item in a project where its user holds the `member` role, then the request is accepted.
- Given a third-party client, when it tries to create a project, then the request is refused.
- Given a valid token of a user who holds a role only in project `p`, and a user with no role in `p` whose `displayname` is `ana`, when the token is used to read that user's `photo` and name to display, then the request is accepted and the name returned is `ana`; when it is used to change that user's `displayname` or to read their `email`, then the request is refused.
- Given a valid token of a user who holds a role only in project `p`, and a user with no role in `p`, `name` `Ana Silva` and no `displayname`, when the token is used to read that user's name to display, then the name returned is `Ana Silva`.

Page of the user's own tokens:

- Given a user with token #11 of kind `login`, issued on 1 December 2026 at 14:05:10 UTC and last used on 30 December 2026 at 09:12:44 UTC, and setup token #12, created later, when the user opens the page of their tokens, then #12 is shown before #11; the row of #11 shows `Device` with its whole `DEVICE-ID`, `#11`, `2026-12-01 14:05:10 UTC` as issued, `2026-12-30 09:12:44 UTC` as last use, `2027-01-29 09:12:44 UTC` as expiry, `login` and `Revoke`; and the row of #12 shows no last use (FR-AUTH-072, FR-AUTH-073).
- Given the page, then it states `planner auth login` and `planner auth setup-token` and offers no filter, no order control and no control that creates a token; when the user chooses a row or presses Enter while it has the focus, then nothing opens (FR-AUTH-072, FR-AUTH-073).
- Given the page, when the user chooses `Revoke` on #11, then a dialog names its `DEVICE-ID` and `#11` and names `planner auth login`; when the user chooses Cancel, then nothing changes; when the user confirms, then #11 leaves the list, the number of records falls by 1 and the row now in its place has the focus (FR-AUTH-074, FR-PLT-042).
- Given a token shown in the list that was revoked meanwhile by a logout, when the user confirms `Revoke` on it, then the refusal of FR-AUTH-028 is shown and the list stays as it was (FR-AUTH-074).
- Given a user with no active token, when they open the page, then it shows `No active tokens`, and the pagination block states 0 records and 0 pages (FR-AUTH-072).

## Inputs / Outputs

Token:

| Field | Description | Required |
|-------|-------------|----------|
| User | The user who created the token by logging in (FR-AUTH-033). | Yes (automatic) |
| `kind` | `login` or `setup-token`; set at creation, never changed (FR-AUTH-062). | Yes (automatic) |
| `DEVICE-ID` | The `DEVICE-ID` the token is bound to, sent by the CLI with the login: the device's own for a token of kind `login`, one generated for the token alone for a setup token (FR-AUTH-009, FR-AUTH-058). | Yes (automatic) |
| `issueddt` | Date-time of the login that created the token, UTC, persisted in UTC ([NFR-DATA-001](overview.md#non-functional-requirements)); set by the system (FR-AUTH-025). | Yes (automatic) |
| `refresheddt` | Date-time of the token's last use: its creation or its latest successful refresh, UTC, persisted in UTC; set by the system (FR-AUTH-049). | Yes (automatic) |
| `expiresdt` | For a token of kind `login`, the date-time at which the current refresh credential expires: `refresheddt` plus 30 days, moving forward at each refresh (FR-AUTH-026); for a setup token, `issueddt` plus 365 days (FR-AUTH-059). UTC, persisted in UTC. | Yes (automatic) |
| Access credential | Presented with every request; valid for 8 hours from its issue for a token of kind `login` (FR-AUTH-002, FR-AUTH-037), and for 365 days for a setup token (FR-AUTH-059). | Yes (automatic) |
| Refresh credential | Token of kind `login` only. Presented only to refresh; replaced at each refresh; expires 30 days after its issue (FR-AUTH-026, FR-AUTH-039). | For kind `login` |
| Revocation state | Whether the token has been revoked (FR-AUTH-004, FR-AUTH-042, FR-AUTH-048, FR-AUTH-053, FR-AUTH-071, BR-AUTH-004). | Yes |

A token has no permission field: its permissions are the user's roles at the time of each request (FR-AUTH-008). The token list on the WEBSITE holds active tokens only and shows `kind`, `DEVICE-ID`, `issueddt`, `refresheddt` and `expiresdt` (FR-AUTH-044). `planner auth status` shows what FR-AUTH-064 lists.

## Glossary References

[Token](glossary.md#token), [Access credential](glossary.md#access-credential), [Refresh credential](glossary.md#refresh-credential), [Consent page](glossary.md#consent-page), [Login code](glossary.md#login-code), [Setup token](glossary.md#setup-token), [`DEVICE-ID`](glossary.md#device-id), [Role](glossary.md#role), [Display name](glossary.md#display-name).

