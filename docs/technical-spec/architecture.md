---
title: Architecture
status: draft
last-reviewed: 2026-12-27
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
| A2 | Web framework: axum 0.8.9 on tokio 1.54.2 [S28, S30]. tokio 1.55.0 (2026-12-20) is held back while its regression tokio#8970 is open: when the OS cannot start a thread, `block_in_place` loses a runtime worker for good; 1.54.2 does not have it [S174]. | axum works with tokio and hyper and uses `tower::Service` as middleware, so request id, timeouts and rate limiting are layers, not framework features [S30]. | U |
| A3 | Database access: sqlx 0.9.1, MySQL driver, explicit SQL [S28, S29]: written by hand, or rendered at build time from hand-written templates ([Code generation](#code-generation), CG6). No ORM. | sqlx lists MariaDB as supported [S29]. Explicit SQL keeps the locking reads of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md) explicit. sqlx is used only by the MariaDB data-layer crate, and by the test-only crate `planner-testkit` for test database setup ([layered-architecture.md](layered-architecture.md#dependency-rules), LA24, LA25). | U |
| A4 | WEBSITE: server-side HTML with askama 0.16.1 templates and htmx 4.0.2; Kanban drag and drop with vendored SortableJS 1.15.7; Gantt chart rendered by the server as SVG [S28, S31, S34, S35]. | askama compiles templates into the binary at build time [S31], so template errors fail the build. No JavaScript build toolchain is needed. htmx 4.0.2 is the newest release; npm still marks 2.0.11 `latest` until 2027 [S34]. | U |
| A5 | Static assets (htmx, SortableJS, Tabler CSS and JavaScript, Tabler Icons SVG files, own CSS and JavaScript) are vendored files embedded in the server binary and served by it. No asset, font included, is loaded from another origin. | One artefact to deploy ([operations.md](operations.md#packaging)); no CDN dependency; the CSP admits only `'self'` ([security.md](security.md#content-security-policy) SE7). | U (Tabler: U, 2026-12-03) |
| A6 | The WEBSITE calls the business layer in-process, through the same service interfaces as the WEB API. It is not a client of `/api/v1`. | `/api/v1` is token-authenticated ([web-api.md](web-api.md#authentication)); WEBSITE requests are session-authenticated ([security.md](security.md#website-sessions)). Both reach the same services, so every rule is enforced once ([layered-architecture.md](layered-architecture.md#presentation-layer)). | B |
| A20 | Hashing, encoding and randomness crates, pinned exactly like the other workspace dependencies [S146]: `sha2` 0.11.3 (SHA-256 of sessions, credentials, PKCE challenges and migration checksums), `base64` 0.23.1 (base64url of secrets and PKCE values, standard base64 of `PLANNER_COOKIE_KEY`), `rand` 0.10.5. What the code draws from `rand`: the CLI, its `DEVICE-ID`, `state` and PKCE verifier from the operating system (`SysRng`, named `OsRng` before 0.10); the server, every secret it generates and the photo keys from the thread-local generator (`rand::fill`; ChaCha12, seeded from `SysRng` and reseeded after every 64 kB of output [S174]). Which source the server must use is open ([TOQ-059](open-questions.md#toq-059-random-source-of-the-servers-secrets)). Each is `MIT OR Apache-2.0`, which O8 allows. `Cargo.toml` declares `=0.11.3`, `=0.23.1`, `=0.10.5`. | They are the versions `Cargo.lock` resolves for the workspace crates today [S146]; other versions present in `Cargo.lock` come through dependencies only. | U (2026-12-04) |
| A9 | The server is organised in three layers, data, business and presentation, with an absolute ban on crossing responsibilities. | [layered-architecture.md](layered-architecture.md) (LA1…LA33). | U (2026-11-24) |
| A7 | The CLI is a separate Rust binary using clap 4.6.10 [S28, S32]. | [cli.md](cli.md). | B |
| A8 | Libraries [S28]: `time` 0.3.55 for dates and date-times; `openidconnect` 4.1.0 for OIDC; `reqwest` 0.13.5 with `rustls` for the CLI's HTTP and the server's IdP calls; `image` 0.25.10 for photos; `governor` 0.10.4 for rate limiting. | sqlx maps `time::Date` to `DATE` and `time::PrimitiveDateTime` to `DATETIME` [S29], matching D6, and carries microseconds in the binary protocol [S156], as `DATETIME(3)` needs (D30). Choices per library: [security.md](security.md), [cli.md](cli.md), [below](#user-photo-storage). | U |
| A10 | Loss of the instance guard is detected inside the future returned by `IInstanceGuard::lost`, which the Maintenance unit awaits: it runs `DO 1` [S68] on the guard connection every 5 s and completes when that connection fails. The data layer spawns no task. An error on that connection means the lock is lost: the future completes with the error, and the Maintenance unit stops the server (it stops accepting requests and exits). | The `GET_LOCK` lock is released when its connection terminates [S25], so a failed connection means a second instance could start. | U (2026-11-30) |
| A11 | Language and toolchain: Rust, edition 2024. Minimum supported Rust version (MSRV) of every workspace crate: 1.100, declared once as `rust-version = "1.100"` in `[workspace.package]` of the root `Cargo.toml` and inherited by each crate with `rust-version.workspace = true` [S69]. The development (local gates, no hosted CI, U 2026-12-04) and OCI build toolchain is pinned to 1.100.0: `rust-toolchain.toml` `channel = "1.100.0"` and the `Dockerfile` builder image `rust:1.100.0-slim-trixie` [S71]. | Cargo refuses to build a package on an older toolchain unless `--ignore-rust-version` is given [S69]. Clippy's `msrv` defaults to `rust-version`, so lints do not suggest APIs newer than 1.100 [S70]. Pinning the toolchain to the MSRV makes every build compile with the declared minimum. | U (2026-11-30) |
| A12 | Part of the data-layer and business-layer code is generated at build time with `tpl` from committed schema dumps. | [Code generation](#code-generation) (CG1…CG9). | U (2026-11-30) |
| A13 | WEBSITE build and test crates of `planner-web` [S28]. Build-dependencies: `brotli` 9.1.6 and `flate2` 1.1.11, which precompress the embedded assets (A5) at build time. Dev-dependencies: `insta` 1.49.0 (snapshots), `html5ever` 0.40.1 with `markup5ever_rcdom` 0.40.1+unofficial (HTML parsing in tests), `criterion` 0.8.2 (benchmarks), `dhat` 0.3.3 (allocation counting), `tower` 0.5.3 with feature `util` (`ServiceExt::oneshot` in handler tests) [S88]. `planner-web` also uses, at the workspace pins of the root `Cargo.toml`, `sha2` as a build-dependency (asset hashing) and `sha2`, `time`, `flate2` and `brotli` as dev-dependencies, the last two for the decode checks of the asset tests (U, 2026-12-01). Normal dependencies of `planner-web` at the workspace pins (U, 2026-12-02): `axum-extra` 0.12.7 with features `cookie` and `cookie-private` (the pre-login cookie jar, [security.md](security.md#pre-login-cookie)); `axum` 0.8.9 with feature `multipart` (the `multipart/form-data` photo routes, [web-api.md](web-api.md#website-routes)); `tokio` 1.54.2 with feature `time` (the P5 request timer, [layered-architecture.md](layered-architecture.md#http-protocol-mechanisms)); `http-body` 1, a new workspace entry `http-body = "1"`, fixed by `Cargo.lock` at 1.1.0 (the P5 body limit); `time` 0.3.55 (cookie `Max-Age`, P8) [S99]. Rejected: `scraper` 0.29.0, whose dependencies `selectors` 0.41 and `cssparser` 0.38 are `MPL-2.0`, a licence absent from the `deny.toml` allow list [S28]. | Every licence in the dependency graph of these crates is allowed by `deny.toml` [S100], and `dhat::Alloc` as global allocator compiles under the workspace lint `unsafe_code = "deny"` [S84]. `markup5ever_rcdom` describes itself as an unsupported DOM for tests [S88]; it is used only in tests. Uses: [testing.md](testing.md#website-render-tests) T9. | U (2026-12-01; normal dependencies: U, 2026-12-02) |
| A14 | Advisory RUSTSEC-2023-0071 (`rsa`, Marvin Attack: non-constant-time implementation leaks information about the private key through timing observable over the network; patched in `rsa` ≥ 0.10.0) [S93] is accepted: `rsa` 0.9.10 is required by `openidconnect` 4.1.0 (`rsa` ^0.9.2), still the latest `openidconnect` release on 2026-12-27; the move to `rsa` 0.10 is merged upstream (openidconnect-rs#259) but not released (openidconnect-rs#269, open) [S93, S174]. `deny.toml` `[advisories] ignore` carries `{ id = "RUSTSEC-2023-0071", reason = "planner only verifies ID Token signatures with public keys; no RSA private-key operation" }`, a form cargo-deny 0.22.0 documents [S94]. Reviewed when an `openidconnect` release accepts a patched `rsa`. | The advisory concerns leakage of private-key information [S93]; planner holds no RSA private key and uses RSA only to verify the provider's ID Token signatures with its public keys (SE1). | U (2026-12-02) |
| A15 | WEBSITE presentation: Tabler, `@tabler/core` 1.8.0 [S104], with the highest fidelity to the upstream examples ([below](#website-presentation)). Vendored files: `dist/css/tabler.min.css` and `dist/js/tabler.min.js`. The JavaScript bundle contains Tabler's modified copy of Bootstrap's JavaScript, declaring version 5.3.8, and Popper; Bootstrap and Popper are not vendored separately [S104]. Icons: `@tabler/icons` 3.55.0, individual outline SVG files [S113], for the icons in templates, drawn as CSS masks ([below](#template-icons)), and for the overrides of Tabler's `data:` icons ([below](#tabler-css-icon-overrides)). Font: Tabler's default system font stack; no web font is served [S104]. `planner.css` holds only project-specific rules on top of Tabler. | The user's choice of UI kit, with the upstream examples as the reference for every page; 1.8.0 and 3.55.0 are the latest releases on 2026-12-03 [S104, S113]. Vendored as published, so an upgrade replaces files without local patches. Icons as CSS masks: no `<svg>` icon in the server's HTML, as the user requires (U, 2026-12-04; the one Tabler's script injects: [below](#template-icons)), and the icon takes the text colour through `background-color: currentColor`. Rejected: `@tabler/icons-sprite` 3.55.0 (`tabler-sprite.svg`, 2,088,870 bytes [S106]), in use until 2026-12-04, because it puts `<svg>` in the HTML and the file is 2 MB; an `<img>` per icon, because its colour would not follow the text colour (`currentColor` inside an SVG used as an image is not confirmed to take the page's colour, [below](#tabler-css-icon-overrides)); `@tabler/icons-webfont` 3.55.0, whose CSS loads 49 font files by relative `./fonts/…` URL [S106], which the flat content-hashed asset names do not serve without rewriting the vendored CSS; self-hosted Inter 4.1 (`OFL-1.1` permits redistribution [S107]), because Tabler 1.8.0 loads no web font by default and its preview loads none [S104]. | U (2026-12-03; icons: U, 2026-12-04, rmp #199) |
| A16 | The WEBSITE renders in Tabler's dark colour mode only: every full-page template (`layout.html`, `login.html`, `error.html`) opens with `<html lang="en" data-bs-theme="dark">`. No theme toggle; `tabler-theme.js` is not served. | `data-bs-theme="dark"` on `<html>` forces dark mode with no script [S105]; Tabler resolves its colours through `light-dark()` under `color-scheme: dark` [S104]. `tabler-theme.js` would let a URL parameter or a stored choice replace the server-rendered attribute [S105]. Printing uses Tabler's light scheme (`@media print`) [S104]. | U (2026-12-03) |
| A17 | WEBSITE tags render as GitLab-style scoped labels [S115]: one pill per tag, two parts for a scoped tag, all from one template macro ([below](#tag-pills)). | The user's choice of presentation, with the GitLab scoped-label image as the reference [S115]. | U (2026-12-03) |
| A18 | WEBSITE errors are shown where they belong, on every page and form ([below](#error-display)). Field errors appear next to their control in Tabler's invalid-field style. General errors appear at the top of the content in a dismissible alert. Focus goes to the error that is visually first. Field errors clear once the field is corrected. | The user's goal: friendlier error messages that do not stay on screen. | U (2026-12-03, rmp #197); mechanism, focus targets and constraint attributes: B; headings, [error messages](#error-messages), field-bound refusals and the blocking-link check: B (coordinator, 2026-12-03) |
| A19 | The WEBSITE project switcher (FR-PRJ-018) is a dropdown in the first row of the page header, right-aligned, immediately before the user block; it replaces the "Projects" entry of the project menu row ([below](#project-switcher)). | The user's choice of presentation. | U (2026-12-03, rmp #198); markup: B (coordinator, 2026-12-03) |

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

A15, A16, A17. (U, 2026-12-03, unless marked.)

| Aspect | Rule |
|--------|------|
| Reference | The Tabler documentation examples [S105] and the preview pages of `tabler/tabler` at tag `@tabler/core@1.8.0` [S104]. A template copies the reference markup of the component it renders (page layout `page` / `page-wrapper` / `page-body`, navigation, cards, tables, forms, badges, avatars, empty states, dropdowns): element structure, classes, `data-bs-*` attributes, and inline `style` attributes within SE7's rule on their values ([security.md](security.md#content-security-policy)). |
| Deviations | Only those SE7, W7 and A19 require: no inline `<script>`, no `<style>` element, no event-handler attribute, no URL of another origin; htmx attributes, routes and texts are planner's ([security.md](security.md#content-security-policy), [web-api.md](web-api.md#website-routes)). One more, from the HTML content model: `span` for `div` inside `summary` ([Overview Work Item tree](#overview-work-item-tree)). |
| Assets | Vendored under `crates/planner-web/assets/vendor/` with their licence files and `SHA256SUMS` entries, as the existing vendored libraries (A5, A13). The layout loads `tabler.min.css` before `planner.css`, and `tabler.min.js` with the other scripts. |
| Icons | CSS masks over individual SVG files: [Template icons](#template-icons). |
| Browser floor | Tabler's: Chrome and Edge 123, Firefox 128, Safari 17.5 [S104]. |

### Date-times and audit changes

FR-PLT-007, FR-PLT-008, FR-PLT-009, FR-AUD-017…021; LA30, LA31. The WEBSITE displays every date-time to the second, `YYYY-MM-DD HH:MM:SS UTC`, the millisecond fields included: FR-PLT-008 is unchanged and only the WEB API and the CLI return milliseconds (FR-PLT-009; OQ-114.7). (P, rmp #206)

| Aspect | Rule |
|--------|------|
| Display filter | `utc_datetime` (`crates/planner-web/src/templates/filters.rs`) accepts `UtcDateTime` and `UtcDateTimeMs` (DM8); a millisecond value is truncated to the second (`UtcDateTimeMs::to_whole_seconds`), never rounded, so the WEBSITE never shows a second later than the one recorded. The snapshot check of a `UTC` marker (T9) applies unchanged. |
| Input filter | `utc_datetime_input`, the `value` of `<input type="datetime-local" step="1">` ([web-api.md](web-api.md#website-routes), Request bodies), truncates the same way: the control edits seconds. An unchanged `starteddt` keeps its milliseconds through the hidden field `starteddt_stored` ([web-api.md](web-api.md#website-routes), Start date-time; U, 2026-12-07, TOQ-050). |
| Audit changes | The audit pages render each entry's `changes` after its description (LA30), one item per change, built by the presentation layer from the structured `AuditChange` values: the field name, then `before → after`, each value as the WEBSITE displays it elsewhere (dates and date-times as above, a colour as a swatch and its `#RRGGBB`, a reference as `#<id>`, a set as its ids, an absent value as `none`); a long-text field as its name followed by `changed`; `card_order` as `card order of column #<id>`; `board_column` as `column #<before> → #<after> on board #<board>`. No rule is evaluated there. |

### Tag pills

A17. Reference: the scoped-label image of the GitLab "Labels" page [S115]. Requirements: FR-TAG-002, FR-TAG-003, FR-TAG-004, FR-TAG-013.

| Aspect | Rule |
|--------|------|
| Simple tag | One pill filled with the tag colour; text `name`. |
| Scoped tag | One pill in two parts, no gap between them, rounded ends, inside the pill's border in the tag colour. Left part: `name` on the tag colour. Right part: `value` on the value background, in the value text colour (rules below). |
| Border | 2 px, every pill (simple and scoped, so both have the same height), as in the reference image [S115]. Tabler's `.badge` border is `var(--tblr-border-width)`, 1 px [S104], so `planner.css` sets `border-width: 2px` on `.planner-tag`. |
| Size | 20 px high, simple and scoped alike, in every context (rmp #194). `planner.css` sets Tabler's `.badge` custom properties on `.planner-tag`: `--tblr-badge-font-size: 0.75rem`, `--tblr-badge-line-height: 0.75rem`, `--tblr-badge-padding-y: 2px`, `--tblr-badge-padding-x: 0.375rem`. With a root font size of 16 px: 12 px text on a 12 px line, + 2 × 2 px padding + 2 × 2 px border = 20 px; a scoped pill's parts carry the padding (Markup), so its height is the same. Radius: `.badge-pill`'s `var(--tblr-border-radius-pill)`; Tabler's `letter-spacing: 0.04em` is kept [S104]. Why `rem`: Tabler's defaults are in `em` (`0.85714285em` font, `0.25em` × `0.5em` padding) [S104], so the pill followed the surrounding font size. |
| Value background | `#262626`, set by `planner.css` on `.planner-tag-value` as a literal, not a Tabler variable. It is Tabler's dark-mode card surface: `.card` takes `--tblr-card-bg: var(--tblr-bg-surface)`, which resolves to `--tblr-gray-800` `oklch(26.86% 0 0deg)` [S104]; for an achromatic OKLCh colour (*a* = *b* = 0) linear sRGB = *L*³ [S117], so 0.2686³ gives 38, 38, 38. Check: the same conversion gives 23, 23, 23 for `--tblr-gray-900`, the value Tabler declares in `--tblr-body-bg-rgb` [S104]. Why explicit: pills sit on the body background (`#171717`), on cards (`#262626`), and on tables, whose `--tblr-table-bg` is `transparent` under hover, striped and active overlays [S104]; with a transparent value part the contrast would depend on where the pill is. Why the card surface: the lighter of the two plain surfaces, so the worst case for the value text, and the one most pills sit on; on a card the value part merges with the card, as GitLab's white value part does with its white page [S115]. Against the body background it is 1.18:1, so there the pill's outline is its border. |
| Value text colour | Computed by the presentation layer, like the text colour on the tag colour: the tag colour when its contrast ratio against `#262626` is ≥ 4.5:1 (WCAG 2.2 SC 1.4.3 [S116]), otherwise `#e5e5e5`, Tabler's dark-mode body text colour (`--tblr-body-color-rgb` 229, 229, 229 [S104]), 12.0:1 on `#262626`. With *L* the relative luminance defined below, *L*(`#262626`) = 0.019382; a tag colour darker than the surface reaches at most (0.019382 + 0.05) / 0.05 = 1.39:1, so the test is *L* ≥ 4.5 × (0.019382 + 0.05) − 0.05 = 0.26222. Examples: `#fc6d26` 5.30:1, tag colour; `#e24329` 3.65:1 and `#737373` 3.19:1, `#e5e5e5`. |
| Tag without colour | Colour `#737373`: Tabler's `--tblr-secondary-rgb` 115, 115, 115, its gray-500 [S104]. Text on it is white (4.74:1, rule below); the pill against the dark body background is 3.78:1, above SC 1.4.11's 3:1 for graphical objects [S116]. The presentation layer substitutes it before rendering, so the macro always receives a colour. |
| Text colour on the tag colour | Computed by the presentation layer from the `#RRGGBB` value: `#000000` when the relative luminance *L* of the tag colour exceeds 0.1791, otherwise `#ffffff`. *L* is WCAG 2.2's sRGB relative luminance: each channel *c* = 8-bit value / 255, linearised as *c* / 12.92 when *c* ≤ 0.04045, else ((*c* + 0.055) / 1.055)^2.4; *L* = 0.2126 R + 0.7152 G + 0.0722 B [S116]. The threshold is where the two contrast ratios (*L*₁ + 0.05) / (*L*₂ + 0.05) [S116] are equal: 1.05 / (*L* + 0.05) = (*L* + 0.05) / 0.05 gives *L* = √0.0525 − 0.05 = 0.17913; the rule thus picks the colour with the higher contrast ratio. Why: the higher of the two ratios is never below 4.58:1 for any colour, so the label text meets SC 1.4.3's 4.5:1 [S116]; a fixed luminance threshold such as 0.5 does not guarantee that. |
| `style` values | Only `background-color`, `border-color` and `color`, each with a `#RRGGBB` value: the tag colour, `#737373`, `#000000`, `#ffffff` or `#e5e5e5`. Typed values (a `Color`, FR-TAG-013, or one of these constants) within SE7 ([security.md](security.md#content-security-policy)); no custom property. |
| Markup | Built on Tabler's `badge` and `badge-pill` [S104]; `planner.css` holds the `planner-tag*` rules. Simple: `<span class="badge badge-pill planner-tag" style="background-color:C;border-color:C;color:T">name</span>`. Scoped: `<span class="badge badge-pill planner-tag planner-tag-scoped" style="background-color:C;border-color:C"><span class="planner-tag-name" style="background-color:C;color:T">name</span><span class="visually-hidden">::</span><span class="planner-tag-value" style="color:V">value</span></span>`. *C* = tag colour, *T* = text colour on the tag colour, *V* = value text colour. `.planner-tag-scoped` sets `padding: 0`, `gap: 0` and `align-items: stretch`, so the parts fill the inner height; each part carries the badge padding (`var(--tblr-badge-padding-y) var(--tblr-badge-padding-x)`) and no border or radius of its own. Tabler's `.badge` already sets `overflow: hidden`, and `.badge-pill` the pill radius [S104], so both parts are clipped to the rounded ends. Seamless join (rmp #194): the outer scoped span is filled with *C* under its border, so the anti-aliased inner edge of the border and the clip of the parts blend colour into colour; with a transparent fill they blended against the page and left a dark hairline along the rounded ends. |
| Differences from the reference | One: the value background is the dark card surface instead of white, because the WEBSITE is in dark mode (A15) [S115]. |
| Accessibility | The `::` stays in the text content, hidden visually by Tabler's `visually-hidden` [S104]: the pill's text is `name::value` for assistive technology. No `aria-label`. |
| One macro | Macro `tag` in `crates/planner-web/templates/macros.html` renders every tag occurrence (U, 2026-12-04; rmp #194): tag list (`fragments/tag_row.html`); work item detail, applied pills and the "Apply a tag" menu (`fragments/wi_tags.html`); board cards (`fragments/card.html`) and column headers (`board.html`); board configuration, including the new-board column template (`fragments/board_config.html`, `fragments/board_new.html`, macro `tag_col_add`); the filter bar's token pills and suggestions ([Board page](#board-page)). The Work Item list shows no tags (FR-VIEW-002); a tag column there was rejected (U, 2026-12-04). Exceptions: `<option>` content is text only, so options show `name::value` as plain text; a pill inserted by `planner.js` (board form) is a clone of a pill the macro rendered into the form's `<template>`; `planner.js` builds no pill markup. |

### Overview Work Item tree

Requirements: FR-VIEW-019…027. (U, 2026-12-03; rmp #196) Output: [business-outputs.md](business-outputs.md#work-item-tree). Page: `project.html` at `/projects/{p}`, navigation section `overview`: the description card (`fragments/project_desc.html`, FR-PRJ-010), then a card titled "Work Item tree" holding the tree.

| Aspect | Rule |
|--------|------|
| Reference | No Tabler 1.8.0 component is a tree: `tabler.min.css` has no tree selector [S104]. Built from Tabler's card (`card`, `card-header`, `card-title`, `card-body`), badge, progress [S121] and empty state, with nested lists and the `planner-tree` rules of `planner.css`. |
| Collapse | Native `<details>` and `<summary>`, no script [S119]. A node with a child node, and the "No parent" group: `<li><details><summary>…</summary><ul>…</ul></details></li>`. A node without one: `<li><span class="planner-tree-node">…</span></li>`, not collapsible (FR-VIEW-026). `open` is set on each node of `roots` with `depth` 0 that has a child node, and on the group; on no other node (FR-VIEW-026). Activating a `summary` toggles its `details`' `open` attribute [S119]. Tabler styles `summary` as `display: list-item` with `cursor: pointer` [S104], so the browser's disclosure marker shows. |
| Node | Phrasing content only, since `summary` admits phrasing content [S119]: `<span class="badge">{kind}</span> <span class="text-secondary">#{id}</span> <a href="/projects/{p}/workitems/{id}">{title}</a>`, then the progress. `{kind}` is `WorkItemKind::as_db_str`, as in the Work Item list and on board cards. No state (FR-VIEW-024). Following the link does not toggle the node: the link is the first element of the click's event path with activation behaviour, so it is the activation target and the `summary`'s activation behaviour does not run [S120]. |
| Progress | Only when `progress` is `Some` (FR-VIEW-025): `<span class="planner-tree-progress"><span class="text-secondary">{closed}/{total}</span><span class="progress progress-sm"><span class="progress-bar" style="width:{N}%" role="progressbar" aria-valuenow="{N}" aria-valuemin="0" aria-valuemax="100" aria-label="{N}% Complete"><span class="visually-hidden">{N}% Complete</span></span></span></span>`. Tabler's markup [S121], `span` for `div` (Node). *N* = ⌊100 × `closed` / `total`⌋ in `u64`, computed by the presentation layer: a typed number in `style`, as SE7 allows ([security.md](security.md#content-security-policy)). |
| Group | Last item of the top-level list, only when `no_parent` is not empty: `<summary>No parent</summary>`, its nodes below; no progress (FR-VIEW-022, FR-VIEW-025). |
| Empty | `roots` and `no_parent` both empty: `<div class="empty"><p class="empty-title">No open Work Items</p></div>` in the card body, as the Gantt page's empty state, and no list (FR-VIEW-027). |
| Rendering | One askama macro renders a node list, called for `roots` and then for `no_parent`, as one `for` loop over the pre-order nodes: no recursion, no template per node. Functions of `crate::templates::overview` read the slice at index *i*: the node has a child node when node *i* + 1 has `depth(i)` + 1; after a node without one, the template closes `depth(i) − depth(i + 1)` levels, `depth` past the end being 0, with one `</ul></details></li>` each in a `{% for _ in 0..n %}` loop. Integer arithmetic only, so the render keeps T9's single allocation, the output buffer ([testing.md](testing.md#website-render-tests)). |
| Tree lines | `planner.css`, from class `planner-tree` on the top-level `<ul>`: no list bullets or margins; nested lists indented 1.5rem; on each nested `li`, a vertical line (`::before`) and a horizontal elbow to the node (`::after`), `var(--tblr-border-width)` wide in `var(--tblr-border-color)` [S104]; the last child's vertical line ends at its elbow. `.planner-tree-progress` is `inline-flex` with `align-items: center` and a 5rem bar, since Tabler's `.progress` takes `width: 100%` [S104]. |

### Project switcher

A19. Requirements: FR-PRJ-018, FR-PRJ-022, UC-PRJ-001. Data: `ProjectSwitcher` ([business-outputs.md](business-outputs.md#caller-and-projects)); targets: [web-api.md](web-api.md#project-switcher-targets). (B, coordinator, 2026-12-03, unless marked.)

| Aspect | Rule |
|--------|------|
| Reference | Tabler's navbar actions at `@tabler/core@1.8.0`: `shared/components/navbar/NavbarSide.astro` places its dropdowns in the first row's `navbar-nav flex-row` before the user menu, and `NavbarSideLanguage.astro` is a dropdown of plain links there (`nav-item dropdown`, toggle `a.nav-link.px-0` with `data-bs-toggle="dropdown"`, menu `dropdown-menu dropdown-menu-arrow dropdown-menu-end`) [S129]. The dropdown script is the Bootstrap code inside `tabler.min.js` (A15), already loaded by the layout. |
| Pages | Every page that renders `layout.html`. The error page `error.html` keeps its minimal shell and is the one signed-in page without the switcher (U, 2026-12-03). |
| Place | `layout.html`, first header row: inside `<div class="navbar-nav flex-row order-md-last">`, before the user block's `<div class="nav-item dropdown">` (U, 2026-12-03). The reference's `d-none d-md-flex` is not copied: FR-PRJ-018 requires the switcher on every page, at every width. |
| Menu row | The `<li>` "Projects" linking to `/` is removed from the layout's menu row (U, 2026-12-03); the menu row keeps the project items of `nav_project.html` and the administrator dropdown. |
| Toggle | `<a href="#" class="nav-link dropdown-toggle" data-bs-toggle="dropdown" aria-label="Switch project" aria-expanded="false"><span class="nav-link-icon">{icon}</span><span class="nav-link-title">{label}</span></a>`: the structure and classes of the Administration toggle in `layout.html`. Icon `folders`, without extra classes. Label: the page's project on a project page; `ProjectSwitcher.current` on a page outside any project; "Projects" when there is no current project (FR-PRJ-018). No `px-0`: a deviation from the reference toggle (`a.nav-link.px-0` [S129]), for visual consistency with the Administration toggle: the same `nav-link` padding, and the icon spaced by `.nav-link-icon` (`margin-inline-end: var(--tblr-nav-link-icon-margin-end)`, 0.5rem in `.navbar .navbar-nav`) [S104] (U, 2026-12-04, rmp #198). As for Administration, Tabler hides `.nav-link-icon` between 768 px and 991.98 px (`.navbar-expand-md:not(.navbar-vertical) .navbar-nav .nav-link-icon`) [S104]. The wrapper stays `<div class="nav-item dropdown me-3">`: the reference separates its actions group from the user menu with `me-3` [S129]; the coder checks visually the gap it gives together with the toggle's padding. `dropdown-toggle` draws the same caret as the Administration menu toggle: `.dropdown-toggle::after`, a bordered box rotated `-45deg` after the label (vendored `tabler.min.css`); it is unrelated to the menu arrow below. |
| Menu | `<div class="dropdown-menu dropdown-menu-end dropdown-menu-scrollable">`: one entry per item of `ProjectSwitcher.projects`, in order, then `<div class="dropdown-divider"></div>` and `<a class="dropdown-item" href="/projects">All projects</a>` last (FR-PRJ-018). With no project, only "All projects", without the divider. Tabler's `dropdown-menu-scrollable` limits the height to `--tblr-dropdown-scrollable-height` (13rem) with `overflow-x: hidden` (vendored `tabler.min.css`), so a list of hundreds of projects (NFR-PERF-001) stays inside the window. No `dropdown-menu-arrow`: its arrow is a `::before` placed above the menu box (negative `top`), which that overflow clip would cut. |
| Entry | Link: `<a class="dropdown-item" href="{target}">{name}</a>`, `{target}` from [web-api.md](web-api.md#project-switcher-targets). On a project page, the page's project: `<button type="button" class="dropdown-item active" aria-current="true">{name}</button>`, which does not navigate (FR-PRJ-022); Bootstrap accepts `<button>` as a dropdown item and marks the current item with `.active` and `aria-current="true"` [S128]. On a page outside any project, the current project's link carries `active` and `aria-current="true"`. |
| Keyboard | Bootstrap moves through `.dropdown-item` elements with the arrow keys and closes the menu with Esc [S128]. |

### Pagination block

Requirements: FR-PLT-027…033. Every paged list of the WEBSITE, present or future, ends with this block, rendered by one macro; a new list calls the macro and defines no pager of its own. The only exception is a board column, which loads on scroll ([Board page](#board-page)). (U, 2026-12-27) Reference: the "Numbered" example of Tabler, with the markup of its documentation [S169]. Addresses, page size and what a write does to the list: [web-api.md](web-api.md#list-pages). (Rules below: P, rmp #232)

```html
<div class="card-footer d-flex flex-wrap align-items-center gap-2">
  <p class="m-0 text-secondary">120 records, 3 pages</p>
  <nav class="ms-auto" aria-label="Pagination">
    <ul class="pagination flex-wrap justify-content-end">
      <li class="page-item"><a class="page-link" href="…" aria-label="Previous page">{icon chevron-left}</a></li>
      <li class="page-item"><a class="page-link" href="…" aria-label="Page 1">1</a></li>
      <li class="page-item active"><a class="page-link" href="…?page=2" aria-label="Page 2" aria-current="page">2</a></li>
      <li class="page-item"><a class="page-link" href="…?page=3" aria-label="Page 3">3</a></li>
      <li class="page-item"><a class="page-link" href="…?page=3" aria-label="Next page">{icon chevron-right}</a></li>
    </ul>
  </nav>
</div>
```

| Aspect | Rule |
|--------|------|
| Place | The last child of the list's card, after the last element; in the comments section, between the list and the form slot. Always rendered, whatever the number of records (FR-PLT-031). |
| Summary | `<total> record(s), <pages> page(s)`: `0 records, 0 pages`; `1 record, 1 page`; `51 records, 2 pages`. Singular for 1 only, each noun on its own. Digits without a thousands separator. `pages` = ⌈`total` / 50⌉. |
| Page numbers | At most 7 entries, a number or an ellipsis, for the page *p* of *n*. *n* ≤ 7: 1…*n*. *p* ≤ 4: `1 2 3 4 5 … n`. *p* ≥ *n* − 3: `1 … n−4 n−3 n−2 n−1 n`. Otherwise: `1 … p−1 p p+1 … n`. An ellipsis therefore always stands for at least two pages, and the control keeps 7 entries from page to page. *n* = 0: no entry. |
| Ellipsis | `<li class="page-item disabled"><span class="page-link disabled">&hellip;</span></li>` |
| Previous, next | To *p* − 1 and *p* + 1. Disabled on the first and on the last page, both with 0 records: `<li class="page-item disabled"><a class="page-link" role="link" tabindex="-1" aria-disabled="true" aria-label="Previous page">`, without `href`. Tabler's example keeps `href="#"` [S169]; without it there is no address to follow, and `role="link"` keeps the element a link for assistive technology. |
| Label of the `nav` | `Pagination`; on the item page and in the drawer, which can hold two blocks, `Children pagination` and `Comments pagination`, so that each landmark has its own name. |
| Narrow screens | `flex-wrap` on the container puts the control on its own line, still at the right (`ms-auto`); `flex-wrap` and `justify-content-end` on the `ul` let the entries wrap instead of overflowing the card, with every row at the right. No breakpoint, no second markup. |
| Print | Tabler hides `.pagination` inside `@media print` only [S172]; the summary is printed. |
| Macro | `pagination(block)` in `crates/planner-web/templates/macros.html`. It replaces `pager`, `name_pager`, `list_pager` and the inline pager of `audit_rows.html`. |
| Type | `planner_web::templates::pagination::PageBlock<A>`: `label: &'static str`, `total: u32`, `page: u32`, `address: A`, `swap: Option<A>` (the fragment address of the drawer, else `None`). `A` writes the address of a page number to a formatter. `entries()` returns an array of 7 `Option<PageEntry>` (`Number(u32)`, `Ellipsis`) on the stack. |
| Allocations | None beyond the output buffer ([testing.md](testing.md#decisions) T9): addresses, numbers and summary are written through `fmt::Display`, never into a `String`. |

### Board page

Requirements: FR-KBN-040…058, FR-VIEW-047, FR-PLT-017. Data: `BoardView` ([business-outputs.md](business-outputs.md#board-read)); routes: [web-api.md](web-api.md#website-routes). Reference: Tabler 1.8.0 components (A15) arranged as GitLab's issue board, written from scratch: no GitLab code is copied. Every behaviour lives in `planner.js` and reads its URLs from `data-*` attributes (SE7). (P, rmp #223)

| Aspect | Rule |
|--------|------|
| Top bar | `board.html`, one row: the board switcher (left), the filter bar (grows), then `.btn-list` with the WIP and column controls of the owner (`can_manage_settings`), `Create list` (`hx-get …/columns/new`) and the focus-mode toggle. |
| Filter bar | The same fragment on the list and the board (`fragments/filter_bar.html`): a `<form method="get">` holding one token pill per `AppliedFilter` token (Tabler `.tag`, the value as the `tag` macro or the user's name, a remove link to the canonical address without that token), hidden inputs `name="<key>" value="<value>"` per value, a text input `name="search"`, a Tabler `.dropdown-menu` filled by `hx-get /projects/{p}/filter-values?view=…` (`hx-trigger="focus, input changed delay:250ms"` [S166]) with fields, then operators, then values, the special values first; a chosen value adds a pill and its hidden input. Buttons: Clear (a link to the address without filter), `Filter` (submit, FR-PLT-011), `Cancel` (`type="reset"`, restoring the pills and inputs the page was rendered with, FR-PLT-017). Submission is a full-page `GET`; the server answers 303 to the canonical address ([web-api.md](web-api.md#work-item-filter)). Without JavaScript the hidden inputs and a `search` field still submit. A tag pill on a card is a link to the current canonical address with `tag=<written form>` added, or unchanged when present (FR-KBN-041). |
| Board switcher | Tabler `.dropdown` as the project switcher (A19): toggle with the board name and `chevron-down`; menu `.dropdown-menu-scrollable` with a search `input`, `h6.dropdown-header` "Recent" (only when `switcher.recent` is not empty) and "All boards", `a.dropdown-item` per board linking to `/projects/{p}/boards/{id}?<canonical filter>` (FR-KBN-055), the current board `.active` with `aria-current="true"` [S128], then a divider, `Create new board` (owner, loads `…/boards/new`) and `All boards` (`/projects/{p}/boards?all=1`). Search: with `switcher.more` false, `planner.js` hides the items whose name, after `toLowerCase()`, does not contain the typed text; with `more` true, the input `hx-get`s `/projects/{p}/boards/switcher` instead (FR-KBN-054). |
| Columns | `div.board.d-flex.gap-2.overflow-x-auto`; each column a `section.board-column` (`data-column-id`, `data-tag-id` on tag columns), Tabler `bg-surface-secondary rounded-3`, `planner.css` width 25rem (400 px at a 16 px root), the card list scrolling vertically on its own. A tag column has `style="border-top:4px solid #RRGGBB"`, a typed `Color` (SE7). |
| Column header | `header.board-column-header`: collapse button (`chevron-down` / `chevron-right`, `aria-expanded`), title (the `tag` macro, or `open` / `closed`), count `n` or `n/limit` (`.text-danger` and the visually hidden text "WIP limit exceeded" when `wip_exceeded`, FR-KBN-037), "+" for `can_write` except on `closed` (`hx-get …/columns/{column_id}/new` into the column's top, FR-KBN-042), and a `dots-vertical` dropdown for the owner with "Set WIP limit" (an inline form of `wip_limit`, PATCH, Cancel restores, FR-PLT-014) and "Remove list" (the FR-PLT-019 confirmation, then `PATCH …/boards/{id}` without the column's tag, `context=board`). |
| Card | `fragments/card.html`: `li[data-wiid]` whose content is `div.planner-card-body[data-wiid]`, the out-of-band target of drawer edits ([web-api.md](web-api.md#website-routes), Write responses). Rows: title (link to the item page); tags; footer: kind icon (below), `#id`, Sprint (`run`), Release (`rocket`), `planend` (`calendar`, `.text-danger` and visually hidden "overdue" when `overdue`), blocked (`lock` with "Blocked by n open Issues"), child progress (`subtask`, `closed/total`), and the assignee: `span.avatar.avatar-xs` with `style="background-image:url(/users/{id}/photo)"` when `assignee_has_photo`, else the `user` icon, with the name to display (FR-IDN-021) or "No assignee". The card is focusable (`tabindex="0"`); a click on it outside its links and buttons opens the drawer. With `can_move`, a `dots-vertical` dropdown with `Move to start` and `Move to end` (`PUT …/order` with `wiid`, `place`); on 204, `planner.js` moves the card to the top of the loaded list, or after its last loaded card when the column has no pager item, otherwise removes it from the loaded cards, since it now follows them (FR-KBN-043). |
| Load more | A column shows its first 50 cards; when more follow (`offset` + cards returned < `total`) its list ends with the pager item, macro `board_pager`: `li.pager` with a button, `hx-get` = the column's cards address with the filter, `hx-vals='{"offset": "<offset + cards returned>"}'`, `hx-trigger="click, revealed"`, `hx-target="closest li"`, `hx-swap="outerHTML"`. htmx 4.0.2 observes `revealed` with an `IntersectionObserver` and fires once [S166]; the observer's rectangle is clipped by the column's own scroll container [S168], so the next cards load when the item scrolls into the column's view (FR-KBN-050; browser check, TOQ-056). The response replaces the item with the cards and, when more follow, a new item. When none follow, the column ends with "Showing all Work Items". No column has a pagination block (FR-PLT-033; U, 2026-12-27). |
| Offset of a load | The cards of a list change after the pager item was rendered (drags, `Move to end`), so `planner.js` replaces the offset at the moment of the request, in `htmx:config:request`, where the request body already holds the `hx-vals` [S172]: `offset` = the number of **counted** cards of the list. No `js:` value is used, so the CSP holds (SE7). (P, rmp #232) |
| Counted cards | The direct children `[data-wiid]` of the list, except: SortableJS's drag image (`.sortable-fallback`, a clone placed inside the source list [S172]); the card being dragged; a card marked `data-unsure`. `planner.js` marks a card `data-unsure` when the page cannot know that the server still has it at that place: the card dropped from another column; every card on the board of a Work Item just moved to another column; every card of the drawer's Work Item when the drawer sends a write. An uncounted card can only make the offset too low, which repeats cards; an overcounted one would skip a card. |
| Repeated cards | On `htmx:before:swap` of a load, `planner.js` removes from the incoming fragment each card whose `data-wiid` is already in the list, and clears `data-unsure` from the card kept, since the server has just confirmed it. When a load adds no card and confirms none, the new pager item is marked `data-static` and keeps the offset of its `hx-vals`, so a column always advances and cannot load the same cards for ever. |
| What stays possible | A change made by another user between two loads can still hide a card or leave a stale one until the board is shown again: the offset counts positions at the time of the request (FR-PLT-026). A card created in a column needs no rule: the board reloads (`HX-Redirect`, [web-api.md](web-api.md#website-routes), Write responses). |
| Drawer | `layout.html` holds `div.offcanvas.offcanvas-end#wi-panel` with `data-bs-scroll="true"` and `data-bs-backdrop="false"`: Bootstrap 5.3.8 in `tabler.min.js` then activates no focus trap and keeps the page scrollable [S165], so the board stays usable (FR-KBN-044). Width: Tabler's `--tblr-offcanvas-width`, `400px` [S165]; `planner.css` sets 100 % below `576px`. `planner.js` loads `GET …/workitems/{id}/panel` into its body and shows it with `tabler.Offcanvas.getOrCreateInstance(el).show()`, `tabler` being the bundle's global [S165]; another card replaces the body. Bootstrap's Escape handler listens on the drawer only [S165], so `planner.js` also hides it on Escape pressed anywhere while no drag is in progress and no dialog is shown (FR-KBN-044). While a dialog is shown (a `.modal` without `aria-hidden`), the drawer does not close: `planner.js` cancels `hide.bs.offcanvas`. When the dialog is one of the drawer's own, `planner.css` raises the drawer above the modal backdrop and dims the drawer's content. When such a dialog closes and the focus is lost, `planner.js` moves it to a control of the drawer: the button of the menu that opened the dialog; after a confirmed operation, the first control of the replaced section, else the drawer's close button. `planner.js` sets `body.wi-panel-open` on `shown.bs.offcanvas` and removes it on `hidden.bs.offcanvas` [S165]; `planner.css` then gives `.wi-panel-open > .page` `margin-inline-end: 400px` from `576px` up, so the top bar, the page header and the board end at the drawer's edge and the drawer covers none of them; the board keeps its own horizontal scrolling. Below `576px` the drawer covers the window. Its comments section is loaded by its own request and shows the shared [pagination block](#pagination-block), whose links swap that section ([web-api.md](web-api.md#list-pages), Drawer). |
| Collapse | `planner.js` toggles `.is-collapsed` on the column and stores the state in `localStorage` key `planner.board.<project>.<board id>.<column id>.collapsed`, value `"1"` (absent when expanded) [S168]; applied by `planner.js` when the board page loads. `planner.css`: width 2.5rem, the list hidden, title and count with `writing-mode: vertical-rl`. Column ids are never reused (D2), so a deleted column's key matches nothing. |
| Focus mode | The toggle (`maximize` / `minimize`, `aria-pressed`) sets `body.board-focus` and `localStorage` key `planner.board.focus`, value `"1"` (absent when off), applied on every board page (FR-KBN-046, OQ-148). `planner.css` hides `header.navbar`, the project menu row and `.page-header` and lets `.board` fill the viewport. |
| Storage failures | `localStorage` access may throw (`SecurityError`) or `setItem` fail (`QuotaExceededError`) [S168]; `planner.js` catches both and keeps the state for the page only. Nothing is sent to the server (FR-KBN-045, FR-KBN-046). |
| Card drag | SortableJS 1.15.7 [S118] on each card list: `group` = the board's move URL, `draggable: "[data-wiid]"`, `filter: "a, button, input, .no-drag"`, `preventOnFilter: false` (links and buttons stay clickable), `forceFallback: true` (needed for Esc, below), `fallbackTolerance: 3`, `delay: 100`, `delayOnTouchOnly: true`, `animation: 200`, `ghostClass: "is-ghost"`; `disabled` without `can_move`. Drop handling: [web-api.md](web-api.md#website-routes), Board drag and drop. |
| Column drag | Owner only: one Sortable on `.board` with `draggable: ".board-column[data-tag-id]"` (so `open` and `closed` never move), `handle: ".board-column-header"`, `filter: "button, a, input"`, `preventOnFilter: false`, `forceFallback: true`, the same `delay` and `animation`; `onMove` returns `false` when the target is not a tag column, so nothing is placed before `open` or after `closed` (FR-KBN-047). On end, the `PATCH` of [web-api.md](web-api.md#website-routes), Board drag and drop. |
| Esc during a drag | SortableJS documents no Escape handling [S118]. `forceFallback` makes Sortable drag with pointer events instead of the browser's native drag, so `keydown` reaches the page during a drag. On Escape while a drag is in progress, `planner.js` marks the drag cancelled, puts the dragged element back at `oldDraggableIndex` of `from`, hides the drag image, and returns `false` from `onMove` until the drag ends; on `onEnd` a cancelled drag sends no request (FR-KBN-051). That native drag withholds `keydown` from the page is not stated in these sources; `forceFallback` avoids depending on it. The behaviour under `forceFallback` is confirmed by the browser check only (TOQ-056). |
| Keyboard | On a focused card: Up and Down move the focus to the previous and next card of its column; Left and Right to the card at the same index of the nearest column to that side that holds cards, else its last card; Enter opens the drawer (FR-KBN-052). Ignored while focus is in an input or the drawer. |
| CSP | No new script: Sortable, htmx, Tabler's Bootstrap and `planner.js` only. `style` attributes carry only typed values: the column's tag colour and the photo URL built from the user `id` (SE7). |

Icons added ([Template icons](#template-icons)): `alert-octagon`, `book`, `bug`, `bulb`, `calendar`, `checkbox`, `chevron-down`, `chevron-left` (pagination block; P, rmp #232), `chevron-right`, `crown`, `dots-vertical`, `flask`, `lock`, `maximize`, `minimize`, `search`, `subtask`, `tool`, `x` [S113], each `icons/outline/{name}.svg` copied as `icon-{name}.svg` with `stroke-width="1.5"`, with its `SHA256SUMS` entry in `crates/planner-web/assets/vendor/tabler-icons/SHA256SUMS`, its `.ti-{name}` rule in `planner.css` and its entry in the embedded asset list. Kind icons (FR-KBN-040): `epic` `crown`, `feature` `bulb`, `userstory` `book`, `task` `checkbox`, `defect` `bug`, `refactoring` `tool`, `spike` `flask`, `issue` `alert-octagon`, each followed by the kind literal in `visually-hidden`, its text alternative. Already vendored and reused: `layout-kanban`, `filter`, `settings`, `plus`, `run`, `rocket`, `user`.

### Error display

A18. (U, 2026-12-03, rmp #197, unless marked.) Transport of a refusal (status, `HX-Retarget`, `HX-Reswap`, error page): [web-api.md](web-api.md#website-routes), Refusals. This section fixes what the user sees, on every page and form of the WEBSITE. Accessibility basis: WCAG 2.2 SC 3.3.1 (the item in error is identified and the error described in text), SC 3.3.3 (suggestions for correction provided) and SC 2.4.3 (focus order preserves meaning and operability) [S123].

| Aspect | Rule |
|--------|------|
| Classes of error | A **field error** is an `errors` entry of a `VALIDATION_FAILED` refusal ([web-api.md](web-api.md#errors)), or the entry of a [field-bound refusal](#field-bound-refusals), whose `field` resolves to a control ([Field to control](#field-to-control)): it is shown next to that control. Everything else is a **general error**, shown in the top error area `<div id="errors">`: every other refusal (409 business rules, 400 `INVALID_REQUEST`, 403, 404, 408, 413, 429, 5xx, `CSRF_REJECTED`), and each entry that resolves to no control. A form number the presentation layer cannot parse is a `VALIDATION_FAILED` field error, not an `INVALID_REQUEST` ([web-api.md](web-api.md#website-form-numbers); U, 2026-12-03). |
| Mechanism | The server renders every message; `planner.js` moves each field message from the error fragment to its control. The error response is unchanged in transport: one error fragment, retargeted to `#errors`. After the swap, `planner.js` resolves each field entry against the submitting form and relocates it; what it cannot place stays in the alert. The submitting form is never swapped on a refusal, so every value the user entered stays as entered. (B, within the user's goal) |
| Why not a re-rendered form | Rejected: the server re-rendering the submitting form with the errors and the submitted values. (1) Each form template renders typed business outputs (LA28) and would need a second input of raw submitted strings, including values no domain type can hold (a 201-character title). (2) A refusal with general and field errors would need two swap targets, the form and `#errors`, instead of one retarget. (3) State that lives only in the page would be lost or must be rebuilt: the owner and member search results outside the form, the board form's tag columns built by `planner.js`, open `<details>`. (4) Edit forms sit in table rows targeted with `closest tr`, so each family would need its own retarget. The chosen mechanism needs one routine for every form. Every WEBSITE write is already an htmx or `planner.js` request (no form has an `action`), so it adds no script dependency. Messages stay askama-escaped [S112] and the catalogue stays in `planner-web`. `planner.js` copies text with `textContent` and sets only classes and attributes, which SE7 allows ([security.md](security.md#content-security-policy)). The error fragment stays one template, rendered with one allocation (T9). |
| Error fragment | `fragments/error.html`, Tabler's dismissible danger alert [S127]: `<div class="alert alert-danger alert-dismissible" role="alert" data-status="{status}" data-code="{code}" data-requirement="{requirement}">` (`data-requirement` only when set), with the icon, `<h3 class="alert-heading">{heading}</h3>` and an `alert-description` that holds `<p>{message}</p>`, heading and message from [Error messages](#error-messages), then, for `VALIDATION_FAILED` and for a [field-bound refusal](#field-bound-refusals), `<ul class="alert-list">` with one `<li data-field="{field}" data-code="{code}" data-requirement="{requirement}"><span class="field">{field}</span>: <span class="message">{message}</span></li>` per entry, in order. The problem's `detail` is not shown; it stays unchanged in `/api/v1` ([web-api.md](web-api.md#errors)). Last comes `<p class="text-secondary mb-0">Request id: <code class="request-id">{request_id}</code></p>`, kept for support (P7), and `<button type="button" class="btn-close" data-bs-dismiss="alert" aria-label="close"></button>` [S127]. `status`, `code` and `requirement` are not shown as text; tests read them from the `data-` attributes. The error page (`error.html`) renders the same fragment without the close button, because it loads no script ([web-api.md](web-api.md#website-routes), Refusals). Its `<div id="errors">` carries neither `aria-live` nor `tabindex`, as `layout.html` carries no `aria-live`: the alert's `role="alert"` is itself the live region [S124], and no script moves focus on that page. (Error page: B, coordinator, 2026-12-03) |
| Field mark | For each placed entry, `planner.js`: adds `is-invalid` to the control; sets `aria-invalid="true"` [S123]; creates `<div class="invalid-feedback d-block" id="{control id}-error" data-code="{code}">` holding the entry's message text, with a generated unique id when the control has none; and appends that id to the control's `aria-describedby`, keeping existing ids [S122]. Then it removes the `li` from the alert. Placement: as the last child of the control's `.input-group`, which also gets `has-validation` [S122]; else, when the control's parent is a `d-flex` row (the tag colour well), right after that parent; else right after the control. `d-block` makes the message visible wherever it sits, because Tabler shows `.invalid-feedback` only as a later sibling of an `.is-invalid` element [S127]. Tabler styles `.is-invalid` on `.form-control`, `.form-select`, `.form-check-input` and `.form-control-color` [S127], and its invalid-state icons are served locally ([Tabler CSS icon overrides](#tabler-css-icon-overrides), rows 10–13). |
| Alert after placement | When every entry has been placed, the alert is removed, so `#errors` is empty. Otherwise the alert stays with its heading and message from [Error messages](#error-messages) and the entries left in the list. |
| Focus | After the swap, focus goes to the element that is visually first with an error. If `#errors` still holds content, that is `#errors`, because it precedes the page content. Otherwise it is the first `.is-invalid` control in DOM order within the form's scope ([Field to control](#field-to-control)). `planner.js` calls `focus()`, which scrolls the element into view, centred [S125]. `#errors` in `layout.html` carries `tabindex="-1"`: programmatically focusable, not in the tab sequence [S125]. It no longer carries `aria-live`, because the alert's `role="alert"` is itself an assertive, atomic live region [S124]; the static 500 body of a failed render, which has no alert, is reached by the focus. WAI-ARIA 1.2 advises `alertdialog` when focus moves to a message [S124]. It is not used: the message is an inline part of the page, not a dialog; focus goes to its container, and the user's goal requires the focus move. Templates do not reorder error-bearing elements visually (no flex `order`, no absolute positioning), so DOM order is visual order. (Focus target and live region: B) |
| Hook | `htmx:after:swap`, dispatched on the request's source element (on the swap target when the source element is no longer connected), with `detail.ctx` holding `sourceElement`, `sourceEvent`, `target` (after `HX-Retarget`) and `response.status` [S86, S126]. `planner.js` listens on `document` and acts when `ctx.response.status` ≥ 400 and `ctx.target` is `#errors`. When the board move or order request of `planner.js` is refused, its fetch writes the fragment into `#errors` and calls the same routine with no form: every entry stays in the alert. |
| Closing the alert | The close button uses the Alert component of the bundled Bootstrap JavaScript. A `click` listener on `document` for `[data-bs-dismiss="alert"]` closes the closest `.alert`: it triggers the cancellable, bubbling `close.bs.alert` on it, then removes the element and triggers `closed.bs.alert` on the detached element [S127]. That code is in `tabler.min.js`, served from `'self'`, with no `eval` or `new Function` [S104], so it runs under SE7. Only the alert is removed; `#errors` stays in place for the next refusal. Focus after closing: `planner.js` handles `close.bs.alert` on `document`, so it runs before the removal, and for an alert inside `#errors` it moves focus to the first `.is-invalid` control of the last refused form's scope. Failing that, it moves focus to the control that sent the request: the submit event's `submitter` for a form, otherwise the source element, when still connected and enabled. Failing that, it moves focus to `#errors`. This returns the user to where they were acting (SC 2.4.3 [S123]) instead of leaving focus on a removed element. (Focus after closing: B) |
| Clearing on a new request | On `htmx:before:request` [S126] with a method other than `GET`, compared case-insensitively, `planner.js` clears `#errors` and every field mark of the source form's scope: class, `aria-invalid`, the message element and its id in `aria-describedby`. The board move and order fetches clear `#errors` before they are sent. A successful response therefore shows no earlier error, and a new refusal replaces the old one. `GET` requests (search, "Load more") clear nothing. |
| Clearing on edit | On `input` and `change` of a control marked `is-invalid`, `planner.js` clears that control's mark when both conditions hold. (1) The value differs from the refused value, which `planner.js` records at marking time; for a checkbox, the checked state. (2) `control.validity.valid` is true, using the constraint attributes of [Constraint attributes](#constraint-attributes); with none, this is always true. Reading `validity` fires no `invalid` event, unlike `checkValidity()`. A cross-field error (`END_BEFORE_START` on `enddt`) clears on an edit of its own control only. The server validates again on every submit; clearing is display only. |
| Language | English, the WEBSITE language (`<html lang="en">`, A16). |

#### Field to control

The form's **scope** is `form.closest("[data-error-scope]")`, or the form itself. The **submitting form** is `ctx.sourceElement` when it is a `form`, otherwise its form owner (`.form`). An entry with `field` *F* resolves, in this order, to:

1. the element in the scope that matches `[data-error-for~="F"]`, an explicit anchor;
2. the single control of `form.elements` named *F* that is not `type="hidden"` and not disabled (`form.elements` includes controls outside the form tied to it by a `form` attribute);
3. without a submitting form, the source element itself when it is a control named *F*, as with the user searches' `q`.

More than one candidate in step 2 (repeated fields), or none, leaves the entry in the alert. Field names equal control names except where an anchor is listed. No form splits one field over several controls: dates are one `type="date"` input, date-times one `type="datetime-local"` input ([web-api.md](web-api.md#website-routes), Request bodies).

| Form family | Templates | Placed by name | Anchors (`data-error-for`) | Stays in the alert |
|-------------|-----------|----------------|-----------------------------|--------------------|
| Admin projects | `fragments/admin_project_form.html` | `name` | `owners` on the owner search input; the `section` carries `data-error-scope`, because that input sits outside the form | — |
| Project description | `fragments/project_desc_form.html` | `desc` | — | — |
| Members | `members.html` (add form), `fragments/member_row.html` | `role` | `user` on the member search input; the add card's body carries `data-error-scope` | — |
| User searches | `members.html`, `fragments/admin_project_form.html` (no form) | `q` (step 3) | — | — |
| Work Items | `fragments/wi_form.html` | `kind`, `title`, `desc`, `parent`, `sprint`, `release`, `planstart`, `planend`, `starteddt`, `assignee` (create mode) | — | — |
| Work Item actions | `fragments/wi_summary.html`, `wi_tags.html`, `wi_blocks.html`, `wi_assign_form.html` | `wiid` (blocking-link forms; client check: [Blocking-link check](#blocking-link-check)); `assignee` (assignee form; P, rmp #217) | — | — |
| Comments | `fragments/comment_form.html`, `comment_edit.html` | `kind`, `text` | — | — |
| Tags | `fragments/tag_form.html` | `name`, `value`, `color` (colour well), `desc` | — | — |
| Sprints | `fragments/sprint_form.html` | `name`, `goal`, `startdt`, `enddt` | — | — |
| Releases | `fragments/release_form.html`, `release.html` (release action) | `name`, `desc`, `plandt`, `releaseddt` | — | `releaseddt` on the create and edit forms, which have no such control |
| Boards | `fragments/board_new.html`, `board_config.html` | `name` | `tags` on the tag-add select of macro `tag_col_add` | — |
| Board move and order | `planner.js` (no form) | — | — | `wiid`, `from`, `to`, `anchor`, `place` |
| Profile | `fragments/profile_form.html` (own profile and `/admin/users/{id}`), `fragments/photo.html` | `name`, `email`, `displayname`, `photo` | — | — |
| Column cards | the pager item of a board column (`limit`, `offset`; the page itself sends only valid values) | — | — | `limit`, `offset` |

##### Field-bound refusals

A business-rule refusal that, on a given route, names exactly one control of the submitting form is shown next to that control, as the user's goal asks for field-specific errors: the uniqueness codes, and the codes whose only correctable value on that route is one control. The presentation layer renders the error fragment of such a refusal, on the routes listed, with the heading of its status and the `VALIDATION_FAILED` message of [Error messages](#error-messages), and one entry: `field` as below, `code` and `requirement` those of the refusal, message the refusal's message from [Business-rule messages](#business-rule-messages). `planner.js` places it as any field entry; the status, the alert's `data-code` and `/api/v1` are unchanged. Every other business-rule code, and these codes on any other route, stay general errors. (B, coordinator, 2026-12-03; non-uniqueness codes: B, coordinator, 2026-12-03, second decision)

| `code` | Routes (WEBSITE) | `field` | Control |
|--------|------------------|---------|---------|
| `TAG_DUPLICATE` | `POST /projects/{p}/tags`, `PATCH /projects/{p}/tags/{id}` | `name` | tag `name`; the message names both fields, and the mark clears on an edit of `name` only, as `END_BEFORE_START` ([Error display](#error-display), Clearing on edit) |
| `SPR_NAME_TAKEN` | `POST /projects/{p}/sprints`, `PATCH /projects/{p}/sprints/{id}` | `name` | Sprint `name` |
| `REL_NAME_TAKEN` | `POST /projects/{p}/releases`, `PATCH /projects/{p}/releases/{id}` | `name` | Release `name` |
| `KBN_NAME_TAKEN` | `POST /projects/{p}/boards`, `PATCH /projects/{p}/boards/{id}` | `name` | board `name` |
| `KBN_DUPLICATE_COLUMN` | same | `tags` | anchor `tags`, the tag-add select |
| `ACC_ALREADY_MEMBER` | `POST /projects/{p}/members` | `user` | anchor `user`, the member search input |
| `WI_LINK_EXISTS` | `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}` | `wiid` | the blocking-link form's `wiid` |
| `DUPLICATE` | `POST /admin/projects` | `name` | admin project `name`. A duplicate project name (FR-PRJ-006) has no code of its own: `uq_projects_name` maps to `DUPLICATE` without `requirement` ([web-api.md](web-api.md#status-mapping)), and it is the only unique key that route can violate with that code |
| `CLS_PARENT_CLOSED` | `POST /projects/{p}/workitems` | `parent` | Work Item `parent`. On `/reopen` the code names no control and stays general. |
| `CLS_NEW_PARENT_CLOSED` | `POST /projects/{p}/workitems`, `PATCH /projects/{p}/workitems/{id}` | `parent` | Work Item `parent` |
| `WI_PARENT_NOT_ALLOWED` | `PATCH /projects/{p}/workitems/{id}` | `parent` | Work Item `parent`; the edit form has no `kind` control (FR-WI-010). On `POST`, `kind` and `parent` are both controls, so the code stays general. |
| `SPR_KIND_NOT_ALLOWED` | `PATCH /projects/{p}/workitems/{id}` | `sprint` | Work Item `sprint`; on `POST`, as `WI_PARENT_NOT_ALLOWED` |
| `REL_KIND_NOT_ALLOWED` | `PATCH /projects/{p}/workitems/{id}` | `release` | Work Item `release`; on `POST`, as `WI_PARENT_NOT_ALLOWED` |
| `SPR_ASSIGNMENT_FROZEN` | `POST /projects/{p}/workitems`, `PATCH /projects/{p}/workitems/{id}` | `sprint` | Work Item `sprint` |
| `REL_ASSIGNMENT_FROZEN` | same | `release` | Work Item `release` |
| `WI_ASSIGNEE_INELIGIBLE` | `POST /projects/{p}/workitems`, `PATCH /projects/{p}/workitems/{id}` (assignee form) | `assignee` | the `assignee` select (P, rmp #217) |
| `WI_SELF_BLOCK`, `WI_BLOCKING_CYCLE`, `CLS_LINK_TO_CLOSED_ITEM`, `WI_BLOCKER_NOT_ISSUE` | `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}` | `wiid` | the blocking-link form's `wiid`, its only control. `WI_BLOCKER_NOT_ISSUE` concerns the typed id on the "Blocking Issue id" form; the "Blocked Work Item id" form is rendered only when the shown Work Item can block (`can_block`). |
| `REL_DATE_IN_FUTURE` | `POST /projects/{p}/releases/{id}/release` | `releaseddt` | release action `releaseddt` |
| `KBN_TOO_MANY_COLUMNS` | `POST /projects/{p}/boards`, `PATCH /projects/{p}/boards/{id}` | `tags` | anchor `tags`, the tag-add select |
| `ACC_USER_DEACTIVATED` | `POST /projects/{p}/members` | `user` | anchor `user`, the member search input. `ACC_NO_PROFILE` is not raised here; an id of no user is a general `NOT_FOUND` (FR-ACC-023, [web-api.md](web-api.md#member-designation)). |
| `ACC_NO_PROFILE`, `ACC_USER_DEACTIVATED` | `POST /admin/projects` | `owners` | anchor `owners`, the owner search input |
| `ACC_LAST_OWNER` (FR-ACC-014) | `PATCH /projects/{p}/members/{user_id}` | `role` | the member row's `role` select |

Not field-bound, because no control of the submitting form holds the refused value: `TAG_ALREADY_APPLIED` (apply-tag dropdown), `SPR_ALREADY_ACTIVE`, `ACC_LAST_ADMIN`, `ACC_LAST_OWNER` on `DELETE` and on deactivation, and every code raised by a button-only action (close, reopen, activate, delete, deactivate, revoke) or by a board move.

##### Blocking-link check

On submit of a blocking-link form (`data-block-url`, [web-api.md](web-api.md#website-routes)), `planner.js` trims `wiid` and accepts it only when it is digits with at least one non-zero digit, a positive whole number (leading zeros allowed). Otherwise it clears the form's marks, marks `wiid` as a `MALFORMED` field error with the message the server rendered into the form's `data-wiid-message` attribute from the catalogue entry (`MALFORMED`, `wiid`), "Enter a Work Item id (a whole number above 0)." ([Field messages](#field-messages)), moves focus to `wiid`, and sends no request. Why: the id is substituted into the URL path, and a path segment that does not parse is a general 400 `INVALID_REQUEST` ([web-api.md](web-api.md#status-mapping)), so the server cannot return it as a field error. A positive whole number the server cannot parse, or one naming no Work Item, gets the server's refusal. (B, coordinator, 2026-12-03; implemented in `6ea8af1`)

#### Field messages

The catalogue `crate::templates::messages` of `planner-web` maps an entry to its message. Lookup order: (`code`, `field`, `requirement`), then (`code`, `field`), then (`code`). Each message is one short sentence that says how to correct the value (SC 3.3.3 [S123]), with the limit the rule defines ([domain-model.md](domain-model.md#value-objects)). Every `code` of the closed set ([web-api.md](web-api.md#field-error-codes)) has a generic entry. An entry with an unknown code shows "This value was refused." "Characters" means code points.

| `code` | `field` (requirement) | Message |
|--------|-----------------------|---------|
| `REQUIRED` | — | Enter a value. |
| `REQUIRED` | `kind`, `role`, `user` | Choose a kind. / Choose a role. / Choose a user. |
| `REQUIRED` | `owners` | Choose at least one owner. |
| `REQUIRED` | `anchor`, `place` | The drop position is incomplete. |
| `TOO_LONG` | — | The value is too long. |
| `TOO_LONG` | `title`; `name` (FR-SPR-024, FR-REL-021, FR-KBN-022); `displayname` | Use at most 200 characters. |
| `TOO_LONG` | `name` (FR-IDN-022); `email` | Use at most 64 characters. |
| `TOO_LONG` | `name`, `value` (FR-TAG-014); `name` (FR-PRJ-005) | Use at most 50 characters. |
| `TOO_LONG` | `deviceid` | Enter exactly 24 letters or digits. |
| `TOO_LONG` | `desc`, `goal`, `text` | The text is too long: the limit is 16,777,215 bytes. |
| `TOO_LONG` | `photo` | Choose a file of at most 2 MiB. |
| `TOO_SHORT` | — | Enter at least 2 characters. |
| `MALFORMED` | — | Check the format of this value. |
| `MALFORMED` | `name`, `value` (FR-TAG-012, FR-TAG-014) | Use 1 to 50 characters: lower-case letters, digits, _ or -. |
| `MALFORMED` | `name` (FR-PRJ-005) | Start with a lower-case letter, then use up to 49 lower-case letters, digits or _. |
| `MALFORMED` | `deviceid` | Enter exactly 24 letters or digits. |
| `MALFORMED` | `email` | Enter a valid e-mail address. |
| `MALFORMED` | `color` | Choose a colour. |
| `MALFORMED` | `planstart`, `planend`, `startdt`, `enddt`, `plandt`, `releaseddt` | Enter a date as YYYY-MM-DD. |
| `MALFORMED` | `starteddt` | Enter a UTC date and time as YYYY-MM-DDTHH:MM:SS. |
| `MALFORMED` | `kind`, `role`, `order`, `place`, `sprint`, `release`, `user`, `owners`, `tags`, `assignee` | Choose a value from the list. |
| `MALFORMED` | `parent`, `wiid`, `anchor` | Enter a Work Item id (a whole number above 0). |
| `MALFORMED` | `from`, `to` | Enter a column id (a whole number above 0). |
| `MALFORMED`, `OUT_OF_RANGE` | `offset` | Enter a whole number of at least 0. |
| `OUT_OF_RANGE` | — | The value is outside the allowed range. |
| `MALFORMED`, `OUT_OF_RANGE` | `limit` | Enter a whole number from 1 to 200. |
| `OUT_OF_RANGE` | `tags` | A column position is outside the board. |
| `END_BEFORE_START` | — | The end date must be on or after the start date. |
| `REPEATED` | — | An entry is given more than once. |
| `REPEATED` | `owners`, `wiid` | An owner is chosen more than once. / A card is named more than once. |
| `NOT_A_PERMUTATION` | — | Name each tag column of the board exactly once. |
| `NOT_IN_COLUMN` | — | A card named is not in this column. |
| `NOT_SETTABLE` | — | This value cannot be set here. |
| `NOT_SETTABLE` | `releaseddt` | The release date is set only by releasing the Release. |
| `NOT_SETTABLE` | `wip_limit` | Only a tag column can have a WIP limit. |
| `MALFORMED`, `OUT_OF_RANGE` | `wip_limit` | Enter a whole number from 1 to 65,535. |
| `UNKNOWN_FIELD` | — | This filter field does not exist here. |
| `OPERATOR_NOT_ALLOWED` | — | This filter does not take that operator or value. |
| `SINGLE_VALUE` | — | This filter takes one value only. |
| `LIMIT_EXCEEDED` | — | The filter has too many conditions or values. |

#### Error messages

The alert's heading and message come from the same catalogue, `crate::templates::messages`, keyed on the refusal's `code` (and `requirement` where a row names one), never on `detail`. Each message is written for a WEBSITE user: what happened and, where possible, what to do (SC 3.3.3 [S123]). The request id stays visible in the alert (P7). Codes only `/api/v1` returns (`TOKEN_MISSING`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED`, `DEVICE_MISMATCH`, `HTTPS_REQUIRED`, `ACC_USER_AMBIGUOUS`, which needs an `email` the WEBSITE never sends ([web-api.md](web-api.md#member-designation)), and the token endpoint codes of [web-api.md](web-api.md#token-endpoint)) have no entry and take the fallbacks. `IDN_NO_PHOTO` has no entry either: the WEBSITE photo route answers it with an empty 404 ([web-api.md](web-api.md#website-routes)). (B, coordinator, 2026-12-03, within the user's goal U 2026-12-03)

**Headings.** The first matching row applies.

| Match | Heading |
|-------|---------|
| `VALIDATION_FAILED`, `IMAGE_TOO_LARGE` | Check your input |
| `AUTH_LOGIN_INVALID`, `AUTH_IDP_UNAVAILABLE` | Sign-in failed |
| `IDN_DEACTIVATED` | Account deactivated |
| `CSRF_REJECTED` | Page out of date |
| `RETRY_EXHAUSTED`, `POOL_EXHAUSTED` | Server busy |
| `REQUEST_TIMEOUT`, `PROCESSING_TIMEOUT` | Timed out |
| status 400 | Request not understood |
| status 403 | Not allowed |
| status 404 | Not found |
| status 409, 422 | Could not make this change |
| status 413 | Too large |
| status 429 | Too many requests |
| any other 4xx | Request refused |
| 5xx | Something went wrong |

**Messages, generic codes.** A code with no row, or a business-rule code with no row in [Business-rule messages](#business-rule-messages), takes the fallback of its status class.

| `code` | Message |
|--------|---------|
| `VALIDATION_FAILED` | Some values were not accepted. Correct them and try again. |
| `INVALID_REQUEST` | The request could not be read. Reload the page and try again. |
| `IMAGE_TOO_LARGE` | The image is too large to process. Choose a smaller image. |
| `AUTH_LOGIN_INVALID` | Sign-in could not be completed. Sign in again. |
| `FORBIDDEN` | You do not have permission to do this. |
| `IDN_DEACTIVATED` | Your account is deactivated. Contact a platform administrator. |
| `CSRF_REJECTED` | This page is out of date. Reload it and try again. |
| `NOT_FOUND` | This item was not found. It may have been deleted, or you may not have access to it. |
| `DUPLICATE` | This already exists. Use a different value. |
| `DUPLICATE` on `POST /admin/projects` | A project with this name already exists. |
| `IN_USE` | This item is still in use and cannot be deleted. |
| `REFERENCE_NOT_FOUND` | Something this change refers to no longer exists. Reload the page and try again. |
| `REQUEST_TIMEOUT` | The request took too long to arrive. Try again. |
| `PAYLOAD_TOO_LARGE` | What you sent is too large. Shorten it, or choose a smaller file. |
| `RATE_LIMITED` | Too many requests in a short time. Wait a moment and try again. |
| `AUTH_IDP_UNAVAILABLE` | The sign-in service is not available. Try again in a few minutes. |
| `PROCESSING_TIMEOUT` | The server took too long to respond. Reload the page to see whether the change was made. |
| `RETRY_EXHAUSTED`, `POOL_EXHAUSTED` | The server is busy and the change was not made. Try again in a moment. |
| `ID_SPACE_EXHAUSTED` | No more items of this kind can be created. Contact a platform administrator. |
| `INTERNAL` | Something went wrong on the server. Try again; if it happens again, give the request id to an administrator. |
| fallback 4xx | The request was refused. |
| fallback 5xx | As `INTERNAL`. |

##### Business-rule messages

One row per code of [web-api.md](web-api.md#business-rule-codes). The `CLS_*` codes serve card moves too (FR-KBN-013, FR-KBN-014). A code with rows per requirement (`ACC_LAST_OWNER`, `ACC_LAST_ADMIN`) takes the row of the refusal's `requirement`; with a `requirement` no row names, or none, it takes the code's first row. (B, coordinator, 2026-12-03)

| `code` (requirement) | Message |
|----------------------|---------|
| `CLS_OPEN_CHILDREN` | This Work Item has open children. Close them first. |
| `CLS_BLOCKED_BY_OPEN_ISSUE` | This Work Item is blocked by an open Issue. Close the Issue or remove the blocking link first. |
| `CLS_PARENT_CLOSED` | The parent Work Item is closed. Reopen it first, or choose an open parent. |
| `CLS_BLOCKS_CLOSED_ITEM` | This Issue blocks a closed Work Item. Remove that blocking link first. |
| `CLS_LINK_TO_CLOSED_ITEM` | An open Issue cannot block a closed Work Item. |
| `CLS_NEW_PARENT_CLOSED` | The chosen parent is closed. Choose an open parent. |
| `CLS_REOPEN_FROZEN` | This Work Item belongs to a closed Sprint or a released Release, so it cannot be reopened. |
| `CLS_ALREADY_CLOSED` | This Work Item is already closed. |
| `CLS_NOT_CLOSED` | This Work Item is already open. |
| `WI_KIND_IMMUTABLE` | The kind of a Work Item cannot be changed after it is created. |
| `WI_PARENT_NOT_ALLOWED` | A Work Item of this kind cannot have that parent. Choose a parent of an allowed kind. |
| `WI_BLOCKER_NOT_ISSUE` | Only an Issue can block another Work Item. |
| `WI_SELF_BLOCK` | A Work Item cannot block itself. |
| `WI_LINK_EXISTS` | This blocking link already exists. |
| `WI_BLOCKING_CYCLE` | This blocking link would create a cycle of blocking links. |
| `WI_DELETE_FROZEN` | This Work Item belongs to a closed Sprint or a released Release, so it cannot be deleted. |
| `WI_ASSIGNEE_INELIGIBLE` | Only an owner or member of this project can be assigned. Choose another user, or No assignee. (P, rmp #217) |
| `SPR_INVALID_TRANSITION` | A Sprint can only go from planned to active, and from active to closed. |
| `SPR_ALREADY_ACTIVE` | Another Sprint of this project is already active. Close it first. |
| `SPR_OPEN_ITEMS` | This Sprint has open Work Items. Close them or move them to another Sprint first. |
| `SPR_KIND_NOT_ALLOWED` | Epics and Features cannot be assigned to a Sprint. |
| `SPR_NAME_TAKEN` | Another Sprint in this project already has this name. Letter case and accents are ignored. |
| `SPR_ASSIGNMENT_FROZEN` | The Sprint is closed, so Work Items cannot be added to it, removed from it or moved out of it. |
| `SPR_HAS_ITEMS` | This Sprint has Work Items assigned, so it cannot be deleted. Move them out first. |
| `SPR_FROZEN` | This Sprint is closed and can no longer be edited. |
| `SPR_DELETE_CLOSED` | A closed Sprint cannot be deleted. |
| `REL_OPEN_ITEMS` | This Release has open Work Items. Close them or move them to another Release first. |
| `REL_KIND_NOT_ALLOWED` | Issues cannot be assigned to a Release. |
| `REL_NAME_TAKEN` | Another Release in this project already has this name. Letter case and accents are ignored. |
| `REL_UNRELEASE` | A released Release cannot be made unreleased. |
| `REL_ASSIGNMENT_FROZEN` | The Release is released, so Work Items cannot be added to it, removed from it or moved out of it. |
| `REL_HAS_ITEMS` | This Release has Work Items assigned, so it cannot be deleted. Move them out first. |
| `REL_DATE_IN_FUTURE` | The release date cannot be later than today (UTC). |
| `REL_FROZEN` | This Release is released and can no longer be edited. |
| `REL_DELETE_RELEASED` | A released Release cannot be deleted. |
| `TAG_ALREADY_APPLIED` | This Work Item already has this tag. |
| `TAG_DUPLICATE` | A tag with this name and value already exists in this project. |
| `KBN_DUPLICATE_COLUMN` | A tag can be a column of a board only once. |
| `KBN_NAME_TAKEN` | Another board in this project already has this name. Letter case and accents are ignored. |
| `KBN_TOO_MANY_COLUMNS` | A board can have at most 50 tag columns. |
| `KBN_POSITION_EXHAUSTED` | This column has no room for another card. Reorder its cards by hand, then try again. |
| `ACC_ALREADY_MEMBER` | This user is already a member of this project. |
| `ACC_LAST_OWNER` (FR-ACC-014) | A project must keep at least one owner. Make another member an owner first. |
| `ACC_LAST_OWNER` (FR-IDN-018) | This user is the last owner of a project. Make another member an owner of each such project first. |
| `ACC_LAST_ADMIN` (FR-ACC-016) | The platform must keep at least one active administrator. Make another user an administrator first. |
| `ACC_LAST_ADMIN` (FR-IDN-020) | This user is the last active administrator, so they cannot be deactivated. Make another user an administrator first. |
| `ACC_NO_PROFILE` | This user has never signed in, so they cannot be given a role yet. |
| `ACC_USER_DEACTIVATED` | This user is deactivated and cannot be given a role. |
| `IDN_ALREADY_DEACTIVATED` | This user is already deactivated. |
| `IDN_NOT_DEACTIVATED` | This user is already active. |
| `AUTH_ALREADY_REVOKED` | This token is already revoked. |
| `AUTH_REQUEST_INVALID` | This sign-in request from the command line is not valid. Start it again with `planner auth login`. (P) |

Grounds: the rules of the codes' requirements ([web-api.md](web-api.md#business-rule-codes)); `KBN_POSITION_EXHAUSTED`'s remedy because a manual reorder renumbers the column `1…n` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)); `RETRY_EXHAUSTED` and `POOL_EXHAUSTED` because nothing was committed, `PROCESSING_TIMEOUT` because the change may have been committed ([web-api.md](web-api.md#status-mapping), P5).

#### Constraint attributes

Every WEBSITE `form` carries `novalidate`, so the browser never blocks a submission and the server stays the authority (LA10). The no-validate state comes from the form owner's `novalidate` [S125], and htmx 4.0.2 skips its own validation for a form whose `noValidate` is true [S126]. Templates carry an HTML constraint attribute only where it states the functional rule exactly. `planner.js` uses these attributes only to decide [Clearing on edit](#error-display). (B)

| Attribute | Controls | Rule mirrored |
|-----------|----------|---------------|
| `required` | Work Item `kind`, `title`; comment `kind`, `text`; tag `name`; Sprint `name`, `startdt`, `enddt`; Release `name`; release action `releaseddt`; board `name`; admin project `name` | the field's `REQUIRED` rule |
| `pattern="[a-z0-9_\-]{1,50}"` | tag `name`, `value` | FR-TAG-012, FR-TAG-014 |
| `pattern="[a-z][a-z0-9_]{0,49}"` | admin project `name` | FR-PRJ-005 |
| `type="email"` | profile `email` | WHATWG valid e-mail address (FR-IDN-022) |

The browser compiles `pattern` with the `v` flag, anchored as `^(?:…)$` [S125]; the hyphen is escaped because a literal `-` in a `v`-mode class is not confirmed in the official documentation. The browser check covers the compiled patterns ([testing.md](testing.md#website-render-tests)). `maxlength` is not used. Its length is the value's length in UTF-16 code units, while the rules count code points [S125]. User agents may also stop input beyond it [S125], which would refuse values the rules accept. Length-only rules (`title`, names, `email` length, `LongText`) therefore clear on any change of value.

### Template icons

A15. (U, 2026-12-04, rmp #199, unless marked.) User decision: Tabler's recommendations, without the SVG embedded in the HTML. The server's HTML carries no `<svg>` icon; the one `tabler.min.js` injects is hidden and replaced by a mask (Overflow icon, below).

| Aspect | Rule |
|--------|------|
| Markup | Macro `icon` in `crates/planner-web/templates/macros.html`: `<span class="icon ti ti-{name}{extra classes}" aria-hidden="true"></span>`, `{name}` the Tabler Icons name, extra classes space-separated. Tabler's `icon` class keeps Tabler's sizing and placement rules (`.icon`, `.btn .icon`, `.avatar .icon`, `.dropdown-item-icon`, `.alert-icon`, …) [S104]. `tabler.min.css` 1.8.0 has no `.ti` selector [S104]. |
| Files | For each icon in use, a copy of `icons/outline/{name}.svg` of `@tabler/icons` 3.55.0 [S113] with the root `<svg>`'s `stroke-width="2"` replaced by `stroke-width="1.5"`, verbatim otherwise; stored as `icon-{name}.svg` in the folder of the overrides, with the package licence and a `SHA256SUMS` entry each ([Files](#tabler-css-icon-overrides)). Naming: no override file starts with `icon-` (all are `ti-…`), so the two sets cannot collide (`point` outline and the overrides' filled `ti-point.svg` included). A `-15` suffix is not used: published names already end in `-15` (`rewind-backward-15`, `rewind-forward-15`, `time-duration-15` [S106]); a subfolder is not used: URL names are flat, so it would not make the name unique ([Files](#tabler-css-icon-overrides)). No colour copy: a mask uses only the image's alpha values [S114]. (B, coordinator, 2026-12-04, rmp #199, from the user's fidelity instruction.) |
| Shared rule | `planner.css`: `.ti { background-color: currentColor; mask-repeat: no-repeat; mask-position: center; mask-size: contain }`. `display: inline-block`, `width` and `height` (`var(--tblr-icon-size)`, 1.25rem) come from Tabler's `.icon` and its context rules [S104] and are not redeclared. `currentColor` is the span's `color`, which Tabler's context rules set (`.btn .icon`, `.nav-link-icon`, `.dropdown-item-icon`, `.alert-icon`) [S104]. |
| Per icon | One rule per icon in use: `.ti-{name} { mask-image: url("vendor/tabler-icons/icon-{name}.svg") }`. `build.rs` rewrites the URL and fails the build on a missing file ([URLs in `planner.css`](#tabler-css-icon-overrides)). |
| Prefixes | None. Unprefixed `mask-image`, `mask-repeat`, `mask-position` and `mask-size` are supported from Chrome and Edge 120, Firefox 53 and Safari 15.4 [S131], below the browser floor ([above](#website-presentation)). `tabler.min.css` 1.8.0 uses no `-webkit-mask` property [S104]. |
| Tabler rules on `svg` | Selectors naming the `svg` element do not match the span. In use: `.nav-link-icon svg { display: block; height: 100%; margin-inline: auto }` [S104]; `planner.css` repeats it as `.nav-link-icon .icon`. In no template today: `.page-title svg`, `.empty-icon svg`, `.switch-icon svg`, `.avatar-upload svg` [S104]; an icon placed in one of these contexts needs the same repeat. `img, svg { vertical-align: middle }` is overridden by `.icon`'s `vertical-align: bottom` [S104]. |
| SVG properties | `stroke-width` (`.icon` 1.5; `.badge .icon`, `.card-stamp-icon .icon` 2), `fill` (`.icon-filled`) and `stroke` (`.vector-map-controls .icon`) [S104] have no SVG content to act on in a span; the mask draws the file's own stroke. Tabler's previews inline the published outline file with class `icon` (`shared/ui/Icon.astro`, `shared/lib/svg.ts` [S129]); its root `stroke-width="2"` is a presentation attribute, which has specificity 0 and is followed by all other author style sheets [S132], so `.icon`'s 1.5 applies. The copies carry 1.5 so the masks draw the previews' stroke, 1.5 on the 24 × 24 grid (B, coordinator, 2026-12-04, rmp #199). `.badge .icon` and `.card-stamp-icon .icon` (2) are in no template today; an icon placed there needs a copy at 2, the published file. |
| CSP | The URLs are same-origin and written in `planner.css`, not in a `style` attribute; they load as the overrides' files do ([CSP](#tabler-css-icon-overrides)), under SE7's `default-src 'self'` ([security.md](security.md#content-security-policy)). |
| Overflow icon | Source: `data-bs-toggle="nav-overflow"` on the menu `<nav>` in `layout.html`, Tabler's `nav-overflow` component, kept with `tabler.min.js` unpatched. On overflow, `tabler.min.js` 1.8.0 appends `button.nav-link.nav-overflow-toggle` holding `<span class="nav-overflow-icon">`, whose `innerHTML` is the default `moreIcon`: `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="icon">` with the three `<path>`s of the outline `dots` icon (`icons/outline/dots.svg` without its `M0 0h24v24H0z` frame path) [S104, S113]. Tabler's rules [S104]: `.nav-overflow { --tblr-nav-overflow-icon-size: 1.25rem }`; `.nav-overflow-icon { display: flex }`; `.nav-overflow-icon .icon { width: var(--tblr-nav-link-icon-width, var(--tblr-nav-overflow-icon-size)); height: var(--tblr-nav-link-icon-height, var(--tblr-nav-overflow-icon-size)) }`; `.navbar-expand-md .navbar-nav` sets `--tblr-nav-link-icon-width: 1.5rem` and `--tblr-nav-link-icon-height: 1.25rem` below 768px only, so the box is 1.5rem × 1.25rem below 768px and 1.25rem × 1.25rem from 768px; `.icon` sets `stroke-width: 1.5`; the stroke is `currentColor`, the toggle's `.nav-link` colour, as no rule sets `color` on the span or the `svg`. `planner.css` reproduces box and colour: `.nav-overflow-icon svg { display: none }` (specificity 0,1,1 over `.icon`'s `display: inline-block`), and `.nav-overflow-icon { width: var(--tblr-nav-link-icon-width, var(--tblr-nav-overflow-icon-size)); height: var(--tblr-nav-link-icon-height, var(--tblr-nav-overflow-icon-size)); background-color: currentColor; mask-image: url("vendor/tabler-icons/icon-dots.svg"); mask-repeat: no-repeat; mask-position: center; mask-size: contain }`. The span carries no `ti` class, so it declares the shared rule's properties itself; the width and height move to the span because the hidden `svg` no longer sizes it. `icon-dots.svg` is a copy as in Files, at 1.5. The `svg` stays in the DOM; nothing visible comes from it. |
| Out of scope | The Gantt chart's inline SVG (A4) is a data drawing, not an icon. |
| Upgrade duty | At every `@tabler/icons` upgrade, regenerate the copies of the icons in use from the new outline files and update their `SHA256SUMS` entries. |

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
| DA3 | Compile-time checked queries (`query!` family with cached data in `.sqlx`, checked locally by `make sqlx-check`, `cargo sqlx prepare --check`) for central-database SQL. Project-database SQL uses the runtime-checked `query` functions. The schema-setup builds leave the central SQL out (CG5). | `query!` accepts only a string literal [S29]; project SQL contains the database name chosen at runtime. Integration tests cover the project SQL ([testing.md](testing.md)). | U ("where feasible"), split: B |
| DA4 | Every connection runs with `time_zone = '+00:00'`. | NFR-DATA-001, [database-schema.md](database-schema.md#decisions) D6. This is the sqlx default (`timezone` = `Some("+00:00")`) [S29]; the server MUST NOT override it. | B |
| DA5 | Pool maximum: 32 connections, configurable ([operations.md](operations.md#configuration)). | Little's law: busy connections = arrival rate × mean hold time. At 200 req/s (NFR-PERF-002) and a conservative 50 ms mean hold time, about 10 are busy; simple operations (NFR-PERF-004) hold a connection for one short transaction (L6). 32 gives ≈ 3× headroom for bursts, lock waits and list operations, and stays below the MariaDB default `max_connections` of 151 [S11]. Measured at full volume with the required [buffer pool](database-schema.md#required-server-settings) (diagnostic run D3, [full-volume run](../benchmarks/performance.md#full-volume-run-on-the-raspberry-pi-5-2026-12-08)): at most 21 of 32 connections busy, mean 3.5; the pool filled only while MariaDB waited on disk reads with the 128 MiB default pool. | B; measured 2026-12-08 |
| DA6 | Prepared-statement cache: sqlx default, 100 statements per connection, LRU [S29]. | 32 × 100 = 3,200 server-side statements, below the default `max_prepared_stmt_count` of 16,382 [S11]. Project SQL differs per database name, so the cache holds the statements of recently used projects; a miss costs one extra prepare round trip and is also an eviction: `Com_stmt_close` ≈ `Com_stmt_prepare` (339,145 closes for 342,338 prepares at 100 projects, [statement-cache-alternatives.md](../benchmarks/statement-cache-alternatives.md#findings-outside-the-comparison)). Measured at full volume (500 projects, [full-volume run](../benchmarks/performance.md#full-volume-run-on-the-raspberry-pi-5-2026-12-08)): 47.6 % of executions needed a prepare, the same ratio as at 100 projects, and every target was met with the required [buffer pool](database-schema.md#required-server-settings) (diagnostic run D3). | B; measured 2026-12-08 |
| DA7 | Pool acquire timeout: 2 s. A request that gets no connection within it fails with 503 `POOL_EXHAUSTED` ([web-api.md](web-api.md#status-mapping)). | Bounds the wait under overload instead of queueing past NFR-PERF-003. | U |
| DA8 | Each new connection runs `SET SESSION innodb_lock_wait_timeout = 5` (an sqlx `after_connect` action [S29]). | [database-schema.md](database-schema.md#required-server-settings); 1205 is retried under L4. | U |
| DA9 | TLS to MariaDB: `PLANNER_DB_SSL_MODE`, one of sqlx's `disabled`, `preferred`, `required`, `verify_ca`, `verify_identity` [S29]; default `disabled`. | User's choice for a local or private database network. With `disabled`, credentials and data cross the network in plaintext; when the database is not on the same host or a private network, operators SHOULD set `required`, or `verify_identity` with `PLANNER_DB_SSL_CA`. | U |

## Code generation

A12. Decisions taken by the user on 2026-11-30 (**U**).

| # | Decision | Rationale |
|---|----------|-----------|
| CG1 | Tool: `tpl` **v0.1.3** (<https://github.com/FlavioCFOliveira/tpl>, MIT), a CLI that reads the structure of a MariaDB database (read-only session, `SELECT` only, against `INFORMATION_SCHEMA`) and renders MiniJinja templates [S76, S77]. Installed from the release asset `tpl-v0.1.3-<target>.tar.gz` (targets `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`, `aarch64-apple-darwin`) [S76]. The `Dockerfile` builder downloads the pinned version and verifies the archive against SHA-256 hashes pinned in that file, never against the release's `SHA256SUMS`; changing the version means updating the pinned hashes. Developers install the same version ([CONTRIBUTING.md](../../CONTRIBUTING.md)), and `make tools` checks it. | One version everywhere renders the same code. The archives and `SHA256SUMS` are not signed [S76], so a hash read from the release proves only that the archive matches that file; a hash pinned in the repository also detects an archive replaced after pinning. |
| CG2 | Project folder `.tpl/` at the repository root, created by `tpl init` [S77]. Versioned: `.tpl/templates/`, `.tpl/context/` and `.tpl/.gitignore`. Never versioned: `.tpl/.cfg` (per-machine database entries, written at mode 0600 [S77]) and `.tpl/.cache/`, both excluded by `.tpl/.gitignore`. | Generation reads neither: `tpl render --context` uses no database entry and no cache [S77], and renders in a project that has no `.cfg` [S79]. |
| CG3 | Schema source. The migration catalogues remain the source of truth of the schema ([database-schema.md](database-schema.md#catalogue)). A make target creates, on a MariaDB server, the central database `planner` by running the operator script (D3 `CREATE DATABASE` statement, [operations.md](operations.md#deployment) step 2) and sets it up through `ISchemaMigrator`, creates one reference project database through `IProjectProvisioner`, and runs `tpl schema dump --direct --no-cache` on each; it writes the output to `.tpl/context/central.json` and `.tpl/context/project.json`, which are committed. The `.tpl/.cfg` entries are named `central` and `project`; the reference project database is `planner_reference`. Templates MUST NOT use `database.name` of `project.json`. | `--direct` reads the database just built rather than a cached copy, and `--no-cache` writes nothing to `.tpl/.cache/` [S77]. Project SQL takes the database name at runtime (DA2). |
| CG4 | Dump check. `make tpl-context-check`, run locally as part of `make gates` (no hosted CI, U 2026-12-04), runs the CG3 make target against a fresh MariaDB into a temporary directory and compares each dump with its committed copy as JSON values, after removing `data.database.server`. A difference fails the gate. | `server` (`version`, `series`, `standing`) describes the server release, not the schema [S78]; observed value `11.8.9-MariaDB-ubu2404` [S79]. No other field is volatile: tpl does not carry table counters, sizes, timestamps or index cardinality [S78]; two dumps of one database are byte-identical [S79]; `now` is a render variable, not part of the dump [S77, S78]. Database and table collations are fixed by the D3 `CREATE DATABASE` statement of the operator script and of the provisioner; no MariaDB service pre-creates `planner` (O12). The schema has no trigger, view or routine, so their server-dependent fields (`definer`, `sql_mode`, `collation_connection` [S78]) do not occur. |
| CG5 | Generation at build time. The `build.rs` of `planner-data-mariadb` and of `planner-business` runs `tpl --tpl-dir <workspace>/.tpl render <template> --context <dump>` (with `--table <name>` for a per-table template) and writes the output under `OUT_DIR`; the crate includes it with `include!`. Nothing generated is committed. `build.rs` emits `cargo::rerun-if-changed` for `.tpl/templates` and `.tpl/context`. Before rendering, it runs `tpl version` and fails the build unless the output is exactly `tpl 0.1.3`; when `tpl` cannot be run, or prints another version, the message names the required version `tpl 0.1.3`, what was found, and [CONTRIBUTING.md](../../CONTRIBUTING.md). A failed render fails the build with tpl's error. With `PLANNER_NO_CENTRAL_SQL=1`, `build.rs` sets the cfg `planner_no_central_sql`, which leaves out only the central repositories and their SQL; only the schema-setup targets `make sqlx-schema` and `make tpl-context` build with it, and every other build includes them, compile-time checked (DA3). | Build scripts write only under `OUT_DIR`; a directory given to `rerun-if-changed` is scanned whole; a build script that exits non-zero halts the build and its output is shown [S80]. `tpl version` prints `tpl <version>`; `render` exits 65 or 66 on a template or input error [S77]. Building the central schema needs `planner-data-mariadb` to compile, while its central `query!` SQL needs that schema: the variable breaks the cycle (U, 2026-11-30). |
| CG6 | Data-layer scope (`planner-data-mariadb`), generated per table: the LA19 validation rules ([layered-architecture.md](layered-architecture.md#data-validation)): presence and non-empty text, nullability, numeric range of the type, `ENUM` membership from `values`, length in the column's unit (`VARCHAR`/`CHAR` from `length`, in characters; `TEXT` 65,535 and `MEDIUMTEXT` 16,777,215 bytes, from `data_type` [S73]), row `CHECK`s (CG9); the private row structs (LA8) and the binding of parameters and columns; the SQL of the capability operations the table's Caps allow ([repository catalogue](layered-architecture.md#repository-catalogue)): `get`, `exists`, `list` with its count, `list_all`, `get_locked`, `list_locked`, `create`, `update` of the mutable columns (R6), `delete`; the constraint catalogue (names of the `PRIMARY`, `UNIQUE`, `FOREIGN KEY` and `CHECK` constraints of each table) used by the error mapping. Hand-written: specific methods (R4) and the row-to-domain mapping that needs domain logic. | The rules follow the schema by construction. tpl defines `length` as the character maximum length [S78] but reports 65,535 for a `utf8mb4` `TEXT` column [S79], so byte limits come from `data_type`. Caps, mutable columns and `Filter` conditions (R2) are not in the dump; they come from CG8. |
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
| Login code and refresh credential purge | `DELETE` `auth_codes` whose `expiresdt` has passed ([security.md](security.md#consent)) (P); `DELETE` `refresh_credentials` with `replaced = 1` whose `issueddt` is 30 days old or more ([security.md](security.md#refresh); FR-AUTH-070). | [database-schema.md](database-schema.md#central-database-planner) |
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
| Missing file | A key whose file is absent is served as "no photo" (404 `IDN_NO_PHOTO`, FR-IDN-032; [web-api.md](web-api.md#status-mapping)), never as an error page. |

Layers: the business layer (Identity and Maintenance units) decides and processes; every file operation below (write, rename, modification time, listing, deletion) is an `IPhotoStore` call to the data layer ([layered-architecture.md](layered-architecture.md#other-data-layer-interfaces)).

Replacement order. Files are never deleted in the request; the [photo sweep](#periodic-tasks) deletes unreferenced files once they are older than the delay. A crash therefore leaves at most an unreferenced file and never a key without a file, and nothing but the filesystem and `users.photo_key` records what is pending.

1. Generate the new key. Write the processed image to the temporary file `<key>.tmp` in the photo directory itself, so that the rename is atomic, flush it to disk, and rename it to the new key's name. (Temporary name: U, 2026-11-30.) Its modification time is now, so the sweep cannot delete it before step 3 commits.
2. Set the old file's modification time to now. The old file is still referenced, so this is harmless if the request fails; after step 3 it starts the delay.
3. In one transaction: set `users.photo_key` to the new key; insert the audit entry. Commit.

Removal of a photo: step 2 for the current file, then commit `photo_key = NULL` with its audit entry. A replaced or removed file thus survives at least `PLANNER_PHOTO_DELETE_DELAY` after the change, which keeps it available to a backup taken in that window ([operations.md](operations.md#backup-and-restore)). Temporary files (`<key>.tmp`) left by a crash are swept by the same rule: name not a current `photo_key`, modification time older than the delay. (Mechanism: U; modification-time marking and order: B.)
