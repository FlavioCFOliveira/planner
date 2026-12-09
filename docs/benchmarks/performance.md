# Performance test

The performance test of [testing.md](../technical-spec/testing.md#performance-test) (T4, T6, T11;
NFR-PERF-001…005). The full-volume run and its results belong to task #127. By the user's
decision of 2026-12-08 the full-volume run is done on the development Raspberry Pi 5, not on a
production-like machine; its result is the
[official full-volume run of 2026-12-08](#official-full-volume-run-on-the-raspberry-pi-5-2026-12-08).
This file says how to run the test and records every run. The earlier sections are kept as a
historical record: where they call the production-like run "still pending", they predate that
decision.

## Running the test

Two tools, both in the repository:

| Tool | Path | Role |
|------|------|------|
| Seeder | [`crates/planner-testkit/src/bin/seed.rs`](../../crates/planner-testkit/src/bin/seed.rs) | Loads the data (T11) and writes a manifest for k6 |
| Load script | [`perf/load.js`](../../perf/load.js) | k6 2.4.0 load with the pass thresholds `http_req_duration{kind:simple}: ['p(95)<200']` (T6), `dropped_iterations: ['count==0']` and `http_req_failed: ['rate==0']` (NFR-PERF-002) |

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
default 200), `DURATION` (default `15m`), `VUS` (virtual users, default 100, one token each),
`OFFSET_SEED` (seed of the per-user cycle offsets, default 127; NFR-PERF-006). Keep `VUS` at most
`--owner-groups`, so that no two virtual users act on the same project. k6 exits non-zero when a
threshold fails. Without a local k6, the official image runs the same script:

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

## Second indicative run on the Raspberry Pi 5 (reduced scale), 2026-12-07

**Indication only, like the first run; not the full-volume, production-like run of #127.** The
rerun after the board-read fix (`27be2f8`: one board read went from about 310 statements to 16,
on one pool connection), on the same machine, at the same scale and with the same scenario as the
first run. The official full-volume run on a production-like machine is still pending.

### Set-up

As in the first run (same hardware, MariaDB image and configuration, server configuration,
Caddy site and k6 options), except:

| Item | Value |
|------|-------|
| Code | `c4c02cb` (branch `feature/6-planner-cli-ai-agent-oriented-client-of-the-web-ap`); `planner-server` and `seed` freshly built `--release` (`lto = "fat"`, `codegen-units = 1`) |
| MariaDB | New throwaway `mariadb:11.8` (11.8.9) container, port published on `127.0.0.1` (still through `docker-proxy`), `deploy/mariadb/planner.cnf`, accounts from `deploy/sql/accounts.sql` with host `'%'` |
| Percentiles | `perf/p95.sh --from … --to …` over the server log (`b8aa925`), the window being the k6 run |
| Other load on the Pi | Idle before the run (load average 1.4, then 3.3 at the start). Resident, not part of the test: n8n, Portainer, Graphus, the dev Keycloak and MariaDB, and a Keycloak and a MariaDB container started by another session shortly before (about 5 % of a core together while idle) |

Scale and seeding: the first run's command
(`--projects 100 --users 101 --owner-groups 100 --work-items 400 --comments 4000 --audit 20000`);
seeding took 2 min 20 s and its verification passed. k6: `perf/load.js` with its defaults
(`RATE=200`, `VUS=100`, `DURATION=15m`) through Caddy over HTTPS.

### Result

k6 exit code 99: **the threshold `http_req_duration{kind:simple}: ['p(95)<200']` failed again**
(k6 p95 500.13 ms; server p95 486 ms). `perf/p95.sh` exit status 1.

| | First run (`0cf6a32`) | Second run (`c4c02cb`) |
|---|---|---|
| Requests (k6) | 119,772 (132.8/s), 0 failed | **177,353 (197.0/s)**, 0 failed, all checks passed |
| Dropped iterations | 60,229 (66.8/s) | **2,650 (2.9/s)**: 200 req/s still not fully sustained |
| Statuses (server) | 200, 201, 204 only | 200, 201, 204 only; no 429, no 503, no ERROR line |

Server request log, ms (nearest rank):

| Kind | Run | Count | p50 | p90 | p95 | p99 | max |
|------|-----|------:|----:|----:|----:|----:|----:|
| simple | first | 94,558 | 159 | 303 | **330** | 379 | 578 |
| simple | second | 140,013 | 21 | 400 | **486** | 600 | 1,060 |
| list | first | 25,214 | 238 | 10,498 | 10,716 | — | — |
| list | second | 37,272 | 18 | 116 | 164 | 248 | 783 |
| all | first | 119,772 | — | — | 8,578 | — | — |
| all | second | 177,285 | 20 | 340 | 465 | 582 | 1,060 |

Per operation, second run (ms):

| Kind | Operation | Count | p50 | p90 | p95 | p99 | max | First run p95 |
|------|-----------|------:|----:|----:|----:|----:|----:|--------------:|
| simple | Work Item close | 9,300 | 451 | 576 | 647 | 790 | 1,060 | 392 |
| simple | Work Item reopen | 9,300 | 428 | 536 | 575 | 685 | 973 | 381 |
| simple | Work Item read, new and seeded | 18,700 | 29 | 412 | 508 | 655 | 1,030 | 327 |
| simple | Card move | 9,313 | 114 | 280 | 336 | 433 | 756 | 246 |
| simple | Work Item delete | 9,300 | 104 | 183 | 212 | 361 | 610 | 205 |
| simple | Work Item create | 9,400 | 31 | 137 | 177 | 422 | 565 | 195 |
| simple | Tag application | 9,400 | 38 | 78 | 97 | 143 | 538 | 310 |
| simple | Release release | 9,300 | 13 | 34 | 44 | 77 | 239 | 153 |
| simple | Sprint create | 9,300 | 8 | 25 | 36 | 67 | 166 | 137 |
| simple | Sprint close | 9,300 | 9 | 23 | 33 | 68 | 422 | 156 |
| simple | Work Item update | 9,400 | 13 | 25 | 32 | 96 | 230 | 234 |
| simple | Comment create | 9,400 | 10 | 21 | 26 | 47 | 150 | 145 |
| simple | Release create | 9,300 | 7 | 19 | 24 | 47 | 292 | 140 |
| simple | Sprint activate | 9,300 | 8 | 18 | 24 | 37 | 237 | 146 |
| list | Board | 9,300 | 69 | 173 | 203 | 268 | 539 | 10,881 |
| list | Comments of a Work Item | 9,300 | 28 | 139 | 201 | 283 | 449 | 310 |
| list | Work Item page | 9,372 | 16 | 31 | 38 | 63 | 783 | 238 |
| list | Audit log, newest first | 9,300 | 4 | 10 | 13 | 24 | 138 | 268 |

The board read is fixed (p95 10.9 s → 203 ms) and the run carried 48 % more requests. The simple
p50 fell from 159 to 21 ms, but the simple p95 rose from 330 to 486 ms: the distribution is now
bimodal, and the slow mode is five operations.

### Counters

MariaDB global status, delta over the run:

| Counter | First run | Second run | Reading |
|---------|----------:|-----------:|---------|
| `Com_stmt_execute` | 3,353,498 | 2,090,994 | ≈ 11.8 statements per request (was ≈ 28) |
| `Com_stmt_prepare` | 1,911,458 | 1,006,675 | still **48 % of executions need a prepare** (DA6) |
| `Max_used_connections` | 34 | 34 | the 32 pool connections all opened |
| `Created_tmp_disk_tables` | — | 27,900 | exactly 3 per board read (see Other findings) |
| `Innodb_deadlocks`, `Innodb_row_lock_waits` | 0, 0 | 0, 0 | no lock waits, so no L4 retry cause |
| `Opened_table_definitions` | 0 | 0 | `table_definition_cache` holds every definition |
| `Table_open_cache_misses` / hits | 117 / 5.5 M | 227 / 3.6 M | negligible; `Table_open_cache_overflows` 0 |
| Buffer pool reads / read requests | 14,830 / 8.7 M | 23,936 / 11.8 M | 99.8 % hits |

Load average: sampled every 30 s, between 3.3 and 19.2, mean 13.3.

### Diagnosis

**1. The scenario runs the 100 virtual users in lockstep.** `perf/load.js` gives every virtual
user the same 19-step cycle, and k6's `constant-arrival-rate` executor hands iterations to the
virtual users in turn, so all 100 run the same step within about half a second of each other. The
request log of the run shows it. Every ≈ 9.5 s, about 300 card moves, closes and reopens (each a
21–24-statement write transaction) and the seeded reads after them arrive within ≈ 1.5 s, and the
latency of everything in that window climbs to 250–520 ms at the median. The rest of the cycle
runs at a median of 5–30 ms. In each second, the single most frequent operation is on average
45 % of that second's requests (a well-mixed load would give about 5–10 %).

**2. In those bursts the CPU of the Pi is saturated, and planner gets little more than a third of
it.** A 3-minute run of the same scenario (CPU sampled every second per process; the run stayed
in lockstep and gave the same simple p95, 483 ms):

| Seconds | Machine busy | MariaDB | planner-server | k6 | docker-proxy | Caddy | Other |
|---------|-------------:|--------:|---------------:|---:|-------------:|------:|------:|
| Burst (≥ 95 % busy, 56 s) | 3.91 cores | 0.95 | 0.48 | 0.86 | 0.39 | 0.16 | 1.07 |
| Calm (< 75 % busy, 49 s) | 2.69 cores | 0.40 | 0.27 | 0.57 | 0.24 | 0.15 | 1.06 |
| Whole run (177 s) | 3.37 cores | 0.68 | 0.39 | 0.73 | 0.33 | 0.16 | 1.08 |

"Other" is the kernel (four loopback hops per request: k6 → Caddy → server → docker-proxy →
MariaDB), dockerd and containerd, the other resident containers and the samplers. In the bursts,
the load generator and its topology (k6, docker-proxy, Caddy) use as much CPU (1.41 cores) as
planner (MariaDB and server, 1.43 cores). MariaDB had at most about 26 of its 32 pool sessions
executing at any 200 ms sample: the requests waited for CPU in transit, not inside MariaDB, and
not on locks (no lock waits).

**3. Per write request, the cost is statement count and prepares.** Measured sequentially on the
idle system (100 projects, one close and one reopen each, CPU per request):

| Statement cache | Prepares / executions | MariaDB | planner-server | docker-proxy | Total | Latency p50 (close) |
|-----------------|----------------------:|--------:|---------------:|-------------:|------:|--------------------:|
| Thrashing: 100 projects in turn | 65 % | 4.25 ms | 2.15 ms | 1.85 ms | 8.25 ms | 10.3 ms |
| Warm: 4 projects repeated | 4 % | 2.90 ms | 1.55 ms | 1.20 ms | 5.65 ms | 8.2 ms |

Statement-cache misses cost about 31 % of the CPU of a write. They are structural: under DA2 every
project statement names its database, so the same statement has one text per project. The load
uses about 60 distinct project statement texts per project (36 in the 7 operations sampled with
the general log), so each pool connection would need about 6,000 cache entries at this reduced
scale and about 30,000 at the spec's 500 projects (NFR-PERF-001). Across 32 connections that is
hundreds of thousands to a million server-side prepared statements, against
`max_prepared_stmt_count` = 16,382. No DA6 capacity holds the working set, so raising the cache
was not done: at this scale it would only be a workaround sized to the Pi.

**4. The result is bistable and not reproducible as pass/fail on this machine.** Five 3-minute
runs of the same scenario on the same data (simple p95 from the server log):

| Run | Server | Lockstep share (first → last 30 s window) | Simple p95 | Last 30 s p95 |
|-----|--------|-------------------------------------------|-----------:|--------------:|
| s1 | warm (the 15-minute run's process), pool 32 | 0.45 → 0.46 | 483 | 469 |
| s2 | restarted, pool 32 | 0.31 → 0.13 | 204 | 125 |
| s3 | restarted, `PLANNER_DB_POOL_MAX=16` | 0.36 → 0.32 | 306 | 305 |
| s4 | restarted, pool 32 | 0.34 → 0.12 | 208 | 98 |
| s5 | s4's process, warm, pool 32 | 0.30 → 0.19 | 189 | 97 |

When the virtual users drift apart, the bursts dissolve and the simple p95 falls below 200 ms
(about 100 ms once mixed). When they stay in lockstep (the 15-minute run held it for its whole
duration, p95 450–522 ms in every minute), it stays near 480 ms. What keeps or breaks the lockstep
was not determined: server warmth was ruled out (s5).

### Tuning

None was applied: no measurement justified a change.

* **Statement cache (DA6)**: not raised, for the reason in Diagnosis 3.
* **Pool test-before-acquire** (sqlx pings each connection on every acquire): turning it off in an
  experiment build changed the CPU per close, reopen and read by about 5–8 %, within the
  run-to-run spread of the same measurement. Not applied.
* **Pool size (DA5)**: 16 instead of 32 gave 306 ms (s3) against 189–208 ms for 32 (s2, s4, s5).
  The difference is confounded with the lockstep state, so it is no evidence for a change. 32 kept.
* **Table caches**: `Opened_table_definitions` 0 and `Table_open_cache_overflows` 0, with 227
  misses for 3.6 M hits. `table_definition_cache` and `table_open_cache` (8,000 each) are
  sufficient at this volume. Unchanged.

### Conclusion

**Targets not met on this run.** NFR-PERF-003: simple p95 486 ms (target < 200 ms).
NFR-PERF-002: 197.0 req/s achieved, with 2,650 dropped iterations (1.5 %) in the bursts. The
board N+1 is gone (board p95 10.9 s → 203 ms, list p95 10.7 s → 164 ms). The remaining tail comes
from the scenario's lockstep bursts. They saturate the 4 cores, and planner shares those cores
with a load generator and proxies that use as much CPU as planner itself. No code defect like the
board N+1 was found on the slow operations: close, reopen and card move are the 21–24 statements
of their specified locking, with no lock waits, and Work Item read is 8 statements. The largest
reducible cost in planner, the statement-cache misses, is a consequence of DA2. These numbers
cannot say whether a production-like machine, with the load generator elsewhere, meets
NFR-PERF-003. That is still the official run's to show.

### Other findings

* **Board read: on-disk temporary tables.** The tags query of each card page
  (`… work_item_tags JOIN tags … ORDER BY wt.work_item_id, t.id`) is planned from `tags` with
  "Using temporary; Using filesort", and the `mediumtext` description column puts that
  temporary table on disk: 3 per board read (27,900 in the run). Not changed here (the board read
  is a list operation).
* `perf/p95.sh` and the seeder worked as documented against `c4c02cb`.

## Third indicative run on the Raspberry Pi 5 (reduced scale, uniform load), 2026-12-07

**Indication only, like the first two runs; not the full-volume, production-like run of #127.**
The rerun after the load script was changed to meet NFR-PERF-006 (uniform load, no lockstep) and
the sustain and error criteria of NFR-PERF-002 (0 % dropped, 0 % errors), as decided by the user
on 2026-12-07. Same machine, scale and scenario as the second run otherwise. The official
full-volume run on a production-like machine is still pending.

### Change to the load script

`perf/load.js`, in the commit that adds this section:

* **Per-user offsets (NFR-PERF-006).** Each virtual user starts its 19-step cycle at its own
  offset. The offsets are a random permutation, drawn by a seeded PRNG (mulberry32,
  `OFFSET_SEED`, default 127), of a balanced assignment: every step is the starting point of
  `VUS / 19` users, rounded (with the defaults, 6 users for each of steps 0–4 and 5 for each of
  steps 5–18). The same seed gives the same offsets. `setup()` brings each user to the state
  its offset needs: it replays the steps before the offset in cycle 0 (create the Work Item,
  Sprint or Release the next step acts on), one `http.batch` per step, tagged `kind: setup`,
  before the measured scenario starts; any refusal aborts the run. It logs the seed, the offset
  of every user and the instant the scenario starts. Operation mix, rate (200/s), virtual users
  (100) and duration (15 min) are unchanged; the cycle itself is unchanged.
* **0 % dropped (NFR-PERF-002).** Threshold `dropped_iterations: ['count==0']`: k6 counts an
  iteration as dropped when the arrival rate calls for it and no virtual user is free.
* **0 % errors (NFR-PERF-002).** Threshold `http_req_failed: ['rate==0']`, with a response
  callback per operation: 2xx and the 4xx listed for that operation in `EXPECTED_4XX` are not
  failures; a missing response (connection error, timeout), a 5xx or any other status is.
  `EXPECTED_4XX` is empty: no step of the cycle provokes a refusal on purpose, so any 4xx fails
  the run.
* Checked before the run against a local stub server: the run passes when every request
  succeeds; it fails on `dropped_iterations` when the stub answers in 0.7 s (1,323 dropped in
  20 s); it fails on `http_req_failed` when an unlisted 409 is returned, and does not when the
  409 is listed; a refusal in `setup()` aborts the run.

### Set-up

As in the second run (same hardware, MariaDB image and configuration, server configuration,
Caddy site, k6 2.4.0 image), except:

| Item | Value |
|------|-------|
| Code | Server and `seed` freshly built `--release` (`lto = "fat"`, `codegen-units = 1`) from `3897f1c`; HEAD moved to `f484749` (functional-spec text only) during the run, so the server code is the same. Load script: `perf/load.js` of this section's commit |
| MariaDB | New throwaway `mariadb:11.8` (11.8.9) container, port published on `127.0.0.1` (through `docker-proxy`), `deploy/mariadb/planner.cnf`, accounts from `deploy/sql/accounts.sql` with host `'%'` |
| Reverse proxy | Throwaway Caddy 2.10.2 (`caddy:2.10.2`, host network) with `deploy/caddy/Caddyfile` for site `localhost:18443`, internal CA; global options `admin off` and `auto_https disable_redirects`, because another Caddy on the Pi holds ports 80, 443 and 2019 |
| Load | `perf/load.js` with its defaults (`RATE=200`, `VUS=100`, `DURATION=15m`, `OFFSET_SEED=127`) through Caddy over HTTPS |
| Percentiles | `perf/p95.sh --from 2026-12-07T20:48:01.484Z --to 2026-12-07T21:03:01.838Z` over the server log: from the scenario start logged by `setup()` to the end of k6, so the 865 setup requests are outside the window |
| Other load on the Pi | Idle before the run (load average 3.1, just after seeding). Resident, not part of the test: as in the second run |

Scale and seeding: the first two runs' command
(`--projects 100 --users 101 --owner-groups 100 --work-items 400 --comments 4000 --audit 20000`);
seeding took 2 min 22 s and its verification passed. CPU per process was sampled every second
for the whole run (only `/proc/stat` and the five named processes, so the sampler's own cost is
negligible).

### Result

k6 exit code 0: **all three thresholds passed.** `perf/p95.sh` exit status 0.

| Threshold | Result |
|-----------|--------|
| `http_req_duration{kind:simple}` p(95) < 200 | ✓ 56.07 ms (k6, client side) |
| `dropped_iterations` count == 0 | ✓ 0 |
| `http_req_failed` rate == 0 | ✓ 0.00 % (0 of 180,866, setup included) |

Comparison with the earlier runs:

| | First run (`0cf6a32`) | Second run (`c4c02cb`) | Third run (`3897f1c`, uniform) |
|---|---|---|---|
| Iterations (k6) | 119,772 (132.8/s) | 177,353 (197.0/s) | **180,001 in the 15-min scenario (200.00/s)**, all checks passed |
| Dropped iterations | 60,229 (33.5 %) | 2,650 (1.5 %) | **0 (0 %)** |
| Failed requests (k6) | 0 | 0 | **0** (no connection error, no timeout) |
| Server statuses | 200, 201, 204 only | 200, 201, 204 only | **200: 132,635; 201: 37,893; 204: 9,473**; no 4xx, no 5xx |
| Server ERROR lines | 0 | 0 | 0 |
| Simple p95 (server) | 330 ms | 486 ms | **52 ms** |
| Simple p95 (k6) | 334.11 ms | 500.13 ms | **56.07 ms** |
| Top operation's share of each second (mean) | — | 45 % | **10.5 %** (max 14.7 %; uniform mix: 1/19 per step, 2/19 for Work Item read) |

Errors by status (server log and k6): 0 of each kind. No 5xx, no 4xx (none expected), no 429,
no 503 (`POOL_EXHAUSTED`, `RETRY_EXHAUSTED`), and no failed request without a response. The only
WARN line of the server log is the start-up `migration_backup_assumed` of the fresh database.

Throughput: k6 started 180,001 iterations in the 900 s scenario (200.00/s). The server logged
180,001 responses between the scenario start and the end of k6 (900.35 s, 199.92/s); 179,991 of
them within the first 900 s, the other 10 being the requests in flight at the end. Per second,
the server answered between 169 and 232 requests (mean 199.99).

Server request log, ms (nearest rank):

| Kind | Run | Count | p50 | p90 | p95 | p99 | max |
|------|-----|------:|----:|----:|----:|----:|----:|
| simple | first | 94,558 | 159 | 303 | 330 | 379 | 578 |
| simple | second | 140,013 | 21 | 400 | 486 | 600 | 1,060 |
| simple | third | 142,107 | 19 | 41 | **52** | 87 | 373 |
| list | first | 25,214 | 238 | 10,498 | 10,716 | — | — |
| list | second | 37,272 | 18 | 116 | 164 | 248 | 783 |
| list | third | 37,894 | 12 | 29 | 37 | 61 | 271 |
| all | first | 119,772 | — | — | 8,578 | — | — |
| all | second | 177,285 | 20 | 340 | 465 | 582 | 1,060 |
| all | third | 180,001 | 17 | 39 | 49 | 82 | 373 |

Per operation, third run (ms):

| Kind | Operation | Count | p50 | p90 | p95 | p99 | max | Second run p95 |
|------|-----------|------:|----:|----:|----:|----:|----:|---------------:|
| simple | Card move | 9,476 | 35 | 61 | 73 | 132 | 373 | 336 |
| simple | Work Item close | 9,473 | 31 | 58 | 69 | 121 | 364 | 647 |
| simple | Work Item reopen | 9,475 | 29 | 54 | 66 | 122 | 343 | 575 |
| simple | Tag application | 9,478 | 27 | 50 | 60 | 112 | 290 | 97 |
| simple | Work Item delete | 9,473 | 24 | 44 | 53 | 96 | 244 | 212 |
| simple | Work Item create | 9,470 | 21 | 39 | 47 | 87 | 352 | 177 |
| simple | Work Item update | 9,477 | 20 | 36 | 44 | 78 | 277 | 32 |
| simple | Sprint close | 9,472 | 16 | 30 | 37 | 65 | 162 | 33 |
| simple | Release release | 9,471 | 15 | 29 | 35 | 70 | 195 | 44 |
| simple | Sprint activate | 9,472 | 14 | 27 | 33 | 56 | 162 | 24 |
| simple | Comment create | 9,479 | 14 | 26 | 33 | 64 | 242 | 26 |
| simple | Release create | 9,470 | 13 | 24 | 30 | 57 | 281 | 24 |
| simple | Sprint create | 9,474 | 13 | 24 | 30 | 54 | 310 | 36 |
| simple | Work Item read, new and seeded | 18,947 | 11 | 22 | 27 | 46 | 160 | 508 |
| list | Board | 9,473 | 23 | 42 | 51 | 88 | 271 | 203 |
| list | Comments of a Work Item | 9,474 | 12 | 23 | 28 | 52 | 179 | 201 |
| list | Audit log, newest first | 9,470 | 9 | 18 | 22 | 38 | 128 | 13 |
| list | Work Item page | 9,477 | 8 | 16 | 20 | 35 | 131 | 38 |

The second run's slow mode (close, reopen, card move and the reads after them in the bursts) is
gone. Some operations the second run caught between bursts (update, Sprint and Release steps,
audit) are a little slower now. They are no longer timed in the calm seconds; they share every
second with an even part of the writes.

### Uniformity of the load (NFR-PERF-006)

From the server request log, per second over the 900 s window:

| Measure | Third run | Second run (lockstep) |
|---------|-----------|-----------------------|
| Writes per second (non-GET) | mean 136.8, sd 6.3, p1 123, p99 151, min 108, max 167 | ≈ 300 card moves, closes and reopens within ≈ 1.5 s every ≈ 9.5 s, then calm |
| Card moves + closes + reopens per second | mean 31.6, sd 4.1, max 43 | bursts as above |
| Writes per minute | 8,202 – 8,221 (all 15 minutes) | — |
| Top operation's share of the second | mean 10.5 %, max 14.7 % | mean 45 % |

The per-second write count varies less than a Poisson stream of the same mean would (sd 6.3
against 11.7): the load is flatter than random arrivals, with no burst. A small regular ripple
remains, because the offsets are fixed and each user's cycle lasts 9.5 s (two cycles in 19 s).
Folded on 19 s, the mean writes per second range from 129.5 to 143.8 (± 5 % around 136.8), and
the card moves, closes and reopens from 23.8 to 34.7 per second (around 31.6). The second run's
lockstep sent about 200 of those per second in each burst and almost none between them.

### CPU and counters

CPU per process, mean over the run (cores of 4):

| Run | Machine busy | MariaDB | planner-server | k6 | docker-proxy | Caddy | Other |
|-----|-------------:|--------:|---------------:|---:|-------------:|------:|------:|
| Third run, 15 min, uniform | 3.37 (p50 3.36, p95 3.53, max 3.92) | 0.63 | 0.39 | 0.74 | 0.35 | 0.16 | 1.09 |
| Second run's 3-min lockstep sample: bursts | 3.91 | 0.95 | 0.48 | 0.86 | 0.39 | 0.16 | 1.07 |
| Second run's 3-min lockstep sample: whole | 3.37 | 0.68 | 0.39 | 0.73 | 0.33 | 0.16 | 1.08 |

The same work costs the same mean CPU as before (3.37 cores), but now spread evenly: the busiest
second used 3.92 cores and 95 % of the seconds used at most 3.53, where the lockstep bursts held
3.91 cores for whole seconds. The Pi still runs close to its limit, and the load generator and
its topology (k6, docker-proxy, Caddy: 1.25 cores) use more CPU than planner (MariaDB and server:
1.02 cores). 1-minute load average between 3.8 and 11.6, mean 9.2 (second run: mean 13.3).

MariaDB global status, delta over the run (setup included):

| Counter | Second run | Third run | Reading |
|---------|-----------:|----------:|---------|
| `Com_stmt_execute` | 2,090,994 | 2,132,713 | ≈ 11.8 statements per request, as before |
| `Com_stmt_prepare` | 1,006,675 | 1,014,914 | still **48 % of executions need a prepare** (DA6; second run, Diagnosis 3) |
| `Max_used_connections` | 34 | 34 | the 32 pool connections all opened |
| `Created_tmp_disk_tables` | 27,900 | 28,434 | 3 per board read, as before |
| `Innodb_deadlocks`, `Innodb_row_lock_waits` | 0, 0 | 0, 0 | no lock waits, so no L4 retry cause |
| `Opened_table_definitions` | 0 | 0 | |
| `Table_open_cache_misses` / hits | 227 / 3.6 M | 226 / 3.7 M | `Table_open_cache_overflows` 0 |
| Buffer pool reads / read requests | 23,936 / 11.8 M | 25,622 / 12.1 M | 99.8 % hits |

### Tuning

None. No server code or configuration changed since the second run; the only change is the load
script, to the distribution the spec now requires.

### Conclusion

**Targets met on this run, at reduced scale on the Pi (indication only).**

* **NFR-PERF-002**: met. 180,001 requests in the 900 s scenario (200.00/s by k6; the server
  answered all 180,001, 199.92/s from the scenario start to the end of k6); 0 dropped (0 %); 0
  errors (0 %): no failed request, no 5xx, no 4xx (none expected).
* **NFR-PERF-003**: met for this volume. Simple p95 52 ms at the server (k6: 56.07 ms), target
  < 200 ms; slowest simple operation card move, p95 73 ms. Not at NFR-PERF-005's volume (400 Work
  Items per project instead of 10,000) nor NFR-PERF-001's 500 projects (100 here).
* **NFR-PERF-006**: met. Each virtual user starts at a seeded random offset of its cycle; the
  per-second mix is flat (top operation 10.5 % of a second on average, writes per second sd 6.3
  around 136.8, no burst).

The second run's tail came from the lockstep of the scenario, not from planner: with the same
server build and data volume, the uniform load brings the simple p95 from 486 to 52 ms. The Pi
remains a shared, nearly saturated machine (3.37 of 4 cores busy on average, with more of it used
by the load generator and proxies than by planner), so these numbers are no substitute for the
official run on a production-like machine. The statement-cache misses (DA6, 48 % of executions
prepared) and the board's on-disk temporary tables are unchanged; neither prevented the targets
here.

### Other findings

* `perf/p95.sh`, the seeder and the new `setup()` replay worked as documented; 865 setup requests,
  all 2xx.
* k6's own end-of-test rates (`http_reqs` 199.98/s, `iterations` 199.02/s) divide by the whole
  run, setup and graceful stop included (15 min 4.4 s); the scenario's rate is the 200.00
  iterations/s of its progress line.

## Full-volume run on the Raspberry Pi 5, 2026-12-08

By the user's decision of 2026-12-08 the full T11 volume (NFR-PERF-001, NFR-PERF-005) was run on
the development Raspberry Pi, and this run is recorded as the result of #127 (instead of a
production-like machine). One official run with the repository as it stands, then three
diagnostic runs to find the cause of its failure, on the same data and server process.

**Verdict: the acceptance criteria are not met by the official run.** k6 exit code 99
(`dropped_iterations` and `http_req_duration{kind:simple}` failed). The causes are not in the
server code: the load script cannot generate 200 req/s at the full volume on this machine
(Diagnosis 1), and MariaDB's buffer pool, at its 128 MiB default, holds 0.3 % of the 48 GB
dataset (Diagnosis 2). With both changed outside the repository (diagnostic run D3), every
threshold passed: k6 exit 0, server simple p95 70 ms.

### Feasibility

Measured before the full seed, with 4 projects at the full per-project volume (`--projects 4
--users 5 --owner-groups 4`, `--jobs 4`), in the throwaway MariaDB below:

| Item | Measured | Extrapolated to 500 projects |
|------|----------|------------------------------|
| Data directory per project | 95.1 MB (`audit_log.ibd` 63 MB, `comments.ibd` 20 MB, `work_items.ibd` 10 MB, 11 small tables) | 47.6 GB, plus 170 MB for an empty instance |
| Extra space during the load | none seen: the data directory at the end equalled the peak; no binary log (`log_bin` 0), redo log fixed at 96 MiB, 3 undo tablespaces of 10 MiB | — |
| Seeding time | 17.2 s per project with 4 filled concurrently | ≈ 36 min of fills, plus project provisioning |
| Free disk on `/` | 81 GB | ≈ 33 GB left, above the 10 GB margin |

The full volume fitted; the full seed confirmed the extrapolation.

### Set-up

As in the third indicative run (same hardware, MariaDB image, `deploy/mariadb/planner.cnf`,
accounts from `deploy/sql/accounts.sql` with host `'%'`, Caddy site `localhost:18443` with
`admin off`, `auto_https disable_redirects` and `local_certs`, k6 2.4.0 image on the host
network through Caddy over HTTPS), except:

| Item | Value |
|------|-------|
| Code | `46919da` (branch `feature/7-full-volume-performance-and-server-efficiency`); `planner-server` and `seed` `--release` (`lto = "fat"`, `codegen-units = 1`), built from `3c4c2b3`/`d3b239d` (later commits change documentation only) |
| MariaDB | New throwaway `mariadb:11.8` (11.8.9), named volume, port on `127.0.0.1` through `docker-proxy`; `innodb_buffer_pool_size` 128 MiB (default; `planner.cnf` does not set it) except in D3 |
| Server | One instance on `127.0.0.1:18127`, `dev/planner.env.example` values: `PLANNER_DB_POOL_MAX=32`, `PLANNER_RATE_IP_RPS=2000`, `PLANNER_RATE_IP_BURST=4000`, per-token limits 20/40, `PLANNER_LOG=info`, dummy explicit OIDC endpoints. The same process served the seed and all four runs |
| Load | `perf/load.js` defaults: `RATE=200`, `VUS=100`, `DURATION=15m`, `OFFSET_SEED=127` |
| Percentiles | `perf/p95.sh --from <scenario start logged by setup()> --to <end of k6>` |
| Sampling | CPU per process and `/proc/stat` per sample (≈ 1.5 s); in D2 and D3 also `/proc/diskstats` of the NVMe and InnoDB pending I/O and `Threads_running` each second |
| Other load on the Pi | As in the earlier runs (n8n, Portainer, Graphus, the dev Keycloak and MariaDB, another session's Keycloak and MariaDB). 1-minute load average before the official run 3.53 |

### Volume and seeding

`seed` with its defaults: 500 users (one administrator, 500 setup tokens), 500 projects, and per
project 10,000 Work Items, 100,000 comments and 500,000 audit entries (in total 5,000,000 Work
Items, 50,000,000 comments, 250,000,000 audit entries; 20 Sprints, 10 Releases, 10 tags per
project), `--owner-groups 100`. Seeding took **51 min 15 s** (`done in 3074.9s`): 7 min 26 s to
provision the 500 projects through the server (500 × 200), then the fills at 18–23 s per project
with 4 concurrent. The seeder's verification passed (central counts and projects 0, 250, 499).
Data directory after seeding: **47.8 GB**; free disk on `/` 38.7 GB.

### Official run (repository as it stands)

k6 exit code 99. `perf/p95.sh` exit status 0.

| Criterion | Result |
|-----------|--------|
| k6 `http_req_duration{kind:simple}` p(95) < 200 | ✗ **773.05 ms** |
| k6 `dropped_iterations` count == 0 | ✗ **84,304** (92.1/s) |
| k6 `http_req_failed` rate == 0 | ✓ 0 of 96,563 |
| Throughput | **105.5 req/s** (95,698 iterations in the scenario): 200 req/s not sustained (NFR-PERF-002) |
| Server simple p95 (`perf/p95.sh`) | 97 ms (p50 32, p99 158; 75,553 requests), but at half the required load, so NFR-PERF-003 is not verified |
| Server list p95 | 103 ms |
| Statuses | 200: 70,509; 201: 20,151; 204: 5,038; no 4xx, no 5xx, no ERROR line |

k6 measured 773 ms where the server measured 97 ms, and an iteration took 699 ms on average for a
request of 275 ms: k6 itself was the bottleneck.

### Diagnosis

**1. The load script spends 8 ms of CPU per manifest access.** `perf/load.js` keeps the manifest
in a `SharedArray` and reads `manifest[0]` in `request()` and in the step builders. k6 serialises
`SharedArray` elements and decodes the element again on every access. At the full volume the
manifest is 86 KB (500 tokens, 500 projects), against about 17 KB at the reduced scale. Measured
with k6 2.4.0 on the idle Pi, one VU, the real manifest: **8.22 ms per `manifest[0]` access**,
0.0003 ms for a field of a cached object. Under the official run, k6 used **2.24 of the 3.84 busy
cores** (MariaDB 0.57, server 0.29, docker-proxy 0.27, Caddy 0.12), against 0.74 cores at 200
req/s in the third indicative run. Diagnostic copy of the script (not committed): the same file
with `const M = manifest[0];` once per VU after the `SharedArray` declarations and every
`manifest[0]` replaced by `M`. The requests sent are the same.

**2. With the script fixed, ~1 s stalls of MariaDB disk reads drop iterations.** Runs D1 and D2
used the diagnostic script. k6 used 0.23 cores and 200 req/s were sent, but 178 (D1) and 215
(D2) iterations were dropped. The drops happen in a few seconds per run in which every request
takes about 1 s (server per-second p95 813–1,242 ms at the three worst seconds of D2). In those
seconds:

* CPU use falls (machine 1.7–2.2 busy cores against 2.6–2.9 around them): the server waits;
* the NVMe's mean time per I/O rises to 6–16 ms (2.29 ms on average over D2, p99 7.4 ms);
* InnoDB has up to 30 pending page reads, and `Threads_running` reaches 33: all 32 pool
  connections are inside MariaDB waiting for reads (mean 10.4 over D2), and the requests
  behind them hold all 100 k6 VUs.

The volume of reads is the cause. The 128 MiB buffer pool holds 0.3 % of the 47.8 GB of data;
D2 read **1.95 M pages from disk** (31.9 GB in 15 min, 2,160 reads/s, plus 1,590 writes/s) for
18.3 M page requests: 89.3 % hits, about 11 disk reads per request. At the reduced scale the
same pool had 99.8 % hits.

**3. Buffer pool raised to 4 GiB (D3, `SET GLOBAL innodb_buffer_pool_size`, no restart).** All
thresholds passed. Disk reads fell from 1.95 M to 167 k (99.1 % hits), the NVMe from 2,160 to 179
reads/s and from 1,590 to 358 writes/s, `Threads_running` to a mean of 3.5 (max 21). The Pi's
available memory stayed at 4.1 GB or more during D3.

### Diagnostic runs

Same data and server process as the official run. Before D2 and D3, the Sprints that the previous
run left active (it stops mid-cycle) were closed through the API (8 before D2, 7 before D3). D1
did not do this: its 60 409 responses are all `sprints/{id}/activate` in the 3 projects with such
a Sprint (`perf_0038`, `perf_0069`, `perf_0095`, 20 each). They come from reusing the data, not
from the server.

| | Official | D1 | D2 | D3 |
|---|---|---|---|---|
| Load script | repository | cached manifest | cached manifest | cached manifest |
| Buffer pool | 128 MiB | 128 MiB | 128 MiB | **4 GiB** |
| k6 exit | 99 | 99 | 99 | **0** |
| Requests in the scenario (k6) | 95,698 (105.5/s) | 179,823 (200.0/s) | 179,786 (200.0/s) | **180,001 (200.0/s)** |
| Dropped iterations | 84,304 | 178 | 215 | **0** |
| Failed requests | 0 | 60 (409, see above) | 0 | **0** |
| k6 simple p95 | 773.05 ms | 156.93 ms | 192.09 ms | **73.11 ms** |
| Server simple p95 / p99 / max | 97 / 158 / 1,318 | 153 / 259 / 1,245 | 188 / 300 / 1,310 | **70 / 116 / 395** |
| Server list p95 | 103 | 181 | 210 | 55 |
| CPU busy (cores of 4) | 3.84 | 2.62 | 2.87 | 2.41 |
| MariaDB / server / k6 / docker-proxy / Caddy | 0.57 / 0.29 / 2.24 / 0.27 / 0.12 | 0.93 / 0.46 / 0.23 / 0.40 / 0.20 | 1.01 / 0.48 / 0.24 / 0.42 / 0.21 | 0.76 / 0.42 / 0.22 / 0.37 / 0.19 |

Server p95 per operation (ms, `perf/p95.sh`):

| Kind | Operation | Official | D2 | D3 |
|------|-----------|---------:|---:|---:|
| simple | Card move | 136 | 257 | 107 |
| simple | Work Item close | 122 | 254 | 107 |
| simple | Work Item reopen | 91 | 220 | 99 |
| simple | Tag application | 102 | 200 | 88 |
| simple | Work Item delete | 103 | 230 | 77 |
| simple | Work Item create | 135 | 239 | 72 |
| simple | Work Item update | 77 | 176 | 62 |
| simple | Sprint close | 55 | 129 | 50 |
| simple | Release release | 61 | 104 | 48 |
| simple | Sprint activate | 46 | 93 | 45 |
| simple | Comment create | 70 | 127 | 44 |
| simple | Work Item read, new and seeded | 43 | 81 | 41 |
| simple | Release create | 54 | 96 | 40 |
| simple | Sprint create | 56 | 104 | 39 |
| list | Board | 146 | 304 | 81 |
| list | Comments of a Work Item | 62 | 120 | 54 |
| list | Work Item page | 54 | 112 | 34 |
| list | Audit log, newest first | 37 | 56 | 32 |

### Counters

MariaDB global status, delta over each run (setup included):

| Counter | Official | D2 | D3 | Reading |
|---------|---------:|---:|---:|---------|
| `Com_stmt_execute` | 1,144,797 | 2,130,181 | 2,132,763 | ≈ 11.8 per request, as at the reduced scale |
| `Com_stmt_prepare` | 544,763 | 1,015,798 | 1,016,663 | **47.6 % of executions prepared** (DA6; DA2 kept by the user's decision) |
| `Prepared_stmt_count` (after) | 3,200 | 3,201 | 3,201 | 32 connections × 100: every cache full |
| `Max_used_connections` | 34 | 34 | 35 | the 32 pool connections all opened (+ monitoring sessions) |
| `Opened_table_definitions` | 0 | 0 | 0 | 7,030 definitions open, below `table_definition_cache` = 8,000 |
| `Table_open_cache_misses` / hits | 1,036 / 1.96 M | 0 / 3.65 M | 0 / 3.66 M | the official run's misses are first opens: `Open_tables` reached 8,000 = `table_open_cache`, with 62 overflows; none after |
| `Innodb_deadlocks`, `Innodb_row_lock_waits` | 0, 0 | 0, 0 | 0, 0 | no L4 retry cause; no 503 `RETRY_EXHAUSTED` |
| Buffer pool disk reads / requests | 975 k / 9.9 M | 1.95 M / 18.3 M | 167 k / 18.2 M | 90.2 %, 89.3 %, **99.1 %** hits |
| `Innodb_data_read` / `_written` | 16.0 / 10.9 GB | 31.9 / 23.2 GB | 2.7 / 1.6 GB | |
| `Created_tmp_disk_tables` | 0 | 0 | 0 | the board's on-disk temporary tables are gone (`3c4c2b3`) |

Pool saturation: no `POOL_EXHAUSTED` (503), so no request waited past the 2 s acquire timeout.
In D2 all 32 connections were inside MariaDB only during the read stalls (`Threads_running` 33 in
9 of 711 seconds, mean 10.4); in D3 at most 21 (mean 3.5). L4 retries are still not observable
at `PLANNER_LOG=info`; the indirect evidence (no deadlock, no lock wait) says none happened.

### Tuning

No server code or committed configuration was changed: no measurement pointed at server code.

* **`PLANNER_DB_POOL_MAX` (DA5)**: 32 kept. In D3, at most 21 connections were busy, about 3.5 on
  average. The pool filled only while MariaDB waited for disk (D1, D2), and more connections would
  only have queued more reads on the same device.
* **Statement cache (DA6)**: unchanged; 47.6 % of executions prepared at 500 projects, the same
  ratio as at 100. D3 met every target with it. The DA2 alternatives are measured in
  [statement-cache-alternatives.md](statement-cache-alternatives.md).
* **Table caches**: `table_definition_cache` 8,000 holds the 7,030 definitions. `table_open_cache`
  8,000 is reached: 62 overflows in the official run, none afterwards. The table caches are
  sufficient at 500 projects with 970 tables of margin.
* **Buffer pool**: the change that made the run pass (D3), applied only to the throwaway instance
  for the diagnosis. It is a deployment setting outside `planner.cnf` and the spec. Whether to
  require it is left to the user (see Conclusion).

### Conclusion

**Official run: NFR-PERF-002 and NFR-PERF-003 not met.** 105.5 req/s with 84,304 dropped
iterations, k6 simple p95 773 ms. The server answered its share with a simple p95 of 97 ms, but
not under the required load.

The two causes found, with the evidence above, are outside the server code:

1. `perf/load.js` decodes the 86 KB manifest on every `manifest[0]` access (8.2 ms each), so k6
   takes 2.24 cores of the Pi at the full volume. A per-VU cached copy removes it (k6 0.23 cores,
   200 req/s sent) and sends the same requests.
2. MariaDB's 128 MiB default buffer pool against 47.8 GB of data: about 11 disk reads per request,
   with ~1 s stalls when the NVMe slows. A 4 GiB pool gives 99.1 % hits.

With both changed (D3): NFR-PERF-002 met (180,001 requests, 200.0/s, 0 dropped, 0 errors),
NFR-PERF-003 met (server simple p95 70 ms, slowest simple operations card move and close at 107
ms), NFR-PERF-006 met (same offsets). D3 is a diagnostic run, not the result of the repository as
it stands. A rerun of the official procedure needs both changes in the repository first.

## Official full-volume run on the Raspberry Pi 5, 2026-12-08

The official run of #127 after the user's decisions of 2026-12-08: `perf/load.js` reads the
manifest once per virtual user (`3a4f662`) and `deploy/mariadb/planner.cnf` sets
`innodb_buffer_pool_size = 4G` (`cce6b4f`, required by
[database-schema.md](../technical-spec/database-schema.md#required-server-settings)). Fresh
full-volume seed, then one 15-minute run with the committed files, the procedure above and the
set-up of the [previous full-volume run](#full-volume-run-on-the-raspberry-pi-5-2026-12-08).

**Verdict: the acceptance criteria are not met.** k6 exit code 99: `dropped_iterations` failed
with **167** dropped iterations (0.09 % of the 180,001 due). The two other thresholds passed (k6
simple p95 155.5 ms, 0 errors), and the server simple p95 is **151 ms** (`perf/p95.sh` exit 0).
The drops come from one ~1.3 s stall at 14:35:04 in which the NVMe completed almost no I/O (see
Diagnosis). Its root cause below the block device was not determined, so no fix was applied.

### Set-up

As in the previous full-volume run (same hardware, `mariadb:11.8` 11.8.9 throwaway container and
named volume, accounts from `deploy/sql/accounts.sql` with host `'%'`, server environment, Caddy
2.10.2 site `localhost:18443`, k6 2.4.0 image on the host network through Caddy over HTTPS with
`K6_INSECURE_SKIP_TLS_VERIFY=true`), except:

| Item | Value |
|------|-------|
| Code | `cce6b4f` (branch `feature/7-full-volume-performance-and-server-efficiency`). `planner-server` and `seed` `--release` (`lto = "fat"`, `codegen-units = 1`): the same server and seeder code as in the previous run (`d3b239d`; later commits change documentation, the load script and `planner.cnf` only) |
| MariaDB | `deploy/mariadb/planner.cnf` as committed: `innodb_buffer_pool_size` 4 GiB (`@@innodb_buffer_pool_size` = 4,294,967,296 checked at start), `table_definition_cache` and `table_open_cache` 8,000; `log_bin` 0 |
| Server | New process, started on the empty instance; it served the seed and the run. `PLANNER_DB_POOL_MAX=32`, `PLANNER_RATE_IP_RPS=2000`, `PLANNER_RATE_IP_BURST=4000`, per-token limits 20/40, `PLANNER_LOG=info` |
| Load | `perf/load.js` of `3a4f662` with its defaults: `RATE=200`, `VUS=100`, `DURATION=15m`, `OFFSET_SEED=127` (per-step offsets `[6,6,6,6,6,5,…,5]`, as before) |
| Run window | k6 14:24:07.184Z – 14:39:12.086Z; scenario start logged by `setup()` 14:24:11.679Z |
| Percentiles | `perf/p95.sh --from 2026-12-08T14:24:11.679Z --to 2026-12-08T14:39:12.086Z` over the server log |
| Sampling | Each ≈ 1.5 s: CPU per process and `/proc/stat`. Each second: `/proc/diskstats` of the NVMe (BIWIN CE430T5D100-512G); InnoDB pending I/O, buffer-pool reads, dirty pages, checkpoint age and `Threads_running`. Each 5 s: `MemAvailable` and `mariadbd` RSS |
| Other load on the Pi | As in the earlier runs (n8n, Portainer, Graphus, the dev Keycloak and MariaDB, another session's Keycloak and MariaDB), plus a rust-analyzer of 2.6 GB RSS. 1-minute load average 3.20 at the start (just after seeding). Memory available 3,245 MiB at the start, at least 2,712 MiB during the run (D3: at least 4.1 GB); the 512 MiB swap file, on the same NVMe, was full |

### Volume and seeding

`seed` with its defaults, on the empty instance: 500 users (one administrator), 500 projects and
per project 10,000 Work Items, 100,000 comments and 500,000 audit entries, `--owner-groups 100`.
**52 min 9 s** (`done in 3129.4s`, fills 18–23 s per project with 4 concurrent). The seeder's
verification passed (central: 500 users, 500 active projects; `perf_0000`, `perf_0250`,
`perf_0499`: 10,000 / 100,000 / 500,000). Data directory after seeding **47.8 GB**
(47,844,051,499 bytes); manifest 86,491 bytes; free disk on `/` 36 GB. The run started 17 s
after the seed ended, with 3,134 dirty pages in the buffer pool.

### Result

| Criterion | Result |
|-----------|--------|
| k6 exit code 0 | ✗ **99** |
| k6 `http_req_duration{kind:simple}` p(95) < 200 | ✓ 155.5 ms (p90 104.5, median 20.1, max 1.5 s) |
| k6 `dropped_iterations` count == 0 | ✗ **167** (179,834 of 180,001 iterations sent, 199.06/s) |
| k6 `http_req_failed` rate == 0 | ✓ 0 of 180,699 (865 of them in `setup()`) |
| Server simple p95 < 200 ms (`perf/p95.sh`) | ✓ **151 ms** (p50 18, p90 100, p99 288, max 1,504; 141,974 requests) |
| Server list p95 | 123 ms (p99 293; 37,860 requests) |
| Statuses | 200: 132,507; 201: 37,860; 204: 9,467; no 4xx, no 5xx; no WARN or ERROR line in the window |
| k6 VUs in use | at most 99 of 100 |

Server p95 per operation (ms, `perf/p95.sh`; the previous run's D3 for comparison):

| Kind | Operation | p95 | p99 | D3 p95 |
|------|-----------|----:|----:|-------:|
| simple | Work Item close | 244 | 411 | 107 |
| simple | Card move | 234 | 364 | 107 |
| simple | Work Item reopen | 217 | 364 | 99 |
| simple | Tag application | 200 | 335 | 88 |
| simple | Work Item delete | 178 | 271 | 77 |
| simple | Work Item create | 161 | 282 | 72 |
| simple | Work Item update | 140 | 267 | 62 |
| simple | Sprint close | 121 | 201 | 50 |
| simple | Release release | 109 | 188 | 48 |
| simple | Sprint activate | 107 | 178 | 45 |
| simple | Comment create | 107 | 196 | 44 |
| simple | Release create | 94 | 158 | 40 |
| simple | Sprint create | 93 | 164 | 39 |
| simple | Work Item read, new and seeded | 83 | 252 | 41 |
| list | Board | 175 | 301 | 81 |
| list | Comments of a Work Item | 111 | 261 | 54 |
| list | Audit log, newest first | 97 | 359 | 32 |
| list | Work Item page | 78 | 236 | 34 |

Server latency and InnoDB per minute (all requests; disk reads = `Innodb_buffer_pool_reads`):

| Minute (UTC) | Requests | p50 | p95 | p99 | > 1 s | Disk reads/s | `Threads_running` mean / max |
|--------------|---------:|----:|----:|----:|------:|-------------:|-----------------------------:|
| 14:24 (from :11) | 9,655 | 60 | 364 | 563 | 0 | 1,736 | 7.7 / 25 |
| 14:25 | 11,999 | 42 | 237 | 346 | 0 | 311 | 7.4 / 33 |
| 14:26 | 11,976 | 38 | 234 | 342 | 0 | 250 | 5.4 / 16 |
| 14:27 | 12,025 | 28 | 182 | 280 | 0 | 237 | 6.1 / 27 |
| 14:28 | 11,998 | 21 | 155 | 260 | 0 | 188 | 4.6 / 20 |
| 14:29 | 11,974 | 17 | 98 | 151 | 0 | 176 | 4.2 / 21 |
| 14:30 | 12,028 | 15 | 93 | 160 | 0 | 161 | 5.1 / 20 |
| 14:31 | 11,991 | 14 | 88 | 138 | 0 | 145 | 4.2 / 15 |
| 14:32 | 12,008 | 12 | 81 | 133 | 0 | 138 | 3.6 / 14 |
| 14:33 | 11,993 | 14 | 93 | 152 | 0 | 137 | 4.2 / 20 |
| 14:34 | 12,008 | 14 | 82 | 134 | 0 | 123 | 4.5 / 17 |
| 14:35 | 11,838 | 14 | 97 | 318 | **88** | 116 | 4.5 / **33** |
| 14:36 | 11,997 | 14 | 76 | 120 | 0 | 118 | 4.1 / 12 |
| 14:37 | 12,002 | 14 | 81 | 127 | 0 | 109 | 4.1 / 15 |
| 14:38 | 11,996 | 12 | 65 | 101 | 0 | 103 | 3.1 / 9 |
| 14:39 (to :12) | 2,346 | 12 | 68 | 109 | 0 | 85 | 2.9 / 7 |

### Diagnosis

**1. One ~1.3 s stall at 14:35:04 drops the iterations.** The server completed 48 requests in
14:35:04 (about 200 in every other second), then 88 requests of 17 different operations, reads
and writes alike, finished between 14:35:05.359 and 14:35:05.861 after more than 1 s (max 1,504
ms). At 14:35:04 `Threads_running` was 33: all 32 pool connections were inside MariaDB. With every
request blocked for about 1.3 s, the 100 VUs are all busy after about 0.5 s and the arrival rate
then has no free VU for about 0.8 s × 200/s ≈ 160 iterations, the size of the 167 dropped. No
other second came close (the next worst, 14:24:21, completed 123 requests with a max of 942 ms,
in the warm-up described in point 3).

**2. In that second the NVMe nearly stopped completing I/O.** `/proc/diskstats` of the NVMe, one
sample per second:

| Second ending (UTC) | Reads | Writes | Flushes | Busy ms | Weighted ms | ms per I/O |
|---------------------|------:|-------:|--------:|--------:|------------:|-----------:|
| 14:35:03.5 (typical) | 143 | 728 | 247 | 532 | 2,189 | 2.0 |
| 14:35:04.5 | 94 | 94 | 36 | 516 | 7,230 | 32 |
| 14:35:05.6 | 10 | 836 | 209 | 984 | 42,304 | 40 |
| 14:35:06.6 (typical) | 69 | 752 | 252 | 520 | 2,042 | 1.9 |

Over the whole run the device averaged 667 writes and 231 flushes per second at 2.2 ms per I/O
(p99 of the per-second means 5.5 ms); 14:35:05.6 is the maximum at 40 ms. The I/O that MariaDB
issued in 14:35:04 was not unusual: no burst of reads (InnoDB pending reads 0–1, 95 buffer-pool
disk reads), checkpoint age 14.8 MB of a 96 MiB redo log, `Innodb_log_waits` 0,
`Innodb_buffer_pool_wait_free` 0. The device completed few I/Os for about a second and then
finished the queue late. CPU fell in that sample (machine 1.78 busy cores, MariaDB 0.31, against
about 2.5 and 0.8 around it): the processes were waiting, not computing. The same pattern without
a request stall happened once more, at 14:37:56 (22,423 weighted ms, 18 ms per I/O). The NVMe was
at 41.9 °C after the run and the Pi reported no throttling (`get_throttled=0x0`).

What made the device stall was not determined. `/proc/diskstats` counts the whole device, so
the other workloads on the Pi (resident containers, the swap file on the same NVMe, which was full
with 2.7–3.2 GB of memory available) cannot be told apart from MariaDB's own I/O, and the
device's internal behaviour (firmware, garbage collection) is not observable from the host. The
D3 diagnostic run had no stall of this size (server max 395 ms); the first two diagnostic runs
had ~1 s stalls, then attributed to the read volume of the 128 MiB pool. This run's pool hit rate
is the same as D3's (99.08 %), so a device-level stall at ordinary I/O volume happens even with
the 4 GiB pool.

**3. Cold buffer pool for the first five minutes.** The run started on a just-seeded instance:
the buffer pool held the pages the seeder wrote last, not the pages the load reads. Disk reads
fell from 1,736/s in the first minute to 237/s in the fourth and 103/s in the last, and server
p95 per minute from 364 ms to below 100 ms from 14:29 on. This raised the whole-run p95 (151 ms
against D3's 70 ms, which ran on a pool warmed by three earlier runs) but stayed under the
threshold.

### CPU and counters

Mean CPU over the run (cores of 4, 544 samples): machine 2.61; MariaDB 0.84, server 0.46, k6
0.23, `docker-proxy` 0.39, Caddy 0.20. The load-script fix holds at the full volume: k6 used 0.23
cores (2.24 in the previous official run) and sent 200 req/s.

MariaDB global status, delta over the run (setup included):

| Counter | Value | Reading |
|---------|------:|---------|
| `Com_stmt_execute` | 2,136,670 | 11.8 per request |
| `Com_stmt_prepare` | 1,016,095 | **prepare ratio 47.6 %** of executions (DA6; DA2 unchanged) |
| `Prepared_stmt_count` (after) | 3,201 | 32 connections × 100: every statement cache full |
| `Max_used_connections` | 34 | the 32 pool connections plus monitoring sessions |
| `Opened_table_definitions` | **0** | 7,030 definitions open, below `table_definition_cache` = 8,000 |
| `Table_open_cache_misses` / hits | **1,039** / 3.66 M | first opens of the fresh server: `Open_tables` 7,026 → 8,000 = `table_open_cache`, 65 overflows (as in the previous official run: 1,036, 62) |
| `Innodb_deadlocks`, `Innodb_row_lock_waits` | 0, 0 | no L4 retry cause; no 503 `RETRY_EXHAUSTED` |
| Buffer pool disk reads / read requests | 168,639 / 18.40 M | **99.08 % hits** |
| `Innodb_data_read` / `_written` | 2.8 / 7.4 GB | |
| `Innodb_log_waits`, `Innodb_buffer_pool_wait_free` | 0, 0 | no redo-log or free-page waits |
| `Created_tmp_disk_tables` | 0 | |

Pool saturation: no `POOL_EXHAUSTED` (503); all 32 connections were busy only at 14:35:04 (the
device stall) and once in 14:25 (`Threads_running` 33); per-minute means 2.9–7.7. L4 retries
are not observable at `PLANNER_LOG=info`; no deadlock and no lock wait means no retry cause.

### Conclusion

**#127 acceptance criteria: not met by this official run.** NFR-PERF-003 is met (k6 simple p95
155.5 ms, server simple p95 151 ms) and the error criterion of NFR-PERF-002 is met (0 errors), but
the 0 % dropped criterion of NFR-PERF-002 is not (167 dropped, 0.09 %). Both changes decided on
2026-12-08 work as measured in D3: k6 sends 200 req/s on 0.23 cores, and the buffer pool gives
99.08 % hits.

The drops come from one ~1.3 s stall in which the NVMe nearly stopped completing I/O, at an
ordinary I/O volume from MariaDB. No server code is implicated, and the cause below the block
device is not established. No change was made after the run.

## Official full-volume rerun on a quieted Raspberry Pi 5, 2026-12-08

By the user's decision of 2026-12-08 the
[official run](#official-full-volume-run-on-the-raspberry-pi-5-2026-12-08) was repeated after
quieting the Pi, to remove the other workloads and the full swap file as possible causes of its
device stall. Fresh full-volume seed, then one 15-minute run with the same committed files,
procedure and topology.

**Verdict: the acceptance criteria are not met.** k6 exit code 99: `dropped_iterations` failed
with **241** dropped iterations (0.13 % of the 180,001 due). The other thresholds passed (k6
simple p95 91.9 ms, 0 errors), and the server simple p95 is **88 ms** (`perf/p95.sh` exit 0). The
drops come from two stalls of about 1.2 s and 1.5 s (15:46:19 and 15:48:34) with the same NVMe
signature as the previous run, on a Pi with no other container running and no swap activity.
The cause below the block device was not determined, so no fix was applied.

### Conditions

| Item | Value |
|------|-------|
| Quieted Pi | Stopped with `docker stop` for the run (and started again after it): `n8n`, `graphus`, `portainer`, `docker-model-runner`, `mariadb`, `planner-ts-caddy`, `planner-dev-mariadb-1`, `planner-dev-keycloak-1`, and two testcontainers leftovers of earlier `planner-testkit` sessions (`mariadb:11.8`, `keycloak:26.8.2`; owner processes no longer alive). No container other than this run's MariaDB, Caddy and k6 ran during seed and run |
| Remaining processes | A rust-analyzer (2.6 GB RSS, idle) and the coordinating Claude session. 1-minute load average 2.97 at the start (just after seeding) |
| Memory and swap | Memory available 12.4 GB after quieting (8.0 GB before); the 512 MiB swap file on the NVMe was cycled (`swapoff -a`, then `swapon /var/swap`) and stayed empty: `swpd` 0 in every `vmstat` sample of the run, `si`/`so` 0, `pswpin`/`pswpout` unchanged over the run. Memory available 7.2–7.7 GB during the run. The page cache was not dropped (InnoDB reads its data files with `O_DIRECT`, and 12 GB were available) |
| Code | `5e61419` (branch `feature/7-full-volume-performance-and-server-efficiency`); `perf/load.js` of `3a4f662`, `deploy/mariadb/planner.cnf` of `cce6b4f`. `planner-server` and `seed` `--release`, the same server and seeder code as before (`cargo build --release` reported them up to date) |
| MariaDB | New throwaway `mariadb:11.8` (11.8.9), named volume, port on `127.0.0.1` through `docker-proxy`; `@@innodb_buffer_pool_size` 4,294,967,296, `table_definition_cache`/`table_open_cache` 8,000, `log_bin` 0, redo log 96 MiB |
| Server, proxy, load | As in the previous official run: new server process on the empty instance (served seed and run), `PLANNER_DB_POOL_MAX=32`, `PLANNER_RATE_IP_RPS=2000`/`4000`, `PLANNER_LOG=info`; Caddy 2.10.2 site `localhost:18443`; k6 2.4.0 image, host network, through Caddy over HTTPS, `load.js` defaults (`RATE=200`, `VUS=100`, `DURATION=15m`, `OFFSET_SEED=127`) |
| Run window | k6 15:44:29.908Z – 15:59:34.669Z; scenario start logged by `setup()` 15:44:34.279Z |
| Percentiles | `perf/p95.sh --from 2026-12-08T15:44:34.279Z --to 2026-12-08T15:59:34.669Z` over the server log |
| Sampling | As before (CPU per process ≈ 1.5 s; `/proc/diskstats` of the NVMe, InnoDB pending I/O, buffer-pool reads, dirty pages, checkpoint age and `Threads_running` each second; `MemAvailable` each 5 s), plus `vmstat 1` and `/proc/vmstat` before and after |

### Volume and seeding

`seed` with its defaults on the empty instance (500 users, 500 projects, per project 10,000 Work
Items, 100,000 comments, 500,000 audit entries, `--owner-groups 100`): **51 min 38 s**
(`done in 3097.6s`). The seeder's verification passed (central: 500 users, 500 active projects;
`perf_0000`, `perf_0250`, `perf_0499`: 10,000 / 100,000 / 500,000). Data directory **47.8 GB**
(47,845,112,363 bytes); manifest 86,491 bytes; free disk on `/` 38 GB. The run started 9 s after
the seed ended, with 1,356 dirty pages in the buffer pool.

### Result

| Criterion | Result |
|-----------|--------|
| k6 exit code 0 | ✗ **99** |
| k6 `http_req_duration{kind:simple}` p(95) < 200 | ✓ 91.92 ms (p90 64.7, median 14.8, max 1.62 s) |
| k6 `dropped_iterations` count == 0 | ✗ **241** (179,760 of 180,001 iterations sent, 198.95/s) |
| k6 `http_req_failed` rate == 0 | ✓ 0 of 180,625 (865 of them in `setup()`) |
| Server simple p95 < 200 ms (`perf/p95.sh`) | ✓ **88 ms** (p50 13, p90 61, p99 171, max 1,621; 141,922 requests) |
| Server list p95 | 67 ms (p99 137; 37,838 requests) |
| Statuses | 200: 132,467; 201: 37,838; 204: 9,455; no 4xx, no 5xx; no ERROR line; 32 WARN lines, all sqlx slow statements (> 1 s) in 15:48:35 |
| k6 VUs in use | 100 of 100 at the peak |

Server p95 per operation (ms, `perf/p95.sh`; the previous official run for comparison):

| Kind | Operation | p95 | p99 | Previous p95 |
|------|-----------|----:|----:|-------------:|
| simple | Card move | 140 | 233 | 234 |
| simple | Work Item close | 132 | 227 | 244 |
| simple | Work Item reopen | 122 | 214 | 217 |
| simple | Tag application | 113 | 187 | 200 |
| simple | Work Item create | 99 | 192 | 161 |
| simple | Work Item delete | 98 | 176 | 178 |
| simple | Work Item update | 83 | 152 | 140 |
| simple | Sprint close | 73 | 134 | 121 |
| simple | Release release | 67 | 116 | 109 |
| simple | Comment create | 67 | 133 | 107 |
| simple | Sprint activate | 63 | 113 | 107 |
| simple | Release create | 60 | 111 | 94 |
| simple | Sprint create | 58 | 113 | 93 |
| simple | Work Item read, new and seeded | 46 | 79 | 83 |
| list | Board | 102 | 189 | 175 |
| list | Comments of a Work Item | 68 | 117 | 111 |
| list | Work Item page | 45 | 93 | 78 |
| list | Audit log, newest first | 42 | 74 | 97 |

Server latency and InnoDB per minute (all requests; disk reads = `Innodb_buffer_pool_reads`):

| Minute (UTC) | Requests | p50 | p95 | p99 | > 1 s | Disk reads/s | `Threads_running` mean / max |
|--------------|---------:|----:|----:|----:|------:|-------------:|-----------------------------:|
| 15:44 (from :34) | 5,138 | 32 | 147 | 231 | 0 | 1,379 | 7.8 / 21 |
| 15:45 | 12,003 | 25 | 124 | 197 | 0 | 430 | 5.6 / 20 |
| 15:46 | 11,921 | 21 | 154 | 543 | **29** | 174 | 4.8 / 18 |
| 15:47 | 11,984 | 19 | 118 | 188 | 0 | 176 | 4.8 / 19 |
| 15:48 | 11,854 | 18 | 150 | 377 | **100** | 160 | 6.8 / **33** |
| 15:49 | 12,002 | 13 | 76 | 124 | 0 | 141 | 4.0 / 14 |
| 15:50 | 12,000 | 12 | 67 | 127 | 0 | 136 | 4.5 / 21 |
| 15:51 | 11,999 | 11 | 58 | 97 | 0 | 128 | 3.7 / 16 |
| 15:52 | 12,000 | 11 | 57 | 93 | 0 | 120 | 3.5 / 11 |
| 15:53 | 11,999 | 10 | 47 | 79 | 0 | 111 | 2.9 / 9 |
| 15:54 | 11,999 | 11 | 59 | 116 | 0 | 105 | 3.6 / 33 |
| 15:55 | 12,003 | 11 | 59 | 99 | 0 | 103 | 4.0 / 15 |
| 15:56 | 11,999 | 11 | 53 | 83 | 0 | 99 | 3.4 / 24 |
| 15:57 | 12,000 | 10 | 52 | 84 | 0 | 97 | 2.8 / 7 |
| 15:58 | 11,999 | 11 | 61 | 113 | 0 | 91 | 3.8 / 25 |
| 15:59 (to :34) | 6,860 | 11 | 62 | 100 | 0 | 89 | 3.6 / 12 |

### Diagnosis

**1. Two stalls drop the iterations.** At 15:46:19 the server completed 73 requests (about 200
in other seconds), then 29 requests finished after more than 1 s (max 1,403 ms) by 15:46:20.6.
At 15:48:34 it completed **no request at all**; `Threads_running` was 33 (all 32 pool
connections inside MariaDB), and 100 requests of every operation finished between 15:48:35.039
and 15:48:35.478 after more than 1 s (max 1,621 ms). In that second sqlx logged 32 statements
over 1 s (1.02–1.26 s), all writes (`INSERT` into `audit_log`, `comments`, `work_items`,
`sprints`, `work_item_tags`, `board_cards`; `UPDATE`; `DELETE`) across 32 different project
databases: every connection was blocked at once, not one table or project. As in the previous
run, a ~1.3 s block of every request leaves the 100 VUs busy and the arrival rate without a free
VU, which drops iterations; two stalls give the 241 dropped (167 for one stall before). Outside
the two stalls and the second after each, no request took more than 414 ms.

**2. In those seconds the NVMe nearly stopped completing I/O.** `/proc/diskstats` of the NVMe:

| Second ending (UTC) | Reads | Writes | Flushes | Busy ms | Weighted ms | ms per I/O |
|---------------------|------:|-------:|--------:|--------:|------------:|-----------:|
| 15:46:18.4 (typical) | 165 | 742 | 236 | 460 | 4,253 | 3.7 |
| 15:46:19.4 | 90 | 243 | 64 | 700 | 17,546 | **44** |
| 15:46:20.5 | 125 | 972 | 269 | 704 | 8,464 | 6.2 |
| 15:48:33.5 (typical) | 162 | 647 | 238 | 436 | 2,987 | 2.9 |
| 15:48:34.4 | 52 | 235 | 72 | 584 | 17,524 | **49** |
| 15:48:35.5 | 95 | 687 | 220 | 864 | 19,287 | 19 |

Over the run the device averaged 186 reads, 684 writes and 243 flushes per second at 2.4 ms per
I/O (p99 of the per-second means 7.1 ms); the two stall seconds are the maxima. MariaDB's I/O
demand was not unusual: InnoDB pending reads, writes and fsyncs 0 in the samples around both
stalls, buffer-pool disk reads 19–301 per second, checkpoint age 13–18 MB of the 96 MiB redo
log, `Innodb_log_waits` 0, `Innodb_buffer_pool_wait_free` 0. `vmstat` shows the I/O wait (`b`
up to 3, `wa` up to 24 %) and then the release: in 15:48:35, 288,022 interrupts and 1,185,418 context
switches per second with 83 % system time (about 30,000 interrupts and 65,000 switches in an
ordinary second), as the blocked work resumed; MariaDB used 2.62 cores in that sample. No NVMe,
PCIe or I/O error in the kernel log; `get_throttled=0x0`; NVMe 45.9 °C after the run.

**3. The quieted Pi removes the suspected external causes, and the stall remains.** No other
container ran, and the swap file was never touched (`swpd` 0, `si`/`so` 0 throughout), so neither
the other workloads nor swap I/O on the same NVMe caused these stalls. What made the device stop
completing I/O for about a second is not observable from the host (`/proc/diskstats` counts the
whole device; firmware behaviour, garbage collection and the PCIe link are not visible to it).
Observed and recorded only, not tested: the NVMe (BIWIN CE430T5D100-512G) runs on PCIe at
8.0 GT/s ×1 (Gen 3), and the kernel allows autonomous power-state transitions up to 100,000 µs
of latency (`nvme_core.default_ps_max_latency_us`).

**4. Cold buffer pool for the first minutes**, as before: disk reads fell from 1,379/s in the
first minute to 89/s in the last, and server p95 per minute from 147 ms to below 80 ms from
15:49 on.

### CPU and counters

Mean CPU over the run (cores of 4, 641 samples): machine 2.28; MariaDB 0.75, server 0.41, k6
0.21, `docker-proxy` 0.35, Caddy 0.18 (previous official run: 2.61, with the other workloads
running).

MariaDB global status, delta over the run (setup included):

| Counter | Value | Reading |
|---------|------:|---------|
| `Com_stmt_execute` | 2,135,970 | 11.8 per request |
| `Com_stmt_prepare` | 1,015,960 | prepare ratio 47.6 % of executions (DA6; DA2 unchanged) |
| `Prepared_stmt_count` (after) | 3,201 | 32 connections × 100 |
| `Max_used_connections` (after) | 34 | the 32 pool connections plus monitoring sessions |
| `Opened_table_definitions` | 0 | 7,030 definitions open, below `table_definition_cache` = 8,000 |
| `Table_open_cache_misses` / hits | 1,037 / 3.66 M | `Open_tables` 974 → 8,000 = `table_open_cache`, 63 overflows (as before) |
| `Innodb_deadlocks`, `Innodb_row_lock_waits` | 0, 0 | no L4 retry cause; no 503 |
| Buffer pool disk reads / read requests | 169,490 / 18.40 M | 99.08 % hits |
| `Innodb_data_read` / `_written` | 2.8 / 7.5 GB | |
| `Innodb_log_waits`, `Innodb_buffer_pool_wait_free` | 0, 0 | |
| `Created_tmp_disk_tables` | 0 | |

### Conclusion

**#127 acceptance criteria: not met by this rerun.** NFR-PERF-003 is met with more margin than
before (k6 simple p95 91.9 ms, server simple p95 88 ms) and the error criterion of NFR-PERF-002
is met (0 errors), but the 0 % dropped criterion of NFR-PERF-002 is not (241 dropped, 0.13 %).
Quieting the Pi lowered latency at every percentile but did not remove the device stalls: two
occurred with no other container and no swap activity. No server code is implicated (every
connection blocked at once in MariaDB writes across 32 databases while the NVMe completed almost
no I/O), and the cause below the block device is not established. No change was made after the
run.
