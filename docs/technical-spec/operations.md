---
title: Operations
status: draft
last-reviewed: 2026-12-28
related: [architecture.md, security.md, database-schema.md, testing.md]
---

# Operations

## Overview

Build artefacts, deployment, configuration, observability and backup of the server. Source ids `[Sn]` refer to the [source register](database-schema.md#sources). Decider key: [README.md](README.md#conventions).

## Decisions

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| O1 | Two artefacts: an OCI image, and a Linux binary with an example systemd unit. | Container and bare-host deployments. Static assets and templates are inside the binary (A4, A5), so each artefact is self-contained. | U |
| O2 | Logs: structured JSON to stdout via `tracing`, with a request id. No metrics endpoint. | The container runtime or journald collects stdout. tracing-subscriber's `Json` formatter emits newline-delimited JSON (crate features `fmt`, `json`, `std`) [S33]. | U |
| O3 | `/health` and `/ready` endpoints. | Supervisor and proxy checks. | U |
| O4 | Backup: physical instance-wide backup with mariadb-backup plus a copy of the photo directory, run by the operator. The application takes no backup and checks none; every upgrade that brings migrations assumes the operator took a backup before starting the new version ([database-schema.md](database-schema.md#decisions) D25). | One consistent point in time for `planner` and every `planner_<project>` ([below](#backup-and-restore)). | U |
| O5 | Configuration from environment variables. A secret may instead be read from a file named by the same variable with suffix `_FILE`. | Works unchanged in OCI (env, mounted secrets) and systemd (`EnvironmentFile`). | B |
| O6 | The OCI image sets `PLANNER_LISTEN_ADDR=0.0.0.0:8080` in its environment. The Linux binary keeps the default `127.0.0.1:8080`. The operator MAY override either. | With the loopback default, the port the image exposes is unreachable from outside the container. | U (2026-11-30) |
| O7 | The OCI image keeps the loopback default of `PLANNER_TRUSTED_PROXIES`. When running the container, the operator MUST set it to the reverse proxy's address. | A broad default range is rejected: any host in it could spoof `X-Forwarded-For`. | U (2026-11-30) |
| O8 | Licence allow-list of the build, checked by `cargo-deny` 0.22.0 `[licenses] allow` (a dependency whose licence expression none of these satisfies fails the check) [S67]: `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, `Zlib`, `CDLA-Permissive-2.0`. One per-crate exception, `[licenses] exceptions = [{ crate = "option-ext", allow = ["MPL-2.0"] }]` [S67, S134]: `MPL-2.0` is admitted for `option-ext` only and stays outside the allow-list for every other crate. Rejected: `MPL-2.0` in the allow-list; dropping `directories`. | `CDLA-Permissive-2.0` is the licence of `webpki-roots` 1.0.x (Mozilla CA bundle data), which `sqlx` 0.9.1 pulls through feature `tls-rustls` (= `tls-rustls-ring` → `tls-rustls-ring-webpki`) [S66]. `option-ext` 0.2.0 is `MPL-2.0`, reached through `directories` 6.0.0 → `dirs-sys` 0.5.0 (`option-ext` ^0.2.0), and `directories` is mandated by [cli.md](cli.md#decisions) C9 [S134]. | U (2026-11-30; `option-ext` exception: U, 2026-12-04, rmp #129) |
| O9 | The operator script that creates the three accounts (runtime, migration, provisioning) takes the account host as a parameter, with no default. The operator restricts it to the planner server's address. The runbook documents it. | Each account accepts connections only from the planner server. | U (2026-11-30) |
| O10 | Every development container of `dev/compose.yaml` is published only on the host's loopback address `127.0.0.1`; no other host address is bound: MariaDB on port 3307 (U, 2026-12-02), its only service. The development environment runs no identity provider: it uses the quality environment's, a resoc identity provider [S46], with an OIDC client and accounts of its own there (U, 2026-12-28; until then `dev/compose.yaml` ran one, rmp #212). When a private CA signed that provider's certificate, the server trusts the CA through the login keychain on macOS, and on Linux through `SSL_CERT_FILE`, which `dev/planner.env.example` sets ([security.md](security.md#oidc-login) step 1). The automatic tests use this same environment, with databases and accounts of their own ([testing.md](testing.md#the-test-database), T5). In the development MariaDB only, the three accounts, and those of the tests, use host `'%'` and `PLANNER_DB_RUNTIME_HOST=%`. Production follows O9. | Connections reach the MariaDB container through the Docker bridge, whose address is not fixed (Compose can change it), so no fixed host can be named. A shared identity provider frees the resources of the developer's machine. | U (2026-11-30, 2026-12-02, 2026-12-28; the tests: 2026-12-29) |
| O11 | The server refuses to start when `PLANNER_DB_RUNTIME_USER` or `PLANNER_DB_RUNTIME_HOST` contains `'`, `\` or a control character. Enforced in two places: `planner-server` checks both values when it loads the configuration and refuses to start; the data layer (`planner-data-mariadb`) checks them again whenever it renders a GRANT or REVOKE template, and refuses to render. (Placement: U, 2026-11-30.) | Both are substituted into the text of GRANT and REVOKE steps (D27), which take no bound parameters, so these characters could break or alter the statement. | U (2026-11-30) |
| O12 | No MariaDB service creates `planner`: the development Compose file, which every local gate uses (no hosted CI, U 2026-12-04), does not set `MARIADB_DATABASE`. `planner` is created only by the operator script, with the D3 `CREATE DATABASE` statement ([database-schema.md](database-schema.md#decisions)). | A database pre-created by the image takes the server default collation `utf8mb4_uca1400_ai_ci`, not D3's, and its tables inherit it; the committed schema dumps record these collations ([architecture.md](architecture.md#code-generation) CG3, CG4). | U (2026-11-30) |

## Packaging

| Artefact | Content |
|----------|---------|
| OCI image | The server binary; runs as a non-root user; exposes the listen port (O6); the photo directory is a mounted volume. The builder stage installs `tpl` 0.1.3 and verifies it against the SHA-256 hash pinned in the `Dockerfile` before building ([architecture.md](architecture.md#code-generation) CG1, CG5). |
| Linux binary | The server binary, plus an example systemd unit that sets `Restart=on-failure`, which restarts on a non-zero exit [S47] (the startup sequence relies on it, [architecture.md](architecture.md#startup-sequence)), reads an `EnvironmentFile` [S47], and runs as a dedicated user owning the photo directory. |
| CLI | The `planner` binary ([cli.md](cli.md)). Distribution channels are not specified. |

## Deployment

1. MariaDB ≥ 11.8 with the [required server settings](database-schema.md#required-server-settings).
2. The operator creates the database `planner` and the three accounts, with the host of O9 and the account-level grants of [database-schema.md](database-schema.md#privileges). Nothing else: at first start the application performs the initial setup (tables, indexes, runtime grants, default rows) through the migration account, and at every later start it applies the pending migrations ([database-schema.md](database-schema.md#schema-versioning), D16, D19).
3. A reverse proxy terminates TLS and forwards to `PLANNER_LISTEN_ADDR`, appending `X-Forwarded-For` and setting `X-Forwarded-Proto` ([security.md](security.md#reverse-proxy-and-client-address)). `PLANNER_TRUSTED_PROXIES` lists the proxy's address (O7). The proxy does not expose `/health` and `/ready` publicly.
4. An OIDC client registered at the provider with redirect URI `PLANNER_PUBLIC_URL/auth/callback`.
5. Start the server. Migrations and recovery run before it listens.

## Configuration

Every value the server reads. "Secret" values accept the `_FILE` form (O5). Defaults marked B are proposals accepted by the user.

| Variable | Meaning | Default | Source |
|----------|---------|---------|--------|
| `PLANNER_LISTEN_ADDR` | Internal HTTP listen address | `127.0.0.1:8080` (B); OCI image: O6 | SE6, O6 |
| `PLANNER_PUBLIC_URL` | Public `https` origin; OIDC redirect base, the CLI login's pasted-code `redirect_uri` and the `Origin` check. Validated at startup step 1 ([architecture.md](architecture.md#startup-sequence)): an absolute `https` URL with a host, an empty or `/` path, and no query or fragment, so the routes and the `__Host-` cookies sit at its root (SE1, SE3); otherwise the server refuses to start (U, 2026-12-04) | required | SE1, SE3, SE9 |
| `PLANNER_TRUSTED_PROXIES` | CIDR list | `127.0.0.1/32,::1/128` (B) | SE6, O7 |
| `PLANNER_DB_HOST`, `PLANNER_DB_PORT` | MariaDB address | required; `3306` | NFR-ARCH-004 |
| `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD` (secret) | Runtime account | required | D17, O11 (user) |
| `PLANNER_DB_RUNTIME_HOST` | Host part of the runtime account, as created by the operator (O9; development and tests: O10); used in GRANT and REVOKE ([database-schema.md](database-schema.md#privileges)) | required (U, 2026-11-30) | D19, D27, O9, O10, O11 |
| `PLANNER_DB_PROVISIONING_USER`, `PLANNER_DB_PROVISIONING_PASSWORD` (secret) | Provisioning account | required | D17 |
| `PLANNER_DB_MIGRATION_USER`, `PLANNER_DB_MIGRATION_PASSWORD` (secret) | Migration account | required | D17 |
| `PLANNER_DB_POOL_MAX` | Pool maximum | `32` (B) | DA5 |
| `PLANNER_DB_SSL_MODE` | `disabled`, `preferred`, `required`, `verify_ca` or `verify_identity` | `disabled` (U) | DA9 |
| `PLANNER_DB_SSL_CA` | CA certificate file for `verify_ca` / `verify_identity` | none (B) | DA9 |
| `PLANNER_OIDC_ISSUER` | Issuer URL | required | SE1, FR-IDN-024 |
| `PLANNER_OIDC_CLIENT_ID` | Client id | required | SE1 |
| `PLANNER_OIDC_CLIENT_SECRET` (secret) | Client secret | required | SE1 |
| `PLANNER_OIDC_AUTH_ENDPOINT`, `PLANNER_OIDC_TOKEN_ENDPOINT`, `PLANNER_OIDC_JWKS_URI`, `PLANNER_OIDC_USERINFO_ENDPOINT` | Explicit endpoints for a provider without discovery. Setting the first switches discovery off; the first three are then required, UserInfo optional. | unset (U; names: B) | SE1 |
| `PLANNER_COOKIE_KEY` (secret), `PLANNER_COOKIE_KEY_PREVIOUS` (secret) | Key of the pre-login cookie, and the previous key accepted during rotation: standard base64 of ≥ 64 bytes. | required; unset | [security.md](security.md#pre-login-cookie) |
| `PLANNER_FIRST_ADMIN_SUB` | IdP `sub` of the first administrator | required | FR-ACC-012 |
| `PLANNER_PHOTO_DIR` | Photo directory | required | [architecture.md](architecture.md#user-photo-storage) |
| `PLANNER_PHOTO_DELETE_DELAY` | Minimum age of an unreferenced photo file before the sweep deletes it. MUST exceed the interval between backups. | `48h` (U) | [architecture.md](architecture.md#periodic-tasks) |
| `PLANNER_SESSION_IDLE_TIMEOUT` | Session idle timeout | `8h` | SE2 (U) |
| `PLANNER_SESSION_ABSOLUTE_TIMEOUT` | Session absolute timeout | `7d` | SE2 (U) |
| `PLANNER_RATE_IP_RPS`, `PLANNER_RATE_IP_BURST` | General per-IP bucket | `200`, `400` (B) | SE5 |
| `PLANNER_RATE_TOKEN_RPS`, `PLANNER_RATE_TOKEN_BURST` | Per-token bucket | `20`, `40` (B) | SE5 |
| `PLANNER_RATE_LOGIN_PER_MIN`, `PLANNER_RATE_LOGIN_BURST` | Login bucket, per IP | `10`, `10` (B) | SE5 |
| `PLANNER_RATE_AUTHFAIL_PER_MIN`, `PLANNER_RATE_AUTHFAIL_BURST` | Failed-token bucket, per IP | `10`, `10` (B) | SE5 |
| `PLANNER_RATE_OAUTH_PER_MIN`, `PLANNER_RATE_OAUTH_BURST` | Token endpoint bucket, per IP | `30`, `30` (P) | SE5, SE9 |
| `PLANNER_LOG` | `tracing` level filter | `info` (B) | O2 |

Fixed values, not configuration: pool acquire timeout 2 s (DA7); session `innodb_lock_wait_timeout` 5 s (DA8); periodic task interval 1 h; request timeouts and request body limits ([layered-architecture.md](layered-architecture.md#http-protocol-mechanisms) P5).

## Observability

| Aspect | Rule | By |
|--------|------|----|
| Format | One JSON object per line on stdout [S33]. | U |
| Request id | Taken from `X-Request-Id` when sent by a trusted proxy, otherwise generated. Returned in the `X-Request-Id` response header and in problem details (`request_id`); attached to every log line of the request. | U (header handling: B) |
| Failed start | Every failed start ends with one ERROR line `startup failed`, the last line of the run, whose field `step` names the failed step: `configuration` (step 1), `container` (wiring, LA20), `startup` (steps 2–7, Maintenance unit), `listener` (step 8) ([architecture.md](architecture.md#startup-sequence)); field `cause` gives the reason. When a migration failed, it follows [`migration_failed`](#migration-log). | U (2026-12-02) |
| Request log | One line per request: request id, method, route template, status, latency in ms from receipt to response, client IP, user id when known, project when applicable. The latency field is the NFR-PERF-003 measurement point (measured at the server, excluding network transit). | B |
| Never logged | CLI credentials of every type (access, refresh, setup token, login code, the `code#state` value) and PKCE verifiers and challenges of the CLI login, the bodies and query strings of `/api/v1/oauth/token` and `/oauth/authorize`, `Authorization` headers, session ids, `Cookie` and `Set-Cookie` headers, CSRF tokens, OIDC codes, `state`, `nonce` and PKCE verifiers, the OIDC client secret, database passwords. Request and response bodies are not logged. | U (list beyond the decision: B) |
| `/health` | 200 while the process runs. No authentication. | U |
| `/ready` | 200 after the startup sequence completed and while `IDataSource::ping` succeeds ([layered-architecture.md](layered-architecture.md#other-data-layer-interfaces)), checked by the Maintenance unit (P9); 503 otherwise. No authentication. | U (condition: B; `ping`: U, 2026-12-01) |
| Metrics | None. | U |

### Migration log

Every migration run writes structured lines (O2) with `target = "planner::migration"`. (U, 2026-11-24: clear and explicit failure log; fields: B.)

| Event | Level | Fields |
|-------|-------|--------|
| `migration_plan` | INFO | database, current `version` and `step`, expected version, list of pending migrations (number, name, app version) |
| `migration_started` / `migration_applied` | INFO | database, migration number and name, app version, attempt, duration in ms (applied) |
| `migration_step` | DEBUG | database, migration, step index / total, duration in ms; no step kind (U, 2026-12-02) |
| `migration_failed` | ERROR | see below |
| `migration_backup_assumed` | WARN | written once per run, before the first applied migration: the first database to migrate, its pending migrations; text: the operator is assumed to have taken a backup (D25) (once per run: U, 2026-12-02) |
| `migration_refused` | ERROR | database, reason (`unknown_state`, `database_newer`, `checksum_mismatch`, `evolution_impossible`), found and expected versions, migration number and both checksums when relevant, remediation ([below](#remediation-of-migration_refused)) |
| `schema_check_complete` | INFO | every database with its final version, expected versions, total duration in ms |

`migration_failed` carries, in one line:

| Field | Content |
|-------|---------|
| `database` | `planner` or `planner_<project>` |
| `app_version` | the running binary's version |
| `from_version`, `target_version` | the database's version when the run started and the version expected |
| `migration`, `migration_name`, `migration_app_version` | the failing migration |
| `step`, `steps_total`, `step_kind` | the failing step; `step_kind` is `ddl`, `grant`, `revoke` or `dml`, and is omitted when the step does not exist in the catalogue (U, 2026-11-30) |
| `statement` | the SQL text of the failing statement (catalogue SQL is static and contains no secret) |
| `db_error_code`, `sqlstate`, `db_message` | from the MariaDB error [S26] |
| `transaction` | `rolled_back` (DML), `statement_reversed` (atomic DDL), or `not_transactional` (GRANT or REVOKE, idempotent); omitted whenever `step_kind` is omitted (U, 2026-12-02); stated by the data layer (`StepUndone`; P, rmp #294) |
| `state_left` | `version` and `step` now recorded in `schema_version` |
| `remediation` | fixed text: the step is pending and the next start retries it; fix the cause reported in `db_message` (privileges, data rejected by the step, server settings), then restart |
| `summary` | the summary recorded in `schema_migrations.last_error`, untruncated: `step <n>; code <code>; SQLSTATE <sqlstate>; <message>`, the code and SQLSTATE parts omitted when absent (U, 2026-12-02) |

The same summary (code, SQLSTATE, message, step) is stored in `schema_migrations.last_error` when possible, truncated to the column's 65,535 bytes ([database-schema.md](database-schema.md#history-d21)); this line keeps the full text. The process then exits non-zero (D22). The next and last line of the run is `startup failed` ([Observability](#observability), Failed start). (U, 2026-12-02)

A failure that has no event above is logged at ERROR with `target = "planner::migration"`: a data error while inspecting a database, bootstrapping it, or starting or completing a migration; a database not at the expected version in startup step 6 ([architecture.md](architecture.md#startup-sequence)). (U, 2026-12-02)

#### Remediation of `migration_refused`

The `remediation` field is one fixed text per refused state, as implemented in `crates/planner-business/src/maintenance.rs` ([database-schema.md](database-schema.md#detection)). (U, 2026-12-02)

| Reason | State | `remediation` |
|--------|-------|---------------|
| `unknown_state` | `planner` absent | `the database planner does not exist: create it (operations.md Deployment step 2), then restart; the application never creates it` |
| `unknown_state` | project database absent | `the database of an active project does not exist: restore it from the backup, then restart` |
| `unknown_state` | no `schema_version` row in a resumable state (a project database empty or with a bootstrap in progress; any database with other tables and no `schema_version` row) | `the database has no schema_version row in a state the application can resume: restore it from the backup or repair it, then restart` |
| `evolution_impossible` | the catalogue fails its integrity check | `the binary's migration catalogue fails its integrity check: run a release whose catalogue is sound` |
| `evolution_impossible` | a migration in progress is absent from the catalogue | `a migration in progress is not in this binary's catalogue: run the release that started it` |
| `database_newer` | `version` > expected | `the database was migrated by a newer planner release: run that release or a later one` |
| `checksum_mismatch` | an applied migration's checksum differs | `an applied migration differs from the one this binary carries: run the release that applied it, or restore the database from the backup` |

## Backup and restore

Executed by the operator (O4). The application is not responsible for backups (D25).

Before upgrading planner to a release that may carry migrations, the operator MUST take a backup (steps below). The new binary migrates at its first start without asking; if a migration fails, the database stays at its last completed step (D20), and returning to the previous release requires restoring that backup, because migrations are not reversible and an older binary refuses a newer database (D22).

Backup:

1. `mariadb-backup --backup --target-dir=<dir>` on the running server, then `mariadb-backup --prepare --target-dir=<dir>` [S27]. InnoDB hot backups are supported. After prepare, InnoDB recovery makes the copy consistent at one point in time, and the default global read lock makes all tables consistent at that point regardless of engine; `--no-lock` MUST NOT be used, because without the lock only InnoDB tables are consistent [S27]. The backup user needs at least `RELOAD, PROCESS, LOCK TABLES, BINLOG MONITOR` [S27].
2. Copy `PLANNER_PHOTO_DIR`, after step 1 and within `PLANNER_PHOTO_DELETE_DELAY` of it.

The backup covers every database and the `mysql` system tables, so accounts and grants are restored with the data.

Photo coherence: a replaced or removed photo file is deleted no earlier than `PLANNER_PHOTO_DELETE_DELAY` after the change ([architecture.md](architecture.md#user-photo-storage)). When that delay exceeds the interval between backups, step 2 still finds every file referenced by the step-1 snapshot. Files created after the snapshot are copied too and are unreferenced after restore; the sweep removes them once older than the delay.

Restore order:

1. Stop planner, then stop MariaDB.
2. Empty the MariaDB `datadir`; `mariadb-backup --copy-back --target-dir=<dir>`; restore ownership of the `datadir` to the MariaDB user; start MariaDB [S27].
3. Restore the photo directory.
4. Start planner. Its startup sequence migrates and recovers as after any restart.
