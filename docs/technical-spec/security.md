---
title: Security
status: draft
last-reviewed: 2026-12-03
related: [architecture.md, database-schema.md, data-integrity-and-concurrency.md, web-api.md, cli.md, operations.md, ../functional-spec/users-and-identity.md, ../functional-spec/cli-authentication.md, ../functional-spec/actors-and-roles.md]
---

# Security

## Overview

Trust boundaries: the browser and the CLI reach the server only through the TLS-terminating reverse proxy; the server trusts forwarded headers only from configured proxies; the Identity Provider is trusted for identity only (BR-IDN-001). Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| SE1 | WEBSITE login: OIDC authorization code flow with PKCE (S256), against any standards-compliant provider. Endpoints come from discovery; when the provider offers none, the authorization, token, UserInfo and JWKS endpoints MAY be configured explicitly. Issuer, client id and client secret are server configuration. Library: `openidconnect` 4.1.0 [S52]. Keycloak 26.8.2 [S46] is the reference provider for tests. | FR-IDN-001, FR-IDN-002, FR-IDN-024. Discovery is optional for providers [S36 §4], so explicit endpoints keep FR-IDN-024 satisfiable. PKCE needs no provider-side detection: a client sends the parameters to every server, and a server that does not support PKCE falls back to plain OAuth 2.0 [S37 §5]. | U |
| SE2 | Server-side sessions with an opaque cookie; idle timeout 8 h, absolute timeout 7 days. | [Below](#website-sessions). | U |
| SE3 | CSRF defence: `SameSite=Lax`, per-session synchronizer token, `Origin` check. | [Below](#csrf). | U |
| SE4 | CLI token secret `plnr_` + base64url without padding of 32 CSPRNG bytes; stored as SHA-256; sent as `Authorization: Bearer` with `X-Device-Id`, over HTTPS only. | [Below](#cli-tokens). | U |
| SE5 | In-memory rate limiting per token and per client IP with `governor` 0.10.4 keyed limiters in the server's own axum middleware; `429` with `Retry-After`. | [Below](#rate-limiting). Single instance (A1). | U (values: B; middleware: B) |
| SE6 | TLS terminates at a reverse proxy. The server listens on plain HTTP on an internal interface and trusts `X-Forwarded-For`/`X-Forwarded-Proto` only from configured proxies. | [Below](#reverse-proxy-and-client-address). | U |
| SE7 | Content Security Policy on the WEBSITE: `default-src 'self'`, `style-src-attr 'unsafe-inline'`, `base-uri 'none'`, `form-action 'self'`, `frame-ancestors 'none'`; the header is set by the presentation layer. Inline `style` attributes are allowed; inline scripts, event-handler attributes and `<style>` elements stay blocked. htmx's injected indicator stylesheet is disabled and its rules are in `planner.css`; htmx settle is off (`defaultSettleDelay:0`, no `settle:` swap modifier). | [Below](#content-security-policy). | U (2026-12-01; settle off: U, 2026-12-03; `style-src-attr`: U, 2026-12-03) |
| SE8 | The remembered project (FR-PRJ-014) is a host-only browser cookie, `__Host-planner_project`, holding the project name, written by the presentation layer on every full project page and independent of the session. | [Below](#remembered-project-cookie). FR-PRJ-014 keeps it per browser and across logins, so it is browser state, not a session or a database row. | B (coordinator, 2026-12-03) |

## OIDC login

Endpoints are WEBSITE routes, not `/api/v1`.

1. **Provider metadata.** If `PLANNER_OIDC_AUTH_ENDPOINT` is set, the server uses the explicitly configured endpoints and does not attempt discovery (all of authorization, token and JWKS are then required; UserInfo is optional). Otherwise it reads `<issuer>/.well-known/openid-configuration` [S36 §4] on first use and caches it for the process lifetime; the document's `issuer` MUST equal the configured issuer exactly [S36 §4.3]. The JWKS is fetched from the JWKS URI and re-fetched when an ID Token names an unknown key. With explicit endpoints the client is built with `Client::new` and the endpoint setters (`set_auth_uri`, `set_token_uri`, `set_user_info_url`) [S52]. (Selection rule: B.)
   HTTP to the provider uses `reqwest` 0.13.5 with `rustls` [S53], passed to `openidconnect` as an async HTTP client closure, with `openidconnect`'s default features disabled: its `reqwest` feature targets reqwest 0.12 through `oauth2` 5.0.0 [S52]. Redirects are not followed, as `openidconnect` requires against SSRF [S52].
2. **`GET /auth/login`.** Generate `state` and `nonce` (each 32 CSPRNG bytes, base64url) and a PKCE `code_verifier` (32 CSPRNG bytes, base64url: 43 characters, within 43–128 [S37 §4.1]). Store them in the [pre-login cookie](#pre-login-cookie). Redirect to `authorization_endpoint` with `response_type=code`, `scope=openid profile email`, `client_id`, `redirect_uri` = `PLANNER_PUBLIC_URL` + `/auth/callback`, `state`, `nonce`, `code_challenge` = BASE64URL(SHA256(verifier)), `code_challenge_method=S256` [S37 §4.2]. (`nonce` is OPTIONAL in the code flow [S21 §3.1.2.1]; planner always sends it.)
3. **`GET /auth/callback`.** Refuse unless the pre-login cookie is present, decrypts, has not expired, and its `state` equals the `state` parameter. Refuse a cookie already used, before the provider is called ([single use](#pre-login-cookie)). The cookie is expired in the response. Exchange the code at `token_endpoint` with the `code_verifier`. Client authentication: `client_secret_basic` when `token_endpoint_auth_methods_supported` is omitted or lists it (it is the default [S21 §9, S36 §3]), otherwise `client_secret_post` when listed; if neither is available the login fails. (B)
4. **ID Token validation** per OIDC Core §3.1.3.7 [S21]: signature against the JWKS; `iss` equals the configured issuer; `aud` contains the client id; current time before `exp`; `nonce` equals the stored value. `sub` MUST be a valid `IdpSubject` ([domain-model.md](domain-model.md#decisions) DM1); otherwise the login fails as an invalid Identity Provider response, and no profile or session is created. (U, 2026-11-30)
5. **Profile.** Look up `users` by `sub` (`idp_subject`).
   - Deactivated: refuse the login; create no session (FR-IDN-014).
   - Absent: create the profile (FR-IDN-017) in one transaction with its audit entry `create` `user` (attributed to the new user, `deviceid` `GUI`). `name` and `email` come from the UserInfo endpoint, where the `profile` and `email` scope claims are returned when an access token is issued [S21 §5.4]; when the provider advertises no `userinfo_endpoint` or the call fails, the ID Token claims are used. Values are truncated to 64 code points; an absent value stays NULL (FR-IDN-004, FR-IDN-023). A UserInfo failure never blocks the login (FR-IDN-023). The IdP is not read again afterwards (FR-IDN-005).
6. **Session.** Create a new session ([below](#website-sessions)); a new id is issued at every login. Redirect to the WEBSITE home.

Login refusals ([web-api.md](web-api.md#status-mapping)), shown on the WEBSITE error page ([web-api.md](web-api.md#website-routes), Refusals) (U, 2026-12-02):

| Refusal | Status | `code` |
|---------|--------|--------|
| Step 3: pre-login cookie absent, undecryptable, expired or already used (logged at INFO, U, 2026-12-02), or `state` mismatch; step 4: `nonce` mismatch. Also step 3: the callback without `code` or with an `error` parameter (for example the user cancelled at the provider), logged at INFO (U, 2026-12-02) | 400 | `AUTH_LOGIN_INVALID` |
| Steps 1–4: the provider unreachable (discovery, JWKS, token endpoint), or its response invalid (metadata, token response, ID Token failing any other check of step 4, including an invalid `sub`, and provider metadata that offers neither `client_secret_basic` nor `client_secret_post`, step 3); at `GET /auth/login` too. Every such refusal is logged at ERROR (U, 2026-12-02) | 503 | `AUTH_IDP_UNAVAILABLE` |
| Step 5: deactivated user (FR-IDN-014) | 403 | `IDN_DEACTIVATED` |

### Pre-login cookie

Carries `state`, `nonce`, the PKCE verifier and an expiry from `/auth/login` to `/auth/callback`. (U unless marked.)

| Aspect | Rule |
|--------|------|
| Protection | `axum-extra` 0.12.6 `PrivateCookieJar` (features `cookie` and `cookie-private`), which encrypts every cookie with a `Key` using the `cookie` crate's private jar: authenticated encryption assuring confidentiality, integrity and authenticity [S55]. A cookie that fails decryption is refused. (U) |
| Lifetime | 10 minutes: the expiry inside the payload is checked, and `Max-Age=600`. |
| Single use | The Identity unit keeps the `state` of each accepted cookie in process memory until that cookie's expiry; expired entries are purged at each insertion; a restart empties the record. One instance runs ([architecture.md](architecture.md#decisions) A1, A10). A cookie counts as used once it passes every other step-3 check (decryption, expiry, `state`, `code` present, no `error`) and is accepted for the code exchange; a refusal by one of those checks consumes nothing. A repeat, even with a new code issued for the same authorization request, is refused with 400 `AUTH_LOGIN_INVALID` before the provider is called. Rationale: expiring the cookie in the response affects only the browser; a captured copy stays valid until its expiry. (U, 2026-12-02) |
| Attributes | Name `__Host-planner_login` (B); `HttpOnly; Secure; SameSite=Lax; Path=/`. `Lax` cookies are sent on the provider's top-level `GET` redirect back to the callback [S43]. |
| Key | `PLANNER_COOKIE_KEY` (secret): standard base64 [S40 §4] of at least 64 bytes, the minimum `cookie::Key::from` requires (it panics on less; `Key::try_from` returns an error) [S55]. The server loads it with `Key::try_from` and refuses to start on error. Optional `PLANNER_COOKIE_KEY_PREVIOUS`, same format, is used for decryption only: a cookie that the current key cannot decrypt is tried with the previous key. (U; base64: B) |
| Rotation | Move the current key to `PLANNER_COOKIE_KEY_PREVIOUS`, set a new `PLANNER_COOKIE_KEY`, restart; remove the previous key after at least 10 minutes. Without a previous key, logins in progress during the restart fail and the user starts again. (B) |

### First administrator

FR-ACC-012, FR-ACC-017. At every successful login of the `sub` equal to `PLANNER_FIRST_ADMIN_SUB`, in the login transaction: if no `users` row has `is_admin = 1` (locking read, [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)), the user becomes an administrator. If the profile is created in that login, it is inserted with `is_admin = 1` and audited as `create` `user` and `modify` `user`; if it exists, `is_admin` is set to 1 and audited as `modify` `user`. Entries are attributed to that user, `deviceid` `GUI`, one `createddt`. A deactivated user is refused before this rule (FR-IDN-014). Once any administrator exists the rule never fires, so the configured user receives no further special treatment (FR-ACC-017). (U)

## WEBSITE sessions

Table: [database-schema.md](database-schema.md#central-database-planner) `sessions`. Domain type: [domain-model.md](domain-model.md#session).

| Aspect | Rule | By |
|--------|------|----|
| Session id | 32 CSPRNG bytes, base64url without padding, as the cookie value. Only SHA-256(id) is stored (`id_hash`). | U (encoding: B) |
| Cookie | Name `__Host-planner_session`. Attributes `HttpOnly; Secure; SameSite=Lax; Path=/`, no `Domain`, `Max-Age` = remaining absolute lifetime. The `__Host-` prefix makes browsers reject the cookie unless it is `Secure`, host-only and `Path=/` [S43]. `Secure` is always set: browsers reach planner only over HTTPS (SE6). | Attributes: U. Name, prefix, `Max-Age`: B |
| Idle timeout | 8 h since `lastseendt`. | U |
| Absolute timeout | 7 days since `createddt`. | U |
| Per request | Look up by `id_hash`. If either timeout has passed, delete the row and answer as an unauthenticated request (below). Otherwise set `lastseendt` to now, in its own statement before the request's transaction (L3 places `sessions` last; this keeps it out of the operation's locks). | B |
| Unauthenticated request | A WEBSITE request that needs a session and carries no valid one (no cookie, unknown id, or either timeout passed). Without `HX-Request: true`: 401 with `WWW-Authenticate: Session realm="planner"`, a non-standard scheme, which gives the challenge RFC 9110 requires on every 401 [S90 §15.5.2, §11.6.1] without inviting Basic or Bearer credentials; body: the login page, `login.html`, one "Sign in" link to `GET /auth/login` ([OIDC login](#oidc-login)). With `HX-Request: true`: 200 with `HX-Redirect`, a 2xx status as htmx documents for that header [S86]; htmx then loads the target with a full page load, before any swap [S86, S92], and that page load is a normal request, so it gets the login page. The `HX-Redirect` value is always a relative path: the path and query of `HX-Current-URL`, which htmx sends with every request [S92], when that URL's origin equals the origin of `PLANNER_PUBLIC_URL`; otherwise `/`. This prevents an open redirect. | U (2026-12-01) |
| Logout | `POST /auth/logout` (CSRF-protected) deletes the row, expires the cookie and redirects to `/` with 303 See Other [S90 §15.4.4]. | U (redirect: U, 2026-12-01) |
| Deactivation | Deletes all the user's sessions in the deactivation transaction ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations)), so FR-IDN-014 holds immediately. | U |
| Expired rows never presented again | Deleted by the hourly [session purge](architecture.md#periodic-tasks). | U |

`SameSite` is defined in draft-ietf-httpbis-rfc6265bis, not yet an RFC [S43].

## Remembered-project cookie

SE8. Requirements: FR-PRJ-013…016, FR-PRJ-023. (B, coordinator, 2026-12-03)

| Aspect | Rule |
|--------|------|
| Name | `__Host-planner_project`, the prefix and naming of the session and pre-login cookies. |
| Value | The project name. A name matches `^[a-z][a-z0-9_]{0,49}$` (FR-PRJ-005), all `cookie-octet` characters [S43 §4.1.1], so it is written without quoting or encoding. Neither encrypted nor signed: the value is neither secret nor trusted (Read, Security). |
| Attributes | `HttpOnly; Secure; SameSite=Lax; Path=/`, no `Domain`, `Max-Age=31536000` (365 days), below the 400-day limit to which user agents reduce a longer lifetime [S43 §5.5]. `HttpOnly`: no script reads it. |
| Written | By the presentation layer (P8), on every 200 full-page response of a project page (FR-PRJ-013: a page route under `/projects/{p}` in [Project switcher targets](web-api.md#project-switcher-targets)), with the page's `ProjectContext.name`. A 200 render proves the user may open the page (FR-PRJ-015). Not written by htmx fragments ("Load more" rows included), error responses, `/api/v1`, or pages outside any project. Written even when the request already carries the same value: each write renews `Max-Age`, so a browser in use does not lose its remembered project (FR-PRJ-014); the server cannot compare ages, because a browser sends no cookie attributes. Cost: one `Set-Cookie` header on full project pages only. A project switch is a link to the target page ([web-api.md](web-api.md#project-switcher-targets)), so this one write serves both triggers of FR-PRJ-015. |
| Read | On `/` and on every page outside any project, the raw value is passed as `remembered` to `IProjectService::project_switcher` ([business-outputs.md](business-outputs.md#caller-and-projects)). The business layer parses it as a `ProjectName` (FR-PRJ-005); a value that is absent, malformed, or names no project of the caller's project list counts as no remembered project (FR-PRJ-016). It is passed to no other operation and never used for authorisation: it only selects one of the projects the business layer returned for the caller. |
| Session | Independent of the session: login, logout (`POST /auth/logout` expires `__Host-planner_session` only, [above](#website-sessions)), session expiry and deactivation leave it in place (FR-PRJ-014). |
| Security | Holds no personal data. A forged or stale value changes only which project of the caller's own project list `/` opens. A cross-site top-level `GET` of a project page carries the `Lax` session cookie [S43] and so sets the cookie to a project the victim may open: the same effect, accepted. On a shared browser the next user inherits the value; it opens nothing they cannot consult (FR-PRJ-016), but the project name is readable in the browser's cookie storage, a consequence of the per-browser memory of FR-PRJ-014. |

## CSRF

Applies to every WEBSITE request with method `POST`, `PUT`, `PATCH` or `DELETE`. WEBSITE `GET` requests never change server state; the only state a `GET` response changes is the [remembered-project cookie](#remembered-project-cookie), in the browser. `/api/v1` ignores cookies entirely, so it needs no CSRF defence.

1. `SameSite=Lax` on the session cookie (above).
2. Synchronizer token: the request MUST carry the session's `csrf_token` (base64url) in the form field `csrf_token` or the header `X-CSRF-Token`. htmx sends the header through `hx-headers:inherited` on `<body>`, whose value is static JSON: in htmx 4 an attribute reaches descendant elements only with the `:inherited` modifier, and `hx-headers` is not evaluated unless its value starts with `js:` or `javascript:` [S86]. The layout's `<meta name="csrf-token">` holds the same token; `planner.js` reads it there and sends it as `X-CSRF-Token` (U, 2026-12-01). htmx 4.0.2 sends the values of a `DELETE` request in the query string, like a `GET` [S87], so a `csrf_token` field would put the token in the URL: WEBSITE `hx-delete` forms carry no `csrf_token` field, and the `X-CSRF-Token` header from `hx-headers:inherited` covers them (U, 2026-12-01). `POST`, `PUT` and `PATCH` forms carry the field. It is compared in constant time. (Field and header names: B.)
3. `Origin`: the request MUST carry an `Origin` header equal to the origin of `PLANNER_PUBLIC_URL`. A missing `Origin` is refused. (Refusal of a missing header: B.)

A failure returns 403 with code `CSRF_REJECTED`.

## Content Security Policy

SE7. The presentation layer sets this header on every WEBSITE response:

```http
Content-Security-Policy: default-src 'self'; style-src-attr 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'
```

| Aspect | Rule |
|--------|------|
| Fallback | Every fetch directive without its own value, including `script-src`, `style-src`, `img-src`, `font-src` and `connect-src`, takes `'self'` from `default-src`. Without `'unsafe-inline'`, inline `<script>` and event-handler attributes are blocked; without `'unsafe-eval'`, `eval()` and `new Function()` are blocked [S85]. `'self'` does not match a `data:` URL [S108 §6.7.2.8]. |
| `style-src-attr 'unsafe-inline'` | The inline check of a `style` attribute uses `style-src-attr`, that of a `<style>` element `style-src-elem` [S108 §6.8.2]; `style-src-elem` falls back to `style-src` and then `default-src` [S108 §6.8.3], so `<style>` elements stay blocked. `style` attributes in markup and written with `setAttribute("style", …)` are allowed. CSSOM `cssText` and `insertRule` stay under `style-src` [S108 §6.1.13]. Supported since Chrome 75, Edge 79, Firefox 108, Safari 15.4 [S110], below Tabler's browser floor ([architecture.md](architecture.md#website-presentation)). Rationale: the Tabler examples set progress-bar widths, avatar images and similar values in `style` attributes, and are copied as they are ([architecture.md](architecture.md#decisions) A15). (U, 2026-12-03) |
| `style` attribute values | A value written into a `style` attribute comes only from a typed value: a number or percentage computed by the presentation layer, a `Color` (`#RRGGBB`, FR-TAG-013), or a URL the server builds from an id; never from free text. Residual risk: askama escapes `"`, `&`, `'`, `<` and `>` in attributes [S112], so a value cannot leave the attribute, but escaping does not neutralise CSS syntax (`;`, `url(`); free text in a `style` attribute could inject declarations (layout overlay, or an image request, which `img-src 'self'` limits to the origin). The rule above removes that path; a template that breaks it is a defect. (U, 2026-12-03) |
| Directives outside the fallback | `default-src` is the fallback of the fetch directives only [S85 §6.1.3]. `base-uri 'none'` forbids a `<base>` element from changing the document's base URL [S85 §6.3.1]; `form-action 'self'` restricts form submission targets to the origin [S85 §6.4.1]; `frame-ancestors 'none'` forbids framing, does not fall back to `default-src`, and is ignored in a `<meta>` policy, so the policy is an HTTP header [S85 §6.4.2]. |
| htmx 4.0.2 | htmx uses `new Function()` only for event filters in `hx-trigger`, `hx-on`, and attribute values starting with `js:` or `javascript:`; a policy without `'unsafe-eval'` needs none of them [S86]. In the 4.0.2 source, `new Function` and `AsyncFunction` are called only from those paths; other attribute values are parsed without evaluation [S87]. htmx injects its indicator CSS as a Constructable Stylesheet unless `htmx.config.includeIndicatorCSS` is `false` [S86, S87]; the layout disables it with `<meta name="htmx-config" content="includeIndicatorCSS:false">`, which htmx reads at initialisation, and `planner.css` holds the indicator rules (classes `htmx-indicator` and `htmx-request`, the defaults of `indicatorClass` and `requestClass`) [S86, S87]. |
| htmx settle | In 4.0.2 the settle step copies `class`, `style`, `width` and `height` from the replaced element onto the same-`id`, same-tag element of the new content with `setAttribute`; it runs only when `swapSpec.settle ?? config.defaultSettleDelay` is truthy (default 1 ms) [S86, S103]. The layout sets `<meta name="htmx-config" content="includeIndicatorCSS:false,defaultSettleDelay:0">` in `crates/planner-web/templates/layout.html`, so the step never runs; no template uses the `hx-swap` `settle:` modifier. (U, 2026-12-03) Since `style-src-attr 'unsafe-inline'`, the policy no longer blocks the settle writes, so the policy no longer requires this setting; it remains in force. |
| Templates and scripts | No inline script, no event-handler attribute, no `<style>` element, no `hx-on`, no `js:` or `javascript:` value, no `hx-trigger` event filter; `style` attributes follow the rule [above](#content-security-policy). The only scripts are the vendored htmx, SortableJS and Tabler (`tabler.min.js`) and `planner.js`, served from `/static/{name}` ([web-api.md](web-api.md#website-routes)); `planner.js` reads every URL it calls from `data-*` attributes. The CSRF header uses static JSON (step 2 [above](#csrf)). |
| Tabler 1.8.0 | `tabler.min.js` contains no `new Function`, no `eval(`, creates no `<style>` element and calls no `insertRule` [S104]. `tabler.min.css` has no `@import` and no `@font-face`, so it fetches nothing from another origin; it uses 32 `data:image/svg+xml` URLs in `background-image`, `mask-image` and custom properties [S104]. CSS `background-image` requests have the destination "image" and fall under `img-src` [S109], which this policy limits to `'self'`, which does not match `data:` [S108 §6.1.6, §6.7.2.8]. The policy is kept: `planner.css` overrides all 32 with same-origin SVG files ([architecture.md](architecture.md#tabler-css-icon-overrides)). (U, 2026-12-03) |
| SortableJS 1.15.7 | Sets styles through the CSSOM, property by property (`style[prop]`) [S87]. The inline-style checks govern `style` attributes and inline style blocks [S85 §6.1.13, §6.1.15]; property writes are not among the CSS algorithms the policy gates. Its one `style.cssText` write, in a pointer-events feature test, is listed among the algorithms CSP Level 3 gates on `'unsafe-eval'`, with an open issue [S85 §6.1.13]; a browser that applies it makes the test report no support, and SortableJS then hides its drag ghost while it locates the drop target [S87]. Browser behaviour is not confirmed in the official documentation: a manual browser check under this policy covers it ([testing.md](testing.md#website-render-tests)). |

## CLI tokens

Requirements: FR-AUTH-001…026, NFR-SEC-001.

| Aspect | Rule |
|--------|------|
| Secret | `plnr_` followed by base64url without padding [S40 §3.2, §5] of 32 CSPRNG bytes: 48 ASCII characters matching `^plnr_[A-Za-z0-9_-]{43}$`. Shown once at issue on the WEBSITE (FR-AUTH-017), never stored. The prefix makes leaked secrets recognisable by scanners and in logs. |
| Storage | `tokens.secret_hash` = SHA-256 of the full secret ([database-schema.md](database-schema.md#central-database-planner)). |
| Issue response | The WEBSITE fragment of `POST /tokens` that displays the secret sends `Cache-Control: no-store`: a cache MUST NOT store any part of the request or the response [S91 §5.2.2.5]. (U, 2026-12-01) |
| Transport | `Authorization: Bearer <secret>` [S41 §2.1]; the secret's characters are all valid `b64token` characters. `X-Device-Id: <24 characters>` on every request (FR-AUTH-014). HTTPS only [S41 §5.3], except on the loopback interface: the CLI accepts `http` only for `127.0.0.1`, `::1` and `localhost` ([cli.md](cli.md#configuration-and-credentials)) (U). The server refuses a token request with 403 `HTTPS_REQUIRED` unless its trusted proxy received it over HTTPS (`X-Forwarded-Proto` = `https`) or it is a direct loopback request: TCP peer on a loopback address and no `X-Forwarded-For` header, which a proxy always appends (B; loopback exception: B). |
| Validation | A malformed `Authorization` header is refused without a database read. Otherwise: look up by hash; refuse when unknown, revoked, expired (`expiresdt` ≤ now, FR-AUTH-026), or when `X-Device-Id` differs from `tokens.deviceid` (FR-AUTH-010, FR-AUTH-011). Refusal: 401 with `WWW-Authenticate: Bearer error="invalid_token"` [S41 §3.1]. Writes repeat the check under locks ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)). Every `/api/v1` 401, from this check or from an operation (`TOKEN_REVOKED`, `TOKEN_EXPIRED`, `DEVICE_MISMATCH` from the check under locks), carries the same `WWW-Authenticate` header and is charged once to the [failed token authentication bucket](#rate-limiting) (U, 2026-12-02). |
| Refusal precedence | The token checks of Validation (unknown, revoked, expired, `X-Device-Id`), at authentication and under locks, come before any check on the token's user. A request with a deactivated user's token, a write included, is therefore refused with 401 `TOKEN_REVOKED` (the deactivation revoked it, FR-IDN-012), never with 403 `FORBIDDEN` (FR-AUTH-029, BR-AUTH-004). (U, 2026-12-02) |

## Authorisation

Effective permission in a project, evaluated per request (FR-ACC-002…006, FR-AUTH-008, FR-AUTH-018, FR-AUTH-022, BR-ACC-003):

| Caller | Administrator | Role in project | Effective level |
|--------|---------------|-----------------|-----------------|
| Session | yes | any or none | every operation |
| Session | no | `owner` / `member` / `viewer` | the role's rights ([actors-and-roles.md](../functional-spec/actors-and-roles.md#permission-summary)) |
| Session | no | none | none |
| Token with grant *g* | yes | any or none | *g* (FR-AUTH-022) |
| Token with grant *g* | no | `owner` / `member` | *g*, further limited by the role's rights |
| Token with grant *g* | no | `viewer` | `read` |
| Token without grant, or no role (non-admin) | — | — | none |

An operation needs `read` or `read+write` ([web-api.md](web-api.md#resource-map)) and, where the functional specification says so, a role (for example `owner` for settings, FR-KBN-016). Operations excluded by FR-CLI-006 are not part of `/api/v1`, so no token reaches them (FR-AUTH-019, FR-AUTH-024). Three operations are not project-scoped in the usual way:

- User search (FR-ACC-019, FR-ACC-020): `read` suffices, because it changes no state (FR-AUTH-018); the caller needs the `owner` role in the project, or administrator status (BR-ACC-003). (Level: U.)
- Administrator user search (FR-ACC-021): a session caller who is an administrator; refused for every other caller, whatever their project roles, and for every token `Caller` (FR-AUTH-019); WEBSITE-only ([web-api.md](web-api.md#website-routes)).
- A user's photo and name to display (FR-AUTH-027: `displayname`, else `name`, as FR-IDN-021): any valid token, whatever its grants; read-only.

Refused with 403 `FORBIDDEN` ([web-api.md](web-api.md#status-mapping)): a token `Caller` on a WEBSITE-only operation (FR-AUTH-024, [layered-architecture.md](layered-architecture.md#presentation-layer)); any operation, read or write, platform or project, whose acting user is deactivated, administrator or not, once a token caller's token has passed its checks ([refusal precedence](#cli-tokens)) (in writes under the locks of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)). (U, 2026-12-02)

## Rate limiting

Token buckets held in server memory (single instance, A1), implemented with `governor` keyed rate limiters (`RateLimiter::keyed`, `check_key`) [S50] in the server's own axum middleware. `tower_governor` 0.8.0 supports axum 0.8 [S51] but is not used: its `SmartIpKeyExtractor` reads `X-Forwarded-For` without the trusted-proxy rule of [below](#reverse-proxy-and-client-address), and the failed-authentication bucket counts responses, not requests (B). A request passes every bucket that applies to it; otherwise 429 with code `RATE_LIMITED` and `Retry-After` in whole seconds [S42 §4]. Values are configuration ([operations.md](operations.md#configuration)). Defaults: B.

| Bucket | Key | Applies to | Default rate | Default burst | Rationale |
|--------|-----|------------|--------------|---------------|-----------|
| General | client IP | every request, before authentication | 200/s | 400 | Equal to NFR-PERF-002, so one host or NAT running many agents can reach the required load. |
| Token | token id | authenticated `/api/v1` requests | 20/s | 40 | 10× the mean share of an active user (200 req/s over ≥ 100 active users, NFR-PERF-001/002), leaving room for agent bursts. |
| Login | client IP | `/auth/login`, `/auth/callback` | 10/min | 10 | Stricter on authentication endpoints. |
| Failed token authentication | client IP | `/api/v1` requests refused with 401, each charged once ([above](#cli-tokens)) | 10/min | 10 | Bounds hash lookups from invalid tokens. Guessing a 256-bit secret is infeasible regardless. |

Idle keys are evicted by `retain_recent` [S50], called by the hourly task, which bounds memory. (B; call site: B)

## Reverse proxy and client address

| Aspect | Rule |
|--------|------|
| Listener | Plain HTTP on `PLANNER_LISTEN_ADDR`, an internal interface; with the OCI image ([operations.md](operations.md#decisions) O6) this holds only if the operator does not publish the port publicly. |
| Trusted proxies | `PLANNER_TRUSTED_PROXIES`: list of CIDR ranges. |
| Client IP | If the TCP peer is trusted: walk `X-Forwarded-For` from right to left, skipping trusted addresses; the first untrusted address is the client IP; if none, the peer. An entry that is not a valid IP address stops the walk, and the client IP is then the peer (U, 2026-12-02). If the peer is not trusted: `X-Forwarded-For` and `X-Forwarded-Proto` are ignored and the client IP is the peer. Used for rate limiting and logs. (B) |
| Scheme | The last `X-Forwarded-Proto` value from a trusted peer; `http` otherwise. Used for the HTTPS check on tokens. |
| Public origin | `PLANNER_PUBLIC_URL` (an `https` URL) is the only source for the OIDC `redirect_uri` and the `Origin` check. The `Host` header is not used. (B) |
| Proxy obligations | Terminate TLS; append the peer to `X-Forwarded-For`; set `X-Forwarded-Proto`; not expose the internal listener. ([operations.md](operations.md#deployment)) |

`X-Forwarded-For` and `X-Forwarded-Proto` are de facto headers; no governing standard is cited for them.

Secrets in logs: [operations.md](operations.md#observability).
