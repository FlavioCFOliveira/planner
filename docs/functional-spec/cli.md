---
title: Command-line interface
status: draft
last-reviewed: 2026-12-09
related: [cli-authentication.md, project-views.md, kanban-boards.md, overview.md, multi-project.md, tags.md, users-and-identity.md, actors-and-roles.md, closing-rules.md, sprints.md, work-items.md]
---

# Command-line interface

## Overview

The CLI is the client application of the WEB API ([overview.md](overview.md)). It is entirely oriented towards AI agents, such as Claude Code, which are its primary user. Authentication is specified in [cli-authentication.md](cli-authentication.md).

## Actors

AI agents (primary), operating on behalf of the user who logged the CLI in (UC-AUTH-001).

## Functional Requirements

- FR-CLI-001: The CLI SHALL provide the same project views as the WEBSITE: the Work Item list, Kanban boards and the Gantt chart, with the same Sprint and Release filters ([project-views.md](project-views.md)), and, on the Work Item list, the parent, kind, title and state filters of FR-VIEW-028 to FR-VIEW-033, and, on the Work Item list and on Kanban boards, the assignee filter of FR-VIEW-034. The CLI SHALL NOT offer the Overview page or its Work Item tree, which are WEBSITE-only (FR-VIEW-019).
- FR-CLI-002: The CLI SHALL present its output as JSON. The only exception concerns `planner auth login` (FR-AUTH-054): at the start of a login, before the command's result, it also gives the address of the consent page, as a JSON message apart from the result; and it reads a login code that may be pasted on its standard input, which is not a question put to the user. Where each output is written is left to the technical specification.
- FR-CLI-003: The CLI SHALL act on behalf of the user who created its token by logging in (FR-AUTH-030, FR-AUTH-033), including when an AI agent drives it.
- FR-CLI-004: Every request the CLI sends to the WEB API SHALL carry its `DEVICE-ID` ([cli-authentication.md](cli-authentication.md#device-id)).
- FR-CLI-005: The CLI SHALL offer every operation the WEBSITE offers, within the permissions of its token, except the operations excluded by FR-CLI-006.
- FR-CLI-006: The CLI SHALL NOT offer: listing tokens, or revoking any token other than its own current token (the CLI obtains its tokens only through the browser login of `planner auth login` and `planner auth setup-token`, FR-AUTH-030, FR-AUTH-058, and revokes its current token by `planner auth logout`, FR-AUTH-042); entering a token or a credential by hand, except a setup token supplied through the environment variable of FR-AUTH-061 (FR-AUTH-045); creating or deleting projects; deactivating or reactivating users; granting or removing platform administrator status; editing user profiles; reading the central audit log; the administrator user search outside any project (FR-ACC-021); the Overview page and its Work Item tree (FR-VIEW-019); the remembered project, the current project, the project switcher and the WEBSITE home (FR-PRJ-023). The user search for project membership (FR-ACC-019) is a project-membership operation, not user management, and is not excluded.
- FR-CLI-008: WHEN the CLI lists projects, it SHALL list them in the order of the project list, by project name, ascending (FR-PRJ-011).
- FR-CLI-007: The CLI SHALL run on Linux. Support for macOS and Windows is future scope: it is not required now, and it is not withdrawn. Validating the CLI on macOS and Windows now was considered and rejected by the user on 2026-12-04.

### Machine-readable command description

In this section, a command group is the first word after `planner` (for example `wi` in `planner wi create`), and a command is a command group followed by one of its subcommands (for example `wi create`).

- FR-CLI-009: The CLI SHALL offer `planner schema`, which returns, as JSON, a machine-readable description of every command of the CLI, together with the conventions and the refusal codes that apply to them. Its content and form are left to the technical specification.
- FR-CLI-010: WHEN `planner schema` is given a command group (`planner schema <group>`), it SHALL return only the part of the description that concerns that command group: each of its commands, and only the conventions that apply to them and exactly the refusal codes that at least one of them can produce, each command's codes being those of FR-CLI-011. It SHALL NOT list a refusal code that no command of the group can produce, and SHALL NOT list the whole set of codes of a class in place of the codes of its commands. Amended by the user's decision of 2026-12-09.
- FR-CLI-011: WHEN `planner schema` is given a command group and one of its subcommands (`planner schema <group> <subcommand>`), it SHALL return only the part of the description that concerns that command, with only the conventions that apply to it and exactly the refusal codes that the command can produce: the codes of the failures that the CLI can detect itself while running that command, and the codes of the refusals that the WEB API can return to the requests that command sends (FR-CLI-013). It SHALL NOT list a refusal code that the command cannot produce, even when the code belongs to a class of failure that the command can produce, and SHALL NOT list the whole set of codes of a class in place of the codes of the command. Amended by the user's decision of 2026-12-09.
- FR-CLI-012: IF `planner schema` is given a command group that does not exist, or a subcommand that does not exist in the command group given, THEN the CLI SHALL fail as a usage failure, and the failure SHALL list the valid command groups, or the valid subcommands of that command group, respectively.

### Failure output

- FR-CLI-013: WHEN a CLI command fails, the JSON object that reports the failure (FR-CLI-002) SHALL always state the process exit code of the command. It SHALL state an HTTP status only when the failure comes from a response of the WEB API, and the HTTP status SHALL then be the status of that response. A failure that the CLI detects itself, without a response of the WEB API, such as a usage failure, a configuration failure or a failure to reach the server, SHALL state no HTTP status. The exit code SHALL identify the class of the failure, such as a usage failure, an authentication failure, a not-found failure, or a network or server failure; the exit codes and the names of the members of the object are left to the technical specification. Decided by the user on 2026-12-08.
- FR-CLI-021: IF the CLI cannot verify the certificate that the server presents, THEN the command SHALL fail, and the failure SHALL state that the server certificate could not be verified and SHALL name `planner --help` as the help that states how to make the CLI trust a server certificate issued by a private certificate authority (FR-CLI-016). The CLI detects this failure without a response of the WEB API, so the failure SHALL state no HTTP status (FR-CLI-013). Decided by the user on 2026-12-09.

### Arguments that designate a tag

- FR-CLI-014: Every CLI argument that designates a tag SHALL accept either the tag's `id` or the tag's written form: the `name` alone for a simple tag (FR-TAG-003), `name::value` for a scoped tag (FR-TAG-004). A written form SHALL designate the tag of the project the command acts on whose written form equals it exactly; under BR-TAG-002 at most one tag matches. A value that consists only of the digits `0` to `9` SHALL be taken as a tag `id`, so a simple tag whose `name` consists only of digits is designated by its `id`. Decided by the user on 2026-12-08.
- FR-CLI-015: IF a CLI argument designates a tag by a written form that matches no tag of the project, THEN the command SHALL fail as a not-found failure, and the failure SHALL name `planner tag list` as the command that lists the valid tags.

### Arguments that designate a user

- FR-CLI-018: In the membership operations of FR-ACC-009 (adding a user to the project, assigning a member's role and removing a member), in the assignment of a Work Item to a user, at its creation or later (FR-WI-028, FR-WI-038), and in the assignee filter (FR-VIEW-034), every CLI argument that designates a user SHALL accept either the user `id` (FR-IDN-025) or the user's `email`. A value that consists only of the digits `0` to `9` SHALL be taken as a user `id`. Any other value SHALL be taken as an `email`, and SHALL designate the active (not deactivated) user whose `email` equals it when differences of letter case are ignored; a deactivated user, or a user with no `email`, SHALL never match. IF the user who runs the command may not perform the membership operation (FR-ACC-009), or may not assign the Work Item (FR-WI-029), THEN the command SHALL fail with the refusal it would receive for a user `id`, whether or not the `email` matches any user. An `email` that designates an active user who may not be assigned is refused under FR-WI-030, as the user `id` of that user would be. Every other CLI argument that designates a user SHALL accept the user `id` only (FR-IDN-026). Decided by the user on 2026-12-08; extended to the assignment of a Work Item by the user's decision of 2026-12-09, and to the assignee filter by the user's decision of 2026-12-09 (OQ-121.d).
- FR-CLI-019: IF a CLI argument designates a user by an `email` that matches no active user, THEN the command SHALL fail as a not-found failure and SHALL change nothing. In a membership operation of FR-ACC-009, the failure SHALL name `planner member search` (FR-ACC-019) as the command that finds the user `id` of a user. In the assignment of a Work Item, at its creation or later (FR-WI-028, FR-WI-038), and in the assignee filter (FR-VIEW-034), the failure SHALL name `planner member list` (FR-ACC-027) as the command that lists the project's members with their user `id`. Decided by the user on 2026-12-08; the command named for an assignment and for the assignee filter was decided by the user on 2026-12-09 (OQ-121.e), and keeping `planner member search` for them, or opening that search to the `member` role, was considered and rejected.
- FR-CLI-020: IF a CLI argument designates a user by an `email` that matches more than one active user, THEN the command SHALL be refused and SHALL change nothing, and the refusal SHALL state that the value is ambiguous and SHALL name the user `id` of each matching user, in ascending order, and nothing else about them. Decided by the user on 2026-12-08.

### Help content

- FR-CLI-016: The top-level help of the CLI (`planner --help`) SHALL state: every exit code of the CLI and the class of failure it stands for; every environment variable the CLI reads and its effect, including those of FR-AUTH-061; where the CLI keeps its configuration and its token of kind `login` (FR-AUTH-065); and how to make the CLI trust a server certificate issued by a private certificate authority. Decided by the user on 2026-12-08.
- FR-CLI-017: The help of `planner config set-server` and the help of `planner auth login` SHALL each state how to make the CLI trust a server certificate issued by a private certificate authority.

## Non-Functional Requirements

- NFR-USE-001: The whole design of the CLI, from command structure to the organisation of its help, SHALL be optimised for operation by AI agents.
- NFR-USE-002: Every CLI design decision SHALL treat AI agents as the primary user.
- NFR-USE-003: IF the arguments of a CLI invocation are invalid, THEN the usage failure SHALL name the most specific help that applies: `planner <group> <subcommand> --help` when the arguments name a valid command, `planner <group> --help` when they name a valid command group but no valid subcommand of it, and `planner --help` otherwise. IF the arguments name a command group or a subcommand that does not exist, THEN the usage failure SHALL also list the valid command groups, or the valid subcommands of the command group named, respectively. IF an argument that a command takes as a positional argument is given as an option, for example under the option name `--<argument>`, THEN the usage failure SHALL state that the argument is positional and SHALL show the correct form of the invocation, with the value in the place of the positional argument; it SHALL NOT suggest passing the option after `--`. This requirement refines NFR-USE-001. Decided by the user on 2026-12-08; the positional-argument clause was decided by the user on 2026-12-09.

## Business Rules

- BR-CLI-001: The closing rules apply to actions through the CLI ([closing-rules.md](closing-rules.md)).

## Acceptance Criteria

- Given the CLI, when an AI agent runs `planner schema wi`, then the output describes every `wi` command and no command of another command group; when it runs `planner schema wi create`, then the output describes `wi create` only (FR-CLI-010, FR-CLI-011).
- Given the CLI, when an AI agent runs `planner schema wi create`, then the refusal codes listed are exactly those that `wi create` can produce, and no code that only another command can produce, such as the code of the refusal to close a Sprint with open Work Items (FR-SPR-009), appears among them; no class of failure is listed as its whole set of codes (FR-CLI-011); when it runs `planner schema wi`, then the refusal codes listed are exactly those that at least one `wi` command can produce (FR-CLI-010).
- Given the CLI, when an AI agent runs `planner schema nosuchgroup`, then the command fails as a usage failure that lists the valid command groups; when it runs `planner schema wi nosuchverb`, then it fails as a usage failure that lists the subcommands of `wi` (FR-CLI-012).
- Given a command refused by the WEB API with HTTP status 409, then the failure states the exit code of the command and the HTTP status 409; given an invocation with an unknown option, then the failure states the exit code of a usage failure and no HTTP status (FR-CLI-013).
- Given a project with the scoped tag `prioridade::1-critica` of `id` 12, when an AI agent applies the tag to a Work Item with the argument `prioridade::1-critica`, then the result is the same as with the argument `12` (FR-CLI-014).
- Given a project with no tag `prioridade::9-x`, when an AI agent applies `prioridade::9-x` to a Work Item, then the command fails as a not-found failure that names `planner tag list` (FR-CLI-015).
- Given an active user with user `id` 7 and `email` `Ana@Example.com`, when an `owner` of a project adds the user to the project with the argument `ana@example.com`, then the result is the same as with the argument `7`; the same holds for assigning the user's role and for removing the user from the project (FR-CLI-018).
- Given a deactivated user with `email` `rui@example.com` and no active user with that `email`, when an `owner` adds `rui@example.com` to a project, then the command fails as a not-found failure that names `planner member search`, and the project's members are unchanged (FR-CLI-018, FR-CLI-019).
- Given active users with user `id` 9 and user `id` 4 whose `email` is `team@example.com` and `TEAM@example.com`, when an `owner` adds `team@example.com` to a project, then the command is refused, the refusal states that the value is ambiguous and names user `id` 4 and then user `id` 9, and the project's members are unchanged (FR-CLI-020).
- Given a user with the `member` role in a project, when the user runs a membership operation of that project with an `email` argument, then the command fails with the same refusal as with a user `id`, whether or not the `email` matches an active user (FR-CLI-018).
- Given Task #20 with no assignee and an active user with user `id` 7 and `email` `Ana@Example.com` who holds the `member` role in the project, when an AI agent assigns #20 with the argument `ana@example.com`, then the result is the same as with the argument `7`: the `assignee` of #20 is 7 (FR-CLI-018, FR-WI-028).
- Given Task #20 and a deactivated user whose `email` is `rui@example.com`, with no active user with that `email`, when an AI agent with the `member` role assigns #20 with the argument `rui@example.com`, then the command fails as a not-found failure that names `planner member list`, not `planner member search`, and #20 is unchanged (FR-CLI-018, FR-CLI-019); given an active user with `email` `vera@example.com` who holds the `viewer` role, when the agent assigns #20 with the argument `vera@example.com`, then the command is refused under FR-WI-030 (FR-CLI-018).
- Given no active user with `email` `nobody@example.com`, when an AI agent with the `viewer` role filters the Work Item list by the assignee `nobody@example.com`, then the command fails as a not-found failure that names `planner member list` (FR-CLI-019, FR-VIEW-034).
- Given a user with the `viewer` role in a project, when the user assigns a Work Item of that project with an `email` argument, then the command fails with the same refusal for lack of permission as with a user `id`, whether or not the `email` matches an active user (FR-CLI-018, FR-WI-029).
- Given the CLI, when an AI agent runs `planner wi create` without a required argument, then the usage failure names `planner wi create --help`; when it runs `planner wi nosuchverb`, then the usage failure names `planner wi --help` and lists the subcommands of `wi` (NFR-USE-003).
- Given a command that takes the user `id` as its positional argument `<user>` (for example `planner user show <user>`), when an AI agent runs it with `--user 35`, then the usage failure states that `<user>` is positional, shows the correct form `planner user show 35`, and does not suggest `-- --user` (NFR-USE-003).
- Given a server whose certificate is issued by a private certificate authority that the CLI does not trust, when an AI agent runs any command that calls the WEB API, then the command fails, the failure states that the server certificate could not be verified, names `planner --help`, and states no HTTP status (FR-CLI-021).

## Dependencies

Tag uniqueness: [tags.md](tags.md) (BR-TAG-002). Refusals that identify their rule and carry the data named: [overview.md](overview.md) (FR-PLT-010). Not-found refusal of a membership operation for an unknown user `id`: [actors-and-roles.md](actors-and-roles.md) (FR-ACC-023). User designation and the exception for the `email`: [users-and-identity.md](users-and-identity.md) (FR-IDN-025, FR-IDN-026). Membership operations, the user search and the member list: [actors-and-roles.md](actors-and-roles.md) (FR-ACC-009, FR-ACC-019, FR-ACC-027). Assigning a Work Item: [work-items.md](work-items.md#assignee) (FR-WI-028 to FR-WI-032). Assignee filter: [project-views.md](project-views.md#assignee-filter) (FR-VIEW-034).

## Glossary References

[CLI](glossary.md#cli), [AI agent](glossary.md#ai-agent), [Token](glossary.md#token).
