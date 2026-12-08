# Prepared-statement cache: alternatives to DA2 qualified names, 2026-12-07

Task #210. On the Raspberry Pi runs of #127 ([performance.md](performance.md)), 48 % of the
statement executions needed a prepare (57 % on the first run), and the misses cost about 31 % of
the CPU of a write. The cause is [DA2](../technical-spec/architecture.md#database-access): every
project statement names `` `planner_<project>` ``, so each project has its own statement texts,
and the 100-entry LRU statement cache of each pooled connection (DA6) cannot hold the working
set of 100 projects. This file measures alternatives against DA2, so that the user can decide.
**Nothing here changes DA2, the specification or the committed server code**; the prototypes
live on a local branch that is not merged.

Indication only, like the #127 Pi runs: the Pi is not production-like and the load generator,
proxies, server and MariaDB share its four cores.

## A server fact that rules the `USE` options

MariaDB binds an unqualified table name to the default database **of the prepare**, not of the
execution. Measured on the throwaway server of this task (MariaDB 11.8.9), with databases `a`
and `b`, each with a table `t` holding `'A'` and `'B'`:

```sql
USE a; PREPARE s FROM 'SELECT v FROM t';
EXECUTE s;                    -- A
USE b; EXECUTE s;             -- A   (still reads a.t)
PREPARE s2 FROM 'INSERT INTO t VALUES (''x'')';   -- prepared while b is current
USE a; EXECUTE s2;            -- the row goes to b.t (a: 1 row, b: 2 rows afterwards)
```

The same holds for the binary protocol that sqlx uses (COM_STMT_PREPARE), measured with a sqlx
0.9.1 probe (`crates/planner-data-mariadb/examples/bind_probe.rs` on the prototype branch, same
tables):

```text
after USE a: A; after USE b, cached statement: A (DATABASE() = Some("b")); after clearing the cache: B
```

sqlx caches statements by SQL text per connection. So with unqualified project SQL, a connection
that changes database with `USE` keeps executing the statements it prepared on the previous
database: it reads and writes **the other project**, without any error. A `USE`-based design is
only correct if a connection never changes database (one database per connection for its whole
life), or if it clears its statement cache on every change. Both were measured.

Unqualified names were written `` .`work_items` `` in the prototypes: in MariaDB 11.8.9 a
leading dot names the table of the default database (checked for `SELECT`, `JOIN`, `INSERT`,
`UPDATE`, `DELETE`), which let one function (`project_database`, which returns
`` `planner_<project>` `` today) produce both forms.

## Alternatives

| Id | Alternative | Prototype configuration | Statement text | Pools and connections | What the current spec says |
|----|-------------|-------------------------|----------------|-----------------------|----------------------------|
| A | **DA2 baseline** | HEAD `d3b239d`, unchanged | qualified, one text per project | one pool of 32 | current design |
| A′ | Control: prototype binary in DA2 mode | `PROTO_MODE=da2` | as A | as A | as A (checks that the prototype's routing glue costs nothing) |
| B | **Larger statement cache** | `PROTO_MODE=da2 PROTO_STMT_CACHE=500` | as A | as A; cache 500 per connection (32 × 500 = 16,000 ≤ `max_prepared_stmt_count` 16,382) | Admitted by DA1/DA2; changes the **DA6** value (a B decision) |
| C | **Project-sharded pools** (connection affinity by hash) | `PROTO_MODE=shards:16 PROTO_POOL_MAX_PER=2 PROTO_STMT_CACHE=500` | as A (DA2 kept, no `USE`) | 16 pools × 2 = 32 connections; project → pool `hash(name) % 16` | Keeps DA2; needs **DA1** changed ("one sqlx pool", a U decision), **DA6** (cache 500), DA5 (sizing per shard), and `IDataSource::begin` to receive the project ([layered-architecture.md](../technical-spec/layered-architecture.md), LA7: today `begin()` takes none) |
| D | **Pool per project**, qualified names | `PROTO_MODE=affinity PROTO_POOL_MAX_PER=2` | as A | one lazily created pool of ≤ 2 per project, plus the default pool (204 connections at 100 projects) | Keeps DA2; needs **DA1**, **DA5**, the `max_connections` rule of [database-schema.md](../technical-spec/database-schema.md#required-server-settings) ("≥ pool maximum + 3") and the `IDataSource` change of C |
| E | **Pool per project + `USE` once per connection** | `PROTO_MODE=affinity_use PROTO_POOL_MAX_PER=2` | **unqualified** project SQL, one text for all projects; central SQL still qualified | as D; each connection runs `` USE `planner_<p>` `` once, at connect | Needs **DA2** changed (it forbids `USE`), and DA1, DA5, `max_connections`, the `IDataSource` change; LA7's rationale and the project-SQL text (DA3, CG5 templates) |
| F | **One pool, `USE` per acquire** | `PROTO_MODE=use_switch` | unqualified, as E | one pool of 32 (DA1 kept); on every acquire `SELECT DATABASE()` (replacing sqlx's ping, so the round trips are the same as A), and on a change of database: clear the statement cache, then `USE` | Needs **DA2** changed only |

The prototypes route a request to its pool through a task-local set from the request path
(`/api/v1/projects/{name}/…`) by a middleware of `planner-server`; requests without a project use
the default pool. That is a measurement shortcut, not a design: a real implementation would pass
the authorised `ProjectName` to `begin` (see Security and isolation).

## Set-up

| Item | Value |
|------|-------|
| Hardware | Raspberry Pi 5 Model B Rev 1.1: 4 cores (arm64), 15 GB RAM, NVMe; Linux 6.12.115+rpt-rpi-2712 |
| Baseline code | `d3b239d` (branch `feature/7-full-volume-performance-and-server-efficiency`), `planner-server` and `seed` built `--release` (`lto = "fat"`, `codegen-units = 1`) |
| Prototype code | local branch `proto/210-stmt-cache-alternatives`, commit `5b4e720` (harness and probe in `d123ae7`), same profile; one binary, mode chosen by `PROTO_MODE`, `PROTO_POOL_MAX_PER`, `PROTO_STMT_CACHE` |
| MariaDB | throwaway `mariadb:11.8` (11.8.9) container `planner-210-mariadb`, port published on `127.0.0.1:33210` (through `docker-proxy`, as in #127), `deploy/mariadb/planner.cnf`, accounts from `deploy/sql/accounts.sql` with host `'%'`. **`SET GLOBAL max_connections = 400` before every run, baseline included**, because D and E open 204 connections (planner.cnf has 151); the other settings as planner.cnf |
| Server | `127.0.0.1:18210`, env from `dev/planner.env.example` with `PLANNER_DB_PORT=33210`, `PLANNER_RATE_IP_RPS=2000`, `PLANNER_RATE_IP_BURST=4000`, `PLANNER_DB_POOL_MAX=32` (default), `PLANNER_LOG=info`, dummy explicit OIDC endpoints |
| Reverse proxy | throwaway Caddy 2.10.2 (host network), `deploy/caddy/Caddyfile` for site `localhost:18444`, global options `admin off`, `auto_https disable_redirects`, `local_certs` |
| Load | k6 2.4.0 (`grafana/k6:2.4.0`, host network) running `perf/load.js` with its defaults (`RATE=200`, `VUS=100`, `OFFSET_SEED=127`) except **`DURATION=5m`**, through Caddy over HTTPS |
| Scale | the #127 reduced scale: `seed --projects 100 --users 101 --owner-groups 100 --work-items 400 --comments 4000 --audit 20000` (seeded once, 2 min 59 s, verification passed) |
| Same start for every run | the seeded data directory was copied once into a Docker volume and **restored before every run** (MariaDB stopped, volume copied, MariaDB started cold), so every run starts from the same data and a cold buffer pool |
| Other load on the Pi | resident containers not part of the test (n8n, Portainer, Graphus, the dev Keycloak and MariaDB, a Keycloak and a MariaDB of another session) and a `target/debug/planner-server` of another session. CPU not attributed to the five sampled processes (the kernel included) averaged 0.09–0.13 cores during the scenario windows |

Order of the runs, one after the other on the same day (22:33–23:18 UTC): A, A′, B, C, D, E, F,
A again (the two A runs bracket the series and give the noise).

### Per run

```sh
# restore the seeded snapshot, cold start
docker stop planner-210-mariadb
docker run --rm -v planner210-snap:/from:ro -v planner210-data:/to mariadb:11.8 \
  sh -c 'find /to -mindepth 1 -delete && cp -a /from/. /to/'
docker start planner-210-mariadb
mariadb -uroot -e "SET GLOBAL max_connections = 400"
# server (baseline: the HEAD binary with no PROTO_ variable)
set -a; . planner.env; set +a
PROTO_MODE=shards:16 PROTO_POOL_MAX_PER=2 PROTO_STMT_CACHE=500 planner-server > server.log &
docker run -d --rm --name planner-210-caddy --network host -e PLANNER_SITE=localhost:18444 \
  -e PLANNER_UPSTREAM=127.0.0.1:18210 -v "$PWD/Caddyfile:/etc/caddy/Caddyfile:ro" caddy:2.10.2
mariadb -uroot -N -e "SHOW GLOBAL STATUS" > status-before.tsv
docker run --name planner-210-k6 --user "$(id -u):$(id -g)" --network host \
  -v "$REPO":/work:ro -v "$RUN":/run210:ro -w /work/perf -e BASE_URL=https://localhost:18444 \
  -e SEED=/run210/seed.json -e DURATION=5m -e K6_INSECURE_SKIP_TLS_VERIFY=true \
  grafana/k6:2.4.0 run load.js
mariadb -uroot -N -e "SHOW GLOBAL STATUS" > status-after.tsv
perf/p95.sh --from "<scenario start logged by setup()>" --to "<k6 container FinishedAt>" server.log
# then, on the same server: the sequential write probe and the isolation probe (below)
```

* **CPU** of `mariadbd`, `planner-server`, k6, the `docker-proxy` of port 33210 and Caddy, from
  `/proc/<pid>/stat` sampled every second; **CPU ms per request** = (MariaDB + server CPU over
  the scenario window) / server requests in the window.
* **Prepare ratio** = Δ`Com_stmt_prepare` / Δ`Com_stmt_execute` over the k6 run (its `setup()`
  replay included, the same in every run).
* **CPU ms per write** (the #127 measure, "Diagnosis 3"): after the load, one request at a time,
  straight to the server: create a Work Item in each of the 100 projects, one warm-up round of
  close + reopen in every project, then **3 measured rounds of close + reopen across the 100
  projects in turn** (600 writes). CPU of MariaDB, server and docker-proxy from `/proc`,
  counters from `SHOW GLOBAL STATUS`, bracketing the measured rounds only.
* **Isolation probe**: 3 rounds of: create in every project a Work Item titled with its
  project's name, then read all 100 back in reverse order and again in order, comparing each
  title (600 reads per run).

The harness scripts (`run.sh`, the CPU sampler, both probes, the summary) are committed on the
prototype branch under `perf/proto-210/`.

## Results

5-minute k6 scenario per run, 60,001 iterations each (200.0/s), at the reduced scale.

| Run | Prepare ratio (load) | Executions per request | CPU ms / request (MariaDB + server) | CPU ms / write, sequential (MariaDB + server + proxy) | Simple p95, server (ms) | Simple p95, k6 (ms) | Simple p50 / p99 (ms) | List p95 (ms) | Dropped / failed | Connections (max used) | Prepared statements at the end of k6 | `Memory_used` at the end of k6 (MiB) |
|-----|-----:|-----:|-----:|-----:|-----:|-----:|-----:|-----:|-----:|-----:|-----:|-----:|
| A (DA2), first | 47.7 % | 11.97 | 5.16 | 8.17 (3.97 + 2.12 + 2.08) | 38 | 41.1 | 13 / 66 | 23 | 0 / 0 % | 34 | 3,201 | 619 |
| A (DA2), last | 47.7 % | 11.97 | 5.11 | 8.18 (3.97 + 2.13 + 2.08) | 34 | 36.9 | 13 / 50 | 21 | 0 / 0 % | 34 | 3,201 | 619 |
| A′ control | 47.6 % | 11.97 | 5.29 | 8.25 (4.05 + 2.15 + 2.05) | 38 | 40.9 | 14 / 60 | 23 | 0 / 0 % | 34 | 3,201 | 619 |
| B cache 500 | 40.5 % | 11.97 | 5.06 | 7.27 (3.47 + 2.00 + 1.80) | 32 | 35.6 | 12 / 47 | 21 | 0 / 0 % | 34 | 16,001 | 1,081 |
| C shards 16 × 2, cache 500 | **1.3 %** | 11.97 | **3.78** | **5.77** (2.82 + 1.58 + 1.37) | **23** | 26.4 | 9 / 38 | 15 | 0 / 0 % | 36 | 9,496 | 855 |
| D pool per project | **1.5 %** | 11.97 | **3.76** | **5.59** (2.73 + 1.53 + 1.33) | **22** | 25.4 | 9 / 37 | 15 | 0 / 0 % | **204** | 11,008 | 933 |
| E pool per project + `USE` | **1.5 %** | 11.97 | **3.79** | **6.34** (3.10 + 1.72 + 1.52) | **21** | 23.8 | 8 / 30 | 15 | 0 / 0 % | **204** | 11,008 | 934 |
| F one pool, `USE` per acquire | **98.2 %** | 11.97 | **8.04** | **10.13** (4.98 + 2.72 + 2.43) | **86** | 91.0 | 32 / 142 | 63 | 0 / 0 % | 34 | 90 | 508 |

Every run: k6 exit code 0 (all three thresholds passed), statuses 200, 201 and 204 only, no ERROR
line in the server log, and the isolation probe found **0 mismatches in 600 reads** in every run.

Sequential prepare ratio (close and reopen only): A 59–60 %, B 2.4 %, C, D and E 0.0–0.1 %, F 100 %.
Close latency p50 (sequential): A 10.2–10.3 ms, B 9.4, C 8.3, D 8.1, E 8.6, F 11.9.

CPU cores used during the scenario window (of 4):

| Run | Machine busy | MariaDB | planner-server | k6 | docker-proxy | Caddy |
|-----|-----:|-----:|-----:|-----:|-----:|-----:|
| A first / last | 2.45 / 2.42 | 0.64 / 0.63 | 0.39 / 0.39 | 0.78 / 0.78 | 0.35 / 0.35 | 0.17 / 0.17 |
| A′ | 2.48 | 0.65 | 0.40 | 0.79 | 0.35 | 0.17 |
| B | 2.40 | 0.62 | 0.39 | 0.78 | 0.34 | 0.17 |
| C | 2.01 | 0.45 | 0.30 | 0.75 | 0.26 | 0.16 |
| D | 2.00 | 0.45 | 0.30 | 0.75 | 0.25 | 0.16 |
| E | 2.01 | 0.46 | 0.30 | 0.75 | 0.25 | 0.16 |
| F | 3.30 | 0.99 | 0.61 | 0.86 | 0.51 | 0.20 |

Repeatability of the sequential probe (two more 10-second runs per configuration, each with its
own restore and server start):

| Configuration | CPU ms / write: main series | repeat 1 | repeat 2 | Close p50 (ms) |
|---------------|-----:|-----:|-----:|-----:|
| A (DA2) | 8.17, 8.18 | 7.83 | 8.48 | 9.9–10.4 |
| D pool per project | 5.59 | 5.60 | 5.98 | 8.1–8.5 |
| E pool per project + `USE` | 6.34 | 5.44 | 6.01 | 8.0–8.6 |

D (5.59–5.98 ms) and E (5.44–6.34 ms) overlap; both stay about 20–35 % below A (7.83–8.48 ms).

### Reading

* **Noise.** The two A runs bracket the series and agree within 1 % on CPU per request (5.16,
  5.11) and per write (8.17, 8.18); their simple p95 differs by 4 ms (38, 34). A′ is within 3 % of
  them (5.29, 8.25, p95 38): the prototype's routing glue has no measurable cost. Differences of a few ms
  of p95 are noise; the CPU figures are the solid ones.
* **B, a larger cache, barely helps.** Five times the cache cut the prepare ratio under load from
  47.7 % to 40.5 % only, and CPU per request by 1.5 % (inside the noise); the working set is still
  about 55 statements × 100 projects per connection. It cost **462 MiB** of server memory (`Memory_used`) for
  12,800 more prepared statements, **≈ 37 KiB per prepared statement**; C gives ≈ 38 KiB
  (236 MiB for 6,295 more) and F ≈ 37 KiB (111 MiB less for 3,111 fewer).
* **C and D remove the misses, and that is the whole gain.** With each connection serving few
  projects, the prepare ratio falls to 1.3–1.5 % (first preparation of each statement only),
  CPU per request by **27 %** (5.14 → 3.76–3.78 ms), CPU per write by **29–32 %**, the machine's
  busy cores from 2.4 to 2.0, and the simple p95 from 34–38 to 22–23 ms. This is the ≈ 31 % of a
  write's CPU that #127 attributed to the misses. C does it with 36 connections, D with 204.
* **E gains nothing over D.** Under load E and D are equal (1.5 %, 3.79 vs 3.76 ms, 21 vs 22 ms):
  once a connection serves one project, its statement texts are already project-independent in
  effect, qualified or not. `USE` adds no hit the affinity does not already give. E's 6.34 ms
  per write in the main series is the top of its own repeat spread (5.44–6.34), which overlaps
  D's (5.59–5.98).
* **F is the worst option.** With 100 projects over 32 connections, almost every acquire lands
  on a connection that last served another project, so the cache is cleared on 231,301 database
  changes in the run (`Com_change_db`; ≈ 3.8 per request, because a statement run outside a
  transaction acquires a connection of its own): 98.2 % of executions prepare, CPU per request **+57 %**, p95 86 ms. Without the clear it
  would be fast and wrong (the server fact above).

## Towards NFR-PERF-001 (500 projects): what the measurements imply

Not measured at 500 projects; arithmetic from the measured figures (≈ 55 cached statements per
connection serving one project, D/E: 11,008 statements on 200 project connections; ≈ 38 KiB of
server memory per prepared statement):

| Alternative | Connections at 500 projects | Prepared statements to hold the working set | Server memory for them | Limits hit |
|-------------|-----------------------------|---------------------------------------------|------------------------|------------|
| A (DA2) | 32 | ≈ 27,500 per connection, ≈ 880,000 in all (cannot be held: misses as today, or worse) | — | `max_prepared_stmt_count` 16,382 server-wide |
| B | 32 | as A | 32 × 500 × 38 KiB ≈ 600 MiB for little gain | cache ≤ 511 per connection under the default limit |
| C (K shards × c connections each, cache N) | 32 (unchanged) | c × 500 × 55 ≈ 27,500 (c = 1, K = 32: 860 per connection) to 55,000 (c = 2, K = 16: 1,720 per connection) | ≈ 1.0–2.0 GiB | `max_prepared_stmt_count` must be raised (to ≥ 28,000–55,000); N per connection ≥ 860–1,720 |
| D | ≥ 500 (c = 1) to 1,000 (c = 2) + default pool | ≈ 27,500–55,000 | ≈ 1.0–2.0 GiB | `max_connections` (default 151, planner.cnf 151); `max_prepared_stmt_count` |
| E | as D | as D (`USE` does not let a connection share statements across projects) | as D | as D |
| F | 32 | — (cache cleared on each change) | — | none, but the cost of B's misses on every statement |

The statement memory is the same order for C, D and E: what decides is how many connections
each project's statements are cached on, not whether the text is qualified. Only the active
projects matter for an LRU: with 100 active users (NFR-PERF-001), fewer than 500 projects may be
hot at once; the full-volume run would show it. One connection per shard (c = 1) was not
measured under load: a request that holds a connection while acquiring a second one from the
same pool would wait for the acquire timeout. (A 30-second smoke run of E with one connection per
project pool, 104 connections, had no error.)

## Security and isolation

Common facts, from [database-schema.md](../technical-spec/database-schema.md#privileges): the
pool uses **one runtime account** that holds table-level `SELECT, INSERT, UPDATE, DELETE` on every
`planner_<project>` (and `SELECT, INSERT` on each `audit_log`). MariaDB does not separate projects
for that account: a runtime connection can read and write every project database. Project
isolation therefore rests on the application: the permission check, and the project database the
statement reaches. Under DA2 the database is in the statement text, built per call from the
validated `ProjectName` the business layer authorised (LA7): a statement cannot reach another
project unless that name is wrong. The prototypes took the routing key from the request path,
apart from the authorisation; that is harmless for C and D (a wrong pool costs only cache hits)
and is exactly the slip that E and F turn into a leak.

| Alt. | Privileges (database-schema.md) | Cross-project leakage risk | Transaction spanning `planner` + `planner_<project>` (DA1) | Other consequences |
|------|---------------------------------|----------------------------|------------------------------------------------------------|--------------------|
| A | unchanged | none from connection state: no connection carries a database | yes, any connection | — |
| B | unchanged | as A | as A | ≈ 38 KiB of server memory per cached statement (462 MiB more measured); `max_prepared_stmt_count` is server-wide, shared with any other application on the server |
| C | unchanged | as A: the SQL is DA2's, and the pool choice affects only performance. A request routed to the "wrong" shard still runs correct SQL | yes: every connection reaches both databases | DA1 changes from one pool to K; a request spanning several projects works on any shard; `begin` must receive the project; shard imbalance with few projects (hash) |
| D | unchanged | as A (qualified SQL) | yes | connections scale with projects (204 here; ≥ 500 at NFR-PERF-001): `max_connections` must be raised, more server threads and per-connection memory; an idle pool per project; per-project concurrency capped by its pool size; pools of deleted projects must be closed |
| E | unchanged (`USE` needs no privilege beyond those held) | **new risk.** The database is a property of the connection, not of the statement: a connection in the wrong pool, a routing key that differs from the authorised project, or any later `USE` silently makes every cached statement read and write **another project** (the bind-at-prepare fact above). The SQL no longer shows which project it touches, so the error is invisible to review and to tests that check SQL. The routing key and the authorised `ProjectName` must be one value | yes for one project (central SQL stays qualified); a request spanning two projects cannot run its unqualified SQL on one connection | as D; deletion: a pooled connection whose default database is dropped must be discarded before a project of the same name can be re-created |
| F | unchanged | **highest.** Correctness depends on clearing the statement cache on every change of database; one missed clear (a new code path, a pool hook not run, a failed clear treated as success) reads and writes another project with no error | yes, if no `USE` happens inside the transaction | measured slowest: +57 % CPU per request |

## Recommendation (for the user's decision; nothing changed)

1. **Do not adopt `USE` (E, F).** E measures the same as D, so `USE` buys nothing that connection
   affinity does not already give, and both E and F move the project from the statement to
   connection state, where the server's bind-at-prepare behaviour turns any routing slip into a
   silent cross-project read or write. F is also the slowest option measured.
2. **Do not raise the cache alone (B).** −15 % prepares, no measurable CPU gain, 462 MiB more
   server memory at this scale, and no capacity that holds the working set at 500 projects.
3. **If the 27 % CPU per request (≈ 30 % per write) is worth a spec change, choose C, project-
   sharded pools with DA2's qualified SQL unchanged.** It gives D's result with the connection
   count of today, keeps every statement self-describing (no new leakage path), and keeps DA1's
   cross-database transactions. It needs: DA1 (several pools instead of one), DA6 (cache size),
   DA5 (pool sizing per shard), the `IDataSource::begin` contract (the project is passed in, from
   the authorised `ProjectName`), and, at 500 projects, a `max_prepared_stmt_count` setting in the
   required server settings (≈ 28,000–55,000 by the arithmetic above; to be confirmed by the
   full-volume run).
4. **Otherwise keep DA2 as it is.** At this scale the misses did not prevent the targets
   (simple p95 34–38 ms, 0 dropped, 0 errors). The decision can wait for the full-volume run,
   which shows how many projects are hot at once and so how much the misses cost there.

## Findings outside the comparison

* DA6's rationale says that a miss "costs one extra prepare round trip". Measured, each miss is
  also an eviction: `Com_stmt_close` ≈ `Com_stmt_prepare` (A: 339,145 closes for 342,338
  prepares), and the sequential probe costs 8.2 ms of CPU per write with misses against 5.6–5.8
  without.
* `max_prepared_stmt_count` (default 16,382) is not among the
  [required server settings](../technical-spec/database-schema.md#required-server-settings);
  C, D and E at 500 projects would need it raised.
* The rule "`max_connections` ≥ runtime pool maximum + 3" assumes one pool; it would need a new
  wording for C or D.
