---
title: Database schema
status: draft
last-reviewed: 2026-12-09
related: [domain-model.md, data-integrity-and-concurrency.md, architecture.md, security.md, open-questions.md, web-api.md, ../functional-spec/multi-project.md, ../functional-spec/overview.md, ../functional-spec/audit-log.md]
---

# Database schema

## Overview

Persistence is MariaDB (NFR-ARCH-004). It uses one central database, `planner` (FR-PRJ-003), and one database per project, `planner_<project>` (FR-PRJ-002, FR-PRJ-004). Access is through sqlx with explicit SQL, no ORM ([architecture.md](architecture.md#decisions) A3).

## Decisions

Decider key: [README.md](README.md#conventions). **[S22]** = local test on MariaDB 11.8.9, 2026-11-23.

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| D1 | The minimum server version is **MariaDB 11.8 LTS**. | 11.8 is LTS: first GA 11.8.2 on 2025-06-04, maintained until June 2028 [S1]. Latest at review: 11.8.10, 2026-11-16 [S2]. | U |
| D2 | Ids are native `AUTO_INCREMENT`, unsigned, sized to the smallest type that covers the expected number of creations: `SMALLINT UNSIGNED` (2 bytes, max 65,535) for projects, Sprints, Releases, boards, board columns and tags; `MEDIUMINT UNSIGNED` (3 bytes, max 16,777,215) for users, project roles, tokens, Work Items and the central audit log; `INT UNSIGNED` (4 bytes, max 4,294,967,295) for comments, the project audit log and refresh credentials. Gaps are acceptable and ids are never reused. | InnoDB keeps the counter across restarts. Deleted values are never reused. Rolled-back and failed inserts leave gaps [S7]. The counter survives a restart [S22]. Matches FR-WI-003, FR-CMT-004, FR-SPR-015 and FR-REL-010 (increasing, never reused, gaps allowed). Policy: use the least, grow only as far as needed. The ceiling bounds creations, not live rows, because ids are not reused. Examples: 65,535 Sprints is more than a weekly Sprint for 1,000 years; 16.7 million Work Items per project exceeds the largest known trackers' projects; comments and project audit entries grow fastest (several per Work Item and per change), so they get `INT`; so do refresh credentials, one per refresh of every active `login` token. Every FK column has exactly the type of the id it references. `audit_log.entityid` has the type of the widest id its entities use (`INT` in projects, `MEDIUMINT` centrally); the central log therefore has the same columns as the project log (FR-AUD-007) with narrower integer widths. Exhausting a counter makes inserts fail with error 167, SQLSTATE 22003, as received by the client [S48], and needs a widening migration. | U (widths: B) |
| D3 | Engine InnoDB. Each database's default is `CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin`. | FKs are supported only by InnoDB [S5]. An explicit default stops the 11.8 server default, `utf8mb4_uca1400_ai_ci` [S1], which ignores case and accents, from applying silently. `nopad_bin` compares exactly, including trailing spaces [S6, S10]. | B |
| D4 | Machine identifiers (project name, tag name and value, `deviceid`, IdP subject) use `CHARACTER SET ascii COLLATE ascii_nopad_bin`. | Their alphabets are ASCII (FR-PRJ-005, FR-TAG-012, FR-AUTH-023, [S21]). NO PAD keeps `'x'` and `'x '` distinct [S6], which matters for IdP subjects (identity confusion). | B (NO PAD instead of `ascii_bin`: see [deviations](#deviations-from-the-brief)) |
| D5 | Sprint, Release and Board `name` use `utf8mb4_uca1400_nopad_ai_ci`. | Uniqueness ignores letter case and diacritics (FR-SPR-016, FR-REL-012, FR-KBN-022) (U). UCA-14.0.0 collations exist since 10.10.1 [S6]. `'Versão' = 'versao'` [S22]. The equality goes beyond case and diacritics: `'ß' = 'ss'` and full-width `'Ａ' = 'a'` also hold [S22]. This is acceptable under the decision. | U / B |
| D6 | Date-only fields are `DATE`. Date-times are `DATETIME` holding UTC, produced by the application at second precision, except the date-times of FR-PLT-009, which are `DATETIME(3)` (D30). Every connection sets `time_zone = '+00:00'`. | NFR-DATA-001 (INVIOLABLE), FR-PLT-005. `DATETIME` covers years 1000–9999 with 0–6 fractional digits, 0 by default [S9]. It is not shifted by `time_zone`, while `TIMESTAMP` is: a value inserted at `+00:00` and read at `+05:00` returns 12:00 from `DATETIME(6)` and 17:00 from `TIMESTAMP(6)` [S9, S22]. A fraction supplied to `DATETIME` is truncated (`10:11:12.987` → `10:11:12`) [S22]. `TIMESTAMP` is rejected: it converts between the session time zone and UTC on every store and read. Its range is limited to 1970-01-01 00:00:01 – 2106-02-07 06:28:15 UTC in 11.8, and only on 64-bit platforms [S1, S9]. | B (FR-PLT-009 exception: P, rmp #206) |
| D7 | Text with no functional limit uses `MEDIUMTEXT`. Technical maximum: **16,777,215 bytes** of UTF-8. | MEDIUMTEXT has a 3-byte length prefix that counts bytes, so multibyte text holds fewer characters [S10]. This fills the gaps left by FR-WI-025, FR-CMT-012, FR-SPR-024, FR-REL-021 and FR-PRJ-010. Tag `desc` has no functional limit either (FR-TAG-002). | B |
| D8 | Bounded Unicode text (≤200 code points) uses `VARCHAR(200)`. The application trims (FR-PLT-006) and counts code points. | `VARCHAR(M)` counts characters [S10]. A multibyte character counts as one [S10, CHAR_LENGTH]. In strict mode a longer value is an error, not a truncation [S10]. | B |
| D9 | Plural table names. The identifiers `desc` and `release` are avoided. Column `description` maps to the API field `desc`. FK columns end in `_id`. | `DESC` and `RELEASE` are reserved [S8]. `TEXT` and `ACTION` are permitted unquoted [S8]. `name`, `value`, `kind`, `state`, `level`, `position` and `role` are not reserved [S8]. | B |
| D10 | References from a project database to central `users.id` (`comments.author_id`, `audit_log.user_id`, `work_items.assignee_id`) are logical. They have no FK. | Users are never deleted (FR-IDN-011), so references stay valid. Each project database stays self-contained for `DROP DATABASE` (FR-PRJ-009) and for backup. | B |
| D11 | Project database name = `planner_` + project name, at most 58 characters. | The identifier limit is 64 characters [S12]. FR-PRJ-005 caps the name at 50. | B |
| D12 | Boolean columns are `TINYINT UNSIGNED` (1 byte) with `CHECK (col IN (0,1))`. Every numeric column is `UNSIGNED`: no column holds negative values. | `BOOL` is a synonym for signed `TINYINT(1)` and does not restrict the range by itself [S20]; `UNSIGNED` states that no negative value is meaningful and doubles the positive range at the same size. | B |
| D13 | Every `REGEXP` in a CHECK starts with `(?-i)`. | `REGEXP` is case-insensitive except on binary strings. `(?-i)` forces a case-sensitive match [S17]. | B |
| D28 | A `REGEXP` in a CHECK that must match the whole value ends with `(?!.)` under `(?s)`, never with `$`: `(?-i)(?s)^…(?!.)`. `ck_users_idp_subject` needs no anchor at the end, because `[^ -~]` refuses a newline anywhere. | By default `^` and `$` mean `\A` and `\Z`, and `\Z` also matches before a newline at the end of the subject [S72], so `^…$` accepts a value ending in a newline [S74]. With `(?s)` the dot matches newline characters, so the negative lookahead `(?!.)` holds only at the absolute end [S72, S74]. `\z` would also anchor there [S72], but a backslash in a string literal must be doubled unless `NO_BACKSLASH_ESCAPES` is set [S72], so the stored pattern would depend on the `sql_mode` of the migration session; `(?!.)` needs no backslash. | U (2026-11-30) |
| D14 | `CHECK` is used for row-local rules. An expression that evaluates to NULL passes. | A row is rejected only when an expression returns false. NULL acceptance is shown by example [S3]. | B |
| D15 | Each database has a `schema_version` table and a `schema_migrations` history table (D21). Migrations run over the central database and every project database. | Project databases are created at runtime (FR-PRJ-002) and must stay structurally identical. | B |
| D16 | Migrations run automatically at server startup, before requests are accepted: the initial setup of an empty database and every pending migration, sequentially, from the database's version to the binary's, whatever the number of application versions skipped. Each migration is a list of idempotent steps; `schema_version` records the version and the completed step, so a re-run resumes ([Schema versioning](#schema-versioning)). | The application, not the operator, owns schema changes (U, 2026-11-24). DDL commits implicitly [S13], so a migration cannot be one transaction; D20 makes each step transactional instead. | U |
| D17 | Three MariaDB accounts: runtime, provisioning, migration ([Privileges](#privileges)). | Least privilege: the account that serves requests cannot change the schema or the audit log (FR-AUD-006). | U |
| D18 | WEBSITE sessions are rows of the central table `sessions`. Only a SHA-256 hash of the session id is stored. | Server-side sessions can be deleted at once on logout and deactivation (FR-IDN-014). A copy of the database does not yield usable session ids. Rules: [security.md](security.md#website-sessions). | U (table name: B) |
| D20 | Every migration step runs in a transaction. A DML step and its `schema_version` update run in one transaction and commit together or not at all. A DDL step is one atomic DDL statement [S62], followed by its `schema_version` update in a transaction. | Protects the data against unforeseen failures: a failure leaves the database at the last completed step, never inside a half-applied step ([Schema versioning](#schema-versioning)). | U (2026-11-24) |
| D21 | Migration history: the full migration catalogue is embedded in every binary and is append-only; each database also records every applied migration in a `schema_migrations` table. | Any binary can bring any older database to its own version, and each database keeps the evidence of what was applied, when and by which application version. | U (2026-11-24) |
| D22 | A failed migration stops the startup: the process logs a structured, explicit error ([operations.md](operations.md#migration-log)) and exits non-zero without accepting requests. Databases already migrated stay migrated; the next start resumes at the failed step. | The server never runs with mixed schema versions. | U (2026-11-24) |
| D23 | The binary declares explicitly the schema version it expects, one constant per catalogue: `CENTRAL_SCHEMA_VERSION` and `PROJECT_SCHEMA_VERSION`. From it and the version found in a database, the application computes the pending migrations (`found + 1 ..= expected`) and their order (ascending number). | The expected version is a stated fact of each release, not a value inferred at runtime. | U (2026-11-24) |
| D24 | The schema check runs at startup, exactly once per process, before the listener starts. No schema check or migration runs afterwards (requests, periodic tasks and `/ready` never re-check). If the schema cannot be evolved to the expected version, or any error occurs while evolving it, the startup fails with an explicit, detailed log (D22). | One controlled point of change; a running server never alters its own schema. | U (2026-11-24) |
| D25 | Backups are the operator's responsibility, not the application's. Every migration assumes the operator took a backup beforehand; the application neither takes nor verifies one. | User's decision; the application has no access to the database host's files ([operations.md](operations.md#backup-and-restore)). | U (2026-11-24) |
| D19 | The migration account issues the runtime account's table-level grants (account named as in [Privileges](#privileges)) as migration steps, in `planner` (including the initial schema) and in every project database. | Table privileges other than `CREATE` can be granted only on existing tables [S13]; the account that creates a table is the one able to grant on it at that moment. One account owns every schema change. | U |
| D26 | Initial setup of an empty central database runs the catalogue migrations. The migrator first bootstraps the database: `CREATE TABLE IF NOT EXISTS` for `schema_version` and `schema_migrations`, then the row `id = 1, version = 0, step = 0` in `schema_version` if absent. It then runs migrations 1 … expected step by step, like any migration, recording one `kind = 'migration'` row with its checksum per migration. `kind = 'baseline'` rows are written only by project provisioning ([Project creation](#project-creation)). A database whose only tables are `schema_version` and/or `schema_migrations`, with no `schema_version` row, is a bootstrap in progress: the migrator completes the bootstrap, idempotently, and continues with migration 1. Any other state without a `schema_version` row is unknown and refused (D22). | One code path builds and evolves the central schema, and every central history row is checksum-compared. A crash during the bootstrap is resumed like a crash in any step. | U (2026-11-30) |
| D29 | Tokens are stored without grants: one `tokens` row per token of either kind, holding the hash of its current access credential (or setup token) and its lifetimes; `refresh_credentials` holds every refresh credential of a `login` token, current and replaced; `auth_codes` holds the login codes. `token_grants` is dropped by central migration 2. | FR-AUTH-008 (no grants), FR-AUTH-037, FR-AUTH-039, FR-AUTH-052, FR-AUTH-053, FR-AUTH-062; [security.md](security.md#credentials). A replaced refresh credential must stay recognisable to detect its reuse (FR-AUTH-053), so refresh credentials are rows, not a column of `tokens`. [Migration 2](#central-migration-2-cli_login). | U (no grants, kinds: 2026-12-04); P (tables) |
| D30 | `work_items.starteddt`, `work_items.closeddt` and `audit_log.createddt` (central and project) are `DATETIME(3)`, holding UTC with milliseconds; every other date-time stays `DATETIME`. | FR-PLT-009, FR-WI-026, FR-AUD-020 name exactly these fields. `DATETIME` takes 0–6 fractional digits [S9]; precision 3 adds 2 bytes per value [S73]; precision 6 would store digits no requirement uses. sqlx 0.9.1 sends and reads the microseconds of a `PrimitiveDateTime` in the binary protocol [S156], so a millisecond value round-trips. | P (rmp #206) |
| D31 | An audit entry's `changes` ([web-api.md](web-api.md#audit-entries)) is a column of `audit_log`, `changes MEDIUMTEXT NULL`, holding the JSON array, with `CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))`. NULL for `create` and `delete` entries. Rejected: a child table of one row per change; the `JSON` type. | The changes are written with their entry and read only with it: no requirement selects or filters by field, so one row avoids a join or a second query on every audit page. The column inherits `audit_log`'s privileges (SELECT, INSERT only, FR-AUD-006) with no new grant; a child table would need its own grants and append-only protection, and would add one table per database: 501 tables at NFR-PERF-001, raising the [table caches](#required-server-settings). FR-AUD-007 keeps one structure in both logs. `JSON` is an alias for `LONGTEXT COLLATE utf8mb4_bin` whose automatic `JSON_VALID` CHECK has no documented name [S153]; an explicitly named CHECK on `MEDIUMTEXT` fits the constraint catalogue and CG9 ([architecture.md](architecture.md#code-generation)), and `MEDIUMTEXT` is already mapped by CG6. 16,777,215 bytes (D7) exceed the largest array the fields of FR-AUD-018 can produce (sets of at most 10,000 Work Item ids or 65,535 tag ids, twice). `JSON_VALID` in a CHECK is the documented pattern [S153]. | P (rmp #206) |
| D32 | A Work Item's `assignee` (FR-WI-027) is the column `work_items.assignee_id MEDIUMINT UNSIGNED NULL`, NULL = no assignee, a logical reference to `planner`.`users`.`id` (D10), with `ix_work_items_assignee (assignee_id)`. No CHECK. Eligibility (FR-WI-030) is checked by the business layer at each assignment ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)), never re-checked: role loss and deactivation leave the value (FR-WI-033, FR-ACC-026, FR-IDN-033). Rejected: a separate assignment table (at most one assignee, FR-WI-027); a cross-database FK (D10). | `MEDIUMINT UNSIGNED` is the type of `users.id` (D2). The index serves the assignee filter, named user and no assignee (FR-VIEW-034, FR-KBN-032), and the distinct assignees of the WEBSITE filter ([web-api.md](web-api.md#index-coverage)). | P, rmp #217 |
| D27 | A migration's checksum is the SHA-256 of the template text of its steps, before configured values are substituted. A configured value appears in the template as a placeholder, e.g. `'{runtime_user}'@'{runtime_host}'` for the runtime account in GRANT and REVOKE steps. | The checksum is identical on every installation, and changing a configured value, such as the runtime account name or host, is not a `checksum_mismatch`. | U (2026-11-30) |

### Required server settings

| Setting | Value | Reason |
|---------|-------|--------|
| `sql_mode` | Must include `STRICT_TRANS_TABLES`. This is the default [S11]. | Invalid ENUM values and over-long strings become errors, not silent coercion or truncation [S19, S10]. |
| `time_zone` (session) | `'+00:00'` on every connection. The default is `SYSTEM` [S11]. | D6. |
| `max_allowed_packet` | ≥ 64 MiB on the server. Default 16 MiB, range 1 KiB – 1 GiB [S11]. | One MEDIUMTEXT value can reach 16 MiB − 1 byte (D7). Text-protocol escaping can double it, and the statement adds overhead. 16 MiB cannot carry one maximal value. |
| `innodb_snapshot_isolation` | Default `ON` since 11.6.2 [S14]. Kept. | The application retries on error 1020 ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol)). |
| `innodb_lock_wait_timeout` (session) | `5` seconds, set by the server on every connection. Global default 50; Global and Session scope, dynamic [S14]. | A request waits at most 5 s for a row lock; error 1205 is then retried under L4 ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol)). 50 s would hold a request far beyond NFR-PERF-003. (U) |
| `max_connections` | ≥ runtime pool maximum + 3. Default 151 [S11]. | The pool ([architecture.md](architecture.md#database-access)), the instance guard connection, and one migration and one provisioning connection. The default covers the default pool of 32. |
| `table_definition_cache`, `table_open_cache` | Each ≥ the number of tables on the instance (14 per project + 10 central, counting `schema_version` and `schema_migrations` in each database). Defaults 400 and 2,000 [S11]. (B) | NFR-PERF-001 requires ≥ 500 projects, that is ≥ 7,010 tables. Below that, table metadata is evicted and reloaded under normal traffic, against NFR-PERF-003. The performance test confirms the values ([testing.md](testing.md#performance-test)). |
| `innodb_buffer_pool_size` | `4G` (4 GiB). Default 128 MiB; Global, dynamic [S14]. (U, 2026-12-08) | At the NFR-PERF-001/NFR-PERF-005 volume (500 projects, 47.8 GB of data) on the development Raspberry Pi 5, the default pool gave 89.3 % buffer-pool hits and ~1 s stalls on disk reads that dropped iterations; with 4 GiB, 99.1 % hits and every threshold of the [performance test](testing.md#performance-test) passed (diagnostic run D3, [full-volume run](../benchmarks/performance.md#full-volume-run-on-the-raspberry-pi-5-2026-12-08)). 4 GiB is the value verified at full volume. |

## Central database `planner`

```sql
CREATE DATABASE planner CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin;

CREATE TABLE schema_version (
  id        TINYINT UNSIGNED  NOT NULL PRIMARY KEY,
  version   SMALLINT UNSIGNED NOT NULL,            -- last migration fully applied
  step      SMALLINT UNSIGNED NOT NULL DEFAULT 0,  -- steps of migration version + 1 applied
  applieddt DATETIME          NOT NULL,            -- UTC, last change to this row
  CONSTRAINT ck_schema_version_single CHECK (id = 1)
) ENGINE=InnoDB;

CREATE TABLE schema_migrations (
  version     SMALLINT UNSIGNED NOT NULL PRIMARY KEY,   -- migration number
  name        VARCHAR(100)      NOT NULL,               -- catalogue name, e.g. 'add_board_limits'
  app_version VARCHAR(32)       NOT NULL,               -- release that introduced it (SemVer)
  checksum    CHAR(64)          NOT NULL,               -- SHA-256 hex of the steps' template text (D27)
  kind        ENUM('migration','baseline') NOT NULL,    -- baseline: schema built at this version by provisioning (D26)
  status      ENUM('running','applied','failed') NOT NULL,
  attempts    SMALLINT UNSIGNED NOT NULL DEFAULT 1,
  startdt     DATETIME          NOT NULL,               -- UTC, start of the last attempt
  finishdt    DATETIME          NULL,                   -- UTC, when status became applied
  last_error  TEXT              NULL                    -- summary of the last failure
) ENGINE=InnoDB;

CREATE TABLE users (
  id       MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  idp_subject    VARCHAR(255) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  name           VARCHAR(64) NULL,
  email          VARCHAR(64) NULL,
  displayname    VARCHAR(200) NULL,
  photo_key      BINARY(16) NULL,
  is_admin       TINYINT UNSIGNED NOT NULL DEFAULT 0,
  is_deactivated TINYINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_users_idp_subject (idp_subject),
  CONSTRAINT ck_users_idp_subject
    CHECK (idp_subject <> '' AND idp_subject NOT REGEXP '(?-i)[^ -~]|^ | $'),
  CONSTRAINT ck_users_displayname    CHECK (displayname IS NULL OR displayname <> ''),
  CONSTRAINT ck_users_is_admin       CHECK (is_admin IN (0,1)),
  CONSTRAINT ck_users_is_deactivated CHECK (is_deactivated IN (0,1))
) ENGINE=InnoDB;

CREATE TABLE projects (
  id    SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name  VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  state ENUM('provisioning','active','deleting') NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_projects_name (name),
  CONSTRAINT ck_projects_name CHECK (name REGEXP '(?-i)(?s)^[a-z][a-z0-9_]{0,49}(?!.)')
) ENGINE=InnoDB;

CREATE TABLE project_roles (
  id   MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  project_id SMALLINT UNSIGNED NOT NULL,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  role       ENUM('owner','member','viewer') NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_project_roles (project_id, user_id),
  KEY ix_project_roles_user (user_id),
  CONSTRAINT fk_project_roles_project FOREIGN KEY (project_id) REFERENCES projects (id) ON DELETE CASCADE,
  CONSTRAINT fk_project_roles_user    FOREIGN KEY (user_id)    REFERENCES users (id)    ON DELETE RESTRICT
) ENGINE=InnoDB;

CREATE TABLE tokens (
  id    MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  user_id MEDIUMINT UNSIGNED NOT NULL,
  kind        ENUM('login','setup-token') NOT NULL,
  access_hash BINARY(32) NOT NULL,
  access_expiresdt DATETIME NOT NULL,
  deviceid    CHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  issueddt    DATETIME    NOT NULL,
  refresheddt DATETIME    NOT NULL,
  expiresdt   DATETIME    NOT NULL,
  revoked     TINYINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_tokens_access_hash (access_hash),
  KEY ix_tokens_user (user_id),
  CONSTRAINT fk_tokens_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT,
  CONSTRAINT ck_tokens_deviceid CHECK (deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_tokens_expiry   CHECK (expiresdt > issueddt),
  CONSTRAINT ck_tokens_revoked  CHECK (revoked IN (0,1)),
  CONSTRAINT ck_tokens_refreshed CHECK (refresheddt >= issueddt)
) ENGINE=InnoDB;

CREATE TABLE refresh_credentials (
  id          INT UNSIGNED       NOT NULL AUTO_INCREMENT,
  token_id    MEDIUMINT UNSIGNED NOT NULL,
  secret_hash BINARY(32)         NOT NULL,
  issueddt    DATETIME           NOT NULL,
  replaced    TINYINT UNSIGNED   NOT NULL DEFAULT 0,
  PRIMARY KEY (id),
  UNIQUE KEY uq_refresh_credentials_hash (secret_hash),
  KEY ix_refresh_credentials_token (token_id),
  CONSTRAINT fk_refresh_credentials_token FOREIGN KEY (token_id) REFERENCES tokens (id) ON DELETE RESTRICT,
  CONSTRAINT ck_refresh_credentials_replaced CHECK (replaced IN (0,1))
) ENGINE=InnoDB;

CREATE TABLE auth_codes (
  code_hash      BINARY(32)         NOT NULL,
  user_id        MEDIUMINT UNSIGNED NOT NULL,
  kind           ENUM('login','setup-token') NOT NULL,
  deviceid       CHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  code_challenge CHAR(43) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  redirect_port  SMALLINT UNSIGNED  NULL,               -- NULL: pasted-code redirect URI
  createddt      DATETIME           NOT NULL,
  expiresdt      DATETIME           NOT NULL,
  used           TINYINT UNSIGNED   NOT NULL DEFAULT 0,
  token_id       MEDIUMINT UNSIGNED NULL,               -- the token the first use created
  PRIMARY KEY (code_hash),
  KEY ix_auth_codes_user (user_id),
  KEY ix_auth_codes_token (token_id),
  KEY ix_auth_codes_expires (expiresdt),
  CONSTRAINT fk_auth_codes_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT,
  CONSTRAINT fk_auth_codes_token FOREIGN KEY (token_id) REFERENCES tokens (id) ON DELETE RESTRICT,
  CONSTRAINT ck_auth_codes_deviceid  CHECK (deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_auth_codes_challenge CHECK (code_challenge REGEXP '(?-i)(?s)^[A-Za-z0-9_-]{43}(?!.)'),
  CONSTRAINT ck_auth_codes_port      CHECK (redirect_port IS NULL OR redirect_port > 0),
  CONSTRAINT ck_auth_codes_expiry    CHECK (expiresdt > createddt),
  CONSTRAINT ck_auth_codes_used      CHECK (used IN (0,1)),
  CONSTRAINT ck_auth_codes_token     CHECK ((used = 0 AND token_id IS NULL) OR (used = 1 AND token_id IS NOT NULL))
) ENGINE=InnoDB;

CREATE TABLE sessions (
  id_hash    BINARY(32)         NOT NULL,
  user_id    MEDIUMINT UNSIGNED NOT NULL,
  csrf_token BINARY(32)         NOT NULL,
  createddt  DATETIME           NOT NULL,
  lastseendt DATETIME           NOT NULL,
  PRIMARY KEY (id_hash),
  KEY ix_sessions_user (user_id),
  KEY ix_sessions_lastseen (lastseendt),
  KEY ix_sessions_created (createddt),
  CONSTRAINT fk_sessions_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE RESTRICT,
  CONSTRAINT ck_sessions_seen CHECK (lastseendt >= createddt)
) ENGINE=InnoDB;

CREATE TABLE audit_log (
  id  MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  createddt DATETIME(3) NOT NULL,                       -- D30
  user_id MEDIUMINT UNSIGNED NOT NULL,
  deviceid  VARCHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  action    ENUM('create','modify','delete') NOT NULL,
  entity    ENUM('project','user','role','token') NOT NULL,
  entityid MEDIUMINT UNSIGNED NOT NULL,
  changes   MEDIUMTEXT NULL,                            -- D31
  PRIMARY KEY (id),
  KEY ix_audit_log_entity (entity, entityid),
  KEY ix_audit_log_createddt (createddt),
  CONSTRAINT ck_audit_log_deviceid
    CHECK (deviceid = 'GUI' OR deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))
) ENGINE=InnoDB;
```

Column notes (central):

| Column | Note |
|--------|------|
| `users.id` | The user `id` of FR-IDN-025, used for every external reference to a user (FR-IDN-026). |
| `users.idp_subject` | The IdP user id (FR-IDN-003, BR-IDN-001): the OIDC `sub`, unique within its issuer [S21]; 1–255 characters in 0x20–0x7E with no space at either end ([domain-model.md](domain-model.md#decisions) DM1). `ck_users_idp_subject` repeats DM1 (empty value; a character outside the range; a space at either end), as for the other machine identifiers; the data layer mirrors it (LA19). The length limit is `VARCHAR(255)`. There is one IdP (FR-IDN-001), so the issuer is server configuration, not a per-row column: storing it would repeat the same value in every row. FR-ACC-012's configuration value is a `sub` of that issuer. It is internal and never returned by project-level operations, user search or token reads (FR-IDN-027). Supporting several IdPs later would need an issuer column and a migration. |
| `users.name`, `email` | `VARCHAR(64)`, the FR-IDN-022 maximum. At profile creation the application truncates an IdP value to its first 64 code points and keeps an absent value NULL (FR-IDN-023). It applies no other validation, so there is no `<> ''` CHECK. FR-IDN-022 is applied by the application on planner edits. |
| `users.photo_key` | Key of the photo file (decision U): a random 128-bit value generated by planner on each upload, `BINARY(16)`. The file is named from it, and a new upload changes the key ([architecture.md](architecture.md#user-photo-storage)). |
| `users.is_admin` | Administrator status survives deactivation (FR-IDN-019). |
| `tokens` | One row per token, of kind `login` or `setup-token` (FR-AUTH-062), created by a code exchange ([security.md](security.md#code-exchange)). Rows are never deleted: audit entries name them by id. |
| `tokens.access_hash` | SHA-256 of the current access credential (`plnr_at_…`) or of the setup token (`plnr_st_…`) ([security.md](security.md#credentials)); a refresh replaces it. A secret of 256 bits makes an unsalted, fast, indexed digest sufficient for lookup (decision B). |
| `tokens.access_expiresdt` | Issue of the current access credential + 8 h (FR-AUTH-002); for a setup token, equal to `expiresdt`. |
| `tokens.refresheddt`, `expiresdt` | `login`: `refresheddt` = creation or last successful refresh (FR-AUTH-049), `expiresdt` = `refresheddt` + 30 days (FR-AUTH-026). `setup-token`: `refresheddt` = `issueddt`, never changed; `expiresdt` = `issueddt` + 365 days (FR-AUTH-059; U, 2026-12-04). The token list shows no last use for a setup token (U, 2026-12-04), so its `refresheddt` is never displayed. |
| `tokens.deviceid` | `login`: the CLI's `DEVICE-ID`. `setup-token`: the `DEVICE-ID` generated for that token alone (U, 2026-12-04). |
| `tokens.revoked` | Set by every revocation of [security.md](security.md#revocation). Expiry is computed against `access_expiresdt` and `expiresdt`, never stored. |
| `refresh_credentials` | One row per refresh credential of a `login` token. `secret_hash`: SHA-256 of `plnr_rt_…`. The current one is the token's row with `replaced = 0`; its expiry is `issueddt` + 30 days = `tokens.expiresdt`. A refresh sets `replaced = 1` and inserts the next row ([security.md](security.md#refresh)). The hourly task deletes replaced rows 30 days after their `issueddt` (FR-AUTH-070). |
| `auth_codes` | One row per login code ([security.md](security.md#consent)). `code_hash`: SHA-256 of `plnr_ac_…`. `redirect_port` is the loopback port of `http://127.0.0.1:<port>/callback`; NULL means `PLANNER_PUBLIC_URL` + `/oauth/code`; the exchange rebuilds the URI from it and compares strings. `expiresdt` = `createddt` + 10 min (FR-AUTH-052). `used` makes the code single-use; `token_id`, set by the first use in the same transaction, names the token a second use revokes ([security.md](security.md#code-exchange); FR-AUTH-071). The hourly task deletes rows whose `expiresdt` has passed ([architecture.md](architecture.md#periodic-tasks)). |
| `sessions` | One row per WEBSITE session (D18). `id_hash` is the SHA-256 of the cookie value, a 256-bit random secret, so an unsalted indexed digest suffices, as for `tokens.access_hash`. `csrf_token` is the per-session synchronizer token; it is stored in clear because it is embedded in served pages and is useless without the session cookie. `createddt` and `lastseendt` are UTC (NFR-DATA-001) and drive the absolute and idle timeouts. Sessions are not audited: FR-AUD-007 does not list them. `ix_sessions_lastseen` and `ix_sessions_created` serve the hourly purge, which runs one `DELETE` per timeout so that each uses its index ([security.md](security.md#website-sessions)). Rules: [security.md](security.md#website-sessions). |
| `audit_log` | Same structure as the project table (FR-AUD-007), so `user_id` has no FK. Consequence entries (FR-AUD-014) use this mapping, a technical choice (B): removed role → `delete` `role`; revoked token → `modify` `token`. Token entries are exactly those of FR-AUD-016: creation → `create` `token`, each revocation → `modify` `token`, with `deviceid` = the token's `DEVICE-ID` and `user_id` = the acting user ([security.md](security.md#revocation)); refreshes write nothing. Administrator status changes and (de)activation are `modify` `user`. Role changes are `create`/`modify`/`delete` `role` with `entityid` = `project_roles.id`. Profile creation at first login (FR-IDN-017) is `create` `user`, attributed to that user. `createddt` and `changes`: as the project table. |

## Project database `planner_<project>`

Tables are created in this order: referenced tables first.

```sql
CREATE DATABASE planner_<project> CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin;

CREATE TABLE schema_version (       -- identical to the central table
  id        TINYINT UNSIGNED  NOT NULL PRIMARY KEY,
  version   SMALLINT UNSIGNED NOT NULL,
  step      SMALLINT UNSIGNED NOT NULL DEFAULT 0,
  applieddt DATETIME          NOT NULL,
  CONSTRAINT ck_schema_version_single CHECK (id = 1)
) ENGINE=InnoDB;

-- schema_migrations: identical to the central table

CREATE TABLE project_settings (
  id          TINYINT UNSIGNED NOT NULL PRIMARY KEY,
  description MEDIUMTEXT NULL,
  CONSTRAINT ck_project_settings_single CHECK (id = 1),
  CONSTRAINT ck_project_settings_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB;

CREATE TABLE sprints (
  id            SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name          VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  goal          MEDIUMTEXT NULL,
  startdt       DATE NOT NULL,
  enddt         DATE NOT NULL,
  state         ENUM('planned','active','closed') NOT NULL DEFAULT 'planned',
  active_marker TINYINT UNSIGNED AS (IF(state = 'active', 1, NULL)) PERSISTENT,
  PRIMARY KEY (id),
  UNIQUE KEY uq_sprints_name (name),
  UNIQUE KEY uq_sprints_one_active (active_marker),
  CONSTRAINT ck_sprints_name  CHECK (name <> ''),
  CONSTRAINT ck_sprints_goal  CHECK (goal IS NULL OR goal <> ''),
  CONSTRAINT ck_sprints_dates CHECK (enddt >= startdt)
) ENGINE=InnoDB;

CREATE TABLE releases (
  id          SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name        VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  description MEDIUMTEXT NULL,
  plandt      DATE NULL,
  releaseddt  DATE NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_releases_name (name),
  CONSTRAINT ck_releases_name CHECK (name <> ''),
  CONSTRAINT ck_releases_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB;

CREATE TABLE work_items (
  id    MEDIUMINT UNSIGNED NOT NULL AUTO_INCREMENT,
  kind        ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue') NOT NULL,
  title       VARCHAR(200) NOT NULL,
  description MEDIUMTEXT NOT NULL,
  parent_id MEDIUMINT UNSIGNED NULL,
  parent_kind ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue') NULL,
  planstart   DATE NULL,
  planend     DATE NULL,
  starteddt   DATETIME(3) NULL,                      -- D30
  closeddt    DATETIME(3) NULL,                      -- D30
  sprint_id   SMALLINT UNSIGNED NULL,
  release_id  SMALLINT UNSIGNED NULL,
  assignee_id MEDIUMINT UNSIGNED NULL,               -- D32
  PRIMARY KEY (id),
  UNIQUE KEY uq_work_items_id_kind (id, kind),
  KEY ix_work_items_parent  (parent_id, parent_kind, closeddt),
  KEY ix_work_items_sprint  (sprint_id, closeddt),
  KEY ix_work_items_release (release_id, closeddt),
  KEY ix_work_items_assignee (assignee_id),
  CONSTRAINT fk_work_items_parent FOREIGN KEY (parent_id, parent_kind)
    REFERENCES work_items (id, kind) ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT fk_work_items_sprint  FOREIGN KEY (sprint_id)  REFERENCES sprints (id)
    ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT fk_work_items_release FOREIGN KEY (release_id) REFERENCES releases (id)
    ON DELETE RESTRICT ON UPDATE RESTRICT,
  CONSTRAINT ck_work_items_title       CHECK (title <> ''),
  CONSTRAINT ck_work_items_description CHECK (description <> ''),
  CONSTRAINT ck_work_items_parent_pair
    CHECK ((parent_id IS NULL) = (parent_kind IS NULL)),
  CONSTRAINT ck_work_items_hierarchy CHECK (            -- BR-WI-014 / BR-WI-016
       parent_kind IS NULL
    OR (kind = 'feature'   AND parent_kind = 'epic')
    OR (kind = 'userstory' AND parent_kind = 'feature')
    OR (kind = 'task'      AND parent_kind IN ('userstory','defect','refactoring','spike'))),
  CONSTRAINT ck_work_items_sprint_kind  CHECK (sprint_id  IS NULL OR kind NOT IN ('epic','feature')),
  CONSTRAINT ck_work_items_release_kind CHECK (release_id IS NULL OR kind <> 'issue')
) ENGINE=InnoDB;

CREATE TABLE blockings (
  blocker_id MEDIUMINT UNSIGNED NOT NULL,
  blocker_kind ENUM('epic','feature','userstory','task','defect','refactoring','spike','issue')
               NOT NULL DEFAULT 'issue',
  blocked_id MEDIUMINT UNSIGNED NOT NULL,
  PRIMARY KEY (blocker_id, blocked_id),
  KEY ix_blockings_blocker (blocker_id, blocker_kind),
  KEY ix_blockings_blocked (blocked_id),
  CONSTRAINT fk_blockings_blocker FOREIGN KEY (blocker_id, blocker_kind)
    REFERENCES work_items (id, kind) ON DELETE CASCADE ON UPDATE RESTRICT,
  CONSTRAINT fk_blockings_blocked FOREIGN KEY (blocked_id)
    REFERENCES work_items (id) ON DELETE CASCADE ON UPDATE RESTRICT,
  CONSTRAINT ck_blockings_blocker_is_issue CHECK (blocker_kind = 'issue'),
  CONSTRAINT ck_blockings_not_self         CHECK (blocker_id <> blocked_id)
) ENGINE=InnoDB;

CREATE TABLE tags (
  id     SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name        VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  value       VARCHAR(50) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL DEFAULT '',
  color       MEDIUMINT UNSIGNED NULL,
  description MEDIUMTEXT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_tags_name_value (name, value),
  CONSTRAINT ck_tags_name  CHECK (name REGEXP '(?-i)(?s)^[a-z0-9_-]{1,50}(?!.)'),
  CONSTRAINT ck_tags_value CHECK (value = '' OR value REGEXP '(?-i)(?s)^[a-z0-9_-]{1,50}(?!.)'),
  CONSTRAINT ck_tags_description CHECK (description IS NULL OR description <> '')
) ENGINE=InnoDB;

CREATE TABLE work_item_tags (
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  tag_id  SMALLINT UNSIGNED NOT NULL,
  PRIMARY KEY (work_item_id, tag_id),
  KEY ix_work_item_tags_tag (tag_id),
  CONSTRAINT fk_work_item_tags_wi  FOREIGN KEY (work_item_id) REFERENCES work_items (id) ON DELETE CASCADE,
  CONSTRAINT fk_work_item_tags_tag FOREIGN KEY (tag_id)       REFERENCES tags (id)       ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE comments (
  id           INT UNSIGNED NOT NULL AUTO_INCREMENT,
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  kind         ENUM('HYPOTHESIS','TEST','FINDING','DECISION','PROGRESS','UPDATE','NOTE','QUESTION',
                    'FOLLOW-UP','BLOCKER','HANDOFF','ASSUMPTION','RISK','REVIEW','DEBT') NOT NULL,
  text         MEDIUMTEXT NOT NULL,
  author_id MEDIUMINT UNSIGNED NOT NULL,
  createddt    DATETIME    NOT NULL,
  editeddt     DATETIME    NULL,
  PRIMARY KEY (id),
  KEY ix_comments_work_item (work_item_id),
  CONSTRAINT fk_comments_work_item FOREIGN KEY (work_item_id) REFERENCES work_items (id) ON DELETE CASCADE,
  CONSTRAINT ck_comments_text CHECK (text <> '')
) ENGINE=InnoDB;

CREATE TABLE boards (
  id   SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  name VARCHAR(200) COLLATE utf8mb4_uca1400_nopad_ai_ci NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uq_boards_name (name),
  CONSTRAINT ck_boards_name CHECK (name <> '')
) ENGINE=InnoDB;

CREATE TABLE board_columns (
  id         SMALLINT UNSIGNED NOT NULL AUTO_INCREMENT,
  board_id   SMALLINT UNSIGNED NOT NULL,
  kind       ENUM('open','tag','closed') NOT NULL,
  tag_id SMALLINT UNSIGNED NULL,
  position    TINYINT UNSIGNED NULL,
  fixed_kind TINYINT UNSIGNED AS (IF(kind <> 'tag', kind + 0, NULL)) PERSISTENT,
  PRIMARY KEY (id),
  UNIQUE KEY uq_board_columns_tag   (board_id, tag_id),
  UNIQUE KEY uq_board_columns_fixed (board_id, fixed_kind),
  KEY ix_board_columns_tag (tag_id),
  CONSTRAINT fk_board_columns_board FOREIGN KEY (board_id) REFERENCES boards (id) ON DELETE CASCADE,
  CONSTRAINT fk_board_columns_tag   FOREIGN KEY (tag_id)   REFERENCES tags (id)   ON DELETE CASCADE,
  CONSTRAINT ck_board_columns_tag      CHECK ((kind = 'tag') = (tag_id IS NOT NULL)),
  CONSTRAINT ck_board_columns_position CHECK ((kind = 'tag') = (position IS NOT NULL))
) ENGINE=InnoDB;

CREATE TABLE board_cards (
  column_id    SMALLINT UNSIGNED NOT NULL,
  work_item_id MEDIUMINT UNSIGNED NOT NULL,
  position     INT UNSIGNED NOT NULL,
  PRIMARY KEY (column_id, work_item_id),
  KEY ix_board_cards_order (column_id, position),
  KEY ix_board_cards_work_item (work_item_id),
  CONSTRAINT fk_board_cards_column    FOREIGN KEY (column_id)    REFERENCES board_columns (id) ON DELETE CASCADE,
  CONSTRAINT fk_board_cards_work_item FOREIGN KEY (work_item_id) REFERENCES work_items (id)    ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE audit_log (
  id        INT UNSIGNED NOT NULL AUTO_INCREMENT,
  createddt DATETIME(3) NOT NULL,                       -- D30
  user_id MEDIUMINT UNSIGNED NOT NULL,
  deviceid  VARCHAR(24) CHARACTER SET ascii COLLATE ascii_nopad_bin NOT NULL,
  action    ENUM('create','modify','delete') NOT NULL,
  entity    ENUM('workitem','comment','tag','board','sprint','release','project') NOT NULL,
  entityid  INT UNSIGNED NOT NULL,
  changes   MEDIUMTEXT NULL,                            -- D31
  PRIMARY KEY (id),
  KEY ix_audit_log_entity (entity, entityid),
  KEY ix_audit_log_createddt (createddt),
  CONSTRAINT ck_audit_log_deviceid
    CHECK (deviceid = 'GUI' OR deviceid REGEXP '(?-i)(?s)^[A-Za-z0-9]{24}(?!.)'),
  CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))
) ENGINE=InnoDB;
```

Column notes (project):

| Element | Note |
|---------|------|
| `work_items` parent FK | `(parent_id, parent_kind)` references `(id, kind)` through `uq_work_items_id_kind`. A referenced key must be an index or an index prefix [S5]. `parent_kind` therefore always equals the parent's real `kind`, and `ck_work_items_hierarchy` enforces BR-WI-014 and BR-WI-016 declaratively. Every allowed pair links distinct kinds of strictly decreasing rank, so no cycle or self-parent is possible (BR-WI-015). `ck_work_items_parent_pair` is required because a multi-column FK with any NULL column is not checked [S5]. `ON UPDATE RESTRICT` also blocks a `kind` change while children exist. FR-WI-010 itself is enforced by the application. |
| `work_items` parent `ON DELETE RESTRICT` | Not `SET NULL`. MariaDB 11.8 rejects (error 1901) any CHECK that references a column of an FK declared `ON UPDATE CASCADE/SET NULL/SET DEFAULT` or `ON DELETE SET NULL/SET DEFAULT`. `ON DELETE CASCADE` with `ON UPDATE RESTRICT` is accepted [S4]. The application clears the children's `parent` in the deleting transaction (FR-WI-021). `RESTRICT` makes omitting that step fail rather than corrupt ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#work-item-deletion)). The rule is in the source code, not in the documentation. Reproduced on 11.8.9: "Function or expression '…' cannot be used in the CHECK clause" [S22]. InnoDB cascades do not validate CHECK (MDEV-30674, closed as duplicate of MDEV-22880, which is open) [S4]. |
| `work_items.sprint_id`, `release_id` | `RESTRICT` is the safety net of FR-SPR-021 and FR-REL-016, behind the service's locking read of the assigned Work Items, which these indexes serve ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)). The `closeddt` suffix in the indexes serves the "open assigned Work Item" checks (FR-SPR-009, FR-REL-005). `ix_work_items_parent` serves the FK and BR-CLS-001. |
| `blockings` | The CHECKs on FK columns are allowed because the FKs use `ON DELETE CASCADE` only [S4]. The cascade removes links on deletion (FR-WI-021). Cycle prevention (FR-WI-023) is in the application. |
| `tags.value` | `''` encodes "absent" (simple tag). A UNIQUE index admits multiple NULLs [S18], so a NULL value would let two simple `frontend` tags coexist (BR-TAG-002). `''` is free as a sentinel because FR-TAG-014 forbids an empty value. |
| `tags.color` | The 24-bit RGB value as `MEDIUMINT UNSIGNED` (3 bytes, range 0–16,777,215 = exactly `#000000`–`#FFFFFF`), so no CHECK is needed and values that differ only in letter case are the same number (FR-TAG-013, FR-TAG-015). The API parses `#RRGGBB` and returns it in uppercase. An out-of-range value is rejected (error 1264) [S22]. |
| `comments.author_id` | Logical reference (D10). Set once by the application (FR-CMT-011). |
| `sprints.active_marker` | It is `1` only for the active Sprint and NULL otherwise. With the UNIQUE index this allows at most one active Sprint (BR-SPR-001, FR-SPR-008), because NULLs do not collide [S18]. Indexes on PERSISTENT generated columns are supported [S16]. `IF()` in a PERSISTENT generated column loads, and a second active Sprint is rejected with error 1062 [S22]. |
| `board_columns.fixed_kind` | The ENUM index of `kind` (`kind + 0`: 1 = `open`, 3 = `closed`) for the fixed columns, NULL for tag columns; 1 byte. With `uq_board_columns_fixed`, a board has at most one `open` column and one `closed` column (FR-KBN-002). The application creates both with the board, and no path deletes them. Tag columns are ordered by `position` (FR-KBN-023). `open` is always first and `closed` always last, by definition. `uq_board_columns_tag` enforces FR-KBN-020. The tag FK cascade enforces FR-KBN-017 and FR-TAG-010. |
| `board_cards` | Persisted manual card order (FR-KBN-015). `position` is not unique: InnoDB checks uniqueness per row, which would make swaps fail. Ties are ordered by `work_item_id`. Maintenance: [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance). |
| `board_cards.position` growth | An entering card takes `MAX(position) + 1`. Positions are never compacted, except that a manual reorder renumbers its column `1…n` in the column's order, every card not named keeping its place in that order (FR-KBN-025; U, 2026-12-02), and a move that names a position renumbers its target column `1…n` (FR-KBN-026, [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)). A column's maximum therefore grows by at most 1 per card entry since its last renumbering. `INT UNSIGNED` (max 4,294,967,295) allows over 429,000 entries per Work Item into one column at the NFR-PERF-005 volume of 10,000 Work Items, without any reorder. If the bound were reached, the business layer refuses the operation with `KBN_POSITION_EXHAUSTED` before writing ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)); behind it, the data layer's range check and strict mode (error 1264) [S11, S22, S26] keep any out-of-range value from being written, so no position is corrupted. A manual reorder of the column, or a move into it that names a position, restores the headroom. |
| `project_settings` | One row (`id = 1`) holding the project `desc` (FR-PRJ-004, FR-PRJ-010; decision U). Its edits are audited as `modify` `project`, with `entityid` = central `projects.id` (FR-AUD-015). |
| `audit_log` | Append-only (FR-AUD-006, BR-AUD-001): see [Privileges](#privileges). `'GUI'` cannot match the 24-character pattern, so the two `deviceid` forms are disjoint (FR-AUTH-016, FR-AUTH-023). Card reorder is `modify` `board`. Tag (un)assignment and blocking-link changes are `modify` `workitem` for each Work Item affected (FR-AUD-014). `createddt` holds milliseconds (D30). `changes` (D31): the JSON array of [web-api.md](web-api.md#audit-entries), written by the data layer from the domain `AuditChange` values ([domain-model.md](domain-model.md#auditentry)) in the same `INSERT` as its entry; NULL for `create` and `delete`, and for the `modify` entries written before the migration, which keep it (U, 2026-12-07, TOQ-051). The data layer refuses a value that is not valid JSON (LA19, the hand-written check of CG9) before the CHECK can. |

ENUM columns used in a composite FK (`kind`/`parent_kind`, `kind`/`blocker_kind`) are declared identically. FK columns must be of the same or similar type, with the same character set and collation [S5]. ENUM columns qualify: the FKs load and are enforced (a non-issue blocker is rejected with error 1452) [S22].

## Privileges

Three accounts (D17). Each is a separate credential in the server configuration ([operations.md](operations.md#configuration)). The operator creates them, restricted to the planner server's host ([operations.md](operations.md#decisions) O9). Every GRANT and REVOKE template names the runtime account `'{runtime_user}'@'{runtime_host}'`, filled from `PLANNER_DB_RUNTIME_USER` and `PLANNER_DB_RUNTIME_HOST` (D27; U, 2026-11-30).

| Account | Grants | Used by |
|---------|--------|---------|
| Runtime | In `planner`, per table: `SELECT, INSERT, UPDATE, DELETE` on `users`, `projects`, `project_roles`, `tokens`, `refresh_credentials`, `auth_codes`, `sessions`; `SELECT, INSERT` on `audit_log`; `SELECT` on `schema_version`. Granted by migration steps in `planner` (D19). In each `planner_<project>`, per table, granted by the provisioning account at creation and by migration steps for tables added later: `SELECT, INSERT, UPDATE, DELETE` on every table except `audit_log`, `schema_version` and `schema_migrations`; `SELECT, INSERT` on `audit_log`; `SELECT` on `schema_version`; nothing on `schema_migrations` (in either database). | The connection pool, which serves every request; the instance guard ([architecture.md](architecture.md#startup-sequence)), which needs no privilege [S48]. |
| Provisioning | On `` `planner\_%`.* ``: `CREATE, ALTER, DROP, SELECT, INSERT, UPDATE, DELETE` `WITH GRANT OPTION`. | Project creation, deletion and recovery ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion)). Each provisioning operation opens its own connection and closes it ([architecture.md](architecture.md#database-access) DA1). |
| Migration | On `planner`.* and on `` `planner\_%`.* ``: `CREATE, ALTER, DROP`, and `SELECT, INSERT, UPDATE, DELETE` `WITH GRANT OPTION`. No `INDEX` (U, 2026-11-30). | Startup migration only, including the runtime grants on the tables it creates (D19). The connection is closed before requests are accepted ([Schema versioning](#schema-versioning)). |

Why each privilege is needed [S13, S23]:

| Privilege | Account | Reason |
|-----------|---------|--------|
| `CREATE` (database level) | Provisioning | `CREATE DATABASE`. At database level it also grants `CREATE` on every table of the database, so `CREATE TABLE` needs nothing more. Indexes declared inside `CREATE TABLE` need only `CREATE`, not `INDEX`. |
| `ALTER` (database level) | Provisioning | Provisioning replays every step of the project catalogue ([Project creation](#project-creation)), so it runs the `ALTER TABLE` steps of later migrations, including `ADD INDEX` and `DROP INDEX` (D20). `ALTER` permits `ALTER TABLE`, and indexes added with `ALTER TABLE` need `ALTER`, not `INDEX` [S13]. (U, 2026-11-30) |
| `DROP` (database level) | Provisioning | `DROP DATABASE` on deletion and recovery. |
| `SELECT, INSERT, UPDATE, DELETE` `WITH GRANT OPTION` | Provisioning | A grantor needs `GRANT OPTION` and every privilege it grants. `REVOKE` needs the same. `INSERT` also writes the `schema_version`, `schema_migrations` (baseline) and `project_settings` rows of a new project. |
| `REFERENCES` | none | Documented as unused [S13]. FKs need no privilege of their own. |
| `CREATE, ALTER, DROP` | Migration | `CREATE TABLE`, `ALTER TABLE` (including `ADD INDEX` and `DROP INDEX`, which need `ALTER`, not `INDEX` [S13]) and `DROP TABLE` in migration steps ([Schema versioning](#schema-versioning)). (Reason corrected: U, 2026-11-30) |
| `INDEX` | none | `INDEX` permits `CREATE INDEX` [S13], which D20 excludes from migration steps; indexes are added with `ALTER TABLE … ADD INDEX`, which needs `ALTER` [S13]. Not granted: least privilege. (U, 2026-11-30) |
| `SELECT, INSERT, UPDATE, DELETE` `WITH GRANT OPTION` | Migration | Data migrations; reading and writing `schema_version` and `schema_migrations`; granting the runtime account its table-level privileges on tables a migration creates, which needs `GRANT OPTION` and the privileges granted [S13]. |

Consequences:

- A database-level grant applies to all tables of the database, including later ones [S13]. It cannot exclude `audit_log`. The runtime account's privileges are therefore table-level grants.
- Table-level `SELECT`/`INSERT`/`UPDATE`/`DELETE` can be granted only after the table exists. Only `CREATE` is documented as grantable on tables that do not yet exist [S13]. A migration step that creates a table is followed, in the same migration, by an idempotent step that grants the runtime account its privileges on it (`GRANT` of a privilege already held changes nothing). This covers the initial central schema (D19).
- The provisioning and migration accounts hold database-level privileges on every `planner_<project>`, including `UPDATE` and `DELETE` on `audit_log` and the right to grant them, and the migration account's `DROP` permits `DROP DATABASE`. FR-AUD-006 therefore relies on these credentials being used only for their sequences. The runtime account, which handles every request, cannot change the audit log.
- Privileges on a database are not removed by `DROP DATABASE` [S13]. Table-level grants also remain in `mysql.tables_priv` after `DROP DATABASE` [S22]. Project deletion therefore revokes them explicitly.
- `GRANT` database names accept the `%` and `_` wildcards [S13]. `planner\_%` matches `planner_y` and does not match `plannerXa` [S22]. It does not match `planner`, which is granted separately.

## Schema versioning

Decisions D15, D16, D19, D20, D21, D22, D26, D27. The startup order is in [architecture.md](architecture.md#startup-sequence); the layers in [layered-architecture.md](layered-architecture.md#other-data-layer-interfaces): `planner-server` triggers the run at startup, the business layer's Maintenance unit orders it and logs it, and `ISchemaMigrator` (data layer) executes the steps.

### Catalogue

- Two catalogues are embedded in the server binary: one for the central database, one for project databases. Each is an ordered list of migrations numbered 1, 2, 3… without gaps. Migration 1 of each catalogue is the initial schema: every table other than `schema_version` and `schema_migrations` (created by the migrator, D26), every index, runtime grant and default row (for a project, the `project_settings` row id 1).
- Each migration carries its number, a name, the application version (SemVer) of the release that introduced it, and its steps. A release adds zero or more migrations at the end of each catalogue.
- The catalogue is append-only. A migration, once released, is never edited, reordered or removed. Its checksum (D27) is recorded at application and compared at every start.
- Checksum byte layout (D27), as implemented by `CatalogueMigration::checksum` in `crates/planner-data-mariadb/src/catalogue.rs`. SHA-256 over, for each step in order:
  1. its kind tag, `DDL`, `GRANT`, `REVOKE` or `DML`;
  2. for a DDL step with an `information_schema` guard: `constraint_absent`, the table name, the constraint name;
  3. each statement template, in order, placeholders not substituted. A GRANT step's template is `GRANT <privileges> ON <object> TO '{runtime_user}'@'{runtime_host}'`; a REVOKE step's, `REVOKE <privileges> ON <object> FROM '{runtime_user}'@'{runtime_host}'`. The `REVOKE` tag (U, 2026-12-04) changes the digest only of migrations that contain a REVOKE step; central migration 2 is the first, and it was unreleased when the tag was added.

  Each element of 1–3 is its UTF-8 text followed by one `0x00` byte; each step ends with one `0x1E` byte. Templates never contain either byte. The migration number, name and application version are not hashed. `schema_migrations.checksum` holds the digest as 64 lowercase hexadecimal digits. The layout is frozen: any change to it changes the checksum of every applied migration, which is a `checksum_mismatch` ([Detection](#detection)) on every installation. (U, 2026-11-30)
- The schema version a binary expects is declared explicitly in its source, one constant per catalogue (D23). It is independent of the application version. A unit test fails the build when a constant differs from the number of the last migration of its catalogue, or when a catalogue's numbers are not 1, 2, 3… without gaps.
- Pending migrations for a database at version *v* (with *v* < expected) are the catalogue entries *v* + 1 … expected, run in ascending number, one after the other; migration *n* + 1 starts only after migration *n* is `applied`.

### Detection

At startup, exactly once per process and before the listener starts (D24), for each database (central first, then projects in ascending `projects.id`, after recovery). The check is never repeated while the process runs; a project database created at runtime is built at the expected version by provisioning ([below](#project-creation)) and needs no check.

Once per run, before applying the first pending migration of the run, the application logs `migration_backup_assumed` (WARN; fields in [operations.md](operations.md#migration-log)): a backup is assumed to exist (D25).

| State found | Action |
|-------------|--------|
| Central database empty (no table) | Initial setup (D26): bootstrap `schema_version` and `schema_migrations`, then apply migrations 1 … expected. |
| Central bootstrap in progress: the only tables are `schema_version` and/or `schema_migrations`, and `schema_version` has no row (D26) | Complete the bootstrap idempotently, then apply migrations 1 … expected. |
| Project database empty, or with a bootstrap in progress | Refuse: unknown state; bootstrap is central-only. Log `migration_refused` with reason `unknown_state` and exit (D22). (U, 2026-12-02) |
| Any other state with no `schema_version` row (`schema_version` absent or empty, other tables present) | Refuse: unknown state. Log and exit (D22). |
| Central database absent: `planner` does not exist (`inspect` returns `Absent`) | Refuse: unknown state. Log `migration_refused` with `database` = `planner`, reason `unknown_state`, and a remediation naming the missing operator step: create the database `planner` ([operations.md](operations.md#deployment) step 2). Exit (D22). The application never creates `planner`. (U, 2026-11-30) |
| Project database absent: `planner_<project>` does not exist for a project that is `active` in `planner` (`inspect` returns `Absent`) | Refuse: unknown state. Log `migration_refused` with `database` = `planner_<project>` and reason `unknown_state` ([operations.md](operations.md#migration-log)), and exit (D22). (U, 2026-11-30) |
| `version` < expected, or `step` > 0 | Apply the pending migrations sequentially, resuming at `step` of migration `version + 1`, until `version` = expected. Every intermediate migration runs, in order, whatever the number of releases skipped. |
| `version` = expected, `step` = 0 | Nothing to do. |
| `version` > expected | Refuse: the database is newer than the binary. Log and exit (D22). |
| A pending migration cannot be resolved (missing from the catalogue, or the catalogue fails its integrity check at startup: gaps, constant ≠ last number) | Refuse: the evolution is impossible. Log and exit (D22). |
| A `schema_migrations` row with `kind = 'migration'` whose `checksum` differs from the catalogue | Refuse: an applied migration was changed. Log and exit (D22). |

The operator creates the database `planner` and the three accounts ([operations.md](operations.md#deployment)); everything inside it is created by the application.

### Steps and transactions (D20)

| Step kind | Rule |
|-----------|------|
| DDL | Exactly one statement, from the statements MariaDB documents as atomic since 10.6.1: `CREATE TABLE` (not `CREATE OR REPLACE`), `ALTER TABLE`, `RENAME TABLE`, `DROP TABLE` of one table, `CREATE`/`DROP TRIGGER`, `CREATE VIEW`, `DROP VIEW` of one view [S62]. An atomic statement either completes or is completely reversed [S62]. Indexes are added and dropped with `ALTER TABLE … ADD INDEX` / `DROP INDEX`, because `CREATE INDEX` is not in that list [S62]. The step is idempotent (`IF [NOT] EXISTS` [S24], or an `information_schema` check for `ADD CONSTRAINT`). After it, `step = step + 1` and `applieddt` are set in a transaction. A crash between the statement and that update re-runs the statement, which is a no-op because it is idempotent. |
| GRANT | One `GRANT` statement (D19). Not covered by atomic DDL [S62], and it commits implicitly [S13]; it is idempotent (granting a privilege already held changes nothing), so a re-run is safe. Counter update as for DDL. |
| REVOKE | One `REVOKE` statement from the runtime account, for a table-level grant that a later step would otherwise leave behind (table-level grants outlive `DROP TABLE` [S147]). Not covered by atomic DDL [S62]; it commits implicitly [S13]. Idempotent: MariaDB error 1147, `ER_NONEXISTING_TABLE_GRANT` [S148] (the grant is already gone, as on a re-run after a crash), counts as success; every other error fails the step. Counter update as for DDL. (U, 2026-12-04) |
| DML | `BEGIN`; the data statements; `UPDATE schema_version SET step = step + 1, applieddt = …`; `COMMIT`. A failure rolls everything back: the data is unchanged and the step is still pending. A DML step MUST NOT contain a statement that commits implicitly [S13]. |

Completion of a migration, in one transaction: `version = version + 1, step = 0`, and its `schema_migrations` row set to `status = 'applied'`, `finishdt`.

### History (D21)

- When a migration starts, its `schema_migrations` row is inserted with `status = 'running'` in a transaction (or, on a resumed attempt, `attempts + 1` and a new `startdt`).
- On failure, the migrator rolls back the open transaction, then in a new transaction sets `status = 'failed'` and `last_error` (the summary of [operations.md](operations.md#migration-log)). If that write itself fails, only the log records the failure.
- `last_error` holds at most 65,535 bytes (`TEXT`). The Maintenance unit truncates the summary on a UTF-8 character boundary to at most 65,535 bytes before calling `ISchemaMigrator` to record the failure; `ISchemaMigrator` refuses a longer value with `DataError::InvalidInput`, like any other input (LA19). The full summary stays in the `migration_failed` log line. (U, 2026-11-30)
- Project provisioning replays the steps of the project catalogue up to the current version ([Project creation](#project-creation)) and records one row per catalogue migration with `kind = 'baseline'`, `status = 'applied'`, so a database's history always lists every migration up to its version. A baseline row means the database was created at this version without per-migration history. Baseline rows are not checksum-compared, because they record the creation of the database, not the application of a migration to an existing database. (U, 2026-11-30) The initial setup of the central database runs the migrations and records `kind = 'migration'` rows (D26).
- The runtime account has no privilege on `schema_migrations`. The migration and provisioning accounts write it under their database-level grants ([Privileges](#privileges)).

### Failure (D22)

- Any error in a step stops the run: no further step, migration or database is attempted. The process writes the [migration failure log](operations.md#migration-log) and exits non-zero without accepting requests.
- The database is left at its last completed step (D20). The next start resumes there. Under systemd `Restart=on-failure` ([operations.md](operations.md#packaging)), a failure that repeats is logged again at each restart until the operator fixes its cause.
- A migration is not atomic as a whole, nor across databases [S13]. A migration whose later step cannot run (for example a DML step that rejects existing data) stays at that step; the catalogue order guarantees that no later migration runs over it.

### Project creation

Provisioning creates the database and the `schema_version` and `schema_migrations` tables, then replays every step of the project catalogue, migrations 1 … expected, in order: the same D20 statements a migration runs, with no `schema_version` update and no `schema_migrations` row per step or migration. It then writes `version` = expected, `step` = 0, and the baseline history rows ([History](#history-d21)), in one transaction. (U, 2026-11-30) A test proves that a project database built this way equals one migrated from migration 1 ([testing.md](testing.md#integration-tests)).

### Central migration 2 `cli_login`

D29. Brings the central schema from the token model with per-project grants to the one above; `CENTRAL_SCHEMA_VERSION` becomes 2 (D23). The DDL of [Central database](#central-database-planner) is the schema after this migration and [migration 3](#central-migration-3-ms_dates_audit_changes). A fresh installation runs migration 1, then this one (D26). (P)

| Step | Kind | Statement |
|------|------|-----------|
| 1 | DML | `UPDATE tokens SET revoked = 1 WHERE revoked = 0`: every token issued with grants is revoked. Such a token was not created by a login (FR-AUTH-045) and converting it would widen a `read` grant to the user's full access (FR-AUTH-008). No audit entry: a migration has no acting user, and FR-AUD-016 lists the recorded revocations. |
| 2 | REVOKE | `REVOKE SELECT, INSERT, UPDATE, DELETE ON planner.token_grants FROM '{runtime_user}'@'{runtime_host}'`: the runtime grant of migration 1, which `DROP TABLE` would leave in `mysql.tables_priv` [S147]. (U, 2026-12-04) |
| 3 | DDL | `DROP TABLE IF EXISTS token_grants`. Its FKs go with it; the cascade of FR-AUTH-020 (deprecated) no longer exists. |
| 4 | DDL | `ALTER TABLE tokens RENAME COLUMN IF EXISTS secret_hash TO access_hash, DROP INDEX IF EXISTS uq_tokens_secret_hash, ADD UNIQUE KEY IF NOT EXISTS uq_tokens_access_hash (access_hash)` [S24] |
| 5 | DDL | `ALTER TABLE tokens ADD COLUMN IF NOT EXISTS kind ENUM('login','setup-token') NULL AFTER user_id, ADD COLUMN IF NOT EXISTS access_expiresdt DATETIME NULL AFTER access_hash, ADD COLUMN IF NOT EXISTS refresheddt DATETIME NULL AFTER issueddt` [S24] |
| 6 | DML | `UPDATE tokens SET kind = 'login', refresheddt = issueddt, access_expiresdt = issueddt WHERE kind IS NULL` |
| 7 | DDL | `ALTER TABLE tokens MODIFY kind ENUM('login','setup-token') NOT NULL, MODIFY access_expiresdt DATETIME NOT NULL, MODIFY refresheddt DATETIME NOT NULL` (a re-run changes nothing) |
| 8 | DDL, guard `constraint_absent` (`tokens`, `ck_tokens_refreshed`) | `ALTER TABLE tokens ADD CONSTRAINT ck_tokens_refreshed CHECK (refresheddt >= issueddt)` |
| 9 | DDL | `CREATE TABLE IF NOT EXISTS refresh_credentials (…)` as above |
| 10 | GRANT | `GRANT SELECT, INSERT, UPDATE, DELETE ON planner.refresh_credentials TO '{runtime_user}'@'{runtime_host}'` |
| 11 | DDL | `CREATE TABLE IF NOT EXISTS auth_codes (…)` as above |
| 12 | GRANT | `GRANT SELECT, INSERT, UPDATE, DELETE ON planner.auth_codes TO '{runtime_user}'@'{runtime_host}'` |

Steps 1 and 6 are DML steps, step 2 a REVOKE step and steps 10 and 12 GRANT steps of D20; steps 3–5, 7–9 and 11 are single atomic `ALTER TABLE`, `CREATE TABLE` or `DROP TABLE` statements [S62]. `DROP TABLE` leaves the runtime account's table-level grant on `token_grants` in `mysql.tables_priv` [S147], so step 2 revokes it while the table still exists (U, 2026-12-04). That steps 4 and 5 load as written on MariaDB 11.8 is proved by the migration tests ([testing.md](testing.md#integration-tests)), not by a source.

The committed schema dump `.tpl/context/central.json` describes the schema the catalogue builds, so it MUST be regenerated with `make tpl-context` when migration 2 is added to the catalogue, and committed with it; `make tpl-context-check` fails until then ([architecture.md](architecture.md#code-generation) CG3, CG4), and the code generated from the dump (CG6, CG7) follows the new tables.

### Central migration 3 `ms_dates_audit_changes`

D30, D31. `CENTRAL_SCHEMA_VERSION` becomes 3 (D23). (P, rmp #206)

| Step | Kind | Statement |
|------|------|-----------|
| 1 | DDL | `ALTER TABLE audit_log MODIFY createddt DATETIME(3) NOT NULL, ADD COLUMN IF NOT EXISTS changes MEDIUMTEXT NULL AFTER entityid` [S24] |
| 2 | DDL, guard `constraint_absent` (`audit_log`, `ck_audit_log_changes`) | `ALTER TABLE audit_log ADD CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))` |

### Project migration 2 `ms_dates_audit_changes`

D30, D31. `PROJECT_SCHEMA_VERSION` becomes 2 (D23). Run on every project database at startup; provisioning replays it after migration 1 ([Project creation](#project-creation)); the DDL of [Project database](#project-database-planner_project) is the schema after this migration and [migration 3](#project-migration-3-work_item_assignee). (P, rmp #206)

| Step | Kind | Statement |
|------|------|-----------|
| 1 | DDL | `ALTER TABLE work_items MODIFY starteddt DATETIME(3) NULL, MODIFY closeddt DATETIME(3) NULL` |
| 2 | DDL | `ALTER TABLE audit_log MODIFY createddt DATETIME(3) NOT NULL, ADD COLUMN IF NOT EXISTS changes MEDIUMTEXT NULL AFTER entityid` [S24] |
| 3 | DDL, guard `constraint_absent` (`audit_log`, `ck_audit_log_changes`) | `ALTER TABLE audit_log ADD CONSTRAINT ck_audit_log_changes CHECK (changes IS NULL OR JSON_VALID(changes))` |

Both migrations (P, rmp #206):

| Aspect | Rule |
|--------|------|
| Step kinds | Every step is one atomic `ALTER TABLE` [S62]: no DML, GRANT or REVOKE step. No GRANT step: the runtime account holds table-level `SELECT, INSERT` on `audit_log`, not column privileges, which are the separate, narrower form that lists columns [S13]. That a table-level grant covers a column added later is **not confirmed in the official documentation** (TOQ-054); the migration test proves the runtime account reads and writes `changes`. |
| Idempotency | A re-run of a `MODIFY` step sets the type the column already has, so the schema it leaves is the same; `ADD COLUMN IF NOT EXISTS` is a no-op on a re-run [S24]; the CHECK step is skipped by its guard. A crash between a statement and its `schema_version` update therefore resumes safely (D20). |
| Existing data | Whole-second values gain `.000`; existing entries get `changes` NULL, which the API returns as `null` (U, 2026-12-07, TOQ-051). No value is lost. |
| Cost | Changing a column's type is not among the changes InnoDB makes with `ALGORITHM=INPLACE` [S152], so steps 1 and 2 rebuild their table. At NFR-PERF-005 a project rebuilds 10,000 `work_items` rows and 500,000 `audit_log` rows, once, at the startup that applies the migration (D16), for each of up to 500 projects (NFR-PERF-001). The duration is not measured (TOQ-054); the operator's backup precedes it (D25). |
| Indexes | No index is added or dropped. The keys that contain the widened columns grow by 2 bytes per entry [S73]: `ix_work_items_parent (parent_id, parent_kind, closeddt)`, `ix_work_items_sprint (sprint_id, closeddt)`, `ix_work_items_release (release_id, closeddt)` and, in both logs, `ix_audit_log_createddt (createddt)`. Their uses are unchanged ([web-api.md](web-api.md#index-coverage)). |
| Proof | That the steps load as written on MariaDB 11.8, over tables with foreign keys and CHECKs, is proved by the migration tests ([testing.md](testing.md#integration-tests)), not by a source. |

Regeneration, in the commit that adds the migrations (CG3, CG4; DA3):

- `make tpl-context` regenerates `.tpl/context/central.json` and `project.json`: the widened columns carry `precision` 3, the datetime-precision field [S151]; `changes` is a nullable `mediumtext`; `ck_audit_log_changes` appears among the `CHECK` constraints. `make tpl-context-check` fails until the dumps are committed.
- CG6 templates: the datetime validation type carries the column's `precision`, and the data layer refuses (LA19) a value with a fraction finer than it: any fraction for `DATETIME`, below the millisecond for `DATETIME(3)`, so the server never truncates one (D6). `ck_audit_log_changes` is not a clause shape CG9 translates, so the generated code calls the hand-written check of that name, which parses the value as JSON.
- `.sqlx`: the central `query!` statements on `audit_log` change (new column, column metadata), so `make sqlx-prepare` regenerates `.sqlx/` against the migrated schema; `make sqlx-check` fails until then.
- The hand-written row-to-domain mapping reads the three widened columns into `UtcDateTimeMs` ([domain-model.md](domain-model.md#primitive-and-identifier-types)).

### Project migration 3 `work_item_assignee`

D32. `PROJECT_SCHEMA_VERSION` becomes 3 (D23); provisioning replays it after migration 2 ([Project creation](#project-creation)). FR-WI-027, FR-VIEW-034, FR-KBN-032. (P, rmp #217)

| Step | Kind | Statement |
|------|------|-----------|
| 1 | DDL | `ALTER TABLE work_items ADD COLUMN IF NOT EXISTS assignee_id MEDIUMINT UNSIGNED NULL AFTER release_id, ADD INDEX IF NOT EXISTS ix_work_items_assignee (assignee_id)` [S24] |

| Aspect | Rule |
|--------|------|
| Step kind | One atomic `ALTER TABLE` [S62]. No GRANT step: the runtime account's table-level grant on `work_items` is relied on to cover the new column, as for `changes` (TOQ-054); the migration test proves it. |
| Idempotency | Both clauses carry `IF NOT EXISTS` [S24]: a re-run after a crash before the `schema_version` update is a no-op (D20). |
| Existing data | Every existing Work Item gets `assignee_id` NULL: no assignee. |
| `app_version` | The version of the release that ships it ([Catalogue](#catalogue)). Release `v0.1.0` shipped `PROJECT_SCHEMA_VERSION` 2, so it is not `0.1.0`; the next release version is not decided. |
| Cost | One secondary index built over at most 10,000 rows per project (NFR-PERF-005), for each of up to 500 projects (NFR-PERF-001), at the startup that applies it (D16). Not measured. |
| Proof | That the step loads on MariaDB 11.8 is proved by the migration tests ([testing.md](testing.md#integration-tests)), not by a source. |

Regeneration, in the commit that adds the migration (CG3, CG4, CG8):

- `make tpl-context` regenerates `.tpl/context/project.json` (new column and index); `make tpl-context-check` fails until it is committed.
- `.tpl/templates/_model.jinja`: `work_items` `mutable` gains `assignee_id`; its `filter` gains `{"field": "assignee", "column": "assignee_id"}` and the flag `no_assignee`, condition ``t.`assignee_id` IS NULL``; `board_cards` `filter` gains `assignee`, condition ``EXISTS (SELECT 1 FROM {db}.`work_items` AS w WHERE w.`id` = t.`work_item_id` AND w.`assignee_id` = ?)`` typed as `work_items.assignee_id`, and the flag `no_assignee`, the same `EXISTS` with ``w.`assignee_id` IS NULL``. No constraint code: the column has no constraint.
- Hand-written SQL that names the `work_items` columns gains `assignee_id`: `IBoardCardRepository::page_after` (select list and the two conditions above), the row-to-domain mapping.
- `.sqlx`: unchanged; no central statement changes.

## Deviations from the brief

| Brief | This file | Why |
|-------|-----------|-----|
| Parent FK `ON DELETE SET NULL` together with the BR-WI-014 CHECK | `ON DELETE RESTRICT`. The application clears `parent` first. | MariaDB 11.8 forbids that combination [S4]. This fallback keeps the CHECK declarative, which neither an application-only check nor a trigger would do. Triggers are not fired by FK actions either [S5]. |
| `ascii_bin` | `ascii_nopad_bin` | `ascii_bin` is not NO PAD [S6]. Trailing spaces would compare equal, a risk for `idp_subject` lookups. |
| Rationale "TIMESTAMP 2038 limit" | Range 1970–2106 (64-bit only) plus time-zone conversion | In 11.5 and later the upper bound is 2106 [S1, S9]. |
| Index on `sprint_id`, `release_id` | `(sprint_id, closeddt)`, `(release_id, closeddt)`, `(parent_id, parent_kind, closeddt)` | The FK requires the first columns. The suffix serves the closing checks. |
| Empty-string CHECKs | Added: `<> ''` on required text; `IS NULL OR <> ''` on optional text | Declarative backstop for FR-PLT-006: required text is never empty (FR-WI-005, FR-CMT-005, FR-SPR-003, FR-REL-011, FR-KBN-022), and optional text empty after trimming is NULL, never `''`. |

## Sources

Consulted 2026-11-23. Documentation pages describe current releases. Version-specific statements are as labelled.

| Id | Source |
|----|--------|
| S1 | MariaDB, "Changes and Improvements in MariaDB 11.8": <https://mariadb.com/docs/release-notes/community-server/11.8/what-is-mariadb-118> |
| S2 | MariaDB 11.8.10 release notes: <https://mariadb.com/docs/release-notes/community-server/11.8/11.8.10> |
| S3 | MariaDB KB, "CONSTRAINT": <https://mariadb.com/kb/en/constraint/> |
| S4 | MariaDB server source, tags `mariadb-11.8.2` and `mariadb-11.8.10`: `sql/sql_alter.cc` `Alter_info::check_vcol_field`, `sql/table.h` `enum_fk_option`, `sql/field.cc` `check_expression` (<https://github.com/MariaDB/server>). Jira MDEV-30606, MDEV-30674, MDEV-31769 (<https://jira.mariadb.org>). |
| S5 | MariaDB, "Foreign Keys": <https://mariadb.com/docs/server/ha-and-performance/optimization-and-tuning/optimization-and-indexes/foreign-keys> |
| S6 | MariaDB, "Supported Character Sets and Collations": <https://mariadb.com/docs/server/reference/data-types/string-data-types/character-sets/supported-character-sets-and-collations>. Consulted again 2026-12-07: "A '`ci`' at the end of a collation name indicates the collation is case-insensitive"; new collations are marked `_ai` or `_as` for accent insensitivity or sensitivity (since 10.10); `uca1400_as_ci` is listed, and `utf8mb4_0900_as_ci` as an alias of `utf8mb4_uca1400_nopad_as_ci`. |
| S7 | MariaDB, "AUTO_INCREMENT": <https://mariadb.com/docs/server/reference/data-types/auto_increment>. "AUTO_INCREMENT Handling in InnoDB": <https://mariadb.com/docs/server/server-usage/storage-engines/innodb/auto_increment-handling-in-innodb>. The 10.2.4 origin (MDEV-6076) is confirmed only by the Jira fix version and secondary sources. It is irrelevant given D1. |
| S8 | MariaDB, "Reserved Words": <https://mariadb.com/docs/server/reference/sql-structure/sql-language-structure/reserved-words> |
| S9 | MariaDB, "TIMESTAMP" and "DATETIME": <https://mariadb.com/docs/server/reference/data-types/date-and-time-data-types/timestamp>, <https://mariadb.com/docs/server/reference/data-types/date-and-time-data-types/datetime> |
| S10 | MariaDB, "VARCHAR", "TEXT", "MEDIUMTEXT", "CHAR_LENGTH": under <https://mariadb.com/docs/server/reference/data-types/string-data-types/> and <https://mariadb.com/docs/server/reference/sql-functions/string-functions/char_length> |
| S11 | MariaDB, "Server System Variables" (`max_allowed_packet`, `sql_mode`, `time_zone`): <https://mariadb.com/docs/server/server-management/variables-and-modes/server-system-variables> |
| S12 | MariaDB, "Identifier Names": <https://mariadb.com/docs/server/reference/sql-structure/sql-language-structure/identifier-names> |
| S13 | MariaDB, "GRANT" (table privileges, consulted 2026-11-30: `ALTER` changes the structure of an existing table with `ALTER TABLE`; `INDEX` creates an index with `CREATE INDEX`; without `INDEX`, indexes can be created in `CREATE TABLE` with `CREATE` and with `ALTER TABLE` with `ALTER`), "DROP DATABASE", "CREATE DATABASE", "SQL statements that cause an implicit commit": under <https://mariadb.com/docs/server/reference/sql-statements/> |
| S14 | MariaDB, "InnoDB System Variables" (`innodb_snapshot_isolation`, `innodb_autoinc_lock_mode`, `innodb_lock_wait_timeout`: Global and Session, dynamic, default 50, a timeout rolls back the statement, not the transaction; consulted 2026-12-08: `innodb_buffer_pool_size`: Global, dynamic, default `134217728` (128 MiB)): <https://mariadb.com/docs/server/server-usage/storage-engines/innodb/innodb-system-variables> |
| S15 | MariaDB, "SELECT" (locking clauses): <https://mariadb.com/docs/server/reference/sql-statements/data-manipulation/selecting-data/select> |
| S16 | MariaDB, "Generated Columns": <https://mariadb.com/docs/server/reference/sql-statements/data-definition/create/generated-columns> |
| S17 | MariaDB, "REGEXP": <https://mariadb.com/docs/server/reference/sql-functions/string-functions/regular-expressions-functions/regexp> |
| S18 | MariaDB, "UNIQUE" (InnoDB schema design): <https://mariadb.com/docs/storage-engines/innodb/schema-design/indexes/unique/> |
| S19 | MariaDB, "ENUM": <https://mariadb.com/docs/server/reference/data-types/string-data-types/enum> |
| S20 | MariaDB, "BOOLEAN": <https://mariadb.com/docs/server/reference/data-types/numeric-data-types/boolean> |
| S21 | OpenID Connect Core 1.0 incorporating errata set 2 (2023-12-15), consulted 2026-11-30: §2 (`iss`; `sub`: at most 255 ASCII characters, case-sensitive, no other character rule), §5.1 and §5.7 (`sub`: no character rule), §3.1.2.1 (`nonce` OPTIONAL in the code flow), §3.1.3.7 (ID Token validation), §5.4 (scope claims returned from the UserInfo Endpoint when an Access Token is issued), §5.7, §9 (default client authentication `client_secret_basic`): <https://openid.net/specs/openid-connect-core-1_0.html> |
| S22 | Local test on MariaDB 11.8.9, 2026-11-23, reported by the coordinator. Results: the error 1901 CHECK/FK restriction; ENUM composite FKs enforced; `IF()` generated column and `uq_sprints_one_active`; `DATETIME` vs `TIMESTAMP` under `time_zone`; `\_` in `GRANT`; table-level grants persist after `DROP DATABASE`; `utf8mb4_uca1400_nopad_ai_ci` equalities; auto-increment persists across restart (max id 4 deleted, restart, next id 5). Both DDL scripts in this file load without error. Also confirmed: the hierarchy CHECK rejects task→epic, `s1` is rejected against `S1`, and a second simple `frontend` tag is rejected. |
| S23 | MariaDB, "REVOKE" (requires `GRANT OPTION` and the privileges revoked): <https://mariadb.com/docs/server/reference/sql-statements/account-management-sql-statements/revoke> |
| S24 | MariaDB, "ALTER TABLE" (`IF [NOT] EXISTS` clauses; consulted again 2026-12-04: `ADD [COLUMN] [IF NOT EXISTS]`, `MODIFY [COLUMN] [IF EXISTS]`, `RENAME COLUMN [IF EXISTS] old TO new`, `DROP {INDEX|KEY} [IF EXISTS]`, `ADD [CONSTRAINT [symbol]] UNIQUE [INDEX|KEY] [IF NOT EXISTS]`; `RENAME {INDEX|KEY}` has no `IF EXISTS`; consulted again 2026-12-09, no version label: `ADD {INDEX|KEY} [IF NOT EXISTS] [index_name] [index_type] (index_col_name,...)`, and several specifications separated by commas in one statement) and "CREATE INDEX": <https://mariadb.com/docs/server/reference/sql-statements/data-definition/alter/alter-table> |
| S25 | MariaDB, "GET_LOCK" (return values, server-wide names, release when the connection terminates): <https://mariadb.com/docs/server/reference/sql-functions/secondary-functions/miscellaneous-functions/get_lock> |
| S26 | MariaDB, "MariaDB Error Code Reference" (1020, 1062, 1205, 1213, 1264, 1451, 1452, 4025): <https://mariadb.com/docs/server/reference/error-codes/mariadb-error-code-reference> |
| S27 | MariaDB, mariadb-backup: "Overview" (hot online InnoDB backups; base privileges `RELOAD, PROCESS, LOCK TABLES, BINLOG MONITOR`), "Full Backup and Restore", "How mariadb-backup Works" (point-in-time consistency after prepare; global read lock unless `--no-lock`): under <https://mariadb.com/docs/server/server-usage/backup-and-restore/mariadb-backup/> |
| S28 | crates.io API, latest stable versions on 2026-11-23: axum 0.8.9, tokio 1.54.1, sqlx 0.9.1, askama 0.16.1, clap 4.6.9, tracing 0.1.44, tracing-subscriber 0.3.23, time 0.3.55, openidconnect 4.1.0, reqwest 0.13.5, image 0.25.10, governor 0.10.4, tower_governor 0.8.0, directories 6.0.0, testcontainers 0.28.0, testcontainers-modules 0.15.0, cookie 0.18.3, axum-extra 0.12.6 (`cookie` ^0.18.0 optional), windows-sys 0.61.2, windows-acl 0.3.0 (last release 2021-01-11); and dependency requirements of openidconnect 4.1.0 (`oauth2` ^5.0.0), oauth2 5.0.0 (`reqwest` ^0.12, optional), tower_governor 0.8.0 (`axum` ^0.8 optional, `governor` ^0.10.0), testcontainers-modules 0.15.0 (`testcontainers` ^0.27.0). Latest stable versions and licences on 2026-12-01: brotli 9.1.3 (`BSD-3-Clause AND MIT`), flate2 1.1.11 (`MIT OR Apache-2.0`), insta 1.49.0 (`Apache-2.0`), html5ever 0.40.1 (`MIT OR Apache-2.0`), markup5ever_rcdom 0.40.1+unofficial (`MIT OR Apache-2.0`; depends on `html5ever` ^0.40, `markup5ever` ^0.40), criterion 0.8.2 (`Apache-2.0 OR MIT`), dhat 0.3.3 (`MIT OR Apache-2.0`), tower 0.5.3 (`MIT`); scraper 0.29.0 (`ISC`; depends on `selectors` ^0.41.0 and `cssparser` ^0.38.0), selectors 0.41.0 (`MPL-2.0`), cssparser 0.38.0 (`MPL-2.0`): <https://crates.io/api/v1/crates/{name}> |
| S29 | sqlx 0.9.1: README (PostgreSQL, MySQL, MariaDB, SQLite; `query!` needs `DATABASE_URL` or cached data), docs.rs `MySqlConnectOptions` (`timezone` default `+00:00`, `statement_cache_capacity` default 100, LRU), `MySqlSslMode` (`Disabled`, `Preferred` default, `Required`, `VerifyCa`, `VerifyIdentity`), MySQL type mapping for the `time` feature (`Date` ↔ `DATE`, `PrimitiveDateTime` ↔ `DATETIME`), `PoolOptions` (`after_connect`), `query!` (string literal only), sqlx-cli README (`cargo sqlx prepare`, `.sqlx`, `--check`): <https://github.com/launchbadge/sqlx/tree/v0.9.1>, <https://docs.rs/sqlx/0.9.1> |
| S30 | axum 0.8.9 documentation (works with tokio and hyper; middleware is `tower::Service`): <https://docs.rs/axum/0.8.9/axum/> |
| S31 | askama 0.16.1 documentation (templates compiled into the crate at build time): <https://docs.rs/crate/askama/0.16.1> |
| S32 | clap 4.6.9 documentation, `Command` (nested subcommands; `get_subcommands`, `get_arguments` and other getters): <https://docs.rs/clap/4.6.9/clap/struct.Command.html> |
| S33 | tracing-subscriber 0.3.23, `fmt` and `fmt::format::Json` (newline-delimited JSON; crate features `fmt`, `json`, `std`): <https://docs.rs/tracing-subscriber/0.3.23/tracing_subscriber/fmt/format/struct.Json.html> |
| S34 | htmx: <https://htmx.org/> (quick start uses 2.0.11; 4.0 released, not `latest` on npm until 2027), npm registry `htmx.org` dist-tags (`latest` 2.0.11, `next` 4.0.2), GitHub release v4.0.2 (2026-11-18) |
| S35 | SortableJS release 1.15.7, 2026-02-11: <https://github.com/SortableJS/Sortable/releases>; npm `sortablejs` `latest` 1.15.7 |
| S36 | OpenID Connect Discovery 1.0 (§3 defaults, §4 `/.well-known/openid-configuration`, Discovery optional for providers, §4.3 issuer match): <https://openid.net/specs/openid-connect-discovery-1_0.html> |
| S37 | RFC 7636, PKCE (§4.1 verifier 43–128 characters, §4.2 S256, §5 compatibility; consulted again 2026-12-04: §4.3 `code_challenge_method` defaults to `plain` when absent, §4.4 the server associates the challenge and method with the code, §4.4.1 `invalid_request` when PKCE is required and absent, §4.6 mismatch → `invalid_grant`, §7.2 `plain` SHOULD NOT be used in new implementations): <https://www.rfc-editor.org/rfc/rfc7636> |
| S38 | RFC 9457, Problem Details for HTTP APIs (§3 `application/problem+json`, §3.1 members, §3.2 extension members): <https://www.rfc-editor.org/rfc/rfc9457> |
| S39 | RFC 3339 (§2 `Z`, §5.6 `full-date`, `date-time`): <https://www.rfc-editor.org/rfc/rfc3339> |
| S40 | RFC 4648 (§3.2 padding, §5 base64url alphabet): <https://www.rfc-editor.org/rfc/rfc4648> |
| S41 | RFC 6750, Bearer Token Usage (§2.1 `b64token`, §3.1 `invalid_token` → 401, §5.3 TLS): <https://www.rfc-editor.org/rfc/rfc6750> |
| S42 | RFC 6585 (§4, 429 and `Retry-After`): <https://www.rfc-editor.org/rfc/rfc6585> |
| S43 | draft-ietf-httpbis-rfc6265bis-22 (2025-12-01), §4.1.2.7 and §5.6.7.1 (`SameSite=Lax`), §4.1.3.2 (`__Host-` prefix); §4.1.1 (`cookie-octet = %x21 / %x23-2B / %x2D-3A / %x3C-5B / %x5D-7E`) and §5.5 (a user agent's lifetime limit "SHOULD NOT be greater than 400 days (34560000 seconds)"; longer `Expires` or `Max-Age` values "MUST be reduced to the limit"), consulted 2026-12-03; in the RFC Editor queue, not yet an RFC on 2026-11-23: <https://datatracker.ietf.org/doc/draft-ietf-httpbis-rfc6265bis/> |
| S45 | XDG Base Directory Specification 0.8 (`$XDG_CONFIG_HOME`, default `$HOME/.config`): <https://specifications.freedesktop.org/basedir/latest/> |
| S46 | resoc identity provider, release 0.2.0, repository `git@wg32:/xumiga/resoc/idp.git` (no public URL), tag `v0.2.0`, commit `bac95d1`, read 2026-12-09: `README` (images `registry.flavio.dev/resoc-idp-frontend` and `registry.flavio.dev/resoc-idp-backoffice`, tagged with the release version); `docs/technical-spec/oidc-provider.md`, discovery document (`scopes_supported` `openid email roles offline_access profile`; `id_token_signing_alg_values_supported` `ES256 RS256`; `code_challenge_methods_supported` `S256`), Signing (ID tokens ES256 by default, RS256 for a client whose `id_token_signed_response_alg` is `RS256`), Client registration (on the BACKOFFICE client pages; no dynamic registration); `docs/technical-spec/data-model.md`, `client.id` (`UUID`, the public `client_id`). |
| S47 | systemd 262 manual: systemd.service (`Restart=on-failure`), systemd.exec (`EnvironmentFile=`): <https://www.freedesktop.org/software/systemd/man/latest/> |
| S48 | Local test on MariaDB 11.8.9 (docker image `mariadb:11.8`), 2026-11-23, reported by the coordinator. Results: auto-increment exhaustion returns `ERROR 167 (22003): Out of range value for column 'id' at row 1` to the client; `GET_LOCK('…', 0)` succeeds for an account holding only `USAGE`; at `REPEATABLE-READ` with `innodb_snapshot_isolation=1`, `SELECT … FOR UPDATE` on an absent value of a UNIQUE index blocks a concurrent `INSERT` of that value (1205 after a 2 s lock wait timeout), and `LOCK IN SHARE MODE` on an absent value above the maximum (supremum gap) also blocks a concurrent insert of that value. |
| S49 | image 0.25.10 documentation: `ImageReader::with_guessed_format`, `guess_format` (magic bytes), `codecs::webp::WebPEncoder` (lossless VP8L only; lossy needs libwebp, e.g. the `webp` crate; feature `webp`), `WebPDecoder` (`has_animation`, `into_frames`), `PngDecoder` (`is_apng`, `apng`), `Limits` (`#[non_exhaustive]`, public `max_image_width`, `max_image_height`, `max_alloc`; defaults no dimension limit and 512 MiB; `max_alloc` non-strict), `error::LimitError` (`ImageError::Limits`): <https://docs.rs/image/0.25.10/image/> |
| S50 | governor 0.10.4 documentation, `RateLimiter` (`keyed`, `check_key` returning `NotUntil`, `retain_recent`): <https://docs.rs/governor/0.10.4/governor/struct.RateLimiter.html> |
| S51 | tower_governor 0.8.0 documentation (axum ^0.8 optional feature; `SmartIpKeyExtractor` reads `x-forwarded-for`, `x-real-ip`, `forwarded`; custom `KeyExtractor`): <https://docs.rs/tower_governor/0.8.0/tower_governor/> |
| S52 | openidconnect 4.1.0 documentation: PKCE, `discover_async`, `Client::new` and endpoint setters, nonce verification, async HTTP client closures, "configure the HTTP client not to follow redirects"; features (`reqwest`, `rustls-tls` default, via `oauth2` 5): <https://docs.rs/openidconnect/4.1.0/openidconnect/> |
| S53 | reqwest 0.13.5 documentation, features `rustls`, `json`, `default-tls`: <https://docs.rs/reqwest/0.13.5/reqwest/> |
| S54 | directories 6.0.0 documentation, `ProjectDirs::from` (returns `None` without a home directory) and `config_dir` per platform: <https://docs.rs/directories/6.0.0/directories/struct.ProjectDirs.html> |
| S55 | cookie 0.18.3 documentation, `PrivateJar` (authenticated encryption assuring confidentiality, integrity and authenticity) and `Key` (`from`: at least 64 bytes, panics otherwise; `try_from`): <https://docs.rs/cookie/0.18.3/cookie/>. axum-extra 0.12.6, `PrivateCookieJar` (features `cookie`, `cookie-private`; key via `FromRef`): <https://docs.rs/axum-extra/0.12.6/axum_extra/extract/cookie/struct.PrivateCookieJar.html> |
| S56 | testcontainers 0.28.0 documentation, `GenericImage::new(name, tag)`, `AsyncRunner::start`: <https://docs.rs/testcontainers/0.28.0/testcontainers/> |
| S57 | k6 v2.4.0 release, 2026-11-12: <https://github.com/grafana/k6/releases>; Grafana k6 documentation, "Thresholds" (`p(95)<200`, tag-scoped thresholds, non-zero exit on failure): <https://grafana.com/docs/k6/latest/using-k6/thresholds/> |
| S58 | Local test on MariaDB 11.8.9, 2026-11-23, reported by the coordinator, on a `utf8mb4_nopad_bin` column with `col COLLATE utf8mb4_uca1400_ai_ci LIKE … ESCAPE '!'`: `'Versão'` LIKE `'%versao%'` = 1; `'ANA SILVA'` LIKE `'%ana s%'` = 1; `'a_b'` LIKE `'%!_%'` = 1; `'axb'` LIKE `'%!_%'` = 0; `'José Ribeiro'` LIKE `'%jose%'` = 1 and `'%ribe%'` = 1; `'Ｊｏｓé'` LIKE `'%jose%'` = 1; `'Straße'` LIKE `'%strasse%'` = 0; `'Straße'` LIKE `'%ße%'` = 1. |
| S59 | windows-sys 0.61.2 documentation, `Win32::Security::Authorization` (`SetNamedSecurityInfoW`, `GetNamedSecurityInfoW`, `SetEntriesInAclW`, `EXPLICIT_ACCESS_W`, `SE_FILE_OBJECT`): <https://docs.rs/windows-sys/0.61.2/windows_sys/Win32/Security/Authorization/index.html> |
| S60 | Rust Blog, "Announcing `async fn` and return-position `impl Trait` in traits", 2023-12-21 (stable in Rust 1.75; such traits are not object-safe and lack dynamic dispatch; a bare `async fn` in a public trait warns because auto-trait bounds such as `Send` cannot be specified; desugar to `fn … -> impl Future<Output = T> + Send`): <https://blog.rust-lang.org/2023/12/21/async-fn-rpit-in-traits/> |
| S61 | cargo-deny `[bans]` configuration (`deny` entries with `wrappers`: the listed crates may depend directly on the banned crate, all transitive dependencies on it are denied; not combinable with `deny-multiple-versions`): <https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html>; cargo-deny configuration, `[graph]` `exclude-dev` (if `true`, every dev-dependency, even of workspace crates, is left out of the graph used by all checks; consulted 2026-11-30): <https://embarkstudios.github.io/cargo-deny/checks/cfg.html>; crates.io API, `cargo-deny` max stable version 0.22.0 on 2026-11-24: <https://crates.io/api/v1/crates/cargo-deny> |
| S62 | MariaDB, "Atomic DDL" (since 10.6.1; atomic: `CREATE TABLE`, `RENAME TABLE`, `CREATE VIEW`, `CREATE SEQUENCE`, `CREATE`/`DROP TRIGGER`, `DROP TABLE` and `DROP VIEW` of one object, `ALTER TABLE`, each either completed or completely reversed; dropping several tables and `DROP DATABASE` only crash-safe; `CREATE OR REPLACE TABLE` only crash-safe before 13.2; `CREATE INDEX` and `GRANT` not listed; works with storage engines that have atomic DDL or can re-execute DROP or RENAME): <https://mariadb.com/docs/server/reference/sql-statements/data-definition/atomic-ddl> |
| S63 | The Cargo Book, `cargo metadata` (JSON format version 1; `packages[].dependencies[].kind` and `resolve.nodes[].deps[].dep_kinds[].kind`: `"dev"`, `"build"`, or `null` for a normal dependency), consulted 2026-11-30: <https://doc.rust-lang.org/cargo/commands/cargo-metadata.html> |
| S64 | The Cargo Book, "Environment variables" (`CARGO_BIN_EXE_<name>`: path of a binary target's executable, set only when building or running an integration test or benchmark; the page does not say whether binaries of other packages are covered) and "Unstable features", artifact dependencies (`-Z bindeps`, nightly only), consulted 2026-11-30: <https://doc.rust-lang.org/cargo/reference/environment-variables.html>, <https://doc.rust-lang.org/cargo/reference/unstable.html#artifact-dependencies> |
| S65 | Local test with cargo-deny 0.22.0 on the planner workspace, 2026-11-30, reported by the coordinator. A direct dependency on `sqlx` added to `planner-business` made `cargo deny check bans` fail with `error[banned]: crate 'sqlx = 0.9.1' is explicitly banned` and `warning[unmatched-wrapper]: direct parent 'planner-business = 0.1.0' of banned crate 'sqlx = 0.9.1' was not marked as a wrapper`. After reverting it, the check accepted `planner-data-mariadb`, a workspace member listed in `wrappers`, as direct parent of `sqlx`, and the indirect path `planner-server` → `planner-data-mariadb` → `sqlx`. |
| S66 | crates.io API, consulted 2026-11-30: `testcontainers` 0.28.0 depends on `bollard` ^0.21.0 with features `buildkit_providerless`, `time` (<https://crates.io/api/v1/crates/testcontainers/0.28.0/dependencies>); `bollard` 0.21.1 feature `buildkit_providerless` enables `tonic` and `bollard-buildkit-proto` (<https://crates.io/api/v1/crates/bollard/0.21.1>); `bollard-buildkit-proto` 0.8.1 depends on `tonic` ^0.14 with default features (<https://crates.io/api/v1/crates/bollard-buildkit-proto/0.8.1/dependencies>); `tonic` 0.14.9 default features include `router` = `dep:axum` (`axum` ^0.8) (<https://crates.io/api/v1/crates/tonic/0.14.9>); `sqlx` 0.9.1 feature `tls-rustls` = `tls-rustls-ring` → `tls-rustls-ring-webpki` → `sqlx-core/_tls-rustls-ring-webpki`, which enables `webpki-roots` ^1 (<https://crates.io/api/v1/crates/sqlx/0.9.1>, <https://crates.io/api/v1/crates/sqlx-core/0.9.1>); `webpki-roots` 1.0.0 to 1.0.12 licensed `CDLA-Permissive-2.0` (<https://crates.io/api/v1/crates/webpki-roots>). |
| S67 | cargo-deny `[licenses]` configuration (`allow`: the licences explicitly allowed; a crate fails when none of them satisfies its licence expression; SPDX short identifiers), consulted 2026-11-30: <https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html> |
| S68 | MariaDB, "DO" (executes the expressions and returns no result), consulted 2026-11-30: <https://mariadb.com/docs/server/reference/sql-statements/stored-routine-statements/do> |
| S69 | The Cargo Book, "The rust-version field" (a bare version number with at least one component; on an unsupported toolchain Cargo reports an error for all targets of the package; opt-out with `--ignore-rust-version`) and "Workspaces", `[workspace.package]` (`edition` and `rust-version` among the inheritable keys; inherited with `{key}.workspace = true`), consulted 2026-11-30: <https://doc.rust-lang.org/cargo/reference/rust-version.html>, <https://doc.rust-lang.org/cargo/reference/workspaces.html#the-package-table> |
| S70 | Clippy documentation, "Lint Configuration", `msrv` ("The minimum rust version that the project supports. Defaults to the `rust-version` field in `Cargo.toml`"), consulted 2026-11-30: <https://doc.rust-lang.org/clippy/lint_configuration.html#msrv> |
| S71 | Rust release channel manifest for 1.100.0 published (`channel-rust-1.100.0.toml.sha256`), consulted 2026-11-30: <https://static.rust-lang.org/dist/channel-rust-1.100.0.toml.sha256>; Docker Hub, official image `rust`, tag `1.100.0-slim-trixie` (last updated 2026-11-28): <https://hub.docker.com/_/rust/tags?name=1.100.0-slim-trixie> |
| S72 | MariaDB, "PCRE - Perl Compatible Regular Expressions" (MariaDB uses PCRE2; by default `^` and `$` mean `\A`, `\Z` and `\z`; `\Z` also matches before a newline at the end of the subject, `\z` only at the end; `(?s)` dotall mode, dot matches newline characters; negative look-ahead `(?!…)`; backslashes in patterns doubled unless `NO_BACKSLASH_ESCAPES`), consulted 2026-11-30: <https://mariadb.com/docs/server/reference/sql-functions/string-functions/regular-expressions-functions/pcre> |
| S73 | MariaDB, "Data Type Storage Requirements" (`TEXT` len + 2 bytes, `MEDIUMTEXT` len + 3 bytes, len = the actual length in bytes of the value), "TEXT" and "MEDIUMTEXT" (maximum 65,535 and 16,777,215, "less if the value contains multi-byte characters"; the length prefix counts bytes), "VARCHAR" (M is the maximum length in characters), consulted 2026-11-30: <https://mariadb.com/docs/server/reference/data-types/data-type-storage-requirements>, <https://mariadb.com/docs/server/reference/data-types/string-data-types/text>, <https://mariadb.com/docs/server/reference/data-types/string-data-types/mediumtext>, <https://mariadb.com/docs/server/reference/data-types/string-data-types/varchar> Consulted again 2026-12-07, "Data Type Storage Requirements": `DATETIME` 8 bytes; microseconds add 0 bytes at precision 0, 1 at 1–2, 2 at 3–4, 3 at 5–6. |
| S74 | Local test on MariaDB 11.8.9 (dev container), 2026-11-30, reported by the coordinator: `CONCAT('abc',CHAR(10)) REGEXP '^[a-z]+$'` = 1; `'abc' REGEXP '(?-i)(?s)^[a-z]+(?!.)'` = 1; the same pattern on `'abc'` followed by a newline = 0, on `'ABC'` = 0, and on a value with a newline in the middle = 0. |
| S75 | MariaDB, "CREATE TABLE", PRIMARY KEY (a name given for the index is ignored; the name of the index is always `PRIMARY`), consulted 2026-11-30: <https://mariadb.com/docs/server/reference/sql-statements/data-definition/create/create-table> |
| S76 | tpl v0.1.3, consulted 2026-11-30: GitHub release `v0.1.3`, published 2026-11-06, the latest release on that date; assets `tpl-v0.1.3-x86_64-unknown-linux-musl.tar.gz`, `tpl-v0.1.3-aarch64-unknown-linux-musl.tar.gz`, `tpl-v0.1.3-x86_64-apple-darwin.tar.gz`, `tpl-v0.1.3-aarch64-apple-darwin.tar.gz`, `tpl-skill-v0.1.3.tar.gz` and `SHA256SUMS`, which covers every archive; archives not signed (<https://github.com/FlavioCFOliveira/tpl/releases/tag/v0.1.3>). README: the four targets, manual install verified with `sha256sum -c`, MiniJinja templates under `.tpl/templates/`, MIT licence (<https://github.com/FlavioCFOliveira/tpl>). No Windows asset. |
| S77 | `tpl help --format json` of the installed tpl 0.1.3, 2026-11-30: `init` (creates `.tpl/.cfg` at mode 0600, `.tpl/.gitignore`, `.tpl/templates/`); `schema` (read-only session, every query a `SELECT` against `INFORMATION_SCHEMA`); `schema dump` (whole database as one JSON document, read back by `render --context`; `--direct` reads the database even when cached; `--no-cache` stores nothing in the cache); `render` (one template per run, output on stdout; `--context PATH` reads a dump, uses no database entry and no cache, excludes `-d` and `--direct`; `--table`; `--set KEY=VALUE` adds a string variable; exit 65 on a syntax, render or malformed-context error, 66 on a missing template or object); `version` (prints `tpl <version>`); context variables `database`, `table`, `vars`, `tpl`, `now` (render time); the documented template filters and functions (registered and inherited), none of which parses JSON. |
| S78 | tpl specification at tag `v0.1.3`, consulted 2026-11-30: `specification/context-document.md` (`database.server` = `version`, `series`, `standing`; column `length` = character maximum length, octet length not carried; `ENUM` `values` in declaration order; `now` the only documented source of run-to-run variation) and `specification/catalogue-coverage.md` (table counters, sizes, timestamps, `AUTO_INCREMENT` value and index cardinality not carried; `CHECK` constraints carried as `name`, `level`, `clause`; triggers, views and routines carry `definer`, `sql_mode`, `collation_connection`): <https://github.com/FlavioCFOliveira/tpl/tree/v0.1.3/specification> |
| S79 | Local test with tpl 0.1.3 on MariaDB 11.8.9 (dev container), 2026-11-30, on the central schema built by the catalogue: `schema dump --direct --no-cache` writes `{"schema_version":1,"source":"server","data":{"database":…}}` with `server.version` `11.8.9-MariaDB-ubu2404`; two such dumps are byte-identical; `CHECK` clauses are SQL text as normalised by the server (``"`is_admin` in (0,1)"``); a `utf8mb4` `TEXT` column has `length` 65535; `render --context` succeeds in a `.tpl` project with no `.cfg`; a template imports another template of `.tpl/templates/` with `{% import %}`; `--table` naming a table absent from the context exits 66. |
| S80 | The Cargo Book, "Build Scripts" (outputs in `OUT_DIR`, no file modified outside it; `rerun-if-changed` on a directory scans the whole directory; a non-zero exit halts the build and shows the script's output), consulted 2026-11-30: <https://doc.rust-lang.org/cargo/reference/build-scripts.html> |
| S81 | MariaDB, "UPDATE" (single-table syntax; "The `RETURNING` clause is available from MariaDB 13.0"), consulted 2026-11-30: <https://mariadb.com/docs/server/reference/sql-statements/data-manipulation/changing-deleting-data/update> |
| S82 | testcontainers 0.28.0 documentation, `ContainerAsync` ("Containers have a custom destructor that removes them as soon as they go out of scope") and `ImageExt::with_label` ("Adds the specified label to the container"; `org.testcontainers.*` keys reserved), consulted 2026-11-30: <https://docs.rs/testcontainers/0.28.0/testcontainers/core/struct.ContainerAsync.html>, <https://docs.rs/testcontainers/0.28.0/testcontainers/core/trait.ImageExt.html> |
| S83 | The Rust Reference, "Static items" ("Static items do not call `drop` at the end of the program"), consulted 2026-11-30: <https://doc.rust-lang.org/reference/items/static-items.html> |
| S84 | Local test with cargo 1.100.0 and cargo-deny 0.22.0, 2026-12-01, run by the technical writer on a throwaway package outside the repository: with build-dependencies `brotli` =9.1.3 and `flate2` =1.1.11 and dev-dependencies `insta` =1.49.0, `html5ever` =0.40.1, `markup5ever_rcdom` =0.40.1, `criterion` =0.8.2, `dhat` =0.3.3 and `tower` =0.5.3 (feature `util`), `cargo deny check licenses` with the `[graph]` and `[licenses]` sections of the planner `deny.toml` reported `licenses ok`; a test crate with `#![deny(unsafe_code)]` and `#[global_allocator] static ALLOC: dhat::Alloc = dhat::Alloc;` compiled, and a dhat testing-mode profiler counted one allocation for one `Vec::with_capacity`. |
| S85 | W3C, Content Security Policy Level 3, Working Draft 27 October 2026, consulted 2026-12-01: §6.1.13 `style-src` (inline style blocks and style attributes blocked unless `'unsafe-inline'`, a nonce or a hash allows them; CSSOM `cssText` setters and `insertRule` listed among the CSS algorithms gated on `'unsafe-eval'`, with "This needs to be better explained", w3c/webappsec-csp issue #212), §6.1.10 `script-src` (`eval()` and `Function()` gated on `'unsafe-eval'`; inline scripts and event handlers on `'unsafe-inline'`), §6.1.3 `default-src` (fallback), §6.1.15 `style-src-attr` (governs style attributes), §6.3.1 `base-uri` (restricts the URLs of a `base` element; no restriction when absent), §6.4.1 `form-action` (restricts the targets of form submissions), §6.4.2 `frame-ancestors` (does not fall back to `default-src`; ignored in a policy delivered by a `meta` element); §6.1.3: `default-src` is the fallback of the fetch directives: <https://www.w3.org/TR/2026/WD-CSP3-20261027/> |
| S86 | htmx 4 documentation, consulted 2026-12-01 (current release 4.0.2; npm `htmx.org` dist-tags `latest` 2.0.11, `next` 4.0.2): Documentation, "Attribute Inheritance" (explicit in 4.0 with the `:inherited` modifier), "Adding Your Own Headers", "CSP Options" › "htmx & Eval" (`new Function()` only for event filters, `hx-on`, and values starting with `js:` or `javascript:`; without them `unsafe-eval` can be omitted), "CSP & Inline Styles" (indicator CSS through Constructable Stylesheets, "not subject to `style-src` CSP restrictions"), "CSRF Prevention" (`hx-headers:inherited` on `html` or `body`), config `implicitInheritance` (default `false`), "HTTP Response Code Handling" (every response swapped except 204 and 304; 4xx and 5xx swapped in 4.0), request headers (`HX-Request` always `"true"`); response headers `HX-Redirect` and `HX-Retarget`; reference pages `HX-Redirect` (redirect with a full page load; response headers not processed on 3xx, return 2xx) and `HX-Retarget` (overrides the target of the swap, replacing `hx-target`; evaluated after the response is received, before swapping): <https://four.htmx.org/reference/headers/HX-Redirect.md>, <https://four.htmx.org/reference/headers/HX-Retarget.md> and caching (`Vary: HX-Request` when a URL renders a page or a fragment by that header): <https://four.htmx.org/docs.md>; `htmx.config.includeIndicatorCSS` (default `true`; disabled with `<meta name="htmx-config" content="includeIndicatorCSS:false">`; the styles hide `indicatorClass` content until `requestClass` marks it active): <https://four.htmx.org/reference/config/htmx-config-includeIndicatorCSS.md>; `hx-headers` reference (not inherited by default, `:inherited` applies it to a subtree; value is JSON and not computed unless prefixed `js:` or `javascript:`): <https://four.htmx.org/reference/attributes/hx-headers.md>; "What's New in htmx 4" (`allowEval` removed; revert of explicit inheritance with `htmx.config.implicitInheritance = true`): <https://four.htmx.org/migration-guide-htmx-4/> |
| S87 | Inspection of npm packages, 2026-12-01, by the technical writer: `htmx.org` 4.0.2 `dist/htmx.js` (`this.version = '4.0.2'`; `#executeJavaScript`, the only caller of the `Function` and `AsyncFunction` constructors, is reached from `js:`/`javascript:` request actions, a `js:` `hx-confirm`, `hx-trigger` event filters, `hx-on` handlers and `js:` attribute objects; other attribute objects are parsed by `HCON.parse`; `usesQueryParams = /GET|DELETE/.test(method)`: the values of a `GET` or `DELETE` request are appended to the URL's query string, and the enclosing form is included only when the element is the form itself; the vendored `crates/planner-web/assets/vendor/htmx-4.0.2.min.js` has the same SHA-256 as the package's `dist/htmx.min.js`; the `meta[name="htmx-config"]` content is merged into `htmx.config` at initialisation; the indicator stylesheet, `.htmx-indicator{opacity:0;visibility: hidden} .htmx-request .htmx-indicator, .htmx-request.htmx-indicator{opacity:1;visibility: visible;transition: opacity 200ms ease-in}`, is built with `new CSSStyleSheet()` and `replaceSync` only when `includeIndicatorCSS !== false`; defaults `indicatorClass` `htmx-indicator`, `requestClass` `htmx-request`): <https://registry.npmjs.org/htmx.org/-/htmx.org-4.0.2.tgz>; `sortablejs` 1.15.7 `Sortable.js` (`supportCssPointerEvents` sets `el.style.cssText = 'pointer-events:auto'`; the `css()` helper sets `style[prop]`; when that test is false, `_hideGhostForTarget` sets the ghost's `display` to `none` while the drop target is located): <https://registry.npmjs.org/sortablejs/-/sortablejs-1.15.7.tgz> |
| S88 | Documentation consulted 2026-12-01: dhat 0.3.3 (`dhat::Alloc` as `#[global_allocator]`; `Profiler::builder().testing()` and `HeapStats::get`; "`dhat` will panic if more than one `Profiler` is running at a time"; profiling slows the program): <https://docs.rs/dhat/0.3.3/dhat/>; tower 0.5.3 `ServiceExt` ("Available on crate feature `util` only"; `oneshot`): <https://docs.rs/tower/0.5.3/tower/trait.ServiceExt.html>; insta 1.49.0 (snapshot testing; `.snap` files in a `snapshots` folder next to the test; `INSTA_UPDATE` `auto` = `no` in CI): <https://docs.rs/insta/1.49.0/insta/>; crates.io description of `markup5ever_rcdom`: "Basic, unsupported DOM structure for use by tests in html5ever/xml5ever": <https://crates.io/api/v1/crates/markup5ever_rcdom> |
| S89 | Local test on MariaDB 11.8.9 (container `mariadb:11.8` of `planner-testkit`), 2026-12-01, run by the technical writer, read-only `SELECT` over literal rows whose text columns are `utf8mb4_nopad_bin`: `ORDER BY COALESCE(displayname, name, CONCAT('User #', id)) COLLATE utf8mb4_uca1400_ai_ci, id` ordered (id, display) as `(2, 'Álvaro')`, `(4, 'ana')`, `(9, NULL)`, `(12, 'user #9')`, `(5, 'Vasco')`, `(3, 'Zita')`: the user with neither value sorts as `User #9`, ties with `user #9` broken by id, and `COALESCE(displayname, name)` returns `NULL` for it. |
| S90 | RFC 9110, HTTP Semantics, consulted 2026-12-01: §15.5.2 401 Unauthorized ("The server generating a 401 response MUST send a WWW-Authenticate header field (Section 11.6.1) containing at least one challenge applicable to the target resource"); §11.6.1 WWW-Authenticate; §15.4.4 303 See Other (applicable to any method, primarily to redirect the output of a POST; the user agent retrieves the `Location` URI with GET or HEAD); §15.5.9 408 Request Timeout ("the server did not receive a complete request message within the time that it was prepared to wait"); §15.5.14 413 Content Too Large (the request content is larger than the server is willing or able to process): <https://www.rfc-editor.org/rfc/rfc9110> |
| S91 | RFC 9111, HTTP Caching, consulted 2026-12-01: §5.2.2.5 `no-store` response directive (a cache MUST NOT store any part of either the immediate request or the response and MUST NOT use the response to satisfy any other request; applies to private and shared caches; not a reliable privacy mechanism): <https://www.rfc-editor.org/rfc/rfc9111#section-5.2.2.5> |
| S92 | Inspection of the npm package `htmx.org` 4.0.2, 2026-12-01, by the technical writer: `dist/htmx.js` (`this.version = '4.0.2'`) sends `HX-Current-URL: location.href` with every request (`#createCoreHeaders`); after a response it reads the `HX-*` headers and, when `HX-Redirect` is present, sets `location.href` to it and returns before any swap, with no test of the status (`#handleHeadersAndMaybeReturnEarly`); its `dist/htmx.min.js` has the SHA-256 of the vendored `crates/planner-web/assets/vendor/htmx-4.0.2.min.js`: <https://registry.npmjs.org/htmx.org/-/htmx.org-4.0.2.tgz> |
| S93 | RustSec advisory RUSTSEC-2023-0071, consulted 2026-12-02: package `rsa`; "Marvin Attack: potential key recovery through timing sidechannels"; "Due to a non-constant-time implementation, information about the private key is leaked through timing information which is observable over the network. An attacker may be able to use that information to recover the key."; patched `>= 0.10.0`; aliases CVE-2023-49092, GHSA-c38w-74pg-36hr, GHSA-4grx-2x9w-596c; CVSS 3.1 5.9 (`AV:N/AC:H/PR:N/UI:N/S:U/C:H/I:N/A:N`): <https://rustsec.org/advisories/RUSTSEC-2023-0071.html>, <https://github.com/rustsec/advisory-db/blob/main/crates/rsa/RUSTSEC-2023-0071.md>. crates.io API, consulted 2026-12-02: `rsa` 0.10.0 published 2026-11-08; `openidconnect` max version 4.1.0, whose dependency on `rsa` is `^0.9.2` (not optional): <https://crates.io/api/v1/crates/rsa/versions>, <https://crates.io/api/v1/crates/openidconnect/4.1.0/dependencies>. The workspace `Cargo.lock` resolves `rsa` 0.9.10. |
| S94 | cargo-deny 0.22.0 documentation, `[advisories]` › `ignore` (entries as an advisory id, or a table `{ id, reason }` with optional `expiry`; an ignored advisory is treated as a note), consulted 2026-12-02 at tag `0.22.0`: <https://github.com/EmbarkStudios/cargo-deny/blob/0.22.0/docs/src/checks/advisories/cfg.md> |
| S95 | MariaDB, "InnoDB Lock Modes", consulted 2026-12-02 (no version label; the page describes `innodb_snapshot_isolation=ON` as the default from MariaDB 11.8): UPDATE, DELETE and locking reads "lock each index record that InnoDB visits, before the WHERE condition is checked for that record"; "A condition on a column that isn't indexed doesn't reduce the number of records that are visited and locked"; with REPEATABLE READ or SERIALIZABLE the locks on all visited records are kept until the transaction ends; a lock on an index record is also held on the gap before it, "so that another transaction cannot insert a new index record in the gap"; MariaDB does not relax gap locking for unique indexes; "Unlike a plain SELECT, which reads a consistent snapshot of the data, these statements operate on the latest version of each record." Grant rules: "An X lock is not granted if any other lock (X, S, IX, IS) is held"; "An S lock is not granted if an X or IX lock is held". The page does not cover insert intention locks, deadlocks or foreign-key checks: <https://mariadb.com/docs/server/server-usage/storage-engines/innodb/innodb-lock-modes> |
| S96 | MySQL 8.4 Reference Manual, §17.7.3 "Locks Set by Different SQL Statements in InnoDB", consulted 2026-12-02. MySQL documentation: these statements are not confirmed in the MariaDB documentation; the foreign-key S lock and the `INSERT` lock are confirmed on MariaDB 11.8.9 by local test [S101]. A foreign-key check by an insert, update or delete "sets shared record-level locks on the records that it looks at to check the constraint", also when the constraint fails; a locking read, UPDATE or DELETE sets record locks on every index record scanned, and without a suitable index "every row of the table becomes locked"; `INSERT` sets an exclusive index-record lock on the inserted row, "not a next-key lock (that is, there is no gap lock)", preceded by an insert intention gap lock; a duplicate-key error sets a shared lock on the duplicate index record, which can deadlock concurrent inserts: <https://dev.mysql.com/doc/refman/8.4/en/innodb-locks-set.html> |
| S97 | MariaDB, "SET TRANSACTION", consulted 2026-12-02: REPEATABLE READ is the default isolation level for InnoDB; "All consistent reads within the same transaction read the snapshot established by the first read"; locking reads, UPDATE and DELETE lock the scanned index range with gap or next-key locks unless the search is unique; MariaDB does not relax gap locking for unique indexes: <https://mariadb.com/docs/server/reference/sql-statements/administrative-sql-statements/set-commands/set-transaction> |
| S98 | MySQL 8.4 Reference Manual, §17.7.5.1 "An InnoDB Deadlock Example", consulted 2026-12-02. MySQL documentation; no MariaDB page found with an equivalent example. The waits it relies on follow from the MariaDB lock grant rules [S95] ("An X lock is not granted if any other lock (X, S, IX, IS) is held"). Two clients each hold S (`FOR SHARE`) on a row the other then updates; each `UPDATE` requests X on a row the other holds S, the wait is circular, and InnoDB rolls back one transaction with error 1213: <https://dev.mysql.com/doc/refman/8.4/en/innodb-deadlock-example.html> |
| S99 | crates.io API and published manifests, consulted 2026-12-02: `axum-extra` 0.12.6 (`MIT`; features `cookie` = `dep:cookie`, `cookie-private` = `cookie`, `cookie?/private`; optional dependency `axum` 0.8.9, `default-features = false`); `axum` 0.8.9 (`MIT`; feature `multipart` = `dep:multer`, `multer` ^3.0.0); `tokio` 1.54.1 (`MIT`; feature `time`); `http-body` 1.1.0 (`MIT`), the latest stable release; `time` 0.3.55 (`MIT OR Apache-2.0`): <https://crates.io/api/v1/crates/{name}>, <https://crates.io/api/v1/crates/{name}/{version}/dependencies> |
| S100 | Local test, 2026-12-02, by the technical writer: `cargo deny check licenses bans` (cargo-deny 0.22.0, `[graph] all-features = true`) on the workspace with the `planner-web` dependencies of [architecture.md](architecture.md#decisions) A13 reports `bans ok, licenses ok`. |
| S101 | Local test on MariaDB 11.8.9, 2026-12-02, REPEATABLE READ, recorded in rmp task #181 (TEST comment 662): (a) while one transaction holds an uncommitted `INSERT` on a child table, the referenced parent row carries an S record lock, not a gap lock (`lock mode S locks rec but not gap`); a concurrent `SELECT … FOR UPDATE` on that parent row waits until error 1205, `LOCK IN SHARE MODE` on it is granted at once; (b) the uncommitted `INSERT` holds X on the new row without a gap lock (`lock_mode X locks rec but not gap`; inserts by another session into the gaps on either side are granted at once), and an `INSERT` into a gap covered by another session's next-key lock waits with `lock_mode X locks gap before rec insert intention waiting` until error 1205. |
| S102 | cargo-deny bans diagnostics, consulted 2026-12-02 (no version label): `unused-wrapper` "A crate in `bans.deny` used a wrapper that was not matched"; `unmatched-wrapper` "A crate in `bans.deny` had one or more wrappers crates, but a crate not in that list had a direct dependency": <https://embarkstudios.github.io/cargo-deny/checks/bans/diags.html> |
| S103 | Inspection of the vendored `crates/planner-web/assets/vendor/htmx-4.0.2.min.js` (SHA-256 `fd25ba3fe5e44768756f23862a6daa4f928192199a121e825e882e719bc8aabd`, the package's `dist/htmx.min.js` [S87]), 2026-12-03, by the technical writer: config default `defaultSettleDelay:1`, overridable by the `meta[name="htmx-config"]` content merged at initialisation; in the swap, the settle delay is `swapSpec.settle ?? config.defaultSettleDelay`, and the settle step runs only when that delay is truthy; the settle step, for every element of the new content whose `id` and tag match an element of the swapped target, copies the attributes `class`, `style`, `width` and `height` from the old element with `setAttribute` (or removes them when the old element lacks them); at request start, `requestClass` is added to the elements that `hx-indicator` resolves, or to the source element when it has none. The official documentation gives only the default of 1 ms [S86]; the behaviour at 0 is not confirmed in the official documentation. |
| S104 | `@tabler/core` 1.8.0, consulted 2026-12-03: npm registry (`dist-tags` `latest` 1.8.0, published 2026-12-01; licence `MIT`; dependency `@popperjs/core` ^2.11.8; tarball SHA-512 integrity `sha512-WOO3RCmKrmwkLPv4klECnWJgz5/7CjuIBm2FAp7c8I9UUNmlF4lwBSyq8Dx6E4E96qm+gVzYCZMP0nYcyR3WNw==`): <https://registry.npmjs.org/@tabler/core>; GitHub release `@tabler/core@1.8.0`, 2026-12-01, the latest release: <https://github.com/tabler/tabler/releases>. Inspection of the package by the technical writer: `README.md` ("Bootstrap 5 ships inside the package"; "The JavaScript bundle includes Bootstrap, so you don't need to install it separately"; browser floor Chrome and Edge 123, Firefox 128, Safari 17.5, from `light-dark()`, `color-mix()`, `:has()` and `@property` used without fallback; `tabler-theme.js` described as standalone); `scss/bootstrap/` and `js/src/bootstrap/` hold Bootstrap's sources in modified form (TypeScript, extra components `nav-overflow` and `toggler`), and `js/src/bootstrap/base-component.ts` and `dist/js/tabler.js` declare `VERSION = '5.3.8'`; `dist/js/tabler.js` contains Popper (`createPopper`); `dist/js/tabler.js` and `dist/js/tabler.min.js` contain no `new Function`, no `eval(`, no `<style>` creation, no `insertRule`, and one `setAttribute("style", …)` (restoring a saved inline style in a component's `dispose`); `dist/css/tabler.min.css` (SHA-256 `7a66d4d69373c2f9cf5f04911115f951eb7e4d45bcf75b620c68cccaa358b734`) declares `--tblr-font-sans-serif: system-ui, -apple-system, BlinkMacSystemFont, San Francisco, Segoe UI, Roboto, Helvetica Neue, sans-serif`, has no `@font-face` and no `@import`, and has 32 `url("data:image/svg+xml…")` values (form check, select, validation, close-button, navbar-toggler, number-input and file icons; 10 in `background-image`, 6 in `mask-image`, the rest in custom properties); `[data-bs-theme=dark]` sets `color-scheme: dark`, colours resolve through `light-dark()`, and `@media print` sets `color-scheme: light`; `dist/js/tabler.min.js` SHA-256 `b4b8fafba9edd86c91c9ceee7299f2c6c05b5d56085369237609ac53d5f2f87f`; Sass default `$font-google: null`. Dark-mode surfaces and border in `dist/css/tabler.min.css`: `--tblr-bg-surface: light-dark(var(--tblr-bg-surface-primary), var(--tblr-gray-800))`, `--tblr-gray-800: oklch(26.86% 0 0deg)`, `--tblr-gray-900: oklch(20.46% 0 0deg)`, `--tblr-body-bg-rgb: 23, 23, 23` (dark), `--tblr-body-color-rgb: 229, 229, 229` (dark), `.card` `--tblr-card-bg: var(--tblr-bg-surface)`, `.table` `--tblr-table-bg: transparent`, `--tblr-border-width: 1px`, `.badge` `border: var(--tblr-border-width) var(--tblr-border-style) transparent`. `.badge` also declares `--tblr-badge-padding-x: 0.5em`, `--tblr-badge-padding-y: 0.25em`, `--tblr-badge-font-size: 0.85714285em`, `--tblr-badge-line-height: 1`, `display: inline-flex`, `align-items: center`, `padding: var(--tblr-badge-padding-y) var(--tblr-badge-padding-x)`, `overflow: hidden`, `font-size: var(--tblr-badge-font-size)`, `line-height: var(--tblr-badge-line-height)`, `letter-spacing: 0.04em`; `.badge-pill` `border-radius: var(--tblr-border-radius-pill)`, `--tblr-border-radius-pill: calc(100rem * var(--tblr-border-radius-scale, 1))`; no `html` or `:root` rule sets `font-size`; `summary{display:list-item;cursor:pointer}`; no selector names a tree; `.progress` `--tblr-progress-height: 0.5rem`, `display: flex`, `width: 100%`; `.progress-sm` `--tblr-progress-height: 0.25rem`; `--tblr-border-color: light-dark(var(--tblr-gray-200), var(--tblr-gray-700))`; `.empty` and `.empty-title` declared. The preview <https://preview.tabler.io/> (consulted 2026-12-03) loads no web font, and contains inline `<script>` and `<style>` elements and `style` attributes (avatar `background-image`, progress-bar `width`). npm `bootstrap` `latest` 5.3.9; 5.3.8 published 2025-08-26: <https://registry.npmjs.org/bootstrap> |
| S105 | Tabler documentation, consulted 2026-12-03 (examples load `@tabler/core@1.8.0`): "Color modes" (`<html data-bs-theme="dark">` forces dark mode; `tabler-theme.js` reads the choice from a URL parameter or storage, and "a stored choice or URL parameter" replaces a server-rendered attribute): <https://docs.tabler.io/ui/getting-started/color-modes>; "Color check" › "Input color picker" ("For a free choice of color, use the native `color` input. Tabler styles it to match the other form controls."; `<input type="color" class="form-control form-control-color" …>` in a `mb-3` block with a `form-label`): <https://docs.tabler.io/ui/forms/color-check> |
| S106 | `@tabler/icons-sprite` 3.55.0, consulted 2026-12-03: npm `latest` 3.55.0, published 2026-12-01, licence `MIT`: <https://registry.npmjs.org/@tabler/icons-sprite>; GitHub release `v3.55.0`: <https://github.com/tabler/tabler-icons/releases>. Package inspection by the technical writer: `README.md` (reference an icon "by its name prefixed with `tabler-`", `<use xlink:href="path/to/tabler-sprite.svg#tabler-activity" />`; `tabler-sprite.svg` = outline icons, 2 px stroke); `dist/tabler-sprite.svg` 2,088,870 bytes, 5,525 `<symbol>` elements, SHA-256 `06f8d056f6d1e4aab34c553c09a7e693ba5bba7bbc50e8b00eb4e1735ba7d21c`. `@tabler/icons-webfont` 3.55.0: `dist/tabler-icons.min.css` (255,164 bytes) declares 49 `@font-face` rules whose `src` is a relative `./fonts/tabler-icons.<group>.woff2?h<hash>` URL |
| S107 | Inter, consulted 2026-12-03: GitHub release `v4.1`, 2024-11-16, the latest release; repository licence `OFL-1.1` (SIL Open Font License 1.1): <https://github.com/rsms/inter/releases>, <https://github.com/rsms/inter/blob/master/LICENSE.txt> |
| S108 | W3C, Content Security Policy Level 3, Working Draft 27 October 2026, consulted 2026-12-03: §6.1.15 `style-src-attr` ("governs the behaviour of style attributes"); §6.8.2 (inline check type "style attribute" → `style-src-attr`, "style" → `style-src-elem`); §6.8.3 fallback lists (`style-src-attr` → `style-src` → `default-src`; `style-src-elem` → `style-src` → `default-src`); §6.1.13 (CSSOM `cssText` setters and `insertRule` listed under `style-src`); §6.1.6 `img-src` (requests whose destination is "image"); §6.7.2.8 (`'self'` matches only a same-origin URL or the same host over an upgraded scheme; "in order to allow a resource from a non-HTTP(S) scheme, it has to be either explicitly specified … or the protected resource must be loaded from the same scheme"): <https://www.w3.org/TR/2026/WD-CSP3-20261027/> |
| S109 | WHATWG Fetch Standard, Last Updated 30 November 2026, consulted 2026-12-03: destination table, "image" → `img-src`: "HTML's `<img src>`, `/favicon.ico` resource, SVG's `<image>`, CSS' `background-image`, CSS' `cursor`, CSS' `list-style-image`, …"; "font" → `font-src`: "CSS' `@font-face`": <https://fetch.spec.whatwg.org/#concept-request-destination> |
| S110 | MDN browser-compat-data 8.1.11 (2026-11-26), consulted 2026-12-03: `Content-Security-Policy` `style-src-attr` supported since Chrome 75, Edge 79, Firefox 108, Safari 15.4: <https://github.com/mdn/browser-compat-data> (`http.headers.Content-Security-Policy.style-src-attr`) |
| S111 | WHATWG HTML Standard, Last Updated 2 December 2026, consulted 2026-12-03, §4.10.5.1.15 Color state (`type=color`): "there is always a CSS color picked, and there is no way for the end user to set the value to the empty string"; value sanitization runs "update a color well control color": a value that fails to parse becomes opaque black; without `alpha` and with `colorspace` in its default Limited sRGB state, the value is serialised with HTML-compatible serialization: <https://html.spec.whatwg.org/multipage/input.html#color-state-(type=color)>. CSS Color Module Level 4, Editor's Draft, consulted 2026-12-03, §16.2.1: HTML-compatible serialization of an opaque 8-bit sRGB colour is "#" followed by the red, green and blue components as two-digit hexadecimal, "using ASCII lower hex digits": <https://drafts.csswg.org/css-color-4/#serializing-sRGB-values> |
| S112 | askama 0.16.1 source `src/filters/escape.rs`, consulted 2026-12-03: the `Html` escaper, "Escape characters in a safe way for HTML texts and attributes", replaces `"`, `&`, `'`, `<`, `>` with `&#34;`, `&#38;`, `&#39;`, `&#60;`, `&#62;`; the escaper is inferred from the template's file extension: <https://static.crates.io/crates/askama/askama-0.16.1.crate>, <https://askama.rs/en/stable/creating_templates.html> |
| S113 | `@tabler/icons` 3.55.0, consulted 2026-12-03: npm `latest` 3.55.0, published 2026-12-01, licence `MIT`, tarball SHA-256 `3691110196cacc12039008244534389efe2e00b89e7127505d887bf1140bec7e`: <https://registry.npmjs.org/@tabler/icons>. Package inspection by the technical writer: `README.md` ("All icons are plain SVG files, so you can use them as an `<img>` source, as a CSS `background-image`, or inline"; "designed on a 24x24 grid with a 2px stroke"; `icons/outline/*.svg` and `icons/filled/*.svg`); outline files set `stroke="currentColor"`, filled files `fill="currentColor"`, on the root `<svg>`. SHA-256 of the files used: `outline/check.svg` `012d69548a769f4287e0af4c535b2cdf6e40457651de8078c4e588f0488952d6`, `outline/x.svg` `445e1b53563ad7e089f94dee923c2ef3444c63d45294a733687471a76a3c3b8d`, `outline/minus.svg` `cf4f0524ab16cd0a8db04fa9f35a2e419fb4a41808d739938848b6e77ce39026`, `outline/plus.svg` `c273c746b4db19bebe87aaad5142f649c8e60cecfeb63d457ad4633d9907d17d`, `outline/chevron-down.svg` `a3a801faaeeb084e8a96897a5e2f355870b861e9606a1b50a89011b2718cc322`, `outline/chevron-up.svg` `b832f0550c1d0ea213538fb55d1849e080a0c5e9c86063913b061d81b41fe31c`, `outline/chevron-left.svg` `55836d95fec17c6eaafa376b1c203c79fd04baf32fe1cd528a6df6884e16e866`, `outline/chevron-right.svg` `0142561fc2fd1b6a18b2cb0c08959b6037643aecf6adc6612aefe16ec4f39f0f`, `outline/menu-2.svg` `a7630e8fc37c090e8d665c8739ea838566db4bcf79c7710a554ace3bf4733e04`, `outline/file.svg` `5bc2f4793403e41bb0b0fa160d82f150199d8d0f97bbc6b4d4ca52227dc55984`, `outline/selector.svg` `baf3342677bf210930a5b3877a35bfefe9cdd1e2bad5b6c9ffb80ff65e8b2318`, `filled/point.svg` `bd1ac7977b268bd27d5f3a280abf03a7873cf6615f6dde182ea8362157e0c618` |
| S114 | W3C, CSS Masking Module Level 1, Candidate Recommendation Draft 5 August 2021, consulted 2026-12-03: `mask-mode` `match-source`: for a `mask-image` of type `<image>`, "the alpha values of the mask layer image should be used as the mask values"; "User agents must use the potentially CORS-enabled fetch method defined by the [FETCH] specification for all `<mask-source>`, `<clip-source>` and `<image>` values on the `mask-image`, `mask-border-source` and `clip-path` properties", in "Anonymous" mode; the destination of that fetch is not stated: <https://www.w3.org/TR/2021/CRD-css-masking-1-20210805/> |
| S115 | GitLab Docs, "Labels" › "Scoped labels" (Premium, Ultimate), consulted 2026-12-03, no page version shown: "A scoped label uses a double-colon (`::`) syntax in its title, for example: `workflow::in-review`"; the page states no visual styling. Image `labels_key_value_v13_5.png`, alt text "A list of scoped labels", SHA-256 `9f353c4d1e863d2ac8ade3248507fee7c2f4dc2304214ebf158d717e67aaea92`; inspection by the technical writer: each label is one rounded pill, the key on the label colour in white text, the value on a white background in the label colour with a border in the label colour, no gap between the parts: <https://docs.gitlab.com/user/project/labels/#scoped-labels>, <https://docs.gitlab.com/user/project/img/labels_key_value_v13_5.png> |
| S116 | W3C, Web Content Accessibility Guidelines (WCAG) 2.2, W3C Recommendation 12 December 2024, consulted 2026-12-03: "relative luminance", sRGB: L = 0.2126 * R + 0.7152 * G + 0.0722 * B, each channel "if RsRGB <= 0.04045 then R = RsRGB/12.92 else R = ((RsRGB+0.055)/1.055) ^ 2.4", RsRGB = R8bit/255; "contrast ratio": "(L1 + 0.05) / (L2 + 0.05)", L1 the lighter; SC 1.4.3 Contrast (Minimum), text "at least 4.5:1"; SC 1.4.11 Non-text Contrast, "at least 3:1 against adjacent color(s)" for graphical objects: <https://www.w3.org/TR/2024/REC-WCAG22-20241212/> |
| S117 | W3C, CSS Color Module Level 4, Candidate Recommendation Draft 1 December 2026, §9.6 "Converting LCH or OkLCh colors to Lab or Oklab" and §10.11 "Converting Lab or Oklab to Predefined RGB Color Spaces", sample code `conversions.js`, consulted 2026-12-03: `OKLCH_to_OKLab` keeps *L* and sets *a* = *C* cos *h*, *b* = *C* sin *h*; `OKLab_to_XYZ` multiplies by `OKLabtoLMS` (first column `1.0000000000000000` in every row), cubes each component (`c ** 3`) and multiplies by `LMStoXYZ` (second row sums to 1.0000). Derivation by the technical writer: with *C* = 0, each LMS component is *L*³, *Y* = *L*³, and a neutral grey has linear sRGB *R* = *G* = *B* = *Y*: <https://www.w3.org/TR/2026/CRD-css-color-4-20261201/>, <https://drafts.csswg.org/css-color-4/conversions.js> |
| S118 | SortableJS 1.15.7, `README.md` at tag `1.15.7`, <https://github.com/SortableJS/Sortable/blob/1.15.7/README.md>, consulted 2026-12-03: `onEnd` "Element dragging ended"; event properties `to` "list, in which moved element", `from` "previous list", `item` "dragged element", `newDraggableIndex` "new index within parent, only counting draggable elements"; option `draggable` "Specifies which items inside the element should be draggable". |
| S119 | WHATWG HTML Standard, Last Updated 2 December 2026, consulted 2026-12-03, "The `details` element" (content model "One `summary` element followed by flow content"; `open`: "If present, it indicates that both the summary and the additional information is to be shown to the user"; "If the attribute is absent, only the summary is to be shown"; "The user agent should allow the user to request that the additional information be shown or hidden") and "The `summary` element" (content model "Phrasing content, optionally intermixed with heading content"; activation behaviour: if the element is the summary for its parent `details`, remove that parent's `open` attribute when present, otherwise set it): <https://html.spec.whatwg.org/multipage/interactive-elements.html#the-details-element> |
| S120 | WHATWG DOM Standard, Last Updated 25 November 2026, consulted 2026-12-03, "Dispatching events": "If isActivationEvent is true and target has activation behavior, then set activationTarget to target"; in the event path loop, activationTarget is set to a parent only when "activationTarget is null, and parent has activation behavior": <https://dom.spec.whatwg.org/#concept-event-dispatch> |
| S121 | Tabler documentation, "Progress", consulted 2026-12-03, no version shown on the page: `<div class="progress progress-sm"><div class="progress-bar" style="width: 57%" role="progressbar" aria-valuenow="57" aria-valuemin="0" aria-valuemax="100" aria-label="57% Complete"><span class="visually-hidden">57% Complete</span></div></div>`: <https://docs.tabler.io/ui/components/progress> |
| S122 | Bootstrap documentation, "Validation", page footer "Currently v5.3.9", consulted 2026-12-03: "in case you require server-side validation, you can indicate invalid and valid form fields with `.is-invalid` and `.is-valid`. Note that `.invalid-feedback` is also supported with these classes"; "`.is-invalid` and `.is-valid` classes may be used instead of the pseudo-classes for server-side validation. They do not require a `.was-validated` parent class"; "input groups require an additional `.has-validation` class"; "For invalid fields, ensure that the invalid feedback/error message is associated with the relevant form field using `aria-describedby` (noting that this attribute allows more than one `id` to be referenced …)"; the feedback is shown by the selector `~ .invalid-feedback` (general sibling). Tabler 1.8.0 bundles Bootstrap 5.3.8 [S104]: <https://getbootstrap.com/docs/5.3/forms/validation/> |
| S123 | W3C, WCAG 2.2, W3C Recommendation 12 December 2024, consulted 2026-12-03: SC 3.3.1 Error Identification (Level A) "If an input error is automatically detected, the item that is in error is identified and the error is described to the user in text"; SC 3.3.3 Error Suggestion (Level AA) "If an input error is automatically detected and suggestions for correction are known, then the suggestions are provided to the user, unless it would jeopardize the security or purpose of the content"; SC 2.4.3 Focus Order (Level A) "If a web page can be navigated sequentially and the navigation sequences affect meaning or operation, focusable components receive focus in an order that preserves meaning and operability": <https://www.w3.org/TR/2024/REC-WCAG22-20241212/>. Technique ARIA21 "Using aria-invalid to Indicate An Error Field" ("should not be set to "true" before input validation is performed"; example: "The error message is associated with the field using `aria-describedby`"): <https://www.w3.org/WAI/WCAG22/Techniques/aria/ARIA21> |
| S124 | W3C, WAI-ARIA 1.2, W3C Recommendation 6 June 2023, consulted 2026-12-03, role `alert`: "Alerts are assertive live regions"; "Neither authors nor user agents are required to set or manage focus to an alert in order for it to be processed"; "If an author desires focus to move to a message when it is conveyed, the author SHOULD use alertdialog instead of alert"; "implicit aria-live value of assertive, and an implicit aria-atomic value of true": <https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#alert> |
| S125 | WHATWG HTML Standard, Last Updated 2 December 2026, consulted 2026-12-03: `tabindex` "If the value is a negative integer": the element is a focusable area omitted from sequential focus navigation; `focus()` "By default, this method also scrolls element into view" ("scroll a target into view given this, "auto", "center", and "center"" when `preventScroll` is false): <https://html.spec.whatwg.org/multipage/interaction.html>; `pattern`: RegExpCreate(pattern, "v"), then the anchored pattern "^(?:" + pattern + ")$": <https://html.spec.whatwg.org/multipage/input.html#the-pattern-attribute>; `maxlength`: "suffering from being too long" when "the length of the element's API value is greater than the element's maximum allowed value length"; "User agents may prevent the user from causing the element's API value to be set to a value whose length is greater than the element's maximum allowed value length"; `novalidate`: "the form is not to be validated during submission"; the no-validate state holds when the submitter has `formnovalidate` or "the element's form owner's novalidate attribute is present": <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html>. WHATWG Infra Standard, Last Updated 15 November 2026: "A string's length is the number of code units it contains. A string's code point length is the number of code points it contains": <https://infra.spec.whatwg.org/#string-length> |
| S126 | Inspection of the vendored `crates/planner-web/assets/vendor/htmx-4.0.2.min.js` (SHA-256 as in [S103]), 2026-12-03, by the technical writer: the request context `ctx` is created with `sourceElement`, `sourceEvent`, `target`, `swap` and `request` (`action`, `method`, `headers`, `validate`); `request.validate` defaults to `"false"` when the source is not a `form`, or the form's `noValidate` is true, or the submitter's `formNoValidate` is true, otherwise `"true"`; `htmx:before:request` is dispatched on the source element with `{ctx}` before `fetch`; after the response, `ctx.response = {raw, status, headers}`, and an `HX-Retarget` value replaces `ctx.target`; after the swap, when `ctx.sourceElement` is disconnected and the swap target connected, `ctx.sourceElement` becomes the target, then `htmx:after:swap` is dispatched on `ctx.sourceElement` with `{ctx}`. The official reference pages document `detail.ctx` only ("Request context including swap details") [S86]: <https://four.htmx.org/reference/events/htmx-after-swap.md> |
| S127 | Tabler documentation, "Alerts", consulted 2026-12-03, no version shown: dismissible alert `<div class="alert alert-danger alert-dismissible" role="alert">` with `<button type="button" class="btn-close" data-bs-dismiss="alert" aria-label="close"></button>`; alert with icon: `alert-icon`, `alert-heading`, `alert-description`: <https://docs.tabler.io/ui/components/alerts>. Inspection of the vendored `tabler-1.8.0.min.js` (SHA-256 `b4b8fafba9edd86c91c9ceee7299f2c6c05b5d56085369237609ac53d5f2f87f`) and `tabler-1.8.0.min.css` (SHA-256 as in [S104]), 2026-12-03, by the technical writer: the Alert component (`NAME` `alert`) registers a delegated `click` listener on `document` for `[data-bs-dismiss="alert"], [data-tblr-dismiss="alert"]` and closes the target's closest `.alert`; `close()` triggers `close.bs.alert` (an `Event` with `bubbles` true unless a jQuery handler stopped propagation, `cancelable` true) on the element, removes `show`, then removes the element and triggers `closed.bs.alert` on it; CSS: `.invalid-feedback{display:none;…}`, `.is-invalid~:is(.invalid-feedback,.invalid-tooltip){display:block}`, invalid-state rules for `.form-control.is-invalid`, `.form-select.is-invalid`, `.form-check-input.is-invalid` and `.form-control-color.is-invalid`, `.input-group.has-validation` radius rules, `.alert-dismissible .btn-close{position:absolute;…}` |
| S128 | Bootstrap documentation, "Dropdowns", page footer "Currently v5.3.9", consulted 2026-12-03: "You can use `<a>` or `<button>` elements as dropdown items"; "Add `.active` to items in the dropdown to style them as active. To convey the active state to assistive technologies, use the `aria-current` attribute — using the `page` value for the current page, or `true` for the current item in a set"; built-in keyboard support moves through `.dropdown-item` elements with the cursor keys and closes the menu with Esc. Tabler's bundle declares Bootstrap 5.3.8 (A15); these points are not confirmed against a 5.3.8-specific page: <https://getbootstrap.com/docs/5.3/components/dropdowns/> |
| S129 | `tabler/tabler` at tag `@tabler/core@1.8.0` (commit `8ee0cafbee3c5a5e79ffc4fdac4c467064f13845`), consulted 2026-12-03: `shared/components/navbar/NavbarSide.astro` (navbar actions `<div class="navbar-nav flex-row …">`: theme, notifications, apps and language items in `<div class="d-none d-md-flex me-3">`, then the user menu) and `shared/components/navbar/NavbarSideLanguage.astro` (`<div class="nav-item dropdown d-none d-md-flex">`, toggle `<a href="#" class="nav-link px-0" data-bs-toggle="dropdown" … aria-expanded="false">`, menu `<div class="dropdown-menu dropdown-menu-arrow dropdown-menu-end">` of `<a class="dropdown-item" href="#">` links): <https://github.com/tabler/tabler/tree/8ee0cafbee3c5a5e79ffc4fdac4c467064f13845/shared/components/navbar>. Consulted 2026-12-04: `shared/ui/Icon.astro` (classes `icon` plus modifiers, SVG from `iconSvg`) and `shared/lib/svg.ts` (`iconSvg` takes the outline SVG of `@tabler/icons` from `shared/data/icons.json`, removes the filler path and replaces the `class` attribute with `aria-hidden="true" focusable="false" class="…"`; other attributes, `stroke-width="2"` included, unchanged); `.build/import-icons.ts` builds `icons.json` from `icons/outline/{name}.svg`. |
| S130 | Rust standard library 1.100.1, `impl Ord for str`, consulted 2026-12-03: "Strings are ordered lexicographically by their byte values. This orders Unicode code points based on their positions in the code charts.": <https://doc.rust-lang.org/std/primitive.str.html#impl-Ord-for-str> |
| S131 | MDN browser-compat-data, `mdn/browser-compat-data` `main` (package version 8.1.12), consulted 2026-12-04, `css/properties/mask-image.json`, `mask-repeat.json`, `mask-position.json`, `mask-size.json`: unprefixed support from Chrome 120, Edge 120, Firefox 53, Safari 15.4 for each of the four properties: <https://github.com/mdn/browser-compat-data/tree/main/css/properties>; MDN page: <https://developer.mozilla.org/docs/Web/CSS/Reference/Properties/mask-image> |
| S132 | W3C, Scalable Vector Graphics (SVG) 2, <https://www.w3.org/TR/SVG2/styling.html>, consulted 2026-12-04 (document date not shown in the retrieved content), §6.6 "Presentation attributes": "Presentation attributes contribute to the author level of the cascade, followed by all other author-level style sheets, and have specificity 0." |
| S133 | reqwest 0.13.5 documentation, `redirect::Policy`, consulted 2026-12-04: `Policy::none` "Create a `Policy` that does not follow any redirect."; default: "The default value will catch redirect loops, and has a maximum of 10 redirects it will follow in a chain before returning an error.": <https://docs.rs/reqwest/0.13.5/reqwest/redirect/struct.Policy.html> |
| S134 | crates.io API, consulted 2026-12-04: `option-ext` 0.2.0, licence `MPL-2.0`: <https://crates.io/api/v1/crates/option-ext/0.2.0>; dependencies of `dirs-sys` 0.5.0 (`option-ext` ^0.2.0, normal, all targets): <https://crates.io/api/v1/crates/dirs-sys/0.5.0/dependencies>; dependencies of `directories` 6.0.0 (`dirs-sys` ^0.5.0): <https://crates.io/api/v1/crates/directories/6.0.0/dependencies>. cargo-deny `[licenses]` configuration, `exceptions` ("meant to allow additional licenses only for particular crates"; entries select the crate by PackageSpec, `allow` "the exact same as the general `allow` field"; example `{ allow = ["CDDL-1.0"], crate = "inferno" }`), consulted 2026-12-04: <https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html>. Local test, 2026-12-04, by the technical writer, cargo-deny 0.22.0, `cargo deny --offline check licenses` on the workspace's `Cargo.lock`: with the committed `deny.toml`, `error[rejected]` for `option-ext v0.2.0`; with the exception added, `licenses ok`. |
| S135 | RFC 6749, The OAuth 2.0 Authorization Framework, consulted 2026-12-04: §2.3 the server MUST NOT rely on public client authentication to identify the client; §4.1.1 `response_type=code`, `client_id` REQUIRED, `state` RECOMMENDED; §4.1.2 "A maximum authorization code lifetime of 10 minutes is RECOMMENDED", the client MUST NOT use a code more than once, on reuse the server MUST deny and SHOULD revoke tokens issued from it; §4.1.2.1 MUST NOT redirect to an invalid redirection URI, error codes (`invalid_request`, `access_denied`, …) otherwise added to the redirect; §4.1.3 token request `grant_type=authorization_code`, `code`, `redirect_uri` REQUIRED if sent in the authorization request, `client_id`, `application/x-www-form-urlencoded`; §5.1 `access_token`, `token_type`, `expires_in`, `refresh_token`, `application/json`, `Cache-Control: no-store`, "The client MUST ignore unrecognized value names in the response"; §5.2 400, `error` (`invalid_request`, `invalid_client`, `invalid_grant`, `unauthorized_client`, `unsupported_grant_type`, `invalid_scope`), `error_description`, `application/json`; §6 refresh `grant_type=refresh_token`, a new refresh token MAY be issued and the old one revoked; §10.4 refresh tokens confidential in transit and storage; §10.5 codes short-lived and single-use; §10.12 CSRF via `state`: <https://www.rfc-editor.org/rfc/rfc6749> |
| S136 | RFC 8252, OAuth 2.0 for Native Apps (BCP 212), consulted 2026-12-04: §5 native apps MUST use an external user-agent; §7.3 loopback redirect URIs use `http` and the loopback IP literal, and the server "MUST allow any port to be specified at the time of the request"; §8.1 servers SHOULD reject native-app requests without PKCE; §8.3 listen on the loopback interface only, open the port when starting the request and close it after the response, `localhost` NOT RECOMMENDED; §8.4 native apps are public clients; §8.5 requiring client authentication is NOT RECOMMENDED; §8.6 no automatic processing without user consent; §8.9 a high-entropy `state`, responses without a matching `state` rejected: <https://www.rfc-editor.org/rfc/rfc8252> |
| S137 | RFC 9700, Best Current Practice for OAuth 2.0 Security (BCP 240), January 2025, consulted 2026-12-04: §2.1 exact string matching of redirect URIs except the port of loopback redirect URIs of native apps, PKCE MAY replace `state` for CSRF once PKCE support is ensured; §2.1.1 public clients MUST use PKCE, servers MUST support it, `S256` is the only method that does not expose the verifier; §2.2.2 refresh tokens of public clients MUST be sender-constrained or rotated; §4.2.4 codes MUST be invalidated after first use, and the server SHOULD revoke the tokens issued from a code redeemed twice; §4.14.2 rotation issues a new refresh token at every refresh, an invalidated refresh token presented again makes the server revoke the active refresh token, and refresh tokens SHOULD expire after a period of client inactivity: <https://www.rfc-editor.org/rfc/rfc9700> |
| S138 | Rust standard library 1.100.1, `std::fs::File`, consulted 2026-12-04: `lock` and `try_lock` stable since 1.89.0; `lock` "Acquire an exclusive lock on the file. Blocks until the lock can be acquired."; "This lock may be advisory or mandatory"; released when the file and every duplicated or inherited handle is closed, or by `unlock`; currently `flock` with `LOCK_EX` on Unix and `LockFileEx` with `LOCKFILE_EXCLUSIVE_LOCK` on Windows: <https://doc.rust-lang.org/std/fs/struct.File.html> |
| S139 | Microsoft Learn, "ShellExecuteW function (shellapi.h)", updated 2025-07-08, consulted 2026-12-04: verb `open` opens the item named by `lpFile`; success returns a value greater than 32; "COM should be initialized before ShellExecute is called", with `CoInitializeEx(NULL, COINIT_APARTMENTTHREADED \| COINIT_DISABLE_OLE1DDE)`; Shell32.dll: <https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecutew> |
| S140 | freedesktop.org xdg-utils, `xdg-open` manual, consulted 2026-12-04: "If a URL is provided the URL will be opened in the user's preferred web browser"; "xdg-open is for use inside a desktop session only"; exit code 0 on success, non-zero on failure (1 syntax, 2 file missing, 3 required tool not found, 4 action failed): <https://portland.freedesktop.org/doc/xdg-open.html> |
| S141 | OpenBSD manual `ssh(1)`, OpenBSD-current 2 November 2026, consulted 2026-12-04, ENVIRONMENT: `SSH_CONNECTION` "Identifies the client and server ends of the connection"; `SSH_TTY` set to the tty of the current shell or command; `DISPLAY` "indicates the location of the X11 server". `SSH_CLIENT` is not documented there: <https://man.openbsd.org/ssh.1> |
| S142 | Wayland documentation, Appendix B, `wl_display_connect`, consulted 2026-12-04: with no name, the client uses the `WAYLAND_DISPLAY` environment variable if set, otherwise `wayland-0`, relative to `XDG_RUNTIME_DIR`: <https://wayland.freedesktop.org/docs/html/apb.html> |
| S143 | security-framework 3.7.0, consulted 2026-12-04: crates.io licence `MIT OR Apache-2.0`, `rust-version` 1.85, default features `OSX_10_14`, `alpn`, `session-tickets` (<https://crates.io/api/v1/crates/security-framework/3.7.0>); docs.rs `passwords`: `set_generic_password(service: &str, account: &str, password: &[u8]) -> Result<()>` "Creates or updates a keychain entry", `generic_password(options: PasswordOptions) -> Result<Vec<u8>>`, `delete_generic_password(service, account)`, both failing with `errSecItemNotFound` when no entry exists (<https://docs.rs/security-framework/3.7.0/security_framework/passwords/>). Version 3.7.0 is already in `Cargo.lock` through `reqwest`'s TLS stack. |
| S144 | windows-sys 0.61.2, consulted 2026-12-04: docs.rs `Win32::UI::Shell::ShellExecuteW(hwnd, lpoperation, lpfile, lpparameters, lpdirectory, nshowcmd: SHOW_WINDOW_CMD) -> HINSTANCE` and `Win32::System::Com::CoInitializeEx(pvreserved, dwcoinit) -> HRESULT`, both `unsafe extern "system"` (<https://docs.rs/windows-sys/0.61.2/windows_sys/>); crates.io features `Win32_UI_Shell`, `Win32_System_Com`, `Win32_UI_WindowsAndMessaging` exist (<https://crates.io/api/v1/crates/windows-sys/0.61.2>). |
| S145 | WHATWG HTML Standard, Last Updated 4 December 2026, consulted 2026-12-04: "create navigation params by fetching" runs "should navigation request of type be blocked by Content Security Policy?" inside its `While true` loop, which follows each redirect, so every hop of a form-submission navigation is checked (<https://html.spec.whatwg.org/multipage/browsing-the-web.html>); "navigate" takes `cspNavigationType` with default "other", and the shared declarative refresh steps of `<meta http-equiv="refresh">` navigate without setting it (<https://html.spec.whatwg.org/multipage/semantics.html>). W3C, Content Security Policy Level 3, Working Draft 27 October 2026, §6.4.1.1: the `form-action` pre-navigation check blocks only when navigation type is "form-submission" and the request does not match the source list (<https://www.w3.org/TR/CSP3/>). |
| S146 | Local check, 2026-12-04, by the technical writer: `cargo metadata --format-version 1 --locked` on the planner workspace resolves `sha2` 0.11.3 (used by `planner-business`, `planner-data-mariadb`, `planner-web`), `base64` 0.22.1 (`planner-business`, `planner-server`) and `rand` 0.9.5 (`planner-business`, `planner-cli`, `planner-web`), each with licence `MIT OR Apache-2.0` in its published manifest; `Cargo.lock` also holds `sha2` 0.10.9, `base64` 0.23.1 and `rand` 0.8.8 and 0.10.4, reached through dependencies only. `Cargo.toml` then declared `sha2 = "0.11"`, `rand = "0.9"`, `base64 = "0.22"`. |
| S147 | Local test on MariaDB 11.8 (`mariadb:11.8` image of `planner-testkit`), integration test `crates/planner-data-mariadb/tests/migrator.rs` at commit a6775c0, reported to the user on 2026-12-04: after central migrations 1 and 2 (without a `REVOKE` step), `mysql.tables_priv` still holds the runtime account's grant on `planner`.`token_grants`, a table that no longer exists. |
| S148 | MariaDB, "Error 1147", consulted 2026-12-04: SQLSTATE `42000`, name `ER_NONEXISTING_TABLE_GRANT`, message "There is no such grant defined for user '%s' on host '%s' on table '%s'": <https://mariadb.com/docs/server/reference/error-codes/mariadb-error-codes-1100-to-1199/e1147>. |
| S149 | RFC 3986, Uniform Resource Identifier (URI): Generic Syntax, consulted 2026-12-04: §6.2.2.1 "the scheme and host are case-insensitive and therefore should be normalized to lowercase"; §6.2.3 an explicit port equal to the scheme's default "should be removed by scheme-based normalization", and an empty path with an authority is normalised to `/`: <https://www.rfc-editor.org/rfc/rfc3986> |
| S150 | Published sources in the Cargo registry, read 2026-12-06: reqwest 0.13.5 `Cargo.toml`, feature `rustls` = `__rustls-aws-lc-rs`, `dep:rustls-platform-verifier`, `__rustls`; `src/async_impl/client.rs` uses `rustls_platform_verifier::Verifier::new` when no root certificate is added (<https://docs.rs/crate/reqwest/0.13.5/source/>). rustls-platform-verifier 0.7.1 `src/verification/others.rs`: on Unix other than Android, Apple and wasm32, the root store is filled by `rustls_native_certs::load_native_certs()` (<https://docs.rs/crate/rustls-platform-verifier/0.7.1/source/>). rustls-native-certs 0.8.5 `src/lib.rs`, `load_native_certs`: `SSL_CERT_FILE` "File containing an arbitrary number of certificates in PEM format", `SSL_CERT_DIR` "Colon separated list of directories containing certificate files"; "If **either** (or **both**) are set, certificates are only loaded from the locations specified via environment variables and not the platform-native certificate store" (<https://docs.rs/rustls-native-certs/0.8.5/rustls_native_certs/fn.load_native_certs.html>). Versions as resolved in `Cargo.lock`. |
| S151 | tpl specification at tag `v0.1.3`, `specification/context-document.md` FR-CTX-040, consulted 2026-12-07: column `precision` is "the numeric-precision field, or the datetime-precision field where that is the one the catalogue populates"; set for `datetime`, `time` and `timestamp`, `0` where there is no fractional part; a column declared `JSON` is reported as `longtext`: <https://github.com/FlavioCFOliveira/tpl/blob/v0.1.3/specification/context-document.md> |
| S152 | MariaDB, "InnoDB Online DDL Operations with the INPLACE Alter Algorithm", consulted 2026-12-07: InnoDB does not support modifying a column's data type with `ALGORITHM=INPLACE`, except increasing a `VARCHAR` length without changing its length-prefix size and appending `ENUM`/`SET` values; the error says "Cannot change column type. Try ALGORITHM=COPY"; adding a column with INPLACE rebuilds the table; temporal precision is not addressed: <https://mariadb.com/docs/server/server-usage/storage-engines/innodb/innodb-online-ddl/innodb-online-ddl-operations-with-the-inplace-alter-algorithm> |
| S153 | MariaDB, "JSON Data Type", consulted 2026-12-07 (no version label): "`JSON` is an alias for `LONGTEXT COLLATE utf8mb4_bin`"; a `JSON_VALID` CHECK "is automatically included for types using the `JSON` alias", its name not documented; example `CHECK (JSON_VALID(j))`, which can be added to a text column: <https://mariadb.com/docs/server/reference/data-types/string-data-types/json> |
| S154 | axum 0.8.9, `extract::Query`, consulted 2026-12-07: "For handling multiple values for the same query parameter, in a `?foo=1&foo=2&foo=3` fashion, use" `axum_extra::extract::Query` (<https://docs.rs/axum/0.8.9/axum/extract/struct.Query.html>); axum-extra 0.12.6, `extract::Query`: "Available on crate feature `query` only", built on `serde_html_form`; a `Vec` field with `#[serde(default)]` parses 0 occurrences as an empty `Vec`; "`Option<Vec<T>>` will handle 0, 2, or more arguments, but not one argument" (<https://docs.rs/axum-extra/0.12.6/axum_extra/extract/struct.Query.html>). crates.io API, consulted 2026-12-07: axum-extra 0.12.6 feature `query` = `dep:form_urlencoded`, `dep:serde_core`, `dep:serde_html_form`, `dep:serde_path_to_error`, with `serde_html_form` ^0.2.0; `serde_html_form` 0.2.6 to 0.2.8 licensed `MIT` (<https://crates.io/api/v1/crates/axum-extra/0.12.6>, <https://crates.io/api/v1/crates/serde_html_form/versions>). |
| S155 | time 0.3.55, `Time`, consulted 2026-12-07: `pub const fn truncate_to_millisecond(self) -> Self` "Truncate the time to the millisecond, setting the microsecond and nanosecond components to zero"; `truncate_to_second`; `millisecond()` returns 0–999: <https://docs.rs/time/0.3.55/time/struct.Time.html> |
| S156 | sqlx-mysql 0.9.1 source, `src/types/time.rs`, read 2026-12-07 from the Cargo registry: `Encode for PrimitiveDateTime` sends 11 bytes with the microseconds (`nanosecond() / 1000`) when the nanosecond is not 0, 7 bytes otherwise; `Decode` reads the microseconds in the binary format and parses `[second].[subsecond]` in the text format (<https://docs.rs/crate/sqlx-mysql/0.9.1/source/src/types/time.rs>). |
| S157 | axum 0.8.9, `extract::Path`, consulted 2026-12-08: "Any percent encoded parameters will be automatically decoded"; "The decoded parameters must be valid UTF-8, otherwise `Path` will fail and return a `400 Bad Request` response". The handling of an encoded slash (`%2F`) is not stated: <https://docs.rs/axum/0.8.9/axum/extract/struct.Path.html> |
| S158 | Rust 1.100.0 standard library, `str::to_lowercase` (source of the pinned toolchain, `library/alloc/src/str.rs`), read 2026-12-08: "'Lowercase' is defined according to the terms of Chapter 3 (Conformance) of the Unicode standard"; it "fully handles the context-dependent casing of Greek sigma" and "does not handle locale-specific casing, like Turkish and Azeri I/ı/İ/i": <https://doc.rust-lang.org/1.100.0/std/primitive.str.html#method.to_lowercase> |
| S159 | reqwest 0.13.5 documentation, crate root, Proxies, consulted 2026-12-08: "System proxies are enabled by default"; "System proxies look in environment variables to set HTTP or HTTPS proxies": `HTTP_PROXY` or `http_proxy`, `HTTPS_PROXY` or `https_proxy`, `ALL_PROXY` or `all_proxy`; disabled by `ClientBuilder::no_proxy()` (<https://docs.rs/reqwest/0.13.5/reqwest/>). `NoProxy::from_env` reads `NO_PROXY`, else `no_proxy`; whether the default system proxies apply it is not stated (<https://docs.rs/reqwest/0.13.5/reqwest/struct.NoProxy.html>). |
| S160 | Published sources in the Cargo registry, read 2026-12-09, versions as resolved in `Cargo.lock`: rustls 0.23.46 documentation, `enum Error` (`#[non_exhaustive]`; `InvalidCertificate`: "We saw an invalid certificate", the contained error coming from the certificate validation trait implementation) (<https://docs.rs/rustls/0.23.46/rustls/enum.Error.html>) and `src/webpki/mod.rs`, `pki_error`: `UnknownIssuer => CertificateError::UnknownIssuer.into()`, a `CertificateError` converting into `Error::InvalidCertificate` (<https://docs.rs/crate/rustls/0.23.46/source/src/webpki/mod.rs>); tokio-rustls 0.26.6 `src/common/mod.rs`, `read_io`: `process_new_packets().map_err(\|err\| … io::Error::new(io::ErrorKind::InvalidData, err))` (<https://docs.rs/crate/tokio-rustls/0.26.6/source/src/common/mod.rs>); rustls-platform-verifier 0.7.1 `src/verification/others.rs`, `verify_server_cert`: the inner verifier's result mapped by `map_webpki_errors`, which returns `TlsError::InvalidCertificate(…)` values (<https://docs.rs/crate/rustls-platform-verifier/0.7.1/source/src/verification/others.rs>). |
| S161 | clap_builder 4.6.7 (the version `Cargo.lock` resolves for clap 4.6.9) `src/error/mod.rs`, `unknown_argument`, read 2026-12-09: the error carries `ContextKind::InvalidArg` (the argument as given) and, when the parser suggests it, `ContextKind::Suggested` with the tip "to pass '{arg}' as a value, use '-- {arg}'" (<https://docs.rs/crate/clap_builder/4.6.7/source/src/error/mod.rs>); clap 4.6.9 `error::ContextKind` (`InvalidArg`, `ValidSubcommand`, `Suggested`; feature `error-context`, on by default) (<https://docs.rs/clap/4.6.9/clap/error/enum.ContextKind.html>). |
| S162 | Rust 1.100.0 standard library, `core/src/io/error.rs` of the pinned toolchain, read 2026-12-09: `impl Error for io::Error`, `source()` returns `c.error_ref().source()` for a custom error, that is the source of the wrapped error; `get_ref()` "Returns a reference to the inner error wrapped by this error (if any)": <https://doc.rust-lang.org/1.100.0/std/io/struct.Error.html> |
| S163 | openidconnect 4.1.0 source, read 2026-12-09: `src/verification/mod.rs`, `JwtClaimsVerifier::new` (allowed algorithms default to RS256 only), `set_allowed_algs`, and the check returning `SignatureVerificationError::DisallowedAlg` for an algorithm outside the allowed set; `src/client.rs`, `Client::from_provider_metadata` (allowed algorithms = the metadata's `id_token_signing_alg_values_supported`) and `id_token_verifier` (a confidential client's verifier holds the client secret); `src/jwt/mod.rs`, `signing_alg` (`none` refused, per OIDC Core §2): <https://docs.rs/crate/openidconnect/4.1.0/source/src/> |
| S164 | Published sources in the Cargo registry, read 2026-12-09, versions as resolved in `Cargo.lock`: reqwest 0.13.5 `Cargo.toml` (feature `rustls` enables `dep:rustls-platform-verifier`) and `src/async_impl/client.rs` (without added roots and without `tls_certs_only`, the verifier is `rustls_platform_verifier::Verifier::new`) (<https://docs.rs/crate/reqwest/0.13.5/source/>); rustls-platform-verifier 0.7.1 `src/verification/others.rs` (on Unix other than Android and Apple, the root store is filled from `rustls_native_certs::load_native_certs()`) (<https://docs.rs/crate/rustls-platform-verifier/0.7.1/source/src/verification/others.rs>); rustls-native-certs 0.8.5 `src/lib.rs`, `load_native_certs` ("If **either** (or **both**) are set, certificates are only loaded from the locations specified via environment variables and not the platform-native certificate store"; `SSL_CERT_FILE`: a file of PEM certificates) (<https://docs.rs/crate/rustls-native-certs/0.8.5/source/src/lib.rs>). |
