---
title: Testing
status: draft
last-reviewed: 2026-12-03
related: [architecture.md, data-integrity-and-concurrency.md, database-schema.md, security.md, web-api.md, cli.md, ../functional-spec/overview.md]
---

# Testing

## Overview

Four levels, each against what it can prove. Acceptance criteria of the functional specification are the primary test cases; tests cite the requirement IDs they cover. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| T1 | Unit tests for the domain. | Type-level invariants (**T** in [domain-model.md](domain-model.md)) need no database. | U |
| T2 | Integration tests against a real MariaDB 11.8 in a container, including concurrency, locking and retry tests. | Declarative rules (**D**), locking (L1–L6) and privileges exist only in the server; a substitute database would not prove them. Project SQL is not compile-time checked (DA3), so these tests are its check. | U |
| T3 | End-to-end CLI tests against a test server. | Proves the CLI contract: commands, JSON output, exit codes ([cli.md](cli.md)). | U |
| T4 | A performance test verifies NFR-PERF-001…005. | The targets are measured, not assumed; DA5, DA6 and the table-cache settings depend on it. | B (from NFR-PERF-003, NFR-PERF-005) |
| T5 | Integration tests start MariaDB with `testcontainers` 0.28.0, `GenericImage::new("mariadb", "11.8")` and `AsyncRunner::start` [S56]; a Docker-compatible engine is required on the test host. `planner-testkit` starts one container per test binary and labels it, with `ImageExt::with_label` [S82], `planner-testkit=mariadb` plus `planner-testkit-pid=<id of the owning test process>`. At start, the testkit removes every container labelled `planner-testkit=mariadb` whose owning process no longer exists. Account host: [operations.md](operations.md#decisions) O10. | `testcontainers-modules` 0.15.0 depends on `testcontainers` ^0.27 [S56], so the generic image of the current release is used. `testcontainers` removes a container in the destructor of `ContainerAsync` [S82]; the per-binary container lives until the process exits, and Rust does not run destructors of static items at program end [S83], so it is left behind; the start-up sweep removes it on the next run. | U (generic image: B; account host, labels and sweep: U, 2026-11-30) |
| T6 | Load generator: k6 2.4.0 [S57]. A threshold `p(95)<200` on the simple-operation requests is the pass criterion: a failed threshold ends k6 with a non-zero exit code [S57]. | Automated pass or fail in CI. | U |
| T7 | Each server layer is tested in isolation ([below](#layer-tests)), in addition to T1…T3. | [layered-architecture.md](layered-architecture.md) LA16. | U (2026-11-24) |
| T8 | The end-to-end CLI suite (T3) runs on Linux only. On macOS and Windows, CI builds the CLI and runs the CLI tests that need no server or database ([below](#end-to-end-cli-tests)). | T3 needs MariaDB through `planner-testkit` and `testcontainers` (T5), and GitHub-hosted macOS and Windows runners cannot run Linux containers. Platform-specific behaviour is tested on each platform, the server round-trip on Linux (FR-CLI-007). | U (2026-11-30) |
| T9 | WEBSITE templates: a snapshot test for every template; render benchmarks with allocation counting; at most one heap allocation per render; per-page time budgets measured on the baseline machine, not on the CI runner ([below](#website-render-tests)). | Rendering is presentation work on every WEBSITE request; budgets are measured, not assumed. Shared CI runners give variable timings; allocation counts do not vary. | U (2026-12-01) |
| T10 | Tests in `planner-server/tests` that depend on time use rows written with backdated date-times and offsets from the real current date; they do not control the business clock. The controlled clock is used only in the tests of `planner-business`. | The binding of the controlled clock to the business clock interface is test code of `planner-business` ([layered-architecture.md](layered-architecture.md#decisions) LA24). | U (2026-12-01) |
| T11 | The data of the [performance test](#performance-test) is loaded by a seeder, a binary target of `planner-testkit` (for example `src/bin/seed.rs`). Connected with `sqlx` as the runtime account, it: (1) inserts the users, among them one administrator, a session of that administrator (SHA-256 of a generated session id, `csrf_token`) and tokens, as the CLI end-to-end tests insert tokens (T3); (2) creates the projects through the running server under test, `POST /admin/projects` with that session (the session cookie, `X-CSRF-Token` and an `Origin` equal to the origin of `PLANNER_PUBLIC_URL`, [security.md](security.md#csrf)), so the server provisions the project databases itself; (3) inserts the volume rows (Work Items and the rest of the Data row of the [performance test](#performance-test)) into the provisioned project databases. Only step 2 passes through the server, so the volume rows meet no rate limit ([security.md](security.md#rate-limiting)). Ownership: non-administrator user `n` (0-based) owns project `j` when `j % G == n % G`, `G` = `--owner-groups`, default 100; its token holds `read+write` on exactly those projects. At the T11 volume each user owns 5 projects and each project has 5 owners (4 when `j % 100 = 99`: 499 of the 500 users are non-administrators). | Users, sessions and tokens are otherwise created only by an OIDC login or on the WEBSITE (FR-IDN-017, FR-AUTH-017), and `planner-testkit` holds no Identity Provider. Provisioning stays the server's own sequence ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion)). The runtime account holds `INSERT` on `users`, `sessions`, `tokens`, `token_grants` and every project table ([database-schema.md](database-schema.md#privileges)). `sqlx` is a direct dependency allowed in `planner-testkit` ([layered-architecture.md](layered-architecture.md#dependency-rules), LA26). Disjoint ownership groups let the k6 virtual users act on disjoint projects ([performance test](#performance-test)), so one user's Sprint activation never meets another's active Sprint (FR-SPR-008). | U (2026-12-01; ownership: U, 2026-12-02) |


## Unit tests

Every value object constructor (valid, boundary, invalid: for example `Title` of 200 and 201 code points, `TagName` with upper case), `WorkItemKind` rule functions against BR-WI-014 and FR-SPR-011/FR-REL-007, `Sprint` transitions (FR-SPR-007), token secret format, `Color` parsing and formatting (FR-TAG-015), and the effective-permission table ([security.md](security.md#authorisation)).

## Layer tests

| Layer | Test | Proves |
|-------|------|--------|
| Data | Every `<Table>Repository` of `planner-data-mariadb` against MariaDB 11.8 (T2, T5): each capability method, pagination (`after`, `limit`, `order`, `next`), `exists`, locking methods, driver-error mapping to `DataError`. Input validation (LA19): for every column rule a valid, boundary and invalid value, the invalid one refused with `InvalidInput` and no statement issued. The rules are generated from the committed dumps; the CI dump check ([architecture.md](architecture.md#code-generation) CG4) replaces a comparison of the rules with `information_schema`. `PhotoStore` against a temporary directory: atomic write, read, modification time, listing, deletion, key validation. | The data layer honours its interface on the real storage and refuses invalid input itself. |
| Business | Unit tests of every `<Unit>Service` with fake `I*Repository`, `IDataSource`, `IPhotoStore` and `IIdentityProvider` implementations and a controlled clock; the `IIdentityProvider` fake and the clock binding are test code of `planner-business` (LA24): validation, permission table, rules, audit entries, retry on `Retryable`, `InvalidInput`, `CheckViolation` and `Other` mapped to `INTERNAL` with an ERROR log (LA22), error codes. Concurrency and locking stay in the integration tests below, with the MariaDB repositories. | The business rules without a database. |
| Presentation | Tests of `planner-web` with fake `I*Service` implementations behind `IServices`: routing, transport parsing, `BusinessError` to status and problem details, templates, cookies, CSRF transport checks, rate limits. | The presentation maps and renders only, with no rule of its own. |
| Architecture | The dependency check of [layered-architecture.md](layered-architecture.md#dependency-rules): `cargo deny check bans`, the `cargo metadata` edge test over normal and dev edges, and the check that implementation types are named only in their crate, in the DI container and in `planner-server/tests`. One test builds the `Container` against the test database and serves a request. | No crate crosses a layer boundary, in production or test code; the wiring is complete. |

Where tests live (LA24):

| Test | Location | Test support |
|------|----------|--------------|
| Unit tests (T1) | `planner-domain` | — |
| Data layer | `planner-data-mariadb`, `planner-data-fs` | `planner-testkit`: MariaDB container (T5), fixtures |
| Business layer | `planner-business` | `planner-testkit`: fakes of the `planner-data` interfaces, controlled clock, fixtures. In `planner-business`'s own test code: the fake `IIdentityProvider` and the clock binding |
| Presentation layer | `planner-web` | `planner-testkit`: fakes of `I<Unit>Service` and `IServices` |
| Tests that cross layers: business with the MariaDB repositories (concurrency, locking, retry), migrations through the Maintenance unit, end-to-end tests that build `Container`; the `cargo metadata` architecture test | `planner-server/tests` | `planner-testkit`: MariaDB container, fixtures |
| CLI end-to-end tests (T3) | `planner-cli/tests` | `planner-testkit` only: test database and token rows ([below](#end-to-end-cli-tests)) |

## WEBSITE render tests

T9. In `planner-web`. Crates: [architecture.md](architecture.md#decisions) A13.

| Test | Rule |
|------|------|
| Snapshots | Every template struct has `insta` snapshot tests over its fixtures [S88]. Each output is parsed with `html5ever` into a `markup5ever_rcdom` tree, and the test fails on a parse error, on a `POST`, `PUT` or `PATCH` form (method `post`, or htmx `hx-post`, `hx-put`, `hx-patch`) without exactly one `csrf_token` field, and on an `hx-delete` form that carries one ([security.md](security.md#csrf): `DELETE` is checked by the `X-CSRF-Token` header only; U, 2026-12-01), on unescaped markup from a text field, and on a date-time without the `UTC` marker of FR-PLT-008 (LA31). |
| Benchmarks | `criterion` benchmarks render each page fixture and report the median time and the output size. |
| Allocations | `dhat` in testing mode (`dhat::Alloc` as global allocator, `HeapStats`) counts the heap allocations of one render, after a first render of the same fixture [S88]. Target: at most one allocation, the output buffer, for every template on its typical fixture, as well as for the benchmarked pages (U, 2026-12-01). dhat panics when more than one `Profiler` runs at a time [S88], so the counts run in one test function. The allocation test runs with the test suite. |
| Time budgets | A per-page time budget is the median render time measured on the baseline machine, not on the CI runner. Baseline machine: the development Raspberry Pi 5 Model B Rev 1.1, aarch64, 4 × Cortex-A76 at up to 2.4 GHz, 15 GiB RAM (`free -h`), Debian GNU/Linux 12 (bookworm), kernel 6.12.115+rpt-rpi-2712, read on 2026-12-01. Results: [../benchmarks/templates-baseline.md](../benchmarks/templates-baseline.md) before optimisation and [../benchmarks/templates.md](../benchmarks/templates.md) after, each naming machine, toolchain and per-page medians. Budgets (U, 2026-12-01), the medians of [../benchmarks/templates.md](../benchmarks/templates.md) (commit `b2204ed`), measured on the baseline machine with a 1-minute load average below 1 (0.46 before, 0.80 after the run), rustc 1.100.0, criterion 0.8.2, every page at one allocation per render: Work Item list of 200 rows 194.49 µs; Work Item detail with 100 comments 86.31 µs; board of 6 columns × 50 cards 100.81 µs; Gantt of 10,000 rows 3,681.25 µs; audit page of 200 entries 119.46 µs; project list of 500 projects 46.54 µs. |
| Browser check (manual) | With the WEBSITE wired to the services, in a current browser and under the SE7 policy ([security.md](security.md#content-security-policy)): drag and drop on a board moves and reorders cards, htmx requests and their indicators work, and the browser console reports no CSP violation. The check applies unchanged to the 2026-12-03 policy and covers the Tabler assets: on pages with a checkbox, a radio button, a select, a validation state, a close button and a sortable table header, the icons of the [Tabler CSS overrides](architecture.md#tabler-css-icon-overrides) render, and none of Tabler's `data:` URLs is reported. An acceptance item of the WEBSITE wiring. (U, 2026-12-01; policy: U, 2026-12-03) |

## Integration tests

Each test runs against a fresh database set on MariaDB 11.8 with the [required settings](database-schema.md#required-server-settings) and the three accounts, set up by `planner-testkit`. A test confined to the data layer lives in its data crate; a test that crosses layers lives in `planner-server/tests` ([above](#layer-tests), LA24).

| Area | Proves |
|------|--------|
| Schema | Both DDL scripts load; each CHECK, UNIQUE and FK rejects its counter-example (the cases of [S22] become regression tests). |
| Privileges | The runtime account cannot `UPDATE` or `DELETE` `audit_log`, nor run DDL (FR-AUD-006). Provisioning creates, grants, revokes and drops a project database. |
| Rules | Every row of the [enforcement table](data-integrity-and-concurrency.md#rule-enforcement) and every problem `code` of [web-api.md](web-api.md#business-rule-codes). |
| Concurrency | Two connections race on: last owner removal (FR-ACC-014); last administrator (FR-ACC-016); second active Sprint (FR-SPR-008); reverse blocking links (FR-WI-023); close vs. child create (BR-CLS-001, FR-CLS-002); card append in one column (FR-KBN-021); role removal vs. write ([permission check](data-integrity-and-concurrency.md#permission-check-in-writes)); deactivation vs. write with the user's token. Each race ends with exactly the outcome one serial order allows. |
| Retry | A forced deadlock (1213) and a lock wait timeout (1205) are retried and succeed; four consecutive conflicts end in 503 `RETRY_EXHAUSTED` (L4). Pool exhaustion ends in 503 `POOL_EXHAUSTED` after 2 s. |
| Migrations | Initial setup of an empty `planner` creates `schema_version` (`version = 0, step = 0`) and `schema_migrations`, runs migrations 1 … expected, and records one `kind = 'migration'` row with its checksum per migration (D26). A bootstrap interrupted after each of its actions, and each bootstrap-in-progress state (only `schema_version`; only `schema_migrations`; both, with no `schema_version` row), is completed at the next start and ends at the same schema as an uninterrupted setup (D26). The checksum of a migration with a GRANT step is unchanged when the runtime account name changes (D27). A database at every past version (1 … expected − 1) migrates sequentially to the expected version and equals a freshly set-up one (`information_schema` comparison). A project database built by provisioning equals one migrated from migration 1. A run interrupted after each step resumes and ends at the same schema as an uninterrupted run (D16). A failing DML step leaves data and `step` unchanged (D20). A failure writes `migration_failed` with every field of [operations.md](operations.md#migration-log), sets `schema_migrations.status = 'failed'`, and exits non-zero (D22). A newer database, a database with tables but no `schema_version`, and a changed checksum are refused with `migration_refused`. The expected-version constants equal the last migration numbers and the catalogues have no gaps (D23). After startup, no schema query or migration statement is issued (D24). `migration_backup_assumed` precedes the first applied migration and is absent when nothing is pending (D25). A lint over the catalogues rejects a DDL step with more than one statement or a statement outside the atomic list, and a DML step containing a statement that commits implicitly. |
| Recovery | Projects left in `provisioning` and `deleting` at each step are rolled back or completed at startup. |
| Instance guard | A second server process against the same database instance refuses to start (A1). |
| Sessions | Idle and absolute timeouts; logout and deactivation delete sessions; CSRF token and `Origin` refusals. |
| OIDC | Login against Keycloak 26.8.2 [S46], with discovery and with explicit endpoints: first-login profile creation, truncation of long IdP values (FR-IDN-023), deactivated user refused, first administrator at first login and at a later login of an existing profile (FR-ACC-012). |
| Photos | Format guessing accepts PNG, JPEG and WebP only; size limit; decoder limits (an image over 8,192 pixels in either dimension refused with `IMAGE_TOO_LARGE`); first frame of animated input; centre crop; WebP output; replacement order (a crash simulated between steps leaves only unreferenced files); the sweep deletes only unreferenced files older than the delay. |
| Periodic tasks | Session purge by each timeout; photo sweep at startup and hourly. |
| Search | FR-ACC-019, FR-ACC-020: case and accent insensitivity (the [S58] cases, including `Straße` not found by `strasse`), order by name to display with ties by id, `more` with 21 matches, escaping of `%`, `_` and `!`, minimum length, 20-result cap, deactivated users absent, `member` refused. |
| Pre-login cookie | Tampered and expired cookies refused. A reused cookie refused with 400 `AUTH_LOGIN_INVALID` before the provider is called, also with a new code and 1 s before its expiry; a callback refused for its `error` parameter consumes nothing; another cookie still completes. A cookie sealed with the previous key accepted during rotation. |
| Board pages | Cursor pages follow card order; `BOARD_CURSOR_STALE` after the cursor card leaves the column. |

## End-to-end CLI tests

The tests live in `planner-cli/tests` and depend on no server crate other than `planner-testkit` (LA24). They start the already-built `planner-server` binary against a test database set up by `planner-testkit`, and run the CLI binary against it; tokens are inserted directly in the test database through `planner-testkit` (token issue is WEBSITE-only, FR-AUTH-017). The server binary is built before the tests run: the test job runs `cargo build -p planner-server` and then `cargo test -p planner-cli`, passing the server binary's path in the environment variable `PLANNER_E2E_SERVER_BIN`; a test fails when the variable is absent. Cargo's `CARGO_BIN_EXE_<name>` is not used: the documentation does not say that it covers a binary of another package, and artifact dependencies (`-Z bindeps`), which would, are unstable and nightly-only [S64]. Cases: every command of the [command map](cli.md#command-map) once; `planner schema` matches the parser; each exit code class; JSON on stdout and stderr only; device mismatch refused (FR-AUTH-010); `PLANNER_TOKEN` override; exit code 8 for an unreadable configuration and for a configuration file readable by others (mode bits on Linux and macOS, DACL on Windows). The test server listens on loopback and the CLI connects over `http://127.0.0.1`, which both sides accept for loopback ([cli.md](cli.md#configuration-and-credentials), [security.md](security.md#cli-tokens)); a non-loopback `http` URL is refused. The suite runs on Linux only (T8).

On Linux, macOS and Windows, CI builds the CLI and runs the CLI tests that need no server or database (T8, FR-CLI-007): the configuration file and its permissions (mode bits on Linux and macOS, DACL on Windows), output streams, exit codes for local failures, `planner schema`, and the device id.

## Performance test

Verifies NFR-PERF-003 under the conditions of NFR-PERF-001, NFR-PERF-002 and NFR-PERF-005.

| Parameter | Value | Source |
|-----------|-------|--------|
| Data | 500 projects, each with 10,000 Work Items, 100,000 comments and 500,000 project audit entries; 500 user profiles; loaded by the seeder (T11) | NFR-PERF-001, NFR-PERF-005 |
| Concurrency | ≥ 100 distinct users active at the same time | NFR-PERF-001 |
| Load | ≥ 200 requests per second sustained, all clients | NFR-PERF-002 |
| Mix | Simple operations (NFR-PERF-004, including Sprint activation and close and Release release) across projects, plus list operations, which count towards the load but have no latency target | NFR-PERF-002, NFR-PERF-004 |
| Measure | p95 of the request-log latency of simple operations < 200 ms, measured at the server ([operations.md](operations.md#observability)) | NFR-PERF-003 |
| Virtual users | Each k6 virtual user `n` uses the token of user `n` and writes only to that user's projects (T11). With at most `G` virtual users, no two share a project. | U (2026-12-02) |
| Rate limit | All k6 traffic comes from one client address, so the run sets `PLANNER_RATE_IP_RPS` above the test rate (for example 1000); otherwise k6 receives 429 from the General bucket ([security.md](security.md#rate-limiting)). The production default is unchanged. | U (2026-12-02) |
| Pass criterion | k6 threshold `http_req_duration{kind:simple}: ['p(95)<200']` on requests tagged `kind: simple` [S57]. k6 observes latency at the client, which includes what the server measures, so passing it implies the server-side target; the request log confirms the server-side value. | T6 |
| Also recorded | Pool saturation, statement-cache misses, table-cache misses, L4 retries | DA5, DA6, [required settings](database-schema.md#required-server-settings) |

The topology is the production one: one server instance (A1) behind a reverse proxy.
