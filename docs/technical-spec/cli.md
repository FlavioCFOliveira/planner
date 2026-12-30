---
title: CLI
status: draft
last-reviewed: 2026-12-29
related: [web-api.md, security.md, architecture.md, database-schema.md, ../functional-spec/cli.md, ../functional-spec/tags.md, ../functional-spec/users-and-identity.md, ../functional-spec/actors-and-roles.md, ../functional-spec/cli-authentication.md, ../functional-spec/project-views.md, ../functional-spec/sprints.md, ../functional-spec/releases.md, ../functional-spec/kanban-boards.md]
---

# CLI

## Overview

The `planner` binary is a client of [`/api/v1`](web-api.md) whose primary user is an AI agent (NFR-USE-001, NFR-USE-002). It is the client layer, with the script of the WEBSITE (LA36): it holds no business rule and takes every result from the server. It uses the WEB API's JSON types from the shared `planner-api-types` crate and depends on no other planner crate ([layered-architecture.md](layered-architecture.md#client-layer)). It runs on Linux and macOS, both officially supported (FR-CLI-007; U, 2026-12-27); Windows is future scope: the parts below written for it stay specified, are not required now, and are neither implemented nor validated unless marked otherwise. Not implemented yet on macOS (backlog #240): credential storage in the Keychain (C13), so the configuration file holds the credentials there too; and [browser opening](#browser-opening), so `browser_opened` is always `false`, a known gap against FR-AUTH-054. Every design choice below favours predictable, machine-readable behaviour over interactive convenience. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| C1 | Argument parsing with clap 4.6.10 [S28, S32]. | Nested subcommands, generated `--help`, and runtime introspection of the command tree (`get_subcommands`, `get_arguments`, …) [S32], which produces `planner schema` from the same definition as the parser. | B |
| C2 | Commands are noun–verb: `planner <noun> <verb> [args]`. | One fixed shape lets an agent derive commands from the resource map ([web-api.md](web-api.md#resource-map)). | U |
| C3 | Help has two forms: concise text `--help`, and `planner schema`, a JSON description of every command, argument, type and error code; `planner schema <group> [<subcommand>]` returns the part for one command group or one command ([Help and schema](#help-and-schema)). | Agents discover the whole surface in one call (NFR-USE-001), or only the part they need (FR-CLI-010, FR-CLI-011). | U (command name: B; filter: P, 2026-12-08) |
| C4 | Output is JSON (FR-CLI-002). Errors are JSON too and carry the problem `code`. | Agents parse one format. | U |
| C5 | Exit codes 0, 2–9 ([below](#exit-codes)). | Agents branch on the class of failure without parsing. | U (9: P, rmp #298; an exit code of its own: coordinator default, OQ-240) |
| C6 | The `login` token's credentials in the config file in the per-user configuration directory, readable by the user only (FR-AUTH-065). `PLANNER_TOKEN` with `PLANNER_DEVICE_ID` supplies a setup token, which takes precedence over the stored token (FR-AUTH-061); `PLANNER_SERVER_URL` overrides the server URL. | [Below](#configuration-and-credentials). | U (setup-token variables: U, 2026-12-04) |
| C7 | No prompts, no colour, no pager, no progress output. | An agent cannot answer a prompt; decoration corrupts JSON. | B |
| C8 | HTTP client: `reqwest` 0.13.5 with default features disabled and the `rustls` and `json` features [S28, S53]. | One pure-Rust TLS stack on all three platforms (A8). | U (features: B) |
| C9 | Configuration directory from `directories` 6.0.0, `ProjectDirs::from("", "", "planner")` [S54]. | It maps one call to the platform conventions below. | B |
| C10 | Windows ACL through `windows-sys` 0.101.0, Microsoft's raw Windows API bindings [S28, S59]. Unsupported and unvalidated (FR-CLI-007): `acl_windows.rs` stays in the code. | `windows-acl` 0.3.0 was last released on 2021-01-11 [S28]; the official bindings are maintained and expose the needed calls [S59]. | B (unsupported: U, 2026-12-04) |
| C11 | `planner auth login` runs the OAuth 2.0 code flow with PKCE of [security.md](security.md#cli-login) itself: a loopback listener on `std::net::TcpListener`, a stdin reader and a browser opener, with no new crate. PKCE uses `sha2` 0.11.3 and `base64` 0.23.1, and random values `rand` 0.10.5 `SysRng`, the operating system's source ([architecture.md](architecture.md#decisions) A20). | One invocation completes on whichever of hand-back and pasted code comes first (FR-AUTH-054); [below](#login). | U (flow: 2026-12-04); P (implementation; built-in RFC 3339 date parser, no new crate: U, 2026-12-04, [below](#credential-storage-and-refresh)) |
| C12 | Credential writes and refreshes are serialised across processes by an exclusive lock on `config.lock`, `std::fs::File::lock` [S138]. | Reuse detection revokes a token whose refresh credential is presented twice (FR-AUTH-053), so two CLI processes must never refresh with the same credential; [below](#credential-storage-and-refresh). | P |
| C13 | macOS (not implemented yet, backlog #240): credentials in the Keychain as one generic password through `security-framework` =3.7.0 [S143], target-specific dependency. | Like Claude Code (U, 2026-12-04). 3.7.0 is already in `Cargo.lock` through `reqwest`'s TLS stack, under `MIT OR Apache-2.0`, which O8 allows [S143]. | U (2026-12-04) |
| C15 | The CLI refuses by itself only the form of a command, never a value ([Local validation](#local-validation)). A kind, a state, a role, an id, a limit or an order outside those allowed is sent as given, and the server refuses it. `planner schema` and the help still list the allowed values, from `planner-api-types`. | FR-PLT-034: a value has the same refusal on every interface. The exit code is the same (2). It replaces the value enums that refused locally to save a round trip. | Coordinator, 2026-12-27 (OQ-234) |
| C14 | The authentication hint of a failure (`planner auth login` or `planner auth setup-token`) is written by the CLI into the problem's `detail`; the server returns only the code. | The CLI knows which credential it sent; the commands are CLI vocabulary that other WEB API clients do not have (FR-AUTH-024, FR-AUTH-063, FR-AUTH-068, FR-AUTH-069). | U (2026-12-04) |
| C16 | Every failure object on stderr carries `exit`, the process exit code; `status`, the HTTP status, only when a WEB API response caused the failure ([Failure object](#failure-object)). | FR-CLI-013. Reverses the 2026-12-04 decision that a local problem's `status` holds the exit code: agents confused the two meanings of `status`. | FR-CLI-013: U, 2026-12-08; member names: coordinator, 2026-12-08 |
| C17 | A tag argument takes a tag `id` or its written form and passes it to the server, which resolves it ([Tag arguments](#tag-arguments), [web-api.md](web-api.md#tag-designation)). | FR-CLI-014, FR-CLI-015, FR-TAG-021: the permission check must come before the resolution, which only the server can order. | Coordinator default, 2026-12-27 (OQ-236) |
| C18 | `--user` of `member add`, `set-role` and `remove` takes a user `id` or an `email` and passes it to the server, which resolves it ([User arguments](#user-arguments), [web-api.md](web-api.md#member-designation)). | FR-CLI-018…020; the permission check must precede the resolution (FR-CLI-018), which only the server can order. | Server-side: coordinator, 2026-12-08, reported as the user's decision |
| C19 | The top-level `--help`, and the help of `config set-server` and `auth login`, carry the fixed texts of [Help content](#help-content). | FR-CLI-016, FR-CLI-017. | P, 2026-12-08 |
| C20 | A usage failure names the most specific help, lists the valid names when a command group or subcommand does not exist, and corrects a positional argument given as an option ([Usage failures](#usage-failures)). | NFR-USE-003. | P, 2026-12-08 (positional clause: P, 2026-12-09) |
| C21 | Each command's `codes` in `planner schema` is its exact list, computed from its own codes and its traits; the document has no class-wide code lists ([Command codes](#command-codes)). | FR-CLI-010, FR-CLI-011 as amended on 2026-12-09 forbid listing a class's whole set in place of a command's codes. | P, 2026-12-09 |
| C23 | `wi assign <ID> --user <USER>` and `wi unassign <ID>` send the Work Item `PATCH` with `assignee` only; `wi create --assignee <USER>`; the assignee filter options of `wi list`, `board show` and `board cards` ([Filter options](#filter-options)). Each `<USER>` takes a user `id` or an `email`, passed to the server, which resolves it ([Assignee arguments](#assignee-arguments), [web-api.md](web-api.md#work-item-assignee)). | FR-WI-028, FR-WI-038, FR-VIEW-040, FR-CLI-001, FR-CLI-018…020. Verbs named after the functional operations, as `sprint assign` and `tag`/`untag`, so an agent finds them in `planner schema wi`; `--user` is the option that designates a user by `id` or `email` in the membership verbs (C18); `--assignee` is the API field's name ([Field names in refusals](#field-names-in-refusals)). No `--assignee` on `wi update`: one way to assign. Server-side resolution as C18: the permission check precedes it (FR-WI-032), and the filter may name a user who is no longer a member (FR-VIEW-040). | P, rmp #217 |
| C24 | `wi list`, `board show` and `board cards` take one repeatable option per filter key: `--<field>`, `--not-<field>`, `--or-<field>`, `--search` ([Filter options](#filter-options)). | FR-CLI-001, FR-VIEW-035…046. One option per key maps each refusal's `field` (`not[tag]`) to one option, and `planner schema` describes each with its operators and special values; operators as option prefixes need no quoting in a shell, unlike `!=` or `\|\|` inside a value. | P, rmp #223 |
| C25 | `board wip-limit <BOARD> --column <ID> (--limit <N> \| --clear)` sends `PATCH …/columns/{column_id}`; `board reorder … --wi <ID> --place start\|end` sends the reorder to an end; `wi create --tag <TAG>` (repeatable) sends `tags` ([Command map](#command-map)). | FR-KBN-036, FR-KBN-043, FR-WI-039, FR-CLI-005. Verb named after the functional term; `--place` is the API member's name (W23), as `board move --place`; `--tag` as `wi tag --tag` (C17). | P, rmp #223 |
| C22 | A server certificate the CLI cannot verify is a local `NETWORK` failure, exit 7, no `status`, whose `detail` names `planner --help` ([Server certificate failures](#server-certificate-failures)); detected by type on the error chain, with `rustls` =0.23.49 as a direct dependency of `planner-cli`, `default-features = false`. | FR-CLI-021. A type check is a contract of the TLS crate; the error's text is not. `rustls` 0.23.49 is already in `Cargo.lock` through `reqwest` ([S150]), so the type is the one `reqwest` returns (`Cargo.lock`). | Code and exit: coordinator, 2026-12-09. Detection: P, 2026-12-09 |
| C26 | On macOS only, `rustls-native-certs` =0.8.5 is a direct, target-specific dependency of `planner-cli`; it reads `SSL_CERT_FILE` and `SSL_CERT_DIR` ([Configuration and credentials](#configuration-and-credentials), Server certificate). | FR-CLI-023. It is the crate that reads the variables on Linux, through `rustls-platform-verifier` [S150], so both systems read them by the same rules; it was already in `Cargo.lock`. | Behaviour: U, 2026-12-27. Crate: rmp #239 |
| C27 | `wi bulk-edit` sends `POST …/workitems/bulk` ([Bulk commands](#bulk-commands)). Its options are those of `wi update`, with `--state`, `--assignee`, `--add-tag` and `--remove-tag`; `sprint` and `release` `assign` and `unassign` are its short forms. | FR-VIEW-104, FR-CLI-024…026. One name per change as in `wi update`, so an agent that knows one knows the other. | P, rmp #298 (the command: U, 2026-12-28, OQ-239) |
| C28 | `board update` takes `--base <JSON>`, the member `base` of the board as last read ([web-api.md](web-api.md#decisions) W26), sent as given: its JSON, or its text when it is no JSON, which the server refuses. clap does not require it. | FR-KBN-083. That it is required is a rule of the business layer, so the server refuses its absence (FR-PLT-034, C15). | P, rmp #299 (`base` mandatory: coordinator default, OQ-242) |
| C29 | `board add-column <BOARD> --column-tag <TAG>`, `board remove-column <BOARD> --column <ID>`, `board move-column <BOARD> --column <ID> --anchor <ID> --place before\|after`; each prints the board, asks for no confirmation and takes no `--base`. | FR-KBN-070, FR-KBN-084. `--column-tag` as in `board create`, `--column` as in `board wip-limit`, `--anchor` and `--place` as in `board move`. | P, rmp #299 (the operations: U, 2026-12-28, OQ-239; no confirmation: coordinator default, OQ-243) |
| C30 | The start of a command that connects over TLS costs no more than about the CPU of `curl`: AWS-LC is built without CPU jitter entropy ([security.md](security.md#random-source-of-tls) SE18). The system's root certificates are still read and parsed at each start. | Every command is a new process, so an agent pays the start each time. The jitter measurement was 86 % of the CPU samples of a command on macOS; without it, a command fell from 62.5 ms to 4.8 ms of CPU on a Raspberry Pi 5 (`curl`: 13.1 ms), from 28.0 ms to 3.1 ms on an aarch64 Linux virtual machine and from 25.9 ms to 4.2 ms on macOS [S178]. Reading the Linux system store costs 1.3 ms more than one root file, because the bundle and the directory are both read; reading only the bundle would stop trusting a root present only in the directory, so it is rejected. | P, rmp #305 |
| C31 | `sprint list` and `release list` take `--state <STATE>` and `--search <TEXT>` ([Sprint and Release list options](#sprint-and-release-list-options)). | FR-CLI-027. The names of `wi list`, so an agent that knows one knows the others. | Coordinator default, OQ-271 |
| C32 | `tag list` takes `--type <TYPE>` and `--search <TEXT>`, and `member list` `--role <ROLE>` and `--search <TEXT>` ([Tag and member list options](#tag-and-member-list-options)). | FR-CLI-028. As C31. `member search` stays apart: it finds whom to add, among every active user. | Coordinator default, OQ-281 |
| C33 | `audit list` takes `--action <ACTION>`, `--from <DATE>`, `--to <DATE>` and `--search <TEXT>` ([Audit list options](#audit-list-options)). | FR-CLI-029. As C31; `--from` and `--to` are the keys of the filter. No other command had a range of dates whose names it could follow. | P (the dates: U, 2026-12-30) |
| C34 | `project list` and `board list` take `--search <TEXT>` ([Project and board list options](#project-and-board-list-options)). | FR-CLI-030. As C31. | P |

## Command map

Each project-scoped command takes `--project <name>`. The set equals FR-CLI-005 minus FR-CLI-006. (Command and option names: B, under C2.)

| Noun | Verbs | API resource |
|------|-------|--------------|
| `project` | `list`, `show`, `update` (`--desc`) | `/projects`, `/projects/{p}` |
| `member` | `list` (`--role`, `--search`, C32; every role; items `{"user": {"id", "display"}, "email", "role"}`, FR-ACC-027), `search` (`--q`; prints `{"items", "more"}`), `add`, `set-role`, `remove` (`--user <USER>`: user `id` or `email`, C18) | `/projects/{p}/members`, `/projects/{p}/user-search` (FR-ACC-019, FR-ACC-020) |
| `wi` | `list` (the [filter options](#filter-options), C24, FR-VIEW-035…046), `show`, `create` (`--assignee <USER>`, C23, FR-WI-038; `--tag <TAG>` repeatable, C25, FR-WI-039), `update` (no `--kind`: the kind never changes, FR-WI-010; no `--assignee`, C23), `bulk-edit` (C27, [Bulk commands](#bulk-commands)), `delete`, `close`, `reopen`, `tag`, `untag` (`--tag <TAG>`, C17), `block`, `unblock`, `assign <id> --user <USER>`, `unassign <id>` (C23; print the Work Item, FR-WI-028) | `/projects/{p}/workitems…` |
| `comment` | `list` (`--wi`), `show`, `add`, `edit <id>` (`--text` or `--text-file`, one required; no `--kind`: a comment's type is fixed at creation, user decision 2026-12-04), `delete` | `…/comments` |
| `tag` | `list` (`--type`, `--search`, C32), `show <TAG>`, `create`, `update <TAG>`, `delete <TAG>` (C17) | `/projects/{p}/tags` |
| `sprint` | `list` (`--state`, `--search`, C31), `show`, `create`, `update`, `delete`, `activate`, `close`, `assign <id> --wi <ID>…`, `unassign <id> --wi <ID>…` (`--wi` repeatable, at least one; sent as `wiids` in the given order, repeats included, so the server refuses them; [Bulk commands](#bulk-commands)) | `/projects/{p}/sprints`, `…/sprints/{id}/assign`, `…/unassign` ([bulk edit](web-api.md#bulk-edit)) |
| `release` | `list` (`--state`, `--search`, C31), `show`, `create`, `update` (no `--releaseddt`: only `release` sets it, FR-REL-013, FR-REL-014, FR-REL-019), `delete`, `release`, `assign <id> --wi <ID>…`, `unassign <id> --wi <ID>…` (as for `sprint`) | `/projects/{p}/releases`, `…/releases/{id}/assign`, `…/unassign` |
| `board` | `list`, `show` (the [filter options](#filter-options) without `--state`; columns with `count`, `wip_limit`, `wip_exceeded`), `cards` (`--column`, the filter options without `--state`, `--limit`, `--offset`; C24, FR-KBN-034), `wip-limit <BOARD> --column <ID> (--limit <N> \| --clear)` (C25, FR-KBN-036; prints the board as `board list` gives it), `create`, `update` (`--base <JSON>`, C28; `--name`; `--column-tag <TAG>`, repeatable, C17, or `--clear-column-tags`), `add-column`, `remove-column`, `move-column` (C29), `delete`, `move <id> --wi --to [--from] [--anchor <wiid> --place before\|after]` (`--from` optional: without it the server uses the card's column, FR-KBN-029, and refuses an ambiguous one, FR-KBN-030; positioned move, FR-KBN-026; `--anchor` and `--place` both or neither; neither: bottom of the column, FR-KBN-021; prints the moved Work Item, FR-KBN-028), `reorder` (`--column`, `--wi` repeatable; or one `--wi` with `--place start\|end`, C25, FR-KBN-043) | `/projects/{p}/boards…` ([board column pages](web-api.md#board-column-pages)) |
| `gantt` | `show` (`--sprint`, `--release`) | `/projects/{p}/gantt` |
| `audit` | `list` | `/projects/{p}/audit` |
| `user` | `show <USER>` (`id` and `display`; never the IdP subject, FR-IDN-027), `photo <USER>` (`--out <path>`: writes the WebP file and prints `{"path": …}`) | `/users/{id}`, `/users/{id}/photo` (FR-AUTH-027) (B) |
| `auth` | `login [--code <code#state>]`, `setup-token`, `logout`, `status` ([below](#login)) | `/oauth/authorize` (browser), `/api/v1/oauth/token`, `/api/v1/me`, `/api/v1/me/token` |
| `schema` | (none); optional `<group> [<subcommand>]` ([Help and schema](#help-and-schema)) | local |
| `device-id` | `show` | local: prints the device's `DEVICE-ID`, the one the consent page shows for `planner auth login` (FR-AUTH-032) |
| `config` | `set-server` | local. `set-token` is removed: the CLI accepts no credential entered by hand (FR-AUTH-045). |

Absent by FR-CLI-006: token list, revocation of any token but the CLI's own (`auth logout`), credential entry by hand, project create/delete, user (de)activation, administrator status, profile edits, central audit log. Membership search is present (FR-CLI-006 as amended, FR-ACC-019).

Users are designated by the user `id` in output and in every argument, except `--user` of the three membership verbs (C18) and the assignee arguments (C23, C24) (FR-IDN-026).

Every command that returns a paged list, present or future, accepts `--limit <N>` and `--offset <N>` (FR-CLI-022; U, 2026-12-27) and, except `board cards`, `--order`, and returns the API's `{"items", "total", "limit", "offset"}` unchanged ([web-api.md](web-api.md#pagination)). An omitted option is not sent, so the defaults are the server's: `limit` 100, or 50 for `board cards`, and `offset` 0. `--after` does not exist: it is an unknown option, `USAGE`, exit 2. An `--offset` at or beyond `total` prints an empty `items` and exits 0. (Names: P, rmp #232)

## Help and schema

- `--help` on any command: text, one line of purpose, then arguments with types and defaults. No examples longer than one line. Fixed additions: [Help content](#help-content).
- `planner schema [<group> [<subcommand>]]` (FR-CLI-009…012; P, 2026-12-08). A command group is a visible subcommand of `planner` (clap's `help` excluded); a subcommand is a visible subcommand of the group. `schema` is a group with no subcommand: `planner schema schema` selects the command `["schema"]`. A group that does not exist, or a subcommand that does not exist in the group given (a group with none included): `USAGE`, exit 2, no output on stdout, `detail` per [Usage failures](#usage-failures), listing the valid groups or the valid subcommands of that group. With a group or a command selected, the document keeps its members and their form, reduced as follows:

  | Member | Kept |
  |--------|------|
  | `name`, `version`, `exit_codes` | Whole |
  | `commands` | The selected commands only: every command of the group, or the one command |
  | `api_codes`, `token_codes`, `local_codes` | Filtered by meaning, per catalogue, not by code string: an entry is kept only when a selected command can produce that catalogue's meaning of the code ([Command codes](#command-codes), Meanings), plus the `refused_codes` of the selected commands. A code with several meanings can therefore keep one entry and lose another; for example the local `NOT_FOUND` stays only when a selected command has a tag argument. (FR-CLI-010, FR-CLI-011; P, 2026-12-09) |
  | `field_codes` | The entries whose code is in the `field_codes` of a selected command; absent when none |
  | `shapes` | The `output` shapes of the selected commands and every shape they name, transitively |
  | `conventions` | `invocation`, `stdout`, `stderr`, `codes`: always (its text: a command's `codes` lists every code it can produce, and the catalogues give each code's meaning, status and exit code). `groups`: a selected command has a non-empty `groups`. `pagination`: a selected command outputs a `Page<…>` or takes `--offset`. `patch`: a selected command is an `update` verb or `wi bulk-edit`. `bulk`: a selected command is a [bulk command](#bulk-commands). `text_files`: a selected command takes a `--<field>-file` argument. `dates`: a selected command takes an argument of format `DATE`, `DATETIME` or `DATETIME_MS`, or a kept shape has a `date` or `datetime` member. `users`: a selected command takes `--user` or an assignee option, or a kept shape names `User`. `tags`: a selected command takes a tag argument (C17). `filter`: a selected command takes a filter option (C24). `credentials`: a selected command has scope `api` |

  Without arguments the whole document is printed, as before.
- Conventions changed on 2026-12-08 (P): `stderr` states the [Failure object](#failure-object) (`exit` always, `status` only from a WEB API response); `users` states that `--user` of `member add`, `set-role` and `remove` takes an `id` or an `email`; new `tags`: a tag argument takes the tag `id` (digits only) or its written form, `name` or `name::value`, exact, resolved by the server (C17). Tag arguments have the type `TAG` in `planner schema`.
- Own codes added on 2026-12-08 (P): `user photo` declares `IDN_NO_PHOTO`; `member add`, `member set-role` and `member remove` declare `ACC_USER_AMBIGUOUS`; `local_codes` gains `NOT_FOUND` (exit 5), which every command with a tag filter option lists (trait `tag`, [Command codes](#command-codes)). `api_codes` gives `CLS_OPEN_CHILDREN` the requirement BR-CLS-001 and `CLS_BLOCKED_BY_OPEN_ISSUE` BR-CLS-002, as the server sends ([web-api.md](web-api.md#business-rule-codes)).
- `planner schema` prints one JSON document: for each command, its path (`["wi","create"]`), purpose, arguments (name, type, required, default, allowed values, repeatable), the output shape, and the problem `code` values it can return ([web-api.md](web-api.md#business-rule-codes)). It needs no server and no credentials. It is generated from the clap definition [S32] plus a static table of codes, so it cannot drift from the parser. (Generation method: B.)
- Per-verb codes and shapes added by rmp #206 (P): `wi list` lists `VALIDATION_FAILED` with the field code `MALFORMED` for its filters; `board move` declares `KBN_SOURCE_AMBIGUOUS` and `KBN_CARD_NOT_ON_BOARD` besides its closing-rule codes, output shape `WorkItemDetail` instead of `{}`; `audit list` keeps `Page<AuditEntry>`, whose shape gains `changes`; `board list` keeps `Page<Board>`, whose `BoardColumn` shape carries the whole `Tag` (W13). The value name `DATETIME_MS` of `wi create` and `wi update --starteddt` has the format `YYYY-MM-DDTHH:MM:SS[.sss]Z` in `planner schema` (`format_of`), a hint: the value is sent as given, and every value that the WEB API accepts is accepted (FR-WI-012); `DATETIME` keeps `YYYY-MM-DDTHH:MM:SSZ`.
- Code catalogues of `planner schema` (U, 2026-12-04): `api_codes` (server problem codes); `token_codes`, separate, one entry per token-endpoint refusal of [web-api.md](web-api.md#token-endpoint) with `code`, `error`, `status` 400, `exit` (3 for `invalid_grant` and `invalid_client`, 2 for `invalid_request`), `requirement` and `meaning`; `local_codes`. The refusals any command using the stored `login` token can meet on a refresh (`REFRESH_INVALID`, `REFRESH_REUSED`, `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH`) come from the trait `api` ([Command codes](#command-codes)); the document has no `common_codes` member (C21). Of the login-only local codes (`LOGIN_*`), `auth login` declares all seven, `auth setup-token` all but `LOGIN_SUPERSEDED` and `LOGIN_NOT_PENDING`; both also declare the code-exchange refusals (`INVALID_REQUEST`, `AUTH_CLIENT_INVALID`, `AUTH_CODE_INVALID`, `AUTH_CODE_EXPIRED`, `AUTH_PKCE_MISMATCH`, `IDN_DEACTIVATED`).
- Codes and conventions added by rmp #217 (P): `wi assign` declares `WI_ASSIGNEE_INELIGIBLE` and `ACC_USER_AMBIGUOUS` as own codes, with the traits `api`, `project`, `body`, `write` (`NOT_FOUND` from `project` covers the Work Item and the user, FR-WI-031, FR-CLI-019); `wi unassign` has no own code; `wi create` adds `WI_ASSIGNEE_INELIGIBLE` and `ACC_USER_AMBIGUOUS`; `wi list`, `board show` and `board cards` add `ACC_USER_AMBIGUOUS`. The field code `MALFORMED` covers an empty `assignee`, refused by the server. Convention `users` states that `--user` of the membership verbs and of `wi assign`, and `--assignee`, take an `id` or an `email`. Shapes: `WorkItem` gains `assignee` (`User` or `null`), which `WorkItemDetail` and `Card` carry; `Member` gains `email` (string or `null`).
- Codes and shapes added by rmp #223 (P): `wi list`, `board show` and `board cards` declare `VALIDATION_FAILED` with the field codes `OPERATOR_NOT_ALLOWED`, `MALFORMED`, `SINGLE_VALUE` and `LIMIT_EXCEEDED` (reachable through special values, repeated single-valued options and the limits; `UNKNOWN_FIELD` is not, since the CLI sends only known keys and `--state` only on `wi list`) and keep `ACC_USER_AMBIGUOUS`; their `NOT_FOUND` (trait `project`) also covers a filter value of no entity (FR-VIEW-045), and the tag filter options add the trait `tag`. `board wip-limit` declares `VALIDATION_FAILED` with `NOT_SETTABLE` (`open`, `closed`), `MALFORMED` and `OUT_OF_RANGE`, traits `api`, `project`, `body`, `write`. `board reorder` with `--place` keeps the field code `NOT_IN_COLUMN`. The `NOT_FOUND` of a command with a tag argument (trait `project`) also covers a tag that does not exist (FR-TAG-021, FR-WI-039). Shapes: `BoardColumn` gains `wip_limit` (integer or `null`) and `wip_exceeded`; the board read's column gains `count`.
- Codes and shapes added by rmp #291 (P): `wi tag` has the output shape `TagApplication`: every member of `WorkItemDetail`, whose `tags` are those after the operation, and `replaced_tags`, the tags removed because they have the name of the one applied (FR-CLI-024). `wi create` and `tag update` declare `TAG_NAME_CONFLICT`, whose entry in `api_codes` tells its two requirements apart: FR-TAG-017 with `conflicting_tags`, FR-TAG-018 with `conflicting_items`. The help of `wi tag`, `wi create`, `tag update` and `board move` states that a Work Item has at most one tag of each name.
- Codes and shapes added by rmp #295 (P), for values that the CLI now sends as given: `VALIDATION_FAILED` with `MALFORMED` on `wi assign`, `comment add`, `gantt show`, `member remove`, `board reorder`; with `REQUIRED` and `MALFORMED` on `member add`, `member set-role`, `board move`.
- Codes and shapes added by rmp #298 (P): the five [bulk commands](#bulk-commands) have the output shape `BulkResult`, with `ReplacedTags` and `BulkRefusal`; `VALIDATION_FAILED` with `MALFORMED`, `REPEATED` and `LIMIT_EXCEEDED`, and `WORK_ITEMS_REFUSED`; and the member `refused_codes`, the codes that an entry of `refused` can have, described in `api_codes`. `wi bulk-edit` also declares `REQUIRED`, `REFERENCE_NOT_FOUND`, `WI_ASSIGNEE_INELIGIBLE`, `ACC_USER_AMBIGUOUS` and `TAG_NAME_CONFLICT`.
- Codes added by rmp #301 (P): `OUT_OF_RANGE` on every command that sends a date: `wi create`, `wi update`, `sprint create`, `sprint update`, `release create`, `release update`, `release release`; its entry of `errors` has `accepted`, the first and the last date accepted (FR-PLT-037).
- Codes and shapes added by rmp #299 (P): `Board` and `BoardView` have `base`, of the shape `BoardBase`. `board update` declares `KBN_BOARD_CHANGED`. `board add-column`: `KBN_DUPLICATE_COLUMN`, `KBN_TOO_MANY_COLUMNS`, `REFERENCE_NOT_FOUND`, `ID_SPACE_EXHAUSTED`, `VALIDATION_FAILED` with `REQUIRED`. `board remove-column`: `KBN_POSITION_EXHAUSTED`, `VALIDATION_FAILED` with `NOT_SETTABLE`. `board move-column`: `VALIDATION_FAILED` with `REQUIRED`, `MALFORMED` and `NOT_SETTABLE`.
- Pagination in `planner schema` (P, rmp #232): one shape `Page<T>` for every list, `{"items": "[T]", "total": "integer", "limit": "integer", "offset": "integer"}`, the project listing and a board column's `cards` included. The convention `pagination` states: `total` counts every element of the list under its filter; the number of pages is `total` / `limit` rounded up; for the next page pass `--offset` = `offset` + `limit` while that is below `total`; an `--offset` at or beyond `total` gives no items and is not an error; `--limit` is 1 to 1000, default 100, or 50 for `board cards`; an element created or deleted between two calls can appear twice or not at all. `board show` prints the first 50 cards of each column; `board cards --column <ID> --offset 50` prints the following ones. Every list command declares the field codes of the trait `paged`, and `BOARD_CURSOR_STALE` leaves `api_codes`.
- Help content and usage failures: [below](#help-content).

### Command codes

C21, FR-CLI-010, FR-CLI-011. Each command entry of `planner schema` carries `codes`, every problem `code` the command can produce, and `field_codes`, every `errors[].code` its `VALIDATION_FAILED` can carry; each list holds a code once, in code order. A code with several meanings is listed once in `codes`; each catalogue describes its own meaning ([Meanings](#meanings)). The command entry no longer carries `common_codes`, and the document has no `common_codes` member. (P, 2026-12-09)

`codes` = the command's own codes (its `Meta`: the business codes of its operation, `VALIDATION_FAILED` and its field codes when it sends fields the server validates, and any other code specific to it) ∪ the codes of each trait it has:

| Trait | Commands | `codes` added | `field_codes` added |
|-------|----------|---------------|---------------------|
| every command | all | `USAGE` | — |
| `config` | all except `schema` | `CONFIG_UNREADABLE`, `CONFIG_PERMISSIONS`, `IO_ERROR` | — |
| `api` | every command that sends an `/api/v1` request, except those of `auth` | local `SERVER_URL_MISSING`, `INSECURE_URL`, `NETWORK`, `TOKEN_MISSING`, `TOKEN_INVALID`, `DEVICE_ID_MISSING`, `DEVICE_ID_INVALID`; refresh (token endpoint) `REFRESH_INVALID`, `REFRESH_REUSED`, `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH`; server `INVALID_REQUEST`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH`, `HTTPS_REQUIRED`, `FORBIDDEN`, `RATE_LIMITED`, `PROCESSING_TIMEOUT`, `POOL_EXHAUSTED`, `INTERNAL`. `TOKEN_INVALID` thus has a local and a server meaning, `TOKEN_REVOKED` and `DEVICE_MISMATCH` a server and a token-endpoint meaning. The token endpoint's `INVALID_REQUEST` is not added: a refresh, built by the CLI, never meets it; only `auth login` and `auth setup-token` declare it | — |
| `project` | takes `--project` | `NOT_FOUND` | — |
| `body` | sends a request with a body | `PAYLOAD_TOO_LARGE`, `REQUEST_TIMEOUT` | — |
| `write` | sends a request other than `GET` | `RETRY_EXHAUSTED` | — |
| `paged` | takes `--limit`, `--offset` or `--order` | `VALIDATION_FAILED` | `MALFORMED`, `OUT_OF_RANGE` |
| `tag` | has a tag filter option (C24) | `NOT_FOUND` (local): an `id` of no tag ([Tag arguments](#tag-arguments)) | — |

- The traits of a command are derived from its clap definition (`--project`, paging and tag arguments) and from its `Meta` (`api`, `body`, `write`), so they cannot drift from the parser; a test checks every command's traits against the requests it sends.
- The commands of `auth` declare their complete lists as own codes: their credential handling differs ([Login](#login)); for example `auth status` turns credential refusals into its exit-0 output.
- `schema` lists `USAGE` only; `device-id show` `USAGE` and the `config` codes; `config set-server` also `INSECURE_URL`.
- The document-level catalogues of the whole document hold every code that at least one command can produce, and no other: `field_codes` has no `NOT_A_PERMUTATION`, which no command can produce (`board create` and `board update` send a tag list whose repeats the server refuses as `KBN_DUPLICATE_COLUMN` before it orders the columns, so the order is always a permutation). A filtered document holds those of its commands ([above](#help-and-schema)). (P, 2026-12-09)
- `planner --version` prints `{"version": "<semver>"}` on stdout and exits 0: every output of the CLI is JSON (C4). `--help` alone stays text. (U, 2026-12-04, rmp #133)

### Local validation

C15, FR-PLT-034, FR-CLI-011. (Coordinator, 2026-12-27; the combinations of options: P, 2026-12-27)

| Refused by the CLI: `USAGE`, exit 2, no request | Sent as given and refused by the server |
|-------------------------------------------------|----------------------------------------|
| An unknown command or option; a missing required argument | An id that is not a number or does not fit its type |
| An option given twice when it is not repeatable | `--limit`, `--offset`, `--order` outside what is allowed |
| Options that no request can carry together: `board wip-limit --limit` with `--clear`; `--<field>` with `--clear-<field>`; `--desc` with `--desc-file`, and the same for the text of a comment | A kind, a state or a role that does not exist |
| A value that leaves no address to send to: an empty path segment, or `.` and `..`, which a URL drops with the segment before, so that the request would go to another resource | A WIP limit out of range; a `starteddt` of another form |
| | An empty user or assignee in a body or a query |
| | `--anchor` without `--place`, and the reverse; `board reorder --place` with several `--wi`; `--no-assignee` with another assignee option |

- Values in an address: in a path, every byte of a value outside the RFC 3986 unreserved set (`A–Z a–z 0–9 - . _ ~`) is percent-encoded, in every command; in a query, the value is form-encoded. None is removed or changed, a tab and a line break included, which `url` leaves out when it adds a path segment. (P, rmp #302)
- A number of a body is a JSON number when that number has the same text, else a JSON string: `007` is sent as `"007"`, so that a refusal names what was given. (P, rmp #302)
- A value that is not a number, for a member that takes one, is sent as a JSON string, so that the server refuses it as it refuses any other value of that field ([web-api.md](web-api.md#field-numbers)).
- The help and `planner schema` list the allowed values and the limits, from `planner_api_types::limits`: the source writes `{name}` and `planner-cli/src/limits.rs` fills it. clap does not enforce them.
- The CLI's own settings are no value of an operation, and it still checks them: the server URL, `PLANNER_TOKEN`, `PLANNER_DEVICE_ID`, and the pasted code of a login.
- One exception, stated by FR-VIEW-040 and kept by FR-PLT-035 (U, 2026-12-28, OQ-239.5): a tag `id` in a tag filter option ([Tag arguments](#tag-arguments)).

A command's `codes` and `field_codes` list a server refusal exactly when some value that the command sends can meet it, so the field refusals above are listed.

The same rule governs what the `field_codes` catalogue and the conventions document: the CLI documents no field-error meaning that no command can produce. Removed from the CLI's documents, kept in [web-api.md](web-api.md#field-error-codes) for the server: the `NOT_SETTABLE` meaning on `releaseddt` (no command sends it on a Release create or update, [Command map](#command-map) `release update`); `NOT_SETTABLE` itself is documented for `board wip-limit` (field `wip_limit`) and for `board remove-column` and `board move-column` (field `column`); the `REQUIRED` meaning on `wiids` (`--wi` of `sprint`/`release` `assign`/`unassign` requires at least one value); `NOT_A_PERMUTATION` ([above](#command-codes)). (Coordinator, 2026-12-09; the `errors[]` member `value`, withdrawn then because only the `kind` refusal carried it, is documented again since rmp #223: the filter's `MALFORMED` and `OPERATOR_NOT_ALLOWED` entries carry it, and the CLI can send such values, P)

### Meanings

FR-CLI-011 (P, 2026-12-09). A command's codes are assembled per meaning, each with the catalogue that describes it: an own code is the token endpoint's for the commands of `auth`, otherwise the server's, otherwise local (`config set-server` `INSECURE_URL`); the codes of the traits `every command`, `config` and `tag` are local; those of `project`, `body` and `write` are server problems; those of `api` take each meaning the [api row](#command-codes) gives. `codes` lists each code once; a catalogue entry is kept in a filtered document only for a meaning so produced ([Help and schema](#help-and-schema)).

### Field names in refusals

The `field` of an `errors` entry, and the members of the other refusals, are the WEB API's names ([web-api.md](web-api.md#errors)); the CLI passes them through unchanged ([Output](#output)) and never renames them to option names. Where an option's name differs from the API field it sends, the option's `--help` line states the field name, so an agent can map a refusal back to its argument. (P, 2026-12-09)

| Option | API field |
|--------|-----------|
| `board move --wi`, `board reorder --wi` | `wiid` |
| `wi bulk-edit`, `sprint assign`, `sprint unassign`, `release assign`, `release unassign` `--wi` | `wiids` |
| `wi bulk-edit --add-tag`, `--remove-tag` | `add_tags`, `remove_tags` |
| `board create`, `board update`, `board add-column` `--column-tag` | `tags` |
| `board update --base` | `base`, `base.name`, `base.tags` |
| `wi assign --user` | `assignee` |
| `--no-assignee` (`wi list`, `board show`, `board cards`) | `assignee` (sends `None`) |
| `--not-<field>`, `--or-<field>` (C24) | `not[<field>]`, `or[<field>]` |
| `wi create --tag` | `tags` |
| `board wip-limit --limit`, `--clear` | `wip_limit` (`--clear` sends `null`) |
| `--<field>-file` (`--desc-file`, `--text-file`) | `<field>` |

Every other option that sends a body member or a query parameter has the API field's name (`--parent` → `parent`, `--title` → `title`, `--from` → `from`, …).

## Output

| Stream | Content | By |
|--------|---------|----|
| stdout | On success, exactly one JSON value: the API response body, unchanged; on a 204 with no body ([web-api.md](web-api.md#decisions) W8), `{}`. | U (stream: B; 204: U, 2026-12-02) |
| stderr | On failure, exactly one JSON object, the [failure object](#failure-object): the problem details from the server, unchanged except the `detail` of an authentication failure ([Authentication hints](#authentication-hints)) of FR-CLI-019 ([User arguments](#user-arguments), [Assignee arguments](#assignee-arguments)), of FR-CLI-015 ([Tag arguments](#tag-arguments)) or of `--base` ([below](#failure-object)), with `status` and `exit` set; a [synthesized problem](#non-problem-failure-responses) when a failure response's body is not one; or, for a local failure, a local problem. One exception: `auth login` and `auth setup-token` first write one line `{"event": "login_url", "url": …, "browser_opened": true\|false}` ([Login](#login)), before their result or failure; a failure then adds its problem as a second line. | U (stream: B; `login_url` line: U, 2026-12-04) |

A reader that closes the stdout pipe (`planner … | head -1`) is not a failure: the rest of the output is dropped, nothing is written to stderr, and the process exits with the command's own exit code (U, 2026-12-04).

### Failure object

C16, FR-CLI-013. `exit` (integer) is the process exit code ([Exit codes](#exit-codes)) and is always present. `status` (integer) is the HTTP status of the WEB API response that caused the failure, and is present only then. (FR-CLI-013: U, 2026-12-08; names: coordinator, 2026-12-08)

| Failure | Members |
|---------|---------|
| Response whose body is a JSON object (a problem) | The body's members, in their order; `detail` replaced only as [Authentication hints](#authentication-hints), [User arguments](#user-arguments), [Assignee arguments](#assignee-arguments), [Tag arguments](#tag-arguments) and [Bulk commands](#bulk-commands) state, and for `--base` below; `status` set to the response's HTTP status; `exit` appended |
| A bulk command that refused a Work Item | `{"title", "detail", "code": "WORK_ITEMS_REFUSED", …every member of the body…, "exit": 9}`; no `status` ([Bulk commands](#bulk-commands)) |
| Token endpoint refusal | As [Token endpoint failures](#token-endpoint-failures), then `exit` |
| Response whose body is not a problem | As [Non-problem failure responses](#non-problem-failure-responses), then `exit` |
| Local failure: no WEB API response caused it (usage, configuration, connection failure or timeout, login steps, a tag filter option given the `id` of no tag) | Local problem `{"title", "detail", "code", "exit"}`, in this order; no `status` |

`--base` of `board update`: the 409 of FR-KBN-068 and the 400 whose `errors` cite FR-KBN-083 keep their `detail`, to which the CLI appends the command that reads the board, `planner board show <ID> --project <P>`. A rewrite matches the `requirement` of the problem or of one of its `errors`. (P, rmp #299)

Reversed: the decision of 2026-12-04 (U, rmp #133) that a local problem carries `status` holding the exit code. Why: agents read `status` as an HTTP status, and its two meanings confused them; FR-CLI-013 now forbids an HTTP status without a WEB API response. Rejected: keeping `status` as the exit code for local failures (two meanings of one member); an HTTP-like status for local failures (it reports a response that never happened).

| Local `code` | Exit | By |
|--------------|------|----|
| `USAGE` | 2 | B |
| `INSECURE_URL` | 2 | B |
| `TOKEN_MISSING` | 3 | U (2026-12-04, rmp #132); `detail` names `planner auth login` (FR-AUTH-063) |
| `TOKEN_INVALID` | 3 | U (2026-12-04): `PLANNER_TOKEN` is not `plnr_st_` followed by exactly 43 characters of `[A-Za-z0-9_-]` (FR-AUTH-045) |
| `DEVICE_ID_MISSING` | 8 | U (2026-12-04): `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` |
| `DEVICE_ID_INVALID` | 8 | U (2026-12-04): `PLANNER_DEVICE_ID` does not match `[A-Za-z0-9]{24}` (FR-AUTH-013). `detail`: `PLANNER_DEVICE_ID does not match [A-Za-z0-9]{24}.`, a space, then the setup-token fix sentence of [Authentication hints](#authentication-hints) (P, 2026-12-09) |
| `LOGIN_REFUSED` | 3 | P: the user refused on the consent page (FR-AUTH-035) |
| `LOGIN_TIMEOUT` | 3 | P: 10 minutes passed (FR-AUTH-066) |
| `LOGIN_SUPERSEDED` | 3 | P: another `auth login` replaced the pending login while this one waited |
| `LOGIN_REQUEST_INVALID` | 2 | P: the server answered the authorization request with an `error` other than `access_denied` |
| `LOGIN_CODE_MALFORMED` | 2 | P: a pasted or `--code` value that is not `<code>#<state>` |
| `LOGIN_STATE_MISMATCH` | 2 | P: its `state` is not the pending login's (FR-AUTH-056) |
| `LOGIN_NOT_PENDING` | 2 | P: `--code` with no pending login, or one older than 10 minutes (FR-AUTH-055, FR-AUTH-066) |
| `NETWORK` | 7 | B; also a server certificate that cannot be verified ([Server certificate failures](#server-certificate-failures), FR-CLI-021) |
| `CONFIG_UNREADABLE` | 8 | B |
| `CONFIG_PERMISSIONS` | 8 | B |
| `IO_ERROR` | 8 | B |
| `SERVER_URL_MISSING` | 8 | U (2026-12-04, rmp #129) |
| `WORK_ITEMS_REFUSED` | 9 | P, rmp #298: a bulk command, not refused as a whole, refused at least one Work Item (FR-CLI-025) |
| `NOT_FOUND` | 5 | P, rmp #223: a tag filter option given the `id` of no tag of the project ([Tag arguments](#tag-arguments)) |

`TOKEN_MISSING`, `TOKEN_INVALID` and `NOT_FOUND` are also server codes ([web-api.md](web-api.md#status-mapping)); the CLI uses the same codes, and a local one carries no `status` (C16). When they occur: [Configuration and credentials](#configuration-and-credentials).

### Bulk commands

C27, FR-CLI-024…026. `wi bulk-edit`, `sprint assign`, `sprint unassign`, `release assign`, `release unassign`. (P, rmp #298)

```text
planner wi bulk-edit --project <P> --wi <ID>… [--state open|closed] [--assignee <USER>|--clear-assignee]
  [--add-tag <TAG>]… [--remove-tag <TAG>]… [--sprint <ID>|--clear-sprint]
  [--release <ID>|--clear-release] [--parent <ID>|--clear-parent]
```

| Outcome | Output | Exit |
|---------|--------|------|
| Every Work Item accepted, those left unchanged included | The body, a `BulkResult` ([web-api.md](web-api.md#bulk-edit)), on stdout | 0 |
| At least one refused (`outcome` `some` or `none`) | Nothing on stdout; on stderr `WORK_ITEMS_REFUSED` with every member of the body ([Failure object](#failure-object)). `detail` says whether some were accepted. On stderr because every exit code other than 0 has its one JSON object there | 9 |
| The whole operation refused: nothing changed | The problem, as any refusal | that of the refusal |
| A failure of the server in the middle | The problem, with `bulk_progress` | 7 |
| No answer, or a 200 whose body has no known `outcome` | `NETWORK`, `PROCESSING_TIMEOUT`, or the synthesized problem of a non-problem response that maps to exit 7; `detail` ends with "it is not known whether the changes were applied: read the Work Items before you run it again." (FR-CLI-025) | 7 |

The help of each states that Work Items are changed one by one, exit code 9, what refuses the whole operation, the limit, and that a change that sets what is already so is accepted (FR-CLI-026). Rejected: exit 0 with the refusals only in the output, which an agent can miss; exit 6, which means that nothing changed (OQ-240).

### Server certificate failures

C22, FR-CLI-021. (P, 2026-12-09)

| Aspect | Rule |
|--------|------|
| Detection | A request fails with a `reqwest::Error`. The CLI walks its `std::error::Error::source()` chain; at each error it checks `downcast_ref::<rustls::Error>()` and, for a `std::io::Error`, also `get_ref()` downcast to `rustls::Error`, because `io::Error::source()` returns the source of the wrapped error, not the wrapped error itself [S162]. A `rustls::Error::InvalidCertificate(_)` found anywhere in the chain is this failure. |
| Why that variant | `tokio-rustls` 0.26.6 wraps the handshake's `rustls::Error` in `io::Error::new(InvalidData, …)`; `rustls` 0.23.49 reports a rejected server certificate as `InvalidCertificate`, an untrusted root as `InvalidCertificate(CertificateError::UnknownIssuer)`, and `rustls-platform-verifier` 0.7.1 returns its verifier's errors as `InvalidCertificate` [S160]. `rustls::Error` is `#[non_exhaustive]` [S160]; every other variant stays an ordinary `NETWORK` failure. |
| Output | Local failure ([Failure object](#failure-object)): code `NETWORK`, exit 7, no `status`; `detail`: `The server certificate could not be verified; to trust a certificate issued by a private certificate authority, see Private CA in planner --help.` |
| Scope | Every request: `/api/v1`, the token endpoint (refresh, code exchange) and `auth logout`, whose result stays `{"revoked": false}` ([`auth logout`](#auth-logout)). |
| Rejected | Matching the error's text, which no crate documents as stable. |

### Token endpoint failures

A refusal of `POST /api/v1/oauth/token` is an RFC 6749 error body, not a problem ([web-api.md](web-api.md#token-endpoint), W9). The CLI writes on stderr a problem built from it with exactly the members `title` (the reason phrase of the HTTP status), `status` (the HTTP status), `detail`, `code` (the body's `code`, else its `error`), `requirement` (omitted when the body has none) and `exit` (C16); the body's `request_id` is not copied. `detail`: for `invalid_grant`, the hint of [Authentication hints](#authentication-hints); otherwise `error_description`, else `The token endpoint refused the request.` Exit: 3 for `invalid_grant` and `invalid_client`, 2 for `invalid_request` and `unsupported_grant_type`, otherwise from the HTTP status. A response that is neither a 200 token response nor a 4xx RFC 6749 body (403 `HTTPS_REQUIRED`, 429, 5xx) is printed as any API failure. (U, 2026-12-04)

### Authentication hints

C14. On every 401 whose body is a JSON object, whatever its `code`, on a refused refresh (`invalid_grant`), and on `TOKEN_MISSING`, the CLI replaces `detail` with one sentence naming the command to run, chosen by the credential it sent: the stored `login` token → `planner auth login` (FR-AUTH-063, FR-AUTH-069); `PLANNER_TOKEN` → `planner auth setup-token` (FR-AUTH-068, FR-AUTH-069). `TOKEN_MISSING`, raised with no credential, names `planner auth login`. One exception: a setup token refused with 401 `DEVICE_MISMATCH` (its `DEVICE-ID` is not the token's, FR-AUTH-011) gets two sentences, ``The setup token in PLANNER_TOKEN is bound to another DEVICE-ID than the one in PLANNER_DEVICE_ID. Set PLANNER_DEVICE_ID to the device_id that `planner auth setup-token` printed with this token, or run `planner auth setup-token` for a new token.``; the second is the setup-token fix sentence, which also ends the `DEVICE_ID_INVALID` detail ([Output](#failure-object)) (P, 2026-12-09). Every other member is unchanged. The CLI never starts a login on its own (FR-AUTH-063). (U, 2026-12-04)

### Non-problem failure responses

A non-2xx response whose body is not a problem object (for example an HTML page from a proxy) is replaced on stderr by a synthesized problem: `title` the reason phrase of the HTTP status, `status` the HTTP status, `detail`, `code` `NETWORK`, `exit` (C16); the exit code follows the HTTP status ([Exit codes](#exit-codes)). Rejected: a new `UPSTREAM_ERROR` code. (U, 2026-12-04, rmp #132)

Date-times are printed as the API returns them, in UTC with `Z` (FR-PLT-007): `starteddt`, `closeddt` and audit `createddt` with three fractional digits, every other date-time in whole seconds (W15, FR-PLT-009). Output is passed through unchanged, the new members included: the `changes` of audit entries, the `columns` of a board list, the `WorkItemDetail` of `board move`, the `BulkResult` of a bulk command, and, on stderr, the extension members of a refusal ([web-api.md](web-api.md#errors): `columns`, since 2026-12-08 `child_kind`, `allowed_parent_kinds`, `open_children`, `blocking_issues`, `matching_users`, and since 2026-12-09 `closed_sprint`, `released_release`, `assigned_items`, `current_role`, and, by rmp #217, `user_id` on `WI_ASSIGNEE_INELIGIBLE`) ([Output](#output)); also, by rmp #217, the `assignee` of every Work Item and the `email` of the member list. (P, rmp #206; 2026-12-08 and 2026-12-09 members: P)

## Exit codes

| Code | Meaning | From |
|------|---------|------|
| 0 | Success | 2xx |
| 2 | Usage: invalid arguments, or the server refused the input | parse error; server URL that does not parse; 400, 413, 422, any other 4xx |
| 3 | Authentication | 401; no token configured; token endpoint `invalid_grant` or `invalid_client`; login refused, timed out or superseded |
| 4 | Permission | 403 |
| 5 | Not found | 404 (`IDN_NO_PHOTO` included, FR-IDN-032); a tag filter option given the `id` of no tag, local |
| 6 | Business rule or conflict | 409 |
| 7 | Network or server | connection failure, timeout, 408, 429, 5xx (including 503), 1xx, 3xx, any other status |
| 8 | Local failure: configuration unreadable or invalid, no server URL configured, file permissions too open or not settable, local I/O error | CLI |
| 9 | Work Items refused: a bulk operation, not refused as a whole, refused at least one Work Item; the others may have changed | CLI, from an `outcome` other than `all` ([Bulk commands](#bulk-commands)) |

Mapping of 400/422 to 2 and of 429 to 7: B. Mapping of 413 to 2 and of 408 and 503 to 7: U (2026-12-01). Exit code 8: U. Exit code 9: P, rmp #298. A non-`https`, non-loopback server URL is a usage error (2, `INSECURE_URL`) (B). Statuses the table does not name: any other 4xx → 2; 1xx, 3xx and any other status → 7 (U, 2026-12-04, rmp #132). A 3xx reaches this mapping because the CLI follows no redirect ([Configuration and credentials](#configuration-and-credentials), Transport).

## Argument designators

### Tag arguments

C17, FR-CLI-014, FR-CLI-015, FR-TAG-021. (Coordinator default, 2026-12-27, OQ-236)

| Aspect | Rule |
|--------|------|
| Arguments | `wi tag --tag`, `wi untag --tag`, `tag show <TAG>`, `tag update <TAG>`, `tag delete <TAG>`, `board create --column-tag`, `board update --column-tag` (repeatable, order kept), `board add-column --column-tag`, `wi create --tag`, `wi bulk-edit --add-tag` and `--remove-tag` (repeatable), and the tag filter options (C24), whose `None` and `Any` are special values, not written forms |
| Value | Sent as given, percent-encoded in a path as every value ([Local validation](#local-validation), Values in an address). The server reads digits only as a tag `id`, anything else as a written form ([web-api.md](web-api.md#tag-designation)). The CLI reads no tag list for it. |
| No such tag | The server's 404 `NOT_FOUND`, exit 5, with `status`. Its `detail` is replaced by `No tag of project <p> is written <values>; run planner tag list --project <p> for the valid tags.`, `<values>` being those the refusal names (FR-CLI-015). Another refusal that comes first, such as 403, is reported instead. |
| Filter | A written form is sent as given. An `id` is not a value of the filter on the server (FR-VIEW-040), so the CLI replaces it by its written form, read from `GET /api/v1/projects/{p}/tags?limit=1000` and the following pages until it is found; an `id` with leading zeros is the same `id`. An `id` of no tag is a local failure, `NOT_FOUND`, exit 5, no `status`, with the `detail` above; a non-2xx response to the listing is reported as that response. The command's request is then not sent. This difference is one of FR-PLT-035 and stays (U, 2026-12-28, OQ-239.5). (P, rmp #223) |

### User arguments

C18, FR-CLI-018…020. `--user` of `member add`, `member set-role` and `member remove`.

| Value | Sent |
|-------|------|
| Only the digits `0`–`9` | The user `id`: JSON number in the `POST` body, path segment as is. One that does not fit is sent as given and refused by the server. |
| Any other non-empty value | The `email`: JSON string in the `POST` body; path segment ([Local validation](#local-validation), Values in an address). The server resolves it ([web-api.md](web-api.md#member-designation)). |

On a 404 whose `requirement` is FR-CLI-019 from a membership verb, the CLI replaces `detail` with `'<v>' is not a user id (a user id is digits only) and no active user has it as e-mail address; designate the user by user id or e-mail address: run planner member search --project <p> --q <text> to find the user id.`, `<v>` being the `--user` value as given (FR-CLI-019; as C14, the server does not name CLI commands; the value need not look like an e-mail address, so the text states both readings) (P, 2026-12-09). An empty `--user` can be neither a user `id` nor any user's `email` (FR-CLI-018): in `member add` it is sent and the server refuses it; in `set-role` and `remove` it leaves the path without a user, `USAGE`, exit 2 ([Local validation](#local-validation)). `ACC_USER_AMBIGUOUS` (exit 6) and its `matching_users` are passed unchanged (FR-CLI-020). Every other user argument and option takes the user `id` only (FR-IDN-026). (P, 2026-12-08)

### Assignee arguments

C23, FR-CLI-018…020. `wi assign --user`, `wi create --assignee`, `wi bulk-edit --assignee`, and the assignee filter options of `wi list`, `board show` and `board cards` (C24), where `None`, `Any` and `Me`, exact, are special values (FR-CLI-018). (P, rmp #217; filter options: P, rmp #223)

| Value | Sent |
|-------|------|
| Only the digits `0`–`9` | The user `id`: JSON number in the body (`assign`, `create`), query value as is. One that does not fit is sent as given and refused by the server. |
| Any other non-empty value | The `email`: JSON string in the body; query value percent-encoded. The server resolves it ([web-api.md](web-api.md#work-item-assignee)). |
| Empty | Sent as given; the server refuses it (FR-CLI-018), exit 2. |

- `--no-assignee` with another assignee filter option is sent, `assignee=None` with the other, and the server refuses it (FR-VIEW-038, FR-VIEW-039).
- `wi unassign <id>` sends `{"assignee": null}`; `wi assign` sends `{"assignee": <USER>}`; both print the `WorkItemDetail` the `PATCH` returns.
- On a 404 whose `requirement` is FR-CLI-019, the CLI replaces `detail` with `'<v>' is not a user id (a user id is digits only) and no active user has it as e-mail address; designate the user by user id or e-mail address: run planner member list --project <p> to list the project's members with their user ids.`, `<v>` being the value as given (FR-CLI-019, OQ-121.e).
- `WI_ASSIGNEE_INELIGIBLE` (exit 6) and the 404 of FR-WI-031, each with `user_id`, the 404 of FR-VIEW-045 with `filter_value`, and `ACC_USER_AMBIGUOUS` (exit 6) with `matching_users`, are passed unchanged.

## Filter options

C24. FR-CLI-001, FR-VIEW-035…046, FR-KBN-034. `wi list`, `board show` and `board cards` take the filter of [web-api.md](web-api.md#work-item-filter) as options, one option per key, each repeatable, sent as one query pair per value in the order given; the server validates (W21). (P, rmp #223)

| Option | Key sent | Commands | Value |
|--------|----------|----------|-------|
| `--assignee <USER>`, `--not-assignee <USER>`, `--or-assignee <USER>` | `assignee`, `not[assignee]`, `or[assignee]` | all three | User `id` (digits), `email`, or `None`, `Any`, `Me` ([Assignee arguments](#assignee-arguments)) |
| `--tag <TAG>`, `--not-tag <TAG>`, `--or-tag <TAG>` | `tag`, `not[tag]`, `or[tag]` | all three | Tag `id` or written form, or `None`, `Any` ([Tag arguments](#tag-arguments)); an id is sent as its written form ([Tag arguments](#tag-arguments), Filter) |
| `--sprint <SPRINT>`, `--not-sprint <SPRINT>` | `sprint`, `not[sprint]` | all three | Sprint `id`, or `None`, `Any`, `Current` |
| `--release <RELEASE>`, `--not-release <RELEASE>` | `release`, `not[release]` | all three | Release `id`, or `None`, `Any`, `Unreleased`, `Released` |
| `--kind <KIND>`, `--not-kind <KIND>`, `--or-kind <KIND>` | `kind`, `not[kind]`, `or[kind]` | all three | A Work Item literal (C15) |
| `--parent <PARENT>`, `--not-parent <PARENT>` | `parent`, `not[parent]` | all three | Work Item `id`, or `None`, `Any` |
| `--state <STATE>` | `state` | `wi list` | `open` or `closed` (C15) |
| `--search <TEXT>` | `search` | all three | Free text; `#<id>` selects that Work Item (FR-VIEW-041) |
| `--no-assignee` | `assignee=None` | all three | Flag; not with another assignee option ([Assignee arguments](#assignee-arguments)) |

- Special values pass unchanged, case included; `current` is not `Current` (FR-VIEW-039), so the server refuses it (`MALFORMED`) with the field and value, and the option's help lists the special values with their case.
- `--title` is a hidden clap alias of `--search` on `wi list`, kept for agents of rmp #206; it sends `search`, never the withdrawn `title`. `--no-assignee` sends the canonical `assignee=None`, not the deprecated `no_assignee`.
- `gantt show` keeps `--sprint <ID>` and `--release <ID>` (FR-VIEW-006): ids only.
- Shapes: `board show` prints the board read with each column's `count`, `wip_limit` and `wip_exceeded` (W22, FR-CLI-001); `board list` prints each column's `wip_limit` and `wip_exceeded`.
- `planner schema`: each filter option carries `repeatable: true`, its type (`USER`, `TAG`, `SPRINT`, `RELEASE`, `KIND`, `PARENT`, `STATE`, `TEXT`), `allowed_values` for kinds and states, and `special_values`, the literals the field takes; the convention `filter` (kept when a selected command takes a filter option) states: options of different keys and the free text combine with AND; `--x` is "is", `--not-x` "is not one of", `--or-x` "is one of"; repeated `--tag` means every tag given; at most 20 tokens and 50 values per option; `None` and `Any` only with the plain option and alone.

### Sprint and Release list options

C31. FR-CLI-027, FR-SPR-039, FR-REL-031. `sprint list` and `release list` take the [Sprint and Release filter](web-api.md#sprint-and-release-filter), before the page parameters, `state` first:

| Option | Key sent | Value |
|--------|----------|-------|
| `--state <STATE>` | `state` | `sprint list`: `planned`, `active` or `closed`; `release list`: `unreleased` or `released`; exact letter case |
| `--search <TEXT>` | `search` | Text in the `name`, letter case ignored, accents not; `#<id>` selects that Sprint or Release |

- Both combine with AND. The values are sent as given, a repeated option included, and the server judges them (FR-PLT-034): the same value twice counts once, two different ones are `SINGLE_VALUE`, and a state outside the list is `MALFORMED`, the `detail` stating the states accepted. Both commands declare these codes with `VALIDATION_FAILED`.
- The states listed in the help come from `planner_api_types::limits` (`SPRINT_STATES`, `RELEASE_STATES`; LA36).
- `planner schema`: as the filter options above (`STATE` with `allowed_values`, `TEXT`); the convention `filter` states what these two commands take.

### Tag and member list options

C32. FR-CLI-028, FR-TAG-022, FR-ACC-028. `tag list` and `member list` take the [Tag and member filter](web-api.md#tag-and-member-filter), before the page parameters, `type` or `role` first:

| Command | Option | Key sent | Value |
|---------|--------|----------|-------|
| `tag list` | `--type <TYPE>` | `type` | `simple` or `scoped`; exact letter case |
| `tag list` | `--search <TEXT>` | `search` | Text in the written form, `name` or `name::value`, letter case ignored; `#<id>` selects that tag |
| `member list` | `--role <ROLE>` | `role` | `owner`, `member` or `viewer`; exact letter case |
| `member list` | `--search <TEXT>` | `search` | Text in the name to display or in the `email`, letter case and accents ignored; `#<id>` selects the member with that user `id` |

- The values are sent, judged and refused as those of the [Sprint and Release list options](#sprint-and-release-list-options), with the same declared codes.
- The help states what tells these lists from the others: `--search` of `member list` ignores accents; its `--order` is that of the names to display, as `member search` orders them, and that of `tag list` is `name`, then `value`, neither by id; `member list --search` looks among the members of the project, for every role, and `member search` among every active user of the platform, for the `owner`.
- The values listed in the help come from `planner_api_types::limits` (`TAG_TYPES`, `ROLES`; LA36). In `planner schema` the two fields have the types `TYPE` and `ROLE`, with `allowed_values`; the `--role` of `member add` and `member set-role` stays an `enum`.

### Audit list options

C33. FR-CLI-029, FR-AUD-023, FR-AUD-024. `audit list` takes the [Audit filter](web-api.md#audit-filter), before the page parameters, in this order:

| Option | Key sent | Value |
|--------|----------|-------|
| `--action <ACTION>` | `action` | `create`, `modify` or `delete`; exact letter case |
| `--from <DATE>` | `from` | UTC date `YYYY-MM-DD`, included |
| `--to <DATE>` | `to` | UTC date `YYYY-MM-DD`, included in full |
| `--search <TEXT>` | `search` | Text in the name to display of the user who performed the operation, letter case and accents ignored; `#<id>` selects the entries of the objects with that `id` |

- The values are sent, judged and refused as those of the [Sprint and Release list options](#sprint-and-release-list-options). The command declares `VALIDATION_FAILED` with `MALFORMED`, `OUT_OF_RANGE`, `END_BEFORE_START` and `SINGLE_VALUE`.
- Without `--order` the CLI sends none, and the server gives the oldest first to a token. The help states it.
- The actions listed in the help come from `planner_api_types::limits` (`AUDIT_ACTIONS`; LA36). In `planner schema` the field has the type `ACTION`, with `allowed_values`, and the dates the type `DATE`.

### Project and board list options

C34. FR-CLI-030, FR-PRJ-032, FR-KBN-085. `project list` and `board list` take `--search <TEXT>`, the [Project and board search](web-api.md#project-and-board-search), before the page parameters.

- The value is sent, judged and refused as above; both commands declare `VALIDATION_FAILED` with `SINGLE_VALUE`.
- The help states what differs: `project list` gives `#<id>` no special meaning, because the CLI shows no project `id`; `board list` is ordered by name, not by id.

## Help content

C19, FR-CLI-016, FR-CLI-017. clap `after_help` text, plain, no colour (C7). (P, 2026-12-08)

| Help | Content |
|------|---------|
| `planner --help` | One text for both systems. The present lines (`planner schema`, `planner auth login`), then four labelled blocks. **Exit codes**: one line per row of [Exit codes](#exit-codes), code and meaning. **Environment**: one line per variable the CLI reads and its effect: `PLANNER_SERVER_URL`, `PLANNER_TOKEN`, `PLANNER_DEVICE_ID` ([Configuration and credentials](#configuration-and-credentials), Overrides); `SSL_CERT_FILE`, `SSL_CERT_DIR` (server certificate roots [S150]); `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and their lower-case forms (proxies, read by `reqwest` by default [S159]); `XDG_CONFIG_HOME`, `HOME` (configuration directory [S45, S54]; `XDG_CONFIG_HOME` on Linux only); `DISPLAY`, `WAYLAND_DISPLAY`, `SSH_CONNECTION`, `SSH_TTY` (whether `auth login` opens a browser, on Linux only, [Browser opening](#browser-opening)). **Files**: the configuration file of each system, its contents, owner-only, and `config.lock` beside it. **Private CA**: the sentence below. |
| `planner config set-server --help`, `planner auth login --help` | The sentence below. |

Private CA sentence: `To trust a server certificate issued by a private certificate authority, set SSL_CERT_FILE to a PEM file holding that authority's certificate (or SSL_CERT_DIR to a directory of them); while either is set, the system certificate store is not used.` Source: [S150], [Configuration and credentials](#configuration-and-credentials) (Server certificate).

Exact text of the two platform-dependent **Environment** lines and of the **Files** block (each line is one line of output, not wrapped; P, 2026-12-27):

```text
  XDG_CONFIG_HOME, HOME  Where the configuration directory is (see Files); XDG_CONFIG_HOME is read on Linux only
  DISPLAY, WAYLAND_DISPLAY, SSH_CONNECTION, SSH_TTY  Read on Linux only: `planner auth login` opens a browser only when DISPLAY or WAYLAND_DISPLAY is set and neither SSH_CONNECTION nor SSH_TTY is set. On macOS it opens no browser for now: open the url of the login_url line (stderr) yourself, then paste the login code on standard input

Files:
  Linux: $XDG_CONFIG_HOME/planner/config.toml, else $HOME/.config/planner/config.toml
  macOS: $HOME/Library/Application Support/planner/config.toml
  The file holds the server URL, this device's DEVICE-ID and the login token, readable by its owner only; config.lock beside it serialises writes
```

## Usage failures

C20, NFR-USE-003. A `USAGE` failure's `detail` (P, 2026-12-08):

1. clap's sentence, as kept today ([Output](#output); `usage_detail`), or, for a group given without a subcommand, `a subcommand is required`. clap's tip "to pass '…' as a value, use '-- …'" [S161] is dropped from every usage failure: every value of the CLI belongs to an argument (P, 2026-12-09). Every numeric argument, positional or option (ids, `--limit`, `--offset`), accepts a leading `-` as part of its value (clap `allow_negative_numbers`), so a negative value is sent and the server refuses it ([Local validation](#local-validation)), instead of clap's "unexpected argument" (`planner-cli` `lib.rs`, `negative_numbers_are_values`; P, 2026-12-09).
2. For a command group that does not exist: `; valid command groups: <names>`. For a subcommand that does not exist in a valid group: `; valid subcommands of <group>: <names>`. Names comma-separated, in definition order, clap's `help` excluded. The same applies to the arguments of `planner schema` ([Help and schema](#help-and-schema)).
3. A positional argument given as an option (`ErrorKind::UnknownArgument` whose `ContextKind::InvalidArg` [S161], without its leading `--` and any `=value`, equals an alias of a positional argument of the command named): the clap sentence of item 1 is replaced by `<NAME> is a positional argument, not an option; run: <correct form>`. Aliases, lower case with `-` for `_`: the argument's id and its value name (`issue-id` for `issue_id`, `user` for `USER`); each of these without a trailing `-id` (`issue`); for the first positional argument of a command, which designates the group's entity, also the group name and the group name followed by `-id` (`--sprint 9` and `--sprint-id 9` for `planner sprint close <ID>`, `--wi 5` for `planner wi show <ID>`). Only an option the command does not have is tested, so an alias never hides a real option (`planner-cli` `output.rs`, `positional_aliases`; aliases: P, 2026-12-09). `<correct form>`: `planner <group> <subcommand>`, then the positional arguments in their order, the misplaced one holding its value (the token after the option, or the text after `=`; `<NAME>` when there is none), then the other arguments as given. Example: `planner user show --user 35` → `<USER> is a positional argument, not an option; run: planner user show 35; see planner user show --help`. The positional argument of `user show` and `user photo` is named `user` (value name `USER`), the name of the option `--user` of the membership verbs. (P, 2026-12-09)
4. `; see <help>`, `<help>` being `planner <group> <subcommand> --help` when the leading non-option arguments name a valid command, `planner <group> --help` when they name a valid group but no valid subcommand of it, and `planner --help` otherwise.

## Configuration and credentials

| Item | Rule | By |
|------|------|----|
| File | `config.toml` in `ProjectDirs::config_dir()` [S54]: Linux `$XDG_CONFIG_HOME/planner` or `$HOME/.config/planner` [S45]; macOS `$HOME/Library/Application Support/planner`; Windows `{FOLDERID_RoamingAppData}\<project path>\config` (`%APPDATA%`). If no home directory can be determined (`from` returns `None` [S54]), the CLI exits with 8. | Per-platform location: U. Format: B. Crate: B |
| Protection | Linux and macOS: directory mode 0700, file mode 0600; the CLI refuses to read credentials from a file readable by group or others. Windows (unsupported, C10): the CLI sets on the directory and the file a protected DACL (inheritance off) whose only entry grants the current user access, using `windows-sys` 0.101.0 (`SetEntriesInAclW`, `SetNamedSecurityInfoW` with `SE_FILE_OBJECT`, `GetNamedSecurityInfoW`) [S59]; it refuses to read credentials from a file whose DACL grants access to anyone else. Refusal on any platform: exit 8, `CONFIG_PERMISSIONS`. The same rules apply to `config.lock`. | U (Unix modes, Windows ACL rule); crate: B |
| Contents | `server_url`, `device_id`; the `login` token: `access_token`, `access_expires`, `refresh_token`, `refresh_expires` (RFC 3339 UTC, from the token endpoint's `access_expiresdt` and `expiresdt`); the table `pending_login`: `state`, `code_verifier`, `created`; `completed_state` ([Login](#login)). macOS, once C13 is implemented: the four credential keys live in the Keychain instead ([below](#credential-storage-and-refresh)). Written in this order, absent keys omitted: `server_url`, `device_id`, `access_token`, `access_expires`, `refresh_token`, `refresh_expires`, `completed_state`, then the table `[pending_login]` (`state`, `code_verifier`, `created`), last because a TOML table follows the plain keys. Any other key makes the file invalid (exit 8, `CONFIG_UNREADABLE`), except a legacy `token` key, from before the CLI login, which is accepted, ignored and removed at the next write: central migration 2 revoked every such token ([database-schema.md](database-schema.md#central-migration-2-cli_login)). | U (keys and order: 2026-12-04) |
| `DEVICE-ID` | 24 characters from `[A-Za-z0-9]`, drawn with the operating system's CSPRNG (FR-AUTH-013), generated when the CLI runs and finds none, and written to the file (FR-AUTH-012); an existing value is reused (FR-AUTH-021). Never `GUI` (FR-AUTH-016; the pattern excludes it). The `DEVICE-ID` generated for a setup token follows the same rule and is never written (FR-AUTH-058). | U |
| Overrides | `PLANNER_SERVER_URL` replaces `server_url`. `PLANNER_TOKEN`, when set and non-empty, supplies a setup token; `PLANNER_DEVICE_ID` then supplies its `DEVICE-ID`, sent in place of `device_id` (FR-AUTH-014, FR-AUTH-061). `PLANNER_DEVICE_ID` applies only together with `PLANNER_TOKEN` and is ignored otherwise: it is the one exception to "the `DEVICE-ID` has no override". With `PLANNER_TOKEN` set, the stored `login` token is ignored and never refreshed (FR-AUTH-061). Checks, in this order: `PLANNER_DEVICE_ID` absent → `DEVICE_ID_MISSING`; not `[A-Za-z0-9]{24}` → `DEVICE_ID_INVALID`; only then `PLANNER_TOKEN` not `plnr_st_` + 43 characters of `[A-Za-z0-9_-]` → `TOKEN_INVALID` ([Output](#output); order and format: U, 2026-12-04). | U (2026-12-04) |
| Missing values | No usable credential (neither `PLANNER_TOKEN` nor a stored `refresh_token`): exit 3, `TOKEN_MISSING`, except `auth status` ([Login](#login)). No server URL in the file and no `PLANNER_SERVER_URL`: exit 8, `SERVER_URL_MISSING`. Rejected: `CONFIG_UNREADABLE` for a missing server URL. | U (2026-12-04, rmp #129, #132) |
| Transport | Every request sends `X-Device-Id` and, except the token endpoint, `Authorization: Bearer` ([security.md](security.md#request-authentication)). The server URL MUST be `https`, except that `http` is accepted when the host is `127.0.0.1`, `::1` or `localhost`. A server URL that fails this scheme and host policy: exit 2, `INSECURE_URL`; one that is not a URL at all: exit 2, `USAGE`. Rejected: `CONFIG_UNREADABLE` for either. | U (URL refusals: U, 2026-12-04, rmp #132) |
| Redirects | Not followed: `reqwest` `redirect::Policy::none()` ("does not follow any redirect" [S133]; the default follows up to 10 [S133]). A redirect is never part of `/api/v1`, and following one could carry the token to another origin. A 3xx is a failure ([Exit codes](#exit-codes)). | Implemented in `planner-cli` `client.rs`, rmp #132; recorded by U, 2026-12-04 |
| Server certificate | Verified through `reqwest`'s `rustls` feature (C8), which uses `rustls-platform-verifier` 0.7.1. **Private CA, Linux and macOS** (FR-CLI-023): `SSL_CERT_FILE` (a PEM file), `SSL_CERT_DIR` (directories, separated by `:`), or both. When `SSL_CERT_FILE` is set or `SSL_CERT_DIR` names at least one directory, the roots come only from those locations, not from the system store [S150]; a certificate that cannot be used as a root is skipped; when no root loads, the command fails with exit 8, `IO_ERROR`, and the `detail` names the variable, its path and what is wrong. With neither, the system's trust applies. The CLI has no setting of its own for it. **Linux:** the verifier loads the roots with `rustls-native-certs` 0.8.5 [S150]. **macOS:** the verifier asks Apple's Security framework, which reads neither variable, so the CLI reads the locations itself with `rustls-native-certs` 0.8.5 (C26) and passes the roots to `reqwest`'s `tls_certs_only`, which verifies with rustls's WebPKI verifier against those roots alone [S173]; with neither variable, Apple's system trust. (`planner-cli` `client.rs`, `trust_environment_roots`) The [e2e harness](testing.md#end-to-end-cli-tests) relies on `SSL_CERT_FILE` on both systems. | Linux: behaviour of the TLS stack [S150]; recorded by U, 2026-12-06. macOS: U, 2026-12-27; mechanism: rmp #239 |
| Secrets | No credential appears in output, errors or `planner schema`, with one exception: the setup token in the result of `auth setup-token`, shown once (FR-AUTH-060). Pending-login values (`state`, verifier) are never printed. Scrubbing (`crates/planner-cli/src/output.rs`) replaces with `[REDACTED]` every secret registered at run time (8 bytes or more) and every `plnr_` followed by 8 or more base64url characters (`[A-Za-z0-9_-]`); a shorter run, such as the bare credential-type prefix `plnr_st_` named in the CLI's own guidance, stays visible (`d9fa4fe`). | B (exception: FR-AUTH-060; 8-character run: `d9fa4fe`) |

## Login

C11. Server side: [security.md](security.md#cli-login). Requirements: FR-AUTH-030, FR-AUTH-033, FR-AUTH-035, FR-AUTH-042, FR-AUTH-048, FR-AUTH-052, FR-AUTH-054…061, FR-AUTH-064, FR-AUTH-066, FR-AUTH-067. (Flow: U, 2026-12-04; details: P unless marked.)

### `auth login` and `auth setup-token`

| Step | Rule |
|------|------|
| Start | Generate `state` and a PKCE verifier (each 32 CSPRNG bytes, base64url: 43 characters [S37 §4.1]) and the challenge [S37 §4.2]. `setup-token` also generates its `DEVICE-ID` (FR-AUTH-058). `login` only, under the lock (C12): write `pending_login` (`state`, `code_verifier`, `created` = now), replacing any earlier one: one pending login per device. `setup-token` keeps all three in memory only, so it has no `--code` completion (FR-AUTH-055 covers `auth login`) and stores nothing (FR-AUTH-058, FR-AUTH-060). |
| Listener | Bind `127.0.0.1:0` (an ephemeral port, loopback only [S136 §7.3, §8.3]). If binding fails, there is no browser path; the login goes on with the pasted code. |
| URLs | `<server_url>/oauth/authorize` (the server URL's path kept, its query and fragment dropped) with exactly these query parameters, in this order: `response_type=code`, `client_id=planner`, `redirect_uri`, `code_challenge`, `code_challenge_method=S256`, `state`, `device_id`, `token_kind` ([security.md](security.md#authorization-request)). Browser URL: `redirect_uri=http://127.0.0.1:<port>/callback`. Printed URL: `redirect_uri=<server_url>/oauth/code`, the server URL's path kept; the server accepts it when it equals `<origin>/oauth/code`, `<origin>` being `PLANNER_PUBLIC_URL` (an `https` origin without path), after the normalisation of [security.md](security.md#authorization-request) (scheme and host case, default port), so the server URL MUST be that origin, with no path. (Order and paste URI: U, 2026-12-04) |
| Browser | Opened with the browser URL when [usable](#browser-opening); `browser_opened` reports whether the opener succeeded. |
| `login_url` line | One line on stderr, flushed before waiting: `{"event": "login_url", "url": "<printed URL>", "browser_opened": true\|false}` (FR-AUTH-054; U, 2026-12-04). The printed URL leads to the code page, so it works from a browser on any device. |
| Wait | Until the first of: a valid hand-back on the listener; a valid `code#state` line on stdin; for `login`, the pending login consumed by another invocation (FR-AUTH-067); the [Timeout](#auth-login-and-auth-setup-token) (FR-AUTH-066). While waiting, the CLI re-reads `pending_login` and `completed_state` once per second. |
| Hand-back | The listener accepts connections one at a time, reads at most 8 KiB of request head with a 5 s timeout, and answers with `Connection: close`, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`. `GET /callback` with this `state` and a non-empty `code`: exchange, then 302 to `<server_url>/oauth/result?outcome=authorized&device_id=<id>` (FR-AUTH-057), or `outcome=failed` when the exchange is refused. With this `state` and `error=access_denied`: 302 to `outcome=refused`, end with `LOGIN_REFUSED` (FR-AUTH-035). With this `state` and another `error`: 302 to `outcome=failed`, end with `LOGIN_REQUEST_INVALID`. The 302 is `HTTP/1.1 302 Found` with `Location`, the three headers above and `Content-Length: 0`; `<id>` is the login's `DEVICE-ID` (for `setup-token`, the generated one); the `outcome` and `device_id` parameters are in this order, after the server URL's path, its query dropped. Answered 400 `Bad Request` in plain text, and the wait goes on: on `/callback`, another `state`, no `state`, a repeated `state`, `code` or `error`, this `state` with neither `code` nor `error` (or an empty `code`), any method other than `GET`, or an unreadable request (a response without a matching `state` is rejected [S136 §8.9]). Any other path: 404 `Not Found` in plain text, and the wait goes on. The listener closes when the login ends [S136 §8.3]. (400 cases and 302 form: U, 2026-12-04) |
| Stdin | A thread reads stdin line by line, whether or not it is a terminal; no prompt is written (C7). Empty lines are skipped. A line is split at its only `#` into code and `state`: another shape ends the invocation with `LOGIN_CODE_MALFORMED`, a `state` other than this login's with `LOGIN_STATE_MISMATCH` (FR-AUTH-056); the pending login stays for `--code`. A valid line is exchanged with `redirect_uri=<server_url>/oauth/code`. End of input or a read error stops the thread; the wait goes on for the hand-back and, for `login`, the completion by another invocation. |
| Exchange | Under the lock (C12) for `login`: check that `pending_login.state` is still this login's (else proceed as below for a consumed pending login); `POST /api/v1/oauth/token` ([Wire format](#wire-format)) with `X-Device-Id` = the login's `DEVICE-ID`, `token_kind`, and for `login` the stored `refresh_token`, if any, as `replaced_refresh_token` (FR-AUTH-048); on success write the credentials, remove `pending_login`, set `completed_state` = `state`. A refusal ends the invocation ([Token endpoint failures](#token-endpoint-failures)); the pending login is kept until its 10 minutes end, since the user may authorise again with the same URL. |
| Pending consumed | `login` only: `pending_login` no longer holds this `state`. If `completed_state` equals it, another invocation completed this login: print the result from the stored credentials, exit 0 (FR-AUTH-067). Otherwise another `auth login` replaced it: end with `LOGIN_SUPERSEDED`. |
| Timeout | `login`: the deadline is the saved `pending_login.created` plus 10 minutes, the rule `--code` uses (below); it is the only deadline, with no in-process timer. It is checked at the once-per-second re-read of the Wait step: while `pending_login` still holds this `state` and its `created` is 10 minutes old or more (or unreadable, [Dates](#credential-storage-and-refresh)), remove `pending_login` and end with `LOGIN_TIMEOUT` (FR-AUTH-066). Rejected: an in-process clock only. (U, 2026-12-06) `setup-token`, which saves no pending login: the deadline is its in-memory `created` (UTC wall-clock time, Start) plus 10 minutes, checked at the same once-per-second wait tick; when reached, end with `LOGIN_TIMEOUT`. Nothing is written to disk. Rejected: an in-process-timer exception for `setup-token`; saving its pending login (FR-AUTH-060). (U, 2026-12-06) |
| Result, `login` | stdout: `{"logged_in": true, "kind": "login", "device_id", "access_expires", "refresh_expires"}`, exit 0. |
| Result, `setup-token` | stdout, once: `{"kind": "setup-token", "token": "plnr_st_…", "device_id": "<its DEVICE-ID>", "expires": "<expiresdt>"}`, exit 0; nothing is written to the device (FR-AUTH-060). The automation sets `PLANNER_TOKEN` = `token` and `PLANNER_DEVICE_ID` = `device_id`. |

`auth login --code <code#state>` completes the pending login from a separate invocation (FR-AUTH-055): under the lock, with no `pending_login` or one whose `created` is 10 minutes old or more → `LOGIN_NOT_PENDING`; a malformed value → `LOGIN_CODE_MALFORMED`; another `state` → `LOGIN_STATE_MISMATCH`; otherwise the Exchange step, then the `login` result. A running first invocation notices it within a second (Pending consumed).

### Browser opening

| Platform | Usable when | Opener |
|----------|-------------|--------|
| Linux (supported) | `DISPLAY` [S141] or `WAYLAND_DISPLAY` [S142] is set and non-empty, and neither `SSH_CONNECTION` nor `SSH_TTY` is set [S141] | `xdg-open <url>` [S140] with stdin, stdout and stderr on the null device, so nothing reaches the JSON streams (C7); success = exit status 0 within 10 s; a spawn error, another status or no exit within 10 s → `browser_opened: false` (the child is left running) |
| macOS (not implemented yet, backlog #240; no browser is opened) | neither `SSH_CONNECTION` nor `SSH_TTY` is set | `/usr/bin/open <url>`, as on Linux; its behaviour is not confirmed in the official documentation (TOQ-048) |
| Windows (unsupported, C10) | neither `SSH_CONNECTION` nor `SSH_TTY` is set (whether Windows OpenSSH sets them is not confirmed, TOQ-048) | `CoInitializeEx(NULL, COINIT_APARTMENTTHREADED \| COINIT_DISABLE_OLE1DDE)`, then `ShellExecuteW(NULL, "open", url, NULL, NULL, SW_SHOWNORMAL)`, success when it returns more than 32 [S139, S144]; `windows-sys` features `Win32_System_Com`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`. A process argument is never built from the URL, so no shell parses it. |

The URL is built by the CLI from `server_url` and generated values only. The `$BROWSER` variable is not read.

### `auth logout`

FR-AUTH-042. Under the lock: with no stored `login` token, print `{"revoked": false}`, exit 0. Otherwise refresh first when the access credential is absent, its expiry unknown, or it expires within 60 s (the Proactive refresh rule [below](#credential-storage-and-refresh)), then `DELETE /api/v1/me/token` once ([Wire format](#wire-format)); a 401 is not followed by a refresh or a retry. `revoked` is `true` on 204 and `false` on any other outcome: a refused refresh, a network failure, and a missing or invalid server URL (no request is sent) included. The stored credentials are removed in every case, and the result `{"revoked": true|false}` is printed with exit 0. `PLANNER_TOKEN` is neither used nor affected (FR-AUTH-042). (U, 2026-12-04)

### `auth status`

FR-AUTH-064, FR-AUTH-063 (U, 2026-12-04; `DEVICE-ID` cases: U, 2026-12-09, OQ-118). Always exit 0 except a local failure (8), a network or server failure (7), and, with a credential to check, a missing server URL (8, `SERVER_URL_MISSING`) or one that is not a URL or not allowed (2, `USAGE` or `INSECURE_URL`). Without a credential, or with a `PLANNER_TOKEN` that is not a setup token, no request is sent and the server URL is not checked. The credential is chosen as for any command (`PLANNER_TOKEN` first, with the checks of [Overrides](#configuration-and-credentials)), except that a malformed `PLANNER_DEVICE_ID` is reported in the output below, not as a failure; a refresh is made if needed. (Server URL failures: U, 2026-12-04)

| Case | stdout |
|------|--------|
| No credential | `{"logged_in": false, "server_url", "device_id"}` |
| Credential unusable: refresh refused, or `GET /api/v1/me` refused with 401 | `{"logged_in": false, "server_url", "device_id", "kind", "reason": "<code>", "run": "planner auth login" \| "planner auth setup-token"}`; `reason` is the server's code (for example `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `TOKEN_EXPIRED`) |
| `PLANNER_TOKEN` not a setup token | The same object with `kind` `setup-token`, `reason` `TOKEN_INVALID`, `run` `planner auth setup-token`, and `fix`; exit 0 (U, 2026-12-04; `fix`: coordinator, 2026-12-09) |
| Setup token, `PLANNER_DEVICE_ID` not `[A-Za-z0-9]{24}` (checked before `PLANNER_TOKEN`, as in Overrides) | The same object with `device_id` the value supplied, as given, `kind` `setup-token`, `reason` `DEVICE_ID_INVALID`, `run` `planner auth setup-token`, and `fix`; no request is sent; exit 0 (P, 2026-12-09) |
| Setup token, `GET /api/v1/me` refused with 401 `DEVICE_MISMATCH` (the `DEVICE-ID` is not the token's, FR-AUTH-011) | The same object with `kind` `setup-token`, `reason` `DEVICE_MISMATCH`, `run` `planner auth setup-token`, and `fix`; exit 0 (P, 2026-12-09) |

`fix`, a string present only in the `TOKEN_INVALID` row and the two `DEVICE-ID` rows. `DEVICE-ID` rows: `Set PLANNER_DEVICE_ID to the device_id that planner auth setup-token printed with this token, or run planner auth setup-token for a new token.` `TOKEN_INVALID` row: `Set PLANNER_TOKEN to the setup token that planner auth setup-token printed (plnr_st_ followed by 43 characters), or run planner auth setup-token for a new token.` (presence: coordinator, 2026-12-09; text: P, 2026-12-09). `reason` names which case applies (FR-AUTH-064). `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` stays the failure `DEVICE_ID_MISSING`, exit 8: FR-AUTH-064 covers a `DEVICE-ID` supplied but malformed or not the token's.
| Usable | `{"logged_in": true, "server_url", "device_id", "user": {"id", "name", "displayname", "display", "email"}, "kind", "access_expires", "refresh_expires"}` from `GET /api/v1/me`; `refresh_expires` is `null` for a setup token |

`device_id` is the one sent: `PLANNER_DEVICE_ID` with a setup token, otherwise the device's.

### Wire format

What the CLI sends; the server's rules for each member are in [web-api.md](web-api.md#cli-login-endpoints). Every request carries `User-Agent: planner-cli/<version>` and follows no redirect ([Configuration and credentials](#configuration-and-credentials)). (U, 2026-12-04)

| Request | Headers | Body or query, in this order |
|---------|---------|------------------------------|
| Code exchange: `POST <server_url>/api/v1/oauth/token` | `Content-Type: application/x-www-form-urlencoded`, `X-Device-Id` = the login's `DEVICE-ID`; no `Authorization` | `grant_type=authorization_code`, `client_id=planner`, `code`, `code_verifier`, `redirect_uri` (the one of the URL the code answers), `token_kind`, then, for `login` with a stored refresh credential only, `replaced_refresh_token` |
| Refresh: `POST <server_url>/api/v1/oauth/token` | as above, `X-Device-Id` = the device's | `grant_type=refresh_token`, `client_id=planner`, `refresh_token` |
| `auth status`: `GET <server_url>/api/v1/me` | `Authorization: Bearer <access credential or setup token>`, `X-Device-Id` (`PLANNER_DEVICE_ID` with a setup token, otherwise the device's) | none |
| `auth logout`: `DELETE <server_url>/api/v1/me/token` | `Authorization: Bearer <stored access credential>`, `X-Device-Id` = the device's | none |

From a 200 token response the CLI reads `access_token`, `refresh_token`, `access_expiresdt` (else now + `expires_in`) and `expiresdt`, and ignores every other member [S135 §5.1].

## Credential storage and refresh

C12, C13. FR-AUTH-038…040, FR-AUTH-063, FR-AUTH-065. (P unless marked.)

| Aspect | Rule |
|--------|------|
| Linux | The config file ([Configuration and credentials](#configuration-and-credentials)), written atomically (temporary file, flush, rename) with owner-only permissions. |
| macOS (not implemented yet, backlog #240; until then as Linux) | One Keychain generic password, service `planner`, account `credentials`, whose value is the JSON object `{"access_token", "access_expires", "refresh_token", "refresh_expires"}`: `set_generic_password` writes it, `generic_password` reads it, `delete_generic_password` removes it, and `errSecItemNotFound` means "no credential" [S143]. The file keeps `server_url`, `device_id`, `pending_login` and `completed_state`. Migration: credential keys found in the file are written to the Keychain, then removed from the file. A Keychain failure is a local failure (exit 8, `CONFIG_UNREADABLE`). Logout deletes the item. (U, 2026-12-04) |
| Lock | `config.lock` in the configuration directory, created owner-only (Linux: mode 0600) and never deleted (U, 2026-12-04); `File::lock` blocks until the lock is free and the lock goes when the process ends [S138]. Held while refreshing, completing a login, logging out and writing `pending_login`; never while waiting for a login. |
| Proactive refresh | Before a request, when the stored access credential is absent, `access_expires` is absent or unreadable, or `access_expires` ≤ now + 60 s. |
| Dates | `access_expires`, `refresh_expires` and `pending_login.created` are compared with the clock through a built-in parser, with no new crate (C11): it accepts `YYYY-MM-DDTHH:MM:SS[.fraction]Z` (`T` and `Z` in either case; the fraction ignored; second 60 read as the next second) and treats any other text, or an impossible date, as unreadable: an unreadable `access_expires` forces a refresh, an unreadable `created` makes the pending login expired. The CLI writes `YYYY-MM-DDTHH:MM:SSZ`. (U, 2026-12-04) |
| Reactive refresh | On a 401 `TOKEN_EXPIRED`: one refresh, then the request is sent once more. Any other 401 is not refreshed. |
| Refresh | Take the lock, re-read the stored credentials. If the stored `access_token` differs from the one that expired and is still valid, another process refreshed: use it. Otherwise `POST /api/v1/oauth/token` with `grant_type=refresh_token` ([Wire format](#wire-format)), write the new credentials, release the lock. This keeps a refresh credential from being presented twice by this device (FR-AUTH-053). |
| Refresh refused | `invalid_grant`: the stored credentials are removed and the command fails with exit 3 ([Token endpoint failures](#token-endpoint-failures)); no login is started (FR-AUTH-063). A network failure keeps the credentials (exit 7). |
| Setup token | Never refreshed; a 401 fails with exit 3 and the `planner auth setup-token` hint (FR-AUTH-068, FR-AUTH-069). |
