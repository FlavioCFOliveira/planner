---
title: Command-line interface
status: draft
last-reviewed: 2026-12-07
related: [cli-authentication.md, project-views.md, kanban-boards.md, overview.md, multi-project.md]
---

# Command-line interface

## Overview

The CLI is the client application of the WEB API ([overview.md](overview.md)). It is entirely oriented towards AI agents, such as Claude Code, which are its primary user. Authentication is specified in [cli-authentication.md](cli-authentication.md).

## Actors

AI agents (primary), operating on behalf of the user who logged the CLI in (UC-AUTH-001).

## Functional Requirements

- FR-CLI-001: The CLI SHALL provide the same project views as the WEBSITE: the Work Item list, Kanban boards and the Gantt chart, with the same Sprint and Release filters ([project-views.md](project-views.md)), and, on the Work Item list, the parent, kind, title and state filters of FR-VIEW-028 to FR-VIEW-033. The CLI SHALL NOT offer the Overview page or its Work Item tree, which are WEBSITE-only (FR-VIEW-019).
- FR-CLI-002: The CLI SHALL present its output as JSON. The only exception concerns `planner auth login` (FR-AUTH-054): at the start of a login, before the command's result, it also gives the address of the consent page, as a JSON message apart from the result; and it reads a login code that may be pasted on its standard input, which is not a question put to the user. Where each output is written is left to the technical specification.
- FR-CLI-003: The CLI SHALL act on behalf of the user who created its token by logging in (FR-AUTH-030, FR-AUTH-033), including when an AI agent drives it.
- FR-CLI-004: Every request the CLI sends to the WEB API SHALL carry its `DEVICE-ID` ([cli-authentication.md](cli-authentication.md#device-id)).
- FR-CLI-005: The CLI SHALL offer every operation the WEBSITE offers, within the permissions of its token, except the operations excluded by FR-CLI-006.
- FR-CLI-006: The CLI SHALL NOT offer: listing tokens, or revoking any token other than its own current token (the CLI obtains its tokens only through the browser login of `planner auth login` and `planner auth setup-token`, FR-AUTH-030, FR-AUTH-058, and revokes its current token by `planner auth logout`, FR-AUTH-042); entering a token or a credential by hand, except a setup token supplied through the environment variable of FR-AUTH-061 (FR-AUTH-045); creating or deleting projects; deactivating or reactivating users; granting or removing platform administrator status; editing user profiles; reading the central audit log; the administrator user search outside any project (FR-ACC-021); the Overview page and its Work Item tree (FR-VIEW-019); the remembered project, the current project, the project switcher and the WEBSITE home (FR-PRJ-023). The user search for project membership (FR-ACC-019) is a project-membership operation, not user management, and is not excluded.
- FR-CLI-008: WHEN the CLI lists projects, it SHALL list them in the order of the project list, by project name, ascending (FR-PRJ-011).
- FR-CLI-007: The CLI SHALL run on Linux. Support for macOS and Windows is future scope: it is not required now, and it is not withdrawn. Validating the CLI on macOS and Windows now was considered and rejected by the user on 2026-12-04.

## Non-Functional Requirements

- NFR-USE-001: The whole design of the CLI, from command structure to the organisation of its help, SHALL be optimised for operation by AI agents.
- NFR-USE-002: Every CLI design decision SHALL treat AI agents as the primary user.

## Business Rules

- BR-CLI-001: The closing rules apply to actions through the CLI ([closing-rules.md](closing-rules.md)).

## Glossary References

[CLI](glossary.md#cli), [AI agent](glossary.md#ai-agent), [Token](glossary.md#token).
