---
title: Users and identity
status: draft
last-reviewed: 2026-12-29
related: [actors-and-roles.md, cli-authentication.md, multi-project.md, cli.md, overview.md, work-items.md]
---

# Users and identity

## Overview

planner delegates registration and login to an external Identity Provider and keeps its own user profile.

## Functional Requirements

### Delegated authentication

- FR-IDN-001: The system SHALL delegate user registration and login to an external Identity Provider using OpenID Connect (OIDC).
- FR-IDN-024: The system SHALL work with any Identity Provider that complies with the OpenID Connect standard. No specific Identity Provider vendor SHALL be required. WHERE the system is configured with the Identity Provider's endpoints explicitly, instead of obtaining them through OpenID Connect Discovery, the system SHALL accept an ID token signed with any of the asymmetric algorithms RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA, verified with the keys of the JSON Web Key Set (JWKS) configured for the Identity Provider, and SHALL refuse an ID token signed with a symmetric algorithm (HS256, HS384 or HS512) or with the algorithm `none`. WHERE the system obtains the Identity Provider's endpoints through OpenID Connect Discovery, the system SHALL accept an ID token signed with an algorithm that the Identity Provider advertises in its `id_token_signing_alg_values_supported` metadata and that belongs to that same asymmetric set, verified with the keys of the Identity Provider's JSON Web Key Set (JWKS); the system SHALL refuse an ID token signed with an algorithm of that set that the Identity Provider does not advertise, and SHALL refuse an ID token signed with a symmetric algorithm (HS256, HS384 or HS512) or with the algorithm `none` even when the Identity Provider advertises it. Amended by the user's decisions of 2026-12-09 (OQ-120 for the Discovery configuration); under Discovery, accepting every algorithm of the asymmetric set whatever the Identity Provider advertises, and accepting every advertised algorithm including a symmetric one, were considered and rejected.
- FR-IDN-002: The system SHALL NOT perform user registration or login itself.

### User profile

- FR-IDN-003: The system SHALL keep a profile for each user, keyed by the user identifier provided by the Identity Provider.
- FR-IDN-017: WHEN a user logs in successfully for the first time, the system SHALL create the user's profile.
- FR-IDN-025: WHEN a user profile is created, the system SHALL assign it a user `id`: an automatic, increasing, numeric identifier, distinct from the IdP user id. A user `id` SHALL never be changed and SHALL never be reused; ids MAY have gaps.
- FR-IDN-026: Wherever the WEBSITE, the WEB API or the CLI designates a user, the system SHALL designate the user by the user `id` (FR-IDN-025). This includes membership operations (FR-ACC-009, FR-ACC-015), the results of the user searches (FR-ACC-019, FR-ACC-021) and of the member list (FR-ACC-027), a comment's `author`, a Work Item's `assignee` (FR-WI-027) and an audit log entry's `user`. There is one exception: a request through the WEB API or an argument of the CLI, in a membership operation of FR-ACC-009, in the assignment of a Work Item (FR-WI-028, FR-WI-038, FR-VIEW-104) or in the `assignee` token of the filter (FR-VIEW-040), MAY designate the user by the user's `email` instead ([cli.md](cli.md#arguments-that-designate-a-user), FR-CLI-018 to FR-CLI-020). Everything else that designates a user in the WEB API and the CLI, including the reads of a user's `photo` and name to display (FR-AUTH-027), SHALL accept the user `id` only, and every output SHALL designate a user by the user `id`. Amended by the user's decisions of 2026-12-08 and of 2026-12-09 (the Work Item `assignee`), and of 2026-12-28 (OQ-239.5), with which the WEB API is named as it already behaves.
- FR-IDN-027: The IdP user id SHALL remain internal to the system. It SHALL NOT be shown or returned through any project-level operation, in the results of the user searches (FR-ACC-019, FR-ACC-021), or through the token reads of FR-AUTH-027.
- FR-IDN-004: WHEN a user profile is created, the system SHALL copy the user's `name` and `email` from the Identity Provider.
- FR-IDN-023: The values copied from the Identity Provider under FR-IDN-004 SHALL be accepted without validation, even when they do not satisfy FR-IDN-022 or are absent, with one exception: a value longer than 64 characters SHALL be truncated to its first 64 characters, counted in Unicode code points. An absent value SHALL remain absent. FR-IDN-022 SHALL apply only to edits made in planner. Data supplied by the Identity Provider SHALL never block a login.
- FR-IDN-005: After the profile is created, the system SHALL NOT read the Identity Provider's profile data again.
- FR-IDN-006: The profile SHALL hold exactly two planner-only fields, both optional: `photo` and `displayname`. The `displayname` is a planner display name, distinct from the `name` copied from the Identity Provider.
- FR-IDN-021: Wherever the system shows a user (in the WEBSITE, in CLI output, and as a comment's author), it SHALL show the user's `displayname` when set, and the user's `name` when `displayname` is empty. WHERE both are empty, FR-IDN-030 applies on the WEBSITE.
- FR-IDN-034: On every WEBSITE page that has the header, the user menu in the header SHALL show the signed-in user's `photo`, or a placeholder icon WHERE the user has none. WHEN the signed-in user sets, replaces or removes their own `photo`, in their profile or, as a platform administrator, in the user administration, the header of the page shown SHALL reflect the change at once, without a reload of the page, and SHALL NOT show the replaced or removed photo again. WHEN that `photo` is changed elsewhere, for example in another browser or by another administrator, the header SHALL reflect the change on the next page loaded. The first sentence was decided by the user on 2026-12-29 (OQ-257); the rest are coordinator defaults (OQ-258, OQ-259).
- FR-IDN-030: WHERE a user has neither a `displayname` nor a `name` (both may be absent under FR-IDN-023), the WEBSITE SHALL show the user as `User #<id>`, where `<id>` is the user `id` (FR-IDN-025), the only external designation of a user (FR-IDN-026).
- FR-IDN-031: WHERE a user has neither a `displayname` nor a `name`, the WEB API and the CLI SHALL return the user `id` and SHALL return the name to display as absent; they SHALL NOT substitute any text for it. This applies wherever they return a name to display, including the user searches (FR-ACC-019, FR-ACC-021) and the reads of FR-AUTH-027.
- FR-IDN-032: IF the `photo` of a user who has no `photo` is requested through the WEB API or the CLI (FR-AUTH-027), THEN the system SHALL answer that the photo is not found, as a refusal that states that the user has no photo, distinguishable from a refusal for a user who does not exist (FR-PLT-010). The CLI SHALL report it as a not-found failure, never as a network or server failure. Decided by the user on 2026-12-08.
- FR-IDN-022: The profile `name`, when set, SHALL be 1 to 64 characters of any Unicode text. The profile `displayname`, when set, SHALL be 1 to 200 characters of any Unicode text. The `email` SHALL be 1 to 64 characters and SHALL be a valid e-mail address as defined by the WHATWG HTML Standard ("valid e-mail address").
- FR-IDN-007: The system SHALL allow a profile's fields to be edited by the user themself and by platform administrators, only through the WEBSITE.
- FR-IDN-008: WHEN a profile field is edited, the system SHALL change only the planner profile and SHALL NOT propagate the change to the Identity Provider.
- FR-IDN-009: The system SHALL manage users in the central `planner` database.

### Deactivation

- FR-IDN-010: The system SHALL allow a platform administrator to deactivate a user.
- FR-IDN-028: IF a request would deactivate a user who is already deactivated, THEN the system SHALL refuse it.
- FR-IDN-011: The system SHALL NOT allow users to be deleted.
- FR-IDN-018: IF a request would deactivate a user who is the last `owner` of any project, THEN the system SHALL refuse it until another `owner` exists in each such project (FR-ACC-014).
- FR-IDN-019: WHEN a platform administrator is deactivated, the system SHALL keep the user's platform administrator status.
- FR-IDN-020: IF a request would deactivate the last active (not deactivated) platform administrator, THEN the system SHALL refuse it.
- FR-IDN-012: WHEN a user is deactivated, the system SHALL revoke all of the user's tokens and remove all of the user's project roles. A later request with one of those tokens SHALL be rejected because the token is revoked, not because the user is deactivated: checks on the token come before checks on its user (FR-AUTH-029 in [cli-authentication.md](cli-authentication.md#device-binding)).
- FR-IDN-013: WHEN a user is deactivated, the comments and audit log entries attributed to the user SHALL remain attributed to the user.
- FR-IDN-033: WHEN a user is deactivated, every Work Item whose `assignee` is that user SHALL keep that user as its `assignee` (FR-WI-033). Decided by the user on 2026-12-09.
- FR-IDN-014: WHILE a user is deactivated, the system SHALL NOT allow the user to log in to the WEBSITE or to obtain tokens by logging in from the CLI (FR-AUTH-036).
- FR-IDN-015: The system SHALL allow a platform administrator to reactivate a deactivated user.
- FR-IDN-029: IF a request would reactivate a user who is active (not deactivated), THEN the system SHALL refuse it.
- FR-IDN-016: WHEN a user is reactivated, the system SHALL NOT restore the user's previous project roles or tokens.

## Business Rules

- BR-IDN-001: The only link between a planner profile and the Identity Provider is the user's IdP id.

## Inputs / Outputs

User profile:

| Field | Description | Source |
|-------|-------------|--------|
| `id` | User `id`: automatic, increasing, numeric identifier; never changed or reused; may have gaps (FR-IDN-025). Designates the user externally (FR-IDN-026). | Assigned by planner at profile creation. |
| IdP user id | Identifier provided by the Identity Provider; one profile per IdP user id (FR-IDN-003); internal (FR-IDN-027). | IdP |
| `name` | User name. | Copied from the IdP once, at profile creation; editable in planner. |
| `email` | User email. | Copied from the IdP once, at profile creation; editable in planner. |
| `photo` | User photo. | planner only. |
| `displayname` | Optional planner display name, distinct from `name`; shown instead of `name` when set. | planner only. |

## Acceptance Criteria

- Given a user with two tokens and roles in two projects, when an administrator deactivates the user, then both tokens are revoked and both roles are removed.
- Given a deactivated user, when they try to log in to the WEBSITE, then login is refused.
- Given a reactivated user who previously held the `member` role in a project, when they log in, then they hold no role in that project.
- Given a user whose `name` was copied from the IdP, when the name is edited in planner, then the IdP is not changed.
- Given the system configured with the Identity Provider's endpoints explicitly, when a user logs in and the Identity Provider returns an ID token signed with ES256 by a key of the configured JWKS, then the ID token is accepted; when the ID token is signed with HS256 or with the algorithm `none`, then the login is refused (FR-IDN-024).
- Given the system configured to obtain the Identity Provider's endpoints through OpenID Connect Discovery, and an Identity Provider that advertises ES256 and HS256 in `id_token_signing_alg_values_supported`, when a user logs in and the Identity Provider returns an ID token signed with ES256 by a key of its JWKS, then the ID token is accepted; when the ID token is signed with HS256, then the login is refused (FR-IDN-024).
- Given the system configured to obtain the Identity Provider's endpoints through OpenID Connect Discovery, and an Identity Provider that advertises only RS256 in `id_token_signing_alg_values_supported`, when the Identity Provider returns an ID token signed with ES256, then the login is refused (FR-IDN-024).
- Given a person who has never logged in, then no profile exists for them; when they log in successfully for the first time, then their profile is created with a new user `id` distinct from their IdP user id.
- Given an active user with user `id` 7 and `email` `ana@example.com`, when an AI agent reads the user's name to display through the CLI (FR-AUTH-027) with the argument `ana@example.com`, then the command fails and returns nothing about user `id` 7; with the argument `7`, it returns the user's name to display (FR-IDN-026).
- Given an `owner` who searches users through the CLI (FR-ACC-019), then each user in the result is designated by the user `id`, and no IdP user id appears in the response.
- Given a user who is the only `owner` of a project, when an administrator deactivates the user, then the request is refused.
- Given a deactivated administrator, then the user still holds administrator status and cannot log in.
- Given Work Items #20 and #21 in two projects, both assigned to user `id` 7, when an administrator deactivates user `id` 7, then both Work Items keep user `id` 7 as their `assignee` (FR-IDN-033).
- Given a user, when an AI agent tries to edit the user's profile through the CLI, then the request is refused.
- Given a user with `name` `Ana Silva` and `displayname` `ana`, then comments by the user show `ana`; when `displayname` is cleared, then they show `Ana Silva`.
- Given a user with user `id` 42 whose `name` was absent at the Identity Provider and who has no `displayname`, when the WEBSITE shows the user (for example as a comment's author), then it shows `User #42`.
- Given a user with user `id` 42 who has neither a `displayname` nor a `name`, when the user is returned through the WEB API or the CLI, then the response holds user `id` 42 and no name to display, and no text such as `User #42` appears in its place.
- Given a user, when they set a `displayname` of 201 characters, then the request is refused.
- Given a user, when they set a `name` of 65 characters, or a valid `email` of 65 characters, then the request is refused; when they set a `name` of 64 characters, then it is accepted.
- Given a person whose IdP `name` is 70 characters long and whose IdP `email` is absent, when they log in for the first time, then the login succeeds, the profile `name` holds the first 64 characters of the IdP `name`, and the profile `email` is absent.
- Given a deactivated user, when an administrator tries to deactivate the user again, then the request is refused (FR-IDN-028).
- Given an active user, when an administrator tries to reactivate the user, then the request is refused (FR-IDN-029).
- Given a user with no `photo`, when an AI agent requests the user's photo through the CLI, then the command fails as a not-found failure whose refusal states that the user has no photo, and not as a network or server failure (FR-IDN-032).
- Given a signed-in user with no `photo`, when any WEBSITE page with the header is shown, then the user menu shows the placeholder icon (FR-IDN-034).
- Given a signed-in user with no `photo`, when they set one in their profile, then the header shows it at once, without a reload, and so does every page with the header opened next (FR-IDN-034).
- Given a signed-in user with a `photo`, when they replace it, in their profile or, as a platform administrator, in the user administration, then the header shows the new photo at once, without a reload, and neither that page nor any page opened next shows the replaced one (FR-IDN-034).
- Given a signed-in user with a `photo`, when they remove it, in their profile or, as a platform administrator, in the user administration, then the header shows the placeholder icon at once, without a reload (FR-IDN-034).
- Given a signed-in user with a page open, when another administrator changes the user's `photo`, then the header shows the change on the next page that the user loads (FR-IDN-034).

## Glossary References

[Identity Provider](glossary.md#identity-provider-idp), [User profile](glossary.md#user-profile), [Deactivated user](glossary.md#deactivated-user), [Assignee](glossary.md#assignee).
