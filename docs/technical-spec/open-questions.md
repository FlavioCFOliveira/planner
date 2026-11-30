---
title: Technical open questions
status: draft
last-reviewed: 2026-11-30
related: [README.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-029 was resolved on 2026-11-30 and removed.

## Open

| # | Question | Context | How to close |
|---|----------|---------|--------------|
| TOQ-028 | Does `cargo-deny` 0.22.0 accept a workspace member crate (e.g. `planner-data-mariadb`) in the `wrappers` list of a `[bans]` `deny` entry? | [layered-architecture.md](layered-architecture.md#dependency-rules), LA17. The cargo-deny documentation [S61] does not say. | Local test when the workspace is created: a forbidden direct dependency on `sqlx` from `planner-business` fails `cargo deny check bans`, and the allowed one from `planner-data-mariadb` passes. The same test checks that the indirect path `planner-server` → `planner-data-mariadb` → `sqlx` is accepted, since [S61] says that `wrappers` "denies all transitive dependencies on it". If either check fails, the `cargo metadata` architecture test covers the external crates instead. |
