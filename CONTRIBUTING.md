# Contributing to planner

What planner does is defined in the [functional specification](docs/functional-spec/README.md); how it is built is defined in the [technical specification](docs/technical-spec/README.md). This file only explains how to set up and run the toolchain. It restates no requirement and no architecture rule.

## Prerequisites

| Tool | Version | Install |
|------|---------|---------|
| Rust toolchain | pinned in [`rust-toolchain.toml`](rust-toolchain.toml) | [rustup](https://rustup.rs), then `rustup toolchain install` in the repository root |
| Docker (with Compose) | any recent engine | [docs.docker.com](https://docs.docker.com/engine/install/) |
| sqlx-cli | 0.9.1 | `cargo install sqlx-cli --version 0.9.1 --no-default-features --features mysql,rustls --locked` |
| cargo-deny | 0.22.0 | `cargo install cargo-deny --version 0.22.0 --locked` |
| actionlint | 1.7.12 | `go install github.com/rhysd/actionlint/cmd/actionlint@v1.7.12` |
| k6 | 2.4.0 | [k6 releases](https://github.com/grafana/k6/releases/tag/v2.4.0) (performance test only) |

To check the CLI for Windows from another platform: `rustup target add x86_64-pc-windows-gnu`, then `cargo check -p planner-cli --target x86_64-pc-windows-gnu`.

## Local environment

[`dev/compose.yaml`](dev/compose.yaml) runs MariaDB 11.8 (with [`deploy/mariadb/planner.cnf`](deploy/mariadb/planner.cnf)) and Keycloak 26.8.2 (with the realm [`dev/keycloak/planner-realm.json`](dev/keycloak/planner-realm.json)).

```sh
docker compose -f dev/compose.yaml up -d --wait   # start both services and wait until healthy
docker compose -f dev/compose.yaml ps             # status
docker compose -f dev/compose.yaml down           # stop (add -v to drop the database volume)
```

| Service | Address | Credentials |
|---------|---------|-------------|
| MariaDB | `127.0.0.1:3306` (set `PLANNER_DEV_DB_PORT` to publish another host port) | `root` / `dev-root`, database `planner` |
| Keycloak | `http://localhost:8180` (admin console: `/admin`) | admin `admin` / `admin`; realm `planner` users `admin1`, `ana`, `bruno`, `long-name`, each with password `<user>-pass` |

Server configuration: copy [`dev/planner.env.example`](dev/planner.env.example) to `dev/planner.env` (git-ignored). The variables are documented in [operations.md](docs/technical-spec/operations.md#configuration).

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

## Gate commands

The same commands run in CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)); `make gates` runs the first five in order.

| Gate | Command | Make target |
|------|---------|-------------|
| Format | `cargo fmt --all --check` | `make fmt` |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | `make clippy` |
| Dependencies, licences, advisories, crate bans | `cargo deny check` | `make deny` |
| Tests (Docker required) | `cargo test --workspace` | `make test` |
| Offline query metadata is current | `cargo sqlx prepare --workspace --check` | `make sqlx-check` |
| Regenerate `.sqlx/` | `cargo sqlx prepare --workspace` | `make sqlx-prepare` |
| CI workflow | `actionlint .github/workflows/ci.yml` | — |
| OCI image | `docker build -t planner:dev .` | — |

Builds never need a database: [`.cargo/config.toml`](.cargo/config.toml) sets `SQLX_OFFLINE=true`. The two `sqlx` targets need a running MariaDB and `DATABASE_URL`, for example `export DATABASE_URL=mysql://root:dev-root@127.0.0.1:3306/planner`.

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
