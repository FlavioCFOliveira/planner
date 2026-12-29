# Developer gate commands of planner (see CONTRIBUTING.md). Every gate runs locally on this
# machine, Linux or macOS; the project uses no hosted CI.

.PHONY: fmt clippy deny tools server-bin test cli-e2e cli-no-server sqlx-schema sqlx-prepare \
	sqlx-check tpl-context tpl-context-check gates

fmt:
	cargo fmt --all --check

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

deny:
	cargo deny check

# Pinned tool versions (architecture.md CG1 for tpl; sqlx-cli and cargo-deny as CONTRIBUTING.md
# installs them). Fails when a tool is missing or at another version.
TPL_VERSION := 0.1.3
CARGO_DENY_VERSION := 0.22.0
SQLX_CLI_VERSION := 0.9.1

tools:
	@tpl version | grep -qx 'tpl $(TPL_VERSION)' || { echo "tools: tpl $(TPL_VERSION) required" >&2; exit 1; }
	@cargo deny --version | grep -qx 'cargo-deny $(CARGO_DENY_VERSION)' || { echo "tools: cargo-deny $(CARGO_DENY_VERSION) required" >&2; exit 1; }
	@cargo sqlx --version | grep -q ' $(SQLX_CLI_VERSION)$$' || { echo "tools: sqlx-cli $(SQLX_CLI_VERSION) required" >&2; exit 1; }
	@echo "tools: tpl $(TPL_VERSION), cargo-deny $(CARGO_DENY_VERSION), sqlx-cli $(SQLX_CLI_VERSION)"

# End-to-end CLI tests (testing.md T3, T8; Linux and macOS) start the already-built server binary
# named by PLANNER_E2E_SERVER_BIN; a test fails when the variable is absent. The binary is where
# `server-bin` puts it: in CARGO_TARGET_DIR when it is set (a relative one starts at this directory),
# else in target/.
E2E_SERVER_BIN := $(abspath $(or $(CARGO_TARGET_DIR),target))/debug/planner-server
E2E_ENV := PLANNER_E2E_SERVER_BIN=$(E2E_SERVER_BIN)

# The certificate authority of the identity provider, for the OIDC tests: the file that dev/planner.env
# names, as an absolute path, because a test runs in the directory of its crate.
OIDC_ROOTS := $(shell sed -n 's/^SSL_CERT_FILE=//p' dev/planner.env 2>/dev/null)
OIDC_ENV := $(if $(OIDC_ROOTS),SSL_CERT_FILE=$(abspath $(OIDC_ROOTS)))

server-bin:
	cargo build -p planner-server

# The whole workspace, the CLI end-to-end tests included (so it needs the server binary). Needs the
# development MariaDB running, and dev/planner.env.
test: server-bin
	$(E2E_ENV) $(OIDC_ENV) cargo test --workspace

# The CLI tests alone, end-to-end included.
cli-e2e: server-bin
	$(E2E_ENV) cargo test -p planner-cli

# The CLI tests that need no server: every end-to-end test sits in a module named `e2e`.
cli-no-server:
	cargo test -p planner-cli -- --skip e2e::

# MariaDB client run as root for deploy/sql/accounts.sql; override it to use another server.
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

# Dump check (CG4): rebuilds the dumps into $(TPL_CHECK_DIR) (tpl-context as a prerequisite,
# with TPL_CONTEXT_DIR pointed there) and compares each with its committed copy as JSON values,
# after removing data.database.server (the server release). DUMP_EQUAL exits 0 when the two dumps
# it is given are equal that way. No recursive make, so `make -n` runs nothing.
DUMP_EQUAL := python3 -c 'import json, sys; docs = [json.load(open(p, encoding="utf-8")) for p in sys.argv[1:3]]; [d["data"]["database"].pop("server", None) for d in docs]; sys.exit(docs[0] != docs[1])'
TPL_CHECK_DIR := $(CURDIR)/target/tpl-context-check

tpl-context-check: TPL_CONTEXT_DIR := $(TPL_CHECK_DIR)
tpl-context-check: tpl-context
	@for name in central project; do \
	  $(DUMP_EQUAL) ".tpl/context/$$name.json" "$(TPL_CHECK_DIR)/$$name.json" || \
	    { rm -rf "$(TPL_CHECK_DIR)"; echo "tpl-context-check: .tpl/context/$$name.json differs from the catalogue; run make tpl-context" >&2; exit 1; }; \
	done; \
	rm -rf "$(TPL_CHECK_DIR)"; \
	echo "tpl-context-check: the committed dumps match the catalogues"

# Every gate, in order. `test` includes the CLI end-to-end suite (cli-e2e); sqlx-check and
# tpl-context-check need the dev MariaDB, dev/planner.env loaded and DATABASE_URL set.
gates: tools fmt clippy deny test sqlx-check tpl-context-check
