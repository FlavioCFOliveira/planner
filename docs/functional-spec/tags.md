---
title: Tags
status: draft
last-reviewed: 2026-12-29
related: [work-items.md, kanban-boards.md, actors-and-roles.md, overview.md, project-views.md, cli.md, audit-log.md, sprints.md, multi-project.md]
---

# Tags

## Overview

Tags classify Work Items. The model follows GitLab labels: simple tags and scoped tags. It differs from GitLab in one point, decided by the user: a Work Item has at most one tag of each `name`, simple or scoped (BR-TAG-003).

## Functional Requirements

- FR-TAG-001: Each project SHALL have its own set of tags.
- FR-TAG-002: Every tag SHALL have a `name`; `desc`, `color` and `value` SHALL be optional.
- FR-TAG-003: The system SHALL support simple tags, which have only a name and no categorisation (for example `frontend`, `backend`, `design`, `qa`).
- FR-TAG-004: The system SHALL support scoped tags, which have a name and a sub-value and are written `name::value` (for example `prioridade::1-critica`, `prioridade::2-alta`, `prioridade::3-baixa`).
- FR-TAG-005: The system SHALL allow a Work Item to have several tags, each with a different `name`. A Work Item, open or closed, SHALL NOT have two tags with the same `name`, whatever their values: neither two scoped tags (for example `prioridade::1-critica` and `prioridade::2-alta`) nor a simple tag and a scoped tag (for example `prioridade` and `prioridade::1-critica`). FR-TAG-016 to FR-TAG-020 state how each operation keeps this rule. Directed by the user on 2026-12-27 (OQ-225); it previously allowed several scoped tags with the same name on a Work Item.
- FR-TAG-006: IF a tag is applied to a Work Item that already has it, THEN the system SHALL refuse the request, except in a bulk edit, on every interface, where it SHALL be accepted and SHALL change nothing ([project-views.md](project-views.md#bulk-edit), FR-VIEW-100).
- FR-TAG-007: IF a tag is created or edited so that its `name` and `value` equal those of another tag in the same project, THEN the system SHALL refuse the request.
- FR-TAG-012: A tag's `name` and `value` SHALL consist only of lowercase ASCII letters `a`–`z`, digits `0`–`9`, hyphen (`-`) and underscore (`_`). As a consequence, neither can contain `::`.
- FR-TAG-013: A tag's `color`, when set, SHALL have the form `#RRGGBB`, where each of `RR`, `GG` and `BB` is two hexadecimal digits.
- FR-TAG-014: A tag's `name` SHALL be 1 to 50 characters. A tag's `value` SHALL be either absent (simple tag) or 1 to 50 characters. A `value` that is empty or consists only of whitespace after trimming SHALL be treated as absent, so the tag is a simple tag (FR-PLT-006 in [overview.md](overview.md)).
- FR-TAG-015: Hexadecimal digits in `color` SHALL be accepted in either letter case; values that differ only in case (for example `#ff0000` and `#FF0000`) denote the same colour.
- FR-TAG-008: The system SHALL allow a simple tag and one or more scoped tags to share the same `name` (for example `prioridade` and `prioridade::1-critica`). This concerns the tags that a project defines; it SHALL NOT let two of them be on the same Work Item (FR-TAG-005).
- FR-TAG-009: The system SHALL allow every field of a tag to be edited. An edited tag remains applied to the same Work Items and keeps defining the same board columns. The only exception is the edit that FR-TAG-018 refuses.
- FR-TAG-010: WHEN a tag is deleted, the system SHALL remove it from every Work Item and SHALL remove every Kanban board column it defines.
- FR-TAG-011: Users with the `owner` or `member` role SHALL be able to create, edit, delete and apply tags. Users with the `viewer` role SHALL NOT. Tag management is not a project setting.

### Designating a tag

- FR-TAG-021: Every request through the WEB API or the CLI that designates a tag SHALL accept either the tag's `id` or its written form, with the meaning that FR-CLI-014 gives them. IF the value designates no tag of the project, THEN the system SHALL refuse the request as not found, and the refusal SHALL name the value given (FR-PLT-010). A tag designated by its written form SHALL be subject to the same rules, and to the same order of refusals, as a tag designated by its `id` and as any other field: in particular, a user who lacks the permission is refused for that reason, whether or not the tag exists. The `tag` token of the filter follows FR-VIEW-040 instead. Coordinator default (OQ-236).

### One tag of each name on a Work Item

The rule of FR-TAG-005 is a directive of the user of 2026-12-27 (OQ-225). FR-TAG-016 to FR-TAG-020 state how it is kept; they are coordinator defaults, for the user to confirm (OQ-226 to OQ-231, OQ-233).

- FR-TAG-016: WHEN a tag is applied to a Work Item that does not have it, the system SHALL remove from the Work Item every other tag with the same `name`, simple or scoped, in the same operation: either the tag is applied and the others are removed, or nothing changes. The operation SHALL append one `modify` entry, which lists the tags before and after (FR-AUD-018). This SHALL apply to every way of applying a tag to an existing Work Item, through the WEBSITE, the WEB API and the CLI, including the bulk edit (FR-VIEW-101) and the move of a card (FR-KBN-019).
- FR-TAG-017: IF a request to create a Work Item (FR-WI-039) or a bulk edit (FR-VIEW-102) itself names, among the tags to apply, two different tags with the same `name`, THEN the system SHALL refuse the whole request and SHALL change nothing. The refusal SHALL state this rule and name the tags in conflict by their written form (FR-PLT-010).
- FR-TAG-018: IF an edit would change the `name` of a tag to the `name` of another tag that is on at least one of the Work Items, open or closed, that have the edited tag, THEN the system SHALL refuse the edit and SHALL change nothing. The refusal SHALL state this rule and name the `id` of every such Work Item, in ascending order (FR-PLT-010). An edit that does not change the `name` SHALL NOT be refused under this rule, an edit of the `value` included: it gives no Work Item a second tag of the same `name`. FR-TAG-007 SHALL still apply to every edit.
- FR-TAG-019: FR-TAG-005 SHALL hold whatever requests are made at the same time. In particular, two concurrent requests that apply different tags with the same `name` to a Work Item SHALL leave it with only one of them, and an edit of a tag concurrent with the application of another SHALL NOT leave a Work Item with two tags of the same `name`.
- FR-TAG-020: The system SHALL NOT change by itself a Work Item that already had two or more tags with the same `name` when the rule of FR-TAG-005 was introduced. Such a Work Item SHALL keep them until one of these operations leaves it with a single tag of that `name`: a tag with that `name` that it does not have is applied to it (FR-TAG-016); a bulk edit adds a tag with that `name`, also one that it already has (FR-VIEW-101); its card is moved to a column whose tag has that `name`, also one that it already has (FR-KBN-019); or a user removes the tags in excess. Outside a bulk edit and a card move, applying a tag that it already has stays refused (FR-TAG-006). No other change of such a Work Item SHALL be refused because of them.

### Tag list

On 2026-12-29 the user directed that the list of tags and the [list of members](actors-and-roles.md#member-list) receive the same changes as the lists of Sprints and Releases, adapted to what they are (OQ-279), and decided that a tag is created and edited in a modal dialog (OQ-280) and that the list is ordered by `name` and then by `value` (OQ-291). Every other point of this subsection and of BR-TAG-004 is a coordinator default, for the user to confirm (OQ-281 to OQ-286, OQ-288, OQ-292).

- FR-TAG-022: The WEBSITE, the WEB API and the CLI SHALL each offer the list of the tags of a project, filterable by the filter of BR-TAG-004. FR-SPR-038 and FR-SPR-039 SHALL apply to it, with the tag in the place of the Sprint, BR-TAG-004 in the place of BR-SPR-004 and the field `type` in the place of `state`: who can consult it, the total, the parameters, which are `type` and `search`, and the refusals, which name the value refused and state the values `simple` and `scoped`. The order differs: on every interface, the list SHALL be ordered by `name` and then by `value`; decided by the user on 2026-12-29 (OQ-291). A simple tag SHALL come before the scoped tags of the same `name`. Each field SHALL be compared on its own, character by character by Unicode code point, a text that is a prefix of another coming first; thus the hyphen comes before the digits, the digits before the underscore and the underscore before the letters (FR-TAG-012). Because the pair is unique (BR-TAG-002), no two tags tie. The order SHALL be ascending (`asc`), which is the order WHERE none is given, or descending (`desc`), the exact reverse. These details are a coordinator default (OQ-292). This order concerns the tag list only: the tags shown on a Work Item, the values suggested in a filter and the other places that offer tags are unchanged.
- FR-TAG-023: On the WEBSITE, FR-SPR-040 to FR-SPR-044, FR-SPR-048 and FR-SPR-050 SHALL apply to the page of the tag list, with the tag in the place of the Sprint, the `type` in the place of the `state` and FR-TAG-011 in the place of FR-SPR-013, and with these differences:
  - the heading is `Tags` and the control that creates is `New tag`;
  - the selector offers `Simple`, `Scoped` and `All`, in this order, for the `type` `simple`, the `type` `scoped` and no `type`; the number of `All` is the sum of the other two; and the filter bar offers `type` as its only field, with the values `simple` and `scoped`;
  - the order control shows `Name A to Z` (`order=asc`) or `Name Z to A` (`order=desc`), the order of FR-TAG-022;
  - the entry `Tags` of the project's navigation opens the list at an address that carries no filter and no order, that is, with every tag, from A to Z;
  - the messages of an empty list are `No tags yet` and `No tags match this filter`;
  - the operations of FR-SPR-050 are creation, edit and deletion.
- FR-TAG-024: Each row of the tag list on the WEBSITE SHALL show its tag in two parts, one below the other:
  - in the first, the tag as a coloured label with its written form as text, with the appearance that it has on a card (FR-KBN-040). It is not a link;
  - in the second, its `id`, written `#<id>`, and its `desc`, WHERE it has one, shown whole to every user and wrapping onto further lines as needed, never cut, because a tag has no item page that would show the rest (FR-TAG-025);
  - on the right, its `color`, WHERE it has one, as a swatch with the value `#RRGGBB` in text, so that colour is never the only information, and, for the users who may manage tags (FR-TAG-011), the actions `Edit` and `Delete`. `Delete` SHALL keep its confirmation dialog (FR-PLT-019), which states that the tag is removed from every Work Item and that every board column it defines is removed (FR-TAG-010).

  Users with the `viewer` role SHALL be offered neither action, nor `New tag`; they SHALL see the same rows, numbers, filter and order.
- FR-TAG-025: A tag has no item page. WHEN a user who may manage tags chooses a row anywhere other than on its controls, or presses the Enter key WHILE the row has the keyboard focus, the WEBSITE SHALL open the dialog that edits its tag (FR-TAG-026). For every other user, choosing a row or pressing the Enter key on it SHALL do nothing. Choosing a row with the Ctrl, Cmd or Shift key held, or with the middle button of the pointer, SHALL do nothing for any user, and no gesture on a row SHALL open a new browser tab. The other rules of FR-SPR-047 SHALL apply to the rows, for every user: selecting text, reaching each row with the keyboard, the arrow keys, and the Enter key on a control of a row.
- FR-TAG-026: WHEN the user chooses `New tag`, `Edit` on a row, or a row as FR-TAG-025 states, the WEBSITE SHALL open the form that creates or edits the tag in a modal dialog over the page. That both forms open in a modal dialog was decided by the user on 2026-12-29 (OQ-280); the rest of this requirement is a coordinator default (OQ-284). The form SHALL offer `name`, `value`, `color`, which the user can leave without a colour, and `desc`; its confirm action SHALL be `Save`. FR-KBN-067 SHALL apply to the dialog, reading "list" for "board": in particular, IF the request is refused, for example under FR-TAG-007 or FR-TAG-018, THEN the dialog SHALL stay open, SHALL show the refusal with the data that it names and SHALL keep what the user entered.
- FR-TAG-027: FR-TAG-023 to FR-TAG-026 SHALL apply to the WEBSITE only; the list itself, its filter and its order (FR-TAG-022, BR-TAG-004) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-028).

## Business Rules

- BR-TAG-001: The same tag cannot be applied twice to the same Work Item.
- BR-TAG-002: Within a project, the combination of `name` and `value` is unique. `prioridade::1-critica` and `prioridade::2-alta` are distinct tags; the simple tag `prioridade` is distinct from both; there cannot be two `prioridade::1-critica` tags, nor two simple `frontend` tags.
- BR-TAG-003: A Work Item has at most one tag of each `name`, whatever the values. `prioridade`, `prioridade::1-critica` and `prioridade::2-alta` can all exist in a project, but a Work Item has at most one of them. Directed by the user on 2026-12-27 (OQ-225). GitLab lets a simple label stay beside a scoped one of the same name; planner deliberately does not. The only exception is the tags stored before the rule (FR-TAG-020).
- BR-TAG-004: The list of tags has one filter, with the same meaning on the WEBSITE, in the WEB API and in the CLI. It has two criteria, both optional: `type`, which is `simple` (the tag has no `value`) or `scoped` (it has one), in exactly this letter case; and one free text, `search`, which selects the tags whose written form (`name`, or `name::value` for a scoped tag) contains it. The free text, `#` followed only by digits included, the combination of the two criteria and the list without a filter follow BR-SPR-004, with the tag in the place of the Sprint and the written form in the place of the `name`. A tag has no field named `type`: the criterion is derived from its `value`. Coordinator default (OQ-281).

## Acceptance Criteria

- Given a Work Item tagged `frontend`, when a user applies `frontend` to it again, then the request is refused.
- Given a project with the scoped tag `prioridade::1-critica` of `id` 12, when a `member` applies it to a Work Item through the WEB API as `12` or as `prioridade::1-critica`, then the result is the same; when the `member` gives `prioridade::9-x`, which no tag has, then the request is refused as not found and names `prioridade::9-x`; when a `viewer` gives any of the three, then the request is refused for lack of permission (FR-TAG-021).
- Given a tag `prioridade::1-critica`, when a user creates another `prioridade::1-critica` in the same project, then the request is refused.
- Given a scoped tag `prioridade::1-critica`, when a user creates the simple tag `prioridade`, then it is accepted.
- Given a tag applied to two Work Items and defining a board column, when a user renames it, then both Work Items keep it and the column remains.
- Given a tag applied to two Work Items and defining a board column, when a user deletes it, then it is removed from both Work Items and the column is removed.
- Given a user with the `viewer` role, when they create a tag, then the request is refused.
- Given a request to create a tag named `Frontend` or `front end`, then it is refused.
- Given a request to create a tag with `color` `#F00`, then it is refused.
- Given a request to create a tag with `color` `#ff0000`, then it is accepted.
- Given a request to create a tag with a 51-character `name`, then it is refused.
- Given no tag named `backend` in the project, when a user creates a tag with `name` `backend` and a `value` that is an empty string or only spaces, then the simple tag `backend` is created with no `value` (FR-TAG-014, FR-PLT-006).
- Given a Work Item tagged `prioridade::1-critica` and `frontend`, when a user applies `prioridade::2-alta` to it, then it has `prioridade::2-alta` and `frontend` only, and exactly one `modify` entry is appended, which lists the tags before and after (FR-TAG-016).
- Given a Work Item tagged `prioridade::1-critica`, when a user applies the simple tag `prioridade`, then it has `prioridade` and not `prioridade::1-critica`; when the user then applies `prioridade::2-alta`, then it has `prioridade::2-alta` and not `prioridade` (FR-TAG-005, FR-TAG-016).
- Given a request to create a Work Item with the tags `prioridade` and `prioridade::1-critica`, or with `prioridade::1-critica` and `prioridade::2-alta`, then it is refused, the refusal names both tags, and no Work Item is created (FR-TAG-017).
- Given closed Work Item #7 and open Work Item #9, both tagged `prioridade::1-critica` and `urgencia::alta`, when a user changes the `name` of the tag `urgencia::alta` to `prioridade`, then the edit is refused, the refusal states the rule and names #7 and #9, and nothing changes; given no Work Item that has both tags, then the edit is accepted (FR-TAG-018).
- Given a Work Item tagged `prioridade::1-critica`, when a user changes the `value` of that tag to `1-maxima`, or clears it where the project has no simple tag `prioridade`, then the edit is accepted and the Work Item keeps the tag (FR-TAG-018).
- Given a Work Item with no tag, when two users apply `prioridade::1-critica` and `prioridade::2-alta` to it at the same time, then it ends with exactly one of the two (FR-TAG-019).
- Given a Work Item that had `prioridade::1-critica` and `prioridade::2-alta` before the rule, when a user edits its `title`, then the edit is accepted and it keeps both tags; when a user then applies `prioridade::3-baixa`, then it has `prioridade::3-baixa` and neither of the others (FR-TAG-020).

Tag list:

- Given the tags #1 `frontend`, #2 `prioridade::1-critica`, #3 `prioridade::2-alta` and #4 `prioridade`, when a user lists the tags with the `type` `scoped` through the WEBSITE, the WEB API or the CLI, then each gives #2 and #3 and the total 2; with the free text ` PRIORIDADE `, #4, #2 and #3, in this order; with both, #2 and #3; with the free text `prioridade::1`, #2 only; with `#4`, #4 only; with no filter, #1, #4, #2 and #3, in this order; with no filter and the order `desc`, #3, #2, #4 and #1 (BR-TAG-004, FR-TAG-022).
- Given the tags `qa::b`, `qa-x`, `qa` and `qa::a`, when a user lists the tags with no order, then they are given in the order `qa`, `qa::a`, `qa::b`, `qa-x`, because the `name` is compared before the `value` (FR-TAG-022).
- Given a project, when a user lists its tags with the `type` `Scoped`, `other` or an empty one, through the WEBSITE, the WEB API or the CLI, then each request is refused, and the refusal names `type` and the value given and states `simple` and `scoped` (FR-TAG-022).
- Given the same four tags, when a user chooses `Tags` in the project's navigation, then the address carries neither a filter nor an order, #1, #4, #2 and #3 are shown in this order, the order control reads `Name A to Z`, and the selector shows `Simple` 2, `Scoped` 2 and `All` 4, marked as current; when the user then chooses `Scoped`, then #2 and #3 are shown and the numbers are the same (FR-TAG-023).
- Given tag #2 with the `color` `#FF0000` and a `desc` of three lines, and tag #4 with neither, when a `member` opens the list, then the row of #2 shows its coloured label, `#2`, the whole `desc`, on as many lines as it needs, a swatch with `#FF0000`, `Edit` and `Delete`, and the row of #4 shows no `desc` and no colour; a `viewer` sees the same rows with no action and no `New tag` (FR-TAG-024).
- Given the list, when a `member` chooses the row of #2 outside its controls, or presses Enter while that row has the focus, then the dialog that edits #2 opens; with Ctrl held, or with the middle button, then nothing opens; when a `viewer` does any of these, then nothing opens; for both, the Down key moves the focus to the next row (FR-TAG-025).
- Given the list, when a `member` chooses `New tag` and saves the `name` `frontend`, which tag #1 has, then the dialog stays open, shows the refusal of FR-TAG-007 and keeps what was entered; when the `member` changes the `name` to `backend` and saves, then the dialog closes and the list is shown again at the same address, with the numbers up to date; when the `member` instead chooses Cancel, then nothing is created (FR-TAG-023, FR-TAG-026).
- Given the list filtered with the `type` `scoped`, when a `member` clears the `value` of #3 in the dialog and the project has no simple tag with that `name`, then #3 leaves the list, the number of `Scoped` falls by 1 and that of `Simple` rises by 1 (FR-TAG-023).
- Given a project with no tag, when a `member` opens the list from the navigation, then it shows `No tags yet` and `New tag`; with the free text `x` applied, it shows `No tags match this filter` and `Clear filter` (FR-TAG-023).

## Inputs / Outputs

| Field | Description | Required |
|-------|-------------|----------|
| `name` | Tag name. | Yes |
| `desc` | Description of the tag. | No |
| `color` | Display colour, `#RRGGBB` (for example `#FF0000`). | No |
| `value` | Sub-value; present only on scoped tags. | No |

## Dependencies

Kanban board columns are defined by tags, and a card move follows the rule of one tag of each name ([kanban-boards.md](kanban-boards.md), FR-KBN-019). Creation with tags: [work-items.md](work-items.md) (FR-WI-039). Bulk edit: [project-views.md](project-views.md#bulk-edit) (FR-VIEW-101, FR-VIEW-102). What the CLI reports: [cli.md](cli.md) (FR-CLI-024). Audit entries: [audit-log.md](audit-log.md) (FR-AUD-018). Refusals: [overview.md](overview.md) (FR-PLT-010). Tag list: [sprints.md](sprints.md#sprint-list) (FR-SPR-038 to FR-SPR-044, FR-SPR-047, FR-SPR-048, FR-SPR-050, BR-SPR-004), [kanban-boards.md](kanban-boards.md) (FR-KBN-040, FR-KBN-067), [overview.md](overview.md#website-forms) (FR-PLT-015, FR-PLT-019) and [cli.md](cli.md) (FR-CLI-028).

## Glossary References

[Tag](glossary.md#tag), [Simple tag](glossary.md#simple-tag), [Scoped tag](glossary.md#scoped-tag).
