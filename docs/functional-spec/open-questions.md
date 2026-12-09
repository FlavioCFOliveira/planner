---
title: Open questions
status: draft
last-reviewed: 2026-12-09
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093, OQ-094 and OQ-095 were resolved on 2026-12-03 and removed; OQ-096 to OQ-113 were resolved on 2026-12-04 and removed (see [Resolved on 2026-12-04](#resolved-on-2026-12-04)); OQ-114 was resolved on 2026-12-07 and removed (see [Resolved on 2026-12-07](#resolved-on-2026-12-07)); OQ-115 was resolved on 2026-12-08 and removed (see [Resolved on 2026-12-08](#resolved-on-2026-12-08)); OQ-116 to OQ-120 were resolved on 2026-12-09 and removed (see [Resolved on 2026-12-09](#resolved-on-2026-12-09)).

## Open items

The items below were raised on 2026-12-09 while recording the user's decisions on the Work Item assignee ([work-items.md](work-items.md#assignee)). Those decisions do not settle them, and the specification is silent on them; nothing has been assumed. Items a, b, c and f affect the behaviour of the assignment; items d and e affect the CLI only.

### OQ-121.a: Assignee filter naming a user `id` that designates no user

- Source: [project-views.md](project-views.md) FR-VIEW-034; [kanban-boards.md](kanban-boards.md) FR-KBN-032.
- Gap: FR-VIEW-034 lets the filter name any user, including one who no longer holds a role or is deactivated. It does not say what happens when the user `id` given is the user `id` of no user profile.
- Options:
  1. (Recommended) Refuse the request as not found, stating that no user has that user `id` and naming it (FR-PLT-010). Trade-off: consistent with FR-VIEW-030, which refuses an unknown kind, and with FR-ACC-023 and FR-WI-031; an AI agent notices a mistyped user `id` at once.
  2. Accept the request and return an empty list or empty columns. Trade-off: simpler; a mistyped user `id` is indistinguishable from a user with no Work Items.

### OQ-121.b: Assigning the current assignee who is still assignable

- Source: [work-items.md](work-items.md) FR-WI-028, FR-WI-034, FR-WI-036.
- Gap: FR-WI-034 refuses re-assigning the current assignee when that user is no longer assignable. It does not say what happens when the current assignee is still assignable and is assigned again.
- Options:
  1. (Recommended) Accept the request, change nothing and append no audit entry. Trade-off: idempotent, as a bulk Sprint or Release assignment treats a Work Item already in the target (FR-SPR-025, FR-REL-022); an AI agent can retry safely.
  2. Refuse it, stating that the user is already the assignee. Trade-off: the caller learns that nothing changed; a retry fails.

### OQ-121.c: Unassigning a Work Item that has no assignee

- Source: [work-items.md](work-items.md) FR-WI-028, FR-WI-034.
- Gap: the specification does not say whether unassigning a Work Item that has no assignee is accepted or refused.
- Options:
  1. (Recommended) Accept the request, change nothing and append no audit entry. Trade-off: idempotent and consistent with option 1 of OQ-121.b.
  2. Refuse it, stating that the Work Item has no assignee. Trade-off: consistent with the refusal to reopen an open Work Item (FR-CLS-008); a retry fails.

### OQ-121.d: CLI argument of the assignee filter

- Source: [cli.md](cli.md) FR-CLI-018; [users-and-identity.md](users-and-identity.md) FR-IDN-026; [project-views.md](project-views.md) FR-VIEW-034.
- Gap: the user's decision extends the `email` form of FR-CLI-018 to the argument of an assignment. It does not say whether the argument of the assignee filter also accepts an `email`. Under FR-CLI-018 and FR-IDN-026 as they stand, it accepts the user `id` only.
- Options:
  1. (Recommended) Accept the user `id` or the `email`, with exactly the FR-CLI-018 to FR-CLI-020 semantics. Trade-off: one rule for every argument that designates an assignee; under FR-CLI-018 an `email` matches active users only, so a deactivated assignee can be filtered by user `id` only.
  2. User `id` only, as the rule stands. Trade-off: no change; an AI agent that knows only the `email` must first find the user `id`.

### OQ-121.e: Command named by the not-found failure of an `email` in an assignment

- Source: [cli.md](cli.md) FR-CLI-019; [actors-and-roles.md](actors-and-roles.md) FR-ACC-019.
- Gap: with FR-CLI-018 extended to assignments, an `email` that matches no active user fails naming `planner member search` (FR-CLI-019). That search is open to the `owner` role only (FR-ACC-019), while a `member` may assign. Every role may consult the project's membership (FR-ACC-005, FR-ACC-008), but the specification names no command that lists it.
- Options:
  1. (Recommended) For an assignment, name a command that lists the project's members with their user `id` and role, available to every role, and specify that command. Trade-off: the failure names a remedy every caller can use; one more requirement to write.
  2. Keep `planner member search` for every case. Trade-off: no change; a `member` is pointed at a command that refuses them.
  3. Open `planner member search` to the `member` role. Trade-off: one command for both needs; it widens a search that the user restricted to owners and that also returns users outside the project.

### OQ-121.f: Setting the assignee when a Work Item is created

- Source: [work-items.md](work-items.md) FR-WI-027, FR-WI-028.
- Gap: the decisions cover assigning and unassigning an existing Work Item. They do not say whether a Work Item may be created with an `assignee`.
- Options:
  1. (Recommended) Allow it, subject to FR-WI-029 to FR-WI-032 as for an assignment; the `create` entry of the audit log carries no `changes` (FR-AUD-017). Trade-off: one request instead of two; the creation can then be refused for an assignee who is not assignable.
  2. Do not allow it: the `assignee` is set only by an assignment after creation. Trade-off: creation stays unaffected by assignee rules; two requests, and two audit entries, for a common case.

## Resolved on 2026-12-09

OQ-116, OQ-117, OQ-118, OQ-119 and OQ-120 were decided by the user on 2026-12-09: every recommended option was adopted, and is written into the files named. The alternatives listed were considered and rejected.

- OQ-116.a: a card move that names a source column in which the card does not appear is refused, naming the card's Work Item `id` ([kanban-boards.md](kanban-boards.md), FR-KBN-031). Rejected: ignoring the named source column and using the column of FR-KBN-029.
- OQ-116.b: when a user who may not perform a membership operation names a user `id` that designates no user, the permission refusal takes precedence over the not-found refusal ([actors-and-roles.md](actors-and-roles.md), FR-ACC-023). Rejected: the not-found refusal taking precedence.
- OQ-117: a user who holds no role in a project, including a platform administrator whose token gives no access to it, is told that they hold no role and the least role that permits the operation ([actors-and-roles.md](actors-and-roles.md), FR-ACC-024). Rejected: stating only that the user holds no role; reporting the project as not found.
- OQ-118: `planner auth status` with a setup token whose `DEVICE-ID` is malformed or is not the token's succeeds and reports that the CLI is not logged in, with the `kind` `setup-token`, the reason and the remedy ([cli-authentication.md](cli-authentication.md), FR-AUTH-063, FR-AUTH-064). Rejected: failing as a configuration failure.
- OQ-119.a: adding to a project a user who already holds a role in it is refused, whatever role is requested, and the refusal names the role the user holds; a role is changed only by the role-assignment operation of FR-ACC-009 ([actors-and-roles.md](actors-and-roles.md), FR-ACC-025). Rejected: treating the add as a role change; accepting the add unchanged when the role requested equals the role held. Raised and resolved in one step.
- OQ-119.b: when a user who may not perform a membership operation adds a user who already holds a role in the project, the permission refusal takes precedence over the already-member refusal, as in OQ-116.b ([actors-and-roles.md](actors-and-roles.md), FR-ACC-025, FR-ACC-024). Rejected: the already-member refusal taking precedence. Raised and resolved in one step.
- OQ-120: when the Identity Provider's endpoints are obtained through OpenID Connect Discovery, an ID token is accepted only when it is signed with an algorithm that the Identity Provider advertises in `id_token_signing_alg_values_supported` and that belongs to the asymmetric set RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA; a symmetric algorithm (HS256, HS384 or HS512) and the algorithm `none` are refused even when advertised ([users-and-identity.md](users-and-identity.md), FR-IDN-024, amended). Rejected: accepting every algorithm of the asymmetric set whatever the Identity Provider advertises; accepting every advertised algorithm, including a symmetric one, and refusing only `none`.

## Resolved on 2026-12-08

OQ-115 was decided by the user on 2026-12-08: the recommended option 1 was adopted, and is written into the files named. Options 2 (the `name` or the `displayname` in every CLI argument that designates a user) and 3 (the user `id` only) were considered and rejected.

- OQ-115: besides the user `id`, a CLI argument of a membership operation of FR-ACC-009 may designate a user by the user's `email`, compared without regard to letter case, among active users; a value of digits only is a user `id`. An `email` that matches no active user fails as a not-found failure naming `planner member search`; one that matches more than one active user is refused as ambiguous, naming the user `id` of each match in ascending order ([cli.md](cli.md), FR-CLI-018 to FR-CLI-020). Every other CLI argument that designates a user, including those of the reads of FR-AUTH-027, stays user `id` only ([users-and-identity.md](users-and-identity.md), FR-IDN-026, amended).

## Resolved on 2026-12-07

OQ-114 was decided by the user on 2026-12-07: every recommended option was adopted, and is written into the files named. The alternatives listed were considered and rejected.

- OQ-114.1: the title filter ignores letter case only; diacritics count (FR-VIEW-031). Rejected: also ignoring diacritics.
- OQ-114.2: a title filter of only whitespace is treated as absent (FR-VIEW-031). Rejected: refusing the request.
- OQ-114.3: in a bulk assignment, a Work Item already in the target Sprint or Release is accepted and left unchanged (FR-SPR-025, FR-REL-022). Rejected: treating it as failing.
- OQ-114.4: in a bulk unassignment, a Work Item not assigned to the named Sprint or Release fails the operation (FR-SPR-026, FR-REL-023). Rejected: accepting it unchanged.
- OQ-114.5: the refusal of a bulk operation names every failing Work Item and its reason (FR-SPR-027, FR-REL-024). Rejected: naming the first only.
- OQ-114.6: millisecond precision covers Work Item `starteddt` and `closeddt` and audit `createddt` only; no Sprint state date-time is added and `releaseddt` stays a calendar date (FR-PLT-009, FR-WI-026). Rejected: adding Sprint activation and close date-times; making `releaseddt` a date-time.
- OQ-114.7: the WEBSITE keeps the format of FR-PLT-008; only the WEB API and the CLI return milliseconds (FR-PLT-009). Rejected: showing milliseconds on the WEBSITE.
- OQ-114.8: the long-text fields also include a tag's `desc`, a user's `photo` and the card order of a board column (FR-AUD-019). Rejected: only the fields named in the decision.
- OQ-114.9: the audit entry of a card move records the board column besides the changed tags and `closeddt` (FR-AUD-021). Rejected: tags and `closeddt` only.
- OQ-114.10: the parent filter stays in the functional specification (FR-VIEW-029). Rejected: leaving it to the technical specification.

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
