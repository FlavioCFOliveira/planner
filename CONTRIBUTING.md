# Contributing to planner

What planner does is defined in the [functional specification](docs/functional-spec/README.md); how it is built is defined in the [technical specification](docs/technical-spec/README.md). This file only explains how to set up and run the toolchain. It restates no requirement and no architecture rule.

## Prerequisites

| Tool | Version | Install |
|------|---------|---------|
| Rust toolchain | pinned in [`rust-toolchain.toml`](rust-toolchain.toml) | [rustup](https://rustup.rs), then `rustup toolchain install` in the repository root |
| Docker (with Compose) | any recent engine | [docs.docker.com](https://docs.docker.com/engine/install/) |
| tpl | 0.1.3, exactly | [below](#tpl) |
| Python 3 | any 3.x | your platform's package manager (`make tpl-context-check` only) |
| sqlx-cli | 0.9.1 | `cargo install sqlx-cli --version 0.9.1 --no-default-features --features mysql,rustls --locked` |
| cargo-deny | 0.22.0 | `cargo install cargo-deny --version 0.22.0 --locked` |
| k6 | 2.4.0 | [k6 releases](https://github.com/grafana/k6/releases/tag/v2.4.0) (performance test only) |

## Local environment

[`dev/compose.yaml`](dev/compose.yaml) runs MariaDB 11.8 (with [`deploy/mariadb/planner.cnf`](deploy/mariadb/planner.cnf)) and the resoc identity provider 0.2.0: its FRONTEND (the OIDC provider) and BACKOFFICE (administration) with their own MariaDB 12.3, behind a Caddy that terminates HTTPS. The IdP's files are in [`dev/idp/`](dev/idp): the schema of its release ([`schema.sql`](dev/idp/schema.sql)), the planner client and the dev accounts ([`seed.sql`](dev/idp/seed.sql)), the preparation script ([`init.sh`](dev/idp/init.sh)) and the proxy configuration ([`Caddyfile`](dev/idp/Caddyfile)). The images `registry.flavio.dev/resoc-idp-frontend` and `registry.flavio.dev/resoc-idp-backoffice` come from a private registry: `docker login registry.flavio.dev` first.

```sh
docker compose -f dev/compose.yaml up -d --wait   # start every service and wait until healthy
docker compose -f dev/compose.yaml ps -a          # status (idp-init and idp-seed exit 0 once done)
docker compose -f dev/compose.yaml down           # stop (add -v to drop the database volumes)
```

| Service | Address | Credentials |
|---------|---------|-------------|
| MariaDB | `127.0.0.1:3307`, published on the loopback address only (set `PLANNER_DEV_DB_PORT` to publish another host port) | `root` / `dev-root`; database `planner` created by the accounts script below |
| IdP FRONTEND (`idp-frontend`, through `idp-proxy`) | `https://localhost:8180`, the OIDC issuer; published on the loopback address only | accounts `admin1`, `ana`, `bruno`, `long-name`, signing in with `<user>@planner.test` and password `<user>-dev-password`; `admin1` is `PLANNER_FIRST_ADMIN_SUB`. Fixed `sub` values and the planner client: [`dev/idp/seed.sql`](dev/idp/seed.sql) |
| IdP BACKOFFICE (`idp-backoffice`, through `idp-proxy`) | `https://localhost:8181/login`; published on the loopback address only | none seeded: an administrator needs two-step sign-in, created as in the IdP's README, "Bootstrapping the first administrator" |
| IdP MariaDB (`idp-mariadb`) | not published | `root` / `dev-root`; database `idp`, account `idp` / `idp` |

`idp-init` runs at every `up` and creates only what is missing: the IdP's signing and TOTP keys (volume `idp-keys`), a dev certificate authority and the proxy's certificate in `dev/data/idp-tls/` (git-ignored). The browser does not know that authority: accept the certificate warning once, or import `dev/data/idp-tls/ca.crt` into the browser. The planner server trusts it through `SSL_CERT_FILE=dev/data/idp-tls/ca-bundle.crt` in `dev/planner.env` (the Mozilla roots followed by the dev authority); on Linux the server's HTTPS client reads its roots from that file only, so the setting needs no code and changes nothing outside development. `idp-seed` applies [`dev/idp/seed.sql`](dev/idp/seed.sql) at every `up`: it restores the client and the accounts (names, passwords, verified addresses) and keeps everything else. The IdP sends no email: messages go to the volume `idp-mail`, read with `docker compose -f dev/compose.yaml run --rm --entrypoint sh idp-init -c 'cat /mail/*'`.

Server configuration: copy [`dev/planner.env.example`](dev/planner.env.example) to `dev/planner.env` (git-ignored). The variables are documented in [operations.md](docs/technical-spec/operations.md#configuration).

Photo directory: the example sets `PLANNER_PHOTO_DIR=dev/data/photos` (git-ignored), and the server does not create it: without it the first start fails at the photo sweep with `No such file or directory`. Create it once, from the repository root:

```sh
mkdir -p dev/data/photos
```

Database accounts: once, after the first start of MariaDB, create the three accounts with [`deploy/sql/accounts.sql`](deploy/sql/accounts.sql) ([operations.md](docs/technical-spec/operations.md#deployment)), taking their names, passwords and host (`PLANNER_DB_RUNTIME_HOST`) from `dev/planner.env`. Re-running it is harmless.

```sh
set -a; . dev/planner.env; set +a
docker compose -f dev/compose.yaml exec -T mariadb mariadb -uroot -pdev-root \
  --init-command="SET @account_host='$PLANNER_DB_RUNTIME_HOST', \
    @runtime_user='$PLANNER_DB_RUNTIME_USER', @runtime_password='$PLANNER_DB_RUNTIME_PASSWORD', \
    @provisioning_user='$PLANNER_DB_PROVISIONING_USER', @provisioning_password='$PLANNER_DB_PROVISIONING_PASSWORD', \
    @migration_user='$PLANNER_DB_MIGRATION_USER', @migration_password='$PLANNER_DB_MIGRATION_PASSWORD'" \
  < deploy/sql/accounts.sql
```

The accounts script also creates the database `planner`, with the collation of [database-schema.md](docs/technical-spec/database-schema.md#decisions) D3; the MariaDB container creates no database ([operations.md](docs/technical-spec/operations.md#decisions) O12). An environment set up before 2026-11-30 has a `planner` created by the container with the server default collation `utf8mb4_uca1400_ai_ci`. Recreate it once (the container itself needs no change), then reload the schema:

```sh
docker compose -f dev/compose.yaml exec -T mariadb mariadb -uroot -pdev-root -e 'DROP DATABASE planner'
# run the accounts script above, then:
make sqlx-schema
```

`docker compose -f dev/compose.yaml down -v` followed by `up -d --wait` and the accounts script gives the same result, at the cost of every other database in the volume.

## tpl

Part of the data-layer and business-layer code is rendered at build time by [tpl](https://github.com/FlavioCFOliveira/tpl) from the templates in [`.tpl/templates/`](.tpl/templates) and the committed schema dumps in [`.tpl/context/`](.tpl/context) ([architecture.md](docs/technical-spec/architecture.md#code-generation) CG1…CG9). The build needs exactly version 0.1.3 on `PATH`. Install it from the release, checked against its `SHA256SUMS` (targets: `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`, `aarch64-apple-darwin`; there is no Windows release):

```sh
target=x86_64-unknown-linux-musl   # pick yours
archive=tpl-v0.1.3-$target.tar.gz
curl -fsSLO "https://github.com/FlavioCFOliveira/tpl/releases/download/v0.1.3/$archive"
curl -fsSLO https://github.com/FlavioCFOliveira/tpl/releases/download/v0.1.3/SHA256SUMS
grep " $archive\$" SHA256SUMS | sha256sum -c -    # macOS: shasum -a 256 -c -
tar -xzf "$archive" tpl && sudo install -m 0755 tpl /usr/local/bin/tpl
tpl version                                       # tpl 0.1.3
```

Regenerating the dumps (after a change to a migration catalogue) needs two database entries in `.tpl/.cfg`, which is per machine and never committed. Both read the catalogue as the migration account, with every value taken from `dev/planner.env` when tpl connects; the single quotes keep the `${VAR}` references literal:

```sh
tpl cfg database add central --tls preferred \
  --dsn 'mysql://${PLANNER_DB_MIGRATION_USER}:${PLANNER_DB_MIGRATION_PASSWORD}@${PLANNER_DB_HOST}:${PLANNER_DB_PORT}/planner'
tpl cfg database add project --tls preferred \
  --dsn 'mysql://${PLANNER_DB_MIGRATION_USER}:${PLANNER_DB_MIGRATION_PASSWORD}@${PLANNER_DB_HOST}:${PLANNER_DB_PORT}/planner_reference'
```

`--tls preferred` suits the local container only, whose certificate is not trusted. Then, with `dev/planner.env` loaded and `DATABASE_URL` set (below):

```sh
make sqlx-schema    # the accounts script and the central schema (also run by tpl-context)
make tpl-context    # rebuild planner and planner_reference, write .tpl/context/{central,project}.json
make tpl-context-check   # the dump check: the committed dumps match the catalogues
```

`make tpl-context` creates the reference project database `planner_reference`, dumps it and drops it again. Commit the changed dumps with the catalogue change.

## Gate commands

Every gate runs locally on this machine, Linux or macOS; there is no hosted CI. `make gates` runs `tools`, `fmt`, `clippy`, `deny`, `test`, `sqlx-check` and `tpl-context-check`, in that order, and stops at the first failure.

| Gate | Command | Make target |
|------|---------|-------------|
| Format | `cargo fmt --all --check` | `make fmt` |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | `make clippy` |
| Dependencies, licences, advisories, crate bans | `cargo deny check` | `make deny` |
| Pinned tools (tpl, cargo-deny, sqlx-cli) at their versions | — | `make tools` |
| Server binary for the CLI end-to-end tests | `cargo build -p planner-server` | `make server-bin` |
| Tests, CLI end-to-end included (Docker required) | `PLANNER_E2E_SERVER_BIN=target/debug/planner-server cargo test --workspace`, after `make server-bin` | `make test` |
| CLI tests, end-to-end included (Docker required) | `PLANNER_E2E_SERVER_BIN=target/debug/planner-server cargo test -p planner-cli`, after `make server-bin` | `make cli-e2e` |
| CLI tests that need no server | `cargo test -p planner-cli -- --skip e2e::` | `make cli-no-server` |
| Offline query metadata is current | `cargo sqlx prepare --workspace --check` | `make sqlx-check` |
| Regenerate `.sqlx/` | `cargo sqlx prepare --workspace` | `make sqlx-prepare` |
| Committed schema dumps are current | — | `make tpl-context-check` |
| Regenerate `.tpl/context/` | — | `make tpl-context` |
| OCI image | `docker build -t planner:dev .` | — |

The test binaries and the server run natively on both systems; Docker runs only the containers the tests start (MariaDB and the identity provider). On macOS, with an engine that does not listen on `/var/run/docker.sock`, set `DOCKER_HOST`, for example `unix://$HOME/.colima/default/docker.sock`. With `CARGO_TARGET_DIR` set, the Make targets take the server binary from there; the commands of the table assume `target/`.

On macOS the CLI tests differ from Linux in three points, because the CLI itself supports Linux only and does less there: it reaches the end-to-end test server through a plain-HTTP loopback port, not over `https`; the browser of a login is played without an opener; and the test of a wrong `SSL_CERT_FILE` or `SSL_CERT_DIR` is not compiled.

Builds never need a database: [`.cargo/config.toml`](.cargo/config.toml) sets `SQLX_OFFLINE=true`. The two `sqlx` targets and the two `tpl-context` targets need a running MariaDB and `DATABASE_URL`, for example `export DATABASE_URL=mysql://root:dev-root@127.0.0.1:3307/planner`.

## Crates

Layer and contents of each crate: [layered-architecture.md#crates](docs/technical-spec/layered-architecture.md#crates). Allowed dependencies: [layered-architecture.md#dependency-rules](docs/technical-spec/layered-architecture.md#dependency-rules).

| Crate | Binary |
|-------|--------|
| [`planner-domain`](crates/planner-domain) | — |
| [`planner-business-contracts`](crates/planner-business-contracts) | — |
| [`planner-business`](crates/planner-business) | — |
| [`planner-data`](crates/planner-data) | — |
| [`planner-data-mariadb`](crates/planner-data-mariadb) | — |
| [`planner-data-fs`](crates/planner-data-fs) | — |
| [`planner-web`](crates/planner-web) | — |
| [`planner-api-types`](crates/planner-api-types) | — |
| [`planner-server`](crates/planner-server) | `planner-server` |
| [`planner-cli`](crates/planner-cli) | `planner` |
| [`planner-testkit`](crates/planner-testkit) | — (test-only) |

Packaging: [`Dockerfile`](Dockerfile) and the example unit [`deploy/systemd/planner.service`](deploy/systemd/planner.service) ([operations.md#packaging](docs/technical-spec/operations.md#packaging)).

## Branches

The repository follows gitflow: `main` holds released code, `develop` the integration line. Each sprint is developed on `feature/<sprint-id>-<slug>` branched from `develop` and merged back into `develop` when the sprint closes; releases and hotfixes use `release/<version>` and `hotfix/<version>`. Never commit directly to `main` or `develop`.
