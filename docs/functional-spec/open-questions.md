---
title: Open questions
status: draft
last-reviewed: 2026-12-03
related: [README.md]
---

# Open questions

## Overview

Each item is a gap or ambiguity that is not resolved; nothing here is a decision. When the user decides an item, the decision is written into the affected file and the item is removed from this list. Identifiers are never reused: OQ-001 to OQ-091 were all resolved on 2026-11-23 and removed; OQ-092 was resolved on 2026-12-01 and removed; OQ-093 was resolved on 2026-12-03 and removed.

## Open items

### OQ-094: Order of the project list

- Source: [multi-project.md](multi-project.md) FR-PRJ-011, FR-PRJ-016, FR-PRJ-018.
- Gap: the specification does not say in which order a user's project list is given. The order decides which project is the "first project of the user's project list", which becomes the current project when no usable project is remembered (FR-PRJ-016), and the order of the projects in the project switcher (FR-PRJ-018).
- Options:
  1. (Recommended) By project name, ascending. Trade-off: predictable and easy to scan in a switcher of up to 500 projects (NFR-PERF-001); project names are lowercase ASCII (FR-PRJ-005), so the order needs no locale rule. A newly created project may become the default landing project of users who belong to it.
  2. By order of creation, oldest first. Trade-off: stable, since a new project is always added last; harder to scan in a long switcher, and creation order is not visible to the user.
  3. By name for the switcher, and the most recently used project first for the fallback of FR-PRJ-016. Trade-off: most convenient, but two orders to specify and test, and "most recently used" needs a history beyond the single remembered project.

### OQ-095: Confirm the provisional choices of the project switcher

- Source: [multi-project.md](multi-project.md) FR-PRJ-012, FR-PRJ-015, FR-PRJ-018, FR-PRJ-019, FR-PRJ-020, FR-PRJ-022.
- Gap: the user's decision of 2026-12-03 left the following points open. Each is written into the specification as stated in option 1 of its point, as recommended, and awaits the user's confirmation:
  - a. Switching from a page outside any project (FR-PRJ-019, item 3). Options: 1. (Recommended, adopted) open the Overview page of the chosen project. 2. Stay on the page and only change the current project.
  - b. Opening a project page by link or typed address (FR-PRJ-015). Options: 1. (Recommended, adopted) makes that project the remembered project, so the remembered project is always the one last used. 2. Only the project switcher changes the remembered project.
  - c. Reaching the project list page (FR-PRJ-018). Options: 1. (Recommended, adopted) an "All projects" entry after the projects in the switcher. 2. Another WEBSITE entry point, outside the switcher.
  - d. Filters and other choices on the page left (FR-PRJ-020). Options: 1. (Recommended, adopted, derived from the rule that identifiers are not carried) none is carried; the target page opens in its initial state. 2. Carry the choices that name no entity, such as the sort order, and drop the Sprint and Release filters.
  - e. Choosing the project of the current page (FR-PRJ-022). Options: 1. (Recommended, adopted) the user stays on the page. 2. Apply FR-PRJ-019 as for any other project, so an item page leads to its section's list page.
  - f. Empty state (FR-PRJ-012, FR-PRJ-017). Options: 1. (Recommended, adopted) the message "No projects", on the project list page shown by the WEBSITE home. 2. Another wording, such as one that tells the user to ask a platform administrator for access.
