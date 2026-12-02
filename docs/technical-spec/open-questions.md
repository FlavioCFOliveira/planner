---
title: Technical open questions
status: draft
last-reviewed: 2026-12-02
related: [README.md, business-outputs.md, web-api.md, security.md, testing.md, layered-architecture.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 was resolved on 2026-12-02 and removed.

## Open

| # | Question | Where |
|---|----------|-------|
| TOQ-042 | **Unverified on MariaDB 11.8:** two InnoDB locking behaviours that L3 relies on are stated only in the MySQL 8.4 manual [S96], not in the MariaDB documentation: (a) a foreign-key check takes S record locks on the referenced rows; (b) an `INSERT` locks the inserted index record without a gap lock, after an insert intention gap lock. To be confirmed by a local test on MariaDB 11.8, recorded as a local-test source. | [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol) L3 |
