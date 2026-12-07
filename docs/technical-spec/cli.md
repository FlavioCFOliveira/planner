---
title: CLI
status: draft
last-reviewed: 2026-12-07
related: [web-api.md, security.md, architecture.md, database-schema.md, ../functional-spec/cli.md, ../functional-spec/cli-authentication.md, ../functional-spec/project-views.md, ../functional-spec/sprints.md, ../functional-spec/releases.md, ../functional-spec/kanban-boards.md]
---

# CLI

## Overview

The `planner` binary is a client of [`/api/v1`](web-api.md) whose primary user is an AI agent (NFR-USE-001, NFR-USE-002). It is not organised in layers; it uses the WEB API's JSON types from the shared `planner-api-types` crate and depends on no other planner crate ([layered-architecture.md](layered-architecture.md#cli)). It runs on Linux (FR-CLI-007); macOS and Windows are future scope: the parts below written for them stay specified, are not required now, and are neither implemented nor validated unless marked otherwise. Every design choice below favours predictable, machine-readable behaviour over interactive convenience. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| C1 | Argument parsing with clap 4.6.9 [S28, S32]. | Nested subcommands, generated `--help`, and runtime introspection of the command tree (`get_subcommands`, `get_arguments`, …) [S32], which produces `planner schema` from the same definition as the parser. | B |
| C2 | Commands are noun–verb: `planner <noun> <verb> [args]`. | One fixed shape lets an agent derive commands from the resource map ([web-api.md](web-api.md#resource-map)). | U |
| C3 | Help has two forms: concise text `--help`, and `planner schema`, a JSON description of every command, argument, type and error code. | Agents discover the whole surface in one call (NFR-USE-001). | U (command name: B) |
| C4 | Output is JSON (FR-CLI-002). Errors are JSON too and carry the problem `code`. | Agents parse one format. | U |
| C5 | Exit codes 0, 2–8 ([below](#exit-codes)). | Agents branch on the class of failure without parsing. | U |
| C6 | The `login` token's credentials in the config file in the per-user configuration directory, readable by the user only (FR-AUTH-065). `PLANNER_TOKEN` with `PLANNER_DEVICE_ID` supplies a setup token, which takes precedence over the stored token (FR-AUTH-061); `PLANNER_SERVER_URL` overrides the server URL. | [Below](#configuration-and-credentials). | U (setup-token variables: U, 2026-12-04) |
| C7 | No prompts, no colour, no pager, no progress output. | An agent cannot answer a prompt; decoration corrupts JSON. | B |
| C8 | HTTP client: `reqwest` 0.13.5 with default features disabled and the `rustls` and `json` features [S28, S53]. | One pure-Rust TLS stack on all three platforms (A8). | U (features: B) |
| C9 | Configuration directory from `directories` 6.0.0, `ProjectDirs::from("", "", "planner")` [S54]. | It maps one call to the platform conventions below. | B |
| C10 | Windows ACL through `windows-sys` 0.61.2, Microsoft's raw Windows API bindings [S28, S59]. Unsupported and unvalidated (FR-CLI-007): `acl_windows.rs` stays in the code. | `windows-acl` 0.3.0 was last released on 2021-01-11 [S28]; the official bindings are maintained and expose the needed calls [S59]. | B (unsupported: U, 2026-12-04) |
| C11 | `planner auth login` runs the OAuth 2.0 code flow with PKCE of [security.md](security.md#cli-login) itself: a loopback listener on `std::net::TcpListener`, a stdin reader and a browser opener, with no new crate. PKCE uses `sha2` 0.11.3 and `base64` 0.22.1, and random values `rand` 0.9.5 `OsRng` ([architecture.md](architecture.md#decisions) A20). | One invocation completes on whichever of hand-back and pasted code comes first (FR-AUTH-054); [below](#login). | U (flow: 2026-12-04); P (implementation; built-in RFC 3339 date parser, no new crate: U, 2026-12-04, [below](#credential-storage-and-refresh)) |
| C12 | Credential writes and refreshes are serialised across processes by an exclusive lock on `config.lock`, `std::fs::File::lock` [S138]. | Reuse detection revokes a token whose refresh credential is presented twice (FR-AUTH-053), so two CLI processes must never refresh with the same credential; [below](#credential-storage-and-refresh). | P |
| C13 | macOS (future scope, not implemented): credentials in the Keychain as one generic password through `security-framework` =3.7.0 [S143], target-specific dependency. | Like Claude Code (U, 2026-12-04). 3.7.0 is already in `Cargo.lock` through `reqwest`'s TLS stack, under `MIT OR Apache-2.0`, which O8 allows [S143]. | U (2026-12-04; future scope: U, 2026-12-04) |
| C15 | `wi list --kind` (repeatable) and `--state` are clap value enums with the server's literals; a value outside them is refused locally, `USAGE`, exit 2, before any request, and the `detail` kept from clap's error ([Output](#output)) names the value. `--title` is passed as given; the server trims it. | FR-VIEW-030 and FR-VIEW-032 refuse such values and FR-VIEW-030 names the value; refusing before the request saves a round trip, and `planner schema` lists the allowed values, as for `wi create --kind` and `board move --place`. | P (rmp #206) |
| C14 | The authentication hint of a failure (`planner auth login` or `planner auth setup-token`) is written by the CLI into the problem's `detail`; the server returns only the code. | The CLI knows which credential it sent; the commands are CLI vocabulary that other WEB API clients do not have (FR-AUTH-024, FR-AUTH-063, FR-AUTH-068, FR-AUTH-069). | U (2026-12-04) |

## Command map

Each project-scoped command takes `--project <name>`. The set equals FR-CLI-005 minus FR-CLI-006. (Command and option names: B, under C2.)

| Noun | Verbs | API resource |
|------|-------|--------------|
| `project` | `list`, `show`, `update` (`--desc`) | `/projects`, `/projects/{p}` |
| `member` | `list`, `search` (`--q`; prints `{"items", "more"}`), `add`, `set-role`, `remove` | `/projects/{p}/members`, `/projects/{p}/user-search` (FR-ACC-019, FR-ACC-020) |
| `wi` | `list` (`--sprint`, `--release`, `--parent`, `--kind <KIND>` repeatable, `--title <TEXT>`, `--state open\|closed`; C15, FR-VIEW-028…033), `show`, `create`, `update` (no `--kind`: the kind never changes, FR-WI-010), `delete`, `close`, `reopen`, `tag`, `untag`, `block`, `unblock` | `/projects/{p}/workitems…` |
| `comment` | `list` (`--wi`), `show`, `add`, `edit <id>` (`--text` or `--text-file`, one required; no `--kind`: a comment's type is fixed at creation, user decision 2026-12-04), `delete` | `…/comments` |
| `tag` | `list`, `show`, `create`, `update`, `delete` | `/projects/{p}/tags` |
| `sprint` | `list`, `show`, `create`, `update`, `delete`, `activate`, `close`, `assign <id> --wi <ID>…`, `unassign <id> --wi <ID>…` (`--wi` repeatable, at least one; sent as `wiids` in the given order, repeats included, so the server reports them, FR-SPR-027) | `/projects/{p}/sprints`, `…/sprints/{id}/assign`, `…/unassign` ([bulk assignment](web-api.md#bulk-assignment)) |
| `release` | `list`, `show`, `create`, `update` (no `--releaseddt`: only `release` sets it, FR-REL-013, FR-REL-014, FR-REL-019), `delete`, `release`, `assign <id> --wi <ID>…`, `unassign <id> --wi <ID>…` (as for `sprint`, FR-REL-024) | `/projects/{p}/releases`, `…/releases/{id}/assign`, `…/unassign` |
| `board` | `list`, `show` (`--sprint`, `--release`), `cards` (`--column`, `--sprint`, `--release`, `--after`, `--limit`), `create`, `update`, `delete`, `move <id> --wi --to [--from] [--anchor <wiid> --place before\|after]` (`--from` optional: without it the server uses the card's column, FR-KBN-029, and refuses an ambiguous one, FR-KBN-030; positioned move, FR-KBN-026; `--anchor` and `--place` both or neither; neither: bottom of the column, FR-KBN-021; prints the moved Work Item, FR-KBN-028), `reorder` | `/projects/{p}/boards…` ([board column pages](web-api.md#board-column-pages)) |
| `gantt` | `show` (`--sprint`, `--release`) | `/projects/{p}/gantt` |
| `audit` | `list` | `/projects/{p}/audit` |
| `user` | `show` (`id` and `display`; never the IdP subject, FR-IDN-027), `photo` (`--out <path>`: writes the WebP file and prints `{"path": …}`) | `/users/{id}`, `/users/{id}/photo` (FR-AUTH-027) (B) |
| `auth` | `login [--code <code#state>]`, `setup-token`, `logout`, `status` ([below](#login)) | `/oauth/authorize` (browser), `/api/v1/oauth/token`, `/api/v1/me`, `/api/v1/me/token` |
| `schema` | (none) | local |
| `device-id` | `show` | local: prints the device's `DEVICE-ID`, the one the consent page shows for `planner auth login` (FR-AUTH-032) |
| `config` | `set-server` | local. `set-token` is removed: the CLI accepts no credential entered by hand (FR-AUTH-045). |

Absent by FR-CLI-006: token list, revocation of any token but the CLI's own (`auth logout`), credential entry by hand, project create/delete, user (de)activation, administrator status, profile edits, central audit log. Membership search is present (FR-CLI-006 as amended, FR-ACC-019).

Users are designated by the user `id` in arguments and output (FR-IDN-026).

List commands accept `--after`, `--limit` and `--order` and return the API's `{"items", "next"}` unchanged ([web-api.md](web-api.md#pagination)).

## Help and schema

- `--help` on any command: text, one line of purpose, then arguments with types and defaults. No examples longer than one line.
- `planner schema` prints one JSON document: for each command, its path (`["wi","create"]`), purpose, arguments (name, type, required, default, allowed values, repeatable), the output shape, and the problem `code` values it can return ([web-api.md](web-api.md#business-rule-codes)). It needs no server and no credentials. It is generated from the clap definition [S32] plus a static table of codes, so it cannot drift from the parser. (Generation method: B.)
- Per-verb codes and shapes added by rmp #206 (P): `wi list` declares no new code: a server refusal of its filters is `VALIDATION_FAILED`, already a common code, and the field codes `MALFORMED` are in `field_codes`; `sprint assign` and `sprint unassign` declare `SPR_BULK_REFUSED`, `release assign` and `release unassign` `REL_BULK_REFUSED`, each with output shape `BulkAssignment` (`{"changed", "unchanged"}`) and the `failures` codes of [web-api.md](web-api.md#bulk-assignment) in `api_codes`; `board move` declares `KBN_SOURCE_AMBIGUOUS` and `KBN_CARD_NOT_ON_BOARD` besides its closing-rule codes, output shape `WorkItemDetail` instead of `{}`; `audit list` keeps `Page<AuditEntry>`, whose shape gains `changes`; `board list` keeps `Page<Board>`, whose `BoardColumn` shape carries the whole `Tag` (W13). The value name `DATETIME_MS` of `wi create` and `wi update --starteddt` has the format `YYYY-MM-DDTHH:MM:SS[.sss]Z` in `planner schema` (`format_of`); `DATETIME` keeps `YYYY-MM-DDTHH:MM:SSZ`.
- Code catalogues of `planner schema` (U, 2026-12-04): `api_codes` (server problem codes); `token_codes`, separate, one entry per token-endpoint refusal of [web-api.md](web-api.md#token-endpoint) with `code`, `error`, `status` 400, `exit` (3 for `invalid_grant` and `invalid_client`, 2 for `invalid_request`), `requirement` and `meaning`; `local_codes`. `common_codes.refresh` lists the refusals any command using the stored `login` token can meet on a refresh: `REFRESH_INVALID`, `REFRESH_REUSED`, `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH`. `common_codes.local` excludes the login-only local codes (`LOGIN_*`); `auth login` declares all seven, `auth setup-token` all but `LOGIN_SUPERSEDED` and `LOGIN_NOT_PENDING`; both also declare the code-exchange refusals (`INVALID_REQUEST`, `AUTH_CLIENT_INVALID`, `AUTH_CODE_INVALID`, `AUTH_CODE_EXPIRED`, `AUTH_PKCE_MISMATCH`, `IDN_DEACTIVATED`).
- `planner --version` prints `{"version": "<semver>"}` on stdout and exits 0: every output of the CLI is JSON (C4). `--help` alone stays text. (U, 2026-12-04, rmp #133)

## Output

| Stream | Content | By |
|--------|---------|----|
| stdout | On success, exactly one JSON value: the API response body, unchanged; on a 204 with no body ([web-api.md](web-api.md#decisions) W8), `{}`. | U (stream: B; 204: U, 2026-12-02) |
| stderr | On failure, exactly one JSON object: the problem details from the server, unchanged except the `detail` of an authentication failure ([Authentication hints](#authentication-hints)); a [synthesized problem](#non-problem-failure-responses) when a failure response's body is not one; or, for a local failure, a local problem. One exception: `auth login` and `auth setup-token` first write one line `{"event": "login_url", "url": …, "browser_opened": true\|false}` ([Login](#login)), before their result or failure; a failure then adds its problem as a second line. | U (stream: B; `login_url` line: U, 2026-12-04) |

A reader that closes the stdout pipe (`planner … | head -1`) is not a failure: the rest of the output is dropped, nothing is written to stderr, and the process exits with the command's own exit code (U, 2026-12-04).

Local problem: `{"title", "status", "detail", "code"}`. `status` holds the process exit code of [Exit codes](#exit-codes), not an HTTP status: a local failure has none. Rejected: an HTTP-like status; omitting `status`. (U, 2026-12-04, rmp #133)

| Local `code` | Exit | By |
|--------------|------|----|
| `USAGE` | 2 | B |
| `INSECURE_URL` | 2 | B |
| `TOKEN_MISSING` | 3 | U (2026-12-04, rmp #132); `detail` names `planner auth login` (FR-AUTH-063) |
| `TOKEN_INVALID` | 3 | U (2026-12-04): `PLANNER_TOKEN` is not `plnr_st_` followed by exactly 43 characters of `[A-Za-z0-9_-]` (FR-AUTH-045) |
| `DEVICE_ID_MISSING` | 8 | U (2026-12-04): `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` |
| `DEVICE_ID_INVALID` | 8 | U (2026-12-04): `PLANNER_DEVICE_ID` does not match `[A-Za-z0-9]{24}` (FR-AUTH-013) |
| `LOGIN_REFUSED` | 3 | P: the user refused on the consent page (FR-AUTH-035) |
| `LOGIN_TIMEOUT` | 3 | P: 10 minutes passed (FR-AUTH-066) |
| `LOGIN_SUPERSEDED` | 3 | P: another `auth login` replaced the pending login while this one waited |
| `LOGIN_REQUEST_INVALID` | 2 | P: the server answered the authorization request with an `error` other than `access_denied` |
| `LOGIN_CODE_MALFORMED` | 2 | P: a pasted or `--code` value that is not `<code>#<state>` |
| `LOGIN_STATE_MISMATCH` | 2 | P: its `state` is not the pending login's (FR-AUTH-056) |
| `LOGIN_NOT_PENDING` | 2 | P: `--code` with no pending login, or one older than 10 minutes (FR-AUTH-055, FR-AUTH-066) |
| `NETWORK` | 7 | B |
| `CONFIG_UNREADABLE` | 8 | B |
| `CONFIG_PERMISSIONS` | 8 | B |
| `IO_ERROR` | 8 | B |
| `SERVER_URL_MISSING` | 8 | U (2026-12-04, rmp #129) |

`TOKEN_MISSING` and `TOKEN_INVALID` are also server codes ([web-api.md](web-api.md#status-mapping)); the CLI uses the same codes. When they occur: [Configuration and credentials](#configuration-and-credentials).

### Token endpoint failures

A refusal of `POST /api/v1/oauth/token` is an RFC 6749 error body, not a problem ([web-api.md](web-api.md#token-endpoint), W9). The CLI writes on stderr a problem built from it with exactly the members `title` (the reason phrase of the HTTP status), `status` (the HTTP status), `detail`, `code` (the body's `code`, else its `error`) and `requirement` (omitted when the body has none); the body's `request_id` is not copied. `detail`: for `invalid_grant`, the hint of [Authentication hints](#authentication-hints); otherwise `error_description`, else `The token endpoint refused the request.` Exit: 3 for `invalid_grant` and `invalid_client`, 2 for `invalid_request` and `unsupported_grant_type`, otherwise from the HTTP status. A response that is neither a 200 token response nor a 4xx RFC 6749 body (403 `HTTPS_REQUIRED`, 429, 5xx) is printed as any API failure. (U, 2026-12-04)

### Authentication hints

C14. On every 401 whose body is a JSON object, whatever its `code`, on a refused refresh (`invalid_grant`), and on `TOKEN_MISSING`, the CLI replaces `detail` with one sentence naming the command to run, chosen by the credential it sent: the stored `login` token → `planner auth login` (FR-AUTH-063, FR-AUTH-069); `PLANNER_TOKEN` → `planner auth setup-token` (FR-AUTH-068, FR-AUTH-069). `TOKEN_MISSING`, raised with no credential, names `planner auth login`. Every other member is unchanged. The CLI never starts a login on its own (FR-AUTH-063). (U, 2026-12-04)

### Non-problem failure responses

A non-2xx response whose body is not a problem object (for example an HTML page from a proxy) is replaced on stderr by a synthesized problem: `status` the HTTP status, `title` its reason phrase, `code` `NETWORK`; the exit code follows the HTTP status ([Exit codes](#exit-codes)). Rejected: a new `UPSTREAM_ERROR` code. (U, 2026-12-04, rmp #132)

Date-times are printed as the API returns them, in UTC with `Z` (FR-PLT-007): `starteddt`, `closeddt` and audit `createddt` with three fractional digits, every other date-time in whole seconds (W15, FR-PLT-009). Output is passed through unchanged, the new members included: the `changes` of audit entries, the `columns` of a board list, the `WorkItemDetail` of `board move`, the `{"changed", "unchanged"}` of a bulk assignment, and, on stderr, the `failures` and `columns` members of a refusal ([Output](#output)). (P, rmp #206)

## Exit codes

| Code | Meaning | From |
|------|---------|------|
| 0 | Success | 2xx |
| 2 | Usage: invalid arguments, or the server refused the input | parse error; server URL that does not parse; 400, 413, 422, any other 4xx |
| 3 | Authentication | 401; no token configured; token endpoint `invalid_grant` or `invalid_client`; login refused, timed out or superseded |
| 4 | Permission | 403 |
| 5 | Not found | 404 |
| 6 | Business rule or conflict | 409 |
| 7 | Network or server | connection failure, timeout, 408, 429, 5xx (including 503), 1xx, 3xx, any other status |
| 8 | Local failure: configuration unreadable or invalid, no server URL configured, file permissions too open or not settable, local I/O error | CLI |

Mapping of 400/422 to 2 and of 429 to 7: B. Mapping of 413 to 2 and of 408 and 503 to 7: U (2026-12-01). Exit code 8: U. A non-`https`, non-loopback server URL is a usage error (2, `INSECURE_URL`) (B). Statuses the table does not name: any other 4xx → 2; 1xx, 3xx and any other status → 7 (U, 2026-12-04, rmp #132). A 3xx reaches this mapping because the CLI follows no redirect ([Configuration and credentials](#configuration-and-credentials), Transport).

## Configuration and credentials

| Item | Rule | By |
|------|------|----|
| File | `config.toml` in `ProjectDirs::config_dir()` [S54]: Linux `$XDG_CONFIG_HOME/planner` or `$HOME/.config/planner` [S45]; macOS `$HOME/Library/Application Support/<project path>`; Windows `{FOLDERID_RoamingAppData}\<project path>\config` (`%APPDATA%`). If no home directory can be determined (`from` returns `None` [S54]), the CLI exits with 8. | Per-platform location: U. Format: B. Crate: B |
| Protection | Linux and macOS: directory mode 0700, file mode 0600; the CLI refuses to read credentials from a file readable by group or others. Windows (unsupported, C10): the CLI sets on the directory and the file a protected DACL (inheritance off) whose only entry grants the current user access, using `windows-sys` 0.61.2 (`SetEntriesInAclW`, `SetNamedSecurityInfoW` with `SE_FILE_OBJECT`, `GetNamedSecurityInfoW`) [S59]; it refuses to read credentials from a file whose DACL grants access to anyone else. Refusal on any platform: exit 8, `CONFIG_PERMISSIONS`. The same rules apply to `config.lock`. | U (Unix modes, Windows ACL rule); crate: B |
| Contents | `server_url`, `device_id`; the `login` token: `access_token`, `access_expires`, `refresh_token`, `refresh_expires` (RFC 3339 UTC, from the token endpoint's `access_expiresdt` and `expiresdt`); the table `pending_login`: `state`, `code_verifier`, `created`; `completed_state` ([Login](#login)). macOS (future scope, C13): the four credential keys live in the Keychain instead ([below](#credential-storage-and-refresh)). Written in this order, absent keys omitted: `server_url`, `device_id`, `access_token`, `access_expires`, `refresh_token`, `refresh_expires`, `completed_state`, then the table `[pending_login]` (`state`, `code_verifier`, `created`), last because a TOML table follows the plain keys. Any other key makes the file invalid (exit 8, `CONFIG_UNREADABLE`), except a legacy `token` key, from before the CLI login, which is accepted, ignored and removed at the next write: central migration 2 revoked every such token ([database-schema.md](database-schema.md#central-migration-2-cli_login)). | U (keys and order: 2026-12-04) |
| `DEVICE-ID` | 24 characters from `[A-Za-z0-9]`, drawn with the operating system's CSPRNG (FR-AUTH-013), generated when the CLI runs and finds none, and written to the file (FR-AUTH-012); an existing value is reused (FR-AUTH-021). Never `GUI` (FR-AUTH-016; the pattern excludes it). The `DEVICE-ID` generated for a setup token follows the same rule and is never written (FR-AUTH-058). | U |
| Overrides | `PLANNER_SERVER_URL` replaces `server_url`. `PLANNER_TOKEN`, when set and non-empty, supplies a setup token; `PLANNER_DEVICE_ID` then supplies its `DEVICE-ID`, sent in place of `device_id` (FR-AUTH-014, FR-AUTH-061). `PLANNER_DEVICE_ID` applies only together with `PLANNER_TOKEN` and is ignored otherwise: it is the one exception to "the `DEVICE-ID` has no override". With `PLANNER_TOKEN` set, the stored `login` token is ignored and never refreshed (FR-AUTH-061). Checks, in this order: `PLANNER_DEVICE_ID` absent → `DEVICE_ID_MISSING`; not `[A-Za-z0-9]{24}` → `DEVICE_ID_INVALID`; only then `PLANNER_TOKEN` not `plnr_st_` + 43 characters of `[A-Za-z0-9_-]` → `TOKEN_INVALID` ([Output](#output); order and format: U, 2026-12-04). | U (2026-12-04) |
| Missing values | No usable credential (neither `PLANNER_TOKEN` nor a stored `refresh_token`): exit 3, `TOKEN_MISSING`, except `auth status` ([Login](#login)). No server URL in the file and no `PLANNER_SERVER_URL`: exit 8, `SERVER_URL_MISSING`. Rejected: `CONFIG_UNREADABLE` for a missing server URL. | U (2026-12-04, rmp #129, #132) |
| Transport | Every request sends `X-Device-Id` and, except the token endpoint, `Authorization: Bearer` ([security.md](security.md#request-authentication)). The server URL MUST be `https`, except that `http` is accepted when the host is `127.0.0.1`, `::1` or `localhost`. A server URL that fails this scheme and host policy: exit 2, `INSECURE_URL`; one that is not a URL at all: exit 2, `USAGE`. Rejected: `CONFIG_UNREADABLE` for either. | U (URL refusals: U, 2026-12-04, rmp #132) |
| Redirects | Not followed: `reqwest` `redirect::Policy::none()` ("does not follow any redirect" [S133]; the default follows up to 10 [S133]). A redirect is never part of `/api/v1`, and following one could carry the token to another origin. A 3xx is a failure ([Exit codes](#exit-codes)). | Implemented in `planner-cli` `client.rs`, rmp #132; recorded by U, 2026-12-04 |
| Server certificate | Verified through `reqwest`'s `rustls` feature (C8), which uses `rustls-platform-verifier` 0.7.1; on Linux that verifier loads its roots with `rustls-native-certs` 0.8.5 [S150]. On Linux, a private CA for the server is trusted by setting `SSL_CERT_FILE` (a PEM file) or `SSL_CERT_DIR` (directories); when either is set, the roots come only from those locations, not from the system store [S150]. The CLI has no setting of its own for it. The [e2e harness](testing.md#end-to-end-cli-tests) relies on it. | Behaviour of the TLS stack [S150]; recorded by U, 2026-12-06 |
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
| macOS (future scope) | neither `SSH_CONNECTION` nor `SSH_TTY` is set | `/usr/bin/open <url>`, as on Linux; its behaviour is not confirmed in the official documentation (TOQ-048) |
| Windows (unsupported, C10) | neither `SSH_CONNECTION` nor `SSH_TTY` is set (whether Windows OpenSSH sets them is not confirmed, TOQ-048) | `CoInitializeEx(NULL, COINIT_APARTMENTTHREADED \| COINIT_DISABLE_OLE1DDE)`, then `ShellExecuteW(NULL, "open", url, NULL, NULL, SW_SHOWNORMAL)`, success when it returns more than 32 [S139, S144]; `windows-sys` features `Win32_System_Com`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`. A process argument is never built from the URL, so no shell parses it. |

The URL is built by the CLI from `server_url` and generated values only. The `$BROWSER` variable is not read.

### `auth logout`

FR-AUTH-042. Under the lock: with no stored `login` token, print `{"revoked": false}`, exit 0. Otherwise refresh first when the access credential is absent, its expiry unknown, or it expires within 60 s (the Proactive refresh rule [below](#credential-storage-and-refresh)), then `DELETE /api/v1/me/token` once ([Wire format](#wire-format)); a 401 is not followed by a refresh or a retry. `revoked` is `true` on 204 and `false` on any other outcome: a refused refresh, a network failure, and a missing or invalid server URL (no request is sent) included. The stored credentials are removed in every case, and the result `{"revoked": true|false}` is printed with exit 0. `PLANNER_TOKEN` is neither used nor affected (FR-AUTH-042). (U, 2026-12-04)

### `auth status`

FR-AUTH-064 (U, 2026-12-04). Always exit 0 except a local failure (8), a network or server failure (7), and, with a credential to check, a missing server URL (8, `SERVER_URL_MISSING`) or one that is not a URL or not allowed (2, `USAGE` or `INSECURE_URL`). Without a credential, or with a `PLANNER_TOKEN` that is not a setup token, no request is sent and the server URL is not checked. The credential is chosen as for any command (`PLANNER_TOKEN` first, with the checks of [Overrides](#configuration-and-credentials)); a refresh is made if needed. (Server URL failures: U, 2026-12-04)

| Case | stdout |
|------|--------|
| No credential | `{"logged_in": false, "server_url", "device_id"}` |
| Credential unusable: refresh refused, or `GET /api/v1/me` refused with 401 | `{"logged_in": false, "server_url", "device_id", "kind", "reason": "<code>", "run": "planner auth login" \| "planner auth setup-token"}`; `reason` is the server's code (for example `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `TOKEN_EXPIRED`) |
| `PLANNER_TOKEN` not a setup token | The same object with `kind` `setup-token`, `reason` `TOKEN_INVALID`, `run` `planner auth setup-token`; exit 0 (U, 2026-12-04) |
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
| macOS (future scope, not implemented) | One Keychain generic password, service `planner`, account `credentials`, whose value is the JSON object `{"access_token", "access_expires", "refresh_token", "refresh_expires"}`: `set_generic_password` writes it, `generic_password` reads it, `delete_generic_password` removes it, and `errSecItemNotFound` means "no credential" [S143]. The file keeps `server_url`, `device_id`, `pending_login` and `completed_state`. Migration: credential keys found in the file are written to the Keychain, then removed from the file. A Keychain failure is a local failure (exit 8, `CONFIG_UNREADABLE`). Logout deletes the item. (U, 2026-12-04) |
| Lock | `config.lock` in the configuration directory, created owner-only (Linux: mode 0600) and never deleted (U, 2026-12-04); `File::lock` blocks until the lock is free and the lock goes when the process ends [S138]. Held while refreshing, completing a login, logging out and writing `pending_login`; never while waiting for a login. |
| Proactive refresh | Before a request, when the stored access credential is absent, `access_expires` is absent or unreadable, or `access_expires` ≤ now + 60 s. |
| Dates | `access_expires`, `refresh_expires` and `pending_login.created` are compared with the clock through a built-in parser, with no new crate (C11): it accepts `YYYY-MM-DDTHH:MM:SS[.fraction]Z` (`T` and `Z` in either case; the fraction ignored; second 60 read as the next second) and treats any other text, or an impossible date, as unreadable: an unreadable `access_expires` forces a refresh, an unreadable `created` makes the pending login expired. The CLI writes `YYYY-MM-DDTHH:MM:SSZ`. (U, 2026-12-04) |
| Reactive refresh | On a 401 `TOKEN_EXPIRED`: one refresh, then the request is sent once more. Any other 401 is not refreshed. |
| Refresh | Take the lock, re-read the stored credentials. If the stored `access_token` differs from the one that expired and is still valid, another process refreshed: use it. Otherwise `POST /api/v1/oauth/token` with `grant_type=refresh_token` ([Wire format](#wire-format)), write the new credentials, release the lock. This keeps a refresh credential from being presented twice by this device (FR-AUTH-053). |
| Refresh refused | `invalid_grant`: the stored credentials are removed and the command fails with exit 3 ([Token endpoint failures](#token-endpoint-failures)); no login is started (FR-AUTH-063). A network failure keeps the credentials (exit 7). |
| Setup token | Never refreshed; a 401 fails with exit 3 and the `planner auth setup-token` hint (FR-AUTH-068, FR-AUTH-069). |
