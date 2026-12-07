# Performance test

The performance test of [testing.md](../technical-spec/testing.md#performance-test) (T4, T6, T11;
NFR-PERF-001…005). The full-volume run and its results belong to task #127, on a
production-like machine; this file says how to run it.

## Running the test

Two tools, both in the repository:

| Tool | Path | Role |
|------|------|------|
| Seeder | [`crates/planner-testkit/src/bin/seed.rs`](../../crates/planner-testkit/src/bin/seed.rs) | Loads the data (T11) and writes a manifest for k6 |
| Load script | [`perf/load.js`](../../perf/load.js) | k6 2.4.0 load with the pass threshold `http_req_duration{kind:simple}: ['p(95)<200']` (T6) |

### 1. Server and database

Start the server under test in the production topology (one instance behind the reverse proxy,
MariaDB with `deploy/mariadb/planner.cnf`), on a database set holding no earlier seed (the seeder
refuses one with the same `--prefix`).

All k6 requests come from one client address. The per-address rate limit
([security.md](../technical-spec/security.md#rate-limiting)) defaults to `PLANNER_RATE_IP_RPS=200`
with a burst of 400, which is the test's own request rate: raise it for the run, or k6 receives
429 responses. Each virtual user sends about `RATE / VUS` requests per second (2 at the
defaults), below the per-token default of 20.

### 2. Seed

Run the seeder on any machine that reaches MariaDB and the server, with the server's environment
loaded (it reads `PLANNER_DB_HOST`, `PLANNER_DB_PORT`, `PLANNER_DB_RUNTIME_USER`,
`PLANNER_DB_RUNTIME_PASSWORD`, `PLANNER_DB_SSL_MODE`, `PLANNER_DB_SSL_CA`, `PLANNER_LISTEN_ADDR`
and `PLANNER_PUBLIC_URL`). Without flags it loads the full volume: 500 users (one administrator),
500 projects, and per project 10,000 Work Items, 100,000 comments and 500,000 project audit
entries.

```sh
set -a; . /path/to/planner.env; set +a
cargo run --release -p planner-testkit --bin seed
```

`seed --help` lists every flag. The useful ones:

| Flag | Default | Meaning |
|------|---------|---------|
| `--projects`, `--users`, `--work-items`, `--comments`, `--audit` | 500, 500, 10000, 100000, 500000 | Volume (`--users` counts the administrator) |
| `--sprints`, `--releases`, `--tags` | 20, 10, 10 | Per project: half the Sprints closed and half planned; half the Releases released; tag 1 is the board's tag column, the others labels |
| `--owner-groups` | 100 | User `n` owns project `j` when `j % groups == n % groups`; its token holds `read+write` on exactly those projects |
| `--jobs`, `--batch` | 4, 1000 | Projects filled concurrently; rows per multi-row `INSERT` |
| `--server-url` | `http://$PLANNER_LISTEN_ADDR` | Where `POST /admin/projects` is sent; the `Origin` header is the origin of `PLANNER_PUBLIC_URL` (or `--public-url`) |
| `--manifest` | `target/perf/seed.json` | Manifest for k6: project names, board ids and the token secrets (written with mode 0600; do not commit or share it) |
| `--token-days` | 30 | Token validity: run k6 within this many days |

A small scale, for checking the tools:

```sh
cargo run -p planner-testkit --bin seed -- --projects 5 --users 20 --owner-groups 5 \
  --work-items 100 --comments 1000 --audit 5000
```

At the end the seeder prints the central counts and the `COUNT(*)` of three sampled projects
(first, middle, last), and exits non-zero when one differs from the requested volume.

### 3. Load

```sh
k6 inspect perf/load.js          # parses the script and prints its options
BASE_URL=https://planner.example DURATION=15m k6 run perf/load.js
```

Environment of `perf/load.js`: `BASE_URL` (default `http://127.0.0.1:8080`), `SEED` (manifest
path relative to `perf/`, default `../target/perf/seed.json`), `RATE` (requests per second,
default 200), `DURATION` (default `15m`), `VUS` (virtual users, default 100, one token each). Keep
`VUS` at most `--owner-groups`, so that no two virtual users act on the same project. k6 exits
non-zero when the threshold fails. Without a local k6, the official image runs the same script:

```sh
docker run --rm --user "$(id -u):$(id -g)" --network host -v "$PWD":/work:ro -w /work/perf \
  grafana/k6:2.4.0 run -e BASE_URL=https://planner.example load.js
```

Each iteration is one request, so `RATE` is the request rate. Requests are tagged `kind: simple`
(Work Item create, read, update, close, reopen, delete; comment; tag application; card move;
Sprint create, activate, close; Release create, release) or `kind: list` (Work Item page,
comments of a Work Item, audit log, board), and named by operation (`op`).

## Indicative run on a Raspberry Pi 5 (reduced scale), 2026-12-07

**This is not the full-volume, production-like run of #127.** By the user's decision of
2026-12-07 the test was run once on the development Raspberry Pi at a reduced scale, as an
indication only. The Pi is not production-like, the load generator, the reverse proxy, the
server and MariaDB shared its four cores, and the data volume is a small fraction of T11. The
official full-volume run on a production-like machine is still pending.

### Set-up

| Item | Value |
|------|-------|
| Hardware | Raspberry Pi 5 Model B Rev 1.1: 4 cores (arm64), 15 GB RAM, NVMe; Linux 6.12.115+rpt-rpi-2712 |
| Code | `0cf6a32` (branch `feature/6-planner-cli-ai-agent-oriented-client-of-the-web-ap`); `planner-server` and `seed` built `--release` (`lto = "fat"`, `codegen-units = 1`) |
| MariaDB | `mariadb:11.8` (11.8.9) in a throwaway container with `deploy/mariadb/planner.cnf` (so `innodb_buffer_pool_size` at the 128 MiB default), accounts from `deploy/sql/accounts.sql` with host `'%'` (O10), schema by the server's first start; reached through the Docker port mapping (`docker-proxy`) |
| Server | One instance on `127.0.0.1:18127`, env from `dev/planner.env.example`: `PLANNER_DB_POOL_MAX=32` (default, untuned), `PLANNER_RATE_IP_RPS=2000`, `PLANNER_RATE_IP_BURST=4000` (raised above the test rate), per-token limits at their defaults (20/40), `PLANNER_LOG=info`, explicit dummy OIDC endpoints (no IdP is used by the test) |
| Reverse proxy | Caddy 2.10.2 (`caddy:2.10.2`, host network) with a copy of `deploy/caddy/Caddyfile` for site `localhost:18443`, Caddy's internal CA (`local_certs`); `PUBLIC_URL=https://localhost:18443`. k6 went through Caddy over HTTPS; the seeder's `POST /admin/projects` went to the server directly on loopback (its default) |
| Load | k6 2.4.0 (`grafana/k6:2.4.0`, host network, `K6_INSECURE_SKIP_TLS_VERIFY=true` for the internal CA) running `perf/load.js` with its defaults: `RATE=200`, `VUS=100`, `DURATION=15m`; `SEED` = the manifest written by the seeder |

### Scale

```sh
seed --projects 100 --users 101 --owner-groups 100 \
  --work-items 400 --comments 4000 --audit 20000
```

100 projects, 101 users (one administrator, 101 setup tokens), and per project 400 Work Items,
4,000 comments and 20,000 audit entries (in total 40,000 Work Items, 400,000 comments, 2,000,000
audit entries; 20 Sprints, 10 Releases, 10 tags per project). Seeding took 1 min 46 s and the
seeder's own verification passed. The project count was set to 100, not to 20 as first planned,
because `perf/load.js` needs one owning token per virtual user (`VUS` ≤ `--owner-groups` ≤
`--projects`): 100 projects is what lets the script's default 100 virtual users act on disjoint
projects (NFR-PERF-001). The total row count is the one first planned for 20 projects × 2,000
Work Items; it was capped by the free disk space on the Pi (about 2.5 GB; the seeded database
took 1.4 GB). The manifest and the k6 script agreed: setup-token secrets as `Bearer` with their
`X-Device-Id`, no request was refused (no 401, 403 or 429).

### Load average

Before the run 2.47 (1 min, the seeding had just finished); during the run the 1-minute load
average stayed between 28 and 33 from the second minute on, on 4 cores. The CPU was saturated by
the run itself (top consumers right after: `mariadbd`, `planner-server`, `docker-proxy` of the
MariaDB port mapping at about 36 % of a core, and Caddy). No other build was seen in the process
list right after the run; one during the run cannot be excluded.

### Result

k6 exit code 99: **the threshold `http_req_duration{kind:simple}: ['p(95)<200']` failed**
(p95 = 334.11 ms).

| | k6 (client) | Server request log |
|---|---|---|
| Requests | 119,772 (132.8/s), 0 failed, all checks passed | 119,772 |
| Dropped iterations | 60,229 (66.8/s): 200 req/s was **not** sustained, all 100 VUs were busy | — |
| `kind:simple` p95 | **334.11 ms** (p50 163.6, p90 307.3, max 632.4) | **330 ms** (p50 159, p90 303, p99 379, max 578; 94,558 requests) |
| `kind:list` p95 | not exported per kind | **10,716 ms** (p50 238, p90 10,498; 25,214 requests) |
| All requests p95 | 8.58 s | 8,578 ms |

p95 per operation, from the server request log (ms; the run's 15-minute window):

| Kind | Operation (route) | Count | p50 | p95 | p99 |
|------|-------------------|------:|----:|----:|----:|
| simple | Work Item close (`POST …/workitems/{id}/close`) | 6,308 | 317 | 392 | 440 |
| simple | Work Item reopen (`POST …/workitems/{id}/reopen`) | 6,308 | 306 | 381 | 434 |
| simple | Work Item read, new and seeded (`GET …/workitems/{id}`) | 12,630 | 263 | 327 | 362 |
| simple | Tag application (`PUT …/workitems/{id}/tags/{tag_id}`) | 6,317 | 251 | 310 | 341 |
| simple | Card move (`POST …/boards/{id}/moves`) | 6,311 | 190 | 246 | 274 |
| simple | Work Item update (`PATCH …/workitems/{id}`) | 6,318 | 186 | 234 | 259 |
| simple | Work Item delete (`DELETE …/workitems/{id}`) | 6,225 | 159 | 205 | 227 |
| simple | Work Item create (`POST …/workitems`) | 6,324 | 149 | 195 | 220 |
| simple | Sprint close | 6,301 | 117 | 156 | 178 |
| simple | Release release | 6,297 | 116 | 153 | 175 |
| simple | Sprint activate | 6,302 | 109 | 146 | 169 |
| simple | Comment create | 6,317 | 109 | 145 | 167 |
| simple | Release create | 6,297 | 103 | 140 | 159 |
| simple | Sprint create | 6,303 | 102 | 137 | 159 |
| list | Board (`GET …/boards/{id}`) | 6,296 | 10,408 | 10,881 | 11,004 |
| list | Comments of a Work Item | 6,306 | 255 | 310 | 343 |
| list | Audit log, newest first | 6,300 | 219 | 268 | 295 |
| list | Work Item page | 6,312 | 192 | 238 | 270 |

Statuses: 200, 201 and 204 only; no 429, no 503 (`POOL_EXHAUSTED`, `RETRY_EXHAUSTED`), no
ERROR line in the server log.

### Counters

MariaDB global status, delta over the run (before → after):

| Counter | Delta | Reading |
|---------|------:|---------|
| `Com_stmt_execute` | 3,353,498 | ≈ 28 statements per request on average |
| `Com_stmt_prepare` | 1,911,458 | **statement-cache misses: 57 % of executions needed a prepare** (DA6) |
| `Com_stmt_close` | 1,908,280 | the matching LRU evictions |
| `Prepared_stmt_count` (after) | 3,201 | = 32 connections × 100 cached statements: every cache full |
| `Max_used_connections` / `Threads_connected` | 34 / 34 from the first minute | **pool saturated**: the 32 runtime connections all open for the whole run (+ 2 monitoring sessions) |
| `Opened_table_definitions` | 0 | `table_definition_cache = 8000` held every definition |
| `Table_open_cache_misses` | 117 (hits 5,526,345) | negligible; `Table_open_cache_overflows` 0 |
| `Innodb_deadlocks`, `lock_timeouts`, `Innodb_row_lock_waits` | 0, 0, 0 | no L4 retry cause occurred |
| Buffer pool reads / read requests | 14,830 / 8,714,050 | 99.8 % hits: the 128 MiB pool was not a bottleneck at this volume |

L4 retries: the server records the retry count only as the field `retries` of a DEBUG
`transaction` span, which no log line carries, so it cannot be read from the log at `info`.
Indirect evidence says none happened: no deadlock, no lock wait, no lock wait timeout in
MariaDB, and no `RETRY_EXHAUSTED`. The server has no metrics endpoint (O2), so pool saturation is
read from MariaDB's connection counters; no request waited past the 2 s acquire timeout (no
`POOL_EXHAUSTED`).

### Observed bottlenecks

1. **Board read is N+1.** `GET /boards/{id}` read one card page of 50 per column (3 columns) and
   then, per card, the Work Item and its tags, each as its own statement on its own pool
   acquisition (`BoardService::card_page`, `crates/planner-business/src/boards.rs`). One board
   read, measured alone after the run: **320 statement executions**, 0.10 s. Under load it took
   10.4 s at the median, and its 6,296 requests issued about 2.0 million of the run's 3.35
   million statements (≈ 60 %). It held the virtual users (hence the dropped iterations and the
   132.8 req/s achieved instead of 200) and loaded the pool, MariaDB and the CPU that the simple
   operations shared.
2. **Statement-cache thrashing (DA6).** With 100 project databases, each with its own statement
   texts, the 100-statement LRU per connection missed on 57 % of executions, each miss costing a
   prepare and an eviction close. The board's statement count amplifies it.
3. **Pool saturation (DA5).** All 32 connections were in use for the whole run; DA5's
   assumption of about 10 busy connections at 200 req/s did not hold here, mainly because of
   (1).
4. **Shared, saturated CPU.** Load average around 30 on 4 cores, with k6, Caddy, the server,
   MariaDB and Docker's userland port proxy on the same machine. The simple-operation latencies
   above include this queueing; they say little about a production-like machine.

No configuration was tuned (`PLANNER_DB_POOL_MAX`, caches): the evidence points first to (1),
and tuning decisions belong to the full run.

### Tool notes

* The seeder and `perf/load.js` worked as documented against `0cf6a32`; the manifest and the
  script agree (setup tokens, one per user).
* `seed` refuses `--owner-groups` greater than `--projects` or `--users − 1`; with the script's
  default `VUS=100`, a reduced scale needs at least 100 projects and 101 users (or a lower
  `VUS`, which changes NFR-PERF-001's concurrency).
* k6 exports no per-kind p95 for `kind:list` (only the thresholded metric is split); the
  per-kind and per-route values above come from the server request log.
* There is no request-log p95 tool in the repository (`perf/` holds only `load.js`); the values
  were computed with an ad-hoc script over the `planner::request` lines (nearest-rank
  percentiles, routes classified as in `perf/load.js`).
* The L4 retry count is not observable at `PLANNER_LOG=info` (see Counters).
