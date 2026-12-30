---
title: WEB API
status: draft
last-reviewed: 2026-12-29
related: [architecture.md, security.md, cli.md, data-integrity-and-concurrency.md, database-schema.md, domain-model.md, ../functional-spec/overview.md, ../functional-spec/closing-rules.md, ../functional-spec/work-items.md, ../functional-spec/users-and-identity.md, ../functional-spec/sprints.md, ../functional-spec/releases.md, ../functional-spec/cli.md, ../functional-spec/cli-authentication.md, ../functional-spec/actors-and-roles.md, ../functional-spec/audit-log.md, ../functional-spec/project-views.md, ../functional-spec/kanban-boards.md]
---

# WEB API

## Overview

REST over HTTPS (NFR-ARCH-003), JSON, under `/api/v1`. It serves the CLI and other token clients (FR-PLT-003, FR-AUTH-024). This file fixes the conventions and the resource map, not every field schema: request and response bodies carry the functional field names of each entity. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| W1 | Base path `/api/v1`. | A breaking change gets a new prefix; clients pinned to `v1` keep working. | U |
| W2 | Errors are RFC 9457 problem details [S38] with two extension members: `code` (stable, machine-readable) and `requirement` (the ID the refusal enforces). | Agents branch on `code`, not on prose (NFR-USE-001). Extension members are allowed, and clients ignore those they do not know [S38 §3.2]. | U |
| W3 | Every paged list, on every interface, is read by `limit` and `offset` and gives its `total`; this is the one standard form of pagination ([Pagination](#pagination)). No cursor exists. | FR-PLT-023…026: a client derives the number of pages and reaches any page directly, which a cursor does not allow. Rejected: the keyset cursor of 2026-11-23 (`after`, `next`), stable under concurrent writes and of constant cost at any depth; both properties are given up ([index coverage](#index-coverage), Cost of an offset). | U (2026-12-27); parameter and member names, `limit` and `offset` echoed: P, rmp #232 |
| W4 | Date-times RFC 3339 UTC with `Z`; dates `YYYY-MM-DD`; colours `#RRGGBB` upper case on output. The date-times of FR-PLT-009 carry milliseconds (W15). | FR-PLT-005, NFR-DATA-001, FR-TAG-013, FR-TAG-015; [S39]. | U (milliseconds: P, rmp #206) |
| W5 | `/api/v1` contains exactly the operations FR-CLI-005 gives the CLI, plus the reads, options and operations the functional specification or the user requires of the WEB API and the CLI only (FR-KBN-027, FR-KBN-028; the short forms of the bulk edit, W11). WEBSITE-only operations (FR-CLI-006, FR-AUTH-045, FR-IDN-007) are WEBSITE routes, not API resources. | FR-AUTH-024 holds by construction: no token can reach an excluded operation. | B (API-only reads and options: P, rmp #206; short forms kept: coordinator default, OQ-241) |
| W6 | Projects are addressed by name in paths. | Names are unique and immutable (FR-PRJ-006, FR-PRJ-007) and are what agents know. | B |
| W7 | The WEBSITE routes mirror the `/api/v1` resource paths without the prefix, plus the WEBSITE-only routes, as listed in [WEBSITE routes](#website-routes): pages for lists and details, create and edit forms as htmx fragments at `…/new` and `…/{id}/edit`, home `/` = the current project's Overview, else the project list page ([WEBSITE routes](#website-routes)). The administrator user search (FR-ACC-021) is WEBSITE-only. | One path per resource for both interfaces; W5 keeps the WEBSITE-only operations out of `/api/v1`. | U (2026-12-01; home: FR-PRJ-017, B, coordinator, 2026-12-03) |
| W8 | `/api/v1` success statuses: a `POST` that creates a resource returns 201 with the JSON body and a `Location` header holding the new resource's `/api/v1` path (for example `/api/v1/projects/{p}/workitems/{id}`), with the name of the project as the project has it, whatever spaces the request put around it; any other operation that returns data returns 200, the card move included (W12); an operation that returns nothing (every `DELETE`, the blocking-link `PUT` and `DELETE`, the column order) returns 204 with no body. | One rule per class of operation. On a 204 the CLI still prints one JSON value ([cli.md](cli.md#output)). | U (2026-12-02; card move 200: P, rmp #206, FR-KBN-028) |
| W9 | `POST /api/v1/oauth/token` follows the OAuth 2.0 wire format: form-encoded request, RFC 6749 JSON success and error bodies [S135 §4.1.3, §5.1, §5.2, §6], with the W2 members `code`, `requirement`, `request_id` added to its errors. It is the one exception to W2 ([CLI login endpoints](#cli-login-endpoints)). | Other WEB API clients log in under the CLI's rules (FR-AUTH-024) and can then use standard OAuth 2.0 client libraries; agents still branch on `code`. | P (members as implemented: U, 2026-12-04) |
| W10 | Superseded on 2026-12-10 by W21. It gave the Work Item list the filters `kind` (repeatable), `title` and `state` besides `sprint`, `release` and `parent`. | FR-VIEW-028…033, deprecated. | P (rmp #206) |
| W11 | Bulk assignment is one `POST` per target and direction: `…/sprints/{id}/assign`, `…/sprints/{id}/unassign`, `…/releases/{id}/assign`, `…/releases/{id}/unassign`, body `{"wiids": […]}`. Each is a short form of the bulk edit (W25), with its rules and its answer ([Bulk edit](#bulk-edit)). | FR-SPR-025…029, FR-REL-022…026. An action path like `/activate` and `/release`; a separate resource keeps the single assignment of the Work Item `PATCH` unchanged (FR-SPR-029, FR-REL-026). | P, rmp #206 (rule of the bulk edit: U, 2026-12-28, OQ-239; short forms kept: coordinator default, OQ-241) |
| W12 | The card move returns 200 with the moved card's Work Item as `GET …/workitems/{id}` returns it; `from` is optional ([Card move](#card-move)). | FR-KBN-028, FR-KBN-029, FR-KBN-030. | P (rmp #206) |
| W13 | A board's `columns`, in the board list and in the `POST` and `PATCH` responses, carry the whole tag of each tag column, in the form of the tag resource. | FR-KBN-027. One board representation for every operation that returns a board's configuration. | P (rmp #206) |
| W14 | An audit entry carries `changes`: for a `modify` entry, an array of change objects in a fixed field order per entity ([Audit entries](#audit-entries)). | FR-AUD-017…021. | P (rmp #206) |
| W16 | Every refusal identifies its rule (FR-PLT-010): a constraint violation mapped to a business-rule code carries that code's own `detail` ([Constraint refusal details](#constraint-refusal-details)); a refusal whose requirement names data carries it in an extension member ([Errors](#errors)). | Agents tell refusals apart by `code` and read the named data without parsing prose (NFR-USE-001). | P, 2026-12-08 (member names: coordinator, 2026-12-08) |
| W17 | The three membership operations accept the user as a user `id` or an `email` in the same place: the member `user` of the `POST` body (JSON number or string) and the path segment `{user}` (digits only, or anything else). The business layer resolves the `email` after the permission check ([Member designation](#member-designation)). | FR-CLI-018…020. One designator per operation keeps the current body member and path; the `id` form is unchanged, so existing clients keep working. A separate `email` member would need a second path form for `PATCH` and `DELETE`. | Server-side resolution: coordinator, 2026-12-08, reported as the user's decision. Shape: P, 2026-12-08 |
| W18 | A refusal because of the caller's project role is 403 `FORBIDDEN`, requirement FR-ACC-024, with `caller_role` and `required_role`, also when the caller holds no role in an existing active project; only a project that does not exist or is not active is 404 `NOT_FOUND` ([Status mapping](#status-mapping)). | FR-ACC-024; OQ-117 rejected reporting the project as not found. Reverses the rule that a project the caller cannot read is indistinguishable from a missing one: an authenticated caller can now learn that a project name exists. | FR-ACC-024: U, 2026-12-09. Members: coordinator, 2026-12-09 |
| W19 | A card move whose given `from` does not hold the card is 400 `VALIDATION_FAILED`, one `errors` entry `NOT_IN_COLUMN` on `from` with `work_items` ([Card move](#card-move)), as a reorder that names a card outside the column. | FR-KBN-031 names the card and the condition; one code for "a named card is not in the named column". Reverses the 404 `NOT_FOUND` of 2026-12-02. | FR-KBN-031: U, 2026-12-09. Code and member: P, 2026-12-09 (member name: coordinator) |
| W20 | A Work Item's `assignee` is a member of the Work Item resource: output `{"id", "display"}` or `null`; input in the `POST` body (create) and the `PATCH` body (assign: user `id` or `email`; unassign: `null`), with no dedicated endpoint. The `assignee` token of the filter also takes an `email` on `/api/v1` ([Work Item filter](#work-item-filter), W21). | FR-WI-027…038, FR-VIEW-040. The `PATCH` already sets and clears single-valued references (`parent`, `sprint`, `release`: omitted unchanged, `null` clears), and FR-WI-029 gives assignment the permission of a modification; a dedicated endpoint would duplicate the response, the audit path and the locking of the `PATCH`. The `email` form serves the CLI arguments of FR-CLI-018 and is resolved by the server, as W17, because the permission check precedes the resolution (FR-WI-032) and the filter may name a user no longer in the project (FR-VIEW-040), whom no read open to every role can resolve. | P, rmp #217 |
| W21 | One filter grammar for the Work Item list and the board reads, on `/api/v1` and the WEBSITE: keys `<field>` (`=`), `not[<field>]` (`!=`), `or[<field>]` (`\|\|`) and `search`; values are ids, tag written forms, kind literals and case-sensitive special values; one canonical serialisation; each rule refused with its own field code ([Work Item filter](#work-item-filter)). | FR-VIEW-035…048, FR-KBN-034. GitLab's key style (OQ-123); repeated keys as W10; one serialiser makes addresses, column pages and the remembered-board cookie agree (FR-VIEW-048, FR-KBN-064). | P, rmp #223 |
| W22 | A board read gives each column `count`, `wip_limit` and `wip_exceeded`; the board list gives each column `wip_limit` and `wip_exceeded`; `PATCH …/boards/{id}/columns/{column_id}` with `{"wip_limit": n \| null}`, `n` a number or its text, sets or clears a tag column's limit ([Board column pages](#board-column-pages)). | FR-KBN-035…039. A column resource, not a member of the board's `tags` array: `tags` stays an array of ids (W13), and one change is one audit entry (FR-KBN-039). | P, rmp #223 |
| W23 | `POST …/workitems` takes `tags`, an array of tags, each by its `id` or its written form (W24, FR-WI-039); the column order takes, instead of `wiids`, one `wiid` with `place` `start` or `end` (FR-KBN-043) ([Resource map](#resource-map), [Board column pages](#board-column-pages)). | FR-WI-039, FR-KBN-043. `place` is the member name of the move's position (FR-KBN-026). | P, rmp #223 |
| W24 | Every request of `/api/v1` that designates a tag takes its `id` or its written form, and the business layer resolves it ([Tag designation](#tag-designation)). | FR-TAG-021. A tag then has the same rules and the same order of refusals however it is given, and the CLI holds no rule about tags (LA36). | Coordinator default, 2026-12-27 (OQ-236) |
| W25 | `POST /projects/{p}/workitems/bulk` is the bulk edit. It answers 200 whenever the operation was not refused as a whole, also when some or all Work Items were refused; `outcome`, the first member, says which ([Bulk edit](#bulk-edit)). | FR-VIEW-104, FR-VIEW-105; W8: an operation that returns data returns 200, and the operation itself was done. The WEBSITE answers with the same status. Rejected: 207, which no other route uses and which clients read as any other 2xx; 409, which means that nothing changed. | P, rmp #298 (operation in the WEB API: U, 2026-12-28, OQ-239; content of the result: coordinator default, OQ-240) |
| W26 | Every board that `/api/v1` returns has the member `base`: `{"name", "tags": [<tag id>, …]}`, its name and the tags of its tag columns in order. A `PATCH` with `name` or `tags` passes it back unchanged as `base` ([Board column writes](#board-column-writes)). | FR-KBN-068, FR-KBN-083. A body member compared by content, so a WIP limit or a card move does not make it stale, and the same input as the WEBSITE form. Rejected: `ETag` with `If-Match`: a board read also changes with its cards, and the list gives several boards. | P, rmp #299 (protection in the WEB API: U, 2026-12-28, OQ-239; `base` mandatory: coordinator default, OQ-242) |
| W15 | The date-times of FR-PLT-009 (`starteddt`, `closeddt`, audit `createddt`) are returned as `YYYY-MM-DDTHH:MM:SS.sssZ`, always three fractional digits; every other date-time keeps whole seconds ([Representation](#representation)). | FR-PLT-009, FR-WI-026, FR-AUD-020; RFC 3339 `time-secfrac` [S39 §5.6]. A fixed width makes the text order equal the time order. | P (rmp #206) |

## Authentication

Every request carries `X-Device-Id` and, except `POST /api/v1/oauth/token`, `Authorization: Bearer <access credential or setup token>` ([security.md](security.md#request-authentication)). Cookies are ignored. Every response carries `X-Request-Id` ([operations.md](operations.md#observability)).

## Representation

| Aspect | Rule | By |
|--------|------|----|
| Body | `application/json`, UTF-8. Errors `application/problem+json` [S38 §3]. | U |
| Field names | The functional names (`kind`, `title`, `desc`, `parent`, `planstart`, `closeddt`, `sprint`, `release`, `wiid`, `author`, …). Column differences are internal ([domain-model.md](domain-model.md)). | B |
| Ids | JSON numbers. | B |
| Date-time | Every date-time but those of the next row: `YYYY-MM-DDTHH:MM:SSZ`, whole seconds [S39 §5.6]. Input with another offset or with a fraction is refused (400), so no value is silently converted or truncated. | Format: U. Refusal: B |
| Date-time, FR-PLT-009 | `starteddt`, `closeddt` and audit `createddt` (W15). Output: `YYYY-MM-DDTHH:MM:SS.sssZ`, exactly three fractional digits, `.000` included. Input (`starteddt` only; the others are system fields): the whole-second form; the same with `.` and 1 to 3 digits (`.25` is 250 ms); or `YYYY-MM-DDTHH:MM`, that whole minute (FR-WI-012). Each with or without `Z`. Four or more fractional digits, or another offset, are refused with 400 `VALIDATION_FAILED`, code `MALFORMED`, requirement FR-WI-026, so no value is truncated. | P (rmp #206; whole minute: P, rmp #295) |
| Date | `YYYY-MM-DD` (`full-date`) [S39 §5.6]. | U |
| Dates accepted | Every date and date-time input accepts the UTC dates from 1000-01-01 to 9999-12-31, both in full (FR-PLT-037). Any other is 400 `VALIDATION_FAILED`, code `OUT_OF_RANGE`, requirement FR-PLT-037, with `accepted` ([Errors](#errors)). A year of more than four digits, which a date control of a browser can send, is after the last date when the rest is of the form. An offset other than `Z` is refused before, as above. | Range: coordinator, OQ-246; code: P, rmp #301 |
| Colour | Input `#RRGGBB` in either case; output upper case. | U |
| Absent optional value | `null`, never `""` (FR-PLT-006). | B |
| Update | `PATCH`: an omitted member is unchanged; `null` clears an optional member, and on one that cannot be cleared it is refused with 400 `VALIDATION_FAILED`, `REQUIRED` on the member, requirement FR-PLT-006, as an empty text is (FR-PLT-038): Work Item `kind`, `title`, `desc`; comment `text`; tag `name`; Sprint `name`, `startdt`, `enddt`; Release `name`; board `name`; member `role`. `base` of a board: FR-KBN-083, also when nothing else changes. `null` is still as absent in `tags` of a board, of which FR-PLT-038 says nothing, and in `starteddt_stored`, which is no field of the Work Item. Text is trimmed before validation (FR-PLT-006). System fields (`id`, `closeddt`, `author`, `createddt`, `editeddt`) are refused as input (FR-WI-013, FR-CMT-011). | B |
| Users | A user is designated by the user `id` (`users.id`, FR-IDN-025, FR-IDN-026): member `user`, comment `author`, Work Item `assignee`, audit `user`, search results. Input exceptions: the membership operations (W17, [Member designation](#member-designation)) and the Work Item `assignee` and assignee filter (W20, [Work Item assignee](#work-item-assignee)) also take an `email`; every output designates the user by `id`. Wherever a user appears, the body gives `id` and `display` (FR-IDN-021); `display` is `null` when the user has neither `displayname` nor `name`, with no text substituted (FR-IDN-031). The IdP subject (`idp_subject`) is never returned by any `/api/v1` resource (FR-IDN-027). | U |

## Pagination

W3. **Standard form** (U, 2026-12-27): every paged list, present or future, takes `limit` and `offset` and returns its `total`; on the WEBSITE it shows the one shared [pagination block](architecture.md#pagination-block). A new list uses both as they are and defines no pagination of its own. The only exception is the presentation of a board column on the WEBSITE, which loads on scroll instead of showing the block (FR-PLT-033); its reads follow this section. Rules without another mark: P, rmp #232.

| Aspect | Rule |
|--------|------|
| Parameters | `limit`, `offset`, `order` (`asc` default, `desc`; when none is given, the business layer decides: `desc` for the lists of tokens and, on the WEBSITE, for the audit logs, FR-AUTH-072, FR-AUD-023; not on the cards of a column, which have one order). Each at most once: a repeated one is 400 `INVALID_REQUEST`. `after` is an unknown parameter: 400 `INVALID_REQUEST`, or `UNKNOWN_FIELD` on a filtered read ([Work Item filter](#work-item-filter), [Sprint and Release filter](#sprint-and-release-filter), [Tag and member filter](#tag-and-member-filter), [Audit filter](#audit-filter), [Project and board search](#project-and-board-search)). |
| `limit` | Whole number from 1 to 1000, `MAX_PAGE_LIMIT`; default 100, `DEFAULT_PAGE_LIMIT`, or 50, `DEFAULT_CARD_LIMIT`, for the cards of a board column (FR-PLT-024, FR-PLT-033). The constants are in `planner-business-contracts`, with `PAGE_SIZES` (50, 100, 500, 1000), the sizes that the WEBSITE offers. `planner_api_types::limits` repeats the first three for the CLI (`PAGE_LIMIT_MAX`, `PAGE_LIMIT_DEFAULT`, `CARD_LIMIT_DEFAULT`), compared by `planner-server/tests/integration/limits.rs` (LA36). (Values: coordinator defaults, OQ-249, OQ-253; the four sizes: U, 2026-12-29, OQ-248; constants: coordinator, 2026-12-29, rmp #307) |
| `offset` | Whole number of at least 0; default 0. No upper limit: a value above 2⁶⁴ − 1 is read as 2⁶⁴ − 1, so it gives the empty result of FR-PLT-025, not a refusal. |
| Refusals | 400 `VALIDATION_FAILED`, one `errors` entry per parameter refused, all together, each with `field`, `value` (the text as given), `code` and `requirement` FR-PLT-024. Not a whole number (an optional `-` and digits `0`–`9`), for example `x`, `1.5` or empty: `MALFORMED`. A whole number outside the range (`limit` 0 or 1001, `offset` -1): `OUT_OF_RANGE`. The application layer passes both as text and the business layer parses them (LA10), as for `order`; the WEBSITE passes its `limit` in the same way, and states a page in the place of `offset` ([List pages](#list-pages), Page size). The order read comes back in the output (`ResultPage::order`), and the addresses of the other pages of the WEBSITE carry that one. (P, rmp #302) |
| `order` | A value other than `asc` or `desc` is refused with 400 `VALIDATION_FAILED`, one `errors` entry `{"field": "order", "code": "MALFORMED", "requirement": "W3"}`. (U, 2026-12-02) |
| Response | `{"items": […], "total": n, "limit": n, "offset": n}`. `total`: the elements that satisfy the filter and that the caller may consult, whatever the interval (FR-PLT-025). `limit` and `offset`: the values applied, defaults included, so one response tells an agent the number of pages (⌈`total` / `limit`⌉) and whether more follow (`offset` + `limit` < `total`). An `offset` ≥ `total` gives `[]` and the true `total`, status 200. |
| Order | Every order ends in a unique key, so each element has one position (FR-PLT-026): the project listing by `name` (unique, FR-PRJ-006); the cards of a column by `(position, work_item_id)`; the tags by (`name`, `value`) (unique, BR-TAG-002) and the members by name to display, then user `id` ([Tag and member filter](#tag-and-member-filter)); the boards by name, letter case ignored, then `id` ([Project and board search](#project-and-board-search)); the users of `/admin/users` as the members; every other list by its `id`. `desc` reverses it. |
| Consistency | `items` and `total` of one response come from one snapshot of the database ([layered-architecture.md](layered-architecture.md#capability-traits) R1). Two responses are two snapshots: an element that enters or leaves the list between them can appear twice or not at all (FR-PLT-026). |
| Scope | Every list resource. Not paged: the Gantt view, the user searches (first 20 and `more`), the switchers, the blocks of the Overview page, the project list page, the Work Items on the pages of a Sprint and of a Release (FR-PLT-023). |

### Project listing

`GET /api/v1/projects` lists the readable projects ordered by project name, ascending, by code point (FR-PRJ-011), not by id, under the [Project and board search](#project-and-board-search). (U, 2026-12-03, rmp #198) The administrator project page `/admin/projects` has the same order and another operation, `IProjectService::administered_projects` ([business-outputs.md](business-outputs.md#administration); FR-PRJ-024), which `/api/v1` does not offer (FR-AUTH-047).

| Aspect | Rule |
|--------|------|
| Order | The order of `ProjectSwitcher.projects` ([business-outputs.md](business-outputs.md#caller-and-projects)); `order=desc` reverses it. A token's listing holds the projects where the token's user holds a role, in the same order; an administrator's token lists no project where the administrator holds no role (FR-AUTH-046, [security.md](security.md#authorisation)). |
| Interval | The business layer reads the caller's role rows and every active project, sorts and filters them in memory, takes `total` from the list that is left and returns its interval `[offset, offset + limit)`. No index serves the order and none is needed. |

### Board column pages

Cards are ordered by `(position, work_item_id)` (FR-KBN-015), not by id. (U)

- `GET /projects/{p}/boards/{id}` returns the board's columns, each with `cards`, its first page (offset 0, limit 50, the default of a column) in the [Pagination](#pagination) form, and (W22) `count`: the number of cards of the column under the filter, every page counted (FR-KBN-035), equal to `cards.total`; `wip_limit`: the tag column's limit, `null` without one and for `open` and `closed`; `wip_exceeded`: `count` > `wip_limit`, `false` without a limit (FR-KBN-037). It takes no `limit`, `offset` or `order`.
- `GET /projects/{p}/boards/{id}/columns/{column_id}/cards?offset=N&limit=N` returns an interval of the column's cards in card order, with `total` equal to the column's `count` (FR-PLT-033). Without `limit`, 50 cards; at most 1000. It takes no `order`.
- The filter ([Work Item filter](#work-item-filter)) applies to every page, to `total` and to `count`, `open` and `closed` included (FR-KBN-034): an offset counts the cards that satisfy it.
- The WEBSITE chooses the offset of each load by [architecture.md](architecture.md#board-page), Offset of a load.
- `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (W22; level W, role `owner`, FR-KBN-016): `/api/v1` body `{"wip_limit": <number, or its text> | null}`, WEBSITE form field `wip_limit`, passed on as given. `null` or an empty text clears the limit. Refusals, the same on both paths, 400 `VALIDATION_FAILED`, field `wip_limit`, requirement FR-KBN-036: `open` or `closed` column, `NOT_SETTABLE`; a value that is not a whole number in digits, as for every other field ([Field numbers](#field-numbers)), `MALFORMED`: `+5`, `1e2`, `5.0`, and a number that a signed 64-bit integer does not hold, which JSON gives with an exponent; below 1 or above 65,535 (D33), `OUT_OF_RANGE`; member absent, `REQUIRED`. A JSON type other than number, string or `null` is 400 `INVALID_REQUEST`; a column not on the board is 404 `NOT_FOUND`. Success: 200 with the board in the form of the board list (W13, W22); the WEBSITE answers the column header fragment. A change appends one `modify` `board` entry with the `wip_limit` change object ([Audit entries](#audit-entries)); an unchanged value appends none (FR-KBN-039).
- `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` names any subset of the column's cards in their new relative order (`/api/v1` member `wiids`, an array of `wiid`s; absent is the empty array; WEBSITE: [Request bodies](#website-routes)): the named cards take, in that order, the places in the column's order that those same cards occupied, and every other card keeps its place in the column's order. The column's positions are then renumbered `1…n` in the column's order, so the stored position of a card not named can change ([database-schema.md](database-schema.md#project-database-planner_project), `board_cards.position` growth). A card not in the column, or a card named twice, refuses the whole request with 400 `VALIDATION_FAILED` (FR-KBN-025): one `errors` entry `{"field": "wiid", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-025", "work_items": […]}` listing every named `wiid` not in the column, and one entry `{"field": "wiid", "code": "REPEATED", "requirement": "FR-KBN-025", "duplicates": […]}` listing every card of the column named more than once; each array ascending, without repeats; a `wiid` outside the column is listed in `work_items` only ([Errors](#errors); P, 2026-12-09). A `column_id` not on the board is 404 `NOT_FOUND`, requirement FR-KBN-025. The rule is the same for `/api/v1` and the WEBSITE. (U, 2026-12-01; renumbering: U, 2026-12-02)
- The same `PUT` MAY instead name one card and a place (W23, FR-KBN-043): `/api/v1` members `wiid` and `place` (`start` or `end`, exact, lower case). The WEBSITE form has the one field `wiid` for both forms: one `wiid` with `place` is this one; several with `place` are passed on as `wiids` with `place`; without `place`, one or more are `wiids`. The card goes first or last in the column's order, the whole column considered whatever the client loaded, then the column is renumbered `1…n` as above, under the same locks ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)), and audited as a reorder (FR-KBN-015). Refusals, 400 `VALIDATION_FAILED`, requirement FR-KBN-043: `wiid` without `place`, field `place`, `REQUIRED`; `place` without `wiid`, field `wiid`, `REQUIRED`; another `place`, `MALFORMED`; a card not in the column, `NOT_IN_COLUMN` with `work_items`. `wiids` together with `wiid` or `place` is refused by the business layer, the same on both paths: field `wiids`, `MALFORMED`, and `REQUIRED` on the one of `wiid` and `place` that is missing (FR-KBN-043, LA35; coordinator default, OQ-237). A card already first (`start`) or last (`end`) is a no-op ([No-op requests](#resource-map)).
- `POST /projects/{p}/boards/{id}/moves` MAY name a position in the target column (FR-KBN-026) with two optional members, given together or not at all, the same for `/api/v1` (JSON) and the WEBSITE (form fields):

  | Member | Value | Refusal (400 `VALIDATION_FAILED`, requirement FR-KBN-026, before any lock) |
  |--------|-------|------------------|
  | `anchor` | The neighbour's `wiid`, an unsigned 32-bit integer like `wiid` | Given without `place`: field `place`, `REQUIRED`. Not such an integer: field `anchor`, `MALFORMED` ([Field numbers](#field-numbers)). |
  | `place` | `before` or `after`, exact, lower case | Given without `anchor`: field `anchor`, `REQUIRED`. Any other value: field `place`, `MALFORMED`. |

  An `anchor` that names no card of the target column when the move is applied, a Work Item that does not exist included, or that names the moved card, is not refused: the card goes to the bottom of the target column (FR-KBN-026). Placement and renumbering: [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance). `planner.js` derives the position from the drop ([WEBSITE routes](#website-routes), Board drag and drop). (`anchor`, `place` and their validation: no user decision; implemented in `6542be8`, rmp #195)
- `from` and the response of the move: [Card move](#card-move).

### Card move

W12. `POST /api/v1/projects/{p}/boards/{id}/moves`, body `{"wiid", "to", "from"?, "anchor"?, "place"?}`. (P, rmp #206)

| Case | Outcome |
|------|---------|
| `wiid` or `to` missing | 400 `VALIDATION_FAILED`, one `errors` entry per missing member, code `REQUIRED`, requirement UC-KBN-001 |
| `wiid` names no Work Item of the project | 404 `NOT_FOUND` |
| `from` or `to` names no column of the board | 404 `NOT_FOUND`, requirement UC-KBN-001, by which the WEBSITE says that the column is no longer on the board (FR-PLT-010) |
| `from` given, card not in it | 400 `VALIDATION_FAILED`, one `errors` entry `{"field": "from", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-031", "work_items": [<wiid>]}`. Nothing changes (W19; P, 2026-12-09) |
| `from` absent, card in exactly one column of the board | that column is the source (FR-KBN-029) |
| `from` absent, card in two or more columns (FR-KBN-005) | 409 `KBN_SOURCE_AMBIGUOUS`, requirement FR-KBN-030, with the extension member `columns`: the columns holding the card, in board order, each in the column form of [W13](#decisions) (`id`, `kind`, `tag`, `wip_limit`, `wip_exceeded`; W22). Nothing changes. |
| `from` absent, card in no column of the board | 409 `KBN_CARD_NOT_ON_BOARD`, requirement FR-KBN-030. Nothing changes. Unreachable while BR-KBN-004 holds; kept as the safeguard FR-KBN-030 requires. |
| Source equal to `to`, given or inferred | No-op: nothing changes, no audit entry ([No-op requests](#resource-map)) |
| Move applied, or no-op | 200, the Work Item as `GET …/workitems/{id}` returns it (`WorkItemDetail`: the Work Item's members, `tags`, `blocked_by`, `blocks`), read in the move's transaction after its writes (FR-KBN-028) |

The source is inferred under the move's locks ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations), Card move). The WEBSITE answers a move with the places of the card, not with the Work Item ([WEBSITE routes](#website-routes)): FR-KBN-028 binds the WEB API and the CLI only.

## Errors

Problem members: `type` omitted (it then means `about:blank` [S38 §3.1]), `title` (HTTP reason phrase), `status`, `detail` (one human sentence), `code`, `requirement` (when a requirement applies), `request_id`, and for validation `errors`: `[{"field", "code", "requirement"}]`; an entry also carries `value`, the refused input as given, where the requirement says the refusal names one input value (FR-VIEW-036; P, rmp #206; FR-PLT-024, `limit` and `offset`). An entry whose refusal names Work Items carries them as an array of ids instead, not as `value`: `work_items` on `NOT_IN_COLUMN` (FR-KBN-025, FR-KBN-031) and `duplicates` on `REPEATED` of a reorder (FR-KBN-025) or of a bulk operation (FR-VIEW-102) (P, 2026-12-09; names: coordinator). An entry `LIMIT_EXCEEDED` carries `limit`, the limit exceeded, as an integer: of the filter (FR-VIEW-044; P, rmp #223), or 100 Work Items (FR-VIEW-098). An entry `OUT_OF_RANGE` of a date or a date-time carries `accepted`, the first and the last date accepted: `{"from": "1000-01-01", "to": "9999-12-31"}` (FR-PLT-037; name: P, rmp #301). Further extension members, each present on its problem only, always (an empty array included), never on another (W16):

| Member | Problem | Content | Requirement |
|--------|---------|---------|-------------|
| `columns` | `KBN_SOURCE_AMBIGUOUS` | [Card move](#card-move) | FR-KBN-030 |
| `child_kind` | `WI_PARENT_NOT_ALLOWED` | String: the Work Item literal of the child's `kind` ([domain-model.md](domain-model.md#enumerations)) | FR-WI-016 |
| `allowed_parent_kinds` | `WI_PARENT_NOT_ALLOWED` | Array of the Work Item literals allowed as the child's parent under BR-WI-014, in FR-WI-001 order; `[]` for a kind that never has a parent (BR-WI-016). Example: `task` → `["userstory", "defect", "refactoring", "spike"]` | FR-WI-016 |
| `open_children` | `CLS_OPEN_CHILDREN` | Array of the ids of every open child, ascending, as read under the S locks of the check ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)) | FR-CLS-001 |
| `blocking_issues` | `CLS_BLOCKED_BY_OPEN_ISSUE` | Array of the ids of every open Issue that blocks the Work Item, ascending, read likewise | FR-CLS-001 |
| `matching_users` | `ACC_USER_AMBIGUOUS` | Array of the user ids of every active user whose `email` matches, ascending; nothing else about them | FR-CLI-020 |
| `open_items` | `SPR_OPEN_ITEMS`, `REL_OPEN_ITEMS` | Array of the ids of every open Work Item assigned to the Sprint or Release, ascending, as read under the S locks of the check | FR-SPR-009, FR-REL-005 |
| `active_sprint` | `SPR_ALREADY_ACTIVE` | Integer: the id of the Sprint that is `active` ([Business-rule codes](#business-rule-codes), FR-SPR-008) | FR-SPR-008 |
| `parent` | `CLS_PARENT_CLOSED`, `CLS_NEW_PARENT_CLOSED` | Integer: the id of the closed parent, read under the S lock of the check ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)): of the Work Item created or reopened (`CLS_PARENT_CLOSED`), or the Work Item given as the new parent (`CLS_NEW_PARENT_CLOSED`) | FR-CLS-002, FR-CLS-005 |
| `closed_items` | `CLS_BLOCKS_CLOSED_ITEM` | Array of the ids of every closed Work Item the Issue blocks, ascending; no open one | FR-CLS-003 |
| `closed_sprint`, `released_release` | `CLS_REOPEN_FROZEN`, `WI_DELETE_FROZEN` | Each an integer or `null`: the id of the Work Item's Sprint when it is closed, of its Release when it is released, as read under the S locks of the check; both members always present, `null` for the one that does not apply | FR-CLS-006, FR-WI-024 |
| `closed_sprint` | `SPR_ASSIGNMENT_FROZEN` | Integer or `null`: the id of the Work Item's current Sprint when it is closed (a removal, or a move out of it); `null` when the refusal is an assignment to a closed Sprint of a Work Item whose current Sprint is not closed or that has none (coordinator, 2026-12-09). Read under the S locks of the check. The same member, by the same rule, on an entry of `refused` ([Bulk edit](#bulk-edit)) | FR-SPR-020 |
| `released_release` | `REL_ASSIGNMENT_FROZEN` | As `closed_sprint` of `SPR_ASSIGNMENT_FROZEN`, for the Work Item's current Release when it is released; also on an entry of `refused` | FR-REL-015 |
| `assigned_items` | `SPR_HAS_ITEMS`, `REL_HAS_ITEMS` | Array of the ids of every Work Item assigned to the Sprint or Release, open and closed, ascending, as read under the S locks of the check | FR-SPR-021, FR-REL-016 |
| `current_role` | `ACC_ALREADY_MEMBER` | String: the role the user already holds in the project, `owner`, `member` or `viewer`, as read under the S lock of the check | FR-ACC-025 |
| `caller_role`, `required_role` | `FORBIDDEN` with requirement FR-ACC-024 | `caller_role`: the caller's role in the project, `viewer`, `member` or `owner`, or `null` when the caller holds none. `required_role`: the least role, in the order `viewer`, `member`, `owner`, that permits the operation on the object ([Role refusals](#role-refusals)). Absent from a `FORBIDDEN` without that requirement | FR-ACC-024 |
| `user_id` | `NOT_FOUND` with requirement FR-ACC-023 or FR-WI-031; `WI_ASSIGNEE_INELIGIBLE` | Integer: the user `id` given, which designates no user ([Member designation](#member-designation), [Work Item assignee](#work-item-assignee)), or, on `WI_ASSIGNEE_INELIGIBLE`, the user who may not be assigned (P, rmp #217) | FR-ACC-023, FR-WI-030, FR-WI-031 |
| `filter_value` | `NOT_FOUND` with requirement FR-VIEW-045 | Object `{"field", "value"}`: the filter field (`assignee`, `tag`, `sprint`, `release`, `parent`) and the value as given, a string ([Work Item filter](#work-item-filter); P, rmp #223) | FR-VIEW-045 |
| `missing_tags` | `NOT_FOUND` with requirement FR-TAG-021, or FR-WI-039 at the creation of a Work Item | Array of strings: the values given, ids or written forms, that name no tag of the project, in the order given, without repeats. On a bulk edit, those of the first of `add_tags` and `remove_tags` that has one (P, rmp #295, #298) | FR-TAG-021, FR-WI-039 |
| `missing_reference` | `REFERENCE_NOT_FOUND` with requirement FR-VIEW-102 | Object `{"field", "value"}`: `sprint`, `release` or `parent` of a bulk edit, and the id given, a string (P, rmp #298) | FR-VIEW-102 |
| `bulk_progress` | A failure of the server (500, 503) after a bulk operation accepted a Work Item | What was done before it ([Bulk edit](#bulk-edit); P, rmp #298) | FR-VIEW-105 |
| `conflicting_tags` | `TAG_NAME_CONFLICT` with requirement FR-TAG-017 | Array of the written forms (`name` or `name::value`) of every tag to apply that has the `name` of another one, in byte order, as read under the S locks of the check (P, rmp #291) | FR-TAG-017 |
| `conflicting_items` | `TAG_NAME_CONFLICT` with requirement FR-TAG-018 | Array of the ids of every Work Item, open and closed, that would have two tags of the new `name`, ascending, as read under the S locks of the check (P, rmp #291) | FR-TAG-018 |

The `CLS_*` extension members are the same when a card move raises the code (FR-KBN-013, FR-KBN-014). (Members of 2026-12-09: names, coordinator; content, P. `current_role`: name, coordinator, for the user's decision FR-ACC-025.)

A problem the application layer raises itself, not from a `BusinessError` (for example `INVALID_REQUEST`, `HTTPS_REQUIRED`, `TOKEN_MISSING`, `RATE_LIMITED`, `PAYLOAD_TOO_LARGE`, `REQUEST_TIMEOUT`, `PROCESSING_TIMEOUT`, `CSRF_REJECTED`), carries no `requirement` member (U, 2026-12-02). The CLI maps statuses to exit codes ([cli.md](cli.md#exit-codes)). Mapping and codes: B, within the user's decision W2.

### Field-error codes

The `code` of each `errors` entry of a `VALIDATION_FAILED` response is one of this closed set (U, 2026-12-01). `requirement` is always set: the requirement of the field's rule, or of FR-PLT-006 for a value empty after trimming, or FR-PLT-024 for `limit` and `offset` and W3 for `order` ([Pagination](#pagination)), or DM6 for `releaseddt` at Release creation ([Resource map](#resource-map), Releases). Where a value type serves several fields (`Name200`, `LongText`), the business layer cites the requirement of the field refused. The business layer emits exactly these codes (`BusinessError`), and the application layer none; the WEBSITE derives each field's message from `code`, `field` and `requirement` ([architecture.md](architecture.md#field-messages)). The domain kinds are those of `planner-domain`: `ValueRule` of `ValueError` and the field-level variants of `EntityError`.

| `code` | Meaning | Comes from |
|--------|---------|------------|
| `REQUIRED` | A required value is missing, or text is empty after trimming | `ValueRule::Missing`; `anchor` or `place` of a card move given without the other (FR-KBN-026); `wiid` or `place` of a reorder given without the other (FR-KBN-043); `wip_limit` absent (FR-KBN-036); an empty or absent `wiids`, or no change (field `changes`), of a bulk operation, and its `state` given as `null` (FR-VIEW-102); a member of a `PATCH` that cannot be cleared given as `null` (FR-PLT-038); `base`, `base.name` or `base.tags` of a board change absent (FR-KBN-083) |
| `TOO_LONG` | Longer than the type's maximum (code points, or bytes for `LongText`); a photo file over 2 MiB | `ValueRule::TooLong`; the photo upload ([architecture.md](architecture.md#user-photo-storage); U, 2026-12-01), no domain kind |
| `TOO_SHORT` | A search term shorter than 2 code points after trimming | the user searches (FR-ACC-020, FR-ACC-021); no domain kind |
| `MALFORMED` | Not of the form the type requires (character set, pattern, colour, e-mail, date or date-time format) | `ValueRule::Malformed`; an input the business layer cannot parse in its documented format ([Representation](#representation), [WEBSITE routes](#website-routes)); a value that is not the number its field takes ([Field numbers](#field-numbers)); a card move `place` other than `before` or `after` (FR-KBN-026); a filter value of no form of its field, with `value` (FR-VIEW-036, [Work Item filter](#work-item-filter)); a WIP limit that is not a whole number (FR-KBN-036); a reorder `place` other than `start` or `end` (FR-KBN-043); a `limit` or `offset` that is not a whole number (FR-PLT-024), with `value`; a `starteddt` with more than three fractional digits (FR-WI-026) |
| `OUT_OF_RANGE` | A number or position outside the allowed range, or a date outside those accepted, with `accepted` (FR-PLT-037) | `ValueRule::OutOfRange`; `EntityError::BoardColumnIndexOutOfRange` (FR-KBN-023); a WIP limit below 1 or above 65,535 (FR-KBN-036); a `limit` outside 1–1000 or a negative `offset` (FR-PLT-024), with `value` |
| `END_BEFORE_START` | An end date earlier than its start date | `EntityError::SprintEndBeforeStart` (FR-SPR-017); `from` later than `to` in the [Audit filter](#audit-filter) (FR-AUD-024), one entry for each, with `value` |
| `REPEATED` | An entry given twice in a list | a card named twice in a reorder (FR-KBN-025), a Work Item named twice in a bulk operation (FR-VIEW-102), with `duplicates` |
| `NOT_A_PERMUTATION` | A column order that is not a permutation of the board's tag columns | `EntityError::BoardOrderNotPermutation` (FR-KBN-023). Unreachable through any write: the board's tag list is refused for a repeat (`KBN_DUPLICATE_COLUMN`, `planner-business` `boards.rs` `tag_columns`) before `Board::reorder_tag_columns` orders the columns, so the order is always a permutation; the code stays as the domain's safety net (LA22) and no client lists it ([cli.md](cli.md#command-codes)). (P, 2026-12-09) |
| `NOT_IN_COLUMN` | A reorder names a card that is not in the column, or a move names a source column that does not hold the card | FR-KBN-025, FR-KBN-031, FR-KBN-043, with `work_items`; no domain kind |
| `NOT_SETTABLE` | The field cannot be set by this operation | `releaseddt` in a Release `POST` or `PATCH` ([Resource map](#resource-map), Releases); no domain kind (U, 2026-12-02); `wip_limit` on `open` or `closed` (FR-KBN-036, `Board::set_wip_limit`); `column`, the removal or the move of `open` or `closed` (`EntityError::BoardFixedColumn`, FR-KBN-002) |
| `UNKNOWN_FIELD` | A filter key names no field of the view | FR-VIEW-036, FR-VIEW-042 ([Work Item filter](#work-item-filter)); FR-SPR-039, FR-REL-031 ([Sprint and Release filter](#sprint-and-release-filter)); FR-TAG-022, FR-ACC-028 ([Tag and member filter](#tag-and-member-filter)); FR-AUD-024 ([Audit filter](#audit-filter)); FR-PRJ-032, FR-KBN-085 ([Project and board search](#project-and-board-search)); no domain kind (P, rmp #223) |
| `OPERATOR_NOT_ALLOWED` | A filter operator, or a special value, the field does not take with it | FR-VIEW-036, FR-VIEW-039; FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024; no domain kind (P, rmp #223) |
| `SINGLE_VALUE` | More than one value where the filter allows one | FR-VIEW-038, FR-VIEW-041, FR-VIEW-042; FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024, FR-PRJ-032, FR-KBN-085; no domain kind (P, rmp #223) |
| `LIMIT_EXCEEDED` | More filter tokens or values, or more Work Items in a bulk operation, than allowed, with `limit` | FR-VIEW-044, FR-VIEW-098; no domain kind (P, rmp #223, #298) |

The other `EntityError` variants are not field errors: those with a code in [Business-rule codes](#business-rule-codes) map to it (409); `BoardColumnNotOnBoard` maps to `NOT_FOUND` and `TokenExpiryOutOfRange` to `INTERNAL` ([domain-model.md](domain-model.md#construction-and-change)). `ProjectInvalidTransition` and `SessionTouchBeforeCreation` arise only from system code paths, so they are defects: `INTERNAL` (500), logged at ERROR as LA22 states ([layered-architecture.md](layered-architecture.md#decisions)) (U, 2026-12-01).

### Board column writes

The same routes on the WEBSITE and on `/api/v1`, with the same business operations. Level W, role `owner` or platform administrator (FR-KBN-016). Each write is one transaction under the board configuration lock ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)), keeps the id, the card order and the WIP limit of every other column, and appends one `modify` `board` entry, none when nothing changes. (WEBSITE: U, 2026-12-27, OQ-166…168; WEB API and CLI: U, 2026-12-28, OQ-239; `base` mandatory and a neighbour that is no other tag column: coordinator defaults, OQ-242, OQ-243; field names and codes: coordinator, P, rmp #299)

| Write | WEBSITE form fields | `/api/v1` body | Effect and refusals |
|-------|---------------------|----------------|---------------------|
| `PATCH /projects/{p}/boards/{id}` (`Save`) | `name`; `columns=1` and repeated `tag` in the new order; `base=1`, `base_name`, repeated `base_tag` in order | `name`, `tags`, `base` (W26) | The name and the whole ordered list of tag columns. Neither: nothing changes and no `base` is needed. Refusals: below |
| `POST /projects/{p}/boards/{id}/columns` (`Create list`) | `tag` | `{"tag": <id, or written form>}` | One tag column after the last one. Missing or empty: 400 `VALIDATION_FAILED`, field `tags`, `REQUIRED`, FR-KBN-048. `KBN_DUPLICATE_COLUMN`, `KBN_TOO_MANY_COLUMNS` |
| `DELETE /projects/{p}/boards/{id}/columns/{column_id}` (`Remove list`) | none | none | That tag column is removed |
| `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` (drag) | `anchor` (column id), `place` (`before`, `after`) | `{"anchor": <column id>, "place": "before" \| "after"}` | That tag column goes immediately before or after the anchor; last when the anchor is the column itself or not a tag column of the board (FR-KBN-084). Missing field: `REQUIRED`; another value: `MALFORMED`; FR-KBN-070. The WEBSITE never sends the column as its own anchor |

| Aspect | Rule |
|--------|------|
| Starting configuration | `name` or `tags` without `base`: 400 `VALIDATION_FAILED`, field `base`, `REQUIRED`, FR-KBN-083. A `base` without one of its members: field `base.name` or `base.tags`, `REQUIRED`, FR-KBN-083. On `/api/v1`, another member in `base` or another JSON type: 400 `INVALID_REQUEST` |
| Comparison | The name and the ordered tag columns of the board as locked, with `base`. A difference is 409 `KBN_BOARD_CHANGED`, FR-KBN-068, and nothing changes; it comes after the field errors and before any refusal of the new tags or of a name already taken. Line breaks in the name are not compared: a browser rewrites them on submission. In `base.tags` a tag may be given by its written form; one that the project does not have makes the board different |
| Markers of the form | `columns=1` states that the `tag` fields are the whole list, also when there is none; a form with neither `columns` nor `tag` leaves the columns as they are, as `tags` absent does on `/api/v1`. `base=1` tells a form that states a `base` from one that states none; `base_name` or `base_tag` states it too, without the marker |
| Unknown tag | 404 `NOT_FOUND`, FR-TAG-021, `missing_tags`; 422 `REFERENCE_NOT_FOUND` only when the tag is deleted between its read and the write |
| Column not on the board | `DELETE` and `place`: 404 `NOT_FOUND`, requirement FR-KBN-070, whose message says that the column is no longer on the board (FR-PLT-010). `open` and `closed`: 400 `VALIDATION_FAILED`, field `column`, `NOT_SETTABLE`, FR-KBN-002 |
| Answer | `/api/v1`: 200 with the board as the board list gives it, for the four writes, the `DELETE` of a column included. WEBSITE: [WEBSITE routes](#website-routes) |

### Field numbers

FR-PLT-036. The value of a field that takes a number, such as an `id`, and that is neither empty nor such a number after trimming, is refused with 400 `VALIDATION_FAILED` and the `errors` entry `{field, "MALFORMED", requirement}`, on `/api/v1` and on the WEBSITE alike. The application layer passes the value on as given (LA10): a JSON number as its text, in which a fraction or an exponent leaves a fraction (`5.0` stays `5.0`, `1e2` is `100.0`); a JSON text and a form field as they are. So `"12"` is 12, and a JSON number too large, negative or with a fraction is `MALFORMED`. The business layer refuses it, together with the other field errors of the request. An element of a list that is empty or no number is `MALFORMED`, once for the list. 400 `INVALID_REQUEST` is left for another JSON type, `null` inside a list included. The `field` is the functional name of the member, so the entry resolves as any business entry does ([architecture.md](architecture.md#field-to-control)); the `requirement` is that of the field's rule. (Message beside the field: U, 2026-12-03, rmp #197. Refused by the business layer, on both paths: coordinator default, 2026-12-27, OQ-237. `field` and `requirement` per row: B)

The fields of the WEBSITE; a member or parameter of `/api/v1` that is the same field has the same `field` and `requirement`. A tag is no number: it takes an id or a written form ([Tag designation](#tag-designation)).

| Route | Form field | `field` | `requirement` |
|-------|------------|---------|---------------|
| `POST /projects/{p}/workitems`, `PATCH /projects/{p}/workitems/{id}` | `parent` | `parent` | FR-WI-015 |
| same | `sprint` | `sprint` | FR-SPR-010 |
| same | `release` | `release` | FR-REL-006 |
| same | `assignee` | `assignee` | FR-WI-028 |
| `POST /projects/{p}/members` | `user` | `user` | FR-ACC-009 |
| `POST /admin/projects` | `owner` (repeated) | `owners` | FR-ACC-015 |
| `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` | `anchor` | `anchor` | FR-KBN-070 |
| `POST /projects/{p}/boards/{id}/moves` | `wiid`, `from`, `to` | the same | UC-KBN-001 |
| same | `anchor` | `anchor` | FR-KBN-026 |
| `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` | `wiid` (repeated) | `wiid` | FR-KBN-025 |
| `POST /projects/{p}/workitems/bulk` | `wiid` (repeated) | `wiids` | FR-VIEW-102 |
| same | `parent`, `sprint`, `release`, `assignee` | the same | as in the first four rows |
| `GET /projects/{p}/workitems/new` | `parent` | `parent` | FR-WI-015 |
| `GET /projects/{p}/gantt` | `sprint`, `release` | the same | FR-VIEW-006 |

Every other form value, dates and date-times included, is passed in the same way (LA10; [WEBSITE routes](#website-routes), Request bodies).

### Status mapping

A `BusinessError` takes the status this table gives its `code`, otherwise the status of its kind ([layered-architecture.md](layered-architecture.md#contracts), LA33).

| Situation | Status | `code` |
|-----------|--------|--------|
| Request that cannot be read (P6): malformed JSON, unknown member, path or query parameter that does not parse, or that the route does not have (on every route: P, rmp #300); one given twice that takes one value; on the WEBSITE, the same for a field ([WEBSITE routes](#website-routes), Request bodies) | 400 | `INVALID_REQUEST` |
| Field value that is not the number its field takes ([Field numbers](#field-numbers)) | 400 | `VALIDATION_FAILED` |
| Photo over the decoder limits, `image::Limits` (FR-IDN-006; [architecture.md](architecture.md#user-photo-storage)): a refusal of the input, status fixed by the code (LA33) | 400 | `IMAGE_TOO_LARGE` (U, 2026-12-02) |
| Login callback without `code`, with an `error` parameter, with the pre-login cookie absent, undecryptable, expired or already used, or with a `state` or `nonce` that does not match ([security.md](security.md#oidc-login)) | 400 | `AUTH_LOGIN_INVALID` (U, 2026-12-02) |
| Field rule, refused by the business layer's validation (U, 2026-11-30), including a refused `limit` or `offset` ([Pagination](#pagination)) | 400 | `VALIDATION_FAILED` |
| Invalid authorization request of the CLI login ([security.md](security.md#authorization-request)), on the WEBSITE | 400 | `AUTH_REQUEST_INVALID` (P) |
| Token endpoint refusal ([CLI login endpoints](#cli-login-endpoints), W9) | 400 | `INVALID_REQUEST`, `AUTH_CLIENT_INVALID`, `AUTH_CODE_INVALID`, `AUTH_CODE_EXPIRED`, `AUTH_PKCE_MISMATCH`, `IDN_DEACTIVATED`, `REFRESH_INVALID`, `REFRESH_REUSED`, `REFRESH_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH` in an RFC 6749 error body (U, 2026-12-04) |
| Missing or invalid credential, device mismatch (FR-AUTH-011) | 401 | `TOKEN_MISSING`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH` |
| Insufficient project role, or no role in an existing active project, the caller being no session administrator: requirement FR-ACC-024, with `caller_role` and `required_role` ([Role refusals](#role-refusals)). Without requirement or those members: a token caller on a WEBSITE-only operation (FR-AUTH-024); any operation, read or write, platform or project, whose acting user is deactivated ([security.md](security.md#authorisation); U, 2026-12-02); a deactivated user's token gets 401 `TOKEN_REVOKED` instead, because token checks come first (FR-AUTH-029, [security.md](security.md#request-authentication)) | 403 | `FORBIDDEN` |
| Login of a deactivated user (FR-IDN-014; [security.md](security.md#oidc-login)) | 403 | `IDN_DEACTIVATED` (U, 2026-12-02) |
| Token request not received over HTTPS | 403 | `HTTPS_REQUIRED` |
| Project absent or not active, or entity absent | 404 | `NOT_FOUND`. An existing active project where the caller holds no role is 403 `FORBIDDEN` (W18). |
| Membership operation naming a user `id` of no user, after the permission check (FR-ACC-023, [Member designation](#member-designation)) | 404 | `NOT_FOUND`, requirement FR-ACC-023, `user_id`, `detail` "No user has user id <id>." |
| Assignment or creation naming an assignee `id` of no user, after the permission check (FR-WI-031) ([Work Item assignee](#work-item-assignee)) | 404 | `NOT_FOUND`, requirement FR-WI-031, `user_id`, `detail` "No user has user id <id>." (P, rmp #217) |
| Filter value naming no entity (FR-VIEW-045, [Work Item filter](#work-item-filter)) | 404 | `NOT_FOUND`, requirement FR-VIEW-045, `filter_value` (P, rmp #223) |
| A tag that the project does not have ([Tag designation](#tag-designation)) | 404 | `NOT_FOUND`, `missing_tags`, requirement FR-WI-039 at the creation of a Work Item, FR-TAG-021 elsewhere, `detail` "No tag of this project has the id or the written form <values>." (P, rmp #295) |
| Photo of an existing user who has no photo, or whose photo file is absent (FR-IDN-032; [architecture.md](architecture.md#user-photo-storage)) | 404 | `IDN_NO_PHOTO`, requirement FR-IDN-032, `detail` "The user has no photo.", raised by the business layer (LA13, LA23). A user who does not exist stays `NOT_FOUND`. |
| Business-rule refusal ([below](#business-rule-codes)) | 409 | rule code |
| Duplicate key 1062 [S26] | 409 | code of the unique index or, for a primary key (`PRIMARY`), of the table's primary key ([below](#business-rule-codes); [layered-architecture.md](layered-architecture.md#errors)), else `DUPLICATE` |
| FK `RESTRICT` 1451 [S26] | 409 | `SPR_HAS_ITEMS` / `REL_HAS_ITEMS` by FK name, else `IN_USE` |
| Referenced row missing 1452 [S26]; a Sprint, Release or parent of a bulk edit that does not exist, with `missing_reference` | 422 | `REFERENCE_NOT_FOUND` |
| Request body incomplete when the 30 s timer expires (P5) | 408 | `REQUEST_TIMEOUT` (U, 2026-12-01) |
| Request body over the route's limit (P5) | 413 | `PAYLOAD_TOO_LARGE` (U, 2026-12-01) |
| Rate limit | 429 | `RATE_LIMITED`, with `Retry-After` [S42] |
| Identity Provider unreachable, or its response invalid, during login, including at `GET /auth/login` ([security.md](security.md#oidc-login)) | 503 | `AUTH_IDP_UNAVAILABLE` (U, 2026-12-02) |
| Body complete, response not ready when the 30 s timer expires (P5) | 503 | `PROCESSING_TIMEOUT`, without `Retry-After` (U, 2026-12-01) |
| Deadlock 1213, snapshot conflict 1020 or lock wait timeout 1205 [S26], after the L4 retries | 503 | `RETRY_EXHAUSTED`, with `Retry-After: 1` |
| No pool connection within 2 s (DA7) | 503 | `POOL_EXHAUSTED`, with `Retry-After: 1` (code: B) |
| Auto-increment exhausted: error 167, SQLSTATE 22003 [S48] ([database-schema.md](database-schema.md#decisions) D2), reported as `DataError::IdSpaceExhausted` ([layered-architecture.md](layered-architecture.md#errors)) | 500 | `ID_SPACE_EXHAUSTED`; the `detail` names the entity, not the table: "No id is left for a new Work Item." |
| Any other failure, including a refusal by the data layer's input validation, a CHECK violation 4025 or an out-of-range value 1264 [S26]: each is a defect, logged at ERROR ([layered-architecture.md](layered-architecture.md#decisions) LA22; U, 2026-11-30) | 500 | `INTERNAL` |

### Business-rule codes

"service" in the column *Raised by* means the business layer ([layered-architecture.md](layered-architecture.md)). Codes are produced by the business layer as `BusinessError`; the application layer maps them to status and problem details and never raises a business-rule code itself.

| Requirement | `code` | Raised by |
|-------------|--------|-----------|
| BR-CLS-001 | `CLS_OPEN_CHILDREN`, with `open_children` | service |
| BR-CLS-002 | `CLS_BLOCKED_BY_OPEN_ISSUE`, with `blocking_issues` | service |
| FR-CLS-002 | `CLS_PARENT_CLOSED`, with `parent` | service |
| FR-CLS-003 | `CLS_BLOCKS_CLOSED_ITEM`, with `closed_items` | service |
| FR-CLS-004 | `CLS_LINK_TO_CLOSED_ITEM` | service |
| FR-CLS-005 | `CLS_NEW_PARENT_CLOSED`, with `parent` | service |
| FR-CLS-006 | `CLS_REOPEN_FROZEN`, with `closed_sprint`, `released_release` | service |
| FR-CLS-007 | `CLS_ALREADY_CLOSED` | service (type check) |
| FR-CLS-008 | `CLS_NOT_CLOSED` | service (type check) |
| FR-WI-010 | `WI_KIND_IMMUTABLE` | service |
| FR-WI-016 | `WI_PARENT_NOT_ALLOWED`, with `child_kind`, `allowed_parent_kinds` | service (type check); CHECK as safety net |
| FR-WI-009 | `WI_BLOCKER_NOT_ISSUE`, `WI_SELF_BLOCK` | service (type check); CHECK as safety net |
| FR-WI-017 (link already present) | `WI_LINK_EXISTS` | PK of `blockings` |
| FR-WI-023 | `WI_BLOCKING_CYCLE` | service |
| FR-WI-024 | `WI_DELETE_FROZEN`, with `closed_sprint`, `released_release` | service |
| FR-WI-030 (assignee without the `owner` or `member` role, or deactivated) | `WI_ASSIGNEE_INELIGIBLE`, with `user_id` | service, under the locks of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement) (P, rmp #217) |
| FR-SPR-007 | `SPR_INVALID_TRANSITION` | service |
| FR-SPR-008 | `SPR_ALREADY_ACTIVE`, with `active_sprint` | service, by a locking read through `uq_sprints_one_active` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)); the constraint stays as safety net (P, 2026-12-09) |
| FR-SPR-009 | `SPR_OPEN_ITEMS`, with `open_items` | service |
| FR-SPR-011 | `SPR_KIND_NOT_ALLOWED` | service (type check), before `SPR_ASSIGNMENT_FROZEN` in every operation: creation, edit and [bulk edit](#bulk-edit) with its short forms (coordinator default, OQ-235); CHECK as safety net |
| FR-SPR-016 | `SPR_NAME_TAKEN` | `uq_sprints_name` |
| FR-SPR-020 | `SPR_ASSIGNMENT_FROZEN`, with `closed_sprint` | service |
| FR-SPR-021 | `SPR_HAS_ITEMS`, with `assigned_items` | service, by a locking read of the Sprint's Work Items ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)); FK `fk_work_items_sprint` stays as safety net (P, 2026-12-09) |
| FR-SPR-022 | `SPR_FROZEN` | service |
| FR-SPR-023 | `SPR_DELETE_CLOSED` | service |
| FR-REL-005 | `REL_OPEN_ITEMS`, with `open_items` | service |
| FR-REL-007 | `REL_KIND_NOT_ALLOWED` | service (type check), before `REL_ASSIGNMENT_FROZEN`, as `SPR_KIND_NOT_ALLOWED`; CHECK as safety net |
| FR-REL-012 | `REL_NAME_TAKEN` | `uq_releases_name` |
| FR-REL-014 | `REL_UNRELEASE` | service |
| FR-REL-015 | `REL_ASSIGNMENT_FROZEN`, with `released_release` | service |
| FR-REL-016 | `REL_HAS_ITEMS`, with `assigned_items` | service, by a locking read of the Release's Work Items; FK `fk_work_items_release` stays as safety net (P, 2026-12-09) |
| FR-REL-018 | `REL_DATE_IN_FUTURE` | service |
| FR-REL-019 | `REL_FROZEN` | service |
| FR-REL-020 | `REL_DELETE_RELEASED` | service |
| FR-TAG-006 | `TAG_ALREADY_APPLIED` | PK of `work_item_tags` |
| FR-TAG-007 | `TAG_DUPLICATE` | `uq_tags_name_value` |
| FR-TAG-017 (a creation or a bulk edit that names two tags of one `name` to apply), FR-TAG-018 (a changed tag `name` that gives a Work Item two tags of one `name`) | `TAG_NAME_CONFLICT`, with `conflicting_tags` or `conflicting_items` | service, under the locks of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#one-tag-of-each-name). One code, since both keep BR-TAG-003; `requirement` tells them apart (P, rmp #291) |
| FR-KBN-020 | `KBN_DUPLICATE_COLUMN` | `uq_board_columns_tag` |
| FR-KBN-022 | `KBN_NAME_TAKEN` | `uq_boards_name` |
| FR-KBN-024 | `KBN_TOO_MANY_COLUMNS` | service (type check) |
| FR-KBN-068 (a change of the name or of the tag columns of a board that changed since the configuration it started from, on every interface, [Board column writes](#board-column-writes)) | `KBN_BOARD_CHANGED` | service, under the X lock of the write ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)) |
| FR-KBN-013, FR-KBN-014 | the `CLS_*` code of the failed rule, with its extension member | service |
| FR-KBN-021 (position bound) | `KBN_POSITION_EXHAUSTED` | service ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)) |
| FR-ACC-025 (already a member, FR-ACC-002) | `ACC_ALREADY_MEMBER`, with `current_role` | service, after the permission check, by an S locking read through `uq_project_roles` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)); the constraint stays as safety net (P, 2026-12-09) |
| FR-ACC-014, FR-IDN-018 (deactivation of a last owner; U, 2026-12-02) | `ACC_LAST_OWNER` | service |
| FR-ACC-016, FR-IDN-020 (removal of administrator status from, or deactivation of, the last active administrator) | `ACC_LAST_ADMIN` | service (U, 2026-12-02) |
| FR-ACC-018, on `POST /admin/projects` owners only (FR-ACC-015) | `ACC_NO_PROFILE` | service. A membership operation (FR-ACC-009) naming a user `id` of no user is `NOT_FOUND`, FR-ACC-023 (P, 2026-12-09) |
| FR-CLI-020 (an `email` that matches more than one active user) | `ACC_USER_AMBIGUOUS`, with `matching_users` | service ([Member designation](#member-designation), [Work Item assignee](#work-item-assignee)) (P, 2026-12-08) |
| FR-ACC-022 | `ACC_USER_DEACTIVATED` | service, under the S lock on the target user's row ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)) (U, 2026-12-02) |
| FR-IDN-028 | `IDN_ALREADY_DEACTIVATED` | service (type check) |
| FR-IDN-029 | `IDN_NOT_DEACTIVATED` | service (type check) |
| FR-AUTH-028 | `AUTH_ALREADY_REVOKED` | service (type check) |
| FR-KBN-030 (omitted source column in two or more columns) | `KBN_SOURCE_AMBIGUOUS` | service, under the move's column locks (P, rmp #206) |
| FR-KBN-030 (omitted source column, card in no column) | `KBN_CARD_NOT_ON_BOARD` | service (P, rmp #206) |
| FR-SPR-026 (unassignment of a Work Item that is in another Sprint) | `SPR_NOT_ASSIGNED`, only on an entry of `refused` ([Bulk edit](#bulk-edit)) | service (coordinator default, OQ-241) |
| FR-REL-023 (unassignment of a Work Item that is in another Release) | `REL_NOT_ASSIGNED`, only on an entry of `refused` ([Bulk edit](#bulk-edit)) | service (coordinator default, OQ-241) |

A rule enforced by a PK, UNIQUE or FK constraint reports the same code whether the service refuses it or the database raises 1062, 1451 or 1452 [S26]. A rule backed by a CHECK or a column range is always refused by the service; the database refusal is a defect (`INTERNAL`, [above](#status-mapping)). Field rules that are not refusals of a state transition (for example FR-SPR-017, FR-WI-025) are `VALIDATION_FAILED` entries carrying their requirement.

### Constraint refusal details

W16, FR-PLT-010. The `detail` of a refusal mapped from a constraint violation (1062, 1451, 1452 [S26]; [Status mapping](#status-mapping)) is the text of its `code` below. Every code the constraint mapping can return has a row; no business-rule code takes a shared text. `KBN_DUPLICATE_COLUMN` has the text of its service refusal, so both paths give one `detail`. The generic codes keep their texts: they serve only constraints that no requirement names. (P, 2026-12-08)

| `code` | `detail` |
|--------|----------|
| `ACC_ALREADY_MEMBER` | The user already holds a role in this project. The service raises it with `current_role`; the 1062 path is unreachable while the locking read precedes the insert, and, if reached, carries no `current_role` and is logged at ERROR as a defect. |
| `SPR_ALREADY_ACTIVE` | Another Sprint of this project is already active; close it before activating this one. The service raises it with `active_sprint`; the 1062 path is unreachable while the locking read precedes the update, and, if reached, carries no `active_sprint` and is logged at ERROR as a defect. |
| `SPR_NAME_TAKEN` | Another Sprint of this project already has this name (letter case and accents are ignored). |
| `SPR_HAS_ITEMS` | Work Items are assigned to this Sprint, so it cannot be deleted; unassign them first. The service raises it with `assigned_items`; the 1451 path is unreachable while the locking read precedes the delete, and, if reached, carries no `assigned_items` and is logged at ERROR as a defect. |
| `REL_NAME_TAKEN` | Another Release of this project already has this name (letter case and accents are ignored). |
| `REL_HAS_ITEMS` | Work Items are assigned to this Release, so it cannot be deleted; unassign them first. The service raises it with `assigned_items`, as `SPR_HAS_ITEMS`. |
| `WI_LINK_EXISTS` | The Issue already blocks this Work Item. |
| `TAG_DUPLICATE` | Another tag of this project already has this name and value. |
| `TAG_ALREADY_APPLIED` | The Work Item already has this tag. |
| `KBN_NAME_TAKEN` | Another board of this project already has this name (letter case and accents are ignored). |
| `KBN_DUPLICATE_COLUMN` | The board already has a column for that tag. |
| `DUPLICATE` | A row with the same key already exists. |
| `IN_USE` | The row is still referenced. |
| `REFERENCE_NOT_FOUND` | A referenced row does not exist. |

## Resource map

Prefix `/api/v1`; `{p}` = project name. Level: **R** = read, which every role gives; **W** = read and write, which `member` and `owner` give ([security.md](security.md#authorisation), FR-ACC-003…005). Role: the extra role requirement, if any ([security.md](security.md#authorisation)). FR references are the functional operations served. Every `GET` that returns a list takes `limit`, `offset` and `order` and returns a page ([Pagination](#pagination)), whether or not its row names them.

| Resource | Methods | Level | Role | Serves |
|----------|---------|-------|------|--------|
| `/projects` | GET (`search`, [Project and board search](#project-and-board-search); `limit`, `offset`, `order`): projects where the token's user holds a role, by name, [Project listing](#project-listing) | R | — | FR-PRJ-001, FR-PRJ-011, FR-PRJ-032 |
| `/projects/{p}` | GET | R | — | FR-PRJ-010 |
| `/projects/{p}` | PATCH (`desc`) | W | `owner` | FR-PRJ-010 |
| `/projects/{p}/members` | GET (`role`, `search`, [Tag and member filter](#tag-and-member-filter); `limit`, `offset`, `order`): items `{"user": {"id", "display"}, "email", "role"}`, `email` `null` when absent | R | — | FR-ACC-001, FR-ACC-027, FR-ACC-028 |
| `/projects/{p}/members` | POST (`user`: user `id` or `email`, W17; `role`) | W | `owner` | FR-ACC-009, FR-ACC-018, FR-CLI-018…020 |
| `/projects/{p}/members/{user}` | PATCH (`role`), DELETE; `{user}`: user `id` or `email` (W17) | W | `owner` | FR-ACC-009, FR-ACC-014, FR-CLI-018…020 |
| `/projects/{p}/workitems` | GET (the filter, [Work Item filter](#work-item-filter); `limit`, `offset`, `order`) | R | — | FR-VIEW-002, FR-VIEW-035…046 |
| `/projects/{p}/workitems` | POST (optional `assignee`, W20; optional `tags`, array of tags, W23, W24: each applied once, one that the project does not have refused 404 `NOT_FOUND` FR-WI-039 with `missing_tags`, and two different tags of one `name` 409 `TAG_NAME_CONFLICT` FR-TAG-017 with `conflicting_tags`, nothing created; one `create` entry, `changes` `null`) | W | — | FR-WI-002…005, FR-WI-038, FR-WI-039, FR-TAG-017 |
| `/projects/{p}/workitems/bulk` | POST (`wiids` and the changes; [Bulk edit](#bulk-edit)): 200 `BulkResult` (W25) | W | — | FR-VIEW-098…102, FR-VIEW-104, FR-VIEW-105 |
| `/projects/{p}/workitems/{id}` | GET | R | — | |
| `/projects/{p}/workitems/{id}` | PATCH (`assignee` assigns or unassigns, W20; optional `starteddt_stored`, the value that `starteddt` was edited from, [Start date-time](#website-routes)), DELETE | W | — | FR-WI-022, FR-WI-020, FR-WI-028…036 |
| `/projects/{p}/workitems/{id}/close`, `/reopen` | POST | W | — | FR-WI-007, FR-WI-008, closing rules |
| `/projects/{p}/workitems/{id}/tags/{tag_id}` | `{tag_id}`: tag `id` or written form (W24). PUT: replaces every other tag of the same `name`; 200, the Work Item as `GET …/workitems/{id}` returns it, read in the transaction after its writes, with `replaced_tags`, the array of the tags removed, each in the form of the tag resource, `[]` without one (P, rmp #291). DELETE: 200, the Work Item, read in the same way | W | — | FR-TAG-005, FR-TAG-006, FR-TAG-016, FR-CLI-024 |
| `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE (`{id}` is the Issue) | W | — | FR-WI-009, FR-WI-017, FR-WI-023 |
| `/projects/{p}/workitems/{id}/comments` | GET | R | — | FR-CMT-002 |
| `/projects/{p}/workitems/{id}/comments` | POST | W | — | FR-CMT-004, FR-CMT-011 |
| `/projects/{p}/comments/{id}` | GET | R | — | |
| `/projects/{p}/comments/{id}` | PATCH, DELETE | W | author while `member`/`owner`, or `owner` | FR-CMT-006, FR-CMT-007, FR-CMT-010 |
| `/projects/{p}/tags` | GET (`type`, `search`, [Tag and member filter](#tag-and-member-filter); `limit`, `offset`, `order`) / POST | R / W | — | FR-TAG-001…011, FR-TAG-022 |
| `/projects/{p}/tags/{id}` | `{id}`: tag `id` or written form (W24). GET / PATCH (a changed `name` can be refused with `TAG_NAME_CONFLICT`), DELETE | R / W | — | FR-TAG-009, FR-TAG-010, FR-TAG-018 |
| `/projects/{p}/sprints` | GET (`state`, `search`, [Sprint and Release filter](#sprint-and-release-filter); `limit`, `offset`, `order`) / POST | R / W | — | FR-SPR-002…006, FR-SPR-038, FR-SPR-039 |
| `/projects/{p}/sprints/{id}` | GET / PATCH, DELETE | R / W | — | FR-SPR-021…023 |
| `/projects/{p}/sprints/{id}/activate`, `/close` | POST | W | — | FR-SPR-007…009 |
| `/projects/{p}/sprints/{id}/assign`, `/unassign` | POST (`{"wiids": [<wiid>, …]}`; [Bulk edit](#bulk-edit)): 200 `BulkResult` | W | — | FR-SPR-025…029 |
| `/projects/{p}/releases` | GET (`state`, `search`, [Sprint and Release filter](#sprint-and-release-filter); `limit`, `offset`, `order`) / POST | R / W | — | FR-REL-002, FR-REL-031 |
| `/projects/{p}/releases/{id}` | GET / PATCH, DELETE | R / W | — | FR-REL-016, FR-REL-019, FR-REL-020 |
| `/projects/{p}/releases/{id}/release` | POST (`releaseddt`) | W | — | FR-REL-004, FR-REL-005, FR-REL-013 |
| `/projects/{p}/releases/{id}/assign`, `/unassign` | POST (`{"wiids": [<wiid>, …]}`; [Bulk edit](#bulk-edit)): 200 `BulkResult` | W | — | FR-REL-022…026 |
| `/projects/{p}/boards` | GET (`search`, [Project and board search](#project-and-board-search); `limit`, `offset`, `order`): each board with its columns in board order, a tag column carrying its whole tag (W13), and its `base` (W26) | R | — | FR-KBN-001, FR-KBN-027, FR-KBN-085 |
| `/projects/{p}/boards` | POST (`name`, `tags`; Board configuration below) | W | `owner` | FR-KBN-016 |
| `/projects/{p}/boards/{id}` | GET (the filter without `state`, [Work Item filter](#work-item-filter)): columns, each with `count`, `wip_limit`, `wip_exceeded` and its first page of cards (W22), and `base` (W26) | R | — | FR-KBN-004…006, FR-KBN-034, FR-KBN-035, FR-KBN-037 |
| `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET (the filter without `state`; `limit`, `offset`) | R | — | FR-KBN-015, FR-KBN-034, [board column pages](#board-column-pages) |
| `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH (`wip_limit`, W22; [board column pages](#board-column-pages)) | W | `owner` | FR-KBN-036, FR-KBN-039 |
| `/projects/{p}/boards/{id}` | PATCH (`name`, `tags`, `base`; Board configuration below), DELETE | W | `owner` | FR-KBN-003, FR-KBN-016, FR-KBN-022, FR-KBN-023, FR-KBN-068, FR-KBN-083 |
| `/projects/{p}/boards/{id}/columns` | POST (`tag`; [Board column writes](#board-column-writes)): 200 with the board | W | `owner` | FR-KBN-070, FR-KBN-084 |
| `/projects/{p}/boards/{id}/columns/{column_id}` | DELETE ([Board column writes](#board-column-writes)): 200 with the board | W | `owner` | FR-KBN-070, FR-KBN-084 |
| `/projects/{p}/boards/{id}/columns/{column_id}/place` | PUT (`anchor`, `place`; [Board column writes](#board-column-writes)): 200 with the board | W | `owner` | FR-KBN-070, FR-KBN-084 |
| `/projects/{p}/boards/{id}/moves` | POST (`wiid`, `to` column id; optional `from` column id, `anchor`, `place`; [Card move](#card-move)): 200 `WorkItemDetail` | W | — | UC-KBN-001, FR-KBN-026, FR-KBN-028…030 |
| `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT (`{"wiids": [<wiid>, …]}`, or `{"wiid", "place": "start" \| "end"}`, W23; [board column pages](#board-column-pages)) | W | — | FR-KBN-015, FR-KBN-025, FR-KBN-043 |
| `/projects/{p}/gantt` | GET (`sprint`, `release`) | R | — | FR-VIEW-003…010 |
| `/projects/{p}/audit` | GET (`action`, `from`, `to`, `search`, [Audit filter](#audit-filter); `limit`, `offset`, `order`): entries with `changes` ([Audit entries](#audit-entries)) | R | — | FR-AUD-010, FR-AUD-012, FR-AUD-017…021, FR-AUD-023, FR-AUD-024 |
| `/projects/{p}/user-search` | GET (`q`) | R | `owner` | FR-ACC-019, FR-ACC-020 ([below](#user-search)) |
| `/users/{id}` | GET: `id` and `display` (FR-IDN-021) | any valid token | — | FR-AUTH-027 |
| `/users/{id}/photo` | GET: `image/webp`; no photo: 404 `IDN_NO_PHOTO` ([Status mapping](#status-mapping)) | any valid token | — | FR-AUTH-027, FR-IDN-032 ([architecture.md](architecture.md#user-photo-storage)) |
| `/me` | GET: the token's own user, `email` included, and token ([below](#own-user-and-token)) | any valid token | — | FR-AUTH-064 |
| `/me/token` | DELETE: revoke the token of the request (logout) | any valid token | — | FR-AUTH-042 |
| `/oauth/token` | POST: code exchange and refresh ([below](#token-endpoint)), no bearer credential | — | — | FR-AUTH-033, FR-AUTH-038, FR-AUTH-039 |

Releases: a `PATCH` of `/projects/{p}/releases/{id}` cannot set `releaseddt` on an unreleased Release; it is refused with 400 `VALIDATION_FAILED`, field `releaseddt`, code `NOT_SETTABLE`, requirement FR-REL-013. A `POST` of `/projects/{p}/releases` that carries `releaseddt` is refused the same way, requirement DM6, unless it is `null` or empty, which is absent: a Release is always created unreleased ([domain-model.md](domain-model.md#decisions)). A Release is released only by `POST …/release`, which sets the `releaseddt` the user enters (FR-REL-013, FR-REL-019). A `PATCH` that clears the `releaseddt` of a released Release is refused with `REL_UNRELEASE` (FR-REL-014). (U, 2026-12-02)

Board configuration: `tags` is the array of the tags of the board's intermediate columns, each by its id or its written form (W24), in column order (FR-KBN-003, FR-KBN-023); `open` and `closed` are never listed. `POST`: absent is the empty array, a board with no tag column. `PATCH`: absent leaves the columns unchanged; given, it replaces them all: a listed tag keeps its column, an unlisted column is removed, a new tag adds a column, and the columns take the listed order; a listed tag's column keeps its `board_columns` row, hence its id, its cards' order and its WIP limit. A `PATCH` with `name` or `tags` states `base`, and is refused when the board changed since (W26); the change of one column has its own routes ([Board column writes](#board-column-writes)). `[]` is accepted and removes every tag column (Intermediate columns are optional, kanban-boards.md Inputs / Outputs). A tag twice, however it is written, or more than 50 values are refused (FR-KBN-020, FR-KBN-024), the latter before any tag is looked up; an unknown tag, as [Tag designation](#tag-designation). The WEBSITE sends the repeated field `tag`, with `columns=1` ([Board column writes](#board-column-writes)). (No user decision; implemented in `planner-api-types` `BoardCreateRequest`, `BoardPatchRequest` and `planner-business` `boards.rs`.) Output (W13): each element of `columns` is `{"id", "kind", "tag", "wip_limit", "wip_exceeded"}`, `kind` `open`, `tag` or `closed`, and `tag` the tag object of `/projects/{p}/tags/{id}` (`id`, `name`, `value`, `color`, `desc`) for a tag column, `null` for `open` and `closed` (FR-KBN-027; P, rmp #206); `wip_limit` and `wip_exceeded` as in a board read, the count being unfiltered (FR-KBN-037; W22).

Card move: [Card move](#card-move).

No-op requests succeed, change nothing and write no audit entry: a card move whose source, given or inferred, equals `to`, with or without a position, after its field validation (a move is to another column, FR-KBN-007; the position of a card within one column changes only by a reorder, FR-KBN-015); a column order that names no card, which is not a reordering: no renumbering either (FR-KBN-015, FR-KBN-025); a comment `PATCH` without `text`; a Release `PATCH` that clears `releaseddt` on an unreleased Release; a reorder, by either form, after which the order is the present one: cards named as they are, a reorder to `start` of the first card or to `end` of the last (FR-KBN-043, FR-AUD-017); a WIP limit set to its current value (FR-KBN-039); a board change after which the name and the columns are as they were (FR-KBN-084); in a bulk edit, a change that sets what is already so (FR-VIEW-100). (U, 2026-12-02; a same-column move with a position: no user decision, implemented in `6542be8`, rmp #195)

### Member designation

W17. `POST /api/v1/projects/{p}/members`, `PATCH` and `DELETE /api/v1/projects/{p}/members/{user}`. FR-CLI-018…020, FR-ACC-009. (P, 2026-12-08, within the server-side resolution of W17)

| Place | User `id` | `email` | Refused |
|-------|-----------|---------|---------|
| `POST` member `user` | JSON number, or a JSON string of digits only | any other JSON string | `null`, absent or empty: 400 `VALIDATION_FAILED`, field `user`, `REQUIRED`, FR-ACC-009; any other JSON type: 400 `INVALID_REQUEST` |
| Path segment `{user}` | only the digits `0`–`9`, as before | any other value, percent-decoded by `axum` `Path` [S157] | digits that do not fit an unsigned 32-bit integer: 400 `INVALID_REQUEST`, as before |

The resolution is part of the operation. Steps, after the validation of the fields (400) (an `email` adds steps 2 and 3; FR-ACC-023 applies to both forms):

1. Permission, before any resolution or user lookup: for an `email`, the plain-read check of read requests ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)) with the operation's level and role (W, `owner`); for an `id`, the transaction's own check, whose verdict is decided before the target user's row is examined. A project absent or not active → 404 `NOT_FOUND`; otherwise a caller who is not `owner`, or holds no role → 403 `FORBIDDEN`, FR-ACC-024, `required_role` `owner`. The outcome is the same whatever the `email` or `id`, whether it designates a user, and whether that user already holds a role in the project (FR-CLI-018, FR-ACC-023, FR-ACC-025).
2. Resolution, a plain read outside the transaction: `SELECT id, email FROM planner.users WHERE is_deactivated = 0 AND email IS NOT NULL`. The given value is trimmed (FR-PLT-006); a row matches when `email.to_lowercase()` equals the given value's `to_lowercase()` (Rust `str::to_lowercase`: Unicode lowercase mapping, no locale-specific casing [S158]).
3. No match → 404 `NOT_FOUND`, requirement FR-CLI-019, `detail` "No active user has that e-mail address." Several → 409 `ACC_USER_AMBIGUOUS`, requirement FR-CLI-020, `matching_users`, `detail` "The e-mail address matches more than one active user; designate the user by id." Nothing changes in either case.
4. One match → the operation runs exactly as for that user `id`, with its own permission check under locks and its own refusals (for example `ACC_ALREADY_MEMBER`, `ACC_LAST_OWNER`, `NOT_FOUND` for a non-member, `ACC_USER_DEACTIVATED` for a user deactivated after step 2, FR-ACC-022).
5. A user `id` with no `users` row, `0` and ids above the `users` id range included → 404 `NOT_FOUND`, requirement FR-ACC-023, `user_id`, `detail` "No user has user id <id>.", for `POST`, `PATCH` and `DELETE` alike; nothing changes. `ACC_NO_PROFILE` is not used here. An existing user who is not a member (`PATCH`, `DELETE`) stays `NOT_FOUND` without requirement, "The user is not a member of the project." (P, 2026-12-09)
6. `POST` only, after step 5 and the `ACC_USER_DEACTIVATED` check (FR-ACC-022): a user who already holds a role in the project → 409 `ACC_ALREADY_MEMBER`, requirement FR-ACC-025, `current_role`, whatever the role requested; nothing changes, the role held included ([Business-rule codes](#business-rule-codes)). (P, 2026-12-09)

| Aspect | Rule |
|--------|------|
| Comparison | In Rust, not by a collation: `users.email` is `utf8mb4_nopad_bin` (D3) and IdP values are unvalidated Unicode (FR-IDN-023), while the UCA collations in use equate more than letter case, for example full-width and normal-width letters under `utf8mb4_uca1400_ai_ci` [S58], which FR-CLI-018 does not ignore. |
| Locks | For an `email`, steps 1 and 2 hold no lock, so the L3 order of the transaction is unchanged ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol)); a concurrent change between step 2 and the transaction is caught by the transaction's checks on the `id`. |
| Output | Body, `Location` and audit entries designate the user by `id` (FR-IDN-026). |
| WEBSITE | The mirrored WEBSITE routes take the user `id` only: form field `user`, where an e-mail address is `MALFORMED` ([Field numbers](#field-numbers)), and path `{user_id}`, digits only: another text, `+1` included, is 400 `INVALID_REQUEST`. The `email` exception covers CLI arguments (FR-IDN-026). |
| Cost | Step 2 scans `users` ([Index coverage](#index-coverage)), as the user search does; owners only. |

### Work Item assignee

W20. FR-WI-027…038, FR-VIEW-040, FR-KBN-040, FR-CLI-018…020, FR-PLT-010. (P, rmp #217)

Output: every Work Item representation (`WorkItem`, hence `WorkItemDetail`, list items, cards, the `POST`, `PATCH`, close, reopen and card move responses) carries `assignee`: `{"id", "display"}` as in [Representation](#representation) Users, or `null` (FR-WI-037). The user is shown whatever their current role or state (FR-WI-033).

Input:

| Place | Absent | `null` | JSON number, or a JSON string of digits only | Any other JSON string | Other JSON type |
|-------|--------|--------|-------------|-------------|-----------------|
| `POST …/workitems` member `assignee` | no assignee | no assignee | user `id` | `email` | 400 `INVALID_REQUEST` |
| `PATCH …/workitems/{id}` member `assignee` | unchanged | unassign | assign user `id` | assign `email` | 400 `INVALID_REQUEST` |

A number that does not fit an unsigned 32-bit integer: [Field numbers](#field-numbers). A string empty after trimming (FR-PLT-006) is 400 `VALIDATION_FAILED`, field `assignee`, `MALFORMED`, requirement FR-CLI-018: it can be neither a user `id` nor any user's `email`. `planner-api-types` reuses the untagged `MemberUser` type (W17) for the member.

Steps of a request that names a user (assign, or create with `assignee`):

1. Field validation of the request (400).
2. Permission, level **W** (FR-WI-029). For an `email`, the plain-read check of W17 step 1 with level **W** and no role, before any resolution; for an `id`, the transaction's own check. A refused caller gets 404 `NOT_FOUND` (project) or 403 `FORBIDDEN` (FR-ACC-024) whatever the user designated, whether that user exists or may be assigned (FR-WI-032, FR-CLI-018).
3. `email` only: resolution as W17 steps 2 and 3, outside the transaction: none → 404 `NOT_FOUND`, requirement FR-CLI-019; several → 409 `ACC_USER_AMBIGUOUS`, requirement FR-CLI-020, `matching_users`. Nothing changes.
4. In the transaction, before any project row ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)): a user `id` with no `users` row, `0` and ids above the `users` id range included → 404 `NOT_FOUND`, requirement FR-WI-031, `user_id`, `detail` "No user has user id <id>."; a user without the `owner` or `member` role in the project, or deactivated, a platform administrator without a role included → 409 `WI_ASSIGNEE_INELIGIBLE`, requirement FR-WI-030, `user_id`, `detail` "Only a user who holds the owner or member role in this project can be assigned; user id <id> holds neither." Nothing is created or changed. Applied also when the user is the current assignee (FR-WI-034).
5. The rest of the operation, with its own refusals.

| Case | Outcome |
|------|---------|
| Assign the current assignee, who still holds `owner` or `member` | 200, nothing changes, no audit entry (FR-WI-034; the empty change capture, TOQ-052) |
| Unassign a Work Item with no assignee | 200, nothing changes, no audit entry (FR-WI-034) |
| Unassign | Never examines the assignee: no step 3 or 4 (FR-WI-034) |
| Assignee changed | One `modify` `workitem` entry whose `changes` hold `{"field": "assignee", "before", "after"}`, user ids or `null` ([Audit entries](#audit-entries); FR-WI-036, FR-AUD-018), with any other field the same `PATCH` changed |
| Create with `assignee` | One `create` entry, `changes` `null`; no `modify` entry (FR-WI-038, FR-AUD-017) |
| Closed Work Item; Work Item in a closed Sprint or a released Release; any kind | Accepted: no freeze or state check applies to `assignee` (FR-WI-035) |

The `assignee` token of the filter, its `email` form, the deprecated `no_assignee` and the not-found refusal: [Work Item filter](#work-item-filter).

| Aspect | Rule |
|--------|------|
| Locks | Steps 2 and 3 for an `email` hold no lock, as W17; a change between step 3 and the transaction is caught by step 4. |
| Display | The business layer reads the `users` rows of the distinct assignees of the response in one statement, by primary key, with plain reads after the permission check ([business-outputs.md](business-outputs.md#work-items-and-comments)): `IUserRepository::list_by_ids`. Central SQL is `query!` with a literal (DA3, [architecture.md](architecture.md#database-access)), which cannot carry an `IN` list of any length, so the ids go as one parameter, a JSON array read by `JSON_TABLE`. The members of a project and the actors of an audit page are read the same way. (P, rmp #304; before, one statement per user) |
| Business contract | The input is `UserInput`: `Id(text)`, a JSON number or a form field; or `IdOrEmail(text)`, a JSON text or a path segment of `/api/v1`. The application layer passes it on as given. The operation resolves an `email` itself (`internal/designators.rs`), after its field validation and its permission check, so the order of the refusals does not depend on how the user is designated (LA35). This holds for W17 too. (P, rmp #295) |
| WEBSITE | The WEBSITE takes the user `id` only ([WEBSITE routes](#website-routes), Assignee controls). `ACC_USER_AMBIGUOUS` and the `email` refusals are therefore `/api/v1`-only. |
| Cost | An `email` scans `users` ([Index coverage](#index-coverage)), as W17. |

### Tag designation

W24, FR-TAG-021, FR-CLI-014.

| Aspect | Rule |
|--------|------|
| Value | Only the digits `0`–`9`: a tag `id`. Any other value: a written form, `name` or `name::value`, which designates the tag of the project whose written form equals it exactly (BR-TAG-002). |
| Where | Every body member and path segment that takes a tag; in a path, percent-encoded. Not the `tag` token of the filter, whose value is always a written form ([Work Item filter](#work-item-filter), FR-VIEW-040). |
| Resolution | By the business layer, inside the operation, after the field validation and the permission check: a caller without the permission is refused for that, whether or not the tag exists. |
| No such tag | 404 `NOT_FOUND`, which names the value given in `missing_tags` (FR-PLT-010); an id that fits no tag, above 65,535 for example, included. |
| WEBSITE | Its controls send tag ids; its paths and its tag fields accept what `/api/v1` accepts. One exception by address: `/projects/{p}/tags/new` is the create form, so a tag named `new` is reached there by its id only. (P, rmp #295) |

### Role refusals

W18, FR-ACC-024. The business layer's permission check (`EffectivePermission::require`, `require_comment_change`) raises the refusal; a session administrator is never refused (BR-ACC-003); a token administrator is treated as the role held (FR-AUTH-046). (P, 2026-12-09)

| Need ([security.md](security.md#authorisation)) | `required_role` |
|-------------------------------------------------|-----------------|
| **R** | `viewer` |
| **W** | `member` |
| **R** with role `owner` (user search) or **W** with role `owner` | `owner` |
| Comment edit or deletion (FR-CMT-006, FR-CMT-007, FR-CMT-010) | `member` when the caller is the author, `owner` otherwise |

The role refusal precedes every refusal that examines the target user of a membership operation: a caller refused here gets `FORBIDDEN` whether the user designated exists (FR-ACC-023) or already holds a role (FR-ACC-025), and the refusal says nothing of either ([Member designation](#member-designation), step 1).

`detail`: "Your role in this project (<role>) does not permit this operation; the least role that permits it is <required_role>." or, with no role, "You hold no role in this project; the least role that permits this operation is <required_role>." Nothing else about the project, its members or its objects is returned. Other `FORBIDDEN` refusals (a deactivated acting user, a token caller on a WEBSITE-only operation, an administrator-only operation) carry neither member nor requirement. The WEBSITE shows its `FORBIDDEN` message ([architecture.md](architecture.md#error-messages)), whatever the members.

### Work Item filter

W21. The filter of FR-VIEW-035…048 on `GET …/workitems`, `GET …/boards/{id}` and `GET …/boards/{id}/columns/{column_id}/cards`, identical on `/api/v1` and on the WEBSITE routes except where a row says otherwise. Business model: [business-outputs.md](business-outputs.md#work-item-filter); SQL: [layered-architecture.md](layered-architecture.md#work-item-query). Supersedes the parameters of W10 and the assignee filter of W20. (P, rmp #223)

**Keys.** Every query parameter of these reads other than the page parameters is a filter element. Page parameters: on `/api/v1`, `limit`, `offset` and, on the list, `order`; on the WEBSITE list, `page`, `limit` and `order`; on the WEBSITE column cards, `offset`.

| Key | Operator | Fields it takes |
|-----|----------|-----------------|
| `<field>` | `=` | `assignee`, `tag`, `sprint`, `release`, `kind`, `parent`; `state` on the list only (FR-VIEW-042) |
| `not[<field>]` | `!=` | `assignee`, `tag`, `sprint`, `release`, `kind`, `parent` |
| `or[<field>]` | `\|\|` | `assignee`, `tag`, `kind` |
| `search` | free text (FR-VIEW-041) | — |

- Names are exact and lower case. Keys and values are percent-decoded before matching, so `not[tag]` and `not%5Btag%5D` (hex digits in either case) are the same key [S167]; `+` in a value is a space under the form-urlencoded rules [S167], which `form_urlencoded` 1.2.3 is not documented to apply (TOQ-056).
- Each value is one occurrence of its key; several values repeat the key (FR-VIEW-035, Address form). `axum_extra::extract::Query` collects them [S154]; the application layer passes the pairs, in request order, to the business layer as `FilterInput` and parses nothing else (LA10): it reads no key, no special value and no `email`.
- A value given twice under one key counts once; every rule below applies after this de-duplication.

**Values** (FR-VIEW-036, FR-VIEW-039, FR-VIEW-040). Special values are case-sensitive literals.

| Field | Entity value | Special values (operators) |
|-------|--------------|----------------------------|
| `assignee` | Digits only: a user `id` (`u32`). From a token: any other non-special value is an `email`, resolved as [Work Item assignee](#work-item-assignee) step 3 after the read permission check. From a session it is refused as `MALFORMED` (FR-IDN-026). The business layer tells the two apart. | `None`, `Any` (`=`); `Me` (`=`, `!=`, `\|\|`): the session user, or the token's user (FR-CLI-003) |
| `tag` | Written form `name` or `name::value` of a tag of the project (BR-TAG-002), exact; resolved to the tag's id through `uq_tags_name_value`. | `None`, `Any` (`=`) |
| `sprint`, `release`, `parent` | Digits only: the id of a Sprint, Release or Work Item of the project. | `None`, `Any` (`=`); `sprint`: `Current` (`=`, `!=`); `release`: `Unreleased`, `Released` (`=`, `!=`) |
| `kind` | A Work Item literal (FR-WI-001; [domain-model.md](domain-model.md#enumerations)). | none |
| `state` | `open` or `closed`. | none |
| `search` | Any text; trimmed of `White_Space` (FR-PLT-006); empty after trimming is absent. `#` followed only by `0`–`9` selects that Work Item `id`; digits that do not fit a `u32` select nothing. | — |

**Refusals.** Checked in this order, all entries of one step reported together; a refusal changes nothing. Field errors are 400 `VALIDATION_FAILED`, each `errors` entry with `field` = the key in its canonical form (`not[tag]`, `search`) and `value` where the row says so ([Errors](#errors)).

| # | Condition | `code` | `requirement` |
|---|-----------|--------|---------------|
| 1 | A key that names no field of the view: an unknown name, a bracket form other than `not[…]` and `or[…]`, `state` on a board read, `search` inside brackets | `UNKNOWN_FIELD` | FR-VIEW-036; FR-VIEW-042 for `state` on a board |
| 2 | An operator the field does not take (`or[sprint]`, `not[state]`); a special value with an operator it does not take (`not[tag]=None`), or `None`/`Any` not the sole value of its `=` key | `OPERATOR_NOT_ALLOWED`, with `value` for a special value | FR-VIEW-036, FR-VIEW-039 |
| 3 | A value of no form of its field (`sprint=current`, `kind=story`, `parent=x`, `state=all`, a WEBSITE `assignee` that is neither digits nor special); an `assignee` empty after trimming | `MALFORMED`, with `value` | FR-VIEW-036; FR-CLI-018 for an empty `assignee` |
| 4 | More than one value: `=` of `assignee`, `sprint`, `release`, `parent`, `state`; `!=` of `sprint`, `release`, `parent`; more than one `search` | `SINGLE_VALUE` | FR-VIEW-038; FR-VIEW-041 for `search`; FR-VIEW-042 for `state` |
| 5 | More than 20 tokens (each `tag` value under `=` one token, every other key present one token, `search` one token): one entry, `field` `filter`; more than 50 values under one key: one entry per key | `LIMIT_EXCEEDED`, with `limit` (20 or 50) | FR-VIEW-044 |
| 6 | A user `id` of no `users` row; a Sprint, Release or Work Item id, or a tag written form, of nothing in the project | 404 `NOT_FOUND`, `filter_value`; `detail` "No user has user id <v>." / "No Sprint of this project has id <v>." / "No Release …" / "No Work Item …" / "No tag of this project is written <v>." | FR-VIEW-045 |
| 7 | `/api/v1` `email` with no match or several | as [Work Item assignee](#work-item-assignee) step 3: 404 `NOT_FOUND` FR-CLI-019, or 409 `ACC_USER_AMBIGUOUS` | FR-CLI-019, FR-CLI-020 |

The read permission check (R) runs before step 1, as for every read ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)). Steps 1–5 need no stored data; step 6 takes plain reads: the `users` primary key, the project's `sprints`, `releases`, `work_items` primary keys and `uq_tags_name_value`. A remembered filter ([security.md](security.md#remembered-board-cookie)) is resolved in lenient mode: a token that steps 1–7 would refuse is dropped and the others kept (FR-KBN-063).

**Deprecated aliases** (FR-VIEW-046). Accepted, never produced: `assignee=none` (WEBSITE and `/api/v1`) and `no_assignee=true` (`/api/v1`) are read as `assignee=None`; `no_assignee=false` is no element. `no_assignee` with any other value is `MALFORMED`, with `value`; `no_assignee=true` together with another `assignee` value is `SINGLE_VALUE` (FR-VIEW-046). The WEBSITE never had `no_assignee`: there it is a key of no field, `UNKNOWN_FIELD` (FR-VIEW-036), a difference that FR-PLT-035 names. The business layer tells the two apart by the caller, as for an `email`. `none` is otherwise a valid tag name (FR-TAG-012), so only the `assignee` key has the alias. The former list parameter `title` is not kept: it is an `UNKNOWN_FIELD` (FR-VIEW-031 is deprecated; the CLI maps `--title` to `search`, [cli.md](cli.md#filter-options)).

**Canonical form** (FR-VIEW-048). One serialiser in `planner-web` writes the filter returned by the business layer (`AppliedFilter`, [business-outputs.md](business-outputs.md#work-item-filter)), for WEBSITE addresses, page links ([architecture.md](architecture.md#pagination-block)), column load URLs, switcher links and the [remembered-board cookie](security.md#remembered-board-cookie):

| Aspect | Rule |
|--------|------|
| Token order | Fields in the order `assignee`, `tag`, `sprint`, `release`, `kind`, `parent`, `state`; within a field `=`, then `!=`, then `\|\|`; `search` last; then `order` when the address has it; then `limit` when the address has it, as the number applied; then `page` when it is above 1. |
| Value order | Special values first, in the order of the Values table; then ids ascending (numeric); tags by written form, byte order; kinds in FR-WI-001 order. Duplicates removed. |
| Keys | `<field>`, `not%5B<field>%5D`, `or%5B<field>%5D`, `search`. |
| Values | UTF-8, every byte outside `A–Z a–z 0–9 - . _ ~ :` percent-encoded with upper-case hex; a space is `%20`. Special values in their literal case. A user is always its `id` (the WEBSITE takes no `email`). |
| Aliases | Never written: `assignee=None`, not `none` or `no_assignee`. |
| Empty | No filter: no filter keys, so `/projects/{p}/boards/{id}` designates the unfiltered board (FR-KBN-062). |

**WEBSITE canonical redirect.** A `GET` of the list, or a full-page `GET` of a board (no `HX-Request`), whose filter is valid and whose query string is not byte-identical to its canonical form is answered 303 See Other [S90 §15.4.4] to the canonical address; the canonical page itself is answered 200. A submitted filter bar ([architecture.md](architecture.md#board-page)), a deprecated alias or a `+` therefore always ends at the canonical address. An invalid filter is refused, not redirected. Fragments and `/api/v1` never redirect. `page=1` is not canonical, so it redirects to the address without `page`; `limit=100` is canonical, although 100 is the default. The redirect keeps the `limit` (FR-PLT-040).

**Semantics.** Tokens and the free text combine with AND (FR-VIEW-043), on every page of a board column and in its count (FR-KBN-034, FR-KBN-035). `Current` is the Sprint read through `uq_sprints_one_active`; with none, `sprint=Current` matches nothing and `not[sprint]=Current` drops out (FR-VIEW-039). `Released` / `Unreleased`: the Work Item's Release has / has no `releaseddt` (FR-REL-004). The `!=` of a single-valued field is satisfied by an empty field (FR-VIEW-037). The free text matches `title` under `utf8mb4_uca1400_nopad_as_ci` with `LIKE … ESCAPE '!'`, the parameter built as in [User search](#user-search): case-insensitive, accent-sensitive [S6]; a UCA `_ci` comparison may equate other tertiary differences, such as full-width and normal-width letters, accepted as for names (U, 2026-12-07, TOQ-053); that the collation matches the FR-VIEW-041 examples is **unverified** (TOQ-054).

The Gantt read takes none of these keys: an unknown parameter there stays 400 `INVALID_REQUEST`, and it keeps `sprint` and `release` (FR-VIEW-006): empty is any, spaces around the number are taken off, and another text is a field error ([Field numbers](#field-numbers)). Cost and indexes: [Index coverage](#index-coverage).

### Sprint and Release filter

FR-SPR-038, FR-SPR-039, BR-SPR-004, FR-REL-031, BR-REL-003. The filter of `GET /projects/{p}/sprints` and `GET /projects/{p}/releases`, identical on `/api/v1` and on the WEBSITE. (Coordinator default, OQ-271)

| Key | Value |
|-----|-------|
| `state` | Sprints: `planned`, `active` or `closed`. Releases: `unreleased` (`releaseddt` `null`) or `released` (`releaseddt` set). Exact letter case. |
| `search` | Text contained in the `name`, by the rules of `search` in the [Work Item filter](#work-item-filter): trimmed, empty is absent, letter case ignored, accents not; `#` followed only by `0`–`9` selects that `id`. |

- One value each; the same value given twice counts once. Both combine with AND. Without them the list holds every Sprint or Release.
- Every parameter other than the page parameters (`limit`, `offset` and `order` on `/api/v1`; `page`, `limit` and `order` on the WEBSITE) is an element of the filter. The application layer passes the pairs as given, in request order (`PlanningListInput`), and the business layer accepts or refuses them (LA10), so both applications refuse alike.
- Refusals: 400 `VALIDATION_FAILED`, by the steps below, as in the Work Item filter: the first step that fails answers, with one `errors` entry per element it refuses.
- Order of the checks: the page parameters (one given twice stays 400 `INVALID_REQUEST`), then the project and the role, then the filter.

| Step | Refused | Code |
|------|---------|------|
| 1 | Another name, `not[search]` included | `UNKNOWN_FIELD` |
| 2 | Another operator of `state` (`not[state]`) | `OPERATOR_NOT_ALLOWED` |
| 3 | A `state` outside its list, an empty one included | `MALFORMED`, with `value`; the `detail` of the problem states the values accepted |
| 4 | Two different values of `state`, or of `search` | `SINGLE_VALUE` |

- Response: the envelope of [Pagination](#pagination), unchanged; `total` counts the elements under the filter. The filter as applied and the counts by state that the business layer also returns are for the WEBSITE only.

### Tag and member filter

FR-TAG-022, BR-TAG-004, FR-ACC-028, BR-ACC-004. The filter of `GET /projects/{p}/tags` and `GET /projects/{p}/members`, identical on `/api/v1` and on the WEBSITE. (Coordinator default, OQ-281, OQ-282)

| List | Key | Value |
|------|-----|-------|
| Tags | `type` | `simple` (no `value`) or `scoped` (with a `value`), exact letter case. It is derived from `value`: a tag in an answer has no member `type`. |
| Tags | `search` | Text contained in the written form, `name` or `name::value`, letter case ignored; `#` followed only by `0`–`9` selects the tag with that `id`. |
| Members | `role` | `owner`, `member` or `viewer`, exact letter case. |
| Members | `search` | Text contained in the name to display or in the `email`, letter case **and accents** ignored, unlike the other lists. The `name` of a user who has a `displayname` is not searched, nor is the text `User #<id>` of a user without a name. `#` followed only by `0`–`9` selects the member with that user `id`. |

- `search` is trimmed and an empty one is absent; it has no minimum length, unlike the `q` of `/projects/{p}/user-search`, which searches every active user of the platform (FR-ACC-019, FR-ACC-020).
- Everything else is as in the [Sprint and Release filter](#sprint-and-release-filter), with `type` or `role` in the place of `state`: one value each, the combination with AND, the order of the checks, the steps and codes of the refusals, and the application layer passing the pairs as given (`PlanningListInput`). The entries of `errors` cite FR-TAG-022 or FR-ACC-028.
- Order: the tags by `name`, then by `value`, each by code point, a simple tag before the scoped tags of its `name` (FR-TAG-022): the two columns are compared, not the written form, so `qa::b` comes before `qa-x`. The members by the name to display, with the order of the [user search](#user-search): letter case and accents ignored, `User #<id>` for a user without a name, ties by user `id` (FR-ACC-028). `desc` is the exact reverse of each. (U, 2026-12-29, OQ-289, OQ-291; details: coordinator defaults, OQ-290, OQ-292)
- Response: the envelope of [Pagination](#pagination), unchanged; `total` counts the elements under the filter. The filter as applied, the counts by type or role and whether a member has a photo are for the WEBSITE only.

### Audit filter

FR-AUD-023, FR-AUD-024, BR-AUD-003. The filter of `GET /projects/{p}/audit`, identical on `/api/v1` and on the WEBSITE, where the central log, `/admin/audit`, has it too. (U, 2026-12-30)

| Key | Value |
|-----|-------|
| `action` | `create`, `modify` or `delete`, exact letter case. |
| `from`, `to` | A UTC date `YYYY-MM-DD` each, both included, compared with `createddt`: `to` holds that day up to its last millisecond. Either can be given alone. |
| `search` | Text contained in the name to display of the user who performed the operation, letter case and accents ignored: every user, deactivated ones and former members included. The `email` is not searched, so the filter does not tell it to who may not see it, nor is the text of `changes`. `#` followed only by `0`–`9` selects the entries whose `entityid` is that number, whatever their `entity`. |

- Everything else is as in the [Sprint and Release filter](#sprint-and-release-filter), with `action` in the place of `state`: one value each, the combination with AND, the order of the checks and the application layer passing the pairs as given (`PlanningListInput`). The entries of `errors` cite FR-AUD-024.
- Dates: one that is not of its form, an empty one included, is `MALFORMED`; one that no field accepts, `OUT_OF_RANGE`, as in every date (FR-PLT-037); two different ones, `SINGLE_VALUE`; `from` later than `to`, `END_BEFORE_START` on both. Every entry has the `value`.
- Order: by `id`. Without `order`, the oldest first on `/api/v1`, and the newest first on the WEBSITE: the one exception to the rule that both give the same answer, decided by the business layer from the kind of the caller ([business-outputs.md](business-outputs.md#audit-entries); FR-AUD-023, FR-PLT-035). (U, 2026-12-30)
- Response: the envelope of [Pagination](#pagination), unchanged. Without a filter it is what it was. The filter as applied and the counts by action are for the WEBSITE only.

### Project and board search

FR-PRJ-032, BR-PRJ-003, FR-KBN-085, BR-KBN-008. The filter of `GET /projects` and `GET /projects/{p}/boards`, identical on `/api/v1` and on the WEBSITE. Its one key is `search`.

| List | `search` |
|------|----------|
| Projects | Text contained in the `name`, letter case ignored. `#<id>` is a text as any other, which no name contains: the list shows no `id`. |
| Boards | Text contained in the `name`, letter case ignored, accents not; `#` followed only by `0`–`9` selects the board with that `id`. The tags of the columns are not searched. |

- `search` is trimmed and an empty one is absent. The rest is as in the [Sprint and Release filter](#sprint-and-release-filter); the refusals, `UNKNOWN_FIELD` and `SINGLE_VALUE`, cite FR-PRJ-032 or FR-KBN-085.
- Order of the boards: by `name`, letter case ignored, ties by `id`, that of the board switcher (FR-KBN-053), on both interfaces; `desc` is the exact reverse. Until 0.2.1 `/api/v1` listed them by `id`.

### Bulk edit

W25, W11. FR-VIEW-098…102, FR-VIEW-104, FR-VIEW-105, FR-SPR-025…029, FR-REL-022…026. One operation, five paths. It is not all-or-nothing: each Work Item is changed, left unchanged or refused on its own ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations), Bulk edit). Level W. (Rules: U, 2026-12-28, OQ-239; result and short forms: coordinator defaults, OQ-240, OQ-241; shape: P, rmp #298)

| Path | Body | Change |
|------|------|--------|
| `POST …/workitems/bulk` | the table below | those given |
| `POST …/sprints/{id}/assign`, `…/releases/{id}/assign` | `{"wiids": […]}` | `sprint` or `release` set to `{id}` |
| `POST …/sprints/{id}/unassign`, `…/releases/{id}/unassign` | `{"wiids": […]}` | `sprint` or `release` cleared, unless the Work Item is in another one |

| Member | Value |
|--------|-------|
| `wiids` | Array of Work Item ids, 1 to 100, each once |
| `state` | `open` or `closed`; `null` refuses the whole operation: 400 `VALIDATION_FAILED`, `REQUIRED`, FR-VIEW-102 (FR-PLT-038) |
| `assignee` | User `id` or `email` (W20); `null` unassigns |
| `add_tags`, `remove_tags` | Arrays of tags, each by its id or its written form (W24); one in both ends removed. `null`, as in `wiids`, is no array: 400 `INVALID_REQUEST` |
| `sprint`, `release`, `parent` | An id; `null` clears |

An omitted member, and an empty text in `state`, `sprint`, `release` or `parent`, is no change: it is what the form of the WEBSITE sends when nothing is chosen (FR-VIEW-095). A change that sets what is already so is accepted (FR-VIEW-100).

Answer, 200, `BulkResult`:

```json
{"outcome": "some", "changed": [12], "unchanged": [13],
 "replaced_tags": [{"id": 12, "tags": [{"id": 3, "name": "prioridade", "value": "3-baixa", "color": null, "desc": null}]}],
 "refused": [{"id": 14, "code": "SPR_ASSIGNMENT_FROZEN", "requirement": "FR-SPR-020",
              "detail": "The assignments of a closed Sprint are frozen.", "closed_sprint": 2}]}
```

| Member | Content |
|--------|---------|
| `outcome` | `all`: every Work Item was accepted; `some`: some were; `none`: every one was refused and nothing changed |
| `changed`, `unchanged`, `refused` | Every list is always present, in the order of the request. Each Work Item named is in exactly one of the three |
| `replaced_tags` | The Work Items of `changed` that lost a tag because it has the name of one added (FR-TAG-016), with those tags |
| An entry of `refused` | `id` as given; `code`, `requirement` (absent when none applies), `detail` and the extension members that the same refusal has on that Work Item alone ([Errors](#errors)). No `title`, `status` or `request_id` |

One `modify` `workitem` entry per Work Item of `changed` (FR-VIEW-099, FR-SPR-028, FR-REL-025). Two refusals of one Work Item belong to the unassignment only: `SPR_NOT_ASSIGNED` (FR-SPR-026) and `REL_NOT_ASSIGNED` (FR-REL-023), when it is in another Sprint or Release; `detail` names both ids. With no Sprint or Release it is unchanged.

Refusals of the whole operation, after which nothing changed:

| Case | Problem |
|------|---------|
| No Work Item; one named twice; more than 100 | 400 `VALIDATION_FAILED`, field `wiids`: `REQUIRED`, `REPEATED` with `duplicates` (FR-VIEW-102); `LIMIT_EXCEEDED` with `limit` 100 (FR-VIEW-098) |
| No change; a `state` of another value | 400 `VALIDATION_FAILED`: field `changes`, `REQUIRED`, FR-VIEW-102; field `state`, `MALFORMED`, FR-VIEW-095 |
| A tag that does not exist | 404 `NOT_FOUND`, FR-TAG-021, `missing_tags` |
| A Sprint, Release or parent that does not exist | 422 `REFERENCE_NOT_FOUND`, FR-VIEW-102, `missing_reference` |
| The `{id}` of an assignment path that does not exist | 404 `NOT_FOUND` |
| Two tags to add with one `name` | 409 `TAG_NAME_CONFLICT`, FR-TAG-017, `conflicting_tags` |
| The caller's role; the assignee | As the `PATCH` of one Work Item |

A failure of the server after a Work Item was accepted is the problem of that failure (500 or 503) with `bulk_progress`: `changed`, `unchanged`, `replaced_tags` and `refused` as above, `failed`, the Work Item at which it failed, whose change may have been made, and `not_reached`. Before the first accepted one it is the plain problem.

The WEBSITE sends the same operation as a form: [Bulk edit requests](#bulk-edit-requests). The four assignment paths exist on `/api/v1` only.

### Audit entries

W14. Items of `GET /api/v1/projects/{p}/audit` and of the WEBSITE audit pages' business output ([business-outputs.md](business-outputs.md#audit-entries)): `{"id", "createddt", "user", "deviceid", "action", "entity", "entityid", "changes"}`. `createddt` per W15. (P, rmp #206)

| `changes` | Content |
|-----------|---------|
| `action` `create` or `delete`, or a `modify` entry written before the migration | `null` (FR-AUD-017; TOQ-051, U, 2026-12-07) |
| `action` `modify` | Array of change objects, one per changed field, in the field order of the table below (FR-AUD-017) |

| Change object | Members |
|---------------|---------|
| Field with values (FR-AUD-018) | `{"field", "before", "after"}`. Both members always present; `null` for an absent value; values in the field's own API form: ids as numbers, dates `YYYY-MM-DD`, date-times per W4 and W15, colours `#RRGGBB`, sets as arrays of ids in ascending order, ordered lists in their order. |
| Long-text field (FR-AUD-019) | `{"field"}` only: no `before`, no `after`. |
| Card order of a column (FR-AUD-019, FR-KBN-015) | `{"field": "card_order", "column": <column id>}`, one per reordered column. |
| Board column of a moved card (FR-AUD-021) | `{"field": "board_column", "board": <board id>, "before": <source column id>, "after": <target column id>}`. |
| WIP limit of a tag column (FR-KBN-039) | `{"field": "wip_limit", "tag": <tag id>, "before", "after"}`, each a number or `null` (no limit). One per column changed (P, rmp #223). |

Fields per entity, in their order; *name only* marks the long-text fields of FR-AUD-019. `kind` is absent: it never changes (FR-WI-010, DM6).

| Log | `entity` | Fields |
|-----|----------|--------|
| project | `workitem` | `title`, `desc` (name only), `parent`, `planstart`, `planend`, `starteddt`, `closeddt`, `sprint`, `release`, `assignee` (user id; FR-WI-036; P, rmp #217), `tags` (tag ids), `blocked_by`, `blocks` (Work Item ids), `board_column` |
| project | `comment` | `text` (name only), `editeddt` |
| project | `tag` | `name`, `value`, `color`, `desc` (name only) |
| project | `board` | `name`, `columns` (the ordered tag ids of the tag columns; `open` and `closed` are implicit), `wip_limit`, `card_order` |
| project | `sprint` | `name`, `goal` (name only), `startdt`, `enddt`, `state` (`planned`, `active`, `closed`) |
| project | `release` | `name`, `desc` (name only), `plandt`, `releaseddt` |
| project | `project` | `desc` (name only) |
| central | `user` | `name`, `email`, `displayname`, `photo` (name only), `admin` (`true`, `false`), `state` (`active`, `deactivated`) |
| central | `role` | `role` |
| central | `token` | `revoked` (`false` → `true`) |

System-set fields that an operation changes are listed like the others (`closeddt` on close and reopen, `editeddt` on a comment edit). A consequence entry (FR-AUD-014) lists what changed on its object: for example a child of a deleted Work Item, `parent` → `null`; a Work Item that lost a deleted tag, `tags`. Capture: [domain-model.md](domain-model.md#change-capture). Storage: the same array as JSON text ([database-schema.md](database-schema.md#decisions) D31). A `modify` entry written before the migration ([database-schema.md](database-schema.md#central-migration-3-ms_dates_audit_changes)) has `changes` `null`, its column being NULL (U, 2026-12-07, TOQ-051). An operation whose capture finds no changed field on an object writes no `modify` entry for it (U, 2026-12-07, TOQ-052).

## CLI login endpoints

Flow and checks: [security.md](security.md#cli-login). W9. (P unless marked.)

### Token endpoint

`POST /api/v1/oauth/token`, `Content-Type: application/x-www-form-urlencoded` [S135 §4.1.3, §6]. No bearer credential; `X-Device-Id` required (FR-AUTH-014). Rate bucket: Token endpoint ([security.md](security.md#rate-limiting)).

| Member | `authorization_code` | `refresh_token` |
|--------|----------------------|-----------------|
| `grant_type` | `authorization_code` | `refresh_token` |
| `client_id` | `planner` | `planner` |
| `code` | the login code, `plnr_ac_…` | — |
| `code_verifier` | the PKCE verifier, 43–128 characters [S37 §4.1] | — |
| `redirect_uri` | as in the authorization request [S135 §4.1.3] | — |
| `token_kind` | `login` or `setup-token`; MUST equal the code's (FR-AUTH-062) | — |
| `replaced_refresh_token` | optional, `login` only: the refresh credential the CLI holds, so the server revokes it (FR-AUTH-048) | — |
| `refresh_token` | — | `plnr_rt_…` |

Unknown members are ignored. A member present twice, known or not, is `invalid_request`. (U, 2026-12-04)

Success: 200, `Content-Type: application/json`, `Cache-Control: no-store`, `Pragma: no-cache` [S135 §5.1]; exactly these members, in this order (U, 2026-12-04):

| Member | `login` (exchange and refresh) | `setup-token` |
|--------|--------------------------------|---------------|
| `access_token` | `plnr_at_…` | `plnr_st_…` |
| `token_type` | `Bearer` | `Bearer` |
| `expires_in` | `28800` | seconds to `expiresdt` |
| `refresh_token` | `plnr_rt_…` | absent |
| `token_kind` | `login` | `setup-token` |
| `access_expiresdt` | date-time (W4) | equal to `expiresdt` |
| `expiresdt` | date-time: the refresh credential's expiry | date-time |
| `device_id` | the token's `DEVICE-ID` | the token's `DEVICE-ID` |

`token_kind`, `access_expiresdt`, `expiresdt` and `device_id` are extension members; a client ignores members it does not recognise [S135 §5.1].

Errors: an RFC 6749 error response [S135 §5.2], not a problem details object (W9): status 400 (`invalid_client` included), `application/json`, `Cache-Control: no-store`, `Pragma: no-cache`, members in this order: `error`, `error_description`, and the planner members `code`, `requirement` (omitted when no requirement applies) and `request_id` of W2. Codes, the `invalid_grant` list included: U, 2026-12-04.

| `error` | `code` | Situation |
|---------|--------|-----------|
| `invalid_request` | `INVALID_REQUEST` | a member missing, repeated or malformed; `X-Device-Id` missing or malformed |
| `unsupported_grant_type` | `INVALID_REQUEST` | another `grant_type` |
| `invalid_client` | `AUTH_CLIENT_INVALID` | `client_id` other than `planner` |
| `invalid_grant` | `AUTH_CODE_INVALID` | code unknown, already used (the token of its first use is then revoked, FR-AUTH-071), or bound to another `redirect_uri`, `token_kind` or `DEVICE-ID` (FR-AUTH-052) |
| `invalid_grant` | `AUTH_CODE_EXPIRED` | code displayed 10 min ago or more (FR-AUTH-052) |
| `invalid_grant` | `AUTH_PKCE_MISMATCH` | `code_verifier` does not match the challenge [S37 §4.6] |
| `invalid_grant` | `IDN_DEACTIVATED` | the code's user is deactivated (FR-AUTH-036) |
| `invalid_grant` | `REFRESH_INVALID` | refresh credential unknown, including a replaced one deleted after 30 days; no token is revoked (FR-AUTH-070) |
| `invalid_grant` | `REFRESH_REUSED` | replaced refresh credential still kept, from the token's device; the token is now revoked (FR-AUTH-053) |
| `invalid_grant` | `REFRESH_EXPIRED` | refresh credential expired (FR-AUTH-026) |
| `invalid_grant` | `TOKEN_REVOKED` | the token is revoked (FR-AUTH-040) |
| `invalid_grant` | `DEVICE_MISMATCH` | `X-Device-Id` differs from the token's (FR-AUTH-010); with a replaced refresh credential, the token is now revoked too ([security.md](security.md#refresh)) |

`403 HTTPS_REQUIRED`, `429 RATE_LIMITED`, `413 PAYLOAD_TOO_LARGE` and the 5xx of [Status mapping](#status-mapping) keep their problem details form: they are not refusals of the token request itself; the 413 comes from the body limit of P5, applied to the form body (413: U, 2026-12-04).

### Own user and token

| Route | Methods | Response | Serves |
|-------|---------|----------|--------|
| `/api/v1/me` | GET | `{"user": {"id", "name", "display", "displayname", "email"}, "token": {"id", "kind", "deviceid", "issueddt", "refresheddt", "expiresdt", "access_expiresdt"}}`; `name`, `displayname`, `email` `null` when absent | FR-AUTH-064 (U, 2026-12-04) |
| `/api/v1/me/token` | DELETE | 204: the token of the bearer credential is revoked | FR-AUTH-042, FR-AUTH-043 |

### WEBSITE routes of the login

| Route | Methods | Response | Level | Serves |
|-------|---------|----------|-------|--------|
| `/oauth/authorize` | GET (the parameters of [security.md](security.md#authorization-request)) / POST (the same, `csrf_token`, `decision`) | page: consent / page: hand-back, code page or refusal ([security.md](security.md#consent)) | S | FR-AUTH-031…033, FR-AUTH-035, FR-AUTH-056 |
| `/oauth/result` | GET (`outcome`, `device_id`) | page: success or failure text | — | FR-AUTH-057 |

The consent, hand-back, code and result pages render their own minimal shell, like the error page: no `layout.html`, no project switcher. `AUTH_REQUEST_INVALID` (400) is the WEBSITE error page of an invalid authorization request.

## WEBSITE routes

W7. The WEBSITE is session-authenticated ([security.md](security.md#website-sessions)) and calls the services in-process ([architecture.md](architecture.md#decisions) A6). (U, 2026-12-01)

| Aspect | Rule |
|--------|------|
| Paths and methods | A route that mirrors a [resource map](#resource-map) path has its parameters, methods, level and role. A write submits to the resource itself with the method of the resource map. htmx sends every `PUT`, `PATCH` and `DELETE`. |
| Pages | A list or a detail is a page (`GET`), always answered as a full page: no list page returns a fragment of rows, and none sends `Vary: HX-Request`. A paged list takes its page from the address and ends with the shared pagination block ([List pages](#list-pages)). (P, rmp #232) |
| Forms | A create form is a fragment at `GET …/new`; an edit form is a fragment at `GET …/{id}/edit`; a Work Item is edited section by section, in the drawer and on its page, with the fragments of `GET …/workitems/{id}/panel/{section}?edit=1` ([Drawer requests](#drawer-requests), [Work Item page requests](#work-item-page-requests)). Each has the level and role of the write it submits to. Delete confirmations and action forms (Release date, tag application, membership role) are part of the page or fragment that offers them. |
| Request bodies | Every WEBSITE write sends `application/x-www-form-urlencoded`, including the board card move (`wiid`, `from`, `to`, and `anchor`, `place` when the drop gives a position) and column order requests that `planner.js` sends; the column order is the repeated field `wiid`, in the new order, or one `wiid` with `place` (`start`, `end`) ([Board column pages](#board-column-pages)). The Work Item create form sends the repeated field `tag` (tag ids), the create-from-column form one `tag`, the column's. The board create and configuration forms send the tag columns as the repeated field `tag`, in column order; `planner.js` reorders, adds and removes them in the form before submission; the configuration form also states the configuration it was opened with, and `Create list` and the column drag send their own fields ([Board column writes](#board-column-writes)). The photo routes send `multipart/form-data` with the file in the field `photo`. The consent form sends `decision` and the authorization request parameters as hidden fields ([security.md](security.md#consent)). `POST /admin/projects` sends `name` and the repeated field `owner` (user ids). Date-times are entered with `<input type="datetime-local" step="1">`, labelled "UTC", whose value `YYYY-MM-DDTHH:MM:SS` (seconds kept; a browser leaves out seconds that are zero) is a UTC date-time; dates with `<input type="date">` (`YYYY-MM-DD`). The application layer passes these values as strings and the business layer parses them (LA10); FR-PLT-008 governs display only. (U, 2026-12-01) A field that the route does not have, or one given twice that takes one value, is 400 `INVALID_REQUEST`, as an unknown or repeated member is on `/api/v1`; `csrf_token` is always accepted. The same for the parts of a photo, and for the parameters of every route: `QUERY_ROUTES` of `website/extract.rs` names the routes that take a query string, whose handlers refuse what they do not know, and every other route takes none. On a filtered list, a board and the cards of a column an unknown name is a key of the filter, `UNKNOWN_FIELD` ([Work Item filter](#work-item-filter)); the switcher, whose filter is read as a remembered one, drops it. `/oauth/authorize` and `/auth/callback`, which another party calls, ignore what they do not know (RFC 6749, 3.1 and 4.1.2). (P, rmp #295, #300) |
| Board drag and drop | On SortableJS `onEnd` [S118], when `evt.to` differs from `evt.from`, `planner.js` sends the card move with `to` = the column of `evt.to`. Position: among the cards of `evt.to` in DOM order (the elements of the `draggable` selector, `evt.newDraggableIndex` counting only these [S118]), skipping any other card with the moved card's `wiid` (FR-KBN-005): the card after `evt.item` gives `anchor` = its `wiid`, `place=before`; otherwise the card before it gives `place=after`; otherwise, an empty column, no position. A drop after the last loaded card of a partly loaded column therefore names that card with `after` (FR-KBN-026). A drop within one list (`evt.to` = `evt.from`) sends the column order request ([Board column pages](#board-column-pages)). A drag cancelled by Esc sends nothing (FR-KBN-051). After a move, `Move to start` or `Move to end`, `planner.js` applies the fragment of the answer ([architecture.md](architecture.md#board-page), Move), and after every move or reorder it reads the board again ([Board refresh](architecture.md#board-refresh)). Column reorder (FR-KBN-047, `owner` only): on the end of a column drag, `planner.js` sends `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` for the dragged column with its neighbour ([Board column writes](#board-column-writes), FR-KBN-070) and applies the order of the answer. Sortable options and the Esc handling: [architecture.md](architecture.md#board-page). |
| Write responses | Success: the fragment that replaces the changed element; a creation in, or a deletion from, a paged list reloads the page or replaces the section that holds the list (the comments of the drawer, the activity of the Work Item page), so the list, its total and its block stay true ([List pages](#list-pages), Writes); any other deletion returns an empty body with 200, which htmx swaps in; the column place request returns the columns of the board in order, `column_order.html`; the card move and the card order with `place` return the places of the card ([Board drag and drop](#website-routes)), or 204 when they do not come from the page of the board; the card order that names the cards returns 204; all of them with or without `HX-Request` (P, rmp #300). `POST /projects/{p}/boards` returns 200 with `HX-Redirect: /projects/{p}/boards/{id}`, a full page load of the new board, since W7 pages are full pages (htmx ignores response headers on 3xx [S86]); `DELETE /projects/{p}/boards/{id}` returns 200 with `HX-Redirect: /projects/{p}/boards?all=1`, the project's board list, never the remembered board (U, 2026-12-01; `all`: P, rmp #223). Board page context (P, rmp #223): a write sent from a board page carries the form field `context=board` (`POST …/workitems` from a column, `PATCH …/boards/{id}/columns/{column_id}`). The `Save` of the configuration form, `Create list` and `Remove list`, which only a board page sends, need no `context`. They and a creation from a column with `context=board` are answered 200 with `HX-Redirect` to the board page as shown, filter included: the path and query of `HX-Current-URL` when its origin equals that of `PLANNER_PUBLIC_URL` and its path is `/projects/{p}/boards/{id}`, otherwise `/projects/{p}/boards/{id}` ([security.md](security.md#website-sessions), the same open-redirect rule); a WIP limit change is answered with the column header fragment. A Work Item write sent from the drawer, on a board or on the Work Item list, carries `drawer=1`, one sent from the Work Item page `place=page`; each has its own responses: [Drawer requests](#drawer-requests), [Work Item page requests](#work-item-page-requests). |
| Refusals | Every page has one fixed error area, `<div id="errors">`. The error fragment, its content and how field errors move next to their controls are in [architecture.md](architecture.md#error-display). Each field's message comes from a catalogue in `planner-web`, keyed on the field error's `code`, `field` and `requirement` ([architecture.md](architecture.md#field-messages)); `BusinessError` and the `/api/v1` problem details carry no message member (U, 2026-12-01; display: U, 2026-12-03). An error response carries the error fragment, the status of [Status mapping](#status-mapping), `HX-Retarget: #errors` and `HX-Reswap: innerHTML`. The retarget replaces the request's target before the swap [S86], so the request's own target, the submitting form included, is untouched; `innerHTML` keeps the `#errors` element whatever `hx-swap` the request carried. htmx 4 swaps 4xx and 5xx responses [S86]. `planner.js` puts the error fragment of a refused move or order into the same area. (U, 2026-12-01; `HX-Reswap`: implemented in `planner-web` `website/render.rs`, no user decision) A field value that is not a number is a field error, not a general one ([Field numbers](#field-numbers)). Every error on a request without `HX-Request: true` is answered with the error page, `error.html` of `planner-web`, with the error's status: its own minimal shell, the brand link to `/` and the error fragment in `<div id="errors">`, without its close button. It never renders the logged-in layout, with or without a session. (U, 2026-12-01; minimal shell: U, 2026-12-02) The refusals P5 raises (413 `PAYLOAD_TOO_LARGE`, 408 `REQUEST_TIMEOUT`, 503 `PROCESSING_TIMEOUT`) use the same error fragment, with `HX-Retarget: #errors`, on an htmx request, and the error page on any other request. (U, 2026-12-01) |
| Protocol mechanisms | P1–P9 as in [layered-architecture.md](layered-architecture.md#http-protocol-mechanisms): every non-`GET` route passes the CSRF checks (P4, [security.md](security.md#csrf)); P5 sets the timeouts and the body limits, including those of the photo routes. |

### Drawer requests

The drawer of the board page and of the Work Item list ([architecture.md](architecture.md#board-drawer)) reads and writes a Work Item section by section. FR-KBN-073…079, FR-VIEW-058…060. (P, rmp #278; list: P, rmp #282, #283)

| `{section}` | Holds | Form (`edit=1`) |
|-------------|-------|-----------------|
| `main` | `title`, state, blocked notice, `desc` | `title` and `desc` |
| `planend`, `planstart`, `starteddt`, `parent` | the field of that name | that field |
| `assignee`, `sprint`, `release`, `tags` | the field of that name; for a caller who can write, its select or tag list | none |

`GET …/workitems/{id}/panel/{section}` returns the section as the drawer shows it, or, with `edit=1`, its form. An unknown section, and `edit=1` on a section without a form, are 404 `NOT_FOUND`.

A write to the Work Item carries `drawer=1`: a form field, or the query string for `DELETE` ([security.md](security.md#csrf)). The server does not read it: a request without `place=page` ([Work Item page requests](#work-item-page-requests)) is answered as one of the drawer. Every successful response except that of the deletion ends with the body of the Work Item's card or row, chosen by `HX-Current-URL`, whose origin must be that of `PLANNER_PUBLIC_URL`. From a board page: the card body, read from that board whatever its filter, `hx-swap-oob="outerHTML:.planner-card-body[data-wiid='<id>']"`, which htmx 4.0.2 swaps into every card of the Work Item on the page [S166]. The body carries every tag, and `planner.js` hides in each card the tag of its own column (FR-KBN-040; [architecture.md](architecture.md#board-page), Card tags). From `/projects/{p}/workitems` of the same project: the row body, `fragments/wi_row_body.html`, from `work_item_row` ([business-outputs.md](business-outputs.md#work-item-rows)), `hx-swap-oob="outerHTML:.wi-row-body[data-wiid='<id>']"`. It is sent whether or not the Work Item still satisfies the filter (FR-VIEW-060), and its tag links keep the filter, resolved in mode `Remembered`, and the `order` of that address. When a read fails, or the request comes from any other page, the body is left out: the write itself succeeded. Writes of comments answer the comments section instead ([List pages](#list-pages)). Before the card or row body comes:

| Write | Response |
|-------|----------|
| `PATCH …/workitems/{id}` with `section` = `main`, `planend`, `planstart`, `starteddt` or `parent` | That section, no longer in edit; for `parent`, also the parent link at the top of the drawer, out of band. `work_item_panel` is read again after the write, for the title of the parent and the blocked notice. Another `section` is 400 `INVALID_REQUEST`, and nothing is written. |
| `PATCH …/workitems/{id}` without `section` (`assignee`, `sprint`, `release`) | Nothing: the select already shows the choice. |
| `POST …/close`, `/reopen` | The section `main`, read again in the same way |
| `PUT`, `DELETE …/tags/{tag_id}` | The Work Item's tags as they stand after the write, as pills, each with its id in `data-panel-tag`: a tag replaced by the one applied is not among them (FR-TAG-016) |
| `DELETE …/workitems/{id}?drawer=1` | Empty 200, without a card or row body and, on the list too, without `HX-Refresh`: `planner.js` removes the cards or the row |

Each `PATCH` holds only the fields changed (FR-KBN-076, FR-KBN-077); an absent field stays as it is. The columns, the counts and the filter of the board follow when the drawer closes: `planner.js` fetches the board page with `HX-Request: true` ([architecture.md](architecture.md#board-refresh)). The list does the same with its own address, and follows the 303 of a page that no longer exists ([architecture.md](architecture.md#work-item-list)).

### Bulk edit requests

The bulk edit of the Work Item list ([architecture.md](architecture.md#bulk-edit)): the operation of [Bulk edit](#bulk-edit), as a form. FR-VIEW-090…103. (P, rmp #288)

| Request | Response |
|---------|----------|
| `GET …/workitems/bulk` | The fields of the panel, `fragments/wi_bulk.html`, from `assignee_options`, `bulk_edit_options` and `tag_options` ([business-outputs.md](business-outputs.md#bulk-edit)) |
| `GET …/workitems/bulk/fields?kind=` | `kind` repeated, the kinds selected. `div[data-parents="<kinds>"]`, the kinds that a parent may have (empty: none), with one `p[data-bulk-why="sprint\|release\|parent"]`, the reason, for each of these fields that the bulk edit does not admit for all of them (FR-VIEW-096; P, rmp #295) |
| `GET …/workitems/bulk/parents?q=&kind=` | `kind` as above. The first 20 open Work Items, by ascending `id`, that satisfy the free text `q` of the [Work Item filter](#work-item-filter) and whose kind is allowed as the parent of every kind given; `More match: refine the search` when there are more. No kind in common: `No Work Item found`. An empty `q`: empty 200. The business layer chooses the candidates (LA1); the kinds only narrow the search: the `POST` decides |
| `POST …/workitems/bulk` | 200 with the outcome, `fragments/wi_bulk_result.html`, also when some or all Work Items were refused |

Fields of the `POST`: `wiid`, `add_tags` and `remove_tags`, repeated; `state`, `assignee`, `sprint`, `release` and `parent`. A field that is absent or empty is no change; `none` clears `assignee`, `sprint`, `release` or `parent`. A value that is not a number: [Field numbers](#field-numbers). For the two `GET`s above, a `kind` missing or of no kind is 400 `VALIDATION_FAILED`, field `kind`, `REQUIRED` (FR-VIEW-096) or `MALFORMED` (FR-WI-001).

The outcome is `[data-bulk-done]` with the message when every Work Item was accepted. Otherwise it is an alert with how many were updated and one line `[data-bulk-left="<id>"]` for each that was not: the message of the refusal and the data it names ([architecture.md](architecture.md#error-messages), Data named), with links (FR-PLT-010), or, after a failure in the middle, that the server failed at it or did not reach it. A refusal of the whole operation is the error fragment, bound to its field ([architecture.md](architecture.md#field-bound-refusals)).

### Work Item page requests

The Work Item page ([architecture.md](architecture.md#work-item-page)) uses the sections, the routes and the `PATCH` rules of [Drawer requests](#drawer-requests). Its requests carry `place=page`: a form field, or the query string for `GET` and `DELETE`; a tag `PUT` may use either. FR-VIEW-065…088. (OQ-204 to OQ-211, OQ-213 to OQ-215: coordinator defaults; P, rmp #284 to #287)

No response holds a card body, a row body or any other out-of-band element: after a write the page reads its own address again ([architecture.md](architecture.md#work-item-page), Refresh after a write).

| Request with `place=page` | Response |
|---------------------------|----------|
| `GET …/workitems/{id}/panel/{section}` | The section, or with `edit=1` its form, in the markup of the page. The 404s are those of the drawer. |
| `PATCH …/workitems/{id}` with `section` | That section, no longer in edit, from `work_item_page` ([business-outputs.md](business-outputs.md#work-item-page-and-activity)) read after the write |
| `PATCH …/workitems/{id}` without `section` | Empty 200 |
| `POST …/close`, `/reopen` | The section `main` |
| `PUT`, `DELETE …/tags/{tag_id}` | The Work Item's tags as they stand after the write, as pills, each with its id in `data-panel-tag`: a tag replaced by the one applied is not among them (FR-TAG-016) |
| `DELETE …/workitems/{id}` | 200 with `HX-Redirect: /projects/{p}/workitems?state=open&order=desc`, the address of the navigation entry (FR-VIEW-055, FR-VIEW-068) |
| `POST …/comments`, `DELETE …/comments/{id}` | The section `#activity` ([List pages](#list-pages), Writes: activity) |
| `GET`, `PATCH …/comments/{id}`, `GET …/comments/{id}/edit` | The comment, or its form, in the markup of the page; the link of its date-time keeps the parameters of `HX-Current-URL` |

The blocking links exist on this page only (FR-WI-040), so their requests need no `place`:

| Request | Response |
|---------|----------|
| `GET …/links/new` | The form that adds a link: for an Issue, a choice between `is blocked by` and `blocks`; for any other kind, a hidden `role=blocked_by` (FR-VIEW-078) |
| `GET …/links/search?role=&q=` | The first 20 Work Items, by ascending `id`, that satisfy the free text `q` of the [Work Item filter](#work-item-filter) (`title`, or `#<id>`), each as a radio button whose `data-block-url` is the address of its link; `More match: refine the search` when there are more. `role=blocked_by`: Issues only. Left out: the Work Item itself and those already linked in that direction. An empty `q`: empty 200. The query itself leaves them out, so one page is read. A `role` missing or unknown: 400 `INVALID_REQUEST`. `blocks` on a Work Item that is not an Issue: 409 `WI_BLOCKER_NOT_ISSUE`, FR-WI-009. |
| `PUT`, `DELETE …/blocks/{blocked_id}` | The section `#links` of the Work Item named by `shown` ([WEBSITE routes](#website-routes), Blocking-link requests) |

The business layer chooses the candidates and tells whether more match (LA1): the handler passes `role` and `q` and leaves nothing out itself.

### List pages

FR-PLT-027…032, FR-PLT-039, FR-PLT-040. One mechanism for every paged list of the WEBSITE; the block's markup, texts and page numbers are in [architecture.md](architecture.md#pagination-block). (Presentation and block: U, 2026-12-27; page size: U, 2026-12-29, OQ-248, and coordinator defaults, OQ-249 to OQ-253; its parameters: coordinator, 2026-12-29, rmp #307; the rest: P, rmp #232)

| Page | List | Page | Page size | Other parameters that its page and size links keep |
|------|------|------|-----------|----------------------------------------------------|
| `/projects/{p}/workitems` | Work Items | `page` | `limit` | the filter, `order` |
| `/projects/{p}/workitems/{id}` | children | `children_page` | `children_limit` | `activity`, `activity_order`, `activity_limit`, `activity_page` |
| `/projects/{p}/workitems/{id}` | activity: comments and history | `activity_page` | `activity_limit` | `children_limit`, `children_page`, `activity`, `activity_order` |
| `/projects/{p}/tags`, `/members` | the tags, the members | `page` | `limit` | the [filter](#tag-and-member-filter), `order` |
| `/projects/{p}/sprints`, `/releases` | the Sprints, the Releases | `page` | `limit` | the [filter](#sprint-and-release-filter), `order` |
| `/projects/{p}/boards` | boards | `page` | `limit` | `search`, `order`, and always `all=1` |
| `/projects/{p}/audit`, `/admin/audit` | audit entries | `page` | `limit` | the [filter](#audit-filter), `order` |
| `/projects`, `/` without a current project | projects | `page` | `limit` | `search`, `order`; the links of `/` go to `/projects` |
| `/admin/projects` | every project | `page` | `limit` | `search`, `order` |
| `/admin/projects/{p}` | the members of the project | `page` | `limit` | the [filter](#tag-and-member-filter), `order` |
| `/admin/users` | users | `page` | `limit` | `state`, `search`, `order` |
| `/tokens` | active tokens | `page` | `limit` | `order` |

| Aspect | Rule |
|--------|------|
| Page | 1-based, digits only. Absent or empty: page 1. A page link to page 1 omits the parameter; on the board list it is `?all=1`, because an empty query opens the remembered board (FR-KBN-061). |
| Canonical address | Every list with a filter bar answers 303 to its canonical address when the address read is not that one, as the [Work Item list](#work-item-filter): the filter that the business layer applied, trimmed, then the parameters of Size in addresses, an `order` only when the address gives one. Exceptions: the board list without a query and without a remembered board, which stays at the address opened; and the request of the filter bar of an audit log (Refusal of a filter, below). |
| Refusal of a filter | On the audit logs the filter bar is `form[data-filter-ask]`: `planner.js` sends the `GET` with `HX-Request`. An accepted filter is answered 200, empty body, with `HX-Redirect` to the canonical address, which the browser opens; a refused one as any refusal to htmx, the alert in `#errors`, so the page, its address and what the user typed stay (FR-AUD-031). An address opened with a refused filter gives the error page. |
| Page size | The WEBSITE passes the text of the size parameter to the business layer as `PageInput::limit`, exactly as given, an empty one included, and never defaults, corrects or refuses it: the values accepted, the default and the refusals are those of [Pagination](#pagination), and a refusal, whose `field` is `limit` for each of the three parameters, is shown on the error page. Where an address holds two lists, or a request answers with a page of a list after a write, it asks `IWorkItemService::page_limit` for the number that each text states, before any other operation, and gives that number to the lists ([business-outputs.md](business-outputs.md#common-types)). It passes a page above 1 as `PageInput::page`; the business layer computes `offset` = (page − 1) × `limit`, in 64 bits. The WEBSITE takes no `offset` on a list page. The number of pages and the current size come from `ResultPage::limit`, the limit applied. |
| Size in addresses | Written only when the address read or the size chosen gives it, as the number applied; a choice of 100 writes `limit=100`. Order of the parameters: the filter or `all=1`, `order`, `limit`, `page`; on the Work Item page `children_limit`, `children_page`, `activity`, `activity_order`, `activity_limit`, `activity_page`. Every page link, order control, change of filter, canonical redirect, redirect beyond the last page and return after a write keeps it. A link to another list, the navigation and the project switcher carry none: the size is not remembered (FR-PLT-040). |
| Size chosen | The link of a size is the address of the list with that size and without the page parameter of that list only, so it opens page 1 of it; on the Work Item page the other list keeps its page and its size. |
| Malformed | A page that is `0`, has a sign or a non-digit, or a page or size parameter given twice: 400 `INVALID_REQUEST` with the error page, naming the parameter; no service is called. A digit string too large for `u32` is a page beyond the last. |
| Beyond the last page | Page > 1 and `offset` ≥ `total`: 303 See Other [S90 §15.4.4] to the same address with the last page (max(1, ⌈`total` / `limit`⌉), with the limit applied), so the address states the page shown (FR-PLT-030, FR-PLT-032). On the Work Item page, one redirect corrects both page parameters and keeps both sizes. |
| Navigation | Plain links (`<a href>`), a full page load: the browser's address, Back control and bookmarks need no script (FR-PLT-030). On the Work Item page a page or size link ends with `#children` or `#activity`, the `id` of the list's section, so the browser stays at the list. The links of the activity (choice, order, pages, sizes) also carry `hx-get` to the same address, `hx-select` and `hx-target` `#activity`, `hx-swap="outerHTML"` and `hx-push-url="true"`: with script, only the section changes, and the address follows (FR-VIEW-083). |
| Activity of the Work Item page | `activity=comments` or `activity=history`; absent or empty, all the activity. `activity_order=desc` or `activity_order=asc`, read by `IWorkItemService::list_order`; absent or empty, oldest first (U, 2026-12-29, OQ-260). Any other value, or a parameter given twice: 400 `INVALID_REQUEST`. The addresses that the server writes leave out each of these two parameters and each page at its default, so of the orders they carry only `desc`; the two sizes follow Size in addresses, above, with the order of all six. A link that changes the choice or the order opens page 1 and keeps the other, `activity_limit`, `children_limit` and `children_page` (FR-VIEW-081 to FR-VIEW-083). |
| Filter | A filter bar submission, a token's remove link and Clear carry no `page`, so they open page 1 (FR-PLT-030). On the Work Item list they keep the `order` and the `limit` that the address carries, as do the state selector, the tag links of the rows and `Show all`, which also open page 1; the order control keeps the `limit` (FR-VIEW-052, FR-VIEW-054, FR-VIEW-057, FR-VIEW-062). |
| Order of the Work Item list | `order=asc` or `order=desc`; absent, ascending, and no link adds it except the order control (FR-VIEW-053, FR-VIEW-054), the navigation entry below and the link to all the open Issues of the [Overview page](architecture.md#overview-page) (FR-VIEW-114). The entry `Work Items` of `nav_project.html` links to `/projects/{p}/workitems?state=open&order=desc`, a canonical address (FR-VIEW-055). The project switcher links to the list without a query ([Project switcher targets](#project-switcher-targets)). |
| Writes: tables | A creation in, or a deletion from, a list shown on its own page (Work Items, tags, Sprints, Releases, members, administrator projects), the revocation of a token and the user actions of `/admin/users` are answered 200, empty body, `HX-Refresh: true`: htmx reloads the page at its address [S172], and the server renders rows, summary and block again. The create forms use `hx-swap="none"`. After a deletion that empties the last page, Beyond the last page applies. A created element is on the page its position in the order gives, which need not be the page shown. A `DELETE` whose `HX-Current-URL` is not the list's page (a Sprint or Release deleted on its own item page) keeps the empty 200 body. The members have two pages, and a removal reloads either; a project deleted on its administration page opens the list, `HX-Redirect: /admin/projects` (FR-PRJ-039, FR-PRJ-040). An edit, activation, close or release whose `HX-Current-URL` is the list of Sprints or Releases is answered in the same way, `HX-Refresh: true`; from the item page, with the fragment (FR-SPR-050, FR-REL-032). A Work Item is deleted in the drawer or on its page only, with the responses of [Drawer requests](#drawer-requests) and [Work Item page requests](#work-item-page-requests). Boards: creation and deletion navigate, as [above](#website-routes). |
| Writes: comments of the drawer | `POST …/comments` and `DELETE …/comments/{id}` without `place=page` are answered with the whole comments section (`fragments/comments.html`: form slot, list, block) of the Work Item that the write names in its output, swapped into `#comments` with `outerHTML`: after a creation at the last page, which holds the new comment; after a deletion at the page shown (`page` in the query string of the `hx-delete`), or the last page if that one no longer exists. Both writes carry the `limit` of the section shown, when it has one, in the query string, so the pages are counted with it and the new section keeps it; the routes that draw the form or the comment again pass it on ([WEBSITE routes](#website-routes)). |
| Writes: activity | With `place=page`, the same two writes are answered with the whole section `#activity` (`fragments/wi_activity.html`), in the choice, the order and the size of `HX-Current-URL`, a parameter absent or malformed there counting as its default, except a size, which goes to the business layer as given: a size refused refuses the request before the write, and nothing changes. After a creation: the page that holds the new comment, the first when the newest come first, else the last; from `activity=history`, which holds no comment, in all the activity. After a deletion: the page shown, or the last one if it no longer exists. `HX-Replace-Url` [S172] gives the address of what is shown, `children_limit`, `children_page` and `activity_limit` included. After the swap, `planner.js` gives the page and size links of the children the same `activity`, `activity_order`, `activity_limit` and `activity_page` (FR-PLT-030, FR-PLT-040). A focus lost with the old section goes to the text of a new comment after a creation, else to the section. |
| Drawer | The drawer shows the comments in pages too ([architecture.md](architecture.md#board-drawer)). `GET …/comments?limit=M&page=N` returns the comments section, rendered for the drawer; it takes `order` too, before them; the links of the pages keep `order` and `limit`, those of the sizes `order`; a draft of a comment being edited opens it at the page and size of the draft ([architecture.md](architecture.md#drafts)); the list is the first thing asked, so its refusals are those of `/api/v1` (LA35); a page beyond the last returns the last page, without a redirect. A Work Item without comments has "No comments yet" in place of the list and its block (FR-PLT-031), and the form slot stands above the list. Its page and size links carry `hx-get` to this route, target `#comments`, swap `outerHTML`, and as `href` the Work Item page's address with `activity=comments&activity_limit=M&activity_page=N#activity`, the same comments, for a new tab, with `activity_order=desc` only when the `order` of the section is `desc`. The drawer opens on another Work Item without a `limit` (FR-PLT-040), unless a draft states one. The drawer's comment form and delete buttons send `drawer=1`. After a creation the focus goes to "New comment"; after any other swap of the section, a page or size link's included, a lost focus goes to the current page link of the block, else to "New comment", else to the section. The board or list does not scroll. Its address does not carry the drawer's page or size: the drawer itself is not in the address. |
| Edits | A `PATCH`, a Sprint's activation or close, a Release's release replace one row: the list keeps its elements, so its total stays true. |
| Token revocation | The revoked token's row stays until the list is loaded again (U, 2026-12-04), and the summary still counts it: summary and rows agree with each other, and both change at the next load. |
| Removed | The row fragments answered to `HX-Request` with `after`, the creation responses that inserted one row, and the macros `pager`, `name_pager` and `list_pager`. No route is removed. |

Level and role: **R**, **W** and the roles as in the [resource map](#resource-map); **A** = administrator (session); **S** = any session; **—** = no session. A request without a valid session to a route that needs one gets 401 with the login page ([security.md](security.md#website-sessions)).

| Route | Methods | Response | Level | Serves |
|-------|---------|----------|-------|--------|
| `/` | GET | 303 See Other [S90 §15.4.4] to `/projects/{q}`, `q` = `ProjectSwitcher.current` ([business-outputs.md](business-outputs.md#caller-and-projects)), resolved from the [remembered-project cookie](security.md#remembered-project-cookie); with no current project, 200 with the page of `/projects` | S | FR-PRJ-016, FR-PRJ-017 |
| `/projects` | GET (`search`, [Project and board search](#project-and-board-search); `page`, `limit`, `order`) | page: `ProjectListView` with the filter bar and the order control ([architecture.md](architecture.md#lists-of-projects-boards-and-tokens)); 303 to the canonical address | S | FR-PRJ-011, FR-PRJ-032…035 |
| `/projects/{p}` | GET / PATCH (`desc`) | page: the Overview ([architecture.md](architecture.md#overview-page)): `get_settings` first, the operation that `/api/v1` shares (LA35), then `project_overview` (`ProjectOverview`, [business-outputs.md](business-outputs.md#project-overview)) / fragment: the description block, as the page that sends it shows it (`DescPlace`) | R / W `owner` | FR-PRJ-010, FR-PRJ-038, FR-VIEW-019, FR-VIEW-020, FR-VIEW-106…121 |
| `/projects/{p}/edit` | GET | fragment: `desc` form; sent from `/admin/projects/{p}`, its dialog, `project_desc_dialog.html` | W `owner` | FR-PRJ-010, FR-PRJ-038 |
| `/projects/{p}/members` | GET (`role`, `search`, [Tag and member filter](#tag-and-member-filter); `page`, `limit`, `order`) / POST (`user`, `role`) | page: `MemberListView` with the role selector, filter bar and order control ([architecture.md](architecture.md#tag-and-member-lists)); 303 to the canonical address / `HX-Refresh` ([List pages](#list-pages)) | R / W `owner` | FR-ACC-001, FR-ACC-009, FR-ACC-018, FR-ACC-027…034 |
| `/projects/{p}/members/new` | GET | fragment: the dialog that adds a member, `member_add_dialog.html` | W `owner` | FR-ACC-009, FR-ACC-032 |
| `/projects/{p}/members/{user_id}/edit` | GET | fragment: the dialog that changes the role, `member_dialog.html`; 404 `NOT_FOUND` when the user is no member | W `owner` | FR-ACC-009, FR-ACC-033 |
| `/projects/{p}/members/{user_id}` | PATCH (`role`) / DELETE; `{user_id}` the user `id` only, digits ([Member designation](#member-designation)) | `HX-Refresh` | W `owner` | FR-ACC-009, FR-ACC-014, FR-ACC-034 |
| `/projects/{p}/user-search` | GET (`q`) | fragment: `UserSearchResult` | R `owner` | FR-ACC-019, FR-ACC-020 |
| `/projects/{p}/workitems` | GET (the filter, [Work Item filter](#work-item-filter); `page`, `limit`, `order`) / POST (repeated `tag`, `context`) | page: `WorkItemRowsView` with the state selector, filter bar and order control ([architecture.md](architecture.md#work-item-list)); 303 to the canonical address / `HX-Refresh` ([List pages](#list-pages)); with `context=board`, `HX-Redirect` ([above](#website-routes), Write responses) | R / W | FR-VIEW-002, FR-VIEW-035…063, FR-WI-002…005, FR-WI-038, FR-WI-039 |
| `/projects/{p}/filter-values` | GET (`view` `list` or `board`; optional `field`, `op` `eq`, `not` or `or`, `q`) | fragment: the suggestions of the filter bar: without `field`, the fields of the view; with `field`, its operators; with `field` and `op`, its values ([business-outputs.md](business-outputs.md#work-item-filter), `FilterSuggestions`). An empty `field` or `op` is no field or operator, and is refused | R | FR-VIEW-047 |
| `/projects/{p}/tag-search` | GET (`q`) | fragment: the ids of the tags whose written form contains `q`, all of them, for the tag lists of the drawer, of the Work Item page and of the bulk edit (`search_tags`, [business-outputs.md](business-outputs.md#sprints-and-releases)); `/api/v1` has no search of tags | R | FR-KBN-076, FR-VIEW-073, FR-VIEW-095 |
| `/projects/{p}/workitems/new` | GET (`parent`) | fragment: the create dialog, `wi_form.html` ([architecture.md](architecture.md#board-page), Form dialogs). From one business read, `creation_options` ([business-outputs.md](business-outputs.md#sprints-and-releases)). With `parent`, a Work Item `id`: that parent filled in and only the kinds it admits offered; empty is none; no number is a field error ([Field numbers](#field-numbers)); 404 `NOT_FOUND` when it does not exist; 409 `WI_PARENT_NOT_ALLOWED`, FR-WI-016, when its kind admits no child. No child is chosen yet, so the refusal names no `child_kind`, and `allowed_parent_kinds` has every kind that admits a child | W | FR-WI-002…005, FR-VIEW-063, FR-VIEW-076 |
| `/projects/{p}/workitems/bulk` | GET / POST (repeated `wiid`, `add_tags`, `remove_tags`; `state`, `assignee`, `sprint`, `release`, `parent`) | fragment: the fields of the bulk edit / its outcome ([Bulk edit requests](#bulk-edit-requests)) | W | FR-VIEW-090…103 |
| `/projects/{p}/workitems/bulk/fields` | GET (repeated `kind`) | fragment: which of the fields Sprint, Release and Parent the bulk edit admits for these kinds, and why not ([Bulk edit requests](#bulk-edit-requests)) | W | FR-VIEW-096 |
| `/projects/{p}/workitems/bulk/parents` | GET (`q`, repeated `kind`) | fragment: the Work Items that can be the parent of the selected ones | W | FR-VIEW-095 |
| `/projects/{p}/workitems/{id}` | GET (`children_page`, `children_limit`, `activity`, `activity_order`, `activity_page`, `activity_limit`) / PATCH (`section`, `place`), DELETE (`place`) | page: the [Work Item page](architecture.md#work-item-page), from `WorkItemPageView`, a page of its children (`list_work_item_rows` with `parent={id}`) and a page of its activity (`WorkItemActivityView`) ([business-outputs.md](business-outputs.md#work-item-page-and-activity)) / as [Drawer requests](#drawer-requests) and [Work Item page requests](#work-item-page-requests) | R / W | FR-WI-020, FR-WI-022, FR-KBN-076, FR-KBN-077, FR-VIEW-065…088 |
| `/projects/{p}/workitems/{id}/panel` | GET | fragment: the content of the drawer (`WorkItemPanelView`, [business-outputs.md](business-outputs.md#work-items-and-comments)), with its header out of band; the comments load by their own request | R | FR-KBN-044, FR-KBN-073…075 |
| `/projects/{p}/workitems/{id}/panel/{section}` | GET (`edit`, `place`) | fragment: one section of the drawer or of the Work Item page, or its form ([Drawer requests](#drawer-requests), [Work Item page requests](#work-item-page-requests)) | R; with `edit=1`, W | FR-KBN-076, FR-KBN-077, FR-VIEW-073 |
| `/projects/{p}/workitems/{id}/close`, `/reopen` | POST (`place`) | fragment: the section `main` ([Drawer requests](#drawer-requests), [Work Item page requests](#work-item-page-requests)) | W | FR-WI-007, FR-WI-008 |
| `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT, DELETE (`place`) | fragment: the Work Item's tags ([Drawer requests](#drawer-requests), [Work Item page requests](#work-item-page-requests)) | W | FR-TAG-005, FR-TAG-006, FR-KBN-076, FR-VIEW-073 |
| `/projects/{p}/workitems/{id}/links/new` | GET | fragment: the form that adds a blocking link ([Work Item page requests](#work-item-page-requests)) | W | FR-VIEW-078, FR-WI-040 |
| `/projects/{p}/workitems/{id}/links/search` | GET (`role`, `q`) | fragment: the Work Items that a new link may name ([Work Item page requests](#work-item-page-requests)) | W | FR-VIEW-078 |
| `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT, DELETE (`shown`) | fragment: the section of the blocking links of the Work Item named by `shown` ([below](#website-routes)) | W | FR-WI-009, FR-WI-017, FR-WI-023, FR-VIEW-077 |
| `/projects/{p}/workitems/{id}/comments` | GET (`page`, `limit`, `order`) / POST (`limit`, `place`) | fragment: the comments section of the drawer; after a `POST` with `place=page`, the activity ([List pages](#list-pages), Writes, Drawer) | R / W | FR-CMT-002, FR-CMT-004, FR-CMT-016 |
| `/projects/{p}/workitems/{id}/comments/new` | GET (`limit`) | fragment: comment form of the drawer, `NOTE` selected and no empty option; the server still requires `kind`. The Work Item page holds its form (FR-VIEW-084) | W | FR-CMT-004, FR-CMT-005, FR-CMT-015 |
| `/projects/{p}/comments/{id}` | GET, PATCH, DELETE (`page`, `limit`, `place`) | fragment: comment; after `DELETE`, the comments section, or with `place=page` the activity | R / W per [resource map](#resource-map) | FR-CMT-006, FR-CMT-007, FR-CMT-010 |
| `/projects/{p}/comments/{id}/edit` | GET (`page`, `limit`, `place`) | fragment: text form | as PATCH | FR-CMT-006, FR-CMT-008 |
| `/projects/{p}/tags` | GET (`type`, `search`, [Tag and member filter](#tag-and-member-filter); `page`, `limit`, `order`) / POST | page: `TagListView` with the type selector, filter bar and order control ([architecture.md](architecture.md#tag-and-member-lists)); 303 to the canonical address / `HX-Refresh` ([List pages](#list-pages)) | R / W | FR-TAG-001…011, FR-TAG-022…026 |
| `/projects/{p}/tags/new` | GET | fragment: the dialog that creates a tag, `tag_dialog.html` | W | FR-TAG-002, FR-TAG-026 |
| `/projects/{p}/tags/{id}` | GET / PATCH, DELETE | fragment: tag row / `HX-Refresh` | R / W | FR-TAG-009, FR-TAG-010 |
| `/projects/{p}/tags/{id}/edit` | GET | fragment: the dialog that edits the tag, `tag_dialog.html` | W | FR-TAG-009, FR-TAG-026 |
| `/projects/{p}/sprints` | GET (`state`, `search`, [Sprint and Release filter](#sprint-and-release-filter); `page`, `limit`, `order`) / POST | page: the list with the state selector, filter bar and order control ([architecture.md](architecture.md#sprint-and-release-lists)); 303 to the canonical address, as for the [Work Item list](#work-item-filter) / `HX-Refresh` ([List pages](#list-pages)) | R / W | FR-SPR-002…006, FR-SPR-038…051 |
| `/projects/{p}/sprints/new` | GET | fragment: the dialog that creates a Sprint, `sprint_dialog.html` | W | FR-SPR-003, FR-SPR-049 |
| `/projects/{p}/sprints/{id}` | GET / PATCH, DELETE | page: `SprintView`, the progress, and every Work Item of the Sprint in three groups, shown whole, with no page parameter and no pagination block (`PlanningItems`, [business-outputs.md](business-outputs.md#planning-items)) / `PATCH`: fragment: Sprint; `DELETE`: empty; from the list page, both `HX-Refresh` ([List pages](#list-pages)) | R / W | FR-SPR-021…023, FR-SPR-030…037 |
| `/projects/{p}/sprints/{id}/edit` | GET | fragment: from the list page, the dialog that edits the Sprint, `sprint_dialog.html`; from the item page, the inline form, `sprint_form.html` | W | FR-SPR-022, FR-SPR-049, FR-SPR-051 |
| `/projects/{p}/sprints/{id}/activate`, `/close` | POST | fragment: Sprint; from the list page, `HX-Refresh` ([List pages](#list-pages)) | W | FR-SPR-007…009, FR-SPR-050 |
| `/projects/{p}/releases` | GET (`state`, `search`, [Sprint and Release filter](#sprint-and-release-filter); `page`, `limit`, `order`) / POST | page: the list with the state selector, filter bar and order control ([architecture.md](architecture.md#sprint-and-release-lists)); 303 to the canonical address, as for the [Work Item list](#work-item-filter) / `HX-Refresh` ([List pages](#list-pages)) | R / W | FR-REL-002, FR-REL-031…035 |
| `/projects/{p}/releases/new` | GET | fragment: the dialog that creates a Release, `release_dialog.html` | W | FR-REL-002, FR-REL-032 |
| `/projects/{p}/releases/{id}` | GET / PATCH, DELETE | page: `ReleaseView`, the progress, and every Work Item of the Release in three groups, shown whole, with no page parameter and no pagination block (`PlanningItems`, [business-outputs.md](business-outputs.md#planning-items)) / `PATCH`: fragment: Release; `DELETE`: empty; from the list page, both `HX-Refresh` ([List pages](#list-pages)) | R / W | FR-REL-016, FR-REL-019, FR-REL-020, FR-REL-027…030 |
| `/projects/{p}/releases/{id}/edit` | GET | fragment: from the list page, the dialog that edits the Release, `release_dialog.html`; from the item page, the inline form, `release_form.html` | W | FR-REL-019, FR-REL-032, FR-REL-035 |
| `/projects/{p}/releases/{id}/release` | POST (`releaseddt`) | fragment: Release; from the list page, `HX-Refresh` ([List pages](#list-pages)) | W | FR-REL-004, FR-REL-005, FR-REL-013, FR-REL-032 |
| `/projects/{p}/boards` | GET (`all`, `search`, [Project and board search](#project-and-board-search); `page`, `limit`, `order`) / POST | page: `BoardListView` with the filter bar and the order control ([architecture.md](architecture.md#lists-of-projects-boards-and-tokens)); a full-page `GET` with an empty query string reads the [remembered-board cookie](security.md#remembered-board-cookie) and answers 303 to the remembered board when there is one; any other query never reads it, and is answered 303 to its canonical address, which has `all=1`, as the switcher's `All boards` and every link of the list / `HX-Redirect` | R / W `owner` | FR-KBN-001, FR-KBN-016, FR-KBN-057, FR-KBN-061, FR-KBN-063, FR-KBN-085…089 |
| `/projects/{p}/boards/switcher` | GET (`q`, `current`, and the filter) | fragment: the switcher's board items whose `name` contains `q` ignoring letter case, among every board of the project, first 200 in switcher order, each linking with the filter given (`BoardSwitcher`, [business-outputs.md](business-outputs.md#board-read)), after the recent boards of the cookie when there is no search; asked by every search | R | FR-KBN-053, FR-KBN-054 |
| `/projects/{p}/boards/new` | GET | fragment: create form (name, ordered tags) | W `owner` | FR-KBN-016, FR-KBN-022 |
| `/projects/{p}/boards/{id}` | GET (the filter without `state`) / PATCH (`name`, `columns`, repeated `tag`, `base`, `base_name`, repeated `base_tag`; [Board column writes](#board-column-writes)), DELETE | page: `BoardView`; 303 to the canonical address; a 200 full page writes the [remembered-board cookie](security.md#remembered-board-cookie); with `HX-Request` (the [board refresh](architecture.md#board-refresh)), the same page without the 303 and without the cookie / `HX-Redirect` ([above](#website-routes), Write responses) | R / W `owner` | FR-KBN-002…006, FR-KBN-023, FR-KBN-034, FR-KBN-035, FR-KBN-037, FR-KBN-040, FR-KBN-053, FR-KBN-058…062, FR-KBN-068 |
| `/projects/{p}/boards/{id}/edit` | GET | fragment: board configuration form | W `owner` | FR-KBN-003, FR-KBN-016, FR-KBN-023 |
| `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET (the filter without `state`; `offset`) | fragment: a page of cards from `offset`, 50 at most, the default that the business layer applies to a column; no `limit` is taken (FR-PLT-033, FR-PLT-035); then a pager item when more follow ([architecture.md](architecture.md#board-page), Load more) | R | FR-KBN-015, FR-KBN-034, FR-KBN-050, [Board column pages](#board-column-pages) |
| `/projects/{p}/boards/{id}/columns` | POST (`tag`; [Board column writes](#board-column-writes)) | `HX-Redirect` to the board as shown | W `owner` | FR-KBN-048, FR-KBN-070 |
| `/projects/{p}/boards/{id}/columns/{column_id}` | PATCH (`wip_limit`, `context`) / DELETE ([Board column writes](#board-column-writes)) | fragment: the column header / `HX-Redirect` to the board as shown | W `owner` | FR-KBN-036, FR-KBN-037 / FR-KBN-049, FR-KBN-070 |
| `/projects/{p}/boards/{id}/columns/{column_id}/place` | PUT (`anchor`, `place`; [Board column writes](#board-column-writes)) | fragment: the columns of the board, in order | W `owner` | FR-KBN-047, FR-KBN-070 |
| `/projects/{p}/boards/{id}/columns/{column_id}/new` | GET | fragment: the dialog that creates a Work Item from the column, `column_item_new.html`, with the fields `kind`, `title` and `desc`, a hidden `tag` (the column's; none for `open`) and `context=board` ([architecture.md](architecture.md#board-page), Form dialogs); `closed`, or a column not on the board, is 404 `NOT_FOUND`, from the business layer (`creation_column`) | W | FR-KBN-042, FR-KBN-066, FR-WI-005, FR-WI-039 |
| `/projects/{p}/boards/{id}/columns/new` | GET | fragment: the `Create list` form: the picker of the project's tags that define no column of the board (`BoardTagOptions`) | W `owner` | FR-KBN-048 |
| `/projects/{p}/boards/{id}/moves` | POST (`wiid`, `from`, `to`; optional `anchor`, `place`) | From the page of the board (`HX-Current-URL`, same origin, same board id): 200, fragment `card_places.html`, under the filter of that address (`CardPlacesView`, [business-outputs.md](business-outputs.md#board-read)). From anywhere else, or when that read fails: 204. The move is applied in every case. FR-KBN-028 binds the WEB API and the CLI only; `planner.js` always sends `from`. (P, rmp #295) | W | UC-KBN-001, FR-KBN-026 |
| `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT (repeated `wiid`, in the new order; or `wiid` and `place` `start` / `end`) | 204; with `place`, as the card move | W | FR-KBN-015, FR-KBN-043 |
| `/projects/{p}/gantt` | GET (`sprint`, `release`) | page: `GanttView` | R | FR-VIEW-003…018 |
| `/projects/{p}/audit` | GET (`action`, `from`, `to`, `search`, [Audit filter](#audit-filter); `page`, `limit`, `order`) | page: `AuditListView<ProjectAuditEntity>` with the action selector, filter bar and order control ([architecture.md](architecture.md#administration-lists)); each entry with its changes ([architecture.md](architecture.md#date-times-and-audit-changes)); 303 to the canonical address, or `HX-Redirect` to the filter bar ([List pages](#list-pages)) | R | FR-AUD-010, FR-AUD-012, FR-AUD-017, FR-AUD-023…031 |
| `/users/{id}` | GET | fragment: `UserCard` | S | FR-IDN-021, FR-IDN-030 (the read of FR-AUTH-027) |
| `/users/{id}/photo` | GET (optional `v`) | `image/webp`, always the current photo; or, on `IDN_NO_PHOTO`, 404 with an empty body, never the error page (an `<img>` source). `v`, the version of the photo, makes the address distinct: its value is not read, and only its presence chooses the `Cache-Control` ([architecture.md](architecture.md#user-photo-storage), Caching). `/api/v1` has no `v`. (coordinator, 2026-12-29, rmp #309) | S | FR-IDN-006, FR-IDN-034 ([architecture.md](architecture.md#user-photo-storage)). `/api/v1/users/{id}/photo` ignores cookies ([Authentication](#authentication)). |
| `/profile` | GET / PATCH (`name`, `email`, `displayname`) | page: own `ProfileView` / fragment | S | FR-IDN-006…008, FR-IDN-022 |
| `/profile/edit` | GET | fragment: profile form | S | FR-IDN-007 |
| `/profile/photo` | PUT (`multipart/form-data`), DELETE | fragment: photo, and the header avatar (Photo writes, below) | S | FR-IDN-006, FR-IDN-007, FR-IDN-034 |
| `/tokens` | GET (`page`, `limit`, `order`) | page: `ResultPage<TokenView>` of the user's active tokens, without a filter bar and without an order control ([architecture.md](architecture.md#lists-of-projects-boards-and-tokens)); no issue form (FR-AUTH-045) | S | FR-AUTH-005, FR-AUTH-044, FR-AUTH-072…074 |
| `/tokens/{id}/revoke` | POST | `HX-Refresh` ([List pages](#list-pages)): the list, loaded again, no longer has the token | S (own token) | FR-AUTH-004, FR-AUTH-005, FR-AUTH-028, FR-AUTH-074 |
| `/admin/projects` | GET (`search`; `page`, `limit`, `order`) / POST (`name`, repeated `owner`: user ids) | page: `AdministeredProjectListView` with the filter bar and the order control ([architecture.md](architecture.md#administration-lists)); 303 to the canonical address / `HX-Refresh` | A | FR-PRJ-008, FR-PRJ-024…031, FR-ACC-015 |
| `/admin/new-project` | GET | fragment: the dialog that creates a project, with the owner search, `project_dialog.html`. Not `/admin/projects/new`, which is the page of a project named `new` (FR-PRJ-036) | A | FR-ACC-015, FR-ACC-021, FR-PRJ-029 |
| `/admin/projects/{p}` | GET (the filter, `page`, `limit`, `order` of the members, as `/projects/{p}/members`) / DELETE | page: `ProjectAdministration` and `MemberListView` ([architecture.md](architecture.md#administration-page-of-a-project)): `administered_project` first, which decides who opens it, then `list_members`; 303 to the canonical address / from the list, `HX-Refresh`; from the page of the project, `HX-Redirect` to `/admin/projects` | A | FR-PRJ-008, FR-PRJ-009, FR-PRJ-031, FR-PRJ-036…041 |
| `/admin/user-search` | GET (`q`) | fragment: `UserSearchResult` | A | FR-ACC-021 ([below](#user-search)) |
| `/admin/users` | GET (`state`, `search`; `page`, `limit`, `order`) | page: `UserListView` with the state selector, filter bar and order control ([architecture.md](architecture.md#administration-lists)); 303 to the canonical address | A | FR-ACC-007, FR-ACC-013, FR-IDN-035…040 |
| `/admin/users/{id}` | GET / PATCH (`name`, `email`, `displayname`) | page: the user's `ProfileView` / fragment | A | FR-IDN-007 |
| `/admin/users/{id}/edit` | GET | fragment: profile form | A | FR-IDN-007 |
| `/admin/users/{id}/photo` | PUT (`multipart/form-data`), DELETE | fragment: photo; when `{id}` is the caller, also the header avatar (Photo writes, below) | A | FR-IDN-006, FR-IDN-007, FR-IDN-034 |
| `/admin/users/{id}/deactivate`, `/reactivate` | POST | `HX-Refresh` ([List pages](#list-pages)) | A | FR-IDN-010, FR-IDN-015, FR-IDN-040 |
| `/admin/users/{id}/admin` | PUT, DELETE | `HX-Refresh` ([List pages](#list-pages)) | A | FR-ACC-013, FR-ACC-016, FR-IDN-040 |
| `/admin/audit` | GET (`action`, `from`, `to`, `search`, [Audit filter](#audit-filter); `page`, `limit`, `order`) | page: the central audit log, `AuditListView<PlatformAuditEntity>`, as `/projects/{p}/audit` | A | FR-AUD-011, FR-AUD-012, FR-AUD-017, FR-AUD-023…031 |
| `/static/{name}` | GET | asset | — | [architecture.md](architecture.md#decisions) A5 |
| `/auth/login` (`return`), `/auth/callback`, `/auth/logout` | as in [security.md](security.md#oidc-login), [security.md](security.md#website-sessions) | redirect | as stated there | FR-IDN-001, FR-IDN-002, FR-AUTH-031 |
| `/oauth/authorize`, `/oauth/result` | [CLI login endpoints](#website-routes-of-the-login) | page | S / — | FR-AUTH-031…035, FR-AUTH-056, FR-AUTH-057 |
| `/health`, `/ready` | GET | P9 | — | O3 |

The Work Item list page of FR-VIEW-049…063 and the Work Item page of FR-VIEW-065…088 change no route, parameter or response of `/api/v1` (FR-VIEW-064, FR-VIEW-089); the bulk edit is offered on both ([Bulk edit](#bulk-edit)).

Photo writes (FR-IDN-034): the four answer with `fragments/photo_changed.html`: the photo block, `fragments/photo.html`, and, only when the profile is the caller's own, with the header avatar out of band (`hx-swap-oob`), the photo or the `user` icon as the `ProfileView` of the write gives it, not the `CallerContext` of the request, read before it ([architecture.md](architecture.md#user-menu)). (coordinator, 2026-12-29, rmp #309)

Applying a tag, in the drawer and on the Work Item page: the tag list ([architecture.md](architecture.md#board-drawer)). On the page it replaces one `hx-put` button per tag (U, 2026-12-01), under OQ-206, a coordinator default.

Tag colour: the tag create and edit forms edit `color` (FR-TAG-002, FR-TAG-013) with a native colour well, `<input type="color" class="form-control form-control-color" name="color">`, Tabler's colour-picker pattern [S105], and a checkbox `<input class="form-check-input" type="checkbox" name="color_none" value="1">` labelled "No colour". A colour well always holds a colour and cannot be emptied by the user [S111], so the checkbox carries the absence. The edit form sets `value` to the tag's colour, and checks `color_none` when the tag has none; the create form checks `color_none`. Without a `value`, the well shows opaque black [S111]. The application layer (P6) maps the submitted pair, with no script: (U, 2026-12-03)

| Form | `color_none` present | `color_none` absent |
|------|----------------------|---------------------|
| Create (`POST …/tags`) | `color` absent, whatever the well holds | `color` = the well's value |
| Edit (`PATCH …/tags/{id}`) | `color` cleared, as `null` clears it in a `PATCH` ([Representation](#representation)) | `color` = the well's value |

The well carries no `alpha` and no `colorspace` attribute, so it submits `#` and six lower-case hexadecimal digits [S111], which FR-TAG-013 accepts and FR-TAG-015 compares case-insensitively. Choosing a colour while "No colour" is checked saves no colour.

Start date-time in the `starteddt` form of the drawer and of the Work Item page (FR-WI-026, FR-PLT-008; U, 2026-12-07, TOQ-050): the form carries, besides the `starteddt` control (seconds, [architecture.md](architecture.md#date-times-and-audit-changes)), a hidden field `starteddt_stored` holding the stored value in the W15 form (`YYYY-MM-DDTHH:MM:SS.sssZ`), empty when the Work Item has none. The application layer passes both to the business layer as given (LA10), which compares them: when `starteddt_stored` is non-empty and the submitted `starteddt` equals it truncated to the second, the value is `starteddt_stored`, so the milliseconds stay and the change capture finds no change (FR-AUD-017); otherwise it is the submitted value. A browser leaves zero seconds out of the value of a `datetime-local` control (`YYYY-MM-DDTHH:MM`) [S177]; the business layer reads it as the whole minute, so `2026-06-01T09:00` edited from `…T09:00:00.750Z` keeps the milliseconds too. A `starteddt_stored` that is not in the W15 form is 400 `VALIDATION_FAILED`, field `starteddt_stored`, `MALFORMED`, FR-WI-026; empty is none, and without `starteddt` it has no effect. Create forms have no such field. The `PATCH` of `/api/v1` takes the same member, with the same rule; the CLI does not send it. (Compared by the business layer: coordinator, 2026-12-27; `/api/v1`: P, rmp #295)

Assignee controls (FR-WI-028, FR-WI-029, FR-WI-033, FR-WI-037, FR-WI-038, FR-VIEW-002, FR-KBN-040; P, rmp #217). The WEBSITE designates users by `id` only (FR-IDN-026); a user is rendered by the macro `user` (name to display, else `User #<id>`, LA32), no assignee as "No assignee".

| Place | Template | Control |
|-------|----------|---------|
| Board drawer | `fragments/wi_panel_field.html` | With `can_write`, `<select name="assignee">` saved on choice ([architecture.md](architecture.md#board-drawer)): first `None` (`value=""`), then `AssigneeOptions` ([business-outputs.md](business-outputs.md#sprints-and-releases)) with `value` = user `id`. A current assignee absent from the options (no longer `owner` or `member`, or deactivated) is one more option, selected, labelled with " (not assignable)": submitting it is refused under FR-WI-030 (FR-WI-034). It sends `PATCH …/workitems/{id}` with `assignee` only; empty = unassign (`null`), a number = assign. Without `can_write`, the assignee as text, `None` without one (FR-KBN-074). |
| Work Item page | `fragments/wi_panel_field.html` | As the drawer, with the photo or the `user` icon before the name; without an assignee, no picture (FR-VIEW-071, FR-VIEW-073). |
| Create dialog | `fragments/wi_form.html` | The options of `AssigneeOptions` after "No assignee", which is selected; an empty value sends no `assignee`. |
| Work Item list; children and blocking links of the Work Item page | `fragments/wi_row_body.html` | At the right of the row: the photo or the `user` icon with the name to display; without an assignee, the icon and the visually hidden text "No assignee" (FR-VIEW-056). |
| Board card | `fragments/card.html` | The assignee's photo or placeholder with the name to display, or "No assignee" ([architecture.md](architecture.md#board-page), Card). |
| Filters | `wi_list.html`, `board.html` | The filter bar ([architecture.md](architecture.md#board-page)); its `assignee` suggestions are `Me`, `None`, `Any`, then the project's members and `FilterOptions::assignees` (former members included, U, 2026-12-09). |
| Member list | `members.html` | In each row, the photo or the `user` icon with the name to display; below, `#<id>` and the e-mail address, not shown when absent; at the right, the role (FR-ACC-027, FR-ACC-030). |

The WEBSITE `assignee` filter key: [Work Item filter](#work-item-filter). The assignee selects send the form field `assignee` ([Field numbers](#field-numbers)).

Creating a blocking link: each result of `GET …/links/search` carries in `data-block-url` the address of its link, `/projects/{p}/workitems/{id}/blocks/{blocked_id}?shown=<id>&place=page`, `{id}` being the Issue that blocks. On submit of the form, `planner.js` sends the `PUT` to the address of the result chosen, with the `X-CSRF-Token` header; no address is built from what the user typed. It replaces the typed id and the URL template (U, 2026-12-01), under FR-VIEW-078.

Blocking-link requests: each `PUT` and `DELETE` on `/projects/{p}/workitems/{id}/blocks/{blocked_id}` carries `shown=<id>`, the id of the Work Item displayed on the page: in the query string for `DELETE`; as a form field or in the query string for `PUT`. The response is that Work Item's blocking-links section, `#links`. A request whose `shown` is missing or names neither `{id}` nor `{blocked_id}` is refused with 400 `INVALID_REQUEST` by the application layer ([layered-architecture.md](layered-architecture.md) P6), without calling the business layer. (U, 2026-12-02)

### Project switcher targets

Every page that renders `layout.html` carries the project switcher ([architecture.md](architecture.md#project-switcher)). Each entry of the switcher is a plain link to its target page, computed by the application layer when the page is rendered, from the page's route template (axum `MatchedPath`) and this table. Requirements: FR-PRJ-013, FR-PRJ-018…022, UC-PRJ-001. (B, coordinator, 2026-12-03)

| Page route | Kind (FR-PRJ-013) | Target in project `q` |
|------------|-------------------|-----------------------|
| `/projects/{p}` | project page (Overview) | `/projects/{q}` |
| `/projects/{p}/members` | project page | `/projects/{q}/members` |
| `/projects/{p}/workitems` | project page | `/projects/{q}/workitems` |
| `/projects/{p}/workitems/{id}` | item page | `/projects/{q}/workitems` |
| `/projects/{p}/tags` | project page | `/projects/{q}/tags` |
| `/projects/{p}/sprints` | project page | `/projects/{q}/sprints` |
| `/projects/{p}/sprints/{id}` | item page | `/projects/{q}/sprints` |
| `/projects/{p}/releases` | project page | `/projects/{q}/releases` |
| `/projects/{p}/releases/{id}` | item page | `/projects/{q}/releases` |
| `/projects/{p}/boards` | project page | `/projects/{q}/boards` |
| `/projects/{p}/boards/{id}` | item page | `/projects/{q}/boards` |
| `/projects/{p}/gantt` | project page | `/projects/{q}/gantt` |
| `/projects/{p}/audit` | project page | `/projects/{q}/audit` |
| `/` (no current project), `/projects`, `/profile`, `/tokens`, `/admin/projects`, `/admin/projects/{p}`, `/admin/users`, `/admin/users/{id}`, `/admin/audit` | outside any project | `/projects/{q}` |

| Aspect | Rule |
|--------|------|
| Scope | The table lists every route that answers with a full page. Fragments, write routes, `/static`, `/auth/…`, `/oauth/…`, the login page and the error page render no `layout.html`. The error page is the one page shown to a signed-in user without the switcher: it keeps its minimal shell ([WEBSITE routes](#website-routes), Refusals) (U, 2026-12-03). A full-page route missing from the table is a defect ([testing.md](testing.md#layer-tests), Project switcher). |
| No query | No target carries a query string, so no filter, page or `order` reaches the chosen project (FR-PRJ-020). A project name needs no percent-encoding in a path (FR-PRJ-005). The target `/projects/{q}/boards` has an empty query, so it shows the board remembered for `q`, with `q`'s remembered filter, when there is one (FR-PRJ-020, FR-KBN-061). |
| Own project | On a project page, the entry of the page's project does not navigate (FR-PRJ-022): a `<button type="button">` ([architecture.md](architecture.md#project-switcher)). On a page outside any project every entry is a link, the current project's included (FR-PRJ-019 rule 3). |
| Permission | Every target is a `GET` page of level **R** with no role ([above](#website-routes)), which every project of the project list grants (FR-PRJ-011, [security.md](security.md#authorisation)), and the section list pages exist in every project. FR-PRJ-021's fallback is therefore reached by no target today. A page added later that needs more than **R**, or that does not exist in every project, MUST have `/projects/{q}` as its target (FR-PRJ-021). If the chosen project became unreadable between render and click (project deleted, role removed), the target page shows its own refusal; the Overview would be refused the same way. |
| Remembered project | The target page writes the cookie when it renders ([security.md](security.md#remembered-project-cookie)); the switch itself changes nothing on the server. "All projects" links to `/projects`, outside any project, so the remembered project is unchanged (UC-PRJ-001 0a). |
| Rejected | A switch route, for example `GET /switch/{p}?from=<path>` answering 303: it must validate a client-supplied path against open redirects and costs a redirect, while the target page writes the cookie anyway. A `POST` with CSRF token: a form per entry for a navigation that changes no server state. |

## User search

Requirements: FR-ACC-019 (who, active users only, result `id` and name to display), FR-ACC-020 (substring, case and diacritics ignored, trimmed term of ≥ 2 code points, order by name to display with a fixed tie order, first 20 results, indication of more). The identifier returned is the user `id` (`users.id`, FR-IDN-025), the one membership operations take (FR-IDN-026). `idp_subject` is never selected (FR-IDN-027). Response: `{"items": [{"id", "display"}, …], "more": true|false}`.

```sql
SELECT id, name, displayname
FROM `planner`.`users`
WHERE (is_deactivated = 0 OR NOT ?)           -- the parameter: active users only
  AND (   name        COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!'
       OR displayname COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!'
       OR email       COLLATE utf8mb4_uca1400_ai_ci LIKE ? ESCAPE '!')
ORDER BY COALESCE(displayname, name, CONCAT(?, id)) COLLATE utf8mb4_uca1400_ai_ci, id
LIMIT 21;
```

| Aspect | Rule |
|--------|------|
| Collation | The columns are `utf8mb4_nopad_bin` (D3), which compares exactly. The `COLLATE utf8mb4_uca1400_ai_ci` clause gives the case- and accent-insensitive comparison; that collation exists in 11.8, where it is the server default [S1]. Confirmed by local test [S58]: `'Versão'` matches `%versao%`, `'ANA SILVA'` matches `%ana s%`, `'José Ribeiro'` matches `%jose%` and `%ribe%`, full-width `'Ｊｏｓé'` matches `%jose%`, and `!_` matches only a literal `_`. `LIKE` compares character by character, unlike `=`: `'Straße'` does not match `%strasse%` but matches `%ße%` [S58]. FR-ACC-020 requires insensitivity to letter case and diacritics only; `ß` versus `ss` is neither, so the divergence is compatible. |
| Parameter | `%` + term + `%`, where `!`, `%` and `_` in the term are each prefixed with `!`. `!` is the escape character, so the backslash and `NO_BACKSLASH_ESCAPES` play no part. The term is a bound parameter, never spliced into SQL. The data layer builds it from the term that the business layer trimmed. (B) |
| Short term | Fewer than 2 code points after trimming: 400 `VALIDATION_FAILED` citing FR-ACC-020. |
| Order and `more` | Ordered by the name to display (`displayname`, else `name`, FR-IDN-021) under the same `ai_ci` collation, ties by ascending user `id`, which never changes (FR-ACC-020, FR-IDN-025). A profile with neither value sorts as `User #<id>` (FR-ACC-020, FR-IDN-030) and is returned with `display` `null` (FR-IDN-031); confirmed by local test [S89] (U, 2026-12-01). The business layer passes the text `User #`, a constant of its own, the limit and "active users only"; the data layer holds none of them (LA34; coordinator, 2026-12-27). `LIMIT 21`: the service returns the first 20 rows and sets `more` when a 21st exists. |
| Display | The query gives `name` and `displayname` as stored, and the business layer chooses the one to display, with the code of every other output (FR-IDN-021; LA34); the query only orders by it. The response has `display` alone; `email` is never selected. (P, rmp #301) |
| Administrator search | FR-ACC-021: the same query, rules and response, without a project; WEBSITE-only, under `/admin/…` ([above](#website-routes)), for administrators only ([security.md](security.md#authorisation)). |
| Cost | A leading `%` prevents index use, so each search scans `users`: ≥ 500 rows at NFR-PERF-001. Acceptable: the search is not a simple operation (NFR-PERF-004), runs only for owners and administrators, and is rate-limited ([security.md](security.md#rate-limiting)). |

## Index coverage

Checked against the DDL of [database-schema.md](database-schema.md) and the NFR-PERF-005 volume (10,000 Work Items, 100,000 comments, 500,000 audit entries per project). An InnoDB secondary index carries the primary key, so `(a)` also orders by `id` within equal `a`. (B)

| Read | Access path | Verdict |
|------|-------------|---------|
| Work Item by id, comment by id, Sprint/Release/tag/board by id (NFR-PERF-004) | Primary key | Covered |
| Work Item list, unfiltered | Primary key, read from the start of the order to the end of the interval | Covered; [Cost of an offset](#cost-of-an-offset) |
| Work Item list, filtered (FR-VIEW-035…043): `sprint`, `release`, `parent`, `assignee` with `=` | `ix_work_items_sprint (sprint_id, closeddt)`, `ix_work_items_release (release_id, closeddt)`, `ix_work_items_parent`, `ix_work_items_assignee`, chosen by the optimiser, then sort by `id`; or the primary-key range | Adequate: lists have no latency target (NFR-PERF-004); at most 10,000 rows per project (NFR-PERF-005). That MariaDB 11.8 uses `ix_work_items_assignee` for `assignee_id IS NULL` (`assignee=None`) is not confirmed in the MariaDB documentation (TOQ-055). |
| Count of the open or of the closed Work Items, with `kind` or without (the list, the count of the other state of the WEBSITE list, the `closed` column of a filtered board) | `ix_work_items_state (closeddt, kind)` | Covered: only the entries counted, by an index named in the statement: from the second execution of a prepared statement on, MariaDB 11.8 no longer takes the index as covering when the connection also executes that of the page, and reads the whole table (measured; P, rmp #304). Under other conditions, the rows of the state, or the index the optimiser picks. |
| Children of a Work Item | `ix_work_items_parent` | Covered |
| Work Item list or board cards by `!=`, `\|\|`, `kind`, `state`, special values, `search` | Row conditions on the rows the access path above returns; `state` uses the `closeddt` suffix of those indexes; `search` with a leading `%` uses no index | Adequate, as above; the board read is a list operation (`perf/p95.sh`, [testing.md](testing.md#perfp95sh)). No index added (P, rmp #223). |
| Board column cards, filtered (FR-KBN-034) | `ix_board_cards_order`, then a primary-key lookup into `work_items` per card | Covered |
| Tag tokens: `EXISTS` / `NOT EXISTS` per Work Item | PK of `work_item_tags (work_item_id, tag_id)`: one index probe per row and token | Covered |
| `Released` / `Unreleased` | PK of `releases`, one probe per row with a Release | Covered |
| `Current` Sprint; filter values named by id | `uq_sprints_one_active`; PKs of `sprints`, `releases`, `work_items`, `planner`.`users`; tags by `uq_tags_name_value` | Covered |
| Column counts of a board read (FR-KBN-035) | No filter: one `COUNT(*)` per column over `ix_board_cards_order (column_id, …)`. Filter: `open` and the tag columns, the same ranges joined to `work_items` by primary key; `closed`, the closed Work Items by `ix_work_items_state`, without a card | Adequate: a filtered count visits the open Work Items and the entries of the closed ones (P, rmp #304). |
| WIP state of the board list (FR-KBN-037) | One `COUNT(*)` per tag column with a limit, over `ix_board_cards_order` | Covered |
| Card contents: open blockers and child progress of a page (FR-KBN-040) | `ix_blockings_blocked`, then the blocker's PK (`closeddt`); `ix_work_items_parent (parent_id, parent_kind, closeddt)` | Covered |
| Board switcher (FR-KBN-053, FR-KBN-054) | Scan of `boards` (`id`, `name`), sorted and searched in the business layer | Adequate: at most 65,535 rows (D2); names compared after `str::to_lowercase` [S158], which no collation gives (D5 also ignores accents). |
| Distinct assignees of a project (filter suggestions) | `ix_work_items_assignee` | Covered |
| Assignee eligibility (FR-WI-030) | PK of `users`; `uq_project_roles` | Covered |
| Names to display of the users of a response | PK of `users`, one statement for all of them (`EXPLAIN`: `JSON_TABLE`, then `eq_ref` on `PRIMARY`) | Covered |
| Columns holding a card of a Work Item (source of a move, card maintenance, FR-KBN-029) | `ix_board_cards_work_item (work_item_id)` | Covered: one row per column holding the Work Item |
| Named Work Items of a bulk assignment | Primary key, one locking read per id | Covered |
| Comments of a Work Item, by id | `ix_comments_work_item (work_item_id)` + `id` | Covered |
| Tags of a Work Item; Work Items of a tag | PK of `work_item_tags`; `ix_work_item_tags_tag` | Covered |
| Board column cards in order | `ix_board_cards_order (column_id, position)` + `work_item_id` (tie order) | Covered. Sprint/Release filter: PK lookups into `work_items`. |
| Gantt (FR-VIEW-003…010) | Full `work_items` scan (10,000 rows), or the Sprint/Release index when filtered, of the rows with a date and without `description`; all `sprints`, `releases` | Adequate: a list operation. No index added. |
| Work Items of a Sprint or a Release, unpaged (FR-SPR-030, FR-REL-027) | `ix_work_items_sprint` or `ix_work_items_release`, then a sort by `id` (`EXPLAIN` at 5,000 rows, 303 matching) | Covered |
| Overview, open Work Items of the caller (FR-VIEW-107) | `ix_work_items_assignee`, then a filter on `closeddt` ([layered-architecture.md](layered-architecture.md#open-work-items-of-an-assignee)); the at most 10 shown, by primary key | Adequate: visits every Work Item ever assigned to the caller, closed ones included, at most 10,000. No index added. The repository test asserts the index with `EXPLAIN`. (coordinator, 2026-12-29) |
| Overview, Sprints (FR-VIEW-111, FR-VIEW-113, FR-VIEW-120) | Scan of `sprints` | Adequate: a project has tens to hundreds of Sprints |
| Overview, counts by kind, state, Sprint and assignee (FR-VIEW-111, FR-VIEW-116…120) | Full `work_items` scan (10,000 rows), then the grouping: no index holds the four columns | Adequate: not a simple operation (NFR-PERF-004), WEBSITE only. No index added: it would cost one more entry for each write of a Work Item. Cost **not measured**. (coordinator, 2026-12-29) |
| Overview, open Work Items blocked by an open Issue (FR-VIEW-117) | Scan of `ix_blockings_blocked`, then the primary key of `work_items` for the state of each end | Adequate: grows with the blocking links. No index added. Plan of 300 links among 5,000 Work Items on MariaDB 11.8; the repository test asserts with `EXPLAIN` the order and the primary-key reads. Cost **not measured**. (coordinator, 2026-12-29) |
| Overview, open Issues (FR-VIEW-114) | As the filtered Work Item list and its count, above | As above |
| Audit logs, no filter, either direction | Primary key, read from the start of the order to the end of the interval | Covered; [Cost of an offset](#cost-of-an-offset) |
| Audit logs under the [Audit filter](#audit-filter): page and counts by action | `ix_audit_log_action`; `ix_audit_log_date`; `ix_audit_log_user` for a user, with or without dates and action; `ix_audit_log_entity` for an object, every `entity` named (D36) | Covered: every condition is on columns of the index. The project log names the index under dates ([layered-architecture.md](layered-architecture.md#audit-logs)) |
| Audit filter, users whose name contains a text | Scan of `users`, in the central database, before the read of the log | Adequate: as the user search |
| Board list (FR-KBN-001, FR-KBN-085) | Every board of the project, then the columns of the page and every tag of the project, one statement each | Adequate: a project has tens of boards. Filtered and ordered in the business layer |
| User list (FR-IDN-035); administered projects (FR-PRJ-024) | Scan of `users`; scan of `projects`, then the members and the owners of the page through `uq_project_roles` | Adequate: hundreds of rows, a page of the WEBSITE |
| `total` of a list ([layered-architecture.md](layered-architecture.md#capability-traits) R1) | `COUNT(*)` under the list's conditions, over the index that serves them; without conditions, over a secondary index alone: `uq_work_items_id_kind` for `work_items`, `ix_audit_log_entity` for the central `audit_log` (`EXPLAIN` at 5,000 rows per table, TOQ-057). Project `audit_log`: the stored counts by action, then the primary-key range after them (D34, D37); under a search or a date, the counts by action over the index of the condition, which give the total. The central `audit_log` counts by action, always | No index added; [Cost of an offset](#cost-of-an-offset) |
| Projects readable by a user / members of a project | `ix_project_roles_user`; `uq_project_roles` | Covered; the member list sorts by name the members that its filter leaves, each with its user by primary key |
| Tag list (FR-TAG-022) | `uq_tags_name_value`, read in its order, forwards or backwards, up to the end of the interval (`EXPLAIN` with 450 tags) | Covered, no sort; [Cost of an offset](#cost-of-an-offset) |
| Token by access credential; refresh credential by hash; login code by hash; session by id | `uq_tokens_access_hash`; `uq_refresh_credentials_hash`; PK of `auth_codes`; PK of `sessions` | Covered |
| Active `login` tokens of a user on a device (FR-AUTH-048); active tokens of a user (token list) | `ix_tokens_user`, then a filter on `deviceid`, `kind`, `revoked`, `expiresdt` | Adequate: a user holds few tokens. No index added. |
| Expired login codes (hourly purge) | `ix_auth_codes_expires` | Covered |
| Sessions of a user (deactivation) | `ix_sessions_user` | Covered (new with `sessions`) |
| Expired sessions (hourly purge) | `ix_sessions_lastseen`, `ix_sessions_created`, one `DELETE` each | Covered (new) |
| User search | Scan of `users` | Adequate ([above](#user-search)) |
| Active users by `email` ([Member designation](#member-designation), [Work Item assignee](#work-item-assignee)) | Scan of `users`; no index on `email` | Adequate: as the user search (≥ 500 rows at NFR-PERF-001); owners only for membership, writers and readers of the project for the assignee. No index added. |

Project migration 3 adds `ix_work_items_assignee` ([database-schema.md](database-schema.md#project-migration-3-work_item_assignee)) and migration 5 `ix_work_items_state` ([database-schema.md](database-schema.md#project-migration-5-list_totals)); migration 6, and central migration 4, add the three indexes of the filter of the audit logs, one in the place of `ix_audit_log_createddt` ([database-schema.md](database-schema.md#project-migration-6-audit_filter)); no other index was added to the project schema (migration 4 adds a column only). The `DATETIME(3)` migration widens the keys that contain `closeddt` or `createddt` ([database-schema.md](database-schema.md#project-migration-2-ms_dates_audit_changes)).

### Cost of an offset

MariaDB finds the rows before the offset and steps over them [S170], so a page costs `offset` + `limit` rows, where a keyset page cost `limit`; `total` costs one count of the matching rows, skipped when the page itself proves it ([layered-architecture.md](layered-architecture.md#capability-traits) R1). (P, rmp #232)

| List | Rows at NFR-PERF-005 volume | Worst page | `total` |
|------|-----------------------------|------------|---------|
| Work Items, a column's cards | 10,000 per project | 10,000 rows | 10,000 index entries; under a filter, up to 10,000 rows |
| Comments of a Work Item | 100,000 per project, on average 10 per Work Item | the Work Item's comments | the same, through `ix_comments_work_item` |
| Project audit log | 500,000 per project | 500,000 rows, `changes` included | the entries written since the count was last stored: from 5,000 on, a page that finds no write in progress stores it again; while none does, more (D34; P, rmp #304) |
| Sprints, Releases, tags, boards, members, tokens, users, projects | tens to hundreds | the whole list | none while the list fits one page |

Verdict: accepted. Lists have no latency target (NFR-PERF-004), and FR-PLT-025 requires the exact total. The audit log is the one list that grows without bound; its count no longer does (D34, [Total of the audit log](data-integrity-and-concurrency.md#total-of-the-audit-log)).

A page can hold 1,000 rows since 2026-12-29 (OQ-249). Measured for the Work Item list only, on 2026-12-29 (rmp #308), one run of a debug build on the development Mac, so an indication and not a target:

| Rows | WEBSITE | WEB API |
|------|---------|---------|
| 100 | 9 ms, 134 KB | 6 ms, 22 KB |
| 1,000 | 23 ms, 1.2 MB | 14 ms, 225 KB |

A page of 1,000 rows of the Work Item list costs the statements of a page of 3 (`planner-server/tests/integration/board_read.rs`, `nfr_perf_003_a_page_of_1000_rows`). One list has a cost that grows with the page: the comments read each distinct author with one query. The other lists are **not measured** ([TOQ-063](open-questions.md#toq-063-unverified-claims-of-rmp-307)).

The title search behind the `parent` suggestions of the filter bar ([business-outputs.md](business-outputs.md#work-item-filter)) reads 21 items through `list_view`, so it also issues the count, whose result it does not use, when 21 or more Work Items match. Cost **not measured**.
