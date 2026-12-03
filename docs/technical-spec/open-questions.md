---
title: Technical open questions
status: draft
last-reviewed: 2026-12-03
related: [README.md, architecture.md, business-outputs.md, web-api.md, security.md, testing.md, layered-architecture.md, ../functional-spec/open-questions.md]
---

# Technical open questions

## Overview

Nothing here is decided. When an item is decided, the decision goes into the affected file and the item is removed. Numbers are never reused: TOQ-001 to TOQ-027 were resolved on 2026-11-23 and removed; TOQ-028 to TOQ-031 were resolved on 2026-11-30 and removed; TOQ-032 to TOQ-040 were resolved on 2026-12-01 and removed; TOQ-041 and TOQ-042 were resolved on 2026-12-02 and removed.

## Open

| # | Question | Options | Recommendation |
|---|----------|---------|----------------|
| TOQ-043 | Tabler 1.8.0's CSS draws form check marks, select arrows, validation, close-button, navbar-toggler, number-input and file icons from 32 `data:image/svg+xml` URLs [S104]. Under SE7, `img-src` falls back to `default-src 'self'`, which does not match `data:` [S108 §6.1.6, §6.7.2.8, S109]: those icons are blocked, and the browser check of T9 ("the browser console reports no CSP violation", [testing.md](testing.md#website-render-tests)) fails on every page with a checkbox, a select or a validation state. Raised 2026-12-03. | a) Add `img-src 'self' data:` to SE7. b) Keep SE7; `planner.css` overrides each of the 32 properties with SVG files served from `/static/{name}`, repeated at every Tabler upgrade. c) Keep SE7 and the blocked icons, and narrow the T9 check. | a): the upstream CSS renders as published, with no override to maintain. Residual: a `style` attribute could then also load `data:` images, which the `style` value rule of SE7 already excludes. |
