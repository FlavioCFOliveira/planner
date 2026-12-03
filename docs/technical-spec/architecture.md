---
title: Architecture
status: draft
last-reviewed: 2026-12-03
related: [README.md, layered-architecture.md, database-schema.md, data-integrity-and-concurrency.md, security.md, web-api.md, cli.md, operations.md, ../functional-spec/overview.md]
---

# Architecture

## Overview

planner is one Rust server process and one Rust CLI (NFR-ARCH-001, NFR-ARCH-002). The server exposes the WEB API and the WEBSITE (FR-PLT-001…004) and persists to one MariaDB instance (NFR-ARCH-004). Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

```mermaid
flowchart LR
    agent[AI agent] --> cli[planner CLI]
    browser[Browser] -->|HTTPS| proxy[Reverse proxy, TLS]
    cli -->|HTTPS, /api/v1| proxy
    proxy -->|HTTP, internal| server[planner server]
    server --> db[(MariaDB: planner + planner_*)]
    server --> photos[(Photo directory)]
    server -->|OIDC| idp[Identity Provider]
    browser -->|login redirect| idp
```

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| A1 | Exactly one server instance runs against a database instance. Running several is not supported. | Removes cross-instance coordination from crash recovery, migrations and rate limiting. NFR-PERF-002 (200 req/s) is within one process's reach; the performance test confirms it ([testing.md](testing.md#performance-test)). | U |
| A2 | Web framework: axum 0.8.9 on tokio 1.54.1 [S28, S30]. | axum works with tokio and hyper and uses `tower::Service` as middleware, so request id, timeouts and rate limiting are layers, not framework features [S30]. | U |
| A3 | Database access: sqlx 0.9.1, MySQL driver, explicit SQL [S28, S29]: written by hand, or rendered at build time from hand-written templates ([Code generation](#code-generation), CG6). No ORM. | sqlx lists MariaDB as supported [S29]. Explicit SQL keeps the locking reads of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md) explicit. sqlx is used only by the MariaDB data-layer crate, and by the test-only crate `planner-testkit` for test database setup ([layered-architecture.md](layered-architecture.md#dependency-rules), LA24, LA25). | U |
| A4 | WEBSITE: server-side HTML with askama 0.16.1 templates and htmx 4.0.2; Kanban drag and drop with vendored SortableJS 1.15.7; Gantt chart rendered by the server as SVG [S28, S31, S34, S35]. | askama compiles templates into the binary at build time [S31], so template errors fail the build. No JavaScript build toolchain is needed. htmx 4.0.2 is the newest release; npm still marks 2.0.11 `latest` until 2027 [S34]. | U |
| A5 | Static assets (htmx, SortableJS, Tabler CSS and JavaScript, the Tabler Icons sprite and SVG files, own CSS and JavaScript) are vendored files embedded in the server binary and served by it. No asset, font included, is loaded from another origin. | One artefact to deploy ([operations.md](operations.md#packaging)); no CDN dependency; the CSP admits only `'self'` ([security.md](security.md#content-security-policy) SE7). | U (Tabler: U, 2026-12-03) |
| A6 | The WEBSITE calls the business layer in-process, through the same service interfaces as the WEB API. It is not a client of `/api/v1`. | `/api/v1` is token-authenticated ([web-api.md](web-api.md#authentication)); WEBSITE requests are session-authenticated ([security.md](security.md#website-sessions)). Both reach the same services, so every rule is enforced once ([layered-architecture.md](layered-architecture.md#presentation-layer)). | B |
| A9 | The server is organised in three layers, data, business and presentation, with an absolute ban on crossing responsibilities. | [layered-architecture.md](layered-architecture.md) (LA1…LA33). | U (2026-11-24) |
| A7 | The CLI is a separate Rust binary using clap 4.6.9 [S28, S32]. | [cli.md](cli.md). | B |
| A8 | Libraries [S28]: `time` 0.3.55 for dates and date-times; `openidconnect` 4.1.0 for OIDC; `reqwest` 0.13.5 with `rustls` for the CLI's HTTP and the server's IdP calls; `image` 0.25.10 for photos; `governor` 0.10.4 for rate limiting. | sqlx maps `time::Date` to `DATE` and `time::PrimitiveDateTime` to `DATETIME` [S29], matching D6. Choices per library: [security.md](security.md), [cli.md](cli.md), [below](#user-photo-storage). | U |
| A10 | Loss of the instance guard is detected inside the future returned by `IInstanceGuard::lost`, which the Maintenance unit awaits: it runs `DO 1` [S68] on the guard connection every 5 s and completes when that connection fails. The data layer spawns no task. An error on that connection means the lock is lost: the future completes with the error, and the Maintenance unit stops the server (it stops accepting requests and exits). | The `GET_LOCK` lock is released when its connection terminates [S25], so a failed connection means a second instance could start. | U (2026-11-30) |
| A11 | Language and toolchain: Rust, edition 2024. Minimum supported Rust version (MSRV) of every workspace crate: 1.100, declared once as `rust-version = "1.100"` in `[workspace.package]` of the root `Cargo.toml` and inherited by each crate with `rust-version.workspace = true` [S69]. The development, CI and OCI build toolchain is pinned to 1.100.0: `rust-toolchain.toml` `channel = "1.100.0"` and the `Dockerfile` builder image `rust:1.100.0-slim-trixie` [S71]. | Cargo refuses to build a package on an older toolchain unless `--ignore-rust-version` is given [S69]. Clippy's `msrv` defaults to `rust-version`, so lints do not suggest APIs newer than 1.100 [S70]. Pinning the toolchain to the MSRV makes every build compile with the declared minimum. | U (2026-11-30) |
| A12 | Part of the data-layer and business-layer code is generated at build time with `tpl` from committed schema dumps. | [Code generation](#code-generation) (CG1…CG9). | U (2026-11-30) |
| A13 | WEBSITE build and test crates of `planner-web` [S28]. Build-dependencies: `brotli` 9.1.3 and `flate2` 1.1.11, which precompress the embedded assets (A5) at build time. Dev-dependencies: `insta` 1.49.0 (snapshots), `html5ever` 0.40.1 with `markup5ever_rcdom` 0.40.1+unofficial (HTML parsing in tests), `criterion` 0.8.2 (benchmarks), `dhat` 0.3.3 (allocation counting), `tower` 0.5.3 with feature `util` (`ServiceExt::oneshot` in handler tests) [S88]. `planner-web` also uses, at the workspace pins of the root `Cargo.toml`, `sha2` as a build-dependency (asset hashing) and `sha2`, `time`, `flate2` and `brotli` as dev-dependencies, the last two for the decode checks of the asset tests (U, 2026-12-01). Normal dependencies of `planner-web` at the workspace pins (U, 2026-12-02): `axum-extra` 0.12.6 with features `cookie` and `cookie-private` (the pre-login cookie jar, [security.md](security.md#pre-login-cookie)); `axum` 0.8.9 with feature `multipart` (the `multipart/form-data` photo routes, [web-api.md](web-api.md#website-routes)); `tokio` 1.54.1 with feature `time` (the P5 request timer, [layered-architecture.md](layered-architecture.md#http-protocol-mechanisms)); `http-body` 1, a new workspace entry `http-body = "1"`, fixed by `Cargo.lock` at 1.1.0 (the P5 body limit); `time` 0.3.55 (cookie `Max-Age`, P8) [S99]. Rejected: `scraper` 0.29.0, whose dependencies `selectors` 0.41 and `cssparser` 0.38 are `MPL-2.0`, a licence absent from the `deny.toml` allow list [S28]. | Every licence in the dependency graph of these crates is allowed by `deny.toml` [S100], and `dhat::Alloc` as global allocator compiles under the workspace lint `unsafe_code = "deny"` [S84]. `markup5ever_rcdom` describes itself as an unsupported DOM for tests [S88]; it is used only in tests. Uses: [testing.md](testing.md#website-render-tests) T9. | U (2026-12-01; normal dependencies: U, 2026-12-02) |
| A14 | Advisory RUSTSEC-2023-0071 (`rsa`, Marvin Attack: non-constant-time implementation leaks information about the private key through timing observable over the network; patched in `rsa` ≥ 0.10.0) [S93] is accepted: `rsa` 0.9.10 is required by `openidconnect` 4.1.0 (`rsa` ^0.9.2), the latest `openidconnect` release on 2026-12-02 [S93]. `deny.toml` `[advisories] ignore` carries `{ id = "RUSTSEC-2023-0071", reason = "planner only verifies ID Token signatures with public keys; no RSA private-key operation" }`, a form cargo-deny 0.22.0 documents [S94]. Reviewed when an `openidconnect` release accepts a patched `rsa`. | The advisory concerns leakage of private-key information [S93]; planner holds no RSA private key and uses RSA only to verify the provider's ID Token signatures with its public keys (SE1). | U (2026-12-02) |
| A15 | WEBSITE presentation: Tabler, `@tabler/core` 1.8.0 [S104], with the highest fidelity to the upstream examples ([below](#website-presentation)). Vendored files: `dist/css/tabler.min.css` and `dist/js/tabler.min.js`. The JavaScript bundle contains Tabler's modified copy of Bootstrap's JavaScript, declaring version 5.3.8, and Popper; Bootstrap and Popper are not vendored separately [S104]. Icons: `@tabler/icons-sprite` 3.55.0, file `dist/tabler-sprite.svg` [S106], for icons in templates; `@tabler/icons` 3.55.0, individual SVG files, for the overrides of Tabler's `data:` icons ([below](#tabler-css-icon-overrides)) [S113]. Font: Tabler's default system font stack; no web font is served [S104]. `planner.css` holds only project-specific rules on top of Tabler. | The user's choice of UI kit, with the upstream examples as the reference for every page; 1.8.0 and 3.55.0 are the latest releases on 2026-12-03 [S104, S106]. Vendored as published, so an upgrade replaces files without local patches. Icons as a sprite: one file, referenced by its content-hashed URL (A13). Rejected: `@tabler/icons-webfont` 3.55.0, whose CSS loads 49 font files by relative `./fonts/…` URL [S106], which the flat content-hashed asset names do not serve without rewriting the vendored CSS; self-hosted Inter 4.1 (`OFL-1.1` permits redistribution [S107]), because Tabler 1.8.0 loads no web font by default and its preview loads none [S104]. | U (2026-12-03) |
| A16 | The WEBSITE renders in Tabler's dark colour mode only: every full-page template (`layout.html`, `login.html`, `error.html`) opens with `<html lang="en" data-bs-theme="dark">`. No theme toggle; `tabler-theme.js` is not served. | `data-bs-theme="dark"` on `<html>` forces dark mode with no script [S105]; Tabler resolves its colours through `light-dark()` under `color-scheme: dark` [S104]. `tabler-theme.js` would let a URL parameter or a stored choice replace the server-rendered attribute [S105]. Printing uses Tabler's light scheme (`@media print`) [S104]. | U (2026-12-03) |

## Components

Components and their layers. Responsibilities, interfaces and crates in [layered-architecture.md](layered-architecture.md).

| Component | Layer | Crate | Responsibility |
|-----------|-------|-------|----------------|
| Domain | business | `planner-domain` | Types and invariants of [domain-model.md](domain-model.md). No I/O. Constructed from input only by the business layer (LA21). |
| Repositories | data | `planner-data` (interfaces), `planner-data-mariadb` (MariaDB) | CRUD, paginated lists, existence checks and locking reads per table, over the pool ([below](#database-access)), each validating its input against the schema (LA19); provisioning, migration and instance-guard DDL. |
| Photo store | data | `planner-data` (`IPhotoStore`), `planner-data-fs` | Photo files in the photo directory ([below](#user-photo-storage)). |
| Services | business | `planner-business-contracts` (interfaces), `planner-business` | One unit per functional area. Validates input, opens the transaction, runs the [permission check](data-integrity-and-concurrency.md#permission-check-in-writes), takes the locks, enforces the rules, retries (L4), writes the audit entries (L5); photo processing; IdP calls through `IIdentityProvider`; startup, recovery and periodic tasks. |
| WEB API | presentation | `planner-web`, `planner-api-types` | axum routes under `/api/v1`: JSON in and out, token extraction, mapping to problem details ([web-api.md](web-api.md)). |
| WEBSITE | presentation | `planner-web` | axum routes rendering askama templates; htmx fragments; session cookie, CSRF transport checks, OIDC redirects ([security.md](security.md)). |
| Server binary | presentation | `planner-server` | Configuration, the dependency-injection container that wires the layers (LA20), startup and scheduling calls to the business layer, listener. |

## WEBSITE presentation

A15, A16. (U, 2026-12-03, unless marked.)

| Aspect | Rule |
|--------|------|
| Reference | The Tabler documentation examples [S105] and the preview pages of `tabler/tabler` at tag `@tabler/core@1.8.0` [S104]. A template copies the reference markup of the component it renders (page layout `page` / `page-wrapper` / `page-body`, navigation, cards, tables, forms, badges, avatars, empty states, dropdowns): element structure, classes, `data-bs-*` attributes, and inline `style` attributes within SE7's rule on their values ([security.md](security.md#content-security-policy)). |
| Deviations | Only those SE7 and W7 require: no inline `<script>`, no `<style>` element, no event-handler attribute, no URL of another origin; htmx attributes, routes and texts are planner's ([security.md](security.md#content-security-policy), [web-api.md](web-api.md#website-routes)). |
| Assets | Vendored under `crates/planner-web/assets/vendor/` with their licence files and `SHA256SUMS` entries, as the existing vendored libraries (A5, A13). The layout loads `tabler.min.css` before `planner.css`, and `tabler.min.js` with the other scripts. |
| Icons | `<svg class="icon" aria-hidden="true"><use xlink:href="{sprite URL}#tabler-{name}"/></svg>`, the sprite URL being the content-hashed URL of `tabler-sprite.svg` [S106]. |
| Browser floor | Tabler's: Chrome and Edge 123, Firefox 128, Safari 17.5 [S104]. |

### Tabler CSS icon overrides

TOQ-043, resolved by U on 2026-12-03. SE7 admits no `data:` URL ([security.md](security.md#content-security-policy)), and `tabler.min.css` 1.8.0 has 32 declarations with a `data:image/svg+xml` URL [S104]. `planner.css`, loaded after `tabler.min.css`, repeats each declaration's selector, in the same at-rule context, and sets the same property to a self-hosted SVG file from `@tabler/icons` 3.55.0 [S113]. The same selector loaded later wins the cascade.

| Rule | Detail |
|------|--------|
| Files | Under `crates/planner-web/assets/vendor/tabler-icons/` with the package's `LICENSE` (MIT) and `SHA256SUMS` entries. The URL name is flat ([A13](#decisions)), so each file name is unique: `ti-<icon>.svg` for a file as published, `ti-<icon>-<colour>.svg` for a colour copy. |
| Colour, `mask` consumers | Tabler paints these with `background-color` through a mask, and an image used as a mask contributes only its alpha values [S114]. The file is used as published (`currentColor`). |
| Colour, `background-image` consumers | The icon is drawn as an image whose colour is baked in by Tabler. A colour copy is the published file with `currentColor` on the root `<svg>` (`stroke` for outline icons, `fill` for filled ones) replaced by Tabler's colour value, verbatim. Whether `currentColor` in an SVG used as a CSS image takes the page's colour is not confirmed in the official documentation, so it is not relied on. |
| URLs in `planner.css` | `planner.css` names each file by its path below `assets/` (`url("vendor/tabler-icons/ti-check.svg")`). `build.rs` replaces each such `url()` naming an embedded asset with `/static/<URL name>` before hashing the CSS, and fails the build on a `url()` path naming no embedded asset. |
| CSP | The files are same-origin. Every fetch directive falls back to `default-src 'self'` [S108 §6.8.3], so the files load whichever directive governs a `mask-image` fetch (not named in the Fetch destination table [S109]); a mask image is fetched in CORS "Anonymous" mode [S114], which a same-origin URL satisfies. Browser behaviour is confirmed by the T9 browser check ([testing.md](testing.md#website-render-tests)), not by a local test: no browser is available on the host. |
| Upgrade duty | At every `@tabler/core` upgrade, list the `url("data:` declarations of the new `tabler.min.css` and compare them with the table below: add, change or remove overrides to match, then run the T9 browser check. At every `@tabler/icons` upgrade, regenerate the colour copies. |

Mapping. **M** = consumed through `mask` or `mask-image`; **B** = `background-image`. Colours are Tabler's, verbatim [S104].

| # | Selector (Tabler 1.8.0) | Property | Use | Tabler Icon | File |
|---|-------------------------|----------|-----|-------------|------|
| 1 | `.form-select` | `--tblr-control-select-bg` | B | `chevron-down` | `ti-chevron-down-select-light.svg`, `oklch(71.55% 0 0deg)` |
| 2 | `.form-select` | `--tblr-control-select-bg-dark` | B | `chevron-down` | `ti-chevron-down-select-dark.svg`, `oklch(92.19% 0 0deg)` |
| 3 | `.form-check-input[type=checkbox]` | `--tblr-form-check-icon` | M | `check` | `ti-check.svg` |
| 4 | `.form-check-input[type=radio]` | `--tblr-form-check-icon` | M | `point` (filled) | `ti-point.svg` |
| 5 | `.form-check-input[type=checkbox]:indeterminate` | `--tblr-form-check-icon` | M | `minus` | `ti-minus.svg` |
| 6–7 | `.was-validated .form-control:valid, .form-control.is-valid`; `form[data-bs-validate=valid] .form-control:is(:user-valid)` | `background-image` | B | `check` | `ti-check-valid.svg`, `#008424` |
| 8–9 | `.form-select` valid states (`.was-validated …:valid`, `.is-valid`; `form[data-bs-validate=valid] …:is(:user-valid)`), each with its `:not([multiple])` qualifiers | `--tblr-form-select-bg-icon` | B | `check` | `ti-check-valid.svg` |
| 10–11 | `.was-validated .form-control:invalid, .form-control.is-invalid`; `form[data-bs-validate] .form-control:is(:user-invalid)` | `background-image` | B | `x` | `ti-x-invalid.svg`, `#d33637` |
| 12–13 | `.form-select` invalid states, as 8–9 | `--tblr-form-select-bg-icon` | B | `x` | `ti-x-invalid.svg` |
| 14 | `.navbar` | `--tblr-navbar-toggler-icon-bg` | M | `menu-2` | `ti-menu-2.svg` |
| 15 | `.carousel-control-prev-icon` | `mask-image` | M | `chevron-left` | `ti-chevron-left.svg` |
| 16 | `.carousel-control-next-icon` | `mask-image` | M | `chevron-right` | `ti-chevron-right.svg` |
| 17 | `[data-vc-arrow]::before` | `mask-image` | M | `chevron-down` | `ti-chevron-down.svg` |
| 18 | `.btn-close` | `--tblr-btn-close-bg` | M | `x` | `ti-x.svg` |
| 19 | `.file-icon` | `--tblr-file-icon-outline` | M | `file` | `ti-file.svg`. Tabler's outline is 30 × 40 and stretched to the box (`preserveAspectRatio='none'`, `100% 100%`); the 24 × 24 icon is stretched the same way. |
| 20 | `.form-colorinput-color::before` | `background-image` | B | `check` | `ti-check-white.svg`, `#fff` |
| 21 | `.form-colorinput-light .form-colorinput-color::before` | `background-image` | B | `check` | `ti-check-dark.svg`, `oklch(20.46% 0 0deg)` |
| 22 | `.form-imagecheck-input:checked ~ .form-imagecheck-figure::before` | `background-image` | B | `check` | `ti-check-white.svg` |
| 23 | `.form-imagecheck-input[type=radio]:checked ~ .form-imagecheck-figure::before` | `background-image` | B | `point` (filled) | `ti-point-white.svg`, `#fff` |
| 24 | `.form-selectgroup-input[type=checkbox]:checked + .form-selectgroup-label .form-selectgroup-check` | `background-image` | B | `check` | `ti-check-white.svg` |
| 25 | `.form-selectgroup-input[type=radio]:checked + .form-selectgroup-label .form-selectgroup-check` | `background-image` | B | `point` (filled) | `ti-point-white.svg` |
| 26 | `.number-input > .btn[data-bs-number-input-action=decrement], .number-input > .btn[data-tblr-number-input-action=decrement]` | `--tblr-number-input-icon` | M | `minus` | `ti-minus.svg` |
| 27 | `.number-input > .btn[data-bs-number-input-action=increment], .number-input > .btn[data-tblr-number-input-action=increment]` | `--tblr-number-input-icon` | M | `plus` | `ti-plus.svg` |
| 28 | `.was-validated .combobox-native:valid + .combobox-toggle` | `--tblr-form-select-bg-icon` | B | `check` | `ti-check-valid.svg` |
| 29 | `.was-validated .combobox-native:invalid + .combobox-toggle` | `--tblr-form-select-bg-icon` | B | `x` | `ti-x-invalid.svg` |
| 30 | `.table-sort::after` | `mask-image` | M | `selector` | `ti-selector.svg` |
| 31 | `.table-sort.asc::after` | `mask-image` | M | `chevron-up` | `ti-chevron-up.svg` |
| 32 | `.table-sort.desc::after` | `mask-image` | M | `chevron-down` | `ti-chevron-down.svg` |

Tabler's icons use a 16 × 16, 20 × 20 or 30 × 30 grid, some with a 1 px or 3 px stroke; Tabler Icons use a 24 × 24 grid with a 2 px stroke [S113]. The shapes match; the stroke weight differs.

## Database access

| Rule | Content | Rationale | By |
|------|---------|-----------|----|
| DA1 | One sqlx pool, runtime account ([database-schema.md](database-schema.md#privileges)). Migration uses its own connection, open from startup step 3 to step 6 ([below](#startup-sequence)). Provisioning uses one short-lived connection per provisioning operation (create, revoke grants, drop): each operation opens its own and closes it before returning; the operations are serialised, so at most one provisioning connection is open at a time (U, 2026-12-02). | One pool serves both kinds of database, so a transaction can span `planner` and `planner_<project>`. | U |
| DA2 | Every query uses fully qualified names: `` `planner`.`users` ``, `` `planner_<project>`.`work_items` ``. No connection issues `USE`. | A pooled connection carries no per-project state. The `<project>` part is a validated `ProjectName` (`^[a-z][a-z0-9_]{0,49}$`), so it is safe inside backquotes. | U |
| DA3 | Compile-time checked queries (`query!` family with cached data in `.sqlx`, checked in CI with `cargo sqlx prepare --check`) for central-database SQL. Project-database SQL uses the runtime-checked `query` functions. The schema-setup builds leave the central SQL out (CG5). | `query!` accepts only a string literal [S29]; project SQL contains the database name chosen at runtime. Integration tests cover the project SQL ([testing.md](testing.md)). | U ("where feasible"), split: B |
| DA4 | Every connection runs with `time_zone = '+00:00'`. | NFR-DATA-001, [database-schema.md](database-schema.md#decisions) D6. This is the sqlx default (`timezone` = `Some("+00:00")`) [S29]; the server MUST NOT override it. | B |
| DA5 | Pool maximum: 32 connections, configurable ([operations.md](operations.md#configuration)). | Little's law: busy connections = arrival rate × mean hold time. At 200 req/s (NFR-PERF-002) and a conservative 50 ms mean hold time, about 10 are busy; simple operations (NFR-PERF-004) hold a connection for one short transaction (L6). 32 gives ≈ 3× headroom for bursts, lock waits and list operations, and stays below the MariaDB default `max_connections` of 151 [S11]. The performance test validates it. | B |
| DA6 | Prepared-statement cache: sqlx default, 100 statements per connection, LRU [S29]. | 32 × 100 = 3,200 server-side statements, below the default `max_prepared_stmt_count` of 16,382 [S11]. Project SQL differs per database name, so the cache holds the statements of recently used projects; a miss costs one extra prepare round trip. The performance test measures the effect. | B |
| DA7 | Pool acquire timeout: 2 s. A request that gets no connection within it fails with 503 `POOL_EXHAUSTED` ([web-api.md](web-api.md#status-mapping)). | Bounds the wait under overload instead of queueing past NFR-PERF-003. | U |
| DA8 | Each new connection runs `SET SESSION innodb_lock_wait_timeout = 5` (an sqlx `after_connect` action [S29]). | [database-schema.md](database-schema.md#required-server-settings); 1205 is retried under L4. | U |
| DA9 | TLS to MariaDB: `PLANNER_DB_SSL_MODE`, one of sqlx's `disabled`, `preferred`, `required`, `verify_ca`, `verify_identity` [S29]; default `disabled`. | User's choice for a local or private database network. With `disabled`, credentials and data cross the network in plaintext; when the database is not on the same host or a private network, operators SHOULD set `required`, or `verify_identity` with `PLANNER_DB_SSL_CA`. | U |

## Code generation

A12. Decisions taken by the user on 2026-11-30 (**U**).

| # | Decision | Rationale |
|---|----------|-----------|
| CG1 | Tool: `tpl` **v0.1.3** (<https://github.com/FlavioCFOliveira/tpl>, MIT), a CLI that reads the structure of a MariaDB database (read-only session, `SELECT` only, against `INFORMATION_SCHEMA`) and renders MiniJinja templates [S76, S77]. Installed from the release asset `tpl-v0.1.3-<target>.tar.gz` (targets `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`, `aarch64-apple-darwin`) [S76]. CI (`ci.yml`) and the `Dockerfile` builder download the pinned version and verify the archive against SHA-256 hashes pinned in those files, never against the release's `SHA256SUMS`; changing the version means updating the pinned hashes. Developers install the same version ([CONTRIBUTING.md](../../CONTRIBUTING.md)). | One version everywhere renders the same code. The archives and `SHA256SUMS` are not signed [S76], so a hash read from the release proves only that the archive matches that file; a hash pinned in the repository also detects an archive replaced after pinning. |
| CG2 | Project folder `.tpl/` at the repository root, created by `tpl init` [S77]. Versioned: `.tpl/templates/`, `.tpl/context/` and `.tpl/.gitignore`. Never versioned: `.tpl/.cfg` (per-machine database entries, written at mode 0600 [S77]) and `.tpl/.cache/`, both excluded by `.tpl/.gitignore`. | Generation reads neither: `tpl render --context` uses no database entry and no cache [S77], and renders in a project that has no `.cfg` [S79]. |
| CG3 | Schema source. The migration catalogues remain the source of truth of the schema ([database-schema.md](database-schema.md#catalogue)). A make target creates, on a MariaDB server, the central database `planner` by running the operator script (D3 `CREATE DATABASE` statement, [operations.md](operations.md#deployment) step 2) and sets it up through `ISchemaMigrator`, creates one reference project database through `IProjectProvisioner`, and runs `tpl schema dump --direct --no-cache` on each; it writes the output to `.tpl/context/central.json` and `.tpl/context/project.json`, which are committed. The `.tpl/.cfg` entries are named `central` and `project`; the reference project database is `planner_reference`. Templates MUST NOT use `database.name` of `project.json`. | `--direct` reads the database just built rather than a cached copy, and `--no-cache` writes nothing to `.tpl/.cache/` [S77]. Project SQL takes the database name at runtime (DA2). |
| CG4 | Dump check. CI runs the CG3 make target against a fresh MariaDB into a temporary directory and compares each dump with its committed copy as JSON values, after removing `data.database.server`. A difference fails the job. | `server` (`version`, `series`, `standing`) describes the server release, not the schema [S78]; observed value `11.8.9-MariaDB-ubu2404` [S79]. No other field is volatile: tpl does not carry table counters, sizes, timestamps or index cardinality [S78]; two dumps of one database are byte-identical [S79]; `now` is a render variable, not part of the dump [S77, S78]. Database and table collations are fixed by the D3 `CREATE DATABASE` statement of the operator script and of the provisioner; no MariaDB service pre-creates `planner` (O12). The schema has no trigger, view or routine, so their server-dependent fields (`definer`, `sql_mode`, `collation_connection` [S78]) do not occur. |
| CG5 | Generation at build time. The `build.rs` of `planner-data-mariadb` and of `planner-business` runs `tpl --tpl-dir <workspace>/.tpl render <template> --context <dump>` (with `--table <name>` for a per-table template) and writes the output under `OUT_DIR`; the crate includes it with `include!`. Nothing generated is committed. `build.rs` emits `cargo::rerun-if-changed` for `.tpl/templates` and `.tpl/context`. Before rendering, it runs `tpl version` and fails the build unless the output is exactly `tpl 0.1.3`; when `tpl` cannot be run, or prints another version, the message names the required version `tpl 0.1.3`, what was found, and [CONTRIBUTING.md](../../CONTRIBUTING.md). A failed render fails the build with tpl's error. With `PLANNER_NO_CENTRAL_SQL=1`, `build.rs` sets the cfg `planner_no_central_sql`, which leaves out only the central repositories and their SQL; only the schema-setup targets `make sqlx-schema` and `make tpl-context` build with it, and every other build includes them, compile-time checked (DA3). | Build scripts write only under `OUT_DIR`; a directory given to `rerun-if-changed` is scanned whole; a build script that exits non-zero halts the build and its output is shown [S80]. `tpl version` prints `tpl <version>`; `render` exits 65 or 66 on a template or input error [S77]. Building the central schema needs `planner-data-mariadb` to compile, while its central `query!` SQL needs that schema: the variable breaks the cycle (U, 2026-11-30). |
| CG6 | Data-layer scope (`planner-data-mariadb`), generated per table: the LA19 validation rules ([layered-architecture.md](layered-architecture.md#data-validation)): presence and non-empty text, nullability, numeric range of the type, `ENUM` membership from `values`, length in the column's unit (`VARCHAR`/`CHAR` from `length`, in characters; `TEXT` 65,535 and `MEDIUMTEXT` 16,777,215 bytes, from `data_type` [S73]), row `CHECK`s (CG9); the private row structs (LA8) and the binding of parameters and columns; the SQL of the capability operations the table's Caps allow ([repository catalogue](layered-architecture.md#repository-catalogue)): `get`, `exists`, keyset `list`, `get_locked`, `list_locked`, `create`, `update` of the mutable columns (R6), `delete`; the constraint catalogue (names of the `PRIMARY`, `UNIQUE`, `FOREIGN KEY` and `CHECK` constraints of each table) used by the error mapping. Hand-written: specific methods (R4) and the row-to-domain mapping that needs domain logic. | The rules follow the schema by construction. tpl defines `length` as the character maximum length [S78] but reports 65,535 for a `utf8mb4` `TEXT` column [S79], so byte limits come from `data_type`. Caps, mutable columns and `Filter` conditions (R2) are not in the dump; they come from CG8. |
| CG7 | Business-layer scope (`planner-business`), generated per table and entity: the mapping from `DataError` constraint names, including `PRIMARY` per table, to the codes and requirements of [web-api.md](web-api.md#business-rule-codes), with the LA22 cases mapped to `INTERNAL`; per table, the plumbing that wraps the repository operations: it runs them through the transaction runner, tags each with its table, and maps their `DataError` with the constraint → code mapping above ([layered-architecture.md](layered-architecture.md#internal-components)). Business rules are hand-written, and the units call the permission check and the audit writer by hand. The generated code holds no mapping from a table to an audit entity, and the audit entries are hand-written in each business unit, because the mapping is not one-to-one: link-table changes are audited as `modify` `workitem` and `project_settings` changes as `modify` `project` ([database-schema.md](database-schema.md)). (U, 2026-12-02) | The constraint names come from the dumps; their codes are not derivable from the schema and come from CG8. |
| CG8 | Template inputs absent from the dumps are declared in one committed template, `.tpl/templates/_model.jinja`, as MiniJinja literals, and imported by the other templates with `{% import %}` [S79]: per table, its Caps and repository, its mutable columns (R6), its `Filter` conditions (R2); per constraint, the code and requirement of [web-api.md](web-api.md#business-rule-codes). | tpl 0.1.3 reads one `--context` document, `--set` gives strings only, and no documented template filter parses JSON [S77]. One input, versioned with the templates; `build.rs` parses nothing. |
| CG9 | Row `CHECK` rules: the template generates the check for the clause shapes `IN (0,1)`, `<> ''` and `IS NULL OR … <> ''`; for any other clause it generates a call to a hand-written check named after the constraint, so a missing one does not compile. | The dump gives a `CHECK` only as SQL text normalised by the server [S78, S79]; a template cannot translate other expressions, such as PCRE2 `REGEXP` patterns (D13, D28), into Rust. |

## Startup sequence

The steps are run by the business layer's Maintenance unit, which `planner-server` calls before starting the listener; the database-specific steps go through the data-layer interfaces `IInstanceGuard`, `ISchemaMigrator` and `IProjectProvisioner` ([layered-architecture.md](layered-architecture.md#other-data-layer-interfaces)). The server accepts no request until every step succeeds. A failing step ends the process with a non-zero exit code; the process supervisor restarts it, and the next start resumes (D16, recovery idempotence).

1. Read and validate the configuration ([operations.md](operations.md#configuration)).
2. **Instance guard.** Open a dedicated runtime-account connection, outside the pool, and run `SELECT GET_LOCK('planner.instance', 1)`; no privilege is needed [S48]. Result 1: continue, and keep this connection open for the process lifetime. Result 0 (timed out) or NULL: exit with an error naming a second instance. `GET_LOCK` names are server-wide and the lock is released when the connection terminates, normally or not [S25]. Loss of the lock while running is detected and handled by A10. (Guard and its behaviour: B, under the user's delegation; loss detection: A10.)
3. Open the migration connection, after the instance guard of step 2 (U, 2026-12-02): `ISchemaMigrator` opens it at its first operation, not at construction ([layered-architecture.md](layered-architecture.md#decisions) LA25). If `planner` is empty, create `schema_version` and `schema_migrations` and run migrations 1 … expected (D26); otherwise migrate it sequentially to the binary's version. Both include the runtime grants on new tables ([database-schema.md](database-schema.md#schema-versioning), D16, D19…D22).
4. Open the pool. Recover projects left in `provisioning` or `deleting` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion)). Recovery runs after step 3 because its code reads `projects` at the current schema, and before step 5 so that no half-created or half-dropped database is migrated.
5. Migrate every project database sequentially to the binary's version, ascending `projects.id`. The first failure stops the startup (D22).
6. Check that every database is at the binary's expected version (D23), reading `schema_version` through `ISchemaMigrator` (its only reader, [layered-architecture.md](layered-architecture.md#decisions) LA6), on the migration connection. This is the only schema check of the process lifetime (D24). Then close the migration connection (`ISchemaMigrator::close`), also when the check fails. A close the server does not acknowledge is logged at WARN (`target = "planner::migration"`) and startup continues: the connection is released all the same. (U, 2026-12-02)
7. Run the [periodic tasks](#periodic-tasks) once.
8. Start the listener and report ready ([operations.md](operations.md#observability)).

Rationale for the guard (A1): single-instance operation is an assumption that a deployment error can break. Two instances would each run recovery on the other's live provisioning sequence and keep separate rate-limit counters. The guard turns that error into a refused start.

Startup time grows with the number of projects in step 5 when a migration is pending: the WEBSITE and WEB API are unavailable meanwhile.

### What several instances would require

Not supported (A1). Each item below would have to change first:

| Area | Single-instance design | Needed for several instances |
|------|------------------------|------------------------------|
| Crash recovery | At startup; every `provisioning`/`deleting` project is crashed. | A lease per sequence (owner instance, heartbeat) so that a live sequence is not recovered. |
| Migrations | At startup, by the only instance. | Serialisation across instances, and binaries that tolerate the previous and next schema during a rolling update. |
| Rate limiting | In-process counters ([security.md](security.md#rate-limiting)). | A shared store, or limits divided per instance. |
| Instance guard | `GET_LOCK` refuses a second process. | Removed. |
| OIDC pre-login state | Encrypted cookie; single-use record in process memory ([security.md](security.md#pre-login-cookie)). | The same cookie key on every instance, and a shared single-use record. |
| Periodic tasks | Run by the only instance. | One runner, or tasks safe to run concurrently. |
| Photo directory | Local directory. | Storage shared by all instances. |

## Periodic tasks

A task in the server process runs every hour (U; interval: B) and once at startup (step 7). `planner-server` schedules it; its parts are operations of the Maintenance unit ([layered-architecture.md](layered-architecture.md#business-units)). Each part is idempotent, so a crash mid-run is repaired by the next run.

| Part | Action | Source |
|------|--------|--------|
| Session purge | `DELETE` sessions whose `lastseendt` is older than the idle timeout; `DELETE` sessions whose `createddt` is older than the absolute timeout. | [security.md](security.md#website-sessions) |
| Photo sweep | Delete every file in the photo directory named `<key>` or `<key>.tmp` whose name is not the hex of a current `users.photo_key` and whose modification time is older than `PLANNER_PHOTO_DELETE_DELAY` (default 48 h). A file with any other name is skipped by `IPhotoStore` listing and never touched (U, 2026-11-30). | [below](#user-photo-storage) |

## User photo storage

Requirement: FR-IDN-006, FR-IDN-007. Decisions U unless marked.

| Aspect | Rule |
|--------|------|
| Backend | Files in one directory, configured as `PLANNER_PHOTO_DIR` ([operations.md](operations.md#configuration)). |
| File name | Lowercase hex of `users.photo_key` (32 characters). The key is random and changes on each upload ([database-schema.md](database-schema.md#central-database-planner)). |
| Accepted input | PNG, JPEG or WebP, at most 2 MiB (2,097,152 bytes). The request body limit of the photo routes admits that file plus 64 KiB of multipart overhead ([layered-architecture.md](layered-architecture.md#http-protocol-mechanisms) P5); the Identity unit refuses a larger file with 400 `VALIDATION_FAILED`, field `photo`, code `TOO_LONG`, requirement FR-IDN-006 ([web-api.md](web-api.md#field-error-codes)). (U, 2026-12-01) The type is decided by content, never by file name or declared type: `image::ImageReader::with_guessed_format`, which guesses from the leading magic bytes [S49]; only `ImageFormat::Png`, `Jpeg` and `WebP` are accepted. Anything else is refused (400 `VALIDATION_FAILED`). |
| Processing | Decode with explicit `image::Limits` set on the reader: `max_image_width` and `max_image_height` 8,192, `max_alloc` 256 MiB (the defaults are no dimension limit and 512 MiB) [S49]. `Limits` is `#[non_exhaustive]` with public fields, so it is built from `Limits::default()` and then set [S49]. Input that exceeds a limit (`ImageError::Limits` [S49]) is refused with 400 `IMAGE_TOO_LARGE`. `max_alloc` is non-strict and some decoders may ignore it [S49]; the dimension limits are strict. Animated input (`has_animation` for WebP, `is_apng` for PNG) uses the first frame of the frame iterator (`into_frames`, `apng`) [S49]. Crop non-square input to its centred square; resize to 256 × 256 pixels; encode as lossless WebP (VP8L) with the `image` crate's `WebPEncoder::new_lossless`, the only WebP mode it offers; lossy would need libwebp [S49]. Pure Rust, no native library. Re-encoding from decoded pixels writes no input metadata. Served as `image/webp`. (U) |
| Access | Served by the server to any WEBSITE session and to any valid token (FR-AUTH-027), at the route in [web-api.md](web-api.md#resource-map). Never served from the directory by the reverse proxy. |
| Who may change it | The user, and administrators, through the WEBSITE only (FR-IDN-007). Audited as `modify` `user`. |
| Missing file | A key whose file is absent is served as "no photo" (404), never as an error page. |

Layers: the business layer (Identity and Maintenance units) decides and processes; every file operation below (write, rename, modification time, listing, deletion) is an `IPhotoStore` call to the data layer ([layered-architecture.md](layered-architecture.md#other-data-layer-interfaces)).

Replacement order. Files are never deleted in the request; the [photo sweep](#periodic-tasks) deletes unreferenced files once they are older than the delay. A crash therefore leaves at most an unreferenced file and never a key without a file, and nothing but the filesystem and `users.photo_key` records what is pending.

1. Generate the new key. Write the processed image to the temporary file `<key>.tmp` in the photo directory itself, so that the rename is atomic, flush it to disk, and rename it to the new key's name. (Temporary name: U, 2026-11-30.) Its modification time is now, so the sweep cannot delete it before step 3 commits.
2. Set the old file's modification time to now. The old file is still referenced, so this is harmless if the request fails; after step 3 it starts the delay.
3. In one transaction: set `users.photo_key` to the new key; insert the audit entry. Commit.

Removal of a photo: step 2 for the current file, then commit `photo_key = NULL` with its audit entry. A replaced or removed file thus survives at least `PLANNER_PHOTO_DELETE_DELAY` after the change, which keeps it available to a backup taken in that window ([operations.md](operations.md#backup-and-restore)). Temporary files (`<key>.tmp`) left by a crash are swept by the same rule: name not a current `photo_key`, modification time older than the delay. (Mechanism: U; modification-time marking and order: B.)
