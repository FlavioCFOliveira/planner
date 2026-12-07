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
