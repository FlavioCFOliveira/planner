# Deploying planner

Runbook for operators. It follows the five steps of
[operations.md, Deployment](../docs/technical-spec/operations.md#deployment) and links to the
technical specification for every rule instead of restating it.

Files in this directory:

| File | Use |
|------|-----|
| [sql/accounts.sql](sql/accounts.sql) | Creates the database `planner` and the three accounts (step 2). |
| [mariadb/planner.cnf](mariadb/planner.cnf) | The required MariaDB server settings (step 1). |
| [caddy/Caddyfile](caddy/Caddyfile) | Example reverse proxy (step 3). |
| [systemd/planner.service](systemd/planner.service) | Example systemd unit for the Linux binary (step 5). |
| [../Dockerfile](../Dockerfile) | The OCI image (step 5). |
| [../dev/planner.env.example](../dev/planner.env.example) | Every configuration variable, with development values. |

## 1. MariaDB

MariaDB 11.8 or later with the
[required server settings](../docs/technical-spec/database-schema.md#required-server-settings).
Install [mariadb/planner.cnf](mariadb/planner.cnf) in the server's configuration directory (for
example `/etc/mysql/conf.d/`) and restart MariaDB.

No MariaDB service or image option may create `planner` (for example `MARIADB_DATABASE`): the
database must be created by step 2 with the collation of D3
([operations.md](../docs/technical-spec/operations.md#decisions) O12).

## 2. Database and accounts

Run [sql/accounts.sql](sql/accounts.sql) once, as an account that may create databases and
users. It creates `planner` and the runtime, provisioning and migration accounts with the
account-level grants of
[database-schema.md, Privileges](../docs/technical-spec/database-schema.md#privileges). The
account host is a required parameter with no default: set it to the planner server's address
([operations.md](../docs/technical-spec/operations.md#decisions) O9), and give the same value
to `PLANNER_DB_RUNTIME_HOST`. The script header shows the invocation.

Nothing else is created by hand: at its first start the server creates the tables and grants
the runtime account its privileges through the migration account, and at every later start it
applies the pending migrations
([database-schema.md, Schema versioning](../docs/technical-spec/database-schema.md#schema-versioning)).

## 3. Reverse proxy

A reverse proxy terminates TLS and forwards to `PLANNER_LISTEN_ADDR`, appending
`X-Forwarded-For` and setting `X-Forwarded-Proto`; it does not expose `/health` and `/ready`
([security.md, Reverse proxy and client address](../docs/technical-spec/security.md#reverse-proxy-and-client-address)).
Set `PLANNER_TRUSTED_PROXIES` to the proxy's address
([operations.md](../docs/technical-spec/operations.md#decisions) O7).

[caddy/Caddyfile](caddy/Caddyfile) does this with Caddy. Set `PLANNER_SITE` to the host (and
port, when not 443) of `PLANNER_PUBLIC_URL` and `PLANNER_UPSTREAM` to `PLANNER_LISTEN_ADDR`:

```sh
PLANNER_SITE=planner.example.com PLANNER_UPSTREAM=127.0.0.1:8080 \
  caddy run --config deploy/caddy/Caddyfile --adapter caddyfile
```

## 4. OIDC client

Register a confidential client at the Identity Provider with the authorization code flow and
redirect URI `PLANNER_PUBLIC_URL/auth/callback`
([security.md, OIDC login](../docs/technical-spec/security.md#oidc-login)). Configure its issuer,
client id and secret in `PLANNER_OIDC_ISSUER`, `PLANNER_OIDC_CLIENT_ID` and
`PLANNER_OIDC_CLIENT_SECRET`; set the explicit endpoints only for a provider without discovery
([operations.md, Configuration](../docs/technical-spec/operations.md#configuration)).
`PLANNER_FIRST_ADMIN_SUB` is the provider's `sub` of the first administrator.
Example, the resoc identity provider: register the client on the back office's client pages,
with method secret, scopes `openid profile email` and redirect URI
`<PLANNER_PUBLIC_URL>/auth/callback`; its `client_id` is a UUID and its secret is shown once, on
creation. [../dev/idp/seed.sql](../dev/idp/seed.sql) holds the development client.

## 5. Start the server

Configuration is read from environment variables; every secret may instead be read from a file
named by the same variable with suffix `_FILE`
([operations.md, Configuration](../docs/technical-spec/operations.md#configuration), O5). The
server refuses to start, with one JSON log line naming the variable, when a value is refused.

### Cookie key

`PLANNER_COOKIE_KEY` is standard base64 of at least 64 bytes
([security.md, Pre-login cookie](../docs/technical-spec/security.md#pre-login-cookie)):

```sh
openssl rand -base64 64 | tr -d '\n'
```

Rotation: move the current value to `PLANNER_COOKIE_KEY_PREVIOUS`, set a new
`PLANNER_COOKIE_KEY`, restart, and remove the previous key after at least 10 minutes.

### Linux binary

Install the binary as `/usr/local/bin/planner-server`, the configuration as
`/etc/planner/planner.env` (mode 0600, owned by root) and
[systemd/planner.service](systemd/planner.service) as
`/etc/systemd/system/planner.service`; create the system user `planner`; then
`systemctl enable --now planner`. The unit restarts the server after a non-zero exit, which the
startup sequence relies on
([architecture.md, Startup sequence](../docs/technical-spec/architecture.md#startup-sequence)).
The listen address defaults to `127.0.0.1:8080`.

### OCI image

Build with `docker build -t planner-server .` from the repository root. The image sets
`PLANNER_LISTEN_ADDR=0.0.0.0:8080` (O6) and keeps the loopback default of
`PLANNER_TRUSTED_PROXIES`, which must be set to the reverse proxy's address when running the
container (O7). Mount a volume at `/var/lib/planner/photos` (`PLANNER_PHOTO_DIR`) and pass the
configuration with `--env-file` or mounted secret files (`*_FILE`).

Released images are published by the Jenkins job `planner` ([../Jenkinsfile](../Jenkinsfile)),
which builds a release tag `vX.Y.Z` on `main` (its version must equal the `Cargo.toml` workspace
version) and pushes `registry.flavio.dev/planner:X.Y.Z` and `registry.flavio.dev/planner:latest`.

### Checks

The server migrates, recovers and runs the periodic tasks before it listens, then logs a JSON
line with message `ready`. From the server's host, `GET /health` answers 200 while the process
runs and `GET /ready` 200 once the startup completed and the database answers
([operations.md, Observability](../docs/technical-spec/operations.md#observability)). A second
server against the same database refuses to start (instance guard,
[architecture.md](../docs/technical-spec/architecture.md#decisions) A1).

## Backup, restore and upgrades

Take a backup before every upgrade. The procedure (mariadb-backup plus a copy of the photo
directory) and the restore order are in
[operations.md, Backup and restore](../docs/technical-spec/operations.md#backup-and-restore).
