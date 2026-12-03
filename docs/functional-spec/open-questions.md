---
title: Open questions
status: draft
last-reviewed: 2026-12-03
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed.

## Open items

### OQ-093: Positioned move of a card already in the target column

- Source: [kanban-boards.md](kanban-boards.md) FR-KBN-005, FR-KBN-021, FR-KBN-026.
- Gap: a Work Item that has the tags of several columns appears in each of them (FR-KBN-005). When its card is moved from one of those columns to another column in which it already appears (for example from `doing` to `review` while it is tagged both `doing` and `review`), the card does not enter the target column, so neither FR-KBN-021 nor FR-KBN-026 places it. The specification does not say whether a position named by such a move changes the card's place in the target column and, if it does, whether that change is recorded as a reordering of the board (FR-KBN-015).
- Options:
  1. (Recommended) The position applies: the card is placed at the named position as part of the move, the column is renumbered as in FR-KBN-026, and no `board` entry is recorded. Trade-off: the drop always lands where the user dropped it, as the 2026-12-03 decision intends; a move then also reorders a column without a `board` entry.
  2. The position is ignored: the card keeps its place in the target column. Trade-off: simplest, and consistent with "enters"; the user's drop position is lost in this case.
  3. The position applies and the change of place is recorded as a reordering (`modify` entry with `entity` `board`, FR-KBN-015). Trade-off: every change of order is audited as a board change; the move then produces two entries.
