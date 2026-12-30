---
title: Multiple projects
status: draft
last-reviewed: 2026-12-29
related: [overview.md, actors-and-roles.md, users-and-identity.md, audit-log.md, project-views.md, cli.md, kanban-boards.md]
---

# Multiple projects

## Overview

The platform supports multiple projects. Each project is isolated in its own database; a central database orchestrates the platform.

On the WEBSITE, each user works in one project at a time, their current project. A project switcher, present on every page, moves the user between the projects they can access, and the WEBSITE home opens the Overview page of the current project ([Project list, current project and switcher](#project-list-current-project-and-switcher)). The requirements of that section were decided by the user on 2026-12-03, including the order of the project list and the confirmation of the choices first adopted as recommendations (former OQ-094 and OQ-095); the error page as the only page without the project switcher was decided the same day.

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
- FR-PRJ-012: The WEBSITE SHALL offer a project list page, which shows the user's project list (FR-PRJ-011). IF the user's project list is empty, THEN the project list page SHALL show the message "No projects" in place of the list.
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
- FR-PRJ-020: The target page of FR-PRJ-019 SHALL be shown in its initial state: the filter of the Work Item list and of Kanban boards (FR-VIEW-035), the filters of the Sprint list, of the Release list, of the tag list and of the member list (BR-SPR-004, BR-REL-003, BR-TAG-004, BR-ACC-004), the Sprint and Release filters of the Gantt chart (FR-VIEW-006), paging and other choices made on the page the user leaves SHALL NOT be carried to the chosen project, because they may designate entities of the project the user leaves. WHERE the target page is the board list page, FR-KBN-061 SHALL apply in the chosen project: the WEBSITE shows the board remembered for the chosen project, with the filter remembered for it, which designates entities of the chosen project only. Amended on 2026-12-10 under the user's directive of that date (OQ-122).
- FR-PRJ-021: IF the user may not open the target page of FR-PRJ-019 in the chosen project, because their role in that project does not allow it or the page does not exist there, THEN the WEBSITE SHALL show the Overview page of the chosen project instead, which every user who can consult the project may open (FR-VIEW-020).
- FR-PRJ-022: WHEN the user chooses, in the project switcher, the project of the page they are on, the WEBSITE SHALL leave the user on that page.
- FR-PRJ-023: The remembered project, the current project, the project switcher and the WEBSITE home (FR-PRJ-014 to FR-PRJ-022) SHALL be offered by the WEBSITE only: the CLI SHALL NOT offer them (FR-CLI-006). The project list itself (FR-PRJ-011) is not WEBSITE-only.

## Business Rules

- BR-PRJ-001: Tags, comments, boards, Sprints, Releases and Work Item identifiers are per project ([tags.md](tags.md), [comments.md](comments.md), [kanban-boards.md](kanban-boards.md), [sprints.md](sprints.md), [releases.md](releases.md), [work-items.md](work-items.md)).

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

## Glossary References

[Project](glossary.md#project), [Project database](glossary.md#project-database), [Central database](glossary.md#central-database), [Project list](glossary.md#project-list), [Project page](glossary.md#project-page), [Item page](glossary.md#item-page), [Remembered project](glossary.md#remembered-project), [Current project](glossary.md#current-project), [Project switcher](glossary.md#project-switcher), [Error page](glossary.md#error-page), [WEBSITE home](glossary.md#website-home), [Overview page](glossary.md#overview-page).
