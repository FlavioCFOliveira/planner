---
title: Multiple projects
status: draft
last-reviewed: 2026-12-30
related: [overview.md, actors-and-roles.md, users-and-identity.md, audit-log.md, project-views.md, cli.md, kanban-boards.md, sprints.md]
---

# Multiple projects

## Overview

The platform supports multiple projects. Each project is isolated in its own database; a central database orchestrates the platform.

On the WEBSITE, each user works in one project at a time, their current project. A project switcher, present on every page, moves the user between the projects they can access, and the WEBSITE home opens the Overview page of the current project ([Project list, current project and switcher](#project-list-current-project-and-switcher)). The requirements of that section were decided by the user on 2026-12-03, including the order of the project list and the confirmation of the choices first adopted as recommendations (former OQ-094 and OQ-095); the error page as the only page without the project switcher was decided the same day.

Platform administrators manage the projects on a page of their own, the [administration list of projects](#administration-list-of-projects).

## Functional Requirements

- FR-PRJ-001: The system SHALL support multiple projects.
- FR-PRJ-002: The system SHALL store each project in its own, separate database, named `planner_<project>`, where `<project>` is the project name.
- FR-PRJ-003: The system SHALL keep a central database, named `planner`, holding platform-wide data, including: which projects exist; the platform's users; the permissions each user has in each project; the platform audit log. The project description (`desc`, FR-PRJ-010) is project data, not platform-wide data, and is held with the project (FR-PRJ-004).
- FR-PRJ-004: The system SHALL store a project's comments, audit log and description (`desc`, FR-PRJ-010) in that project's database.
- FR-PRJ-005: A project name SHALL consist of 1 to 50 characters, drawn from lowercase letters `a`–`z`, digits `0`–`9` and underscore, and SHALL start with a letter; that is, it SHALL match `^[a-z][a-z0-9_]{0,49}$`.
- FR-PRJ-006: A project name SHALL be unique on the platform.
- FR-PRJ-007: The system SHALL NOT allow a project to be renamed.
- FR-PRJ-010: A project SHALL have an optional description, `desc`, in addition to its name. `desc` SHALL have no functional length limit. It is a project setting (FR-ACC-008): users with the `owner` role and platform administrators SHALL be able to edit it.
- FR-PRJ-008: Only platform administrators SHALL be able to create and delete projects. Creating a project requires naming at least one `owner`, picked through the administrator user search (FR-ACC-015, FR-ACC-021).
- FR-PRJ-009: WHEN a project is deleted, the system SHALL drop the project's database, remove every role that refers to the project, and record the deletion in the central audit log.

### Project list, current project and switcher

- FR-PRJ-011: A user's project list SHALL hold every project the user can consult: each project in which the user holds the `viewer`, `member` or `owner` role (FR-ACC-005) and, for a platform administrator, every project (FR-ACC-006, FR-ACC-007). It SHALL hold no other project. The project list SHALL be ordered by project name, ascending, comparing names character by character by Unicode code point, a name that is a prefix of another coming first. Because a project name holds only lowercase letters `a`–`z`, digits `0`–`9` and underscore (FR-PRJ-005), this order is alphabetical, with digits before underscore and underscore before letters; because names are unique (FR-PRJ-006), no two projects tie. This order SHALL apply to the project list page (FR-PRJ-012), the project switcher (FR-PRJ-018) and the choice of the first project of the project list (FR-PRJ-016), and to every listing of projects offered by the WEB API and the CLI, including the listing of projects made with a token. A listing made with a token SHALL hold only the projects in which the token's user holds a role (FR-AUTH-008); for a platform administrator, it SHALL NOT hold the projects in which the administrator holds no role (FR-AUTH-046), as confirmed by the user on 2026-12-04.
- FR-PRJ-012: The WEBSITE SHALL offer a project list page, which shows the user's project list (FR-PRJ-011) as FR-PRJ-033 states. IF the user's project list is empty, THEN the project list page SHALL show the message "No projects" in place of the list. WHERE only the filter leaves the list empty, FR-PRJ-033 states the message.
- FR-PRJ-013: A project page is a WEBSITE page that shows content of one project: the project's Overview page (FR-VIEW-019) or any other page of that project. An item page is a project page that shows one entity of the project designated by its identifier, such as a Work Item, a board, a Sprint or a Release. A tag and a member have no item page (FR-TAG-025, FR-ACC-031). Every item page belongs to the section of the project that lists entities of that kind; the page of that section that lists them is the section's list page (for example, the Work Item list for a Work Item, the board list for a board). Pages that show no project's content, such as the project list page, the administration pages, the user's profile and the user's tokens, are outside any project.
- FR-PRJ-014: The WEBSITE SHALL remember, for each browser, the user's remembered project: the project the user last used on that browser. The WEBSITE SHALL keep it across visits and logins on the same browser.
- FR-PRJ-015: WHEN the user chooses a project in the project switcher (FR-PRJ-018), and WHEN the user opens a project page that they are allowed to open, by any means including a link or an address typed in the browser, the WEBSITE SHALL make that page's project the remembered project (FR-PRJ-014).
- FR-PRJ-016: The user's current project SHALL be the remembered project (FR-PRJ-014) WHERE it is in the user's project list (FR-PRJ-011). WHERE no project is remembered, or the remembered project is no longer in the user's project list (for example because the project was deleted, or the user's role in it was removed), the current project SHALL be the first project of the user's project list. WHERE the user's project list is empty, the user SHALL have no current project.
- FR-PRJ-017: WHEN the user opens the WEBSITE home, the WEBSITE SHALL show the Overview page (FR-VIEW-019) of the user's current project (FR-PRJ-016). IF the user has no current project, THEN the WEBSITE home SHALL show the project list page, with the message of FR-PRJ-012.
- FR-PRJ-018: The WEBSITE SHALL offer a project switcher on every page shown to a logged-in user, except the error page, which reports that the WEBSITE cannot show the requested page and keeps a minimal frame without the project switcher. The error page is the only page shown to a logged-in user without the project switcher. WHILE focus mode is on, on a board page (FR-KBN-046), the project switcher SHALL be hidden at the user's request and SHALL be shown again when the user turns focus mode off; this is not an exception to this requirement. The project switcher SHALL show the current project: on a project page, the project of that page; on a page outside any project, the user's current project (FR-PRJ-016), or no project WHERE the user has none. When opened, it SHALL list every project of the user's project list (FR-PRJ-011), in the order of that list, and SHALL offer, after them, an entry "All projects" that opens the project list page (FR-PRJ-012).
- FR-PRJ-019: WHEN the user chooses, in the project switcher, a project other than the project of the page they are on, the WEBSITE SHALL open the target page in the chosen project, determined as follows:
  1. on a project page that is not an item page, the target page SHALL be the same page of the chosen project;
  2. on an item page, the target page SHALL be the list page of the item page's section in the chosen project (FR-PRJ-013); the identifier of the entity SHALL NOT be carried to the chosen project;
  3. on a page outside any project, the target page SHALL be the Overview page of the chosen project.
- FR-PRJ-020: The target page of FR-PRJ-019 SHALL be shown in its initial state: the filter of the Work Item list and of Kanban boards (FR-VIEW-035), the filters of the Sprint list, of the Release list, of the tag list, of the member list, of the board list and of the audit log of the project (BR-SPR-004, BR-REL-003, BR-TAG-004, BR-ACC-004, BR-KBN-008, BR-AUD-003), the Sprint and Release filters of the Gantt chart (FR-VIEW-006), paging and other choices made on the page the user leaves SHALL NOT be carried to the chosen project, because they may designate entities of the project the user leaves. WHERE the target page is the board list page, FR-KBN-061 SHALL apply in the chosen project: the WEBSITE shows the board remembered for the chosen project, with the filter remembered for it, which designates entities of the chosen project only. Amended on 2026-12-10 under the user's directive of that date (OQ-122).
- FR-PRJ-021: IF the user may not open the target page of FR-PRJ-019 in the chosen project, because their role in that project does not allow it or the page does not exist there, THEN the WEBSITE SHALL show the Overview page of the chosen project instead, which every user who can consult the project may open (FR-VIEW-020).
- FR-PRJ-022: WHEN the user chooses, in the project switcher, the project of the page they are on, the WEBSITE SHALL leave the user on that page.
- FR-PRJ-023: The remembered project, the current project, the project switcher and the WEBSITE home (FR-PRJ-014 to FR-PRJ-022) SHALL be offered by the WEBSITE only: the CLI SHALL NOT offer them (FR-CLI-006). The project list itself (FR-PRJ-011) is not WEBSITE-only.

### Project list: filter and page

Directed by the user on 2026-12-30: the project list page takes the style of the other lists (OQ-303, FR-PLT-043). Every other point of this subsection and of BR-PRJ-003 is a coordinator default, for the user to confirm (OQ-304).

- FR-PRJ-032: The project list of FR-PRJ-011 SHALL be filterable by the filter of BR-PRJ-003 on the project list page of the WEBSITE, in the WEB API and in the CLI. It SHALL be a paged list (FR-PLT-023) in the order of FR-PRJ-011, by project name: ascending (`asc`), which is the order WHERE none is given, or descending (`desc`), the exact reverse. Its total SHALL count the projects of the user's project list that satisfy the filter (FR-PLT-025). In the WEB API and in the address of the WEBSITE, the filter SHALL be carried by the parameter `search`, in the [address form](project-views.md#address-form) of the Work Item list. IF a request gives the list more than one free text, or a field, THEN the system SHALL refuse it, as FR-SPR-039 states, in the same way on every interface (FR-PLT-034), and the refusal SHALL name the free text or the field concerned (FR-PLT-010). Which projects the list holds SHALL NOT change (FR-PRJ-011), nor what the WEB API and the CLI give for each. The project switcher (FR-PRJ-018) SHALL NOT change.
- FR-PRJ-033: FR-SPR-040, FR-SPR-041, FR-SPR-043, FR-SPR-044 and FR-SPR-048 SHALL apply to the project list page, with the project in the place of the Sprint, and with these differences:
  - the heading is `Projects`, and the page has no control that creates, projects being created on the administration list (FR-PRJ-029);
  - the page has no selector, and the filter bar offers no field: it is that of FR-PRJ-026;
  - the order control shows `Name A to Z` (`order=asc`) or `Name Z to A` (`order=desc`), the order of FR-PRJ-032;
  - the page opens at an address that carries no filter and no order, that is, with every project of the list, from A to Z;
  - the messages of an empty list are `No projects` (FR-PRJ-012), with no control, and `No projects match this filter`, with the control `Clear filter`.

  WHERE the WEBSITE home shows this page (FR-PRJ-017), these rules SHALL apply to it, and its controls SHALL open the addresses of the project list page.
- FR-PRJ-034: Each row SHALL show its project on one line: the icon of the projects, hidden from assistive technology; the `name`, as a link to the project's Overview page; and, on the right, WHERE the user holds a role in the project, `Your role` with that role in text, so that colour is never the only information. The row of a project in which a platform administrator holds no role SHALL show no role. The rows SHALL offer no action and SHALL show neither the `id`, the members nor the owners, which the project list does not hold. FR-PRJ-028 SHALL apply to the rows.
- FR-PRJ-035: FR-PRJ-033 and FR-PRJ-034 SHALL apply to the WEBSITE only; the list itself, its filter and its order (FR-PRJ-032, BR-PRJ-003) SHALL be the same through the WEB API and the CLI ([cli.md](cli.md), FR-CLI-030), except that a listing made with a token holds only the projects that FR-PRJ-011 states.

### Administration list of projects

Directed by the user on 2026-12-30 with the lists of users and of the audit log (OQ-293). Every point of this subsection and of BR-PRJ-002 beyond that directive is a coordinator default: the rows, the actions and the creation dialog (OQ-297 to OQ-299) were confirmed by the user on 2026-12-30; the others are for the user to confirm (OQ-294 to OQ-296, OQ-302). The rules on creating and deleting a project do not change: FR-PRJ-005 to FR-PRJ-009, FR-ACC-015, FR-ACC-018, FR-ACC-021 and FR-ACC-022 apply as before.

- FR-PRJ-024: The WEBSITE SHALL offer platform administrators the administration list of projects, which holds every project of the platform, filterable by the filter of BR-PRJ-002. Only platform administrators SHALL be able to read it; IF any other user requests it, whatever their project roles, THEN the system SHALL refuse the request. For each project, the list SHALL hold its `id`, by which the central audit log designates it (FR-AUD-008), its `name`, the role that the administrator holds in it, WHERE they hold one, the number of its members, and its owners, each by the name to display (FR-IDN-021, FR-IDN-030). It SHALL be a paged list (FR-PLT-023) in the order of FR-PRJ-011, by project name: ascending (`asc`), which is the order WHERE none is given, or descending (`desc`), the exact reverse. Its total SHALL count the projects that satisfy the filter (FR-PLT-025). It SHALL be offered by the WEBSITE only, being a platform-level operation (FR-AUTH-047, FR-CLI-006). It is another operation than the project list of FR-PRJ-011, and this requirement SHALL change neither what that list holds nor the project switcher (FR-PRJ-018).
- FR-PRJ-025: The address of the page SHALL carry the free text in the parameter `search`, in the [address form](project-views.md#address-form) of the Work Item list. IF a request gives the list more than one free text or any field, THEN the system SHALL refuse it, as FR-SPR-039 states, and the refusal SHALL name the free text or the field concerned (FR-PLT-010).
- FR-PRJ-026: FR-SPR-040, FR-SPR-041, FR-SPR-043, FR-SPR-044 and FR-SPR-048 SHALL apply to the page of the administration list of projects, with the project in the place of the Sprint and FR-PRJ-008 in the place of FR-SPR-013, and with these differences:
  - the heading is `Projects` and the control that creates is `New project`;
  - the page has no selector, because a project has no state or type that divides the list, and the filter bar offers no field: it holds the free text, the control that clears the filter, the confirm action `Filter` and the Cancel action, and suggests nothing;
  - the order control shows `Name A to Z` (`order=asc`) or `Name Z to A` (`order=desc`), the order of FR-PRJ-024;
  - the list opens at an address that carries no filter and no order (FR-PLT-041), that is, with every project, from A to Z;
  - the messages of an empty list are `No projects yet`, with the control `New project`, and `No projects match this filter`, with the control `Clear filter`.
- FR-PRJ-027: Each row SHALL show its project on two lines:
  - on the first line, the icon of the projects, hidden from assistive technology, and the `name`, as a link to the project's Overview page (FR-VIEW-019);
  - on the second line, the `id`, written `#<id>`; the number of members, written `<n> members`, or `1 member`; and `Owners:` followed by the names to display of the owners, in the order of FR-ACC-020, cut to one line, all of them being on the project's member list;
  - on the right, WHERE the administrator holds a role in the project, `Your role` with that role in text, so that colour is never the only information, and the action `Delete`.
- FR-PRJ-028: FR-SPR-047 SHALL apply to the rows, with the project's Overview page in the place of the item page of the Sprint: choosing a row, or pressing the Enter key WHILE it has the focus, opens that page, and choosing it with the Ctrl, Cmd or Shift key held, or with the middle button of the pointer, opens it in a new browser tab.
- FR-PRJ-029: WHEN the administrator chooses `New project`, the WEBSITE SHALL open in a modal dialog over the page the form that creates a project. The page SHALL NOT show this form outside the dialog. The form SHALL offer the `name`, stating the rule of FR-PRJ-005 and that the name cannot be changed later (FR-PRJ-007); the owners chosen; the administrator user search (FR-ACC-021); and the actions `Create` and Cancel. It SHALL follow these rules:
  - no owner is chosen WHEN the dialog opens; WHILE none is, the form states `No owner chosen yet.`;
  - the administrator can choose several users, each from the result of the search. The users chosen SHALL be shown apart from the result, by the name to display, and SHALL stay chosen WHEN the administrator searches again, whatever the new result holds;
  - a user already chosen SHALL NOT be offered in the result; the administrator SHALL be able to remove each user chosen, who can then be found and chosen again;
  - WHEN a user is added to or removed from the owners, the WEBSITE SHALL announce it to assistive technology, with the user's name to display. After an addition, the focus SHALL return to the search field; after a removal, it SHALL go to the next owner chosen or, WHERE there is none, to the search field;
  - `Create` SHALL create the project with every user chosen as `owner`, and with no other. A request with no owner SHALL still be refused (FR-ACC-015).

  FR-KBN-067 SHALL apply to the dialog, reading "list" for "board": in particular, IF the request is refused, for example under FR-PRJ-005, FR-PRJ-006, FR-ACC-015 or FR-ACC-022, THEN the dialog SHALL stay open, SHALL show the refusal and SHALL keep the `name` and the owners chosen. A search refused under FR-ACC-020 SHALL show its refusal in the dialog and SHALL keep them too.
- FR-PRJ-030: `Delete` SHALL keep its confirmation dialog (FR-PLT-019), which SHALL name the project, with its `id`, and SHALL state that its Work Items, boards, comments and audit log are deleted, that its members lose their roles in it, and that this cannot be undone (FR-PRJ-009).
- FR-PRJ-031: FR-SPR-050 SHALL apply to the list after a creation or a deletion, and to a refused deletion, with the project in the place of the Sprint.

## Business Rules

- BR-PRJ-001: Tags, comments, boards, Sprints, Releases and Work Item identifiers are per project ([tags.md](tags.md), [comments.md](comments.md), [kanban-boards.md](kanban-boards.md), [sprints.md](sprints.md), [releases.md](releases.md), [work-items.md](work-items.md)).
- BR-PRJ-002: The administration list of projects has one filter with one optional criterion, the free text `search`, which selects the projects whose `name` contains it, under the rules of FR-VIEW-041 with `name` in the place of `title`. Thus the text is trimmed, an empty text is treated as absent, letter case is ignored, and `#` followed only by digits selects instead only the project with that `id`. The owners are not searched. WHERE no free text is given, the list holds every project. Coordinator default (OQ-295).
- BR-PRJ-003: The project list has one filter, with the same meaning on the WEBSITE, in the WEB API and in the CLI, with one optional criterion: the free text `search`, which selects the projects whose `name` contains it. The text is trimmed, an empty text is treated as absent, and letter case is ignored, as FR-VIEW-041 states; but `#` followed by digits has no special meaning here, unlike in BR-PRJ-002, because this list shows the `id` of a project on no interface: it is searched as any other text, and no `name` can contain `#` (FR-PRJ-005). WHERE no free text is given, the list holds the whole project list. Coordinator default (OQ-304).

## Use Cases

### UC-PRJ-001: Switch project on the WEBSITE

- Actor: logged-in user, through the WEBSITE.
- Trigger: the user opens the project switcher (FR-PRJ-018) and chooses a project.
- Preconditions: the chosen project is in the user's project list (FR-PRJ-011).
- Main flow:
  1. The WEBSITE determines the target page in the chosen project (FR-PRJ-019, FR-PRJ-020).
  2. The WEBSITE shows the target page.
  3. The WEBSITE makes the chosen project the remembered project (FR-PRJ-015).
- Alternate flows:
  - 1a. The chosen project is the project of the page the user is on: the user stays on that page (FR-PRJ-022).
  - 2a. The user may not open the target page in the chosen project: the WEBSITE shows the Overview page of the chosen project instead (FR-PRJ-021).
  - 0a. Instead of a project, the user chooses "All projects": the WEBSITE shows the project list page (FR-PRJ-012), and the remembered project does not change.
- Postconditions: the user is on a page of the chosen project, and the chosen project is the user's current project (FR-PRJ-016).

Acceptance criteria:

- Given a user with a role in projects `alpha` and `beta`, on the Work Item list of `alpha`, when they choose `beta` in the project switcher, then the WEBSITE shows the Work Item list of `beta`, and `beta` becomes the remembered project.
- Given a user with a role in projects `alpha` and `beta`, on the Gantt chart of `alpha` filtered by a Sprint of `alpha`, when they choose `beta`, then the WEBSITE shows the Gantt chart of `beta` with no Sprint or Release filter.
- Given a user with a role in projects `alpha` and `beta`, on the page of Work Item #42 of `alpha`, when they choose `beta`, then the WEBSITE shows the Work Item list of `beta`, not Work Item #42 of `beta`.
- Given a user with a role in projects `alpha` and `beta` and no board remembered for `beta` on the browser, on the page of board 3 of `alpha`, when they choose `beta`, then the WEBSITE shows the board list of `beta`.
- Given a user with a role in projects `alpha` and `beta`, on the page of board 3 of `alpha` filtered with the token `assignee` `=` 7, and board `Roadmap` of `beta` remembered on the browser with the token `tag` `=` `frontend`, when they choose `beta`, then the WEBSITE shows `Roadmap` filtered with `tag` `=` `frontend` only, and not with `assignee` `=` 7 (FR-PRJ-020, FR-KBN-061).
- Given a user with the `owner` role in `alpha` and the `viewer` role in `beta`, on a page of `alpha` that only an `owner` may open, when they choose `beta`, then the WEBSITE shows the Overview page of `beta`.
- Given a platform administrator on an administration page, when they choose project `beta` in the project switcher, then the WEBSITE shows the Overview page of `beta`.
- Given a user on their profile page, when they choose project `alpha`, then the WEBSITE shows the Overview page of `alpha`.
- Given a user on the page of Work Item #42 of `alpha`, when they choose `alpha` in the project switcher, then the user stays on the page of Work Item #42 of `alpha`.
- Given a user with a role in projects `alpha` and `beta` and `beta` remembered, when they open the WEBSITE home, then the WEBSITE shows the Overview page of `beta`.
- Given a user with a role in `alpha` and `beta` and `alpha` remembered, when they open the address of the Work Item list of `beta` directly and then, later, the WEBSITE home on the same browser, then the WEBSITE shows the Overview page of `beta`.
- Given a user with a role in projects `beta` and `alpha`, with `gamma` remembered and the user's role in `gamma` since removed, when they open the WEBSITE home, then the WEBSITE shows the Overview page of `alpha`, the first project of their project list (FR-PRJ-011, FR-PRJ-016).
- Given a user with a role in projects `web`, `api` and `web_app`, created in that order, and no remembered project on the browser, when they open the WEBSITE home, then the WEBSITE shows the Overview page of `api`.
- Given a user with a role in `alpha` and `beta` and `beta` remembered, when `beta` is deleted and the user opens the WEBSITE home, then the WEBSITE shows the Overview page of `alpha`; given a user whose only project was the deleted remembered project, the WEBSITE home shows the project list page with "No projects".
- Given a platform administrator and projects `web_app`, `web2`, `api` and `web`, when they open the project switcher or the project list page, then the projects appear in the order `api`, `web`, `web2`, `web_app`, and the switcher lists "All projects" after them.
- Given a user who holds no role in any project and is not a platform administrator, when they open the WEBSITE home, then the WEBSITE shows the project list page with the message "No projects", and the project switcher shows no current project and lists only "All projects".
- Given a user with the `viewer` role in `alpha` only and projects `alpha` and `beta` on the platform, when they open the project switcher, then it lists `alpha` and not `beta`; given a platform administrator, it lists both.
- Given a logged-in user who requests a page that the WEBSITE cannot show, when the error page is shown, then it shows no project switcher; on every other page shown to that user, the project switcher is present.
- Given a user with a role in projects `web`, `docs` and `api` and an active token, when an AI agent lists the projects through the CLI, then the result lists `api`, then `docs`, then `web`.
- Given a platform administrator with a role in project `web` only, projects `web` and `api` on the platform, and an active token, when an AI agent lists the projects through the CLI, then the result lists `web` and not `api`.
- Given a user on any page, when they choose "All projects" in the project switcher, then the WEBSITE shows the project list page and the remembered project does not change.

## Constraints

- Databases are MariaDB databases (NFR-ARCH-004 in [overview.md](overview.md)).

## Acceptance Criteria

- Given a request to create a project named `web_app2`, then it is accepted.
- Given a request to create a project named `2web`, `Web` or `web-app`, then it is refused.
- Given a project named `web`, when an administrator creates another project named `web`, then the request is refused.
- Given an existing project, when anyone tries to rename it, then the request is refused.
- Given a user with the `member` role, when they edit the project `desc`, then the request is refused; when an `owner` edits it, then the change is accepted.
- Given a project with members who hold active tokens, when an administrator deletes it, then its database is dropped, its roles are removed, the deletion is recorded in the central audit log, and the members' tokens remain active for their other projects.

Project list: filter and page:

- Given a user with the `viewer` role in `web`, the `owner` role in `web_app` and the `member` role in `api`, when they list their projects with the free text ` WEB ` through the project list page, the WEB API or the CLI, then each gives `web` and `web_app`, in this order, and the total 2; with the order `desc`, `web_app` and `web`; with `#1` or `xyz`, no project and the total 0, and no refusal; with no filter, `api`, `web` and `web_app` (BR-PRJ-003, FR-PRJ-032).
- Given a project `webshop` in which the same user, who is not a platform administrator, holds no role, when they search `webshop` through any interface, then the list holds no project (FR-PRJ-011, FR-PRJ-032).
- Given a request for the project list with two free texts, or with the field `role`, when it is made through the WEBSITE, the WEB API or the CLI, then it is not accepted on any of them; the refusals of the server name what they refuse (FR-PRJ-032).
- Given the same user, when they open the project list page, then the order control reads `Name A to Z`, the page shows no selector and no control that creates, and the row of `web` shows `web` and `Your role` with `viewer`, and no action; when they choose that row, then the Overview page of `web` opens, and with Ctrl held it opens in a new browser tab (FR-PRJ-033, FR-PRJ-034).
- Given a platform administrator with a role in `web` only and 120 projects on the platform, when they open the project list page, then 100 projects are shown, the pagination block states 120 records and 2 pages, and only the row of `web` shows a role (FR-PRJ-033, FR-PRJ-034).
- Given a user with no project, when they open the WEBSITE home, then the page shows `No projects` and no control that clears a filter; given a user with projects, when they filter the list with `xyz`, then it shows `No projects match this filter` and `Clear filter` (FR-PRJ-033).

Administration list of projects:

- Given projects #1 `web`, #2 `api` and #3 `web_app`, when a platform administrator opens the administration list of projects from the administration navigation, then the address carries neither a filter nor an order, `api`, `web` and `web_app` are shown in this order, the order control reads `Name A to Z`, and the page shows no selector; when they choose the order control, then `web_app`, `web` and `api` are shown and the address carries `order=desc` (FR-PRJ-024, FR-PRJ-026).
- Given the same projects, when the administrator filters the list with ` WEB `, then `web` and `web_app` are shown and the pagination block states 2 records; with `#2`, then `api` only; with `#99` or `xyz`, then the list shows `No projects match this filter` and `Clear filter`, and nothing is refused (BR-PRJ-002, FR-PRJ-026).
- Given an address of the list that carries two free texts, or the field `state`, when the administrator opens it, then the request is refused, and the refusal names what it refuses (FR-PRJ-025).
- Given a user who holds the `owner` role in every project and is not a platform administrator, when they request the administration list of projects, then the request is refused; when they open the project list page, then it shows their own project list (FR-PRJ-011, FR-PRJ-024).
- Given project #1 `web` with 12 members, of whom `Rui Costa` and `Ana Silva` are owners, when an administrator who holds the `viewer` role in it opens the list, then its row shows `web`, `#1`, `12 members`, `Owners: Ana Silva, Rui Costa`, `Your role` with `viewer`, and `Delete`; an administrator who holds no role in it sees no `Your role`; the row of a project with one member shows `1 member` (FR-PRJ-027).
- Given the list, when the administrator chooses the row of `web` outside its links and controls, or presses Enter while it has the focus, then the Overview page of `web` opens; with Ctrl held, then it opens in a new browser tab (FR-PRJ-028).
- Given the dialog that creates a project, when the administrator searches `ana` and chooses `Ana Silva`, then searches `rui` and chooses `Rui Costa`, then both are shown as owners; when the administrator searches `ana` again, then `Ana Silva` is not in the result; when they enter the `name` `docs` and choose `Create`, then the project `docs` exists with both as `owner`, the dialog closes, and the list is shown again at the same address with `docs` in its place, WHERE the filter and the page hold it (FR-PRJ-029, FR-PRJ-031).
- Given the same dialog with `Ana Silva` and `Rui Costa` chosen, when the administrator removes `Rui Costa` and searches `rui`, then `Rui Costa` is in the result again (FR-PRJ-029).
- Given the same dialog with two owners chosen, when the administrator chooses `Create` with the `name` of another project, or `2web`, then the dialog stays open, shows the refusal and keeps the `name` and both owners; with no owner chosen, then the request is refused under FR-ACC-015; when the administrator chooses Cancel, then no project is created and the list is unchanged (FR-PRJ-029).
- Given the list, when the administrator chooses `Delete` on the row of `web`, then a dialog names `web` and `#1` and states what is deleted; when they choose Cancel, then nothing changes; when they confirm, then `web` leaves the list and the number of records falls by 1 (FR-PRJ-030, FR-PRJ-031).
- Given a platform with no project, when the administrator opens the list, then it shows `No projects yet` and `New project`, and the pagination block states 0 records and 0 pages (FR-PRJ-026).

## Glossary References

[Project](glossary.md#project), [Project database](glossary.md#project-database), [Central database](glossary.md#central-database), [Project list](glossary.md#project-list), [Administration pages](glossary.md#administration-pages), [Project page](glossary.md#project-page), [Item page](glossary.md#item-page), [Remembered project](glossary.md#remembered-project), [Current project](glossary.md#current-project), [Project switcher](glossary.md#project-switcher), [Error page](glossary.md#error-page), [WEBSITE home](glossary.md#website-home), [Overview page](glossary.md#overview-page).
