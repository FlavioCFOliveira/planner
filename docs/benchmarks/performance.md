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
