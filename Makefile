# Developer gate commands of planner (see CONTRIBUTING.md). CI runs the same commands.

.PHONY: fmt clippy deny test sqlx-schema sqlx-prepare sqlx-check tpl-context tpl-context-check gates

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
# dev/planner.env and DATABASE_URL. Idempotent. The schema tooling is built with
# PLANNER_NO_CENTRAL_SQL=1, which leaves the compile-time checked central SQL out of
# planner-data-mariadb (its build.rs): that SQL is checked against the schema this target builds,
# so it cannot be required to build it.
NO_CENTRAL_SQL := PLANNER_NO_CENTRAL_SQL=1

sqlx-schema:
	$(MARIADB_ROOT_CLIENT) \
	  --init-command="SET @account_host='$$PLANNER_DB_RUNTIME_HOST', \
	    @runtime_user='$$PLANNER_DB_RUNTIME_USER', @runtime_password='$$PLANNER_DB_RUNTIME_PASSWORD', \
	    @provisioning_user='$$PLANNER_DB_PROVISIONING_USER', @provisioning_password='$$PLANNER_DB_PROVISIONING_PASSWORD', \
	    @migration_user='$$PLANNER_DB_MIGRATION_USER', @migration_password='$$PLANNER_DB_MIGRATION_PASSWORD'" \
	  < deploy/sql/accounts.sql
	$(NO_CENTRAL_SQL) cargo run -p planner-data-mariadb --example setup_central_schema

# Regenerate the offline query metadata in .sqlx/ (needs DATABASE_URL and a running MariaDB).
sqlx-prepare: sqlx-schema
	cargo sqlx prepare --workspace

sqlx-check: sqlx-schema
	cargo sqlx prepare --workspace --check

# Schema dumps read by code generation (architecture.md Code generation CG3): builds `planner`
# (sqlx-schema: accounts script, then the central catalogue through SchemaMigrator) and the
# reference project database `planner_$(TPL_REFERENCE_PROJECT)` (ProjectProvisioner), dumps both
# with tpl into $(TPL_CONTEXT_DIR), then drops the reference project database. Needs the
# variables of sqlx-schema and the .tpl/.cfg entries $(TPL_CENTRAL_ENTRY) and
# $(TPL_PROJECT_ENTRY) (CONTRIBUTING.md). Each dump goes through a temporary file, so a failed
# dump leaves the previous one in place.
TPL_REFERENCE_PROJECT := reference
TPL_CENTRAL_ENTRY ?= central
TPL_PROJECT_ENTRY ?= project
TPL_CONTEXT_DIR ?= .tpl/context

tpl-context: sqlx-schema
	$(NO_CENTRAL_SQL) cargo run -p planner-data-mariadb --example setup_reference_project -- create $(TPL_REFERENCE_PROJECT)
	mkdir -p $(TPL_CONTEXT_DIR)
	tpl -d $(TPL_CENTRAL_ENTRY) schema dump --direct --no-cache --pretty > $(TPL_CONTEXT_DIR)/central.json.tmp
	mv $(TPL_CONTEXT_DIR)/central.json.tmp $(TPL_CONTEXT_DIR)/central.json
	tpl -d $(TPL_PROJECT_ENTRY) schema dump --direct --no-cache --pretty > $(TPL_CONTEXT_DIR)/project.json.tmp
	mv $(TPL_CONTEXT_DIR)/project.json.tmp $(TPL_CONTEXT_DIR)/project.json
	$(NO_CENTRAL_SQL) cargo run -p planner-data-mariadb --example setup_reference_project -- drop $(TPL_REFERENCE_PROJECT)

# Dump check (CG4): rebuilds the dumps into a temporary directory and compares each with its
# committed copy as JSON values, after removing data.database.server (the server release).
# DUMP_EQUAL exits 0 when the two dumps it is given are equal that way.
DUMP_EQUAL := python3 -c 'import json, sys; docs = [json.load(open(p, encoding="utf-8")) for p in sys.argv[1:3]]; [d["data"]["database"].pop("server", None) for d in docs]; sys.exit(docs[0] != docs[1])'

tpl-context-check:
	@dir=$$(mktemp -d) && trap 'rm -rf "$$dir"' EXIT && \
	$(MAKE) --no-print-directory tpl-context TPL_CONTEXT_DIR="$$dir" && \
	for name in central project; do \
	  $(DUMP_EQUAL) ".tpl/context/$$name.json" "$$dir/$$name.json" || \
	    { echo "tpl-context-check: .tpl/context/$$name.json differs from the catalogue; run make tpl-context" >&2; exit 1; }; \
	done && \
	echo "tpl-context-check: the committed dumps match the catalogues"

gates: fmt clippy deny test sqlx-check
