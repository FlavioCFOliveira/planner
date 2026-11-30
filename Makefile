# Developer gate commands of planner (see CONTRIBUTING.md). CI runs the same commands.

.PHONY: fmt clippy deny test sqlx-prepare sqlx-check gates

fmt:
	cargo fmt --all --check

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

deny:
	cargo deny check

test:
	cargo test --workspace

# Regenerate the offline query metadata in .sqlx/ (needs DATABASE_URL and a running MariaDB).
sqlx-prepare:
	cargo sqlx prepare --workspace

sqlx-check:
	cargo sqlx prepare --workspace --check

gates: fmt clippy deny test sqlx-check
