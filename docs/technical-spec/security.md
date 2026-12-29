---
title: Security
status: draft
last-reviewed: 2026-12-29
related: [architecture.md, database-schema.md, data-integrity-and-concurrency.md, web-api.md, cli.md, operations.md, ../functional-spec/users-and-identity.md, ../functional-spec/cli-authentication.md, ../functional-spec/actors-and-roles.md, ../functional-spec/kanban-boards.md]
---

# Security

## Overview

Trust boundaries: the browser and the CLI reach the server only through the TLS-terminating reverse proxy; the server trusts forwarded headers only from configured proxies; the Identity Provider is trusted for identity only (BR-IDN-001). planner is itself the OAuth 2.0 authorization server of its CLI and other WEB API clients ([CLI login](#cli-login)); it trusts their loopback listener for nothing but the delivery of a code that PKCE binds to the client. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| SE1 | WEBSITE login: OIDC authorization code flow with PKCE (S256), against any standards-compliant provider. Endpoints come from discovery; when the provider offers none, the authorization, token, UserInfo and JWKS endpoints MAY be configured explicitly. Issuer, client id and client secret are server configuration. Library: `openidconnect` 4.1.0 [S52]. The resoc identity provider 0.2.0 [S46] is the reference provider of the OIDC tests, and the development environment uses the quality environment's ([operations.md](operations.md#decisions) O10). | FR-IDN-001, FR-IDN-002, FR-IDN-024. Discovery is optional for providers [S36 §4], so explicit endpoints keep FR-IDN-024 satisfiable. PKCE needs no provider-side detection: a client sends the parameters to every server, and a server that does not support PKCE falls back to plain OAuth 2.0 [S37 §5]. | U |
| SE2 | Server-side sessions with an opaque cookie; idle timeout 8 h, absolute timeout 7 days. | [Below](#website-sessions). | U |
| SE3 | CSRF defence: `SameSite=Lax`, per-session synchronizer token, `Origin` check. | [Below](#csrf). | U |
| SE4 | Every CLI credential (access, refresh, setup token, login code) is a type prefix + base64url without padding of 32 CSPRNG bytes; stored only as SHA-256; access credentials are sent as `Authorization: Bearer` with `X-Device-Id`, over HTTPS only. | [Below](#credentials). | U (prefixes per type: P) |
| SE9 | CLI login: OAuth 2.0 authorization code grant [S135 §4.1] with PKCE, `S256` only [S37], for a public native client with a loopback redirect `http://127.0.0.1:<port>/callback` [S136 §7.3] and, in parallel, a code displayed by the WEBSITE as `code#state` for pasting. planner is the authorization server; the consent page runs under the WEBSITE session. | FR-AUTH-030…036, FR-AUTH-052, FR-AUTH-054…057. [Below](#cli-login). | U (2026-12-04, sprint #6; `code#state`, success page: U, 2026-12-04) |
| SE10 | Lifetimes: access credential of a `login` token 8 h; refresh credential 30 days from its issue, rotated at every refresh; setup token 365 days, no refresh; login code 10 min, single use. | FR-AUTH-002, FR-AUTH-026, FR-AUTH-039, FR-AUTH-052, FR-AUTH-059. | U (2026-12-04) |
| SE11 | Refresh rotation with reuse detection: a replaced refresh credential presented again revokes its token. Refresh credentials are kept as rows of `refresh_credentials` so that a replaced one is recognised; a replaced row is deleted 30 days after its issue. | FR-AUTH-039, FR-AUTH-053, FR-AUTH-070; refresh tokens of public clients MUST be sender-constrained or rotated [S137 §2.2.2, §4.14.2]. [Below](#refresh). | U (rule; 30-day retention: U, 2026-12-04); P (storage) |
| SE12 | The consent decision is answered with a page, never a redirect: the hand-back to the loopback listener is a `<meta http-equiv="refresh">` navigation. | `form-action 'self'` (SE7) is checked on every redirect of a form-submission navigation [S145], so a 303 from the consent `POST` to `http://127.0.0.1` would be blocked; a refresh navigation is of type "other", which `form-action` does not check [S145]. SE7 stays unchanged. | P (invalid parameter on the consent `POST` answered with the hand-back page: U, 2026-12-04) |
| SE5 | In-memory rate limiting per token and per client IP with `governor` 0.10.4 keyed limiters in the server's own axum middleware; `429` with `Retry-After`. | [Below](#rate-limiting). Single instance (A1). | U (values: B; middleware: B) |
| SE6 | TLS terminates at a reverse proxy. The server listens on plain HTTP on an internal interface and trusts `X-Forwarded-For`/`X-Forwarded-Proto` only from configured proxies. | [Below](#reverse-proxy-and-client-address). | U |
| SE7 | Content Security Policy on the WEBSITE: `default-src 'self'`, `style-src-attr 'unsafe-inline'`, `base-uri 'none'`, `form-action 'self'`, `frame-ancestors 'none'`; the header is set by the application layer. Inline `style` attributes are allowed; inline scripts, event-handler attributes and `<style>` elements stay blocked. htmx's injected indicator stylesheet is disabled and its rules are in `planner.css`; htmx settle is off (`defaultSettleDelay:0`, no `settle:` swap modifier). | [Below](#content-security-policy). | U (2026-12-01; settle off: U, 2026-12-03; `style-src-attr`: U, 2026-12-03) |
| SE8 | The remembered project (FR-PRJ-014) is a host-only browser cookie, `__Host-planner_project`, holding the project name, written by the application layer on every full project page and independent of the session. | [Below](#remembered-project-cookie). FR-PRJ-014 keeps it per browser and across logins, so it is browser state, not a session or a database row. | B (coordinator, 2026-12-03) |
| SE13 | The remembered board (FR-KBN-059) is one host-only browser cookie per project, `__Secure-planner_board` with `Path=/projects/<p>/boards`, holding the board id, the canonical filter and the recent boards; written on every 200 full board page, read for the redirect only by the full-page board list `GET` with an empty query, independent of the session and never used for authorisation. | [Below](#remembered-board-cookie). FR-KBN-059 keeps it per browser and per project; `__Secure-` admits a `Path`, which `__Host-` forbids [S43 §4.1.3.1], and the path keeps each project's cookie off every other route. | Cookie layout: U (decision F1, 2026-12-10, OQ-122); details: P, rmp #223 |
| SE14 | The text entered in the drawer of the boards and of the Work Item list, or on the Work Item page, and not saved (FR-KBN-078, FR-VIEW-074) is kept as a draft in the browser's `localStorage`, one key per user, project, Work Item and form, written by `planner.js`, never sent to the server before `Save`, and removed at sign-out. | [Below](#work-item-drafts). FR-KBN-078 keeps it in the browser and beyond the page; a cookie would send it with every request. | Drafts and their removal at sign-out: U (2026-12-27, OQ-174) and OQ-181; storage: P, rmp #278 |
| SE18 | AWS-LC, the cryptography of `rustls` in the CLI and in the server, is built with `AWS_LC_SYS_NO_JITTER_ENTROPY=1`, set in `[env]` of `.cargo/config.toml`: its random generator is seeded by the operating system, not by CPU jitter. | [Below](#random-source-of-tls). Seeding from jitter measures the processor at the start of each process, most of the CPU time of a CLI command ([cli.md](cli.md#decisions) C30). | P, rmp #305 |

## OIDC login

Endpoints are WEBSITE routes, not `/api/v1`.

1. **Provider metadata.** If `PLANNER_OIDC_AUTH_ENDPOINT` is set, the server uses the explicitly configured endpoints and does not attempt discovery (all of authorization, token and JWKS are then required; UserInfo is optional). Otherwise it reads `<issuer>/.well-known/openid-configuration` [S36 §4] on first use and caches it for the process lifetime; the document's `issuer` MUST equal the configured issuer exactly [S36 §4.3]. The JWKS is fetched from the JWKS URI and re-fetched when an ID Token names an unknown key. With explicit endpoints the client is built with `Client::new` and the endpoint setters (`set_auth_uri`, `set_token_uri`, `set_user_info_url`) [S52]. (Selection rule: B.)
   HTTP to the provider uses `reqwest` 0.13.5 with `rustls` [S53], passed to `openidconnect` as an async HTTP client closure, with `openidconnect`'s default features disabled: its `reqwest` feature targets reqwest 0.12 through `oauth2` 5.0.0 [S52]. Redirects are not followed, as `openidconnect` requires against SSRF [S52]. The provider's TLS certificate is verified by `rustls-platform-verifier`, which reqwest's `rustls` feature selects; on Linux it trusts the roots of `rustls-native-certs`, which, when the `SSL_CERT_FILE` environment variable is set, are read from that PEM file only, instead of the system store [S164]. The development environment, on Linux, sets it to a bundle holding the CA of the quality environment's identity provider; on macOS that CA is trusted in the login keychain ([operations.md](operations.md#decisions) O10); planner has no setting of its own and no insecure mode.
2. **`GET /auth/login[?return=<path>]`.** `return`, when present, MUST be a relative reference starting with `/oauth/authorize?` (the consent page, FR-AUTH-031) of at most 2,048 characters, every character visible ASCII (0x21–0x7E); any other value is ignored, so there is no open redirect (U, 2026-12-04). The business layer checks it; it receives the path from the container ([layered-architecture.md](layered-architecture.md#dependency-injection-container), Addresses of the WEBSITE). Generate `state` and `nonce` (each 32 CSPRNG bytes, base64url) and a PKCE `code_verifier` (32 CSPRNG bytes, base64url: 43 characters, within 43–128 [S37 §4.1]). Store them in the [pre-login cookie](#pre-login-cookie). Redirect to `authorization_endpoint` with `response_type=code`, `scope=openid profile email`, `client_id`, `redirect_uri` = `PLANNER_PUBLIC_URL` + `/auth/callback`, `state`, `nonce`, `code_challenge` = BASE64URL(SHA256(verifier)), `code_challenge_method=S256` [S37 §4.2]. (`nonce` is OPTIONAL in the code flow [S21 §3.1.2.1]; planner always sends it.)
3. **`GET /auth/callback`.** Refuse unless the pre-login cookie is present, decrypts, has not expired, and its `state` equals the `state` parameter. Refuse a cookie already used, before the provider is called ([single use](#pre-login-cookie)). The cookie is expired in the response. Exchange the code at `token_endpoint` with the `code_verifier`. Client authentication: `client_secret_basic` when `token_endpoint_auth_methods_supported` is omitted or lists it (it is the default [S21 §9, S36 §3]), otherwise `client_secret_post` when listed; if neither is available the login fails. (B)
4. **ID Token validation** per OIDC Core §3.1.3.7 [S21]: signature against the JWKS; `iss` equals the configured issuer; `aud` contains the client id; current time before `exp`; `nonce` equals the stored value. The JWS algorithm MUST be one of RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA; with discovery, it MUST also be listed in `id_token_signing_alg_values_supported`. HS256, HS384, HS512 and `none` are refused (FR-IDN-024). The verifier's allowed set is replaced with `set_allowed_algs` on both paths, because the `openidconnect` 4.1.0 defaults differ: without metadata RS256 only; with metadata every advertised algorithm, an HS* algorithm being verified with the client secret. `openidconnect` refuses `none` whatever the allowed set [S163]. A refused algorithm is an invalid ID Token. `sub` MUST be a valid `IdpSubject` ([domain-model.md](domain-model.md#decisions) DM1); otherwise the login fails as an invalid Identity Provider response, and no profile or session is created. (U, 2026-11-30)
5. **Profile.** Look up `users` by `sub` (`idp_subject`).
   - Deactivated: refuse the login; create no session (FR-IDN-014).
   - Absent: create the profile (FR-IDN-017) in one transaction with its audit entry `create` `user` (attributed to the new user, `deviceid` `GUI`). `name` and `email` come from the UserInfo endpoint, where the `profile` and `email` scope claims are returned when an access token is issued [S21 §5.4]; when the provider advertises no `userinfo_endpoint` or the call fails, the ID Token claims are used. Values are truncated to 64 code points; an absent value stays NULL (FR-IDN-004, FR-IDN-023). A UserInfo failure never blocks the login (FR-IDN-023). The IdP is not read again afterwards (FR-IDN-005).
6. **Session.** Create a new session ([below](#website-sessions)); a new id is issued at every login. Redirect with 303 to the `return` path kept in the pre-login cookie, else to the WEBSITE home. (`return`: U, 2026-12-04, FR-AUTH-031)

Login refusals ([web-api.md](web-api.md#status-mapping)), shown on the WEBSITE error page ([web-api.md](web-api.md#website-routes), Refusals) (U, 2026-12-02):

| Refusal | Status | `code` |
|---------|--------|--------|
| Step 3: pre-login cookie absent, undecryptable, expired or already used (logged at INFO, U, 2026-12-02), or `state` mismatch; step 4: `nonce` mismatch. Also step 3: the callback without `code` or with an `error` parameter (for example the user cancelled at the provider), logged at INFO (U, 2026-12-02) | 400 | `AUTH_LOGIN_INVALID` |
| Steps 1–4: the provider unreachable (discovery, JWKS, token endpoint), or its response invalid (metadata, token response, ID Token failing any other check of step 4, including an invalid `sub`, and provider metadata that offers neither `client_secret_basic` nor `client_secret_post`, step 3); at `GET /auth/login` too. Every such refusal is logged at ERROR (U, 2026-12-02) | 503 | `AUTH_IDP_UNAVAILABLE` |
| Step 5: deactivated user (FR-IDN-014) | 403 | `IDN_DEACTIVATED` |

### Pre-login cookie

Carries `state`, `nonce`, the PKCE verifier, the optional `return` path and an expiry from `/auth/login` to `/auth/callback`. (U unless marked; `return`: U, 2026-12-04.)

| Aspect | Rule |
|--------|------|
| Protection | `axum-extra` 0.12.7 `PrivateCookieJar` (features `cookie` and `cookie-private`), which encrypts every cookie with a `Key` using the `cookie` crate's private jar: authenticated encryption assuring confidentiality, integrity and authenticity [S55]. A cookie that fails decryption is refused. (U) |
| Names in a request | Every planner cookie read through `CookieJar` or `PrivateCookieJar`: of several cookies with one name, the first is kept (`axum-extra` 0.12.7; the last until 0.12.6); a name that has the `__Host-` prefix only after percent-decoding, such as `%5F%5FHost-planner_session`, is refused by `cookie` 0.18.4 and the cookie ignored, because browsers apply the prefix's rules only to the name as sent [S55]. |
| Lifetime | 10 minutes: the expiry inside the payload is checked, and `Max-Age=600`. Both come from one constant of the Identity unit, which gives the `Max-Age` in `LoginRedirect`. |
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
| Unauthenticated request | A WEBSITE request that needs a session and carries no valid one (no cookie, unknown id, or either timeout passed). Without `HX-Request: true`: 401 with `WWW-Authenticate: Session realm="planner"`, a non-standard scheme, which gives the challenge RFC 9110 requires on every 401 [S90 §15.5.2, §11.6.1] without inviting Basic or Bearer credentials; body: the login page, `login.html`, one "Sign in" link to `GET /auth/login` ([OIDC login](#oidc-login)); on `GET /oauth/authorize` the link carries `return` = that request's path and query (U, 2026-12-04, FR-AUTH-031). With `HX-Request: true`: 200 with `HX-Redirect`, a 2xx status as htmx documents for that header [S86]; htmx then loads the target with a full page load, before any swap [S86, S92], and that page load is a normal request, so it gets the login page. The `HX-Redirect` value is always a relative path: the path and query of `HX-Current-URL`, which htmx sends with every request [S92], when that URL's origin equals the origin of `PLANNER_PUBLIC_URL`; otherwise `/`. This prevents an open redirect. | U (2026-12-01) |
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
| Written | By the application layer (P8), on every 200 full-page response of a project page (FR-PRJ-013: a page route under `/projects/{p}` in [Project switcher targets](web-api.md#project-switcher-targets)), with the page's `ProjectContext.name`. A 200 render proves the user may open the page (FR-PRJ-015). Not written by htmx fragments, redirects, error responses, `/api/v1`, or pages outside any project. Written even when the request already carries the same value: each write renews `Max-Age`, so a browser in use does not lose its remembered project (FR-PRJ-014); the server cannot compare ages, because a browser sends no cookie attributes. Cost: one `Set-Cookie` header on full project pages only. A project switch is a link to the target page ([web-api.md](web-api.md#project-switcher-targets)), so this one write serves both triggers of FR-PRJ-015. |
| Read | On `/` and on every page outside any project, the raw value is passed as `remembered` to `IProjectService::project_switcher` ([business-outputs.md](business-outputs.md#caller-and-projects)). The business layer parses it as a `ProjectName` (FR-PRJ-005); a value that is absent, malformed, or names no project of the caller's project list counts as no remembered project (FR-PRJ-016). It is passed to no other operation and never used for authorisation: it only selects one of the projects the business layer returned for the caller. |
| Session | Independent of the session: login, logout (`POST /auth/logout` expires `__Host-planner_session` only, [above](#website-sessions)), session expiry and deactivation leave it in place (FR-PRJ-014). |
| Security | Holds no personal data. A forged or stale value changes only which project of the caller's own project list `/` opens. A cross-site top-level `GET` of a project page carries the `Lax` session cookie [S43] and so sets the cookie to a project the victim may open: the same effect, accepted. On a shared browser the next user inherits the value; it opens nothing they cannot consult (FR-PRJ-016), but the project name is readable in the browser's cookie storage, a consequence of the per-browser memory of FR-PRJ-014. |

## Remembered-board cookie

SE13. Requirements: FR-KBN-058…064, BR-KBN-007, FR-PRJ-020. Envelope parsing and writing: application (P8); content: business ([business-outputs.md](business-outputs.md#board-read), `IBoardService::remembered_board`). (P, rmp #223, within decision F1 of 2026-12-10.)

| Aspect | Rule |
|--------|------|
| Name and scope | `__Secure-planner_board`, one per project through `Path=/projects/<p>/boards`, no `Domain`. Path-match keeps `web` and `web2` apart: `/projects/web/boards` is not a path prefix of `/projects/web2/boards` [S43 §5.1.4]. The browser also sends it on `/projects/<p>/boards/{id}…`, which reads only its recent list. |
| Attributes | `Secure; HttpOnly; SameSite=Lax; Path=/projects/<p>/boards; Max-Age=31536000` (365 days, below the 400-day cap [S43 §5.5]). A `__Secure-` cookie without `Secure` is ignored by the browser [S43 §5.7]. `HttpOnly`: only the server reads it. |
| Value | `v1.<board>.<Q>` or `v1.<board>.<Q>.r=<id>-<id>-<id>`: `<board>` the board id in decimal; `<Q>` the canonical filter query ([web-api.md](web-api.md#work-item-filter), Canonical form), percent-encoded again with every byte outside `A–Z a–z 0–9 - _ ~` as `%HH` (upper case), so it holds no `.`; empty for no filter; `r=` the up to 3 boards shown before `<board>`, most recent first, `-`-separated. Every byte is a `cookie-octet` [S43 §4.1.1]; a `,`, as decision F1 sketched, is not, hence `-`. The `Recent` section (FR-KBN-058) is `<board>` followed by the `r` ids. No personal data beyond ids, tag names and the free text of a filter. Neither encrypted nor signed: untrusted input that only selects among what the caller may see (BR-KBN-007). |
| Size | At most 2,048 bytes of value (FR-KBN-064). Larger: the value is written with `<Q>` empty, never a shortened `<Q>`. The browser ignores a cookie whose name and value exceed 4,096 octets [S43 §5.6]; 22 + 2,048 stay below. |
| Written | By the application layer (P8), on every 200 full-page response of `GET /projects/{p}/boards/{id}` (no `HX-Request`), that is at the canonical address ([web-api.md](web-api.md#work-item-filter), canonical redirect), with that board, its applied filter and the recent list: the incoming cookie's `<board>` then its `r` ids, the board shown removed, the first 3 kept (`dto::RECENT_BOARDS` less the board shown). A 200 render proves the user may open the board (FR-KBN-060). Not written by requests with `HX-Request` (column pages, the switcher search, the [board refresh](architecture.md#board-refresh)), moves, reorders, writes, 3xx, error responses or `/api/v1` (FR-KBN-060). Written even when unchanged, renewing `Max-Age` (as SE8). The filter bar applies a filter by a full-page `GET`, never by an htmx swap, so this one write covers applying, changing and clearing a filter. |
| Read for the redirect | Only by a full-page `GET /projects/{p}/boards` whose query string is empty (FR-KBN-061; an address with `all=1`, `page` or `limit` never reads it, FR-KBN-057; every page and size link of the board list carries `all=1`, [web-api.md](web-api.md#list-pages)), after the read permission check (FR-ACC-024). Envelope: not `v1`, a `<board>` that is not a `u16`, a `<Q>` that does not percent-decode to UTF-8: no remembered board. Otherwise `IBoardService::remembered_board` checks that the board exists in the project (else the list page, FR-KBN-063) and resolves the filter in lenient mode, dropping each invalid or stale token (FR-KBN-063). Then 303 See Other [S90 §15.4.4] to `/projects/{p}/boards/{id}?<canonical query of the resolved filter>`; the address carries the filter (FR-KBN-061, FR-PLT-017). |
| Read for the switcher | On a full board page, only the `<board>` and `r` ids, for the `Recent` section; a value that does not parse gives no recent boards. They never choose the board or the filter shown (FR-KBN-062). |
| Precedence | The address always prevails: `/projects/{p}/boards/{id}` shows exactly its own filter, none when it has none, and overwrites the cookie (FR-KBN-062). |
| Session | Independent of the session: login, logout, expiry and deactivation leave it (FR-KBN-059). |
| Limits of the browser | Browsers SHOULD keep at least 50 cookies per domain and MAY evict any cookie [S43 §6.1]; with three other planner cookies, a browser that remembers boards in more than 46 projects may lose some. A missing cookie means no remembered board, the list page (the graceful degradation [S43 §6.1] asks). |
| Security | Same analysis as SE8: holds no secret; a forged or stale value only selects one of the caller's boards and filter values, after the business layer's checks (BR-KBN-007); a cross-site top-level `GET` of a board page sets it, accepted as for SE8. `Path` isolates nothing from other pages of the origin [S43 §8.5], which needs nothing here. On a shared browser the next user inherits the boards and filters, the free text included, readable in the browser's storage, a consequence of FR-KBN-059; they are applied only in projects that user can open (BR-KBN-007). `/api/v1` ignores cookies, so the CLI never uses it (FR-KBN-059, FR-CLI-006). |

## Work Item drafts

SE14. Requirement: FR-KBN-078. Layout of the key and the value, and when a draft is written, shown and removed: [architecture.md](architecture.md#drafts). (P, rmp #278)

| Aspect | Rule |
|--------|------|
| Content | Text the user typed and the stored text it started from: project data, unencrypted, readable by anyone who can open that browser profile and by every script of the origin (SE7 admits only those planner serves). A draft that the browser refuses to store stays in the memory of the page. |
| Separation | The key starts with the user's `id`, which the layout gives in `data-user` on `<body>`; `planner.js` reads and shows only the keys of the user signed in. This keeps one user's text off another's page. It is not access control: `localStorage` belongs to the origin, not to the session [S168]. |
| Sign-out | Removes every draft of that user in that browser, those that the open tabs hold in memory included. |
| What stays | A session that expires, a deactivation, or a browser closed without signing out leaves the drafts in place; the user finds them at the next login. On a shared browser, signing out is what removes them. |
| Rights | A draft is shown only through the edit control the server rendered, so not to a user who may no longer make the change; the save is checked in full by the business layer. |
| Injection | `planner.js` writes a draft only into the value of a form control, never as markup. |

## CSRF

Applies to every WEBSITE request with method `POST`, `PUT`, `PATCH` or `DELETE`. WEBSITE `GET` requests never change server state; the only state a `GET` response changes is the [remembered-project cookie](#remembered-project-cookie) and the [remembered-board cookie](#remembered-board-cookie), in the browser. `/api/v1` ignores cookies entirely, so it needs no CSRF defence.

1. `SameSite=Lax` on the session cookie (above).
2. Synchronizer token: the request MUST carry the session's `csrf_token` (base64url) in the form field `csrf_token` or the header `X-CSRF-Token`. htmx sends the header through `hx-headers:inherited` on `<body>`, whose value is static JSON: in htmx 4 an attribute reaches descendant elements only with the `:inherited` modifier, and `hx-headers` is not evaluated unless its value starts with `js:` or `javascript:` [S86]. The layout's `<meta name="csrf-token">` holds the same token; `planner.js` reads it there and sends it as `X-CSRF-Token` (U, 2026-12-01). htmx 4.0.2 sends the values of a `DELETE` request in the query string, like a `GET` [S87], so a `csrf_token` field would put the token in the URL: WEBSITE `hx-delete` forms carry no `csrf_token` field, and the `X-CSRF-Token` header from `hx-headers:inherited` covers them (U, 2026-12-01). It also covers the controls of the drawer and of the Work Item page that save without a form ([architecture.md](architecture.md#board-drawer)). `POST`, `PUT` and `PATCH` forms carry the field. It is compared in constant time. (Field and header names: B.)
3. `Origin`: the request MUST carry exactly one `Origin` header equal to the origin of `PLANNER_PUBLIC_URL`. Both are normalised before the comparison by the one normalisation of the pasted-code `redirect_uri` ([Authorization request](#authorization-request)), `split_http_origin` in `crates/planner-business-contracts/src/url.rs`. A missing `Origin` is refused. (Refusal of a missing header: B; shared normalisation: `76fd470`.)

A failure returns 403 with code `CSRF_REJECTED`.

## Content Security Policy

SE7. The application layer sets this header on every WEBSITE response:

```http
Content-Security-Policy: default-src 'self'; style-src-attr 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'
```

| Aspect | Rule |
|--------|------|
| Fallback | Every fetch directive without its own value, including `script-src`, `style-src`, `img-src`, `font-src` and `connect-src`, takes `'self'` from `default-src`. Without `'unsafe-inline'`, inline `<script>` and event-handler attributes are blocked; without `'unsafe-eval'`, `eval()` and `new Function()` are blocked [S85]. `'self'` does not match a `data:` URL [S108 §6.7.2.8]. |
| `style-src-attr 'unsafe-inline'` | The inline check of a `style` attribute uses `style-src-attr`, that of a `<style>` element `style-src-elem` [S108 §6.8.2]; `style-src-elem` falls back to `style-src` and then `default-src` [S108 §6.8.3], so `<style>` elements stay blocked. `style` attributes in markup and written with `setAttribute("style", …)` are allowed. CSSOM `cssText` and `insertRule` stay under `style-src` [S108 §6.1.13]. Supported since Chrome 75, Edge 79, Firefox 108, Safari 15.4 [S110], below Tabler's browser floor ([architecture.md](architecture.md#website-presentation)). Rationale: the Tabler examples set progress-bar widths, avatar images and similar values in `style` attributes, and are copied as they are ([architecture.md](architecture.md#decisions) A15). (U, 2026-12-03) |
| `style` attribute values | A value written into a `style` attribute comes only from a typed value: a number or percentage of the business output, a length the application layer scales from it, a `Color` (`#RRGGBB`, FR-TAG-013), or a URL the server builds from an id and, for a photo, its version, made only of lowercase hexadecimal digits ([architecture.md](architecture.md#user-photo-storage)) (coordinator, 2026-12-29, rmp #309); never from free text. Residual risk: askama escapes `"`, `&`, `'`, `<` and `>` in attributes [S112], so a value cannot leave the attribute, but escaping does not neutralise CSS syntax (`;`, `url(`); free text in a `style` attribute could inject declarations (layout overlay, or an image request, which `img-src 'self'` limits to the origin). The rule above removes that path; a template that breaks it is a defect. (U, 2026-12-03) |
| Directives outside the fallback | `default-src` is the fallback of the fetch directives only [S85 §6.1.3]. `base-uri 'none'` forbids a `<base>` element from changing the document's base URL [S85 §6.3.1]; `form-action 'self'` restricts form submission targets to the origin [S85 §6.4.1]; `frame-ancestors 'none'` forbids framing, does not fall back to `default-src`, and is ignored in a `<meta>` policy, so the policy is an HTTP header [S85 §6.4.2]. |
| htmx 4.0.2 | htmx uses `new Function()` only for event filters in `hx-trigger`, `hx-on`, and attribute values starting with `js:` or `javascript:`; a policy without `'unsafe-eval'` needs none of them [S86]. In the 4.0.2 source, `new Function` and `AsyncFunction` are called only from those paths; other attribute values are parsed without evaluation [S87]. htmx injects its indicator CSS as a Constructable Stylesheet unless `htmx.config.includeIndicatorCSS` is `false` [S86, S87]; the layout disables it with `<meta name="htmx-config" content="includeIndicatorCSS:false">`, which htmx reads at initialisation, and `planner.css` holds the indicator rules (classes `htmx-indicator` and `htmx-request`, the defaults of `indicatorClass` and `requestClass`) [S86, S87]. |
| htmx settle | In 4.0.2 the settle step copies `class`, `style`, `width` and `height` from the replaced element onto the same-`id`, same-tag element of the new content with `setAttribute`; it runs only when `swapSpec.settle ?? config.defaultSettleDelay` is truthy (default 1 ms) [S86, S103]. The layout sets `<meta name="htmx-config" content="includeIndicatorCSS:false,defaultSettleDelay:0">` in `crates/planner-web/templates/layout.html`, so the step never runs; no template uses the `hx-swap` `settle:` modifier. (U, 2026-12-03) Since `style-src-attr 'unsafe-inline'`, the policy no longer blocks the settle writes, so the policy no longer requires this setting; it remains in force. |
| Templates and scripts | No inline script, no event-handler attribute, no `<style>` element, no `hx-on`, no `js:` or `javascript:` value, no `hx-trigger` event filter; `style` attributes follow the rule [above](#content-security-policy). The only scripts are the vendored htmx, SortableJS and Tabler (`tabler.min.js`) and `planner.js`, served from `/static/{name}` ([web-api.md](web-api.md#website-routes)); `planner.js` calls only addresses the server rendered, or built from them: those in `data-*` and `hx-*` attributes; the sections and the comments of the drawer, built from the `data-panel-url` of the card, of the row or of the Work Item page, and from the latter the Work Item list; the `…/panel` of a Work Item, built from the address of the write that was answered 404; and the page's own address ([architecture.md](architecture.md#board-refresh), [architecture.md](architecture.md#script-host)). The variable parts are the name of a section and the numeric id of a comment. The CSRF header uses static JSON (step 2 [above](#csrf)). |
| Tabler 1.8.0 | `tabler.min.js` contains no `new Function`, no `eval(`, creates no `<style>` element and calls no `insertRule` [S104]. `tabler.min.css` has no `@import` and no `@font-face`, so it fetches nothing from another origin; it uses 32 `data:image/svg+xml` URLs in `background-image`, `mask-image` and custom properties [S104]. CSS `background-image` requests have the destination "image" and fall under `img-src` [S109], which this policy limits to `'self'`, which does not match `data:` [S108 §6.1.6, §6.7.2.8]. The policy is kept: `planner.css` overrides all 32 with same-origin SVG files ([architecture.md](architecture.md#tabler-css-icon-overrides)). (U, 2026-12-03) |
| SortableJS 1.15.7 | Sets styles through the CSSOM, property by property (`style[prop]`) [S87]. The inline-style checks govern `style` attributes and inline style blocks [S85 §6.1.13, §6.1.15]; property writes are not among the CSS algorithms the policy gates. Its one `style.cssText` write, in a pointer-events feature test, is listed among the algorithms CSP Level 3 gates on `'unsafe-eval'`, with an open issue [S85 §6.1.13]; a browser that applies it makes the test report no support, and SortableJS then hides its drag ghost while it locates the drop target [S87]. Browser behaviour is not confirmed in the official documentation: a manual browser check under this policy covers it ([testing.md](testing.md#website-render-tests)). |

## CLI login

SE9. Requirements: FR-AUTH-030…036, FR-AUTH-045, FR-AUTH-048, FR-AUTH-052, FR-AUTH-054…058, FR-AUTH-062. Routes and members: [web-api.md](web-api.md#cli-login-endpoints). CLI side: [cli.md](cli.md#login). (P unless marked.)

### Authorization request

`GET /oauth/authorize` is a WEBSITE route (session-authenticated). The CLI builds two URLs with the same `state` and PKCE challenge, differing only in `redirect_uri`: the browser URL (loopback) and the printed URL (pasted code) ([cli.md](cli.md#login)).

| Parameter | Rule | Source |
|-----------|------|--------|
| `response_type` | `code` | [S135 §4.1.1] |
| `client_id` | `planner`, the one public client identifier shared by the CLI and other WEB API clients (FR-AUTH-024). No client secret: native apps are public clients, and requiring client authentication is NOT RECOMMENDED [S136 §8.4, §8.5]. | [S135 §2.3] |
| `redirect_uri` | Exactly `http://127.0.0.1:<port>/callback`, `<port>` a decimal 1–65535 without leading zero (any port is allowed for loopback IP redirects [S136 §7.3]); or `<origin>/oauth/code`, `<origin>` being `PLANNER_PUBLIC_URL`, which has no path ([operations.md](operations.md#configuration)), the pasted-code mode. Loopback: string comparison, no normalisation [S137 §2.1]. Pasted-code mode: both the received value and `<origin>/oauth/code` are normalised the same way before a string comparison: scheme and host lowercased [S149 §6.2.2.1], a port equal to the scheme's default (80 for `http`, 443 for `https`) removed [S149 §6.2.3], the path kept unchanged (U, 2026-12-04). One normalisation, in `crates/planner-business-contracts/src/url.rs` (`split_http_origin`, `normalise_http_url`), used by the business layer at consent and at code exchange and by the [CSRF](#csrf) `Origin` check (`76fd470`). This departs from exact string matching [S137 §2.1] only by case of scheme and host and by the default port; one URI is still accepted, so a CLI whose server URL differs from `PLANNER_PUBLIC_URL` in those respects alone still logs in ([cli.md](cli.md#auth-login-and-auth-setup-token)). `localhost` is refused (NOT RECOMMENDED [S136 §8.3]). The business layer receives the address `<origin>/oauth/code` from the container ([layered-architecture.md](layered-architecture.md#dependency-injection-container), Addresses of the WEBSITE). `/oauth/code` is an identifier, not a route: the code page is the answer to the consent `POST` ([below](#consent)). | FR-AUTH-033, FR-AUTH-056 |
| `code_challenge` | 43 characters `[A-Za-z0-9_-]`: BASE64URL(SHA256(verifier)) of a 43-character verifier [S37 §4.1, §4.2]. | FR-AUTH-030 |
| `code_challenge_method` | `S256`, required. Absent (which would mean `plain` [S37 §4.3]) or `plain` is refused [S37 §7.2]. | SE9 |
| `state` | Required: 43 characters `[A-Za-z0-9_-]` (32 CSPRNG bytes, base64url). Returned on the loopback redirect and inside the displayed value `code#state`; the CLI rejects any other (CSRF on the redirect [S135 §10.12, S136 §8.9]; FR-AUTH-056). | FR-AUTH-056 |
| `device_id` | Extension parameter, `[A-Za-z0-9]{24}`: for `login`, the CLI's `DEVICE-ID`; for `setup-token`, a `DEVICE-ID` the CLI generates for that token alone ([cli.md](cli.md#login); U, 2026-12-04). Shown on the consent page and bound to the code. | FR-AUTH-023, FR-AUTH-030, FR-AUTH-032 |
| `token_kind` | Extension parameter: `login` or `setup-token`. Bound to the code and shown on the consent page. | FR-AUTH-062 |

`GET /oauth/authorize` checks the session before it validates the request (U, 2026-12-04). Validation order: `client_id` and `redirect_uri` first; if either is invalid the WEBSITE shows its error page, 400 `AUTH_REQUEST_INVALID`, and never redirects [S135 §4.1.2.1]. Any other invalid parameter: loopback mode, 303 to `redirect_uri?error=invalid_request&state=…` [S135 §4.1.2.1, S37 §4.4.1]; pasted-code mode, the error page, 400 `AUTH_REQUEST_INVALID`. (A `GET` navigation, not a form submission, so `form-action` does not apply [S145].) Without a valid session: 401 and the login page, whose "Sign in" link returns here after sign-in ([OIDC login](#oidc-login) step 2, FR-AUTH-031).

### Consent

| Aspect | Rule |
|--------|------|
| `GET /oauth/authorize` | 200: the consent page with the `DEVICE-ID`, the user's name to display (FR-IDN-021, FR-IDN-030), the statement of FR-AUTH-032 and the requested `token_kind`; a form that `POST`s every request parameter back as hidden fields, plus `csrf_token` and `decision` (`approve` or `deny`, one button each). `Cache-Control: no-store`. `frame-ancestors 'none'` (SE7) prevents framing of the page. |
| `POST /oauth/authorize` | CSRF checks of [CSRF](#csrf) (synchronizer token and `Origin`); the request is validated again as above, except that an invalid parameter other than `client_id` and `redirect_uri` in loopback mode is answered with the hand-back page to `redirect_uri?error=invalid_request&state=…`, not a 303 (SE12). `decision` missing, repeated or other than `approve` and `deny`: loopback mode, the same hand-back page; pasted-code mode, the error page, 400 `AUTH_REQUEST_INVALID`. (U, 2026-12-04) A session is required; a deactivated user has none (FR-IDN-014), so FR-AUTH-036 holds at consent. |
| Approve | One transaction: insert an `auth_codes` row ([database-schema.md](database-schema.md#central-database-planner)) with the SHA-256 of a new login code, the user, `device_id`, `token_kind`, `code_challenge`, the loopback port or none, `createddt` = now and `expiresdt` = now + 10 min. The code is displayed by this response, so the 10 minutes run from its display (FR-AUTH-052). No audit entry: a token is not yet created (FR-AUD-016). |
| Answer, loopback | 200, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`: the hand-back page, with `<meta http-equiv="refresh" content="0; url=…">` and a link to `redirect_uri?code=<code>&state=<state>` (SE12). |
| Answer, pasted code | 200, `Cache-Control: no-store`: the code page, which shows `<code>#<state>` and a copy button (`planner.js`, `data-copy` attribute) (FR-AUTH-056). |
| Deny | No row is written (FR-AUTH-035). Loopback: the hand-back page to `redirect_uri?error=access_denied&state=<state>` [S135 §4.1.2.1]. Pasted code: a page stating the refusal, with no code. |
| Success page | `GET /oauth/result?outcome=<o>&device_id=<id>`, `o` ∈ `authorized`, `refused`, `failed`: a fixed text per outcome naming the `DEVICE-ID` (FR-AUTH-057). No session needed; it changes nothing. An `outcome` that does not parse gives 400 `INVALID_REQUEST`; a `device_id` that is missing or is no `DEVICE-ID`, 400 `AUTH_REQUEST_INVALID`, from the business layer (`login_result_device`; P, rmp #295). The CLI listener redirects the browser there ([cli.md](cli.md#login)). |

### Code exchange

`POST /api/v1/oauth/token` with `grant_type=authorization_code` [S135 §4.1.3]; members in [web-api.md](web-api.md#cli-login-endpoints). No bearer credential. One transaction, locks in L3 order ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol)):

1. Read the `auth_codes` row by SHA-256 of `code` (plain read). Unknown → `AUTH_CODE_INVALID`. Already used → second use: X on the `tokens` row of its `token_id`, `revoked = 1` if the token is still active, with one audit entry `modify` `token` attributed to the token's user; commit; refuse with `AUTH_CODE_INVALID` (FR-AUTH-052, FR-AUTH-071, FR-AUD-016; [S135 §4.1.2, S137 §4.2.4]; U, 2026-12-04).
2. S on the user's `users` row: deactivated → `IDN_DEACTIVATED` (FR-AUTH-036).
3. FR-AUTH-048, `token_kind` = `login` only: X on the `login` token whose current refresh credential is `replaced_refresh_token` (when given, active, and bound to `X-Device-Id`, whoever its user is) and on every other active `login` token of the user bound to the `DEVICE-ID` of the exchange's `X-Device-Id` header (U, 2026-12-04); set `revoked = 1`; one audit entry `modify` `token` each. A login never revokes a `setup-token` token (U, 2026-12-04).
4. X on the `auth_codes` row, then, in this order: `used = 1` (a concurrent exchange won after step 1) → roll back and run the exchange once more, whose step 1 then sees the second use; this keeps the `tokens` lock ahead of the `auth_codes` lock (L3); `expiresdt` ≤ now → `AUTH_CODE_EXPIRED`; the reconstructed redirect URI differs from `redirect_uri` (pasted-code mode: compared after the normalisation of [Authorization request](#authorization-request)), `token_kind` differs, or `X-Device-Id` differs from the code's `deviceid` → `AUTH_CODE_INVALID`; BASE64URL(SHA256(`code_verifier`)) differs from `code_challenge` → `AUTH_PKCE_MISMATCH` [S37 §4.6]. Set `used = 1`.
5. Create the token; set the code's `token_id` to it ([Credentials](#credentials)) with `issueddt` = `refresheddt` = now (FR-AUTH-025, FR-AUTH-049); for `login`, its first `refresh_credentials` row. Audit `create` `token`.

Any refusal of steps 2–4 rolls back steps 3–5, so a failed exchange revokes nothing; only a second use (step 1) revokes, and only the token of the first use. A code deleted by the hourly purge, at least 10 minutes after its display, is unknown and revokes nothing. The token is created at the exchange, an instant after the consent that FR-AUTH-033 names; a code never exchanged creates nothing.

## Random source of TLS

The TLS keys and nonces of `rustls` come from AWS-LC's generator, a CTR-DRBG per thread. This section is about its seed (SE18); the secrets planner generates itself do not use it ([architecture.md](architecture.md#decisions) A20).

| Aspect | Before | With SE18 |
|--------|--------|-----------|
| Seed | A generator seeded by CPU jitter, measured once per process | The operating system: `getrandom` on Linux (`/dev/urandom` where the kernel lacks it), `getentropy` on macOS [S178] |
| Second input, mixed into the seed | The operating system | The processor's `RDRAND` or `RNDR`; where it has neither, the operating system again [S178] |

- **What is lost.** On a processor with neither instruction (for example the Cortex-A76 of a Raspberry Pi 5), the two inputs no longer come from independent sources: AWS-LC states that "randomness generation might not use two independent entropy sources" [S178]. A failure of the operating system's generator would then reach the TLS keys. planner already depends on that generator for the `DEVICE-ID`, the `state`, the PKCE verifier and every secret of the server (A20), and `getrandom` blocks until the kernel's generator is initialised.
- **What does not change.** Certificate and host name checks, TLS versions, cipher suites and key exchange groups, the post-quantum hybrid `X25519MLKEM768` included.
- **FIPS.** The option cannot be used with a FIPS build of AWS-LC [S178]; planner has none.
- **Reach.** Every `cargo` run from inside the repository reads the file: the Makefile, the `Dockerfile` (it copies the whole repository) and so the published image. A build started from outside the repository, such as `cargo install --git`, does not: it works and is as secure, with the slow start. A value already in the environment wins over the file [S178].
- **Not officially supported.** The `aws-lc-rs` documentation describes the option and this cost, and says that none of these variables is officially supported [S178]. If a release ignores it, only the slow start returns; the test `se18_the_cli_is_built_without_the_cpu_jitter_entropy_source` of `planner-cli` then fails.
- **Rejected: the `ring` provider.** Measured, it uses the same CPU (3.3 ms against 3.3 ms on aarch64 Linux) and makes the CLI binary about 1.4 MB smaller, but in `rustls` 0.23.49 it offers no post-quantum key exchange [S178], so traffic recorded today would lose its protection against a future quantum computer.

## Credentials

SE4, SE10. (P unless marked.)

| Credential | Format | Stored | Lifetime |
|------------|--------|--------|----------|
| Access credential of a `login` token | `plnr_at_` + 43 base64url characters [S40 §3.2, §5] | `tokens.access_hash`; replaced at each refresh, so the previous one stops working | 8 h from its issue: `tokens.access_expiresdt` (FR-AUTH-002; U, 2026-12-04) |
| Refresh credential | `plnr_rt_` + 43 | `refresh_credentials.secret_hash` | 30 days from its issue: the token's `expiresdt` = `refresheddt` + 30 days (FR-AUTH-026) |
| Setup token | `plnr_st_` + 43 | `tokens.access_hash` | 365 days from `issueddt`: `access_expiresdt` = `expiresdt` (FR-AUTH-059; U, 2026-12-04) |
| Login code | `plnr_ac_` + 43 | `auth_codes.code_hash` | 10 min from display, single use (FR-AUTH-052) |

Each is 32 CSPRNG bytes after its prefix, matching `^plnr_(at|rt|st|ac)_[A-Za-z0-9_-]{43}$` (51 ASCII characters). Only SHA-256 of the full string is stored; 256 bits of entropy make an unsalted indexed digest sufficient, as for sessions (D18). The prefix makes leaked credentials recognisable by scanners and logs, and lets the server refuse a credential of the wrong type without a database read. The token endpoint's responses carry `Cache-Control: no-store` [S135 §5.1, S91 §5.2.2.5].

### Request authentication

| Aspect | Rule |
|--------|------|
| Transport | `Authorization: Bearer <access credential or setup token>` [S41 §2.1]; every character is a `b64token` character. `X-Device-Id: <24 characters>` on every request, the token endpoint included (FR-AUTH-014). HTTPS only [S41 §5.3], except on the loopback interface: the CLI accepts `http` only for `127.0.0.1`, `::1` and `localhost` ([cli.md](cli.md#configuration-and-credentials)) (U). The server refuses a token request, and every request to `/api/v1/oauth/token`, with 403 `HTTPS_REQUIRED` unless its trusted proxy received it over HTTPS (`X-Forwarded-Proto` = `https`) or it is a direct loopback request: TCP peer on a loopback address and no `X-Forwarded-For` header, which a proxy always appends (B; loopback exception: B). |
| Validation | A malformed `Authorization` header, or a credential that is not `plnr_at_` or `plnr_st_`, is refused without a database read. Otherwise: look up `tokens` by `access_hash`; refuse when unknown, revoked, `access_expiresdt` ≤ now (FR-AUTH-002, FR-AUTH-059), `expiresdt` ≤ now (FR-AUTH-041), or when `X-Device-Id` differs from `tokens.deviceid` (FR-AUTH-010, FR-AUTH-011). Refusal: 401 with `WWW-Authenticate: Bearer error="invalid_token"` [S41 §3.1] and code `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED` or `DEVICE_MISMATCH`. Writes repeat the check under locks ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)). Every `/api/v1` 401, from this check or from an operation, carries the same `WWW-Authenticate` header and is charged once to the [failed token authentication bucket](#rate-limiting) (U, 2026-12-02). |
| Refusal precedence | The token checks of Validation, at authentication and under locks, come before any check on the token's user. A request with a deactivated user's token, a write included, is therefore refused with 401 `TOKEN_REVOKED` (the deactivation revoked it, FR-IDN-012), never with 403 `FORBIDDEN` (FR-AUTH-029, BR-AUTH-004). (U, 2026-12-02) |

### Refresh

SE11. `POST /api/v1/oauth/token` with `grant_type=refresh_token` [S135 §6]; `login` tokens only. One transaction: read `refresh_credentials` by SHA-256 of `refresh_token` (plain read), then X on its `tokens` row and X on the row itself, and check in this order:

| Check | Refusal (no credential issued, FR-AUTH-040) |
|-------|---------------------------------------------|
| Unknown hash, including a replaced credential already deleted 30 days after its issue | `REFRESH_INVALID`; the token is not revoked (FR-AUTH-040, FR-AUTH-070) |
| `replaced = 1`, token not revoked | The token is revoked in the same transaction, committed, and audited `modify` `token` attributed to the token's user (FR-AUTH-053, FR-AUD-016), whatever the `X-Device-Id`. The refusal is `REFRESH_REUSED`; with another `X-Device-Id` it is `DEVICE_MISMATCH`, exactly that of the next row, so that a caller from another device is told nothing of the credential or of the token, not even that it was revoked (rmp #302). A replaced row is kept for 30 days (FR-AUTH-070). The server cannot tell the legitimate client from an attacker, so the whole token goes [S137 §4.14.2]. |
| `X-Device-Id` ≠ `tokens.deviceid` | `DEVICE_MISMATCH` (FR-AUTH-010). A current credential stays valid: nothing changes. |
| Token revoked | `TOKEN_REVOKED` |
| `issueddt` + 30 days ≤ now, equivalently `tokens.expiresdt` ≤ now | `REFRESH_EXPIRED` (FR-AUTH-026) |

Success: `replaced = 1` on the presented row; insert a new row; on `tokens`, a new `access_hash`, `access_expiresdt` = now + 8 h, `refresheddt` = now, `expiresdt` = now + 30 days (FR-AUTH-039, FR-AUTH-049). No audit entry (FR-AUD-016). Two refreshes racing with the same credential serialise on the row lock: the second sees `replaced = 1` and revokes the token, as FR-AUTH-053 requires; the CLI therefore serialises its own refreshes with a file lock ([cli.md](cli.md#credential-storage-and-refresh)). The hourly task deletes every replaced row whose `issueddt` ≤ now − 30 days, the bound inclusive (U, 2026-12-04): such a credential would have expired anyway, and storage stays bounded to about one row per refresh of the last 30 days (FR-AUTH-070).

### Revocation

FR-AUTH-043: `revoked = 1` on the `tokens` row invalidates the access credential and every refresh credential of the token, because both checks read it. Each revocation is one audit entry `modify` `token` with `deviceid` = the token's `DEVICE-ID` (FR-AUD-005, FR-AUD-016) and `user` = the acting user:

| Means | Acting user | Path |
|-------|-------------|------|
| Logout (FR-AUTH-042) | the token's user | `DELETE /api/v1/me/token`, bearer = the token's own access credential |
| WEBSITE (FR-AUTH-004) | the session user, owner of the token | `POST /tokens/{id}/revoke` |
| New login on the device (FR-AUTH-048) | the user who logs in | [Code exchange](#code-exchange) step 3 |
| Reuse of a replaced refresh credential (FR-AUTH-053) | the token's user | [Refresh](#refresh) |
| Second use of a login code (FR-AUTH-071, FR-AUD-016) | the token's user | [Code exchange](#code-exchange) step 1 |
| Deactivation (BR-AUTH-004) | the administrator | `ITokenRepository::revoke_all_of_user` ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations)) |

A revocation of a revoked token is refused with `AUTH_ALREADY_REVOKED` (FR-AUTH-028); through `/api/v1/me/token` the bearer check refuses first, with 401 `TOKEN_REVOKED`.

## Authorisation

Effective permission in a project, evaluated per request from the caller's current role (FR-ACC-002…006, FR-AUTH-008, FR-AUTH-046, BR-ACC-003, BR-AUTH-005). Levels: **R** = read, **W** = read and write ([web-api.md](web-api.md#resource-map)).

| Caller | Administrator | Role in project | Effective level |
|--------|---------------|-----------------|-----------------|
| Session | yes | any or none | every operation |
| Session | no | `owner` / `member` / `viewer` | the role's rights ([actors-and-roles.md](../functional-spec/actors-and-roles.md#permission-summary)) |
| Session | no | none | none: 403 `FORBIDDEN`, FR-ACC-024 ([web-api.md](web-api.md#role-refusals)) |
| Token, either kind | yes or no | `owner` / `member` / `viewer` | the role's rights: `owner` and `member` **W**, `viewer` **R**, plus the role requirements below |
| Token, either kind | yes or no | none | none: 403 `FORBIDDEN`, FR-ACC-024, `caller_role` `null`, also for an administrator (FR-AUTH-046; OQ-117 rejected reporting the project as not found; [web-api.md](web-api.md#role-refusals)) |

A token carries no grant and no level of its own; a role change takes effect at the next request (BR-AUTH-005). An operation needs **R** or **W** ([web-api.md](web-api.md#resource-map)) and, where the functional specification says so, a role (for example `owner` for settings, FR-KBN-016). Operations excluded by FR-CLI-006 are not part of `/api/v1`, so no token reaches them (FR-AUTH-024, FR-AUTH-047). Operations that are not project-scoped in the usual way:

- User search (FR-ACC-019, FR-ACC-020): **R**, because it changes no state; the caller needs the `owner` role in the project, or, on the WEBSITE only, administrator status (BR-ACC-003). (Level: U.)
- Administrator user search (FR-ACC-021): a session caller who is an administrator; refused for every other caller, whatever their project roles, and for every token `Caller` (FR-AUTH-047); WEBSITE-only ([web-api.md](web-api.md#website-routes)).
- A user's photo and name to display (FR-AUTH-027: `displayname`, else `name`, as FR-IDN-021): any valid token; read-only.
- The token's own user and token, `GET /api/v1/me` (FR-AUTH-064): any valid token; with the member list, one of the two reads of `email` through a token, this one limited to the token's own user (U, 2026-12-04).
- The member list, `GET /api/v1/projects/{p}/members` (FR-ACC-027): **R**; returns the `email` of each member of the project to every role, viewers and tokens included (U, 2026-12-09).
- Revocation of the token's own token, `DELETE /api/v1/me/token` (FR-AUTH-042): any valid token, for itself only.

Refused with 403 `FORBIDDEN` ([web-api.md](web-api.md#status-mapping)): a token `Caller` on a WEBSITE-only operation (FR-AUTH-024, [layered-architecture.md](layered-architecture.md#application-layer)); any operation, read or write, platform or project, whose acting user is deactivated, administrator or not, once a token caller's token has passed its checks ([refusal precedence](#request-authentication)) (in writes under the locks of [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#permission-check-in-writes)). (U, 2026-12-02)

## Rate limiting

Token buckets held in server memory (single instance, A1), implemented with `governor` keyed rate limiters (`RateLimiter::keyed`, `check_key`) [S50] in the server's own axum middleware. `tower_governor` 0.8.0 supports axum 0.8 [S51] but is not used: its `SmartIpKeyExtractor` reads `X-Forwarded-For` without the trusted-proxy rule of [below](#reverse-proxy-and-client-address), and the failed-authentication bucket counts responses, not requests (B). A request passes every bucket that applies to it; otherwise 429 with code `RATE_LIMITED` and `Retry-After` in whole seconds [S42 §4]. Values are configuration ([operations.md](operations.md#configuration)). Defaults: B.

| Bucket | Key | Applies to | Default rate | Default burst | Rationale |
|--------|-----|------------|--------------|---------------|-----------|
| General | client IP | every request, before authentication | 200/s | 400 | Equal to NFR-PERF-002, so one host or NAT running many agents can reach the required load. |
| Token | token id | authenticated `/api/v1` requests | 20/s | 40 | 10× the mean share of an active user (200 req/s over ≥ 100 active users, NFR-PERF-001/002), leaving room for agent bursts. |
| Login | client IP | `/auth/login`, `/auth/callback`, `/oauth/authorize` (`GET` and `POST`) | 10/min | 10 | Stricter on authentication endpoints. A CLI login costs at most four of them. (`/oauth/authorize`: P) |
| Token endpoint | client IP | `POST /api/v1/oauth/token`, before any database read | 30/min | 30 | Exchanges are rare and refreshes come once per 8 h per token; 30/min leaves room for many agents behind one address. Each refusal with `invalid_grant` is also charged to the failed token authentication bucket. Order at the endpoint: HTTPS or direct loopback ([Request authentication](#request-authentication)), this bucket (charged), the failed token authentication bucket (checked, not charged), then the body is parsed (U, 2026-12-04). (P) |
| Failed token authentication | client IP | `/api/v1` requests refused with 401, each charged once ([above](#request-authentication)), and token-endpoint refusals with `invalid_grant` | 10/min | 10 | Bounds hash lookups from invalid tokens. Guessing a 256-bit secret is infeasible regardless. |

Idle keys are evicted by `retain_recent` [S50], called by the hourly task, which bounds memory. (B; call site: B)

## Reverse proxy and client address

| Aspect | Rule |
|--------|------|
| Listener | Plain HTTP on `PLANNER_LISTEN_ADDR`, an internal interface; with the OCI image ([operations.md](operations.md#decisions) O6) this holds only if the operator does not publish the port publicly. |
| Trusted proxies | `PLANNER_TRUSTED_PROXIES`: list of CIDR ranges. |
| Client IP | If the TCP peer is trusted: walk `X-Forwarded-For` from right to left, skipping trusted addresses; the first untrusted address is the client IP; if none, the peer. An entry that is not a valid IP address stops the walk, and the client IP is then the peer (U, 2026-12-02). If the peer is not trusted: `X-Forwarded-For` and `X-Forwarded-Proto` are ignored and the client IP is the peer. Used for rate limiting and logs. (B) |
| Scheme | The last `X-Forwarded-Proto` value from a trusted peer; `http` otherwise. Used for the HTTPS check on tokens and the token endpoint. |
| Public origin | `PLANNER_PUBLIC_URL` (validated at startup, [operations.md](operations.md#configuration)) is the only source for the OIDC `redirect_uri`, the pasted-code `redirect_uri` of the CLI login and the `Origin` check. The `Host` header is not used. (B) |
| Proxy obligations | Terminate TLS; append the peer to `X-Forwarded-For`; set `X-Forwarded-Proto`; not expose the internal listener. ([operations.md](operations.md#deployment)) |

`X-Forwarded-For` and `X-Forwarded-Proto` are de facto headers; no governing standard is cited for them.

Secrets in logs: [operations.md](operations.md#observability).
