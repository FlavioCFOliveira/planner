# Developer gate commands of planner (see CONTRIBUTING.md). CI runs the same commands.

.PHONY: fmt clippy deny test sqlx-schema sqlx-prepare sqlx-check gates

fmt:
	cargo fmt --all --check

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

deny:
	cargo deny check

test:
	cargo test --workspace

# MariaDB client run as root for deploy/sql/accounts.sql; CI overrides it with its service
# container.
MARIADB_ROOT_CLIENT ?= docker compose -f dev/compose.yaml exec -T mariadb mariadb -uroot -pdev-root

# Load the central schema into the database of DATABASE_URL for the offline query checks (DA3):
# first the accounts script as root, so the runtime account named by the GRANT steps exists (O9,
# D19), then the catalogue migrations. Needs the PLANNER_DB_* account variables of
# dev/planner.env and DATABASE_URL. Idempotent.
sqlx-schema:
	$(MARIADB_ROOT_CLIENT) \
	  --init-command="SET @account_host='$$PLANNER_DB_RUNTIME_HOST', \
	    @runtime_user='$$PLANNER_DB_RUNTIME_USER', @runtime_password='$$PLANNER_DB_RUNTIME_PASSWORD', \
	    @provisioning_user='$$PLANNER_DB_PROVISIONING_USER', @provisioning_password='$$PLANNER_DB_PROVISIONING_PASSWORD', \
	    @migration_user='$$PLANNER_DB_MIGRATION_USER', @migration_password='$$PLANNER_DB_MIGRATION_PASSWORD'" \
	  < deploy/sql/accounts.sql
	cargo run -p planner-data-mariadb --example setup_central_schema

# Regenerate the offline query metadata in .sqlx/ (needs DATABASE_URL and a running MariaDB).
sqlx-prepare: sqlx-schema
	cargo sqlx prepare --workspace

sqlx-check: sqlx-schema
	cargo sqlx prepare --workspace --check

gates: fmt clippy deny test sqlx-check
