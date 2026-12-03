---
title: Technical open questions
status: draft
last-reviewed: 2026-12-03
related: [README.md, business-outputs.md, web-api.md, security.md, testing.md, layered-architecture.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed; TOQ-043 was resolved on 2026-12-03 and removed.

## Open

### TOQ-044: order of the project listing of `/api/v1/projects`

FR-PRJ-011 orders the project list by name and names the WEBSITE uses of that order; FR-PRJ-023 says the project list is not WEBSITE-only. `/api/v1/projects` (CLI `project list`) and the administrator project page page by ascending id (W3, [business-outputs.md](business-outputs.md#caller-and-projects)), and a token's listing is further limited by its grants. Options: a) keep id order (today); b) order by name, with a keyset cursor `after=<name>` and `next` a name, an exception to W3. Recommendation: b), since the CLI's listing then follows FR-PRJ-011. A functional reading: put to the user through the functional specification.

### TOQ-045: project switcher on the error page

FR-PRJ-018 requires the switcher on every page shown to a logged-in user. The error page `error.html` is a minimal shell that never renders the logged-in layout ([web-api.md](web-api.md#website-routes), Refusals; U, 2026-12-02), so it has no switcher. Options: a) keep the minimal shell, reading FR-PRJ-018 as excluding the error page (needs a functional statement); b) render the switcher on the error page when a valid session exists. Recommendation: a), which keeps the error page independent of the services that a failure may concern.
