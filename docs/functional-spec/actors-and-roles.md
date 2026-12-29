---
title: Actors and roles
status: draft
last-reviewed: 2026-12-29
related: [users-and-identity.md, cli-authentication.md, multi-project.md, comments.md, audit-log.md, overview.md, cli.md, work-items.md, sprints.md, tags.md, kanban-boards.md]
---

# Actors and roles

## Overview

This file defines who uses planner and what each actor may do. How users are identified and deactivated is in [users-and-identity.md](users-and-identity.md); how the CLI acts on a user's behalf is in [cli-authentication.md](cli-authentication.md).

## Actors

| Actor | Description |
|-------|-------------|
| User | A person authenticated through the Identity Provider, holding a role in zero or more projects. |
| Platform administrator | A user with full privileges over the whole platform. There may be several. |
| AI agent | An automated agent that operates the CLI with a token created by a user's login from the CLI. It acts on that user's behalf and holds no identity of its own. |
| Identity Provider | The external system that performs registration and login. |

## Functional Requirements

### Roles

- FR-ACC-001: The system SHALL record, in the central `planner` database, the relationship between users and projects and each user's role in each project.
- FR-ACC-002: A user's permissions in a project SHALL be given by exactly one of the fixed roles `owner`, `member` or `viewer`.
- FR-ACC-003: A user with the `owner` role SHALL be able to do everything a `member` can, and also change the project's settings.
- FR-ACC-004: A user with the `member` role SHALL be able to use the project: maintain Work Items, comments, tags, Sprints and Releases, and move Kanban cards. A `member` SHALL NOT be able to change the project's settings.
- FR-ACC-005: A user with the `viewer` role SHALL be able to consult everything in the project, including its audit log, and SHALL NOT be able to modify anything.
- FR-ACC-008: The project settings SHALL be exactly: membership (which users belong to the project and their roles), Kanban board configuration, and the project description (`desc`, FR-PRJ-010).
- FR-ACC-009: A user with the `owner` role SHALL be able to add users to the project, remove them, and assign their roles.
- FR-ACC-018: Roles SHALL be granted only to users who have a profile, that is, users who have logged in successfully at least once (FR-IDN-017). This applies to FR-ACC-009 and FR-ACC-015. Because a user `id` is assigned only when a profile is created (FR-IDN-025), every user that a request can designate, by user `id` or by `email` (FR-IDN-026, FR-CLI-018), has a profile; a person who has never logged in has no user `id` and cannot be designated, and a user `id` that designates no profile follows FR-ACC-023.
- FR-ACC-022: IF a request would give a project role to a deactivated user, THEN the system SHALL refuse it. This applies to FR-ACC-009 and FR-ACC-015, and is consistent with FR-IDN-012, which removes a deactivated user's roles.
- FR-ACC-023: IF a membership operation of FR-ACC-009 designates a user by a user `id` that is the user `id` of no user profile (FR-IDN-025), THEN the system SHALL refuse it as not found and SHALL change nothing, and the refusal SHALL state that no user has that user `id` and name the user `id` given (FR-PLT-010). The refusal SHALL NOT state that the user has no profile or has never logged in. The CLI SHALL report it as a not-found failure (FR-CLI-013). This requirement applies only when the requesting user may perform the membership operation (FR-ACC-009); otherwise the request SHALL be refused for lack of permission (FR-ACC-024), whether or not the user `id` designates a user, as FR-CLI-018 states for an `email`. Decided by the user on 2026-12-09 (OQ-116); giving the not-found refusal precedence was considered and rejected.
- FR-ACC-025: IF a request would add to a project a user who already holds a role in that project, THEN the system SHALL refuse it and SHALL change nothing, whether the role requested is the role the user holds or another, and the refusal SHALL state that the user already holds a role in the project and name that role (`owner`, `member` or `viewer`) (FR-PLT-010). Adding a user SHALL NOT change the role of a user who already holds one; a role is changed only by the operation of FR-ACC-009 that assigns a member's role. This requirement applies only when the requesting user may perform the membership operation (FR-ACC-009); otherwise the request SHALL be refused for lack of permission (FR-ACC-024), whether or not the user designated already holds a role in the project, as FR-ACC-023 states for an unknown user `id`. Decided by the user on 2026-12-09 (OQ-119.a, OQ-119.b); treating the add as a role change, and accepting it unchanged when the role requested equals the role held, were considered and rejected, and so was giving the already-member refusal precedence over the permission refusal.
- FR-ACC-019: Within a project, a user with the `owner` role SHALL be able to search the active (not deactivated) users by `name`, `displayname` or `email`, through the WEBSITE, the WEB API and the CLI, so that they can add users to the project under FR-ACC-009. For each user found, the result SHALL hold the user `id` (FR-IDN-025), which the membership operations of FR-ACC-009 take to designate the user (FR-IDN-026), and the name to display (FR-IDN-021), and nothing else. Deactivated users SHALL NOT appear in the result. Users with the `member` or `viewer` role SHALL NOT be able to search. This search is a project-membership operation, not user management (FR-ACC-007).
- FR-ACC-027: Within a project, every user who holds a role in it (`owner`, `member` or `viewer`), and platform administrators (BR-ACC-003), SHALL be able to list the project's members through the WEBSITE, the WEB API and the CLI. For each member, the list SHALL hold the user `id` (FR-IDN-025), the name to display (FR-IDN-021, FR-IDN-030, FR-IDN-031), the `email` and the member's role in the project (`owner`, `member` or `viewer`). Deactivated users hold no role (FR-IDN-012) and so SHALL NOT appear in the list. In the CLI, the command is `planner member list`, which the failure of FR-CLI-019 names for an assignment and for the assignee filter. This list is a consultation of the project's membership (FR-ACC-005, FR-ACC-008), not a change to it. Decided by the user on 2026-12-09 (OQ-121.e). The list SHALL be ordered by the name to display, as FR-ACC-028 states. The filter, the order and the page of the list are specified in [Member list](#member-list).
- FR-ACC-020: In the search of FR-ACC-019, a user SHALL match WHEN the search term occurs as a substring of the user's `name`, `displayname` or `email`, ignoring differences of letter case and of accents or other diacritics. The term SHALL be trimmed as FR-PLT-006 states; IF the trimmed term is shorter than 2 Unicode code points, THEN the system SHALL refuse the search. The matching users SHALL be ordered by their name to display (FR-IDN-021), ignoring differences of letter case and of accents or other diacritics, with ties broken by ascending user `id` (FR-IDN-025). A user with neither a `displayname` nor a `name` SHALL be ordered as if their name to display were `User #<id>` (FR-IDN-030), although the result returns that name as absent (FR-IDN-031). A search SHALL return the first 20 users in that order, and the result SHALL indicate whether more users matched.
- FR-ACC-026: WHEN a user is removed from a project, or has their role in it changed to `viewer`, every Work Item of that project whose `assignee` is that user SHALL keep that user as its `assignee` (FR-WI-033). Only a user who holds the `owner` or `member` role can be newly assigned (FR-WI-030). Decided by the user on 2026-12-09.
- FR-ACC-014: Every project SHALL have at least one user with the `owner` role. IF a request would remove or demote the last `owner` of a project, by anyone and including the `owner` themselves, THEN the system SHALL refuse it.
- FR-ACC-024: IF the WEB API refuses a request on a project because the role that the requesting user holds in that project does not permit the operation, or because the requesting user holds no role in that project, THEN the refusal, and the CLI's report of it, SHALL state that reason, the requesting user's role in that project (`viewer`, `member` or `owner`) or that the user holds no role in it, and the least role, in the order `viewer`, `member`, `owner`, that permits that operation on the object concerned (FR-PLT-010). For example, the least role is `owner` to edit another user's comment and `member` to edit one's own comment (FR-CMT-006, FR-CMT-010). The refusal SHALL state nothing else about the project, its members or its objects. A user who holds a role can already consult the project's membership (FR-ACC-005, FR-ACC-008) and the permissions of each role, which this file states. The case of a user who holds no role includes a platform administrator whose token gives no access to the project (FR-AUTH-046); the refusal then confirms that the project exists, which was accepted by the user on 2026-12-09 (OQ-117). This requirement does not apply to an operation that no project role permits through a token (FR-AUTH-047). Decided by the user on 2026-12-09; stating only that the user holds no role, and reporting the project as not found, were considered and rejected for a user who holds no role.

### Member list

Directed by the user on 2026-12-29 together with the [list of tags](tags.md#tag-list) (OQ-279). The user also decided on that date that adding a member and editing a member each open in a modal dialog (OQ-280), and that the list is ordered alphabetically by name (OQ-289). Every other point of this subsection and of BR-ACC-004 is a coordinator default, for the user to confirm (OQ-281 to OQ-283, OQ-285 to OQ-288, OQ-290). The rules on membership do not change: FR-ACC-009, FR-ACC-014, FR-ACC-018, FR-ACC-022, FR-ACC-023 and FR-ACC-025 apply as before.

- FR-ACC-028: The list of FR-ACC-027 SHALL be filterable by the filter of BR-ACC-004 on the WEBSITE, in the WEB API and in the CLI. It SHALL be a paged list (FR-PLT-023) ordered alphabetically by the name to display (FR-IDN-021), on every interface; decided by the user on 2026-12-29 (OQ-289). The order SHALL be that of FR-ACC-020: differences of letter case and of accents or other diacritics are ignored, ties are broken by ascending user `id`, and a user with neither a `displayname` nor a `name` is ordered as if their name to display were `User #<id>`, although the WEB API and the CLI return that name as absent (FR-IDN-031). It SHALL be ascending (`asc`), which is the order WHERE none is given, or descending (`desc`), the exact reverse, ties included. WHEN the name to display of a member changes, the place of the member SHALL change accordingly; a change of role SHALL NOT change it. These details are a coordinator default (OQ-290). The total SHALL count the members that satisfy the filter (FR-PLT-025). In the WEB API and in the address of the WEBSITE, the filter SHALL be carried by the parameters `role` and `search`, in the [address form](project-views.md#address-form) of the Work Item list. FR-SPR-039 SHALL apply to the refusals, with the field `role` in the place of `state`: they name the value refused and state the values `owner`, `member` and `viewer`.
- FR-ACC-029: On the WEBSITE, FR-SPR-040 to FR-SPR-044 and FR-SPR-048 SHALL apply to the page of the member list, with the member in the place of the Sprint, the `role` in the place of the `state` and FR-ACC-009 in the place of FR-SPR-013, and with these differences:
  - the heading is `Members`, and the control in the place of the one that creates is `Add member`, offered to the users who may add members;
  - the selector offers `Owner`, `Member`, `Viewer` and `All`, in this order, for the `role` `owner`, `member` and `viewer` and for no `role`; the number of `All` is the sum of the other three; and the filter bar offers `role` as its only field, with the values `owner`, `member` and `viewer`;
  - the order control shows `Name A to Z` (`order=asc`) or `Name Z to A` (`order=desc`), the order of FR-ACC-028;
  - the entry `Members` of the project's navigation opens the list at an address that carries no filter and no order, that is, with every member, from A to Z;
  - the message of a list that a filter leaves empty is `No members match this filter`. A project always has at least one member (FR-ACC-014), so the list has no message for the case with no filter.
- FR-ACC-030: Each row of the member list on the WEBSITE SHALL show its member on two lines:
  - on the first line, the user's `photo`, or a placeholder icon WHERE the user has none, hidden from assistive technology, and the name to display (FR-IDN-021, FR-IDN-030). It is not a link;
  - on the second line, the user `id`, written `#<id>`, and the `email`, WHERE the user has one;
  - on the right, the role, as a badge that holds the role in text, so that colour is never the only information, and, for the users who may manage the membership (FR-ACC-009), the actions `Edit`, which changes the role (FR-ACC-033), and `Remove`. `Remove` SHALL keep its confirmation dialog (FR-PLT-019).

  Every other user SHALL be offered neither action, nor `Add member`; they SHALL see the same rows, numbers, filter and order.
- FR-ACC-031: A member has no item page. FR-TAG-025 SHALL apply to the rows of the member list, with FR-ACC-009 in the place of FR-TAG-011 and the dialog of FR-ACC-033 in the place of the dialog that edits a tag.
- FR-ACC-032: WHEN the user chooses `Add member`, the WEBSITE SHALL open in a modal dialog over the page (decided by the user on 2026-12-29, OQ-280) the form that adds a member to the project: the user search of FR-ACC-019, under the rules of FR-ACC-020, from whose result the user chooses one user; the role; and the actions `Save` and Cancel. Which role the form shows already chosen is an open question ([OQ-245](open-questions.md#oq-245-which-role-the-form-that-adds-a-member-shows-already-chosen)). The page SHALL NOT show this form outside the dialog.
- FR-ACC-033: WHEN the user chooses `Edit` on a row, or the row as FR-ACC-031 states, the WEBSITE SHALL open in a modal dialog over the page (decided by the user on 2026-12-29, OQ-280) the form that edits that member. The role is the only field of a member that can change. The form SHALL name the member and offer the three roles, with the role last saved already chosen, and the actions `Save` and Cancel (FR-PLT-020).
- FR-ACC-034: FR-KBN-067 SHALL apply to the dialogs of FR-ACC-032 and FR-ACC-033, reading "list" for "board": in particular, IF the request is refused, for example under FR-ACC-014 or FR-ACC-025, THEN the dialog SHALL stay open, SHALL show the refusal with the data that it names and SHALL keep what the user entered. FR-SPR-050 SHALL apply to the list after an addition, a change of role or a removal, and to a refused removal, with the member in the place of the Sprint. The page SHALL then offer only what the user may still do: WHERE users change their own role so that they may no longer manage the membership, the list SHALL show no action and no `Add member`; WHERE users remove themselves and may no longer consult the project, the request for the list SHALL be refused as any page of that project is refused to them.
- FR-ACC-035: FR-ACC-029 to FR-ACC-034 SHALL apply to the WEBSITE only; the list itself, its filter and its order (FR-ACC-027, FR-ACC-028, BR-ACC-004) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-028).

### Platform administrator

- FR-ACC-006: The platform administrator SHALL have full privileges on the platform, including in every project.
- FR-ACC-007: The platform administrator SHALL be able to create and delete projects, manage users, assign roles in any project and access every project. Managing users consists of deactivating and reactivating users ([users-and-identity.md](users-and-identity.md#deactivation)) and granting and removing platform administrator status.
- FR-ACC-010: Only platform administrators SHALL be able to create projects.
- FR-ACC-015: WHEN a platform administrator creates a project, the system SHALL require the administrator to name at least one user as `owner` of that project. The administrator SHALL pick the initial `owner` through the administrator user search of FR-ACC-021.
- FR-ACC-021: A platform administrator SHALL be able to search the active (not deactivated) users outside any project, so that they can pick the initial `owner` of a project under FR-ACC-015. This search SHALL follow the rules of the project user search for the result and for deactivated users (FR-ACC-019) and for matching, trimming, minimum term length, ordering and the 20-user limit (FR-ACC-020). Only platform administrators SHALL be able to use it; users who are not platform administrators SHALL NOT be able to use it, whatever their project roles. It SHALL be offered on the WEBSITE, where projects are created; it is a platform-level operation, so a token SHALL NOT give access to it (FR-AUTH-047) and the CLI SHALL NOT offer it (FR-CLI-006).
- FR-ACC-011: The system SHALL allow several users to be platform administrators at the same time.
- FR-ACC-012: The first platform administrator SHALL be designated by a server configuration value that holds that user's IdP user id.
- FR-ACC-013: A platform administrator SHALL be able to grant platform administrator status to another user and to remove it from any administrator, including themselves.
- FR-ACC-016: IF a request would remove platform administrator status from the last active (not deactivated) administrator, including by self-removal, THEN the system SHALL refuse it.
- FR-ACC-017: After the first administrator is created, the server configuration value of FR-ACC-012 SHALL give that user no special treatment: the user is an administrator like any other.

### Permission summary

| Action | `viewer` | `member` | `owner` | Administrator |
|--------|----------|----------|---------|---------------|
| Consult the project | Yes | Yes | Yes | Yes |
| Create, modify, delete, close and reopen Work Items, and assign and unassign them (FR-WI-029) | No | Yes | Yes | Yes |
| Create comments | No | Yes | Yes | Yes |
| Edit or delete a comment ([comments.md](comments.md)) | No | Own comments | Any | Any |
| Read the project audit log | Yes | Yes | Yes | Yes |
| Manage and apply tags | No | Yes | Yes | Yes |
| Manage Sprints and Releases | No | Yes | Yes | Yes |
| Move Kanban cards | No | Yes | Yes | Yes |
| Configure Kanban boards (setting) | No | No | Yes | Yes |
| Manage membership and roles (setting), keeping at least one `owner` | No | No | Yes | Yes |
| List the project's members (FR-ACC-027) | Yes | Yes | Yes | Yes |
| Search active users to add as members (FR-ACC-019) | No | No | Yes | Yes |
| Search active users outside any project, to pick a new project's initial `owner` (FR-ACC-021) | No | No | No | Yes |
| Edit the project description (setting) | No | No | Yes | Yes |
| Edit one's own profile (WEBSITE only) | Yes | Yes | Yes | Yes |
| Log in from the CLI; create setup tokens; list and revoke one's own tokens ([cli-authentication.md](cli-authentication.md)) | Yes | Yes | Yes | Yes |
| Edit another user's profile (WEBSITE only) | No | No | No | Yes |
| Create and delete projects | No | No | No | Yes |
| Manage users and administrator status; read the central audit log | No | No | No | Yes |

The role columns apply alike on the WEBSITE and through a token (FR-AUTH-008). The Administrator column applies on the WEBSITE only: through a token, a platform administrator holds in each project only the permissions of the role they hold there, and none in a project where they hold no role (FR-AUTH-046).

## Business Rules

- BR-ACC-001: Roles are fixed; no other per-project role exists.
- BR-ACC-002: Every change a user makes, through the WEBSITE or the CLI, is attributed to that user.
- BR-ACC-003: Wherever this specification grants a permission to a project role, platform administrators also hold it in every project (FR-ACC-006). This does not apply through a token: an administrator's token gives only the permissions of the role the administrator holds in each project, and no access to a project where they hold no role (FR-AUTH-046).
- BR-ACC-004: The list of members of a project has one filter, with the same meaning on the WEBSITE, in the WEB API and in the CLI. It has two criteria, both optional: `role`, which is `owner`, `member` or `viewer`, in exactly this letter case, and selects the members who hold that role; and one free text, `search`, which selects the members whose name to display (FR-IDN-021) or `email` contains it, ignoring differences of letter case and of accents or other diacritics, as FR-ACC-020 does and unlike BR-SPR-004. The text is trimmed (FR-PLT-006) and has no minimum length; an empty text is treated as absent. `#` followed only by the digits `0` to `9` selects instead only the member with that user `id`. The `name` of a user who has a `displayname` is not searched, because the list does not show it. A user with neither a `displayname` nor a `name` has no name to display to search (FR-IDN-031): the text `User #9` does not find the user, whom `#9`, or a part of the `email`, finds. WHERE both criteria are given, a member is in the list only when they satisfy both. WHERE none is given, the list holds every member of the project. Coordinator default (OQ-281, OQ-282).

## Acceptance Criteria

- Given a project with one `owner`, when that owner demotes themselves to `member`, then the request is refused.
- Given a project with two owners, when one demotes themselves to `member`, then the change is accepted.
- Given a project with one `owner`, when an administrator removes that owner from the project, then the request is refused.
- Given matching active users whose names to display are `Vasco` and `Zita`, and a matching active user with user `id` 9 who has neither a `displayname` nor a `name`, when an `owner` or a platform administrator searches (FR-ACC-019, FR-ACC-021), then the result lists user `id` 9 first (ordered as `User #9`), then `Vasco`, then `Zita`, and the entry for user `id` 9 holds no name to display.
- Given an administrator creating a project without naming an `owner`, when the request is submitted, then it is refused.
- Given an active user with `name` `José Ribeiro` who holds no role in any project, when a platform administrator searches for `ribe` through the administrator user search on the WEBSITE, then the result holds that user's user `id` and name to display, and the administrator can name that user as `owner` of a new project.
- Given a user who is not a platform administrator and holds the `owner` role in a project, when they use the administrator user search, then the request is refused.
- Given a platform administrator, when they search for ` a ` through the administrator user search, then the search is refused.
- Given a deactivated user with `displayname` `ana`, when a platform administrator searches for `ana` through the administrator user search, then the result does not hold that user.
- Given a platform with one administrator, when that administrator removes their own status, then the request is refused.
- Given one active administrator and one deactivated administrator, when the active one removes their own status, then the request is refused.
- Given a user with the `member` role, when they change a Kanban board's columns, then the request is refused.
- Given Task #20 assigned to user `id` 7, who holds the `member` role, when an `owner` removes user `id` 7 from the project, or changes user `id` 7's role to `viewer`, then #20 keeps user `id` 7 as its `assignee` (FR-ACC-026).
- Given a person who has never logged in, when an `owner` tries to give them a role, then the request is refused: the person has no user `id`, so any user `id` the `owner` names designates no profile (FR-ACC-018, FR-ACC-023).
- Given a project and no user profile with user `id` 35, when an `owner` of the project adds user `id` 35 to it with any role, then the request is refused as not found, the refusal states that no user has user `id` 35, it does not state that the user has no profile or has never logged in, the CLI reports a not-found failure, and the project's members are unchanged (FR-ACC-023).
- Given a user with the `member` role in a project and no user profile with user `id` 35, when the `member` adds user `id` 35 to the project, then the request is refused for lack of permission, as it would be for the user `id` of an existing user (FR-ACC-023, FR-ACC-024).
- Given a user with the `viewer` role in a project, when they create a Work Item in it through the CLI, then the refusal states that their role does not permit the operation, that their role is `viewer` and that the least role that permits it is `member` (FR-ACC-024).
- Given a user with the `member` role in a project, when they add a column to a board of the project through the WEB API, then the refusal states that their role is `member` and that the least role that permits it is `owner`; when they edit another user's comment, then the least role stated is `owner` (FR-ACC-024).
- Given a project `p` and a user who holds no role in `p`, including a platform administrator acting through a token (FR-AUTH-046), when they create a Work Item in `p` through the CLI, then the request is refused and the refusal states that they hold no role in `p` and that the least role that permits the operation is `member`; when they read a Work Item of `p`, then the least role stated is `viewer` (FR-ACC-024).
- Given a user who holds the `viewer` role in a project, when an `owner` of the project adds that user to it with the `member` role, then the request is refused, the refusal states that the user already holds a role in the project and names `viewer`, and the user's role stays `viewer`; when the `owner` adds that user with the `viewer` role, then the request is refused in the same way (FR-ACC-025).
- Given a user who holds the `viewer` role in a project and a user with the `member` role in that project, when the `member` adds the `viewer` to the project with any role, then the request is refused for lack of permission, as it would be for a user who holds no role in the project, and the refusal does not state that the user already holds a role (FR-ACC-024, FR-ACC-025).
- Given a user who holds the `viewer` role in a project, when an `owner` of the project assigns that user the `member` role, then the user's role becomes `member` (FR-ACC-009, FR-ACC-025).
- Given a deactivated user, when an `owner` tries to add them to the project with any role, or an administrator names them as `owner` of a new project, then the request is refused (FR-ACC-022).
- Given an active user with `displayname` `ana` and a deactivated user with `name` `Ana Costa`, when an `owner` of a project searches for `ana` through the CLI, then the result holds the active user's user `id` and `ana`, and does not hold the deactivated user.
- Given a user with the `member` role in a project, when they search users through the WEB API, then the request is refused.
- Given a project whose members are user `id` 3 (`owner`, `displayname` `ana`, `email` `ana@example.com`) and user `id` 7 (`viewer`), when a user with the `viewer` role runs `planner member list` for the project, then the result holds both members, each with user `id`, name to display, `email` and role, and holds no user who is not a member (FR-ACC-027).
- Given an active user with `name` `José Ribeiro`, when an `owner` searches for `JOSE` or for `ribe`, then the result holds that user.
- Given an `owner`, when they search for ` a ` (one letter between spaces), then the search is refused.
- Given 30 active users whose `email` contains `example`, when an `owner` searches for `example`, then the result holds the first 20 of them in order of name to display and indicates that more users matched; given 20 such users, the result holds all 20 and indicates that no more users matched.
- Given active users whose names to display are `bruno`, `Álvaro` and `ana`, all matching the term, then the result lists them in the order `Álvaro`, `ana`, `bruno`.

Member list:

- Given a project whose members, in the order in which they were added, are user `id` 7 `José Ribeiro` (`owner`), user `id` 3 `ana` with the `email` `ana@example.com` (`member`) and user `id` 9, with neither a `displayname` nor a `name` and with the `email` `x@example.com` (`viewer`), when a user lists the members with the `role` `owner` through the WEBSITE, the WEB API or the CLI, then each gives user `id` 7 only and the total 1; with the free text `JOSE`, user `id` 7; with `example`, user `id` 3 and 9; with `example` and the `role` `member`, user `id` 3 only; with `#9`, user `id` 9 only; with `User #9`, no member and no refusal; with no filter, 3, 7 and 9 in this order (BR-ACC-004, FR-ACC-028).
- Given a member with `displayname` `ana`, `name` `Maria Costa` and `email` `ana@example.com`, when a user searches the member list for `costa`, then the member is not found (BR-ACC-004).
- Given a project, when a user lists its members with the `role` `Owner`, `admin` or an empty one, through the WEBSITE, the WEB API or the CLI, then each request is refused, and the refusal names `role` and the value given and states `owner`, `member` and `viewer` (FR-ACC-028).
- Given the same three members, when a user chooses `Members` in the project's navigation, then 3, 7 and 9 are shown in this order, the order control reads `Name A to Z`, and the selector shows `Owner` 1, `Member` 1, `Viewer` 1 and `All` 3, marked as current; when the user chooses the order control, then 9, 7 and 3 are shown, the control reads `Name Z to A` and the address carries `order=desc`; when the role of user `id` 7 then changes to `member`, the order is the same; when user `id` 3 then takes the `displayname` `Zita`, then 3, 9 and 7 are shown (FR-ACC-028, FR-ACC-029).
- Given a project whose members are user `id` 5 `bruno`, user `id` 8 `Ana`, user `id` 2 `Álvaro` and user `id` 4 `ana`, when a user lists the members through the WEBSITE, the WEB API or the CLI with no order, then each gives 2, 4, 8 and 5, in this order; with the order `desc`, 5, 8, 4 and 2 (FR-ACC-028).
- Given the same members, when an `owner` opens the list, then the row of user `id` 3 shows the photo or the placeholder icon, `ana`, `#3`, `ana@example.com`, the badge `member`, `Edit` and `Remove`, and the page shows `Add member` and no form that adds a member; a `member` or a `viewer` sees the same rows with no action and no `Add member` (FR-ACC-030, FR-ACC-032).
- Given the list, when an `owner` chooses `Edit` on the row of user `id` 3, or that row outside its controls, or presses Enter while it has the focus, then the dialog that changes the role opens with `member` chosen; when a `member` or a `viewer` chooses the row or presses Enter on it, then nothing opens (FR-ACC-031, FR-ACC-033).
- Given the list, when an `owner` chooses `Add member`, finds and chooses a user who already holds the `viewer` role and saves, then the dialog stays open, shows the refusal of FR-ACC-025, naming `viewer`, and keeps what was entered; when the `owner` chooses instead a user who holds no role and saves, then the dialog closes and the list is shown again at the same address, with the numbers up to date (FR-ACC-032, FR-ACC-034).
- Given a project with one `owner`, when that `owner` chooses `Remove` on their own row and confirms, or saves the role `member` in the dialog of that row, then the refusal of FR-ACC-014 is shown and the members are unchanged (FR-ACC-034).
- Given a project with two owners, when one of them, who is not a platform administrator, saves the role `member` for themselves, then the list is shown again with no action and no `Add member` (FR-ACC-034).
- Given the list filtered with the free text `zzz`, which no member satisfies, then it shows `No members match this filter` and `Clear filter` (FR-ACC-029).

## Glossary References

[Role](glossary.md#role), [Platform administrator](glossary.md#platform-administrator), [Project settings](glossary.md#project-settings), [AI agent](glossary.md#ai-agent), [Deactivated user](glossary.md#deactivated-user), [Display name](glossary.md#display-name), [Assignee](glossary.md#assignee).
