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

[`dev/compose.yaml`](dev/compose.yaml) runs MariaDB 11.8 (with [`deploy/mariadb/planner.cnf`](deploy/mariadb/planner.cnf)). The identity provider is the quality environment's, shared: nothing of it runs on your machine ([operations.md](docs/technical-spec/operations.md#decisions) O10).

```sh
docker compose -f dev/compose.yaml up -d --wait   # start MariaDB and wait until healthy
docker compose -f dev/compose.yaml ps             # status
docker compose -f dev/compose.yaml down           # stop (add -v to drop the database volume)
```

| Service | Address | Credentials |
|---------|---------|-------------|
| MariaDB | `127.0.0.1:3307`, published on the loopback address only (set `PLANNER_DEV_DB_PORT` to publish another host port) | `root` / `dev-root`; database `planner` created by the accounts script below |
| Identity provider | the quality environment's, for example `https://idp.example.test` | from its administrator, below |

Identity provider: ask the administrator of the quality environment's identity provider for the items below, and keep them in `dev/data/quality-idp/` (git-ignored), the secrets with mode 600.

- The issuer address, and a confidential client for local development: scopes `openid profile email`, PKCE, redirect URI `https://localhost:8443/auth/callback`, post-logout redirect URI `https://localhost:8443/`. Its id and secret go to `PLANNER_OIDC_CLIENT_ID` and `PLANNER_OIDC_CLIENT_SECRET`.
- The accounts to sign in with, and the `sub` of each. planner identifies a user by the `sub`, so an existing development database keeps its users only if the accounts have the same `sub` values. The administrator's goes to `PLANNER_FIRST_ADMIN_SUB`.
- The certificate of its certificate authority, `ca.crt`, when that authority is private.

The planner server and your browser must trust that authority:

```sh
# macOS: the server reads the keychain and ignores SSL_CERT_FILE. The system asks for approval.
security add-trusted-cert -r trustRoot -p ssl -k ~/Library/Keychains/login.keychain-db dev/data/quality-idp/ca.crt

# Linux: the file that SSL_CERT_FILE names in dev/planner.env, the system's roots and the authority
# (the path of the roots is that of Debian; for the browser, import ca.crt into it)
cat /etc/ssl/certs/ca-certificates.crt dev/data/quality-idp/ca.crt > dev/data/quality-idp/ca-bundle.crt
```

HTTPS on `https://localhost:8443`: the redirect URI and `PLANNER_PUBLIC_URL` need a local proxy that terminates TLS in front of the server (`127.0.0.1:8080`). With [Caddy](https://caddyserver.com/docs/install), which issues the certificate itself, write `dev/data/Caddyfile` (git-ignored):

```caddyfile
{
	admin off
	auto_https disable_redirects
	skip_install_trust
}
https://localhost:8443 {
	bind 127.0.0.1
	reverse_proxy 127.0.0.1:8080
}
```

Then run `caddy run --config dev/data/Caddyfile`, and accept the browser's certificate warning once.

The automatic tests use this same environment, and start nothing of their own ([testing.md](docs/technical-spec/testing.md#the-test-database)):

- MariaDB: the server that `DATABASE_URL` in `dev/planner.env` names, as `root`. The tests create databases and accounts whose names start with `pt`, and remove them. They never touch `planner`, `planner_<project>` or the three accounts, so the server and your data can stay in use.
- Identity provider: the issuer, the client and `PLANNER_PUBLIC_URL` of `dev/planner.env`. Copy [`dev/test-accounts.env.example`](dev/test-accounts.env.example) to `dev/data/quality-idp/test-accounts.env` (git-ignored, mode 600) and fill in the two test accounts that it describes. Until then, the tests that sign in fail and name that file.

Server configuration: copy [`dev/planner.env.example`](dev/planner.env.example) to `dev/planner.env` (git-ignored, mode 600) and fill in the values in `<>`. The variables are documented in [operations.md](docs/technical-spec/operations.md#configuration).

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
| Tests, CLI end-to-end included ([local environment](#local-environment) running) | `SSL_CERT_FILE=$PWD/dev/data/quality-idp/ca-bundle.crt PLANNER_E2E_SERVER_BIN=target/debug/planner-server cargo test --workspace`, after `make server-bin` (`SSL_CERT_FILE` on Linux only) | `make test` |
| CLI tests, end-to-end included (MariaDB running) | `PLANNER_E2E_SERVER_BIN=target/debug/planner-server cargo test -p planner-cli`, after `make server-bin` | `make cli-e2e` |
| CLI tests that need no server | `cargo test -p planner-cli -- --skip e2e::` | `make cli-no-server` |
| Offline query metadata is current | `cargo sqlx prepare --workspace --check` | `make sqlx-check` |
| Regenerate `.sqlx/` | `cargo sqlx prepare --workspace` | `make sqlx-prepare` |
| Committed schema dumps are current | — | `make tpl-context-check` |
| Regenerate `.tpl/context/` | — | `make tpl-context` |
| OCI image | `docker build -t planner:dev .` | — |

The test binaries and the server run natively on both systems; no test starts a container. With `CARGO_TARGET_DIR` set, the Make targets take the server binary from there; the commands of the table assume `target/`.

On macOS the CLI tests differ from Linux in one point: the CLI opens no browser there, so the browser of a login is played without an opener.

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
