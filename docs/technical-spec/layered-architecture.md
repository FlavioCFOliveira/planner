---
title: Layered architecture
status: draft
last-reviewed: 2026-12-29
related: [README.md, business-outputs.md, architecture.md, domain-model.md, database-schema.md, data-integrity-and-concurrency.md, security.md, web-api.md, cli.md, testing.md]
---

# Layered architecture

## Overview

The solution is organised in four layers. Each layer uses only the layer immediately below it (LA34) and has one distinct responsibility, and the separation is absolute: clear, specific, without ambiguity, special cases or exceptions of convenience, size or urgency. No line of code exists in a layer other than the one its purpose belongs to, and no layer crosses into another layer's responsibility. Code that performs an operation outside its layer is a defect, whatever its convenience.

| Layer | Responsibility |
|-------|----------------|
| **Data** | Every read and write of persisted data: the database (CRUD, paginated lists and searches, existence checks, locking reads, provisioning, migrations, instance guard) and the photo files. It validates every input against what its storage accepts and never trusts the other layers. Interfaces separate from implementations, one implementation crate per storage product. |
| **Business** | Every operation of the system: the domain model, validation of functional rules, permission checks, business rules, transactions (including transactions that span repositories and databases), retries, audit entries, orchestration of the data layer, photo processing, and the calls to the Identity Provider. Interfaces separate from implementations. |
| **Application** | Exposure of the business functionality through interfaces: the WEB API and the WEBSITE; and the server's startup, where the dependency-injection container wires the layers. It holds only the logic needed to receive a request, hand it to the business layer and render the result or the refusal. |
| **Clients** | The CLI, through the WEB API; the script in the browser (`planner.js`), through the WEBSITE. They ask and show. They hold no business rule and take every result from the server ([Client layer](#client-layer)). |

Every crate belongs to exactly one layer ([Crates](#crates)). Every responsibility has exactly one layer ([Layer boundaries](#layer-boundaries), [Placement of existing mechanisms](#placement-of-existing-mechanisms)). Where a list is closed (the application layer's HTTP protocol mechanisms, the data layer's validations), anything not on it belongs to the business layer, and adding to it is a change of this specification.

`planner-testkit` is test code, never part of a server binary, and belongs to no layer (LA24).

Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions). Every decision in this file was taken by the user on 2026-11-24 (**U**) unless marked otherwise.

```mermaid
flowchart TB
    subgraph clients[Clients]
        cli[planner-cli]
        js[planner.js<br/>script in the browser]
    end
    subgraph application[Application]
        server[planner-server<br/>binary, DI container]
        web[planner-web<br/>WEB API + WEBSITE]
        apitypes[planner-api-types]
    end
    subgraph business[Business]
        contracts[planner-business-contracts<br/>I*Service, IServices]
        bimpl[planner-business<br/>*Service, IIdentityProvider]
        domain[planner-domain<br/>domain model]
    end
    subgraph data[Data]
        dtraits[planner-data<br/>I*Repository, IPhotoStore, IDataBackend]
        mariadb[planner-data-mariadb<br/>MariaDB implementations]
        fs[planner-data-fs<br/>photo file implementation]
    end
    testkit[planner-testkit<br/>test-only, dev-dependency only]

    server --> web
    server --> bimpl
    server --> mariadb
    server --> fs
    web --> contracts
    web --> apitypes
    web --> domain
    bimpl --> contracts
    bimpl --> dtraits
    bimpl --> domain
    contracts --> domain
    mariadb --> dtraits
    fs --> dtraits
    dtraits --> domain
    cli --> apitypes
    cli -. "HTTP: WEB API" .-> web
    js -. "HTTP: WEBSITE" .-> web
    testkit -.-> contracts
    testkit -.-> dtraits
    testkit -.-> domain
```

Solid edges are crate dependencies. The edges marked HTTP are requests. The other dotted edges are those of the test-only crate `planner-testkit`; every server crate MAY take it as a dev-dependency ([Dependency rules](#dependency-rules)).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| LA1 | Four layers (data, business, application, clients) with an absolute ban on crossing responsibilities, no ambiguity and no special cases. | Clear separation of responsibilities; every rule is enforced once, in one place. | U (2026-11-24, three layers; four: 2026-12-27) |
| LA2 | Interface + implementation in the data and business layers. An interface is a Rust trait named `I<Name>`; its implementation is a struct named `<Name>` (e.g. `IWorkItemRepository` / `WorkItemRepository`, `IWorkItemService` / `WorkItemService`). | The user's naming convention. Interfaces abstract the implementation so that another storage product can be added as another implementation crate. | U |
| LA3 | Abstraction by generics over a backend trait (`IDataBackend`) with associated types, not by trait objects. Static dispatch. | Compile-time check that a repository and a transaction belong to the same backend; the transaction type stays concrete in each implementation. Traits with `async fn` or return-position `impl Trait` are not object-safe in Rust, so `dyn` would need an extra crate [S60]. | U |
| LA4 | Every repository method takes `tx: Option<&mut B::Tx>`. `Some` runs the statement in that transaction; `None` runs it in autocommit on a pooled connection held by the repository. Locking reads take `&mut B::Tx` (not optional), since a lock outside a transaction is meaningless (L1). | The user's requirement that every method can run in the context of a transaction when one is given. | U |
| LA5 | The common repository structure is a set of generic **capability traits** (read, create, update, delete). Each `I<Table>Repository` inherits the capabilities its table allows and adds its specific methods. A forbidden operation does not exist on the trait. | Same base structure everywhere; append-only tables (`audit_log`, FR-AUD-006) cannot expose update or delete. | U |
| LA6 | Every table that the business layer reads or writes has exactly one repository, including link tables. A table used only by a data-layer interface belongs to that interface (`schema_version` and `schema_migrations` belong to `ISchemaMigrator` and `IProjectProvisioner`). The two `audit_log` tables have two repositories: `ICentralAuditLogRepository` and `IProjectAuditLogRepository`. | The user's "one repository per table", stated as a rule without exception: the business layer never touches the technical tables, so they need no repository. The two audit tables have different columns. | U |
| LA7 | Project-database repositories receive the project per call (`&ProjectName`). The repository instance is unique and holds no per-project state. | One transaction can touch `planner` and `planner_<project>` together (DA1); fully qualified names (DA2). | U |
| LA8 | Repositories take and return the domain types of [domain-model.md](domain-model.md). SQL row structs are private to the implementation crate. | One model for the whole server; the database shape does not leak into the business layer. | U |
| LA9 | Crates: `planner-domain`, `planner-business-contracts`, `planner-business` (business); `planner-data`, `planner-data-mariadb`, `planner-data-fs` (data); `planner-web`, `planner-api-types`, `planner-server` (application); `planner-cli` (clients); `planner-testkit` (test-only, LA24) ([below](#crates)). | `planner-web` depends only on the business contracts and domain and cannot name a repository: the compiler enforces the boundary. | U |
| LA10 | Validation of functional rules happens in the business layer. The application layer parses only the transport format (JSON, form, query string, path) into input DTOs of primitive types, and never constructs a domain value object from input. A number is text in every input DTO (`String` or `Option<String>`); the ids of a path are numbers, except a tag, which is text (`&str`), and a user (`UserInput`): a segment of digits only is a number too, read as P6 says, and on the WEB API any other text is passed on as given ([web-api.md](web-api.md#member-designation)). The page that a WEBSITE address states, `PageInput::page`, is a number too, read as P6 says (coordinator, 2026-12-29, rmp #307); so P6 says how `activity_order` is read and refused. It passes each value on as given: it drops, defaults, corrects and refuses none (LA35). A value that does not parse as the number its field takes reaches the business layer too, which refuses it (FR-PLT-036, [web-api.md](web-api.md#field-numbers)). The data layer separately validates its inputs against its storage (LA19). | Validation is a business operation; persistence safety is the data layer's own duty. | U (values passed as given: U, 2026-12-27; numbers: coordinator default, 2026-12-27, replacing part of the decision of 2026-12-03, rmp #197) |
| LA11 | The data layer performs every read and write of persisted data: the database and the photo files (`IPhotoStore`, implemented in `planner-data-fs`). The Identity Provider is not persistence: the business layer calls it through its internal interface `IIdentityProvider`, implemented with `openidconnect` in `planner-business`. The business layer performs no persistence I/O. | One rule: persistence is data. (Revises the earlier choice of direct file access from the business layer.) | U |
| LA12 | Database-specific DDL operations (provisioning, migrations, instance guard) are data-layer interfaces implemented per backend. Their orchestration (provisioning and deletion sequences, recovery, startup order, periodic tasks) is business. | DDL is backend-specific; the sequences are application rules ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion)). | U |
| LA13 | Errors: the data implementation maps driver and validation errors to a neutral `DataError`. The business layer, which owns the transaction, performs the L4 retry and returns a `BusinessError` carrying `code` and `requirement`. The application layer only maps `BusinessError` to HTTP status and problem details, or to an HTML page. | Each layer handles only what it owns; error codes are business vocabulary ([web-api.md](web-api.md#errors)). | U |
| LA14 | Business units follow the functional areas ([below](#business-units)), each with an `I<Unit>Service`. Shared rules are internal business components. | Units match the functional specification, so a requirement maps to one unit. | U |
| LA15 | The application layer receives the services through a registry trait `IServices` (one associated type per service) and is generic over `S: IServices`. The registry is built by the DI container (LA20). | Static dispatch, consistent with LA3. | U |
| LA16 | Each layer is tested in isolation: repositories and the photo store against their real storage; business with fake repositories plus MariaDB integration for concurrency; application with fake services ([testing.md](testing.md)). | Each layer's contract is proven without the others; locks still need the real server (T2). | U |
| LA17 | The dependency rules between crates are written in [Dependency rules](#dependency-rules) and checked automatically by `make deny` and the architecture test of `make test`, both part of `make gates`, run locally (no hosted CI, U, 2026-12-04). A forbidden dependency fails the gate. The barriers that a crate edge cannot show have their own [checks](#barrier-checks), which are extended when a new kind of deviation is found and never weakened to let a change pass. | LA1 is enforced by machine, not by review alone. | U (barrier checks: 2026-12-27) |
| LA18 | The CLI belongs to the client layer (LA36). It shares the WEB API's JSON types, and the lists and limits it shows, through `planner-api-types`. | One contract crate makes server and CLI diverge at compile time, not in production. | U (2026-11-24; client layer: 2026-12-27) |
| LA19 | The data layer validates every input before it reaches storage, never assuming the other layers deliver valid data: the constraints of the column and of the row it writes, and the pagination parameters ([Data validation](#data-validation)). Uniqueness and foreign keys stay enforced by the database and are reported as `DataError`, without prior queries. The rules are defined in each implementation crate from that product's schema; in `planner-data-mariadb` they are generated at build time from the committed schema dumps, whose agreement with the catalogues `make tpl-context-check` checks ([architecture.md](architecture.md#code-generation) CG4, CG6). | Persistence safety belongs to the layer that persists; each storage product has its own physical limits. | U (generation: 2026-11-30) |
| LA20 | At startup the application wires the layers with a dependency-injection container: `Container` in `planner-server`, a typed, hand-written module that is the only place where implementations are registered and constructed, and the only one that names a data implementation. It names them only to build them and calls no data operation: closing the connection pool at shutdown is an operation of the Maintenance unit. Resolution is checked at compile time: a missing dependency does not compile. | The user's requirement of a DI container; static resolution keeps LA3 and fails at build, never at runtime. | U (only to build: 2026-12-27) |
| LA21 | `planner-domain` belongs to the business layer: it is the business model, and its types are the shared vocabulary of the server. The data and application layers read and pass them; only the business layer builds them from input or applies their rules. The use of these types by the data layer is not a use of the layer above (LA34). | The constructors enforce functional rules (**T** invariants), which are business validation; no code sits outside a layer. | U (shared vocabulary: 2026-12-27) |
| LA22 | The business layer validates every field rule and refuses with `VALIDATION_FAILED` (400). A refusal that still comes from the data layer (`DataError::InvalidInput`) or from the database (`DataError::CheckViolation`, error 4025; out-of-range value, error 1264) is a defect of the business layer, which let invalid data through. The business layer maps it to `INTERNAL` (500) and logs it at ERROR with what the error names: table, column and rule for `InvalidInput`, the constraint for `CheckViolation`, the driver error otherwise ([Errors](#errors)). Clients never rely on it for validation messages. | The business layer owns validation messages; a refusal by the data layer or by a `CHECK` means a business validation is missing. The data-layer checks and the `CHECK` constraints are safety nets. | U (2026-11-24; extended to 4025 and 1264: 2026-11-30) |
| LA23 | The application layer's HTTP protocol mechanisms are a closed list ([below](#http-protocol-mechanisms)). Any check or refusal not on the list is business. | Removes the open-ended notion of "transport-level"; no case is left to interpretation. | U |
| LA24 | Test code: the crate `planner-testkit` holds the shared test support ([Crates](#crates)) and is only ever a dev-dependency. Integration tests that cross layers (business with the MariaDB repositories for concurrency, locking and retry; migrations through the Maintenance unit; end-to-end tests that build `Container`; the `cargo metadata` architecture test) live in `planner-server/tests`. The CLI end-to-end tests (T3) live in `planner-cli/tests` and depend on no server crate other than `planner-testkit` ([testing.md](testing.md#end-to-end-cli-tests)). The fake `IIdentityProvider` and the binding of the controlled clock to the business clock interface are test code of `planner-business` itself (`#[cfg(test)]` modules and its tests), because both interfaces are internal to it; `planner-testkit` does not depend on `planner-business`. The dependency rules apply to dev-dependencies, with the exceptions stated in [Dependency rules](#dependency-rules). | One copy of each fake and of the database setup. Tests that cross layers sit in the only crate allowed to see every layer, so no production crate gains an edge for testing. | U (2026-11-30) |
| LA25 | `sqlx` is a dependency of `planner-data-mariadb` only (and of the test-only `planner-testkit`, LA24). `planner-data-mariadb` exposes `MariaDbConfig`, a type of plain values; `Container` builds it from the configuration and passes it to the crate, which builds the pool and the provisioning and migration connections; constructing them opens no connection (the pool is lazy, `SchemaMigrator::new(&MariaDbConfig)` opens the migration connection at its first operation, [architecture.md](architecture.md#startup-sequence) step 3, the provisioner one per operation, DA1). `planner-server` names no `sqlx` type. | No `sqlx` type crosses the data-layer boundary, so another storage product changes the container only (LA20). | U (2026-11-30) |
| LA26 | The external-crate bans of [Dependency rules](#dependency-rules) apply to the **direct** dependencies of each planner crate, normal and dev. An external crate that depends on a banned crate is allowed and is listed as an extra `wrappers` entry in `deny.toml`: `axum-extra` for `axum`. | A transitive ban cannot hold: `axum-extra` 0.12.7, required by [security.md](security.md#pre-login-cookie) for the pre-login cookie, has an optional dependency on `axum` 0.8.9 [S99]; `deny.toml` sets `[graph] all-features = true`, so the checked graph holds that edge. | U (2026-11-30; `axum-extra`: U, 2026-12-02; without `tonic` since T5 needs no `testcontainers`, 2026-12-29) |
| LA27 | `IUpdateRepository::update` takes the entity already changed by its domain methods and writes its mutable columns ([R6](#capability-traits)). There is no patch type. | Every change goes through the domain methods that enforce the **T** invariants ([domain-model.md](domain-model.md#decisions) DM2); the data layer validates the whole row (LA19). | U (2026-11-30) |
| LA28 | The output types of `planner-business-contracts` that the WEBSITE renders are those of [business-outputs.md](business-outputs.md), with the fields named there and no others. Each field traces to a requirement or a decision. | The application layer renders what the business layer returns and computes nothing of its own (LA1), percentages included; `planner_data::Page` is not reachable from the application layer ([Dependency rules](#dependency-rules)). | U (2026-12-01) |
| LA29 | A WEBSITE control that depends on the caller's rights or on an entity's state is shown from a flag of the business output ([business-outputs.md](business-outputs.md#rights-and-state-flags)). A flag reflects only the caller's rights and the item's own state; a rule involving other rows is checked when the operation runs, and its refusal is rendered as an error. Templates never compute a permission or a state rule. WEBSITE forms carry no attribute that encodes a functional rule as client-side validation: `pattern`, `min`, `max`, `minlength` and `maxlength` are not used. `required` stays, because it also tells assistive technology that a field is mandatory; every form has `novalidate`, so it blocks nothing ([architecture.md](architecture.md#constraint-attributes)). Validation is business (LA10), and a refusal is rendered from the `BusinessError`. | Each rule is computed once, in the business layer (LA1); a copy in a template or a browser could diverge from it. | U (2026-12-01; `required`: coordinator default, 2026-12-27) |
| LA30 | The readable description of an audit entry (FR-AUD-008) is built by the application layer from the entry's structured fields. The WEB API and the CLI return the structured fields only. | The description is display text derived from `action`, `entity` and `entityid`; it encodes no rule. | U (2026-12-01) |
| LA31 | The WEBSITE displays date-times as `YYYY-MM-DD HH:MM:SS UTC` and dates as `YYYY-MM-DD` (FR-PLT-007, FR-PLT-008). The formatting is done by the application layer. | FR-PLT-007 and FR-PLT-008 are presentation rules; NFR-DATA-001 is unaffected. | U (2026-12-01) |
| LA32 | The WEBSITE renders a user whose name to display is absent as `User #<id>` (FR-IDN-030). The business output carries the absent value (`UserRef::display` = `None`), which the WEB API and the CLI return unchanged (FR-IDN-031). | The substitute text is presentation; the API and CLI must not substitute any text. | U (2026-12-01) |
| LA33 | The application layer derives the HTTP status of a `BusinessError` from its `code` where [web-api.md](web-api.md#status-mapping) fixes a status for that code (for example `REFERENCE_NOT_FOUND` → 422), otherwise from its kind ([Contracts](#contracts)). No kind is added for such a code. | The kinds stay a closed list; a status that [web-api.md](web-api.md#status-mapping) ties to one code is honoured without a kind of its own. | U (2026-12-01) |
| LA34 | The barriers. Clients use only the applications, applications use only the business layer, and only the business layer uses the data layer. An application never reads or writes data directly. The one place that names data implementations is the container, only to build them (LA20). A rule found outside the business layer is a defect: it is moved, not copied. | The responsibilities of each layer are always respected; a barrier with exceptions protects nothing. | U (2026-12-27) |
| LA35 | Parity. The WEBSITE and the WEB API follow exactly the same business rules (FR-PLT-034). The same operation calls the same business operation, with the same meaning of its input, and gives the same result and the same refusal. The only differences are those of FR-PLT-035. The bulk edit, its short forms and the changes of a board are single business operations that serve both ([web-api.md](web-api.md#bulk-edit), [web-api.md](web-api.md#board-column-writes)). Every change to an operation covers both, with a case in each level of the [parity test](testing.md#parity-test). A handler of an operation that both offer asks the business layer for that operation first, with no read before it, which could refuse in another way; what its page needs comes in the output, or is read after. | An operation possible, or refused, on one path only is a rule applied outside the business layer. | U (2026-12-27, OQ-234; differences, and the bulk edit and the board changes on every interface: 2026-12-28, OQ-239) |
| LA36 | The client layer talks only to the application layer and holds no rule. It MAY show at once what the server will confirm, but takes the result from the server. The script MAY narrow a list of choices within the boundary of [Client layer](#client-layer). The lists and limits it shows come from `planner_api_types::limits`, or from what the server rendered. The CLI refuses by itself only the form of a command, never a value ([Client layer](#client-layer)). | FR-PLT-034. A rule repeated in a client diverges from the server's, and the user then sees a result that was not stored. | U (2026-12-27: clients use the applications, rules only in business); showing at once, source of the lists, limit of the CLI: coordinator, 2026-12-27; narrowing of a list: coordinator, 2026-12-28, rmp #300 |

## Layer boundaries

| Layer | Contains | Never contains |
|-------|----------|----------------|
| Data | SQL; mapping between rows and domain types; transactions as objects (begin, commit, rollback); locking reads; queries that compute facts (existence, counts, `MAX(position)`, recursive reachability); validation of inputs against storage (LA19); driver-error mapping to `DataError`; DDL for provisioning and migrations; the instance guard; reading, writing, listing and deleting photo files. | Any decision whether an operation is allowed; permission checks; functional-rule validation; retries; audit decisions; image decoding or processing; IdP calls; HTTP. A method returns facts or refuses invalid input; the business layer decides what facts mean. |
| Business | The domain model and its constructors; functional-rule validation; permission checks; every rule of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement) marked "App"; choice of what to lock, in L3 order; opening and committing transactions across repositories and databases; L4 retries; audit entries (L5); board card maintenance; provisioning, deletion and recovery sequences; startup and periodic-task logic; session and token validation; OIDC login logic and IdP calls (`IIdentityProvider`); first-administrator rule; photo decoding and processing, and the decision of which file to keep or delete; user search result shaping; view models (including Gantt data); every count, percentage and default shown. | SQL or any `sqlx` type; any file system access; HTTP types, status codes, headers, cookies; HTML or templates; JSON serialisation of the API. |
| Application | Routing; the [HTTP protocol mechanisms](#http-protocol-mechanisms); extraction of raw credentials (cookie value, `Authorization` value, `X-Device-Id`, CSRF field or header) and hand-over to the Authentication unit; JSON and form (de)serialisation; mapping `BusinessError` to status and problem details; askama templates, htmx fragments, rendering the Gantt SVG from the business view model; redirects; the DI container, configuration loading, process startup and the scheduler of periodic tasks (`planner-server`). | Any business rule, functional validation, default or calculation; any permission decision; any call to a repository, the photo store or the database; transactions; IdP calls. |
| Clients | The CLI: command line, configuration, credentials, login steps, requests, output. The script: events, requests, placing the fragments the server rendered, focus, drafts and other state of the browser. | Any business rule, limit or list typed by hand; any refusal of a value; any result worked out in place of the server's; any access to the business or data layer. |

### HTTP protocol mechanisms

The complete list of checks and refusals the application layer performs (LA23). Each needs only the HTTP request and the server configuration, never stored data.

| # | Mechanism | Source |
|---|-----------|--------|
| P1 | Client IP and scheme from trusted proxies (`X-Forwarded-For`, `X-Forwarded-Proto`). | SE6, [security.md](security.md#reverse-proxy-and-client-address) |
| P2 | In-memory rate limiting per IP and per token id, `429` with `Retry-After`. | SE5, [security.md](security.md#rate-limiting) |
| P3 | Refusal of a token request that did not arrive over HTTPS (403 `HTTPS_REQUIRED`), the token endpoint included, with the loopback exception. | [security.md](security.md#request-authentication) |
| P4 | The `Origin` check of state-changing WEBSITE requests (CSRF step 3, 403 `CSRF_REJECTED`). | [security.md](security.md#csrf) |
| P5 | Request limits: a body size limit per route, 1 MiB (1,048,576 bytes) by default and 2 MiB + 64 KiB (2,162,688 bytes) on the photo routes, which admits the 2 MiB file and its `multipart/form-data` overhead; one 30 s timer per request on every route, started when the request head arrives. A body over its limit is refused with 413 `PAYLOAD_TOO_LARGE` [S90 §15.5.14]. When the timer expires, a request whose body is still incomplete is refused with 408 `REQUEST_TIMEOUT` [S90 §15.5.9], any other with 503 `PROCESSING_TIMEOUT`, without `Retry-After` ([web-api.md](web-api.md#status-mapping)). (U, 2026-12-01) | [architecture.md](architecture.md#user-photo-storage) |
| P6 | Parsing of the HTTP request: method, route, headers, `Authorization: Bearer` scheme, body format; a malformed request is refused (400, or 401 for a malformed `Authorization` header) without calling the business layer. A request is malformed when it cannot be read: a body of another format; a member, field or parameter that the route does not have, or one given twice that takes one value; an id of the path that is no number of its size, the digits of a user included ([web-api.md](web-api.md#member-designation)); and the parameters that say only what a page of the WEBSITE shows (`page`, `children_page`, `activity`, `activity_page`, `section`, `shown`, `view`, `current`, the board that the switcher marks, the `role` of a link search, the `outcome` of a login). `activity_order` is not one of them: given twice it is malformed, and empty it is absent, but any other text is read by the business layer (`IWorkItemService::list_order`, which reads no data), and the WEBSITE answers its `None` with 400 `INVALID_REQUEST` (FR-VIEW-083; [web-api.md](web-api.md#list-pages)) (coordinator, 2026-12-29). Four others choose between two answers, and any value but the one named gives the other answer, without a refusal: `place`, `page` for the item page, else the drawer (not the `place` of a card or of a column, which is input of the business layer); `edit`, `1` for the form of a section, else the section; `context`, `board` for the return to the board after the creation of a Work Item, else `HX-Refresh`, and not read elsewhere; `drawer`, not read. Nor is the value of `v`, on the photo route of the WEBSITE: only its presence counts, and chooses the `Cache-Control` of the answer ([architecture.md](architecture.md#user-photo-storage)) (coordinator, 2026-12-29, rmp #309). A value that its field does not admit is not malformed, and goes to the business layer (LA10). | [web-api.md](web-api.md), [security.md](security.md#request-authentication) |
| P7 | Request id: accept from a trusted proxy or generate; attach to the response and logs. | [operations.md](operations.md#observability) |
| P8 | Cookie attributes (`__Host-` and `__Secure-` prefixes, `Path`, `HttpOnly`, `Secure`, `SameSite=Lax`, `Max-Age`), the encryption of the pre-login cookie with `PLANNER_COOKIE_KEY`, the writing and raw reading of the remembered-project cookie, and the writing and envelope parsing of the remembered-board cookie: the board shown, its canonical filter as the business layer gave it, and the recent boards, the last one shown first, each once, as many as the business layer lists (`RECENT_BOARDS`). Its content, once read, is validated by the business layer. The `Max-Age` of the session cookie and of the pre-login cookie comes from the business output (`LoginSession`, `LoginRedirect`). | [security.md](security.md#website-sessions), [security.md](security.md#pre-login-cookie), [security.md](security.md#remembered-project-cookie), [security.md](security.md#remembered-board-cookie) |
| P9 | `/health` and `/ready` responses (`/ready` calls `IMaintenanceService::readiness` (U, 2026-12-02), which reports whether startup completed and `IDataSource::ping` succeeds; U, 2026-12-01). | O3, [operations.md](operations.md#observability) |

The pre-login cookie's content (PKCE verifier, `state`, `nonce`, expiry) is produced and checked by the business layer; P8 only seals and unseals it.

## Crates

| Crate | Layer | Contents |
|-------|-------|----------|
| `planner-domain` | business | The types of [domain-model.md](domain-model.md): ids, enums, value objects with their constructors (**T** invariants), entities. No I/O. |
| `planner-business-contracts` | business (interfaces) | Every `I<Unit>Service`, the registry `IServices`, the input DTOs, the output types, `Caller`, `BusinessError` and its codes, and the module `url` (`split_http_origin`, `normalise_http_url`), used by the Authentication unit and by P4. No backend parameter appears in any contract. |
| `planner-business` | business (implementation) | Every `<Unit>Service`, the internal components, `IIdentityProvider` and its implementation `IdentityProvider` (`openidconnect`), the `Services` registry implementation ([Implementations](#implementations)). The units are generic over `B: IDataBackend` and `P: IPhotoStore`. Includes the code its `build.rs` generates ([architecture.md](architecture.md#code-generation) CG5, CG7). |
| `planner-data` | data (interfaces) | `IDataBackend`, `IDataSource`, the capability traits, every `I<Table>Repository`, `IPhotoStore`, `IProjectProvisioner`, `ISchemaMigrator`, `IInstanceGuard`, `DataError`, `ForeignKeyKind`, `PageRequest`, `Page`, `LockMode`. |
| `planner-data-mariadb` | data (implementation) | The MariaDB backend type `MariaDb`, every `<Table>Repository` with its input validation, the provisioner, migrator and instance guard, the migration catalogues, the pool (DA1…DA9), the error mapping. Includes the code its `build.rs` generates ([architecture.md](architecture.md#code-generation) CG5, CG6). `MariaDbConfig` (LA25): the configurable database values of [operations.md](operations.md#configuration) (`PLANNER_DB_*`: address, the three accounts' credentials, the runtime account host, pool maximum, TLS mode and CA file) as plain values, the TLS mode as an enum of this crate; the fixed values of DA7 and DA8 are constants of this crate, the second one also a field that only tests change. Another database would be another crate, `planner-data-<product>`, implementing the same traits. |
| `planner-data-fs` | data (implementation) | `PhotoStore`, the file-system implementation of `IPhotoStore` over `PLANNER_PHOTO_DIR`. |
| `planner-web` | application | axum routers for `/api/v1` and the WEBSITE, the HTTP protocol mechanisms, templates, static assets. Generic over `S: IServices`. |
| `planner-api-types` | application (shared with the CLI) | serde types of the WEB API's request and response bodies and problem details; the module `limits`, the lists (kinds, roles, states) and limits that clients show. No logic. Tests compare the lists and limits with those of the business layer ([Barrier checks](#barrier-checks)). |
| `planner-server` | application | The binary: configuration, the DI container ([below](#dependency-injection-container)), startup, the scheduler, the listener. |
| `planner-cli` | clients | The CLI ([cli.md](cli.md)). |
| `assets/js/planner.js`, a file of `planner-web`, not a crate | clients | The script of the WEBSITE. The application layer serves it; it runs in the browser. |
| `planner-testkit` | test-only, not layered (LA24) | Fakes of every `planner-data` interface (`IDataSource`, the repositories, `IPhotoStore`, `IProjectProvisioner`, `ISchemaMigrator`, `IInstanceGuard`) and of every `planner-business-contracts` interface (`I<Unit>Service`, `IServices`); the database sets of the tests on the development MariaDB ([testing.md](testing.md#the-test-database), T5); the identity provider and accounts of the OIDC tests (`src/idp.rs`, [testing.md](testing.md#integration-tests)); fixtures; a controlled clock; the performance seeder binary ([testing.md](testing.md#decisions) T11). Fakes of the interfaces internal to `planner-business` (`IIdentityProvider`, the clock) are not here: they are test code of `planner-business` (LA24). |

## Data layer

### Backend and connection object

```rust
// planner-data
pub trait IDataBackend: Send + Sync + 'static {
    type Tx<'c>: Send;                       // a transaction on one connection
}

/// The connection object the business layer uses to open transactions
/// spanning any number of repositories and both kinds of database (DA1).
pub trait IDataSource<B: IDataBackend>: Send + Sync {
    fn begin(&self) -> impl Future<Output = Result<B::Tx<'static>, DataError>> + Send;
    fn begin_read_committed(&self) -> impl Future<Output = Result<B::Tx<'static>, DataError>> + Send; // L10
    fn commit(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;
    fn rollback(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;
    fn ping(&self) -> impl Future<Output = Result<(), DataError>> + Send;
    fn close(&self) -> impl Future<Output = ()> + Send;
}
```

Signatures in this file are at modelling level: they fix the shape and the rules, not every lifetime. Trait methods are declared `fn … -> impl Future<Output = …> + Send` rather than `async fn`: a public trait with a bare `async fn` cannot state that its futures are `Send` [S60]. The server needs `Send` futures because they run on tokio's multi-threaded runtime.

### Capability traits

Every repository is built from these traits, in `planner-data`. `Scope` is `CentralScope` (a unit type) for tables of `planner` and `ProjectName` for tables of `planner_<project>` (LA7), so central and project repositories have the same shape.

```rust
pub enum LockMode { Shared, Exclusive }       // LOCK IN SHARE MODE / FOR UPDATE (L1)
pub enum Order { Asc, Desc }
pub struct PageRequest { pub offset: u64, pub limit: u16, pub order: Order }
pub struct Page<T> { pub items: Vec<T>, pub total: u32 }

pub trait IRepository {
    type Scope; type Id; type Entity; type Filter;
}

pub trait IReadRepository<B: IDataBackend>: IRepository {
    fn get(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, id: &Self::Id)
        -> impl Future<Output = Result<Option<Self::Entity>, DataError>> + Send;
    fn exists(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, id: &Self::Id)
        -> impl Future<Output = Result<bool, DataError>> + Send;
    fn list(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope,
            filter: &Self::Filter, page: &PageRequest)
        -> impl Future<Output = Result<Page<Self::Entity>, DataError>> + Send;
    fn list_all(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, filter: &Self::Filter)
        -> impl Future<Output = Result<Vec<Self::Entity>, DataError>> + Send;
    fn get_locked(&self, tx: &mut B::Tx<'_>, scope: &Self::Scope, id: &Self::Id, mode: LockMode)
        -> impl Future<Output = Result<Option<Self::Entity>, DataError>> + Send;
    fn list_locked(&self, tx: &mut B::Tx<'_>, scope: &Self::Scope,
                   filter: &Self::Filter, mode: LockMode)
        -> impl Future<Output = Result<Vec<Self::Entity>, DataError>> + Send;
}

pub trait ICreateRepository<B: IDataBackend>: IRepository {
    type New;
    fn create(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, new: &Self::New)
        -> impl Future<Output = Result<Self::Id, DataError>> + Send;
}

pub trait IUpdateRepository<B: IDataBackend>: IRepository {
    /// Writes the mutable columns of the row identified by the entity's id from `entity` (R6).
    /// Returns false when no row has this id.
    fn update(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, entity: &Self::Entity)
        -> impl Future<Output = Result<bool, DataError>> + Send;
}

pub trait IDeleteRepository<B: IDataBackend>: IRepository {
    /// Returns false when no row has this id.
    fn delete(&self, tx: Option<&mut B::Tx<'_>>, scope: &Self::Scope, id: &Self::Id)
        -> impl Future<Output = Result<bool, DataError>> + Send;
}

// Example: a table that allows full CRUD, plus its specific methods.
pub trait IWorkItemRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = WorkItemId, Entity = WorkItem, Filter = WorkItemFilter>
    + IReadRepository<B> + ICreateRepository<B, New = NewWorkItem>
    + IUpdateRepository<B> + IDeleteRepository<B>
{
    fn lock_open_children(&self, tx: &mut B::Tx<'_>, project: &ProjectName,
                          parent: WorkItemId, mode: LockMode)
        -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;
    // … further specific methods
}
```

Rules:

| # | Rule |
|---|------|
| R1 | `list` implements [web-api.md](web-api.md#pagination) Pagination: the rows matching `filter` in primary-key order, `LIMIT ? OFFSET ?` [S171], and their `total`. It refuses `limit` = 0 (LA19); the functional bounds are business validation. **One snapshot:** both reads run in the caller's transaction, or, with `None`, in one `START TRANSACTION READ ONLY` transaction (`RuntimePool::begin_read_only`, as the board aggregate read); under REPEATABLE READ, InnoDB's default, all consistent reads of a transaction read one snapshot [S97]. **Order of the reads:** the items first; when they are fewer than `limit` and either not empty or at offset 0, `total` = `offset` + their number and no count is issued; otherwise `SELECT COUNT(*)` under the same conditions. `COUNT(*) OVER ()` is rejected: an interval beyond the end has no row to carry it. The specific paged methods (`list_view`, `list_active_of_user`) follow the same rule. (U, 2026-12-27: limit and offset; mechanism: P, rmp #232) |
| R2 | `Filter` is a per-table struct of the conditions the business layer needs (e.g. by Sprint, by kind, open only). A search (e.g. user search, FR-ACC-019) is a specific method, because its order and result shape differ from `list`. |
| R3 | Composite keys use a key struct as `Id` (e.g. `BlockingKey { blocker, blocked }`). |
| R4 | A specific method exists only when a business operation needs it. It returns facts (rows, ids, counts, a boolean such as reachability); it never decides whether an operation is allowed. |
| R5 | Locks are taken only when the business layer asks for them, through `get_locked`, `list_locked` or a specific locking method. Rows are returned in ascending primary key so that the business layer can respect L3. |
| R6 | `create` takes the `New<Entity>` built by the domain constructor and returns the new id ([domain-model.md](domain-model.md#decisions) DM3). `update` takes the entity already changed by its domain methods and writes its mutable columns; there is no free-form patch type, so every change goes through the domain methods (DM2, LA27). Columns that no domain method changes (for example `work_items.kind`, `comments.author_id`) are not written by `update`. Columns set by the system (`createddt`, `editeddt`, `closeddt`) are values in the `New` value or the entity, computed by the business layer, so the clock is a business concern and the repository writes what it is given, after validating it. |
| R7 | Every `create`, `update`, specific write method and `list` validates its input before issuing SQL ([Data validation](#data-validation)). `create` and `update` validate the whole row they write, so rules between columns of the same row are always checked with every column present. |
| R8 | `list_all` returns every row matching `filter` in ascending primary key, in one statement without `LIMIT`. **Exception:** a board spans two tables, so `BoardRepository::list_all` issues two statements, the boards and then their columns, in one snapshot (as R1: the caller's transaction, or one read-only transaction with `None`). It serves the server's own whole-table reads (roles, tags, blocking links, projects, boards, and the Gantt chart's Work Items, Sprints and Releases), which are no interface and are not paged. It replaces the keyset loops `all_pages`, `roles_of_user`, `board_refs` and the three specific `list_all`, all of which already gathered every row in memory; each `list_all` also reads one snapshot, which a loop of pages did not. No keyset read remains. (P, rmp #232) |

### Data validation

LA19, LA22. Each `<Table>Repository` of an implementation crate checks, before any statement, every value it is about to write or use as a parameter. A write receives a whole row (`New<Entity>` or the entity, R6), so the checks apply to the whole row: the rules between columns (for example `ck_work_items_sprint_kind`, `ck_sprints_dates`) never lack a column that a partial update would have left out. The rules are those of its own product's schema ([database-schema.md](database-schema.md) for MariaDB) and are defined in that crate; the MariaDB rules are generated (CG6).

| Check | Example (MariaDB schema) |
|-------|--------------------------|
| Required column present and, for text, not empty | `work_items.title` and `work_items.description` NOT NULL with `<> ''` |
| Optional text never `''` (NULL instead) | `project_settings.description` `IS NULL OR <> ''` |
| Maximum length, in the unit the column counts: characters for `VARCHAR`/`CHAR`, bytes for `TEXT`/`MEDIUMTEXT`, whose length prefix counts bytes [S10, S73] | `work_items.title` `VARCHAR(200)`; `tokens.deviceid` `CHAR(24)`; `work_items.description` `MEDIUMTEXT` ≤ 16,777,215 bytes (D7); `schema_migrations.last_error` `TEXT` ≤ 65,535 bytes |
| Numeric range of the column type | `SMALLINT UNSIGNED` ids ≤ 65,535; `MEDIUMINT UNSIGNED` ≤ 16,777,215 |
| `ENUM` membership | `work_items.kind`, `projects.state` |
| Format of row-local `CHECK` constraints, matched against the whole value, with no trailing newline (D28) | `ck_tokens_deviceid` (`[A-Za-z0-9]{24}`); tag name patterns; boolean `IN (0,1)` (D12) |
| Rules between columns of the same row | `ck_sprints_dates` (`enddt` ≥ `startdt`); `ck_work_items_parent_pair` (`parent_kind` set exactly when `parent_id` is set); `ck_work_items_hierarchy`; `ck_work_items_sprint_kind`, `ck_work_items_release_kind` |
| Pagination | `limit` ≥ 1; every `offset` is valid |
| Photo files (`PhotoStore`) | key is 32 lowercase hex characters; in list and delete, a file name is a key or a key followed by `.tmp`; content not empty |

A failure returns `DataError::InvalidInput { table, column, rule }` and issues no statement. Uniqueness, foreign keys and multi-row rules are not pre-checked: the database enforces them and the driver error is mapped ([Errors](#errors)).

The rules are generated from the committed dumps, and `make tpl-context-check` checks the dumps against the schema the catalogues build ([architecture.md](architecture.md#code-generation) CG4); this replaces a comparison of the rules with `information_schema` ([testing.md](testing.md#layer-tests)).

### Repository catalogue

Capabilities: **R** read, **C** create, **U** update, **D** delete. The specific methods listed are those the rules of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md) and [security.md](security.md) already require. Implementation MAY add others under R4.

| Table | Interface | Scope | Caps | Specific methods (minimum) |
|-------|-----------|-------|------|----------------------------|
| `users` | `IUserRepository` | central | R C U | find by `idp_subject`; lock all administrators (`is_admin = 1`); `search_by_display_name(tx, search: &UserSearch)`, `UserSearch { term, active_only, nameless_prefix, limit }` being given by the business layer ([web-api.md](web-api.md#user-search)); `list_by_ids`: the users of a set of ids, by primary key, in one statement, the ids passed as one JSON array that `JSON_TABLE` reads, because the text of central SQL is a literal (DA3): the people that one answer names (P, rmp #304); list all `photo_key` values (photo sweep) |
| `projects` | `IProjectRepository` | central | R C U D | find by name; list by `state`; `lock_if_free`: X on one project if nobody holds a lock on it, never a wait ([Total of the audit log](data-integrity-and-concurrency.md#total-of-the-audit-log); P, rmp #304); `list_by_name` with `ProjectListFilter { state, search }` ([below](#user-and-project-lists)) |
| `project_roles` | `IProjectRoleRepository` | central | R C U D | get/lock by (`project_id`, `user_id`) including the gap lock of a missing row; list owners of a project; `list_members` and `count_members` with `MemberFilter { project, role, search }` ([below](#tag-and-member-lists)); `count_members_of` and `list_owners_of`, for a set of projects, one statement each; list projects where a user is owner; delete all of a user |
| `tokens` | `ITokenRepository` | central | R C U | find by `access_hash`; get/lock by id; list the active tokens of a user (token list, FR-AUTH-044), at the instant given by the business layer: the condition stays in SQL, because the page and its total need it, and a test compares it with `Token::is_active` ([testing.md](testing.md#layer-tests)); lock the active `login` tokens of a user on a `DEVICE-ID` (FR-AUTH-048); revoke all of a user (`revoke_all_of_user`): sets `revoked = 1` only on the user's tokens not yet revoked and returns their ids in ascending order, one audit entry each (FR-IDN-012, FR-AUD-014, DM5; U, 2026-11-30). It takes `tx: &mut B::Tx`, not optional, like the locking reads (LA4): `SELECT … FOR UPDATE` of those tokens, then `UPDATE`, in the business layer's transaction, so the lock is one the business layer asked for (R5). `UPDATE … RETURNING` exists only from MariaDB 13.0 [S81], above the 11.8 minimum (D1). (U, 2026-11-30) |
| `refresh_credentials` | `IRefreshCredentialRepository` | central | R C U D | find by `secret_hash`; lock by id; delete replaced rows 30 days after their issue (hourly purge) |
| `auth_codes` | `IAuthCodeRepository` | central | R C U D | find and lock by `code_hash`; set `used` and `token_id`; delete expired (hourly purge) |
| `sessions` | `ISessionRepository` | central | R C U D | touch `lastseendt`: `UPDATE … SET lastseendt = ? WHERE id_hash = ? AND createddt <= ?`, the new `lastseendt` bound in both places, so `ck_sessions_seen` is guarded in SQL; no row matched (the session is absent, or its `createddt` is later than the new value) means the touch is refused; a touch with the unchanged value matches (U, 2026-11-30); delete all of a user; delete expired by idle and absolute limits |
| `audit_log` (central) | `ICentralAuditLogRepository` | central | R C | create many with one `createddt` (L5): the business layer's audit writer supplies the single `createddt` (**S**, [domain-model.md](domain-model.md#auditentry)); the data layer writes the values it is given; `page` with `AuditQuery` ([below](#audit-logs)) |
| `project_settings` | `IProjectSettingsRepository` | project | R U | (the X lock on id 1 is `get_locked`) |
| `sprints` | `ISprintRepository` | project | R C U D | `SprintFilter { state, search }` and `count_by_state` ([below](#sprint-and-release-lists)); get the active Sprint |
| `releases` | `IReleaseRepository` | project | R C U D | `ReleaseFilter { state, search }` and `count_by_state` ([below](#sprint-and-release-lists)) |
| `work_items` | `IWorkItemRepository` | project | R C U D | `WorkItemFilter { sprint, release, parent }` (the conditions of the rule checks; `parent` alone gives all children, for `list_locked` in [Work Item deletion](data-integrity-and-concurrency.md#work-item-deletion)); `list_view(project, query: &WorkItemQuery, page)`: the filtered Work Item list ([below](#work-item-query); P, rmp #223); `child_progress(project, ids)`: per Work Item of the set, its children's total and closed count, one `GROUP BY parent_id` statement through `ix_work_items_parent` (FR-KBN-040; P, rmp #223); `count_view(project, query)`: the total of `list_view` alone (P, rmp #304); `list_dated(project, filter)`: id, title and the four dates of the Work Items that have at least one of them, for the Gantt chart, a fact row (R4) without `description` (P, rmp #304); lock open children; lock open WIs of a Sprint / Release; `lock_ids_assigned`: lock every WI of a Sprint / Release, open and closed (P, rmp #303); these lock the entries of one covering index and no row (L3 of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol)); clear the parent of all children of a WI; `list_assigned` ([below](#assigned-work-items)); `list_open_of_assignee` ([below](#open-work-items-of-an-assignee); coordinator, 2026-12-29); the grouped counts and the count of the blocked Work Items ([below](#work-item-counts); coordinator, 2026-12-29); `list_by_ids`: the Work Items of a set of ids, by primary key, in ascending id (links and names of the Work Item page, [business-outputs.md](business-outputs.md#work-item-page-and-activity); P, rmp #284 to #287); `list_assignees`: the distinct non-NULL `assignee_id` values, ascending, through `ix_work_items_assignee` (WEBSITE filter options, [business-outputs.md](business-outputs.md#sprints-and-releases); P, rmp #217) |
| `blockings` | `IBlockingRepository` | project | R C D | `BlockingFilter { involving }` (links where the WI is blocker or blocked, for `list_locked` in Work Item deletion, and for the `before` sets of L8); lock open blocking Issues of a WI; `open_blocker_counts(project, ids)`: per blocked Work Item of the set, the number of open Issues blocking it, one `GROUP BY blocked_id` statement through `ix_blockings_blocked` (FR-KBN-040; P, rmp #223); reachability from one WI to another (`WITH RECURSIVE`, FR-WI-023) |
| `tags` | `ITagRepository` | project | R C U D | `TagFilter { tag_type, search }`, `list_by_name` and `count_by_type` ([below](#tag-and-member-lists)); find by (`name`, `value`); `lock_ids_of_name(tx, project, name)`: the ids of every tag of a name, S on its range in `uq_tags_name_value` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#one-tag-of-each-name); P, rmp #291) |
| `work_item_tags` | `IWorkItemTagRepository` | project | R C D | list WIs carrying a tag; list tags of a WI, also as a locking read of its key range (L8); list the tags of a set of WIs with their `Tag` rows in one statement (join on `tags`; card page read) |
| `comments` | `ICommentRepository` | project | R C U D | `CommentFilter { work_item }` (for `list_locked` in Work Item deletion); `list_by_ids`: the comments of an activity page ([below](#work-item-activity); P, rmp #284 to #287) |
| `boards` | `IBoardRepository` | project | R C U D | none: the X lock on the board before a column change ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement), FR-KBN-024) is `get_locked` with `LockMode::Exclusive` |
| `board_columns` | `IBoardColumnRepository` | project | R C U D | list columns defined by a tag. `update` writes `position` and `wip_limit` (D33) |
| `board_cards` | `IBoardCardRepository` | project | R C U D | `BoardCardFilter { column, wiid }`; `count_by_column(project, columns, query: Option<&WorkItemQuery>)`: the number of cards of each column, under the query when given, one `GROUP BY column_id` statement (FR-KBN-035, FR-KBN-037; P, rmp #223); `max_position`: `MAX(position)` of a column, a plain read under the X lock on the column; `lock_cards_of_column`: its cards, X, by the primary key alone (P, rmp #303); append; `set_positions(project, column, positions: &[(WorkItemId, u32)])`: the positions of the cards given, the only ones written, which the business layer computes for the reorder and the positioned move (FR-KBN-015, FR-KBN-026; P, rmp #303); `page(project, column, query, offset, limit)`: an interval of the cards in `(position, work_item_id)` order (`ix_board_cards_order`) under a `WorkItemQuery` ([below](#work-item-query)), without a total, which the business layer takes from `count_by_column` in the same transaction (P, rmp #232), returning each card with its Work Item's columns in the same statement (join on `work_items`; [business-outputs.md](business-outputs.md#board-read), card page read); `page_up_to(project, card, query, limit)`: the card, then the ones before it in its column, the nearest first, only those that match the query, in one statement (P, rmp #295) |
| `audit_log` (project) | `IProjectAuditLogRepository` | project | R C | create many with one `createddt` (L5): the business layer's audit writer supplies the single `createddt` (**S**, [domain-model.md](domain-model.md#auditentry)); the data layer writes the values it is given; `list_work_item_activity`, `list_by_ids` and `work_item_ends` ([below](#work-item-activity); P, rmp #284 to #287); `page` with `AuditQuery` ([below](#audit-logs)), `last_id` and `store_count`: the stored counts of the log, over `audit_checkpoint`, which has no repository of its own (D34, [Total of the audit log](data-integrity-and-concurrency.md#total-of-the-audit-log); P, rmp #304) |

`audit_log` has no update or delete on any trait, matching the privileges of FR-AUD-006.

The link tables use the domain types of [domain-model.md](domain-model.md#link-tables) as `Entity` and their key structs as `Id` (R3): `blockings` `Blocking` / `BlockingKey`, `work_item_tags` `WorkItemTag` / `WorkItemTagKey`, `board_cards` `BoardCard` / `BoardCardKey`. Their `create` takes the entity itself, whose key the business layer supplies (DM3), and returns its key.

Aggregates are read whole and written per table (U, 2026-11-30):

- `ITokenRepository` returns `Token` and writes only the `tokens` row; the business layer creates and replaces `refresh_credentials` rows through `IRefreshCredentialRepository` in the same transaction ([security.md](security.md#refresh)). `IAuthCodeRepository` has `Entity` `AuthCode` and `Id` `CredentialHash`, supplied by the business layer (DM3).
- `IBoardRepository` returns `Board` with its columns; its `create` and `update` write only the `boards` row. Under the X lock on the board, the business layer writes the columns through `IBoardColumnRepository` (`Entity` `BoardColumn`, `New` `NewBoardColumn`): `create` for `NewBoard::columns` and `add_tag_column`, `delete` after `remove_tag_column`, `update` of `position` after any column change ([domain-model.md](domain-model.md#board-aggregate-with-columns)).

### Assigned Work Items

`IWorkItemRepository::list_assigned(tx: Option<&mut B::Tx>, project: &ProjectName, to: AssignedTo) -> Vec<AssignedWorkItem>`, the read of the [planning items](business-outputs.md#planning-items) (FR-SPR-030…034, FR-REL-027, FR-REL-028). Hand-written (R4, CG6), unpaginated like `list_all` (R8), one statement.

```rust
// planner-data
pub enum AssignedTo         { Sprint(SprintId), Release(ReleaseId) }
pub struct AssignedWorkItem { pub id: WorkItemId, pub kind: WorkItemKind, pub title: Title,
                              pub closed: bool, pub assignee: Option<UserId> }
```

```sql
SELECT id, kind, title, closeddt IS NOT NULL AS closed, assignee_id
FROM `planner_<project>`.`work_items`
WHERE sprint_id = ?          -- or release_id = ?
ORDER BY id;
```

A fact row (R4), not an entity: domain-typed fields (LA8), no `restore`, declared in `planner-data` beside the filters. `list_all` with `WorkItemFilter { sprint }` selects the same rows but is not used: it returns whole `WorkItem`s, `description` (`MEDIUMTEXT`) included. `list_view` is paged. Access path: `ix_work_items_sprint` or `ix_work_items_release` ([web-api.md](web-api.md#index-coverage)).

### Open Work Items of an assignee

`IWorkItemRepository::list_open_of_assignee(tx: Option<&mut B::Tx>, project: &ProjectName, assignee: UserId) -> Vec<OpenWorkItem>`, the read behind My work of the [Overview page](business-outputs.md#project-overview) (FR-VIEW-107). Hand-written (R4, CG6), unpaginated like `list_all` (R8), one statement. (Coordinator, 2026-12-29)

```rust
// planner-data
pub struct OpenWorkItem { pub id: WorkItemId, pub planend: Option<UtcDate>, pub sprint: Option<SprintId> }
```

```sql
SELECT id, planend, sprint_id
FROM `planner_<project>`.`work_items`
WHERE assignee_id = ? AND closeddt IS NULL
ORDER BY id;
```

| Aspect | Rule |
|--------|------|
| Type | A fact row (R4), as `AssignedWorkItem`: the three values that the order and the counts need, without `title` or `description`. |
| Not in it | The order of FR-VIEW-108 (the rows come in ascending `id`), the overdue rule, the limit and the count: the business layer applies them (LA34). Rejected: `ORDER BY` and `LIMIT` in SQL, which would write the overdue rule (FR-KBN-040) a second time. |
| Access path | `ix_work_items_assignee`, then `closeddt` checked on each row ([web-api.md](web-api.md#index-coverage)). |

### Work Item counts

Two reads for the [totals](business-outputs.md#totals) of the Overview page (FR-VIEW-116…120), in the caller's transaction, plain, one statement each, hand-written (R4, CG6). (Coordinator, 2026-12-29)

- `IWorkItemRepository::list_counts(tx: Option<&mut B::Tx>, project: &ProjectName) -> Vec<WorkItemCount>`, the grouped counts.
- `IBlockingRepository::count_open_blocked(tx: Option<&mut B::Tx>, project: &ProjectName) -> u32`, the blocked ones.

```rust
// planner-data
pub struct WorkItemCount { pub kind: WorkItemKind, pub closed: bool, pub sprint: Option<SprintId>,
                           pub assigned: bool, pub count: u32 }   // count ≥ 1
```

```sql
SELECT kind, closeddt IS NOT NULL AS closed, sprint_id, assignee_id IS NOT NULL AS assigned,
       CAST(COUNT(*) AS UNSIGNED)
FROM `planner_<project>`.`work_items`
GROUP BY kind, closed, sprint_id, assigned;

SELECT CAST(COUNT(DISTINCT b.blocked_id) AS UNSIGNED)
FROM `planner_<project>`.`blockings` AS b
JOIN `planner_<project>`.`work_items` AS i ON i.id = b.blocker_id
JOIN `planner_<project>`.`work_items` AS w ON w.id = b.blocked_id
WHERE i.closeddt IS NULL AND w.closeddt IS NULL;
```

| Aspect | Rule |
|--------|------|
| Grouped counts | Fact rows (R4): the number of Work Items for each combination that exists of kind, closed or not, Sprint, and with or without an assignee. |
| Blocked | The number of open Work Items that at least one open Issue blocks, each counted once. |
| Not in them | What is ongoing, backlog or velocity, which Sprints count, and every sum and rounding: the business layer decides them (LA34). |
| Size | The grouped read returns at most 4 rows per kind and Sprint (no Sprint included), never more than there are Work Items. It grows with the Sprints that have Work Items, not with the Work Items in them. |
| Access path | [web-api.md](web-api.md#index-coverage). |

Rejected: one count per number shown. More statements, and one per closed Sprint of the velocity.

### Work Item activity

`IProjectAuditLogRepository::list_work_item_activity(tx: Option<&mut B::Tx>, project: &ProjectName, wiid: WorkItemId, filter: ActivityFilter, page: &PageRequest) -> ActivityPage`, the read of the [activity of a Work Item](business-outputs.md#work-item-page-and-activity) (FR-CMT-002, FR-AUD-010). Hand-written (R4, CG6). It reads `audit_log` and `comments`: a page of their merged list needs one statement over both. (P, rmp #284 to #287)

```rust
pub enum   ActivityFilter { All, Comments, Entries }
pub enum   ActivityKey    { Entry(AuditEntryId), Comment(CommentId) }
pub struct ActivityPage   { pub items: Vec<ActivityKey>, pub comments: u32, pub entries: u32 }
pub struct WorkItemEnds   { pub created: Option<AuditEntry<ProjectAuditEntity>>,
                            pub newest: Option<AuditEntry<ProjectAuditEntity>> }
```

| Aspect | Rule |
|--------|------|
| Page | One statement: the `UNION ALL` of the ids and dates of the Work Item's `workitem` entries and of its comments (one side only under a filter), ordered by (`createddt` truncated to the second, entry before comment, id), all `ASC` or all `DESC`, `LIMIT ? OFFSET ?`. It returns keys, not rows, so the sort carries no text. |
| Counts | One statement with both counts, whatever the filter and the page, in the same snapshot as the page (R1). |
| Rows | The business layer then reads the rows of the page with `list_by_ids` of `IProjectAuditLogRepository` and `ICommentRepository`, in the same transaction. Every `list_by_ids` gives each existing row once, in ascending id, by primary key, at most 1,000 ids per statement. |
| `work_item_ends` | The `create` entry and the newest entry (`createddt`, then id) of a Work Item, two statements of `LIMIT 1` with `FORCE INDEX (ix_audit_log_entity)`: for the newest entry the optimiser otherwise reads `ix_audit_log_date` backwards, through the log of the whole project down to the last change of the Work Item. |
| Access path | `ix_audit_log_entity (entity, entityid)` and `ix_comments_work_item (work_item_id)`, both `ref`, then a filesort of the Work Item's own keys; the counts read the two indexes alone (`EXPLAIN` on MariaDB 11.8, development database, about 500 entries and 40 comments). No index added. |

### Work Item query

The filter of [web-api.md](web-api.md#work-item-filter) after the business layer has resolved it ([business-outputs.md](business-outputs.md#work-item-filter)): ids only, no text but that of the search, no special value left unresolved. Declared in `planner-data` beside the filters; one hand-written builder in `planner-data-mariadb` renders it into the conditions of `IWorkItemRepository::list_view`, `IBoardCardRepository::page` and `count_by_column`, over the alias `w` of `work_items`. Not a generated `Filter` (R2, CG8): the generated `list` binds a fixed set of conditions, and these lists and repeated `EXISTS` vary in length. Project SQL is runtime-built (DA3), so the statement text varies with the query's shape; every value is a bound parameter, never spliced. (P, rmp #223)

```rust
// planner-data
pub struct WorkItemQuery { pub conditions: Vec<Condition>, pub search: Option<Search> }
pub enum Condition {
    AssigneeIs(UserId), AssigneeNotIn(Vec<UserId>), AssigneeIn(Vec<UserId>), AssigneeNone, AssigneeAny,
    TagHas(TagId), TagNoneOf(Vec<TagId>), TagAnyOf(Vec<TagId>), TagNone, TagAny,
    SprintIs(SprintId), SprintNot(SprintId), SprintNone, SprintAny,
    ReleaseIs(ReleaseId), ReleaseNot(ReleaseId), ReleaseNone, ReleaseAny,
    ReleaseStateIs(ReleaseState), ReleaseStateNot(ReleaseState),   // planner_domain::enums::ReleaseState
    KindIn(Vec<WorkItemKind>), KindNotIn(Vec<WorkItemKind>),
    ParentIs(WorkItemId), ParentNot(WorkItemId), ParentNone, ParentAny,
    Open, Closed,                              // the list's `state`
    Never,                                     // `sprint=Current` with no active Sprint
    IdNot(WorkItemId),                         // the candidates of a blocking link: not the Work Item itself,
    NotBlocking(WorkItemId), NotBlockedBy(WorkItemId), // nor those already linked in that direction
}
pub enum Search { Title(String /* the trimmed text */), Id(u32) }
```

| Condition | SQL (each `?` bound) |
|-----------|----------------------|
| `AssigneeIs`, `AssigneeIn` | ``w.`assignee_id` = ?``; ``w.`assignee_id` IN (?, …)`` |
| `AssigneeNotIn` | ``(w.`assignee_id` IS NULL OR w.`assignee_id` NOT IN (?, …))`` |
| `AssigneeNone`, `AssigneeAny` | ``w.`assignee_id` IS NULL``; ``IS NOT NULL`` |
| `TagHas` (one per tag of `tag=`, so "all" is repeated `EXISTS`) | ``EXISTS (SELECT 1 FROM {db}.`work_item_tags` AS x WHERE x.`work_item_id` = w.`id` AND x.`tag_id` = ?)`` |
| `TagAnyOf`, `TagNoneOf` | the same `EXISTS` / `NOT EXISTS` with ``x.`tag_id` IN (?, …)`` |
| `TagAny`, `TagNone` | ``EXISTS`` / ``NOT EXISTS (SELECT 1 FROM {db}.`work_item_tags` AS x WHERE x.`work_item_id` = w.`id`)`` |
| `SprintIs`, `ReleaseIs`, `ParentIs` | ``w.`sprint_id` = ?``, ``w.`release_id` = ?``, ``w.`parent_id` = ?`` |
| `SprintNot`, `ReleaseNot`, `ParentNot` | ``(w.`sprint_id` IS NULL OR w.`sprint_id` <> ?)``, likewise |
| `…None`, `…Any` | ``… IS NULL``, ``… IS NOT NULL`` |
| `ReleaseStateIs` | ``EXISTS (SELECT 1 FROM {db}.`releases` AS r WHERE r.`id` = w.`release_id` AND r.`releaseddt` IS [NOT] NULL)``: `IS NOT NULL` for `Released`, `IS NULL` for `Unreleased` |
| `ReleaseStateNot` | `NOT` of the same `EXISTS`, so a Work Item with no Release satisfies it (FR-VIEW-037) |
| `KindIn`, `KindNotIn` | ``w.`kind` IN (?, …)``, ``NOT IN`` (`kind` is never NULL) |
| `Open`, `Closed` | ``w.`closeddt` IS NULL``, ``IS NOT NULL`` |
| `Never` | `FALSE` |
| `IdNot` | ``w.`id` <> ?`` |
| `NotBlocking`, `NotBlockedBy` | `NOT EXISTS` on `blockings`: `w` does not block, or is not blocked by, the Work Item given (P, rmp #295) |
| `Search::Title` | ``w.`title` COLLATE utf8mb4_uca1400_nopad_as_ci LIKE ? ESCAPE '!'`` |
| `Search::Id` | ``w.`id` = ?`` |

Conditions join with `AND`; an empty query adds none. Each list holds 1 to 50 values and a query at most 20 conditions plus the search (FR-VIEW-044), and one more, without values, in the count of the other state ([business-outputs.md](business-outputs.md#work-item-rows)), so a statement binds at most about 1,000 values. Validation (LA19, R7): every id within its column type and every list non-empty; a violation is `DataError::InvalidInput`. The data layer escapes the search text and builds its `LIKE` pattern ([web-api.md](web-api.md#user-search)). The text has no length check: no requirement bounds the free text, and a text longer than any title matches none. `Current` and `Me` never reach this type: the business layer replaces them by `SprintIs`/`SprintNot` of the active Sprint (or `Never`, or no condition for `!=`) and by the caller's `UserId`.

### Sprint and Release lists

The filter of [web-api.md](web-api.md#sprint-and-release-filter) after the business layer has read it, and the counts by state of the two lists ([business-outputs.md](business-outputs.md#sprints-and-releases); FR-SPR-038, FR-REL-031). Generated (R2, CG8), unlike the Work Item query: the conditions are a fixed set, and a name search keeps the order and the result shape of `list`.

```rust
// planner-data
pub struct SprintFilter  { pub state: Option<SprintState>,  pub search: Option<NameSearch<SprintId>> }
pub struct ReleaseFilter { pub state: Option<ReleaseState>, pub search: Option<NameSearch<ReleaseId>> }
pub enum   NameSearch<I> { Name(String /* the trimmed text */), Id(I), Nothing }
pub struct SprintCounts  { pub planned: u32, pub active: u32, pub closed: u32 }
pub struct ReleaseCounts { pub unreleased: u32, pub released: u32 }
```

| Aspect | Rule |
|--------|------|
| Fields | `None` adds no condition; both combine with `AND`. They hold for `list`, `list_all`, `list_locked` and `count_by_state` alike. `SprintState` and `ReleaseState` are types of `planner_domain::enums`. |
| `state` | Sprints: ``t.`state` = ?``. Releases, whose state is not stored: ``t.`releaseddt` IS NOT NULL`` or ``IS NULL``, as `ReleaseState::has_releaseddt` tells. |
| `NameSearch::Name` | ``t.`name` COLLATE utf8mb4_uca1400_nopad_as_ci LIKE ? ESCAPE '!'``; the data layer escapes the text and builds the pattern, as for `Search::Title`. |
| `NameSearch::Id`, `Nothing` | ``t.`id` = ?``; `FALSE`, for `#<digits>` beyond the id range. |
| `count_by_state(tx: Option<&mut B::Tx>, project, filter)` | `SprintCounts` or `ReleaseCounts`, a fact row (R4): the rows matching `filter` per state, in one `GROUP BY` statement; a state without rows is 0. Plain read. It applies the `filter` given, its `state` included: leaving the state out of the counts of a list is a decision of the business layer. |

### Tag and member lists

The filters of [web-api.md](web-api.md#tag-and-member-filter) after the business layer has read them, and the counts of the two lists (FR-TAG-022, BR-TAG-004, FR-ACC-028, BR-ACC-004). `NameSearch` is that of the [Sprint and Release lists](#sprint-and-release-lists), with the same escaping, `Id` and `Nothing`; what follows is what differs.

```rust
// planner-data
pub struct TagFilter    { pub tag_type: Option<TagType>, pub search: Option<NameSearch<TagId>> }
pub struct TagCounts    { pub simple: u32, pub scoped: u32 }
pub struct MemberFilter { pub project: ProjectId, pub role: Option<Role>, pub search: Option<NameSearch<UserId>> }
pub struct MemberCounts { pub owner: u32, pub member: u32, pub viewer: u32 }
```

| Aspect | Tags | Members |
|--------|------|---------|
| Statements | Generated (R2, CG8): `list`, `list_all` and `list_locked` with `TagFilter`; `list_by_name(tx, project, filter, page)`, a page under R1 in the order below (`list_by` of the model), which the tag list reads; `count_by_type(tx, project, filter)`, one `GROUP BY` statement. | Hand-written (R4): `list_members(tx, filter, nameless_prefix, page)`, a page of `ProjectRole` under R1, and `count_members(tx, filter)`, one statement. Not the generated `Filter` of `project_roles`, because the text is in another table: both join `users` by primary key. |
| Type, role | The type is not stored: ``t.`value` = ''`` or ``<> ''``, as `TagType::has_value` (`planner_domain::enums`) tells. | ``t.`role` = ?`` |
| `NameSearch::Name` | The written form, ``IF(t.`value` = '', t.`name`, CONCAT(t.`name`, '::', t.`value`))``, converted to `utf8mb4`, under `utf8mb4_uca1400_nopad_as_ci`: letter case ignored. | ``COALESCE(u.`displayname`, u.`name`)``, the name to display, or ``u.`email` ``, under `utf8mb4_uca1400_ai_ci`, as the [user search](web-api.md#user-search): letter case and accents ignored. |
| `NameSearch::Id` | ``t.`id` = ?`` | ``t.`user_id` = ?`` |
| Order | ``t.`name`, t.`value` ``, that of `uq_tags_name_value`: both columns are `ascii_nopad_bin`, compared by code point, and the `''` of a simple tag comes first. `list`, `list_all` and `list_locked` stay by `id`, for the other readers. | ``COALESCE(u.`displayname`, u.`name`, CONCAT(?, u.`id`)) COLLATE utf8mb4_uca1400_ai_ci, u.`id` ``, as the [user search](web-api.md#user-search); the business layer gives the parameter, `User #`. A change of role keeps it. `desc` reverses every key of both. |

Both counts apply the `filter` given, its type or role included, and are plain reads that give fact rows (R4).

### Audit logs

`page` of both audit repositories reads the page, its total and the counts by action on one snapshot, under the filter of [web-api.md](web-api.md#audit-filter) after the business layer has read it (FR-AUD-023, BR-AUD-003). Hand-written (R4).

```rust
// planner-data
pub struct AuditQuery   { pub action: Option<AuditAction>, pub search: Option<AuditSearch>,
                          pub from: Option<UtcDate>, pub to: Option<UtcDate> }
pub enum   AuditSearch  { Object(u32), Users(Vec<UserId>), Nothing }
pub struct AuditPage<E> { pub page: Page<AuditEntry<E>>, pub counts: ActionCounts, pub counted: u32 }
pub struct ActionCounts { pub create: u32, pub modify: u32, pub delete: u32 }
```

| Aspect | Rule |
|--------|------|
| Users | The business layer looks the text up with `IUserRepository::ids_by_display_name` and passes the ids: the project log is in another database (D10). An empty list selects nothing. |
| Dates | Each day whole: from `00:00:00` of `from` to `23:59:59.999` of `to`, the last instant that `DATETIME(3)` holds in it. |
| Object | Every literal of `entity` is named, so that `ix_audit_log_entity (entity, entityid)` serves the condition. |
| Counts | Never under the `action`; the total of the page is taken from them. The project log without search and dates adds the entries after the stored counts to those counts (D34, D37), and `counted` tells how many it read; otherwise `counted` is 0. |
| Page of the project log under dates | The ids come first, from the index alone, and the rows by primary key only for those of the page, with `FORCE INDEX`: `ix_audit_log_date`, or `ix_audit_log_user` with users. Without it the optimiser reads the primary key from one end of the log to the dates asked for. At 500,000 entries, the page of an old month takes 139 ms that way and 8 ms with the index named, a whole year 61 to 93 ms, and ten users in one month 27 ms. |
| Page of the central log | The same conditions without a named index: checked at compile time, and a log of administration actions stays small. At 500,000 entries, far from what it holds, its slowest read took 205 ms. |

### User and project lists

FR-IDN-035, BR-IDN-002, FR-PRJ-024, BR-PRJ-002. `IUserRepository::list_by_display_name(tx, filter, nameless_prefix, page)` and `count_by_state(tx, filter)` take `UserListFilter { state: Option<UserState>, search: Option<NameSearch<UserId>> }`, with the comparison and the order of the [members](#tag-and-member-lists), by a scan of `users`. `IProjectRepository::list_by_name(tx, filter, page)` takes `ProjectListFilter { state: Option<ProjectState>, search: Option<NameSearch<ProjectId>> }`, by name, in code point order; the business layer asks for the `active` ones. The project list of a user and the board list have no statement of their own: the business layer filters in memory what it reads whole already.

### Other data-layer interfaces

| Interface | Operations | Used by |
|-----------|------------|---------|
| `IDataSource<B>` | `begin`, `commit`, `rollback`; `begin_read_committed`: a transaction whose statements read the latest committed rows (MariaDB: READ COMMITTED, for that transaction only, in the same round trip as its start; L10 of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol); P, rmp #303); `ping`: runs a light statement on a pool connection (MariaDB: `SELECT 1`) and returns the connection to the pool; a failure is a `DataError` (U, 2026-12-01); `close`: waits for the connections in use, then closes the pool (P, rmp #294) | every business unit; `ping`: the Maintenance unit's readiness check (P9); `close`: `IMaintenanceService::shutdown` only |
| `IPhotoStore` | write a file atomically under a key (temporary file `<key>.tmp` in the photo directory, flush, rename); read by key; `touch(key, at: UtcDateTime)`: set a file's modification time to the instant given by the business layer, from its clock (coordinator, 2026-12-27); list files (`<key>` and `<key>.tmp`) with name and modification time, skipping any other file name (U, 2026-11-30); delete a file (`<key>` or `<key>.tmp`). Implemented by `PhotoStore` in `planner-data-fs` ([architecture.md](architecture.md#user-photo-storage)) | Identity unit (upload, removal), Maintenance unit (sweep), the application layer through the Identity unit (serving) |
| `IProjectProvisioner<B>` | create the project database: the database, `schema_version` and `schema_migrations`, then a replay of the project catalogue's steps up to the expected version (tables, `project_settings` row, grants), then the `schema_version` row and baseline `schema_migrations` rows ([database-schema.md](database-schema.md#project-creation)); revoke the grants; drop the database (`IF EXISTS`); each step idempotent. Each operation opens its own provisioning connection and closes it before returning (DA1); the MariaDB `ProjectProvisioner::new(&MariaDbConfig)` holds no connection | Projects unit, Maintenance unit (recovery) |
| `ISchemaMigrator<B>` | `inspect` a database and return its `SchemaState`: `Empty` (no table); `BootstrapInProgress` (only `schema_version` and/or `schema_migrations`, no `schema_version` row, D26); `Unversioned` (other tables present, no `schema_version` row); `Versioned` (`version`, `step`, `applieddt`, history with checksums); `Absent` (the database does not exist, [database-schema.md](database-schema.md#detection)); `bootstrap` the central database (D26: `CREATE TABLE IF NOT EXISTS` of `schema_version` and `schema_migrations`, then the row `id = 1, version = 0, step = 0` if absent; idempotent); run one step of the embedded catalogue in its transaction (D20); record history (D21; the summary of a failure is cut, on a character boundary, to what `last_error` holds); `database_name(target)`: the name of the database, for the log (P, rmp #294); return a structured error naming database, migration, step, step kind (`Option<StepKind>`: `None` when the step does not exist in the catalogue, returned as an error, never a panic; U, 2026-11-30), statement, driver error and what became of the step's work (`undone: Option<StepUndone>`: `RolledBack`, `StatementReversed` or `NotTransactional`, `None` when the step kind is; P, rmp #294); `close` the migration connection ([architecture.md](architecture.md#startup-sequence) step 6): every later call that needs it fails, closing a closed migrator succeeds, and a close the server does not acknowledge returns the driver error with the connection released all the same (U, 2026-12-02). The catalogues are MariaDB SQL, so they live in `planner-data-mariadb` | Maintenance unit (startup): decides the order of databases and migrations, stops on the first failure, writes the [migration log](operations.md#migration-log) with the full failure summary, and hands the same summary over to be recorded ([database-schema.md](database-schema.md#history-d21), [database-schema.md](database-schema.md#schema-versioning)) |
| `IInstanceGuard<B>` | acquire the instance lock and hold it for the process lifetime; `lost`: a future that runs `DO 1` on the guard connection every 5 s and completes when the lock is lost; no task is spawned ([architecture.md](architecture.md#decisions) A10) | Maintenance unit (startup; on a reported loss, stops the server) |

The provisioner and migrator use the provisioning and migration connections of DA1, not the pool: one connection per provisioning operation; one migration connection from startup step 3 to step 6. The instance guard uses its own dedicated runtime-account connection, outside the pool, held for the process lifetime ([architecture.md](architecture.md#startup-sequence) step 2).

### Errors

```rust
pub enum DataError {
    InvalidInput { table: &'static str, column: &'static str, rule: &'static str }, // LA19
    NotFound,                                   // a row or file the operation required is absent
    UniqueViolation { constraint: &'static str },
    ForeignKeyViolation { constraint: &'static str, kind: ForeignKeyKind },
    CheckViolation { constraint: &'static str },
    Retryable,                                  // deadlock, snapshot conflict, lock wait timeout (L4)
    PoolExhausted,                              // DA7
    IdSpaceExhausted { table: &'static str },   // error 167: the table's AUTO_INCREMENT counter is exhausted (D2)
    Other(Box<dyn std::error::Error + Send + Sync>),
}

pub enum ForeignKeyKind {
    Referenced,                                 // the row is still referenced (RESTRICT)
    Missing,                                    // the referenced row does not exist
}
```

The MariaDB implementation maps 1062 to `UniqueViolation`, 1451 to `ForeignKeyViolation` with `kind: Referenced`, 1452 to `ForeignKeyViolation` with `kind: Missing` (U, 2026-11-30), 4025 to `CheckViolation`, 1213, 1020 and 1205 to `Retryable`, 167 to `IdSpaceExhausted` with the table of the repository that issued the insert (U, 2026-11-30), and every other driver error, including 1264 (out-of-range value), to `Other` [S26]. Constraint names are those of [database-schema.md](database-schema.md).

| `DataError` | Business layer |
|-------------|----------------|
| `UniqueViolation`, `ForeignKeyViolation` | The requirement code of the constraint, or the generic code ([web-api.md](web-api.md#status-mapping)): `Referenced` → the FK's code (`SPR_HAS_ITEMS`, `REL_HAS_ITEMS`), else `IN_USE`; `Missing` → `REFERENCE_NOT_FOUND`. A primary key is always named `PRIMARY` in MariaDB [S75], so `UniqueViolation { constraint: "PRIMARY" }` maps to the code of that table's primary key where [web-api.md](web-api.md#business-rule-codes) names one (`work_item_tags` → `TAG_ALREADY_APPLIED`, `blockings` → `WI_LINK_EXISTS`), otherwise `DUPLICATE`; the business layer knows the table from the repository it called (U, 2026-11-30). A constraint marked `{"rerun": true}` in `.tpl/templates/_model.jinja` (`uq_users_idp_subject`) is no refusal: the operation that lost the race runs again (L4; `Table::reruns`). The mapping is generated ([architecture.md](architecture.md#code-generation) CG7). These are the only declarative refusals a client receives. |
| `InvalidInput`, `CheckViolation`, `Other` (including 1264) | `INTERNAL`, ERROR log (LA22). |
| `Retryable` | L4 retry; `RETRY_EXHAUSTED` when exhausted. |
| `PoolExhausted` | `POOL_EXHAUSTED`. |
| `IdSpaceExhausted` | `ID_SPACE_EXHAUSTED` ([web-api.md](web-api.md#status-mapping)). (U, 2026-11-30) |
| `NotFound` | Decided by the operation. |

## Business layer

### Contracts

```rust
// planner-business-contracts
pub trait IWorkItemService: Send + Sync {
    fn close(&self, caller: &Caller, project: &str, id: u32)
        -> impl Future<Output = Result<WorkItem, BusinessError>> + Send;
    // …
}

pub trait IServices: Send + Sync + 'static {
    type Projects: IProjectService;  type Access: IAccessService;
    type Identity: IIdentityService; type Authentication: IAuthenticationService;
    type WorkItems: IWorkItemService; type Comments: ICommentService;
    type Tags: ITagService;           type Sprints: ISprintService;
    type Releases: IReleaseService;   type Boards: IBoardService;
    type Views: IViewService;         type Audit: IAuditService;
    type Maintenance: IMaintenanceService;
    fn projects(&self) -> &Self::Projects;
    // … one accessor per service
}
```

- Inputs are primitive DTOs (LA10). Outputs are domain types or the output types of [business-outputs.md](business-outputs.md) (LA28).
- `Caller` identifies who acts: a session user, or a token with its id, kind, user and device. The application layer obtains it only from the Authentication unit and passes it unchanged; it never constructs one.
- `BusinessError` carries the `code` and `requirement` of [web-api.md](web-api.md#errors) and a kind. The application layer derives the status from the `code` where [web-api.md](web-api.md#status-mapping) fixes one, otherwise from the kind (LA33): validation 400, not found 404, conflict 409, forbidden 403, unauthenticated 401, unavailable 503, internal 500 (U, 2026-12-01).

### Business units

| Unit | Interface | Functional area | Repositories and resources |
|------|-----------|-----------------|----------------------------|
| Projects | `IProjectService` | [multi-project.md](../functional-spec/multi-project.md): create, delete, settings; the readable projects by name (`ProjectListView`), the administered ones (`AdministeredProjectListView`, [web-api.md](web-api.md#project-listing)) and one of them (`ProjectAdministration`, [business-outputs.md](business-outputs.md#administration)), the project switcher (`ProjectSwitcher`: project list by name, current project; B, coordinator, 2026-12-03) and `ProjectContext` ([business-outputs.md](business-outputs.md#caller-and-projects); U, 2026-12-01) | projects, project_roles, project_settings, both audit logs; `IProjectProvisioner` |
| Access | `IAccessService` | [actors-and-roles.md](../functional-spec/actors-and-roles.md): roles, administrators, user search, member list with `email` under its filter (FR-ACC-027, FR-ACC-028), membership of a user named by `id` or `email` (`UserInput`, [web-api.md](web-api.md#member-designation)) | users, project_roles, projects, central audit log |
| Identity | `IIdentityService` | [users-and-identity.md](../functional-spec/users-and-identity.md): profiles, OIDC login, first administrator, deactivation, photos; the administrator user list (`UserListView`), `UserCard` and `ProfileView` ([business-outputs.md](business-outputs.md#administration); U, 2026-12-01) | users, project_roles, tokens, sessions, projects, central audit log; `IIdentityProvider`; `IPhotoStore` |
| Authentication | `IAuthenticationService` | [cli-authentication.md](../functional-spec/cli-authentication.md) and WEBSITE sessions: authenticate a session (with CSRF token for state-changing requests) or a token; the CLI login: authorization request, consent, code exchange, refresh ([security.md](security.md#cli-login)); revoke tokens, logout, own user and token (`GET /api/v1/me`); the `DEVICE-ID` of the login's result page (`login_result_device`) | sessions, tokens, refresh_credentials, auth_codes, users, project_roles, central audit log |
| WorkItems | `IWorkItemService` | [work-items.md](../functional-spec/work-items.md), [closing-rules.md](../functional-spec/closing-rules.md): CRUD, creation with tags (FR-WI-039), the filtered list (FR-VIEW-035…046), the rows and state counts of the WEBSITE's list ([business-outputs.md](business-outputs.md#work-item-rows)), hierarchy, close and reopen, blocking links, tag application, assignee ([web-api.md](web-api.md#work-item-assignee)), the bulk edit with what it admits and the candidates for a parent and for a link (`bulk_update_work_items`, `bulk_edit_fields`, `parent_candidates`, `link_candidates`; [business-outputs.md](business-outputs.md#bulk-edit)) | work_items, blockings, work_item_tags, sprints, releases, project_settings, board_columns, board_cards, comments, project audit log; users and project_roles for the assignee's eligibility and name to display |
| Comments | `ICommentService` | [comments.md](../functional-spec/comments.md) | comments, work_items, project audit log |
| Tags | `ITagService` | [tags.md](../functional-spec/tags.md) | tags, work_item_tags, board_columns, board_cards, project audit log |
| Sprints | `ISprintService` | [sprints.md](../functional-spec/sprints.md), bulk assignment included ([business-outputs.md](business-outputs.md#bulk-edit)) | sprints, work_items, project audit log |
| Releases | `IReleaseService` | [releases.md](../functional-spec/releases.md), bulk assignment included | releases, work_items, project audit log |
| Boards | `IBoardService` | [kanban-boards.md](../functional-spec/kanban-boards.md): boards, columns, card pages under the filter with counts and WIP state (FR-KBN-034…037, [business-outputs.md](business-outputs.md#board-read)), card contents (FR-KBN-040), WIP limits (`set_wip_limit`, FR-KBN-036, FR-KBN-039), the change of one tag column (`add_column`, `remove_column`, `place_column`; FR-KBN-070, FR-KBN-084) and the check of the starting configuration (`BoardPatch::base`, required with `name` or `tags`, FR-KBN-068, FR-KBN-083), for both applications ([web-api.md](web-api.md#board-column-writes)), the board switcher and the remembered board (`board_switcher`, `remembered_board`; FR-KBN-053…063), reorder to start or end (FR-KBN-043), card move with its optional source column (inferred when absent, FR-KBN-029) and its result, the moved `WorkItemDetail` (FR-KBN-028), the places of a card on the board after a move (`card_places`), the column that takes a new Work Item (`creation_column`), the tags offered in the board forms (`board_configuration`, `new_board_tags`), and with its optional position (input `anchor` and `place`, texts, validated by the unit, [web-api.md](web-api.md#board-column-pages); placed in the move's transaction, [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance), FR-KBN-026), manual card order (a subset of a column's cards exchanges its own places in the column's order, FR-KBN-025, [web-api.md](web-api.md#board-column-pages)) | boards, board_columns, board_cards, work_items, work_item_tags, tags, blockings, sprints, releases, users, project audit log |
| Views | `IViewService` | [project-views.md](../functional-spec/project-views.md): Gantt and other views (view models only), the blocks of the Overview page in one operation, `project_overview` ([business-outputs.md](business-outputs.md#project-overview); coordinator, 2026-12-29); the Work Items of a Sprint or a Release ([business-outputs.md](business-outputs.md#planning-items)); `FilterOptions` and `TagOptions`, with the search of the tags (`search_tags`; P, rmp #300) ([business-outputs.md](business-outputs.md#sprints-and-releases); U, 2026-12-01); `AssigneeOptions` (P, rmp #217); `CreationOptions` and `BulkEditOptions`; the filter's resolution and suggestions (`resolve_filter`, `filter_suggestions`, [business-outputs.md](business-outputs.md#work-item-filter); P, rmp #223) | sprints, releases, work_items, work_item_tags, blockings, tags, users, project_roles |
| Audit | `IAuditService` | [audit-log.md](../functional-spec/audit-log.md): reading the logs | both audit logs |
| Maintenance | `IMaintenanceService` | startup sequence, recovery, periodic tasks, readiness, and `shutdown`, which closes the pool once no request is served ([architecture.md](architecture.md#startup-sequence)) | projects, sessions, users; `IInstanceGuard`, `ISchemaMigrator`, `IProjectProvisioner`, `IPhotoStore` |

Every unit that serves a project-scoped operation, read or write, also uses projects, users, project_roles and tokens for the permission check ([security.md](security.md#authorisation)); a write runs it under locks ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)).

### Internal components

Shared rules are components inside `planner-business`, used by the units and not exposed in the contracts:

| Component | Content |
|-----------|---------|
| Permission check | [Permission check in writes](data-integrity-and-concurrency.md#permission-check-in-writes) and the effective-permission table of [security.md](security.md#authorisation). |
| Token check | `valid_token` of `internal/permission.rs`: the one check of a token, at authentication and in each permission check. |
| Last holders | `internal/last_holders.rs`: a project keeps one `owner` and the platform one active administrator, for a role change, a removal and a deactivation (FR-ACC-014, FR-ACC-016, FR-IDN-018, FR-IDN-020). |
| Closing rules | BR-CLS-001/002, FR-CLS-002…006, used by WorkItems, the bulk edit and Boards (card move). |
| Work Item edit | `internal/work_item_edit.rs`: the lock of a Work Item with its Sprint and Release, close, reopen, field changes, and the write with cards and audit. Used by WorkItems, the bulk edit and Boards. |
| Work Item detail | `internal/work_item_detail.rs`: the one reading of `WorkItemDetail`. The links are read by a locking read in a transaction, by a plain read outside. |
| Bulk edit | `internal/bulk_edit.rs`, used by WorkItems and, for the bulk assignment and unassignment, by Sprints and Releases: the refusals of the whole operation, one transaction per Work Item, and what the kinds selected admit. |
| Designators | `internal/designators.rs`: the user and the tag that a request names, by `id`, `email` or written form, looked up after the permission check ([web-api.md](web-api.md#member-designation), [web-api.md](web-api.md#tag-designation)). |
| Eligible assignee | `may_be_assigned` of `internal/assignee.rs` (FR-WI-030): serves the check of a write and the list `AssigneeOptions`. |
| Card maintenance | [Board card maintenance](data-integrity-and-concurrency.md#board-card-maintenance), used by every unit that moves a WI into or out of a column. The rule of FR-KBN-004 to FR-KBN-006 is one function, `columns_showing`; the cards of a new board, of a column added and of a column removed are worked out from it (rmp #302). |
| Sprint and Release assignment | `internal/assignment.rs`. Whether a Work Item may go to a Sprint or a Release: the kind first, then the closed Sprint or the released Release (FR-SPR-011, FR-REL-007). One check, used by creation, modification and the bulk edit with its short forms. What is a closed Sprint and a released Release is said by the entities ([domain-model.md](domain-model.md#sprint)). It says, with `frozen_in`, which of the two a Work Item is in: used by the reopening (FR-CLS-006) and the deletion (FR-WI-024). (Coordinator default, OQ-235) |
| Audit writer | Builds the entries of an operation with one `createddt` (L5), each `modify` entry with the `changes` the unit captured ([domain-model.md](domain-model.md#change-capture)). |
| Change capture | The per-entity `changes_of(before, after)` functions ([domain-model.md](domain-model.md#change-capture)), used by every unit that writes a `modify` entry. (P, rmp #206) |
| Transaction runner | Begins, commits or rolls back through `IDataSource`; on `DataError::Retryable` rolls back and re-runs the whole operation per L4; on exhaustion returns `RETRY_EXHAUSTED`; maps `InvalidInput`, `CheckViolation` and `Other` to `INTERNAL` with an ERROR log (LA22). |
| Identity provider | `IIdentityProvider` / `IdentityProvider`: discovery or explicit endpoints, authorization URL with PKCE, code exchange, ID Token validation, UserInfo ([security.md](security.md#oidc-login)). An interface so that business tests use a fake. |
| Photo processing | Format detection, decoding limits, centre crop, resize and WebP encoding with `image` ([architecture.md](architecture.md#user-photo-storage)); the bytes produced are stored through `IPhotoStore`. |
| Clock | The current UTC instant as `UtcDateTimeMs`, truncated to the millisecond (DM8), injected so tests control it; read once per operation, after its deciding locks (L9). `Clock` is the only reader of the system clock for an instant that is stored or compared with a stored one; `planner-domain` only converts (`UtcDateTimeMs::from_system_time`). Its test binding, like the fake `IIdentityProvider`, is test code of `planner-business` (LA24). |

### Transactions

- The business layer opens the transaction, passes it as `Some(&mut tx)` to every repository involved, and commits. One transaction MAY span several repositories and both kinds of database (DA1).
- Every write runs in a transaction (L1). Reads that decide nothing MAY run with `None`.
- The business layer chooses what to lock and in what order (L3), through the repositories' locking methods.
- L6 applies: no `IPhotoStore` call and no IdP call while a transaction holds locks. Photo files are written through `IPhotoStore` before the transaction ([architecture.md](architecture.md#user-photo-storage)), and IdP calls complete before the login transaction begins.

### Implementations

```rust
// planner-business
pub struct WorkItemService<B: IDataBackend, D, W, /* … repositories */> { /* … */ }
impl<B, D: IDataSource<B>, W: IWorkItemRepository<B>, /* … */> IWorkItemService
    for WorkItemService<B, D, W, /* … */> { /* … */ }

pub struct Services<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma> { /* one field per unit */ }
impl<Pr: IProjectService, Ac: IAccessService, /* … */ Ma: IMaintenanceService> IServices
    for Services<Pr, Ac, Id, Au, Wi, Co, Ta, Sp, Re, Bo, Vi, Aud, Ma> { type Projects = Pr; /* … */ }
```

`Services` is generic over the 13 unit types, one type parameter per unit, so every accessor dispatches statically to the concrete `<Unit>Service` (LA3). It constructs nothing: it is built from the units, which `Container` builds first (LA20). (U, 2026-12-02)

## Application layer

- `planner-web` is generic over `S: IServices`. A handler applies the [HTTP protocol mechanisms](#http-protocol-mechanisms), extracts the transport input, calls `IAuthenticationService` with the raw credential to obtain a `Caller`, calls one service operation with primitive DTOs, and renders the result or maps the `BusinessError`.
- The WEB API and the WEBSITE call the same services (A6), so every rule is enforced once, and give the same result and refusal (LA35).
- The filter that a page shows is the one that the business layer read and applied (`AppliedFilter`, `GanttView`); the application layer parses none (LA10). (P, rmp #295)
- WEBSITE-only operations (W5) exist only as WEBSITE routes; the business layer additionally refuses them for a token `Caller` (FR-AUTH-024), so the rule does not depend on routing alone.
- Photos are served by asking the Identity unit for the bytes; the application layer never reads the photo directory.
- WEBSITE rendering: routes per the [WEBSITE route map](web-api.md#website-routes) (W7); controls from the flags of the business output, forms without rule-encoding attributes (LA29); dates per FR-PLT-008 (LA31); `User #<id>` for a user without a name (LA32); the audit description built from the structured entry (LA30); the Gantt SVG drawn from the business view model, scaling days to pixels only ([business-outputs.md](business-outputs.md#gantt-view-model)); the `Content-Security-Policy` header ([security.md](security.md#content-security-policy) SE7).
- A failed template render is a defect, as LA22 treats a refusal by the data layer: `planner-web` logs it at ERROR with `tracing` ([operations.md](operations.md#decisions) O2), with the request id when available (P7), and returns 500. (U, 2026-12-01)

### Dependency-injection container

LA20. `planner-server` contains the module `container`, whose `Container` is the only production code in the workspace that names implementation types (`MariaDb`, `MariaDbConfig`, `<Table>Repository`, `PhotoStore`, `IdentityProvider`, `<Unit>Service`, `Services`). The tests in `planner-server/tests` MAY also name them to build their graphs (LA24).

| Aspect | Rule |
|--------|------|
| Registration | Every implementation is constructed in `Container` and nowhere else, from the configuration ([operations.md](operations.md#configuration)). The database values reach `planner-data-mariadb` as a `MariaDbConfig` (LA25). Each instance is created once and shared (`Arc`) by every component that depends on it. |
| Resolution | Each constructor receives its dependencies as typed parameters, so the graph is checked by the compiler: a missing or mismatched dependency does not compile. No runtime lookup by type or name exists. |
| Order | The container builds the graph in the order of the [startup sequence](architecture.md#startup-sequence): instance guard and migrator first (steps 2–3), then the pool, the repositories, the photo store, the identity provider, each `<Unit>Service`, and the `Services` registry from them (step 4 onwards). `Container::build` is a plain (non-async) `fn` and opens no connection; every connection is opened by the startup sequence, so none is opened before the instance guard, and no pool connection before the central migration succeeds. |
| Output | `Services` instantiated with the 13 concrete `<Unit>Service` types, passed to `planner-web` as `S: IServices`, and the Maintenance service handle used by the startup and the scheduler. |
| Addresses of the WEBSITE | The path of the consent page and the pasted-code address, which the business layer compares ([security.md](security.md#authorization-request)), are declared once, `CONSENT_PATH` and `PASTED_CODE_PATH` of `planner_web::website::oauth`; the container passes the first to `IdentityService::new` and `<origin>` + the second to `AuthenticationService::new`. The business layer names no route. The check against open redirects stays business. (Coordinator, 2026-12-27) |
| Swapping an implementation | Another storage product or a test double is wired by changing the container only; no other crate changes. |
| Tests | Business and application tests build their own small graphs with the fakes of `planner-testkit`; they do not use `Container`. One test in `planner-server/tests` builds `Container` against the test database and starts the server (E2E, [testing.md](testing.md)). |

`planner-server`, beyond the container, holds only: configuration loading, the call to `IMaintenanceService` startup, the scheduler that calls the periodic tasks, and the listener.

## Client layer

LA36. The CLI and `planner.js`.

| Aspect | Rule |
|--------|------|
| Reach | The CLI calls the WEB API, the script calls WEBSITE addresses. Neither reaches the business or the data layer. `planner-cli` depends on `planner-api-types` and on no other planner crate; its end-to-end tests also dev-depend on `planner-testkit` (LA24). |
| Rules | None: no validation of a value, no permission, no state rule, no calculation of a result. |
| Shown at once | A client MAY show a change before the answer (a card dropped, a box ticked). The answer then decides: the client shows what the server returns, and does not work out other effects of the operation. Example: the card move ([architecture.md](architecture.md#board-page), Move). |
| Narrowing a list | The script MAY hide entries of a list of choices that the server has sent in full, when the server offers no search of that list, so that no second copy of a rule exists. It never decides what is stored or allowed. When the server has a search of that data, the script uses it, as the board switcher does. The search of the lists of tags asks the server too (`tag-search`), and the script shows the entries that the answer names. (Coordinator, 2026-12-28; rmp #300) |
| Lists narrowed | The operators of the filter bar, by the text typed (`fnarrow`). The tags that a bulk edit can remove: those that the server rendered on the selected rows (`bulkSync`); the others are hidden and disabled, so they are not sent, and the server decides at the `POST`. The tags of the board forms that already have a column there, saved or not (`offer`): it hides at once what the server will refuse on saving. The type-ahead of the tag picker (`ptype`) only moves the highlight, as a native list does, and neither hides nor decides anything. |
| Lists and limits | From `planner_api_types::limits` (CLI) or from what the server rendered (script). None is typed by hand. |
| Refusals of the CLI | Only the form of the command: an unknown command or option, a missing required argument, options that no request can carry together, or a value that leaves no address to send to ([cli.md](cli.md#local-validation)). A value (an id, a limit, a state, a role) is sent as given, and the server refuses it (FR-PLT-034). |

The structure of the CLI is in [cli.md](cli.md); the behaviour of the script is in [architecture.md](architecture.md#website-presentation).

## Dependency rules

Allowed dependencies between planner crates, normal and dev alike. Every edge not listed, normal or dev, is forbidden, except the dev-dependency edges allowed below the table (LA24). The external crates in the last column are forbidden as direct dependencies, normal or dev, of that crate; a transitive path is not forbidden (LA26).

| Crate | May depend on (planner crates) | Must not depend on directly (external crates) |
|-------|--------------------------------|-----------------------------------------------|
| `planner-domain` | — | `sqlx`, `axum`, `askama`, `reqwest`, `openidconnect`, `image` |
| `planner-business-contracts` | `planner-domain` | `sqlx`, `axum`, `askama`, `openidconnect`, `image` |
| `planner-business` | `planner-domain`, `planner-business-contracts`, `planner-data` | `sqlx`, `axum`, `askama` |
| `planner-data` | `planner-domain` | `sqlx`, `axum`, `askama`, `openidconnect`, `image` |
| `planner-data-mariadb` | `planner-domain`, `planner-data` | `axum`, `askama`, `openidconnect`, `image` |
| `planner-data-fs` | `planner-domain`, `planner-data` | `sqlx`, `axum`, `askama`, `openidconnect`, `image` |
| `planner-web` | `planner-domain`, `planner-business-contracts`, `planner-api-types` | `sqlx`, `openidconnect`, `image` |
| `planner-api-types` | — | everything except `serde` and its format crates |
| `planner-server` | every server crate | `sqlx` |
| `planner-cli` | `planner-api-types` | every other planner crate; `sqlx`, `axum`, `askama` |
| `planner-testkit` | `planner-domain`, `planner-data`, `planner-business-contracts` | `axum`, `askama`, `openidconnect`, `image` |

Dev-dependency exceptions (LA24):

- Every server crate MAY take `planner-testkit` as a dev-dependency.
- `planner-cli` MAY take `planner-testkit` as a dev-dependency, and no other planner crate, for the CLI end-to-end tests (T3).
- `planner-server` MAY take any planner crate as a dev-dependency. Its external-crate bans apply to dev-dependencies too, so its tests reach the database through `planner-testkit`, not through `sqlx`.
- `planner-testkit` is never a normal dependency of any crate.

Direct dependencies of planner crates (LA26): `sqlx` is allowed only in `planner-data-mariadb` (LA25) and in `planner-testkit`, whose MariaDB setup (accounts, required settings, a fresh database set per test) runs SQL from the test process, as does its performance seeder (T11). `openidconnect` and `image` are allowed only in `planner-business`; `axum` and `askama` only in `planner-web` and `planner-server`.

Enforcement by local gates (LA17):

| Check | Mechanism |
|-------|-----------|
| External crates | `cargo-deny` 0.22.0 `[bans]` entries with `wrappers`: a `wrappers` list names the crates allowed a direct dependency on the banned crate, and every other direct parent of it is denied [S61]. Example: `deny = [{ crate = "sqlx", wrappers = ["planner-data-mariadb", "planner-testkit"] }]`. Workspace members are accepted as wrappers, and an indirect path through a wrapper (`planner-server` → `planner-data-mariadb` → `sqlx`) is accepted; a direct dependency on `sqlx` from `planner-business` fails with `error[banned]` [S65]. External crates that reach a banned crate are extra wrappers (LA26). A planner crate allowed a banned crate is listed as its wrapper only while it depends on it directly, because a listed wrapper that is not matched is reported as `unused-wrapper` [S102]: the `askama` wrappers are `planner-web` only, since `planner-server` does not depend on `askama` (U, 2026-12-02). `[graph] exclude-dev` is not set: set to `true`, it removes every dev-dependency from the checked graph [S61]. The `cargo metadata` test below does not check external crates. |
| Planner crates | An architecture test in the workspace reads `cargo metadata --format-version 1` and fails when an edge between planner crates is not allowed above. It distinguishes the edge kind by the dependency's `kind` field (`null` for a normal dependency, `"dev"`, `"build"`) [S63]: a normal edge is checked against the table, a dev edge against the table and the dev-dependency exceptions. |
| Implementation names | The same test fails when an implementation type of a data or business crate is referenced outside its own crate and `planner-server`, including `planner-server/tests` (LA20, LA24). |

### Barrier checks

What the crate edges cannot show (LA17, LA34 to LA36). (Coordinator, 2026-12-27; rmp #293)

| Barrier | Protected by |
|---------|--------------|
| Clients use only the applications, and hold no rule | The [dependency rules](#dependency-rules), which give `planner-cli` no crate but `planner-api-types`; the checks of `planner-cli`, of `planner.js`, with its [reviewed list](#reviewed-lists), and of the limits below; the table of the CLI's requests ([parity test](testing.md#parity-test)) |
| Applications use only the business layer | The dependency rules, which give `planner-web` no data crate; for `planner-server`, which builds them, the check of `planner-server/src` below |
| Rules only in the business layer, each written once | The checks of `planner-web`, with its [reviewed lists](#reviewed-lists), and of `planner-business` below |
| The data layer decides nothing | The check of the clock below, for the instant; for the rest, review |
| The WEBSITE and the WEB API are alike | The [parity test](testing.md#parity-test), both levels |

In `planner-server/tests/architecture.rs`, over the sources without their unit tests; comments do not count, except in the check of the limits typed in `planner-cli/src/cmd`: the help is written in them. A listed exception that is no longer found fails the test. (P, rmp #294, #295, #296)

| Where | Check |
|-------|-------|
| `planner-business/src` | `SPR_ASSIGNMENT_FROZEN`, `REL_ASSIGNMENT_FROZEN`, `SPR_KIND_NOT_ALLOWED` and `REL_KIND_NOT_ALLOWED` are named in `internal/assignment.rs` only, `ACC_LAST_OWNER` and `ACC_LAST_ADMIN` in `internal/last_holders.rs` only, `WI_PARENT_NOT_ALLOWED` in `internal/refusal.rs` only. |
| `planner-business/src` | The tags of a Work Item are written, and a tag is updated, in `internal/tag_names.rs` only. |
| `planner-business/src` | No unit is used outside its own file, through `crate::` or `super::`, by another unit or by an internal component; only `internal` is shared. |
| `planner-business/src` | No literal with a word that starts with `uq_`, `fk_` or `ck_`, anywhere in it, or with `planner_{`. |
| `planner-domain`, data crates | No call of `<Type>::now()` or `<Type>::now_…()`, and no literal with an SQL function that gives the instant: `NOW(`, `SYSDATE(`, `CURDATE(`, `CURTIME(`, `UNIX_TIMESTAMP(`, `UTC_TIMESTAMP`, `UTC_DATE`, `UTC_TIME`, `CURRENT_TIMESTAMP`, `CURRENT_DATE`, `CURRENT_TIME`. |
| `planner-server/src` | No file but `container.rs` names a data crate by a path. There, only `new` and `lazy_pool` are called on a data type, and only `clone` on a value of one. |
| `planner-web/src` and its templates | No call of a rule of the kinds: `may_have_parent_of`, `may_have_parent`, `allowed_parent_kinds`, `common_parent_kinds`, `allowed_child_kinds`, `may_join_sprint`, `may_join_release`. |
| `planner-web/src` | No `::new`, `::parse…` or `::from_literal` on a type of `planner-domain`. |
| `planner-web/src` | No `BusinessError` built, but a `NotFound` in `website/boards.rs`, for a part of a page that the address names and does not exist, and an `Internal` in `website/extract.rs`, for a defect. |
| `planner-web/src` and its templates | A `can_…` is given only a right of the same name, taken as it is; no `fn can_…`. |
| `planner-web/src` and its templates | No right on the project (`project.can_…`) combined with a fact of one object: in a template, `let Some(…) = a.b`, `a.b.is_some()` or `a.b.is_none()` in the same condition or in one inside the other; in the source, no `can_…` joined with `&&` or `||`. A right on one object is the business layer's, as `BoardColumnView::can_configure`. (P, rmp #300) |
| `planner-web/src/templates/messages.rs` | No sentence with a number above 1: a message that names a limit is built from the constant. (P, rmp #300) |
| Templates | No condition compares `as_str()` or reads `.kind()`, `.state()`, `closeddt()`, `releaseddt()` or `WorkItemKind::`. The exceptions, which only choose how a value is shown, are listed in the test. |
| `planner-web/src` | No literal `None`, `Any`, `Me`, `Current`, `Unreleased` or `Released`, none with `not[`, `or[`, `not%5B` or `or%5B`, and no `SpecialValue::<value>`. |
| `planner-cli/src/cmd` | No `value_parser` but a constant, which is a list of `planner-api-types`; no `ValueEnum`; no literal `::`; none of the numbers 50, 100, 200, 500, 1000 and 65535 typed by hand, in the code or in the help. Two exceptions are listed in the test: the comment of a type in `cmd/args.rs`, and `cmd/parity_tests.rs`, whose 100s are no limits. |
| `planner-cli/src` | Every list shown (`listed(…)`) is one of `planner_api_types::limits`. |
| `planner-cli/src` | No number of a rule typed in a text shown: before `days`, `MiB`, `matches` or `results`, or after `first` or `most`; no literal that is a special value of the filter. (P, rmp #300, #302) |
| `planner.js` | No kind, role, state or special value quoted alone, no `::`, no `/api/` or `/oauth/`. `open` and `active` are left out, being names of classes too. |
| `planner.js`, the templates and `planner-web/src/templates` | Every place that compares, chooses, orders or calculates is in a [reviewed list](#reviewed-lists). (P, rmp #301) |

#### Reviewed lists

`planner-server/tests/architecture/`: `scan.rs` finds the places, `reviewed.rs` lists them by the reason why they hold no rule. A place that is not listed, a listed one that is gone or whose expression changed, one listed twice and a list without a reason fail the test, whose message says what to do: take the result from the business layer, or have the place reviewed. (P, rmp #301)

| Aspect | Rule |
|--------|------|
| Key | The function of the script, or the event that an unnamed one handles; the template; the file and the function behind the templates. Then the whole expression, written from its tokens. The line and the layout do not count, a comment or the content of a string is never taken for code, and equal expressions in one place are counted. |
| Script | A method that compares a text or that chooses, orders or places entries (`toLowerCase`, `indexOf`, `test`, `filter`, `sort`, `slice`, `find`, `some`…); arithmetic; `Math`, `Number`, `Date` and the like; `<` and `>`; an equality with a text or a number, or with a value read from the page (`dataset`, `value`, `textContent`…); `has(…)` with such a value; a text given to an element, unless it is typed in the script; a selector with the value of a `data-` attribute. |
| Templates | In `{% %}` and `{{ }}`: `&&` and `\|\|`, every comparison, arithmetic, `len`, `count`, `filter`, `any`, `contains` and the like, and a condition inside another one when either asks for a right (`can_…`, `may_…`, `is_admin`). |
| `planner-web/src/templates` | The same forms in the Rust code, but for one condition inside another. A total is as easily added up there as in the template. |
| Left out, by exact form | In the script: the status of an answer, a key, a button of the mouse, `typeof`, the method `GET` or `POST`, the type or the `id` of an element, the steps `i + 1`, `i - 1` and `length - 1`, `i` or `j` against 0, `++` and `--`, the join of a text, measures in pixels, the attributes `data-bs-…`, and `[].slice.call(x)` of a whole list. In the templates: `matches!(self, …)`, the page shown in `nav_project.html`, some pixels beside a place in `gantt.html`, and, for the conditions one inside the other, a question about the page itself (`place.is_page()`, `at.is_drawer()`, `drawer`, `edit`) and a part of the condition around it asked again. |

What the lists prove: no such expression enters or changes without someone writing a reason, or taking it out. They do not prove that the reason is true, which the review of the change does, nor that the page shows what the server stored.

The rules that the second audit moved (`the_rules_corrected_by_the_second_audit_stay_in_their_layer`; P, rmp #301):

| Where | Check |
|-------|-------|
| `planner-domain/src`, `planner-business-contracts/src`, `planner-business/src` | No sentence with a number above 1, or a range of numbers: a limit in a text comes from its constant. |
| `planner-business/src` | A text is read as `#<id>` in `internal/filter.rs` only. |
| `planner-server/src` | No `::new`, `::parse…` or `::from_literal` on a type of `planner-domain`. |
| `planner-web/src` | No address of a project written from `{p}` or `{project}`, the text of the request's address; no life of the pre-login cookie; no call of `may_block`. |
| `planner-data-mariadb/src` | No query selects the name to display: `COALESCE(displayname, …)` only orders. |

The rules that the audit of the rules wrote once (`the_rules_corrected_by_the_audit_of_the_rules_are_written_once`; P, rmp #302):

| Where | Check |
|-------|-------|
| `planner-business/src` | No `<`, `>`, `<=` or `>=` beside a value `…expiresdt`. `planner-domain/src/entities.rs` has exactly three. |
| `planner-business/src` | No `WorkItemKind::Issue`, but in `views.rs`, whose Overview page lists the open Issues (FR-VIEW-114): what blocks is `may_block`. |
| `planner-business/src` | No `SprintState::`, `releaseddt().is_some()` or `releaseddt().is_none()`, but in `views.rs`, whose Gantt chart draws a Release that has a date and whose Overview page chooses Sprints by state (FR-VIEW-111, FR-VIEW-113, FR-VIEW-120). `planner-domain/src/entities.rs` tests each state once. |
| `planner-business/src` | The texts of the refusals shared by the units (a project or a user that does not exist, `FORBIDDEN`, `INTERNAL`, a released Release) are in `internal/refusal.rs` only. |
| `planner-web/src` and its templates | `User #` is written in `templates/filters.rs` only; `planner-server/tests/integration/limits.rs` compares it with the text by which the business layer orders users (FR-IDN-030). |

In other tests:

| Where | Check |
|-------|-------|
| Routes of both applications (`every_route_refuses_what_it_does_not_have`, `every_route_refuses_a_parameter_given_twice`, `planner-web/tests/website.rs`; `every_route_refuses_a_parameter_it_does_not_have`, `planner-web/tests/api.rs`) | Every route, read from the source, refuses an unknown parameter and an unknown field, and one given twice, before any operation. Left out: the routes whose parameters are the filter, and the two of OAuth 2.0 that another party calls. (P, rmp #300) |
| Search of the boards (`fr_kbn_054_every_search_of_the_boards_is_the_servers`, `planner-web/tests/templates.rs`; `fr_kbn_053_058_061_063_switcher_and_remembered_board`, `rules_board_filter.rs`) | The input asks the server whatever the number of boards; the spaces around the text change nothing. (P, rmp #300) |
| Templates (`planner-web/tests/templates.rs`) | Every form has `novalidate`, and no control has `pattern`, `min`, `max`, `minlength` or `maxlength`, nor a type whose value the browser empties or rewrites, `number` and `email` among them ([constraint attributes](architecture.md#constraint-attributes)). |
| Operations of both applications ([parity test](testing.md#parity-test), level 1) | Nothing is asked of the business layer before the operation, and no difference may be declared there; `null` in a change is told from a member left out (`a_null_in_a_change_reaches_the_business_layer`). (P, rmp #302) |
| Operations of both applications ([parity test](testing.md#parity-test), level 2) | Each one, asked by a user without a role and in a project that does not exist, with a valid request and with a refused one, gives the same refusal (`without_access`). (P, rmp #302) |
| Values in an address of the CLI (`every_value_goes_to_the_server_as_given`, `planner-cli/src/cmd/parity_tests.rs`) | A tab, a line break, `..`, `%`, `/`, `?` and `#` in every argument reach the server as given. (P, rmp #302) |
| Dates accepted (`the_storage_holds_the_dates_that_the_business_layer_accepts`, `planner-data-mariadb/src/validation.rs`) | The years that the storage guard admits are those of `UtcDate::MIN` to `UtcDate::MAX`. (P, rmp #301) |
| `planner_api_types::limits` (`planner-server/tests/integration/limits.rs`; `the_places_shown_by_the_clients_are_those_accepted`, `rules_tags_boards.rs`) | Its lists and limits are those that the domain and the business layer apply; the special values of the filter are, for every field and operator, those that the filter accepts. |

What no automatic check covers:

| Gap | Covered by |
|-----|------------|
| A result that `planner.js` works out in a form that the [reviewed lists](#reviewed-lists) do not search: `&&` and `\|\|` of two facts, a count with `++` that is not shown as a text, an equality of two variables that hold data, a choice made by a loop with `if`, or by a selector whose value is put together | A [browser check](testing.md#website-render-tests), manual: after each operation, the page equals the same page read again; review |
| A wrong reason in a reviewed list | Review of the change that adds it |
| A calculation, a count, a default or a condition in `planner-web/src` outside `templates/`, that uses none of the forms searched there; in `templates/`, one `if` inside another, a `match`, `is_some()` or `is_empty()` alone | The parity test, when it changes what is asked or answered; otherwise review |
| A decision of the data layer other than the instant | Review |
| A value that a command of the CLI changes and that has no row in the table of its requests | Review; every command has at least one row |

A new kind of deviation gets a check in the same change that corrects it (LA17).

## Placement of existing mechanisms

| Mechanism | Layer | Notes |
|-----------|-------|-------|
| Domain invariants **T** ([domain-model.md](domain-model.md)) | business (`planner-domain` constructors, called by business) | LA10, LA21 |
| Storage constraints (columns, row `CHECK`s) | data validates before SQL; database enforces | LA19 |
| Declarative invariants **D** | database, reported through data → business | PK, UNIQUE and FK: `DataError` constraint name → requirement code. `CHECK` and column range: safety net behind the business validation; a violation is a defect (LA22) |
| Service invariants **S** | business | under locks taken through repositories |
| Locking reads L1–L3 | data executes, business decides | R5 |
| Retry L4 | business | transaction runner |
| Audit entries L5 | business decides, data writes | audit writer |
| Permission check in writes | business | internal component |
| Board card maintenance | business | internal component |
| Cycle detection FR-WI-023 | data computes reachability, business refuses | R4 |
| Pagination parameters | application passes `limit`, `offset` and `order` as text (WEBSITE: the number of the page in the place of `offset`), business parses, validates, applies the defaults and turns the page and the limit applied into the offset, data refuses `limit` = 0 and executes | R1; the project listing: business sorts by name and takes the interval in memory ([web-api.md](web-api.md#project-listing)) |
| User search `more` flag | data returns up to 21 rows, business returns 20 and `more` | [web-api.md](web-api.md#user-search) |
| Project provisioning, deletion, recovery | business orchestrates, data executes DDL | LA12 |
| Migrations, instance guard | data executes, Maintenance unit orders the steps | LA12 |
| Startup sequence, periodic tasks | business (Maintenance); `planner-server` builds the container, calls and schedules | LA20 |
| OIDC login | application: redirects, sealing the pre-login cookie (P8); business: PKCE, `state`, `nonce`, code exchange and ID Token validation through `IIdentityProvider`, profile creation, first administrator | LA11 |
| Session and token validation | business (Authentication); application extracts raw values (P6) and sets cookie attributes (P8) | |
| CSRF | application: `SameSite` (P8), `Origin` (P4); business: synchronizer token against the stored session | LA23 |
| Dates that a field accepts (FR-PLT-037) | business: `UtcDate::MIN` and `UtcDate::MAX`, checked in the parsing of every date and date-time input; data: the range of its columns, a guard that a test compares with them | LA19, LA22 |
| Role that the form that adds a member shows at first (FR-ACC-032) | business: the constant `NEW_MEMBER_FORM_ROLE` of `planner-business-contracts`; application: marks that option. It is not a default of the operation: a request without a role is refused on every interface | LA10, LA35 |
| Name of the project in an answer and in the addresses it gives | business: the output, or `IProjectService::project_name` for the text of an address, which reads nothing; the application never repeats that text | LA28 |
| Subject of the first administrator (`PLANNER_FIRST_ADMIN_SUB`) | business checks it and words the refusal (`first_admin_subject`); application reads the variable and names it | LA10, LA21 |
| Settings of the operator, such as the session lifetimes and the photo deletion delay | application (`planner-server/src/config.rs`): the variable, its form and its default when it is not set ([operations.md](operations.md#configuration)); business receives the value and applies it. These defaults are configuration of the installation, not the default of a user's input, which is business (LA10) | LA20 |
| Rate limiting, client address, HTTPS check for tokens | application (P2, P1, P3) | LA23 |
| Photos | application: body size limit (P5); business: file size (Identity unit), format, decode limits, processing, replacement order, sweep decisions; data: file writes, reads, modification times, listing, deletion (`IPhotoStore`) | LA11 |
| Problem details, status mapping | application | LA13 |
| Data validation failure, `CHECK` violation (4025), out-of-range value (1264) | business maps to `INTERNAL` and logs at ERROR | LA22 |
| Gantt SVG | business: view model, positions in whole days computed with the business clock; application: SVG rendering, days scaled to pixels | [business-outputs.md](business-outputs.md#gantt-view-model) |
| Work Items of a Sprint or a Release | data: one flat read (`list_assigned`); business: the three groups, assignees, counts, progress percentage; application: markup | [business-outputs.md](business-outputs.md#planning-items) |
| Overview page: totals, My work, current Sprint, open Issues | data: plain reads, the totals as counts by group (`GROUP BY`), My work by one flat read (`list_open_of_assignee`) in ascending `id`; business: visibility by role, order, limits, counts, time left, next Sprint, backlog, velocity, progress percentage, start of each slice of a donut; application: words, links, layout and the SVG of the donuts | [business-outputs.md](business-outputs.md#project-overview), [architecture.md](architecture.md#overview-page) |
| Rights and state flags of WEBSITE controls | business computes; application renders | LA29 |
| Project switcher and WEBSITE home | business: project list, its order and the current project from the raw cookie value (`project_switcher`); application: the cookie (P8), the target of each entry from the route table, the `/` redirect | [web-api.md](web-api.md#project-switcher-targets), [security.md](security.md#remembered-project-cookie) |
| Audit entry description (FR-AUD-008) | application | LA30 |
| WEBSITE date and date-time formats (FR-PLT-008) | application | LA31 |
| Failed template render | application: ERROR log with the request id, 500 | LA22, [Application layer](#application-layer) |
| `User #<id>` for a user without a name (FR-IDN-030) | application; the search order of such a user: business gives the text, the query orders by it ([web-api.md](web-api.md#user-search)) | LA32 |
| `Content-Security-Policy` header of WEBSITE responses | application | [security.md](security.md#content-security-policy) SE7 |
| Milliseconds of `starteddt` in a form that shows seconds | client states the value it was opened with; application passes both; business compares | [web-api.md](web-api.md#website-routes), Start date-time |
| Order and page size of a list | business: read once, given back in `ResultPage::order` and `ResultPage::limit`; application: the addresses of the other pages carry those, the size only when the address gave one or the user chooses one | [business-outputs.md](business-outputs.md) |
| Field given with no value (`null`) | application passes it on, apart from a field not given; business clears the field or refuses it | FR-PLT-038; [web-api.md](web-api.md#representation) |
| Tag given by its written form | client and application pass it as given; business resolves it | [web-api.md](web-api.md#tag-designation) |
| Wiring of implementations | application (`Container` in `planner-server`) | LA20 |
