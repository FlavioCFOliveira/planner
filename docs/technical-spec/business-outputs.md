---
title: Business output types
status: draft
last-reviewed: 2026-12-29
related: [layered-architecture.md, domain-model.md, database-schema.md, architecture.md, web-api.md, security.md, open-questions.md, ../functional-spec/project-views.md, ../functional-spec/actors-and-roles.md, ../functional-spec/users-and-identity.md, ../functional-spec/cli-authentication.md, ../functional-spec/kanban-boards.md, ../functional-spec/audit-log.md]
---

# Business output types

## Overview

The output types of `planner-business-contracts` that the WEBSITE renders ([layered-architecture.md](layered-architecture.md#decisions) LA28, LA29). Decisions: the user, 2026-12-01 (**U**).

- Plain data: no trait, no logic, no serialisation, no template code. Fields hold the domain types of [domain-model.md](domain-model.md) or primitives; the crate depends on `planner-domain` only ([layered-architecture.md](layered-architecture.md#dependency-rules)).
- Where an operation returns a domain entity alone (`Tag`), no output type wraps it. The settings of a project are returned as `ProjectSettingsView`, its name and its `desc`, so that no application repeats the name written in the address (P, rmp #301). A board's configuration is returned as `BoardSummary`, which adds the tags ([below](#board-read)).
- Every field cites the requirement or decision it serves. A need that no requirement grounds is an open question ([open-questions.md](open-questions.md)), not a field.
- No output carries the IdP subject (FR-IDN-027): a user appears as `UserRef`.
- A value whose computation needs the clock or a rule (name to display, token expiry, Gantt positions and axis, rights and state flags) is computed by the business layer.

## Common types

```rust
// planner-business-contracts::dto
pub struct ResultPage<T> { pub items: Vec<T>, pub total: u32, pub limit: u16, pub offset: u64,
                           pub order: Option<ListOrder> }
pub struct PageInput     { pub limit: Option<String>, pub offset: Option<String>, pub page: Option<u32>,
                           pub order: Option<String> }
pub struct UserRef          { pub id: UserId, pub display: Option<String> }
pub struct UserSearchResult { pub items: Vec<UserRef>, pub more: bool }
```

| Type | Field | Content | Source |
|------|-------|---------|--------|
| `ResultPage` | `items`, `total` | One page of a list and the number of elements of the whole list under its filter ([web-api.md](web-api.md#pagination) W3). Distinct from `planner_data::Page`, which the application layer cannot name. Every list output, present or future, is a `ResultPage` (U, 2026-12-27), except the board read, the Gantt view model, the planning items of a Sprint or a Release, the blocks of the project overview, the user searches, the filter options, the tag options and the switchers. | FR-PLT-025; [layered-architecture.md](layered-architecture.md#dependency-rules) |
| `ResultPage` | `order` | The order that the request gives, as read; `None` when it gives none. The addresses of the other pages carry it, so the application reads none. For the links drawn again into a list already shown, `IWorkItemService::list_order` reads the text of its address, and no data (P, rmp #302); it also reads the `activity_order` of the Work Item page ([web-api.md](web-api.md#list-pages)). `IWorkItemService::page_limit(Option<&str>) -> Result<Option<u16>, BusinessError>` does the same for a page size: `None` without a text, and the refusal of a list for a text that a list refuses (coordinator, 2026-12-29, rmp #308). | FR-PLT-030; [web-api.md](web-api.md#pagination) |
| | `limit`, `offset` | The values applied, defaults included. The WEBSITE derives from `limit` the number of pages and the current value of the page size control (coordinator, 2026-12-29, rmp #307). | [web-api.md](web-api.md#pagination) W3 |
| `PageInput` | `limit`, `offset`, `order` | The page parameters as text, `None` when absent; parsed and refused by the business layer (`internal/input.rs`, one function `page_request` for every list but the cards of a column, which have `card_page_request`). | FR-PLT-024; LA10 |
| | `page` | The 1-based number of the page that a WEBSITE address states, `None` for page 1 and on the WEB API, which gives `offset`; the applications give one or the other. The business layer computes the offset from it and the limit applied, and adds `offset` when both are given. (coordinator, 2026-12-29, rmp #307) | FR-PLT-030, FR-PLT-040; [web-api.md](web-api.md#list-pages) |
| `UserRef` | `id` | The user `id`. | FR-IDN-025, FR-IDN-026 |
| | `display` | `displayname`, else `name`; `None` when the profile has neither, which means the user has no name: the WEBSITE renders `User #<id>` (LA32), the WEB API and the CLI return the absent value. | FR-IDN-021, FR-IDN-023, FR-IDN-030, FR-IDN-031; [web-api.md](web-api.md#representation) Users |
| `UserSearchResult` | `items`, `more` | The first 20 matches in order (a user without a name ordered as `User #<id>`); `more` when a 21st exists. Serves the project search and the administrator search. | FR-ACC-019, FR-ACC-020, FR-ACC-021; [web-api.md](web-api.md#user-search) |

## Caller and projects

```rust
pub struct PhotoVersion(String);              // read with as_str()
pub struct CallerContext   { pub user: UserRef, pub photo: Option<PhotoVersion>, pub is_admin: bool,
                             pub csrf_token: String }
pub struct ProjectContext  { pub name: ProjectName, pub role: Option<Role>,
                             pub can_write: bool, pub can_manage_settings: bool }
pub struct ReadableProject { pub name: ProjectName, pub role: Option<Role> }
pub struct ProjectListView { pub page: ResultPage<ReadableProject>, pub search: Option<String>,
                             pub empty: Option<EmptyPlanningList> }
pub struct ProjectSwitcher { pub projects: Vec<ReadableProject>, pub current: Option<ProjectName> }
pub struct ProjectMember   { pub user: UserRef, pub email: Option<String>, pub role: Role, pub has_photo: bool }
pub struct MemberListView  { pub page: ResultPage<ProjectMember>, pub role: Option<Role>, pub search: Option<String>,
                             pub owner: u32, pub member: u32, pub viewer: u32, pub all: u32,
                             pub empty: Option<EmptyPlanningList> }
```

| Type | Field | Content | Source |
|------|-------|---------|--------|
| `CallerContext` | `user` | The session user, for the layout header. | FR-IDN-021 |
| | `photo` | The version of the session user's photo, for the header avatar ([architecture.md](architecture.md#user-menu)): a short opaque text, which changes with each upload ([architecture.md](architecture.md#user-photo-storage), Version); `None` without a photo. The key, which names the file, is never exposed. Read from the user row that the session authentication already reads: no further query. (coordinator, 2026-12-29, rmp #309) | FR-IDN-034 |
| | `is_admin` | Shows the administrator navigation and pages. | FR-ACC-007 |
| | (layout header) | Links to `/profile` and `/tokens` for the signed-in user, and to the administration pages when `is_admin` is set ([web-api.md](web-api.md#website-routes)). | FR-IDN-007, FR-AUTH-044, FR-ACC-007; U (2026-12-01) |
| | `csrf_token` | The session's synchronizer token, base64url, for the forms and the `hx-headers:inherited` attribute. Returned by the Authentication unit with the session `Caller`. | [security.md](security.md#csrf) step 2 |
| `ProjectContext` | `name`, `role` | The project of the page, by name, and the caller's role; `None` for an administrator without a role. | FR-ACC-002, FR-ACC-006; [web-api.md](web-api.md#decisions) W6 |
| | `can_write`, `can_manage_settings` | Flags ([below](#rights-and-state-flags)). | LA29 |
| `ReadableProject` | `name`, `role` | A project the caller can read ([security.md](security.md#authorisation)); for an administrator, every project. Paged by `IProjectService::list_projects(caller, PlanningListInput)` as `ProjectListView`, by name ([web-api.md](web-api.md#project-listing)); listed by `ProjectSwitcher`. Both take the readable projects from one business function, which sorts them by name. (U, 2026-12-03) | FR-PRJ-001, FR-ACC-006, FR-PRJ-032 |
| `ProjectListView` | `search`, `empty` | The text applied, trimmed, and why the page is empty, as in the [Sprint list](#sprints-and-releases). `search` looks in the name, letter case ignored; `#<id>` is a text as any other. | FR-PRJ-032, BR-PRJ-003 |
| `ProjectSwitcher` | `projects` | The caller's project list, unpaged, ordered by name: sorted by the business layer as `str`, which Rust orders lexicographically by byte values, that is by code point [S130]; names are ASCII (FR-PRJ-005) and unique (FR-PRJ-006), so this is FR-PRJ-011's order with no tie. Feeds the switcher and the project list page. | FR-PRJ-011, FR-PRJ-012, FR-PRJ-018 |
| | `current` | `remembered` when it parses as a `ProjectName` and names an item of `projects`; otherwise the first item's name; `None` when `projects` is empty. | FR-PRJ-016 |
| | (operation) | `IProjectService::project_switcher(caller, remembered: Option<&str>)`, called once per full WEBSITE page. `remembered`: the page's project on a project page, otherwise the raw [remembered-project cookie](security.md#remembered-project-cookie). Session callers only; a token `Caller` is refused with 403 `FORBIDDEN` (FR-PRJ-023, FR-AUTH-024). Reads what `list_projects` reads: the caller's role rows and the active projects. | FR-PRJ-015…018, FR-PRJ-023; B (coordinator, 2026-12-03) |
| `ProjectMember` | `user`, `role` | Item of the member list, `MemberListView::page` ([Tag and member lists](#tag-and-member-lists)), read by every role (**R**). A deactivated user holds no role row (FR-IDN-012), so is never listed. | FR-ACC-001, FR-ACC-009, FR-ACC-027, FR-IDN-026 |
| | `email` | The member's `users.email`, `None` when absent; the member list is its only read through a token besides `GET /api/v1/me` ([security.md](security.md#authorisation)). Shown to every role, viewers and tokens included (U, 2026-12-09). Also the response of the membership writes, which return `ProjectMember`. | FR-ACC-027 |
| | `has_photo` | `users.photo_key` is set, a fact of the `users` row that the operation reads for the name and the `email`: no further statement. For the WEBSITE; the answer of `/api/v1` does not carry it. | FR-ACC-030, FR-IDN-006 |
| | (operation) | `IAccessService::get_member(caller, project, user: &UserInput)`, for the form that changes the role, WEBSITE only: plain reads in one transaction. It refuses the project, the right to manage the membership and a user who is not a member by the code of `update_member`. | FR-ACC-033 |

## Work Items and comments

```rust
pub struct WorkItemView   { pub item: WorkItem, pub assignee: Option<UserRef> }
pub struct WorkItemDetail { pub item: WorkItem, pub assignee: Option<UserRef>, pub tags: Vec<Tag>,
                            pub blocked_by: Vec<WorkItemId>, pub blocks: Vec<WorkItemId>,
                            pub can_close: bool, pub can_reopen: bool, pub can_block: bool }
pub struct TagApplication { pub detail: WorkItemDetail, pub replaced: Vec<Tag> }
pub struct WorkItemPanelView { pub detail: WorkItemDetail, pub parent: Option<ParentTitle>,
                               pub sprint: Option<SprintOption>, pub release: Option<ReleaseOption>,
                               pub open_blockers: u32, pub children: Option<Progress>,
                               pub assignee_assignable: bool }
pub struct ParentTitle    { pub id: WorkItemId, pub title: Title }
pub struct WorkItemRowView  { pub item: WorkItem, pub assignee: Option<UserRef>, pub assignee_has_photo: bool,
                              pub tags: Vec<Tag>, pub sprint: Option<SprintOption>, pub overdue: bool,
                              pub open_blockers: u32 }
pub struct WorkItemRowsView { pub page: ResultPage<WorkItemRowView>, pub filter: AppliedFilter,
                              pub open: u32, pub closed: u32, pub all: u32, pub empty: Option<EmptyList> }
pub enum   EmptyList        { Project, Open, Filter }
pub struct CommentView    { pub comment: Comment, pub author: UserRef,
                            pub can_edit: bool, pub can_delete: bool }
pub struct WorkItemPageView { pub panel: WorkItemPanelView, pub assignee_has_photo: bool, pub overdue: bool,
                              pub admits_children: bool, pub can_add_child: bool, pub may_block: bool,
                              pub blocked_by: Vec<WorkItemRowView>, pub blocks: Vec<WorkItemRowView>,
                              pub created: Option<AuditEntryView<ProjectAuditEntity>>,
                              pub updated: Option<AuditEntryView<ProjectAuditEntity>> }
pub struct WorkItemActivityView { pub page: ResultPage<ActivityItem>, pub comments: u32, pub changes: u32,
                                  pub all: u32, pub names: ActivityNames }
pub enum   ActivityItem   { Comment(CommentView), Change(AuditEntryView<ProjectAuditEntity>) }
pub struct ActivityNames  { pub users: Vec<UserRef>, pub with_photo: Vec<UserId>, pub tags: Vec<Tag>,
                            pub sprints: Vec<SprintOption>, pub releases: Vec<ReleaseOption>,
                            pub work_items: Vec<ParentTitle>, pub boards: Vec<BoardRef>,
                            pub columns: Vec<ColumnName> }
pub struct ColumnName     { pub id: BoardColumnId, pub kind: BoardColumnKind, pub tag: Option<Tag> }
```

| Output | Content | Source |
|--------|---------|--------|
| Work Item list | `ResultPage<WorkItemView>` inside `WorkItemListView` ([Work Item filter](#work-item-filter)); `WorkItem::parent` is a `ParentRef` (id and kind). Children are the list filtered by `parent`. Read by `/api/v1`; the WEBSITE reads `WorkItemRowsView`, on the list page and for the children of the Work Item page. (P, rmp #223; supersedes the inputs of rmp #206 and #217) | FR-VIEW-002, FR-VIEW-035…046, FR-WI-015; DM7; [web-api.md](web-api.md#resource-map) |
| `WorkItemView` | The Work Item and its assignee as `UserRef`, `None` without one. Item of the list; result of `create_work_item`, input `NewWorkItemInput`, with `assignee: Option<UserInput>` (FR-WI-038) and `tags: Vec<String>`, ids or written forms (FR-WI-039, repeats applied once; P, rmp #223). `WorkItemPatch` has `assignee: Option<Option<UserInput>>` (omitted unchanged, `None` unassigns) and `starteddt_stored`, the value that `starteddt` was edited from ([web-api.md](web-api.md#website-routes), Start date-time). The `UserRef` of each distinct assignee is read once per response, by primary key, with a plain read; users are never deleted (FR-IDN-011), so the read always finds the row, whatever the user's role or state (FR-WI-033, FR-WI-037). (P, rmp #217) | FR-WI-027, FR-WI-037, FR-VIEW-002 |
| `WorkItemDetail::item` | The Work Item. | FR-WI-002 |
| `TagApplication` | Of `apply_tag`: `detail`, the Work Item read in the transaction after its writes, and `replaced`, the tags that it removed because they have the `name` of the one applied, ascending by id. The operation itself knows them, so no comparison with an earlier read is needed (P, rmp #291). | FR-TAG-016, FR-CLI-024 |
| `assignee` | As `WorkItemView::assignee`; also in the card move result. (P, rmp #217) | FR-WI-037 |
| `tags` | Every tag applied to it. | FR-TAG-005 |
| `blocked_by`, `blocks` | The Issues that block it; the Work Items it blocks (only when it is an Issue). | FR-WI-009, FR-WI-017 |
| `can_close`, `can_reopen`, `can_block` | Flags ([below](#rights-and-state-flags)); the Blocks form appears only with `can_block`. | LA29 |
| `WorkItemPanelView` | The Work Item as the drawer of the boards and of the Work Item list shows it: `IWorkItemService::work_item_panel(caller, project, id)`, level **R**, WEBSITE only. Plain reads, no new repository method. (P, rmp #278) | FR-KBN-073…075 |
| `WorkItemPanelView::detail` | As `get_work_item` returns it. | FR-KBN-073 |
| `parent`, `sprint`, `release` | The `title` or `name` with the `id`; `None` without one, or when it was deleted between two of the reads. | FR-KBN-074 |
| `open_blockers` | The number of open Issues that block it, as on its card; 0 without one. | FR-KBN-074, FR-WI-009 |
| `children` | The [`Progress`](#progress) of its children, `None` without children. A card has `(closed, total)`: it shows no percentage. | FR-KBN-073, FR-KBN-040 |
| `assignee_assignable` | The assignee may still be assigned; `false` without one. The option `(not assignable)` comes from it. Two more plain reads for a Work Item with an assignee, the role and the user. (P, rmp #295) | FR-WI-030, FR-WI-033, FR-WI-034 |
| `WorkItemRowView` | One row of the Work Item list of the WEBSITE: only what the row shows. `assignee`, `assignee_has_photo`, `tags`, `sprint`, `overdue` and `open_blockers` as in `BoardCardView` ([Board read](#board-read)), read by the same code, `planner-business` `internal/rows.rs`. (P, rmp #282) | FR-VIEW-056 |
| `WorkItemRowsView` | `page`: the rows under the filter, in the order asked; `filter`: the applied filter; `open`, `closed`: the Work Items in each state under the filter without its `state` token, whatever state is applied; `all`: both together; `empty`: why the page has no row, `None` when it has rows: `Project` for a project without Work Items, without a filter or under `state` `=` `open` alone; `Open` when every Work Item is closed and the filter is that token alone; `Filter` otherwise. Reads: [below](#work-item-rows). (P, rmp #282; `all`, `empty`: P, rmp #300) | FR-VIEW-052, FR-VIEW-055, FR-VIEW-062 |
| Comment list | `CommentListView { wiid, page: ResultPage<CommentView> }` of one Work Item. `delete_comment` returns the `WorkItemId` that the comment was on. So the WEBSITE needs no read before either (LA35). (P, rmp #302) | FR-CMT-002, FR-CMT-007 |
| `CommentView::author` | The author as `UserRef`. | FR-CMT-011, FR-CMT-013, FR-IDN-026 |
| `can_edit`, `can_delete` | Flags ([below](#rights-and-state-flags)). | LA29 |

### Work Item rows

`IWorkItemService`, level **R**, WEBSITE only; `/api/v1` and the CLI do not use them (FR-VIEW-064). (P, rmp #282)

| Operation | Returns | Refusals |
|-----------|---------|----------|
| `list_work_item_rows(caller, project, &WorkItemListInput)` | `WorkItemRowsView`, mode `Request`, view `List` | those of `list_work_items`, in the same order |
| `work_item_row(caller, project, id)` | `WorkItemRowView` of one Work Item, whatever the filter of the list | those of `get_work_item` |

| Aspect | Rule |
|--------|------|
| Transaction | Each operation runs the permission check and every read in one transaction, on one connection, with plain reads, so the page, its `total` and the two counts come from one snapshot. |
| Counts | `page.total` gives the count of the state applied, or, without a `state` token, of both. One `count_view`, under the same filter with the other state (`open` without a `state` token), gives the missing count. |
| Statements of a list | 8 to 10 for a page with rows: permission check 3 (project, user, role), page 1 or 2, other count 1 or 2, Sprints of the project 1, tags 1, open blockers 1. The second statement of the page and of the count is the `COUNT(*)` that R1 omits when the items prove the total ([layered-architecture.md](layered-architecture.md#capability-traits)). To these add one read of `users` for the distinct assignees of the page, when it has any, and the reads that resolve the filter. Independent of the number of rows. A page without rows skips the last three. Counted by reading the code, not measured. |

### Bulk edit

```rust
pub struct BulkEditInput   { pub wiids: Vec<String>, pub state: Option<String>, pub assignee: Option<Option<UserInput>>,
                             pub add_tags: Vec<String>, pub remove_tags: Vec<String>, pub sprint: Option<Option<String>>,
                             pub release: Option<Option<String>>, pub parent: Option<Option<String>> }
pub struct BulkAssignmentInput { pub wiids: Option<Vec<String>> }
pub struct BulkEditResult  { pub changed: Vec<BulkEditChange>, pub unchanged: Vec<WorkItemId>,
                             pub refused: Vec<BulkEditRefusal>, pub failure: Option<BulkEditFailure> }
pub struct BulkEditChange  { pub id: WorkItemId, pub replaced: Vec<Tag> }
pub enum   BulkOutcome     { All, Some, None }
pub struct BulkEditItem    { pub wiid: u32, pub title: Option<Title> }
pub struct BulkEditRefusal { pub item: BulkEditItem, pub error: BusinessError }
pub struct BulkEditFailure { pub error: BusinessError, pub at: BulkEditItem, pub not_reached: Vec<BulkEditItem> }
pub struct BulkEditOptions { pub sprints: Vec<SprintOption>, pub releases: Vec<ReleaseOption> }
pub struct BulkEditFields  { pub sprint: bool, pub release: bool, pub parent: BulkEditParents }
pub enum   BulkEditParents { Kinds(Vec<WorkItemKind>), Never, NoneInCommon }
pub enum   LinkRole        { BlockedBy, Blocks }
pub struct WorkItemCandidates { pub items: Vec<WorkItem>, pub more: bool }
```

`IWorkItemService::bulk_update_work_items(caller, project, &BulkEditInput)`, level **W** (FR-VIEW-098…102), serves the WEBSITE and the WEB API (FR-VIEW-104). `ISprintService::assign`, `unassign` and `IReleaseService::assign`, `unassign` (the target id and `BulkAssignmentInput`) are short forms of it, with the same result (FR-SPR-025…029, FR-REL-022…026; P, rmp #298). In the input, `None`, an empty list and an empty text change nothing, and `Some(None)` clears; a tag is an id or a written form. Each Work Item named is in exactly one of `changed`, `unchanged`, `refused`, `failure.at` and `failure.not_reached`, each in request order. `accepted()` counts the first two; `outcome()` is `All` without a refusal or a failure, else `Some` or `None` by whether one was accepted. `BulkEditChange::replaced` holds the tags removed because they have the `name` of one added (FR-TAG-016). `title` is `None` for one that did not exist when the operation began. `BulkEditRefusal::error` is the refusal of the same change on that Work Item alone. The transactions: [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations), Bulk edit. (P, rmp #288)

| Refusal of the whole operation | Error |
|--------------------------------|-------|
| More than 100 Work Items; none; a repeated one | `VALIDATION_FAILED`, field `wiids`: `LIMIT_EXCEEDED` with `limit` 100 (FR-VIEW-098); `REQUIRED`; `REPEATED` (FR-VIEW-102) |
| No change; a `state` other than `open` and `closed` | `VALIDATION_FAILED`, field `changes`, `REQUIRED`; field `state`, `MALFORMED` |
| The caller may not write; an assignee who cannot be assigned | As the edit of one Work Item |
| Two tags of one `name` among those in `add_tags` and not in `remove_tags` | `TAG_NAME_CONFLICT`, requirement FR-TAG-017, with the extension `ConflictingTags`, their written forms. The same error refuses one Work Item when a tag is renamed during the operation ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#one-tag-of-each-name); P, rmp #291) |
| A tag, Sprint, Release or parent that does not exist | With the extension `MissingReference { field, given }`: a tag, `NOT_FOUND`, FR-TAG-021, `field` `add_tags` or `remove_tags`, `given` every one of that field, the problem member `missing_tags`; the others, `REFERENCE_NOT_FOUND`, FR-VIEW-102, `field` `sprint`, `release` or `parent`, the member `missing_reference` |
| The Sprint or Release of a bulk assignment does not exist | `NOT_FOUND` |

`IViewService::bulk_edit_options(caller, project)`, level **R**: the Sprints that are not `closed` and the Releases that are not released, unpaged (FR-VIEW-095).

What the panel and the searches ask, of `IWorkItemService`, level **W**, WEBSITE only (P, rmp #295):

| Operation | Returns |
|-----------|---------|
| `bulk_edit_fields(caller, project, kinds)` | `BulkEditFields`: which of Sprint, Release and Parent the bulk edit admits for Work Items of all of `kinds` (texts), by the rules that refuse the change; `Never`: one of the kinds never has a parent (FR-VIEW-096) |
| `parent_candidates(caller, project, kinds, q)` | `WorkItemCandidates`: open Work Items that may be the parent of every kind (FR-VIEW-095) |
| `link_candidates(caller, project, id, role, q)` | `WorkItemCandidates` for a blocking link, without the Work Item itself and those already linked in that direction (FR-VIEW-078); `Blocks` on a kind that cannot block is `WI_BLOCKER_NOT_ISSUE` |

`WorkItemCandidates` holds at most 20, in ascending id, and `more`; `None` without a text. Each is one page of `list_view`.

### Work Item page and activity

`IWorkItemService`, level **R**, WEBSITE only; `/api/v1` and the CLI do not use them. The children of the page are `list_work_item_rows` with the filter `parent=<id>`. (P, rmp #284 to #287)

| Operation | Returns | Refusals |
|-----------|---------|----------|
| `work_item_page(caller, project, id)` | `WorkItemPageView` | those of `get_work_item` |
| `work_item_activity(caller, project, id, &ActivityInput { show: ActivityShow, page: PageInput })` | `WorkItemActivityView`; `show` is `All` (default), `Comments` or `History` | those of the page parameters, then those of `get_work_item` |

| Output | Content | Source |
|--------|---------|--------|
| `WorkItemPageView::panel` | As `work_item_panel` returns it. | FR-WI-002 |
| `assignee_has_photo`, `overdue` | Those of the Work Item's `WorkItemRowView`, by the same code. | FR-IDN-006, FR-PLT-005 |
| `admits_children`, `may_block` | What its kind admits, whatever the caller's rights: children (BR-WI-014); to block others, for an Issue. Each decides whether its section is shown. (P, rmp #295) | FR-VIEW-076, FR-VIEW-077 |
| `can_add_child` | Flag ([below](#rights-and-state-flags)). | LA29 |
| `blocked_by`, `blocks` | The row of each Work Item at the other end of a link, open or closed, in ascending id. | FR-WI-009, FR-WI-017 |
| `created`, `updated` | The `create` entry of the Work Item and its newest `workitem` entry, each with its actor; equal when nothing changed since the creation, `None` when the audit log has none. A comment is not a change of the Work Item. | FR-AUD-002, FR-IDN-026 |
| `WorkItemActivityView::page` | The comments of the Work Item and the audit entries with entity `workitem` and its id; `total` counts what `show` selects. `comments`, `changes` and `all`, both together, count whatever `show` (P, rmp #300). The entries of its comments are not listed: the comment itself is. A `CommentView` is that of the comment list, flags included. | FR-CMT-002, FR-AUD-010 |
| `comments`, `changes` | The number of each, whatever `show` and the page. | FR-CMT-002, FR-AUD-010 |
| `names` | What the entries of the page refer to, before and after each change, and still exists: actors, comment authors and assignees (`users`; `with_photo`, those with a photo); `tags`; `sprints`; `releases`; `work_items`, from `parent`, `blocked_by` and `blocks`; `boards` and `columns`, from `board_column`. Each list in ascending id, without repetition. An id an entry names and no list has no longer exists, and is shown as `#<id>`. | FR-AUD-018, FR-AUD-021 |
| `ColumnName` | A column's kind and, for a tag column, its tag. | FR-KBN-002, FR-KBN-003 |

| Aspect | Rule |
|--------|------|
| Order | Ascending (`createddt` truncated to the second, entry before comment, id), reversed as a whole for `desc`. The dates are compared by the second because `comments.createddt` has whole seconds and `audit_log.createddt` milliseconds ([database-schema.md](database-schema.md), D30): otherwise a comment would precede an entry written before it in the same second. |
| Transaction | `work_item_activity` runs the permission check and every read in one transaction, with plain reads. `work_item_page` runs `work_item_panel`, whose check decides, then its other reads in one transaction; a Work Item deleted between the two is absent from the links. |
| Statements of an activity page | Permission check 3, existence 1, page of keys 1, counts 1, then one keyed read of the entries and one of the comments when the page has any ([layered-architecture.md](layered-architecture.md#work-item-activity)). Names: one read of `users` for the distinct users; one keyed read of `work_items`; one list each of `sprints`, `releases`, `tags`, and the boards with their columns, only when the page refers to them. Counted by reading the code, not measured. |

## Sprints and Releases

```rust
pub struct SprintView  { pub sprint: Sprint, pub can_edit: bool, pub can_activate: bool,
                         pub can_close: bool, pub can_delete: bool }
pub struct ReleaseView { pub release: Release, pub can_edit: bool, pub can_release: bool,
                         pub can_delete: bool }
pub struct SprintListView  { pub page: ResultPage<SprintView>, pub state: Option<SprintState>, pub search: Option<String>,
                             pub planned: u32, pub active: u32, pub closed: u32, pub all: u32,
                             pub empty: Option<EmptyPlanningList> }
pub struct ReleaseListView { pub page: ResultPage<ReleaseView>, pub state: Option<ReleaseState>, pub search: Option<String>,
                             pub unreleased: u32, pub released: u32, pub all: u32,
                             pub empty: Option<EmptyPlanningList> }
pub enum   EmptyPlanningList { Project, Filter }
```

Flags: [below](#rights-and-state-flags).

Lists: `ISprintService::list_sprints(caller, project, PlanningListInput { filter: FilterInput, page })` gives `SprintListView`, and `IReleaseService::list_releases`, with the same input, `ReleaseListView`; level **R**; one operation each for `/api/v1`, which returns `page` only, and the WEBSITE.

| Aspect | Rule | Source |
|--------|------|--------|
| Filter | `state`, one literal of `SprintState` or `ReleaseState`, and `search`, combined with AND. Read by `internal/filter.rs` with the keys, the steps and the codes of the [Work Item filter](#work-item-filter), `state` being the only field and `=` its only operator; `search` over `name` by the rules of FR-VIEW-041. | FR-SPR-038, BR-SPR-004, FR-REL-031, BR-REL-003 |
| `state`, `search` | The filter as applied: `search` trimmed, `None` when empty. | BR-SPR-004, BR-REL-003 |
| Counts | Under the filter without its `state`, whatever state is applied; `all` is their sum. | FR-SPR-038, FR-REL-031 |
| `empty` | `None` when the page has items; `Project` when no filter is given and the project has none; `Filter` for any other empty page, one beyond the end included. | FR-SPR-038, FR-REL-031 |
| Statements | One transaction: the permission check, the page, its total unless the page gives it, and one count grouped by state. Their number does not depend on the list. | R1 |
| Refusals | In this order: the page parameters; the project and the role; then the first failing step of the filter, with every entry of that step: `UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `MALFORMED` with the `value` refused, `SINGLE_VALUE`. Each entry cites FR-SPR-039 or FR-REL-031; the `detail` of a `MALFORMED` state gives the values accepted. The same value given twice counts once, as in the Work Item filter. | FR-SPR-039, FR-REL-031 |

Bulk assignment: [Bulk edit](#bulk-edit).

```rust
pub struct FilterOptions { pub sprints: Vec<SprintOption>, pub releases: Vec<ReleaseOption>,
                           pub assignees: Vec<UserRef> }
pub struct AssigneeOptions { pub members: Vec<UserRef> }
pub struct CreationOptions { pub project: ProjectName, pub parent: Option<WorkItemId>, pub kinds: Vec<WorkItemKind>,
                             pub sprints: Vec<SprintOption>, pub releases: Vec<ReleaseOption>,
                             pub assignees: Vec<UserRef> }
pub struct TagOptions    { pub tags: Vec<Tag> }
pub struct SprintOption  { pub id: SprintId, pub name: Name200 }
pub struct ReleaseOption { pub id: ReleaseId, pub name: Name200 }
```

`FilterOptions` holds every Sprint and every Release of the project, unpaged, for the Sprint and Release filters of the Gantt chart, the `sprint` and `release` suggestions of the filter bar ([Work Item filter](#work-item-filter)) and the Sprint and Release selects of the board drawer and of the Work Item page (FR-VIEW-006, FR-VIEW-047, FR-WI-018, FR-WI-019, FR-KBN-076, FR-VIEW-073). (U, 2026-12-01; filter bar: P, rmp #223)

`FilterOptions::assignees` holds every user who is the `assignee` of at least one Work Item of the project, whatever their current role or state, former members included (FR-VIEW-040, FR-WI-033), for the `assignee` suggestions of the filter bar (U, 2026-12-09): `IWorkItemRepository::list_assignees` ([layered-architecture.md](layered-architecture.md#repository-catalogue)), then the `UserRef` of each. `AssigneeOptions::members` holds the project's members whose role is `owner` or `member`, the users FR-WI-030 lets be assigned, for the bulk edit, the board drawer and the Work Item page ([web-api.md](web-api.md#website-routes), Assignee controls): every `project_roles` row of the project (`list_all`, [layered-architecture.md](layered-architecture.md#capability-traits) R8), kept when `owner` or `member`. Both are ordered by name to display compared after `str::to_lowercase` [S158], a user without one as `User #<id>`, ties by user `id`. `IViewService::assignee_options(caller, project)`, level **R**. (P, rmp #217)

`CreationOptions`, of `IViewService::creation_options(caller, project, parent)`, level **W**, is all that the create dialog reads: `kinds`, those that `parent` (text) admits, or every kind without one; the Sprints and Releases as `FilterOptions`; `assignees` as `AssigneeOptions::members`. Refusals: a `parent` that is no number (`VALIDATION_FAILED`), that does not exist (`NOT_FOUND`), whose kind admits no child (`WI_PARENT_NOT_ALLOWED`, with every kind that admits one, FR-WI-016). (P, rmp #295; FR-VIEW-063, FR-VIEW-076)

`TagOptions` holds every tag of the project, unpaged, for the tag list of the board drawer and of the Work Item page, the tag lists of the bulk edit, and the `tag` suggestions of the filter bar (FR-TAG-005, FR-KBN-076, FR-VIEW-047, FR-VIEW-095). The board forms take `BoardTagOptions` ([Board read](#board-read)). The tag and board list pages are paged (`TagListView::page`, `BoardListView::page`). (U, 2026-12-01)

`IViewService::search_tags(caller, project, q: Option<&str>)`, level **R**, WEBSITE only, gives as `TagOptions` the tags whose written form contains `q`, for the search of those tag lists: all of them, in the order of `TagOptions`, every tag when `q` is absent or only spaces. It compares with the same code as the `tag` suggestions of `filter_suggestions` ([Work Item filter](#work-item-filter)): letter case and the spaces around `q` do not count. (P, rmp #300; FR-KBN-076, FR-VIEW-073, FR-VIEW-095)

### Tag and member lists

`ITagService::list_tags(caller, project, PlanningListInput)` gives `TagListView`, and `IAccessService::list_members`, with the same input, `MemberListView` ([Caller and projects](#caller-and-projects)); level **R**; one operation each for `/api/v1`, which returns `page` only, and the WEBSITE. They follow the table of [Sprints and Releases](#sprints-and-releases), read by the same code, with these differences:

```rust
pub struct TagListView { pub page: ResultPage<Tag>, pub tag_type: Option<TagType>, pub search: Option<String>,
                         pub simple: u32, pub scoped: u32, pub all: u32,
                         pub empty: Option<EmptyPlanningList> }
```

| Aspect | Tags | Members | Source |
|--------|------|---------|--------|
| Field | `type`, one literal of `TagType` | `role`, one literal of `Role` | BR-TAG-004, BR-ACC-004 |
| `search` | Over the written form, by the rules of FR-VIEW-041 | Over the name to display or the `email`, letter case and accents ignored; `#<digits>` is a user `id`. `User #<id>`, shown for a user without a name, is not searched. | BR-TAG-004, BR-ACC-004 |
| Order | `name`, then `value` | The name to display, letter case and accents ignored, `User #<id>` without one; then the user `id` | FR-TAG-022, FR-ACC-028 |
| Counts | `simple`, `scoped`, under the filter without its `type` | `owner`, `member`, `viewer`, under the filter without its `role` | FR-TAG-022, FR-ACC-028 |
| Statements | As the Sprint list | As the Sprint list, and one read of the `users` of the page | R1 |
| Refusals cite | FR-TAG-022 | FR-ACC-028 | |

## Board read

```rust
pub struct BoardView       { pub id: BoardId, pub name: Name200,
                             pub columns: Vec<BoardColumnView>, pub can_move: bool,
                             pub filter: AppliedFilter, pub switcher: BoardSwitcher }
pub struct BoardColumnView { pub id: BoardColumnId, pub kind: BoardColumnKind, pub tag: Option<Tag>,
                             pub count: u32, pub wip_limit: Option<WipLimit>, pub wip_exceeded: bool,
                             pub can_create: bool, pub can_configure: bool,
                             pub cards: ResultPage<BoardCardView> }
pub struct ColumnCardsView { pub page: ResultPage<BoardCardView>, pub filter: AppliedFilter, pub can_move: bool }
pub struct CardPlacesView  { pub columns: Vec<CardColumnView>, pub card: Option<BoardCardView>,
                             pub filter: AppliedFilter, pub can_move: bool }
pub struct CardColumnView  { pub id: BoardColumnId, pub kind: BoardColumnKind, pub count: u32,
                             pub wip_limit: Option<WipLimit>, pub wip_exceeded: bool,
                             pub place: Option<CardPlace> }
pub struct CardPlace       { pub after: Option<WorkItemId> }
pub struct BoardCardView   { pub item: WorkItem, pub assignee: Option<UserRef>, pub assignee_has_photo: bool,
                             pub tags: Vec<Tag>, pub sprint: Option<SprintOption>,
                             pub release: Option<ReleaseOption>, pub overdue: bool,
                             pub open_blockers: u32, pub children: Option<(u32, u32)> }  // (closed, total)
pub struct BoardSwitcher   { pub boards: Vec<BoardRef>, pub more: bool, pub recent: Vec<BoardRef> }
pub struct BoardRef        { pub id: BoardId, pub name: Name200 }
pub struct RememberedBoard { pub board: BoardId, pub filter: AppliedFilter }
```

| Field | Content | Source |
|-------|---------|--------|
| `id`, `name` | The board. | FR-KBN-001, FR-KBN-022 |
| `columns` | In board order: `open`, the tag columns by position, `closed`. | FR-KBN-002, FR-KBN-023 |
| `BoardColumnView::tag` | The tag that defines a tag column; `None` for `open` and `closed`. | FR-KBN-003 |
| `cards` | The column's first page in card order, under the filter; `total` = `count`. A following page is the `ColumnCardsView` of `IBoardService::column_cards`: the page, the applied filter and the right to move cards, so the WEBSITE resolves no filter a second time (P, rmp #295). Input `BoardReadInput { filter: FilterInput, recent: Vec<u16> }` and `CardPageInput { filter: FilterInput, limit, offset }` (text, as `PageInput`; read by `card_page_request` of `internal/input.rs`; without `limit`, `DEFAULT_CARD_LIMIT`, 50 cards, as in the board read: FR-PLT-033), mode `Request`, view `Board` ([Work Item filter](#work-item-filter)). (P, rmp #223) | FR-KBN-004…006, FR-KBN-015, FR-KBN-034; [web-api.md](web-api.md#board-column-pages) |
| `filter` | The applied filter, for the filter bar and every URL of the page. | FR-KBN-034, FR-VIEW-047, FR-VIEW-048 |
| `BoardColumnView::count` | The column's cards under the filter, every page counted: `IBoardCardRepository::count_by_column` for all the board's columns in one statement; for one following card page, for that column. With a filter, the count of `closed` is that of the closed Work Items that satisfy it (FR-KBN-006), by `IWorkItemRepository::count_view`, and its cards are not read (P, rmp #304). | FR-KBN-035 |
| `wip_limit`, `wip_exceeded` | The tag column's limit, `None` for none and for `open` and `closed`; `count` > limit, `false` without one. | FR-KBN-036, FR-KBN-037 |
| `BoardCardView::sprint`, `release` | Name and id of the Work Item's Sprint and Release, from the project's Sprints and Releases read once per request. | FR-KBN-040 |
| `assignee_has_photo` | `users.photo_key` is set, read with the assignee's `UserRef`; the WEBSITE then shows `/users/{id}/photo`, else a placeholder. | FR-KBN-040, FR-IDN-006 |
| `overdue` | `planend` < the current UTC date (FR-PLT-005) and the Work Item open; computed with the clock, so by the business layer. | FR-KBN-040 |
| `open_blockers` | The open Issues blocking the Work Item (`IBlockingRepository::open_blocker_counts`); 0 shows no indicator. | FR-KBN-040, FR-WI-009 |
| `children` | `(closed, total)` of the Work Item's children (`IWorkItemRepository::child_progress`), `None` without children. Direct children only. | FR-KBN-040 |
| `switcher` | `IBoardService::board_switcher(caller, project, recent, q)`: every board of the project (`IBoardRepository` scan of id and name), ordered by `name` after `str::to_lowercase` [S158], ties by id; `boards` the first 200 (of those whose lowered name contains the lowered `q`, trimmed of `White_Space`; empty is no search, FR-PLT-006), `more` when others match. `recent`: the given ids that still name a board of the project, in the given order, at most 4 (`dto::RECENT_BOARDS`), empty with a search and unless the project has more than 10 boards. The one rule of the search: the WEBSITE always passes the boards of the cookie and the text as typed, and `planner.js` searches nothing (P, rmp #300). The WEBSITE marks the current board. | FR-KBN-053, FR-KBN-054, FR-KBN-058 |
| (remembered board) | `IBoardService::remembered_board(caller, project, board: u16, filter: FilterInput) -> Option<RememberedBoard>`: `None` when the board is not a board of the project; otherwise the filter resolved in mode `Remembered`, view `Board`. The caller is permitted by the read check; the result selects only among what that check allows (BR-KBN-007). Envelope: [security.md](security.md#remembered-board-cookie). | FR-KBN-061, FR-KBN-063 |
| `set_wip_limit` | `IBoardService::set_wip_limit(caller, project, board, column, &ColumnPatch)` → `BoardSummary`; level **W**, role `owner`. `wip_limit`: the JSON number as text, the JSON text or the WEBSITE form field, as received; `null` or an empty text clears. The business layer parses it (whole number, 1–65,535, [web-api.md](web-api.md#board-column-pages)), applies `Board::set_wip_limit`, writes the column and the `modify` `board` entry. | FR-KBN-036, FR-KBN-039 |
| (reorder to an end) | `IBoardService::reorder_column` input gains `place: Option<String>` with one `wiid`; validated by the unit ([web-api.md](web-api.md#board-column-pages)). It returns the card moved, `None` for the order of several cards. | FR-KBN-043 |
| `BoardCardView::tags` | Every tag of the Work Item, including those of other columns. | FR-KBN-005, FR-KBN-019 |
| `BoardCardView::assignee` | As `WorkItemView::assignee`; the users of the distinct assignees of the whole board read, or card page, are read once each, on the read's connection, after the card page statements. (P, rmp #217) | FR-KBN-040 |
| (card page read) | Set-based, never per card: each card page (the first page of every column of the board read, and each following page) is read with one statement returning the page's cards in card order with the Work Item columns of each (`board_cards` joined with `work_items`, under the filter's `WorkItemQuery`), one statement returning the tags of all the page's Work Items (`work_item_tags` joined with `tags`, `work_item_id IN (…)`), one for their open blocker counts and one for their child progress; the business layer groups them by Work Item in the page's order. A page therefore costs four statements whatever its length, plus one read of `users` for the distinct assignees not already read for the request, when there are any (P, rmp #217, #304); a request adds one statement for the column counts (one column for a following card page), one each for the project's Sprints and Releases, and the reads that resolve its filter (P, rmp #223). Every statement of one board read, or of one card page request, runs on one pool connection acquired once for the request, not one acquisition per statement. Plain reads after the read permission check, as today; the output is unchanged. Origin: the N+1 found by the indicative performance run (`be7fedd`, [../benchmarks/performance.md](../benchmarks/performance.md), Observed bottlenecks 1; rmp #127, fix #207). (P, rmp #206) | NFR-PERF-003, NFR-PERF-004; DA5 |
| Move and reorder targets | The board `id` and the column `id`s; the template builds the move and order URLs of the [WEBSITE route map](web-api.md#website-routes) from them. | UC-KBN-001, FR-KBN-015; W7 |
| (places of a card) | `IBoardService::card_places(caller, project, id, wiid, filter)` → `CardPlacesView`: every column of the board, in board order, with its count and WIP state under the filter; `place` is `None` in a column that does not show the card, and `after` is the `wiid` of the card right before it under the filter, `None` for the first; `card` is `None` when no column shows it. Level **R**, one transaction, one connection; the number of statements does not depend on the number of cards. `NOT_FOUND` for a Work Item that is not in the project. Only the WEBSITE reads it, after a move or a reorder to an end, so a move through `/api/v1` costs what it did. (P, rmp #295) | FR-KBN-004…006, FR-KBN-019, FR-KBN-034, FR-KBN-035, FR-KBN-037, BR-KBN-003; NFR-PERF-004 |
| (move result) | `IBoardService::move_card` returns the moved card's `WorkItemDetail` ([above](#work-items-and-comments)), read in the move's transaction after its writes; `/api/v1` returns it (W12); the WEBSITE discards it and answers with `card_places` ([web-api.md](web-api.md#website-routes)). `KBN_SOURCE_AMBIGUOUS` carries the columns holding the card as `Vec<BoardColumnSummary>` in board order, mapped to the problem member `columns`. (P, rmp #206) | FR-KBN-028…030 |

```rust
pub struct BoardSummary       { pub id: BoardId, pub name: Name200, pub columns: Vec<BoardColumnSummary> }
pub struct BoardListView      { pub page: ResultPage<BoardSummary>, pub search: Option<String>,
                                pub empty: Option<EmptyPlanningList> }
pub struct BoardColumnSummary { pub id: BoardColumnId, pub kind: BoardColumnKind, pub tag: Option<Tag>,
                                pub wip_limit: Option<WipLimit>, pub wip_exceeded: bool }
pub struct BoardBase          { pub name: Option<String>, pub tags: Option<Vec<String>> }
pub struct BoardConfiguration { pub board: BoardSummary, pub tags: BoardTagOptions }
pub struct BoardTagOptions    { pub tags: Vec<BoardTagOption>, pub any_offered: bool }
pub struct BoardTagOption     { pub tag: Tag, pub offered: bool }
```

`IBoardService::list_boards(caller, project, PlanningListInput)`, level **R**, gives `BoardListView`: the boards by name, letter case ignored, ties by `id`, as the switcher; `search` over the name, or `#<id>`, and `empty` as in the [Sprint list](#sprints-and-releases) (FR-KBN-085, BR-KBN-008). The tags of the page's columns come from one read of the project's tags, whatever the number of boards.

`BoardSummary` replaces the domain `Board` as the output of the board list (`BoardListView::page`), of board creation and of board configuration, the changes of one column included: columns in board order, each tag column with its `Tag`, `open` and `closed` with `None` (FR-KBN-027, W13). `wip_limit` and `wip_exceeded` are those of the board read, the count unfiltered, read for the tag columns with a limit only (`count_by_column` without a query; FR-KBN-037, W22; P, rmp #223). The business layer reads the tags of a page's tag columns by id, with plain reads after the read permission check. The WEBSITE board list page renders the names, as before. (P, rmp #206) `IBoardService::creation_column(caller, project, id, column_id)`, level **W**, returns the `CreationColumn { column: BoardColumnSummary, kinds: Vec<WorkItemKind> }` of a column that takes new Work Items, for its create form, `kinds` being every kind, since the Work Item gets no parent (P, rmp #300); `closed`, or a column not on the board, is `NOT_FOUND` (FR-KBN-042). (P, rmp #295)

`BoardSummary::base()` and `BoardView::base()` give the `BoardBase` of the board: its name and the ids of the tags of its tag columns, in order. The WEB API writes it as `base`; `BoardPatch::base` takes it back, and is required with `name` or `tags` (FR-KBN-083; [web-api.md](web-api.md#board-column-writes); P, rmp #299).

`BoardTagOptions` holds every tag of the project, unpaged, in the order of `TagOptions`; `offered` is false for a tag that defines a column of the board (FR-KBN-020, FR-KBN-066), and `any_offered` says whether one is left. `IBoardService::board_configuration(caller, project, id)` returns it with the board, for the configuration form and `Create list`; `new_board_tags(caller, project)` returns it for a new board, every tag offered. Both: level **W**, role `owner`. (P, rmp #295)

| Field | Content | Source |
|-------|---------|--------|
| `can_create`, `can_configure` | Flags ([below](#rights-and-state-flags)). | LA29 |
| `can_move` | Flag ([below](#rights-and-state-flags)). | LA29 |

## Work Item filter

The business side of [web-api.md](web-api.md#work-item-filter) (W21). FR-VIEW-035…046, FR-KBN-034, FR-KBN-063. (P, rmp #223)

```rust
// planner-business-contracts::dto: input, primitives only (LA10)
pub struct FilterInput   { pub pairs: Vec<(String, String)> }   // decoded key and value, in request order
pub enum FilterMode      { Request, Remembered }                // refuse, or drop invalid tokens (FR-KBN-063)
pub enum FilterView      { List, Board }                        // `state` only on List (FR-VIEW-042)
// output
pub struct AppliedFilter { pub tokens: Vec<AppliedToken>, pub search: Option<String> }
pub struct AppliedToken  { pub field: FilterField, pub op: FilterOp, pub values: Vec<FilterValue> }
pub enum FilterField     { Assignee, Tag, Sprint, Release, Kind, Parent, State }
pub enum FilterOp        { Is, IsNot, IsOneOf }                 // =, !=, ||
pub enum FilterValue     { Special(SpecialValue), User(UserRef), Tag(Tag), Sprint(SprintOption),
                           Release(ReleaseOption), Kind(WorkItemKind), WorkItem(WorkItemId),
                           State(WorkItemState) }
pub enum SpecialValue    { None, Any, Me, Current, Unreleased, Released }
pub struct FilterSuggestions { pub field: Option<FilterField>, pub op: Option<FilterOp>, // as read
                               pub fields: Vec<FilterField>, pub ops: Vec<FilterOp>,
                               pub values: Vec<FilterValue>, pub single: bool, pub more: bool }
```

| Step | Rule |
|------|------|
| Parse | `FilterInput` → tokens, by the key and value rules and refusal steps 1–5 of [web-api.md](web-api.md#work-item-filter); de-duplication first. The deprecated aliases are read here (FR-VIEW-046), so the application layer passes `no_assignee` as any other pair; it is an alias for a caller by token only, and names no field for a session. An `/api/v1` `email` is passed as given, as any other value, and resolved here at refusal step 7, after the limits. |
| Resolve | Refusal step 6 with plain reads after the read permission check; `Me` → the caller's user (`UserRef`, the WEBSITE session user or the token's user); `Current` → the Sprint read through `uq_sprints_one_active` (`ISprintRepository`, "get the active Sprint"), kept as `Special(Current)` in the output; a tag written form → its `Tag`; a user `id` → its `UserRef`, whatever the user's role or state (FR-VIEW-040). |
| Mode | `Request`: the first failing step refuses ([web-api.md](web-api.md#work-item-filter), Refusals). `Remembered`: a token failing any step is dropped, the others kept; a second free text drops both; never refuses (FR-KBN-063). |
| Output | `AppliedFilter`, in canonical order and with values de-duplicated, which the application layer serialises ([web-api.md](web-api.md#work-item-filter), Canonical form) and renders as the filter bar's token pills, a user by its name to display (FR-IDN-021), a tag by the `tag` macro (FR-VIEW-047). `place_of_tag(tag)` gives the place that a tag takes among the values, in canonical order (P, rmp #295). |
| Query | `AppliedFilter` → `WorkItemQuery` ([layered-architecture.md](layered-architecture.md#work-item-query)): `Is` of a single-valued field → `…Is`; `IsNot` → `…Not`/`…NotIn`; `IsOneOf` → `…In`/`…AnyOf`; `tag` `Is` → one `TagHas` per value; `kind` `Is` → `KindIn` (FR-VIEW-037); `Current` with no active Sprint → `Never` for `Is`, no condition for `IsNot` (FR-VIEW-039); `search` `#<digits>` → `Search::Id`, or `Never` when the digits exceed `u32`; other text → `Search::Title`, the text trimmed; the data layer escapes it and builds the `LIKE` pattern. |

Operations, level **R**:

| Operation | Returns | Source |
|-----------|---------|--------|
| `IWorkItemService::list_work_items(caller, project, WorkItemListInput { filter: FilterInput, page })` | `WorkItemListView { page: ResultPage<WorkItemView>, filter: AppliedFilter }`, mode `Request`, view `List`; `/api/v1` returns `page` only | FR-VIEW-002, FR-VIEW-035…046 |
| `IWorkItemService::list_work_item_rows(caller, project, WorkItemListInput)` | `WorkItemRowsView` ([Work Item rows](#work-item-rows)), mode `Request`, view `List` | FR-VIEW-035…046, FR-VIEW-052 |
| `IViewService::filter_suggestions(caller, project, view, field: Option<&str>, op: Option<&str>, q: Option<&str>)` | Without `field`: the fields of the view, in table order. With `field`: its operators. With both: its values, special values first (as FR-VIEW-047 orders them: `assignee` `Me`, `None`, `Any`; `sprint` `None`, `Any`, `Current`; `release` `None`, `Any`, `Unreleased`, `Released`; `tag`, `parent` `None`, `Any`; only those the operator takes), then the entities: users = the members ∪ `FilterOptions::assignees`, tags = `TagOptions`, Sprints and Releases = `FilterOptions`, kinds in FR-WI-001 order, `state` `open`, `closed`, Work Items (`parent`) only when `q` is given, by `#<id>` or title as the free text matches; entities whose label contains `q` ignoring letter case (`str::to_lowercase` [S158]), first 20, `more` when a 21st exists. `single`: the field takes one value with that operator; `replaces(value)`: whether choosing `value` takes the place of those already given (P, rmp #295) | FR-VIEW-047 |

## Gantt view model

Built by the Views unit ([layered-architecture.md](layered-architecture.md#business-units)). (U, 2026-12-01)

```rust
pub struct GanttView    { pub sprint: Option<SprintId>, pub release: Option<ReleaseId>,
                          pub axis: Option<GanttAxis>, pub rows: Vec<GanttRow>,
                          pub sprints: Vec<GanttSprint>, pub releases: Vec<GanttRelease> }
pub struct GanttAxis    { pub start: UtcDate, pub days: u32, pub month_labels: Vec<GanttLabel> }
pub struct GanttLabel   { pub day: u32, pub date: UtcDate }
pub struct GanttSpan    { pub from: u32, pub to: u32, pub inverted: bool }   // from ≤ to
pub struct GanttRow     { pub wiid: WorkItemId, pub title: Title,
                          pub plan: Option<GanttSpan>, pub plan_marker: Option<u32>,
                          pub history: Option<GanttHistory>, pub close_marker: Option<u32> }
pub struct GanttHistory { pub span: GanttSpan, pub open: bool }
pub struct GanttSprint  { pub id: SprintId, pub name: Name200, pub span: GanttSpan }
pub struct GanttRelease { pub id: ReleaseId, pub name: Name200,
                          pub planned: Option<u32>, pub released: Option<u32> }
```

- Every position (`u32`) is a whole number of UTC calendar days from `axis.start` (offset 0). A date-time contributes its UTC date. The current UTC date comes from the business clock ([layered-architecture.md](layered-architecture.md#internal-components)). (FR-PLT-005, FR-VIEW-010)
- The application layer multiplies offsets by a pixels-per-day scale, draws one grid line per day from 0 to `days` − 1, writes `month_labels` with the `YYYY-MM-DD` format (LA31) and the row label `#<id> <title>` from `wiid` and `title`; nothing else: no date arithmetic, no clock, no filtering, no rule.
- A span's `from` is the earlier and `to` the later of its two dates; `inverted` is true when the UTC date of the field that starts the bar is after the UTC date of the field that ends it; on the same date the bar is a normal one-day bar (FR-VIEW-014, FR-WI-014; U, 2026-12-01).

| Field | Set when | Value | Source |
|-------|----------|-------|--------|
| `sprint`, `release` | the filter was given | the filter read and applied; the page shows it and parses nothing (P, rmp #295) | FR-VIEW-006 |
| `rows` | a Work Item selected by the Sprint and Release filters has at least one bar or marker | one row per such Work Item, by ascending `id`; no row for any other. A Sprint or Release filter that matches nothing returns no rows (U, 2026-12-02). | FR-VIEW-006, FR-VIEW-015 |
| `GanttRow::plan` | `planstart` and `planend` are both set | `planstart` to `planend` | FR-VIEW-004, FR-VIEW-014 |
| `GanttRow::plan_marker` | exactly one of them is set | that date | FR-VIEW-011 |
| `GanttRow::history` | open, with `starteddt` | `starteddt` to the current UTC date, `open = true`; `inverted` when the date of `starteddt` is after the current UTC date (FR-VIEW-014 by date; U, 2026-12-02) | FR-VIEW-012, FR-VIEW-014 |
| `GanttRow::history` | closed, with `starteddt` | `starteddt` to `closeddt`, `open = false` | FR-VIEW-005, FR-VIEW-014 |
| `GanttRow::history` | open or closed, without `starteddt` | `None` | FR-VIEW-012, FR-VIEW-013 |
| `GanttRow::close_marker` | closed, without `starteddt` | the date of `closeddt` | FR-VIEW-013 |
| `sprints` | always, whatever the filters | every Sprint, `startdt` to `enddt`; `name` labels the band | FR-VIEW-007, FR-VIEW-017; U (2026-12-01) |
| `releases` | always, whatever the filters | every Release with `plandt` or `releaseddt` set; `name` labels its markers | FR-VIEW-008, FR-VIEW-009, FR-VIEW-017; U (2026-12-01) |
| `GanttRelease::planned` / `released` | `plandt` / `releaseddt` is set | that date | FR-VIEW-008, FR-VIEW-009 |
| `axis` | at least one row, Sprint or Release is drawn | `start` = the earliest drawn date; `days` = the number of days from `start` to the latest drawn date, both included; an open history bar draws the current UTC date | FR-VIEW-016 |
| `axis` | nothing is drawn | `None`: the page shows "Nothing to show for these filters" and no axis | FR-VIEW-018 |
| `GanttAxis::month_labels` | for each first day of a month within the axis | its offset and date | FR-VIEW-016 |

## Planning items

The Work Items on the item page of a Sprint and of a Release (FR-SPR-030…037, FR-REL-027…030). Built by the Views unit ([layered-architecture.md](layered-architecture.md#business-units)), operation `IViewService::planning_items(caller, project, target: PlanningTarget)`, level **R**; WEBSITE only, no `/api/v1` resource.

```rust
pub enum PlanningTarget  { Sprint(SprintId), Release(ReleaseId) }
pub struct PlanningItems { pub unstarted: Vec<PlanningItem>, pub ongoing: Vec<PlanningItem>,
                           pub completed: Vec<PlanningItem>, pub open: u32,
                           pub progress: Option<Progress> }
pub struct PlanningItem  { pub id: WorkItemId, pub kind: WorkItemKind, pub title: Title,
                           pub assignee: Option<UserRef> }
```

| Field | Content | Source |
|-------|---------|--------|
| `unstarted` | The open Work Items without an assignee. | FR-SPR-030 |
| `ongoing` | The open Work Items with an assignee, whatever the assignee's current role or state. | FR-SPR-030, FR-WI-033 |
| `completed` | The closed Work Items, with or without an assignee. | FR-SPR-030 |
| Order | Ascending `id` in each group; each Work Item in exactly one. | FR-SPR-030, FR-SPR-032 |
| Counts | The groups are whole, so their lengths are the counts. `open` counts the first two together, for the link to the open Work Items (FR-SPR-035); the closed ones and the total are those of `progress` (P, rmp #300). `progress`, `None` when there is no Work Item, is a [`Progress`](#progress) (LA28). | FR-SPR-031, FR-SPR-033, FR-SPR-034 |

Build: the rows of `IWorkItemRepository::list_assigned` ([layered-architecture.md](layered-architecture.md#assigned-work-items)), one statement, so the groups and the counts are of one moment; then the `UserRef` of each distinct assignee. With no row, the Sprint or Release is looked up, and an unknown one is refused with `NOT_FOUND`; a row proves that it exists (foreign keys).

### Progress

```rust
pub struct Progress { pub closed: u32, pub total: u32, pub percent: u8 }   // 0 ≤ closed ≤ total, total ≥ 1
```

`percent` = ⌊100 × `closed` / `total`⌋ (FR-SPR-034). One function, `progress` of `internal/outputs.rs`, gives every `Progress`: of the planning items, of the children of a Work Item and of the [project overview](#project-overview). It gives `None` when `total` is 0.

## Project overview

The blocks of the project Overview page (FR-VIEW-019, FR-VIEW-106…121). Built by the Views unit ([layered-architecture.md](layered-architecture.md#business-units)), operation `IViewService::project_overview(caller, project)`, level **R**; WEBSITE only, no `/api/v1` resource ([web-api.md](web-api.md#decisions) W5). The description comes from `IProjectService::get_settings`, not from here. (Blocks, the four totals, order of My work, administrators: U, 2026-12-29; the rest: coordinator, 2026-12-29)

```rust
pub struct ProjectOverview { pub totals: WorkItemTotals, pub my_work: Option<MyWork>,
                             pub sprint: OverviewSprint, pub issues: OpenIssues }
pub struct WorkItemTotals  { pub open: KindCounts, pub ongoing: u32, pub blocked: u32,
                             pub completed: KindCounts, pub progress: Option<Progress>,
                             pub backlog: KindCounts, pub backlog_kinds: Vec<WorkItemKind>,
                             pub velocity: Option<Velocity> }
pub struct KindCounts      { pub total: u32, pub kinds: Vec<KindCount> }
pub struct KindCount       { pub kind: WorkItemKind, pub count: u32,          // count ≥ 1
                             pub start: u32, pub length: u32 }                // thousandths of the circle
pub struct Velocity        { pub tenths: u32, pub sprints: u32 }     // sprints 1 to 5
pub struct MyWork          { pub rows: Vec<WorkItemRowView>, pub total: u32, pub overdue: u32,
                             pub unassigned: Option<UnassignedWork> }
pub enum   UnassignedWork  { CurrentSprint, Project }
pub enum   OverviewSprint  { Active(ActiveSprint), Next(Sprint), None }
pub struct ActiveSprint    { pub sprint: Sprint, pub time: SprintTime, pub progress: Option<Progress>,
                             pub unstarted: u32, pub ongoing: u32, pub completed: u32 }
pub enum   SprintTime      { Left(u32), EndsToday, EndedAgo(u32) }   // whole days, ≥ 1
pub struct OpenIssues      { pub items: Vec<PlanningItem>, pub total: u32 }
```

| Field | Content | Source |
|-------|---------|--------|
| `totals` | The four cards ([below](#totals)), the same for every caller. | FR-VIEW-116 |
| `my_work` | `None`: the block is not shown ([below](#who-sees-my-work)). | FR-VIEW-110 |
| `MyWork::rows` | At most 10 `WorkItemRowView`, in the [order of My work](#order-of-my-work), of the open Work Items of every kind assigned to the caller. | FR-VIEW-107…109 |
| `MyWork::total`, `overdue` | Counted over all of them, not over `rows`. | FR-VIEW-109 |
| `MyWork::unassigned` | `Some` only when `total` is 0: `CurrentSprint` when the `active` Sprint has an open Work Item without an assignee, else `Project` when the project has one; `None` when there is none. | FR-VIEW-110 |
| `sprint` | `Active`: the `active` Sprint. `Next`, without one: the `planned` Sprint of lowest `startdt`, then lowest `id`. `None`: neither exists. | FR-VIEW-111, FR-VIEW-113 |
| `ActiveSprint::unstarted`, `ongoing`, `completed` | The sizes of the groups of the [planning items](#planning-items), by the same function. | FR-VIEW-111, FR-SPR-030 |
| `ActiveSprint::progress` | The [`Progress`](#progress) over the Work Items of the Sprint; `None` without any. | FR-VIEW-111, FR-SPR-034 |
| `ActiveSprint::time` | `enddt` − the current UTC date of the business clock: `Left` above 0, `EndsToday` at 0, `EndedAgo` below 0. The application words it and calculates nothing. | FR-VIEW-112, FR-PLT-005 |
| `OpenIssues` | `items`: the first 5 open Issues by ascending `id`; `total`: all of them. | FR-VIEW-114 |

### Totals

FR-VIEW-116…121. They count Work Items of every kind.

| Field | Content | Source |
|-------|---------|--------|
| `open` | The open Work Items. | FR-VIEW-117 |
| `ongoing` | Those of `open` with an assignee, by the rule of the [planning items](#planning-items). | FR-VIEW-117, FR-SPR-030 |
| `blocked` | Those of `open` that at least one open Issue blocks, each once. One can be in `ongoing` too. | FR-VIEW-117, FR-WI-009 |
| `completed`, `progress` | The closed Work Items; their [`Progress`](#progress) among all of them, `None` without any. | FR-VIEW-118 |
| `backlog` | The open Work Items in no Sprint, of `backlog_kinds` only. | FR-VIEW-119 |
| `backlog_kinds` | The kinds of `WorkItemKind::may_join_sprint`, so neither `epic` nor `feature` (FR-SPR-011). Given out so that the link of the card names the kinds counted and no template lists them (LA34). | FR-VIEW-119, FR-VIEW-121 |
| `KindCounts` | `total`, and the kinds above 0 in FR-WI-001 order. `start` and `length` are the slice of the donut, in thousandths of the circle ([below](#slices-of-a-donut)). | FR-VIEW-121 |
| `velocity` | [Below](#average-velocity); `None` without a `closed` Sprint. | FR-VIEW-120 |

#### Slices of a donut

So that every kind can be seen and pointed at, a slice is not an exact share. (OQ-268: coordinator default, confirmed: U, 2026-12-29; the function: coordinator, 2026-12-29) One function, `slice_lengths` of `internal/outputs.rs`, integer arithmetic only:

| Aspect | Rule |
|--------|------|
| Least length | Every slice takes 42 thousandths: about 3.7 px of the ring of a donut of 36 px, 6.6 px at 64 px. |
| The rest | What is left of the 1000 is shared among all the slices in proportion to their counts, rounded down; the units left go to the greatest remainders, the first kind among equals. |
| Result | The lengths add up to 1000; a single kind takes 1000; a greater count never has a shorter slice than a smaller one; equal counts differ by 1 at most. `start` is the sum of the lengths before it. |
| Example | 30, 45, 40, 60, 2, 20, 1, 12 of 210: 137, 184, 169, 232, 48, 105, 45, 80. |

The counts stay exact in the tooltip and in the accessible name. Rejected: exact shares, whose slice of 1 % is under one pixel at 36 px, where Chromium answers with its neighbour.

#### Average velocity

| Aspect | Rule |
|--------|------|
| Sprints | The `closed` Sprints of greatest `enddt`, then greatest `id`: at most 5; `sprints` is how many. |
| Of one Sprint | Its closed Work Items ÷ its days, `enddt` − `startdt` + 1. A Sprint without Work Items counts as 0. The days are at least 1 (`ck_sprints_dates`). |
| Average | The mean of those ratios, not the ratio of the sums: each Sprint weighs the same, whatever its length. |
| Rounding | Once, on the average: to a tenth, half up. `tenths` is an integer, so the application divides and rounds nothing. |
| Dates | The **planned** ones. planner stores no activation or closing date-time of a Sprint (FR-PLT-009), so a Sprint closed early or late counts its planned days. |

Rejected: the actual dates, from the `modify` entries of `state` in the audit log. The log is a record, not a source of the domain's data; entries older than project migration 2 have no `changes` ([database-schema.md](database-schema.md#project-migration-2-ms_dates_audit_changes)); and no index serves a search by the field changed.

### Order of My work

FR-VIEW-108. The sort key is (group, `planend` absent, `planend`, `id`), all ascending; the first group that applies counts:

| Group | Work Item |
|-------|-----------|
| 1 | Overdue, by the one rule of `internal/rows.rs` (FR-KBN-040), whatever its Sprint |
| 2 | Of the `active` Sprint; empty without one |
| 3 | Every other |

An open blocker is shown on the row and does not change the order. The order, the limit and the counts are the business layer's: the [read of the data layer](layered-architecture.md#open-work-items-of-an-assignee) applies none of them (LA34).

### Who sees My work

FR-VIEW-110. The visibility follows the caller's **role** in the project, through `may_be_assigned` of `internal/assignee.rs` (FR-WI-030), never the permission: `can_write`, `can_manage_settings` and the permission check are true for every administrator (FR-ACC-006, BR-ACC-003), who still needs a role to be assigned work. (U, 2026-12-29)

| Caller | Open Work Items assigned | None assigned |
|--------|--------------------------|---------------|
| Role `owner` or `member`, administrator or not | `Some` with rows | `Some`, `total` 0, with `unassigned` |
| Role `viewer`, administrator or not | `Some` with rows (FR-WI-033) | `None` |
| Administrator without a role | `Some` with rows (FR-WI-033) | `None` |

No other block depends on the caller.

### Build of the overview

One permission check (`Need::Read`) and every read in one transaction, on one connection, with plain reads, so the blocks come from one snapshot and cannot contradict one another. The number of statements does not depend on the number of Work Items. At most 14: permission check 3 (project, user, role), Sprints 1, grouped counts 1, blocked 1, My work 5 (the flat read, the rows, tags, open blockers, the caller's `users` row), open Issues 3 (page, `COUNT(*)`, assignees). Those that a block without rows does not need are not issued. Measured with the general log of MariaDB 11.8 (2026-12-29, `board_read.rs`): 8 for an empty project, 14 with every block filled, 14 with 21 times the Work Items.

| Read | Gives |
|------|-------|
| The Sprints of the project, once | the `active` Sprint, the next `planned` one, the `closed` ones of the velocity, and the Sprint names of the rows |
| The [grouped counts](layered-architecture.md#work-item-counts) of the Work Items | every field of `totals` but `blocked`; the three counts and `progress` of the `active` Sprint |
| The [count of the blocked Work Items](layered-architecture.md#work-item-counts) | `totals.blocked` |
| `list_open_of_assignee` for the caller ([layered-architecture.md](layered-architecture.md#open-work-items-of-an-assignee)): `id`, `planend`, Sprint | order, `total`, `overdue`, and the ids of the first 10 |
| Those at most 10 Work Items, by primary key, then `rows::read` | `MyWork::rows`, put back in the order above |
| `list_view`, open Issues, ascending, `limit` 5, with its total | `OpenIssues` |
| No read of its own: `unstarted` of the `active` Sprint, then the open Work Items without an assignee. Only for an empty My work that is shown | `unassigned` |

The numbers of `totals`, of the `active` Sprint and of `unassigned` come from the grouped counts, one source, so they cannot differ. `OpenIssues::total` comes from its own page, in the same snapshot, so it equals the count of `issue` in `open`.

Rejected: one operation per block. Each repeats the permission check and reads another snapshot.

**`IAuditService::project_audit` MUST NOT feed this page.** It is not a pure read: a call whose total counted 5,000 entries or more (`COUNTED_AT_MOST`, `crates/planner-business/src/audit.rs`) then stores the count, for which it takes X on the `projects` row, which every write to the project holds S ([Total of the audit log](data-integrity-and-concurrency.md#total-of-the-audit-log)). The lock is taken only if free and given back at once, but the Overview is the page the WEBSITE home opens (FR-PRJ-017), so each visit could ask for it. The page needs no total of the log either. A block of recent activity would need a read of its own, without a total.

## Audit entries

```rust
pub struct AuditEntryView<E> { pub entry: AuditEntry<E>, pub user: UserRef }
pub struct AuditListView<E>  { pub page: ResultPage<AuditEntryView<E>>, pub action: Option<AuditAction>,
                               pub search: Option<String>, pub from: Option<UtcDate>, pub to: Option<UtcDate>,
                               pub order: ListOrder, pub create: u32, pub modify: u32, pub delete: u32,
                               pub all: u32, pub empty: Option<EmptyPlanningList> }
```

Lists: `IAuditService::project_audit(caller, project, PlanningListInput)` gives `AuditListView<ProjectAuditEntity>` (FR-AUD-010), level **R**, and `platform_audit(caller, PlanningListInput)` `AuditListView<PlatformAuditEntity>` (FR-AUD-011), administrator session only. They follow the table of [Sprints and Releases](#sprints-and-releases), read by the same code, with these differences:

| Aspect | Rule | Source |
|--------|------|--------|
| Filter | `action`, one literal of `AuditAction`; `from` and `to`, UTC dates, both included; `search`: `#<digits>` is an `entityid`, any other text is looked for in the names to display of the users, whose ids are read from the central database first. | BR-AUD-003 |
| `order` | The order applied. Without one in the request: newest first for a session, oldest first for a token (`Caller::is_session`). It is the business layer that decides, from the kind of the caller, which the application states anyway; an application passes the absent order on. `ResultPage::order` stays the order *given*, `None` without one. | FR-AUD-023, FR-PLT-035 |
| Counts | `create`, `modify`, `delete`, under the filter without its `action`, dates included; `all` is their sum. | FR-AUD-023 |
| Statements | The users that the text names, when there is a text; the page and the counts on one snapshot; the users of the page. | R1 |
| Refusals cite | FR-AUD-024 | |

Structured fields only; the readable description is presentation (LA30). `user` designates the actor (FR-IDN-026). `entry` carries `createddt` with milliseconds and `changes` (`Vec<AuditChange>`, [domain-model.md](domain-model.md#auditentry)); the WEB API returns them as [web-api.md](web-api.md#audit-entries) states, the WEBSITE renders them ([architecture.md](architecture.md#date-times-and-audit-changes)). (`changes`: P, rmp #206; FR-AUD-017…021)

## Tokens

```rust
pub struct TokenView   { pub id: TokenId, pub kind: TokenKind, pub deviceid: CliDeviceId,
                         pub issueddt: UtcDateTime, pub last_use: Option<UtcDateTime>,
                         pub expiresdt: UtcDateTime, pub revoked: bool, pub can_revoke: bool }
pub struct ConsentView { pub deviceid: CliDeviceId, pub user: UserRef, pub kind: TokenKind,
                         pub request: AuthorizeRequest }   // the validated parameters, echoed as hidden fields
pub enum ConsentOutcome { HandBack { location: String },            // redirect_uri with code and state, or error
                          CodePage { value: String },               // "<code>#<state>"
                          Refused }
```

| Field | Content | Source |
|-------|---------|--------|
| Token list | `ResultPage<TokenView>`, by `id`, the newest first when no order is given (FR-AUTH-072), of the caller's active tokens only: not revoked, `expiresdt` after the current UTC date-time from the business clock. No credential or hash. | FR-AUTH-005, FR-AUTH-041, FR-AUTH-044 |
| `last_use` | `refresheddt` for a `login` token; `None` for a setup token, which shows no last use (U, 2026-12-04). | FR-AUTH-044, FR-AUTH-049 |
| `revoked` | The token is revoked: the badge of the row that a revocation answers. | FR-AUTH-004 |
| `can_revoke` | Flag ([below](#rights-and-state-flags)). | LA29 |
| `ConsentView` | The consent page: `DEVICE-ID`, the user's name to display, the requested kind ([security.md](security.md#consent)). | FR-AUTH-032 |
| `ConsentOutcome` | The answer to the consent `POST`: the hand-back page's target, the code page's value, or the refusal page. The value is shown once and never stored in clear. | FR-AUTH-033, FR-AUTH-035, FR-AUTH-056 |

## Administration

```rust
pub struct AdminUserView { pub user: UserRef, pub is_admin: bool, pub is_deactivated: bool,
                           pub can_deactivate: bool, pub can_reactivate: bool,
                           pub can_grant_admin: bool, pub can_remove_admin: bool,
                           pub email: Option<String>, pub has_photo: bool }
pub struct UserListView  { pub page: ResultPage<AdminUserView>, pub state: Option<UserState>, pub search: Option<String>,
                           pub active: u32, pub deactivated: u32, pub all: u32, pub empty: Option<EmptyPlanningList> }
pub struct AdministeredProject { pub id: ProjectId, pub name: ProjectName, pub role: Option<Role>,
                                 pub members: u32, pub owners: Vec<UserRef> }
pub struct AdministeredProjectListView { pub page: ResultPage<AdministeredProject>, pub search: Option<String>,
                                         pub empty: Option<EmptyPlanningList> }
pub struct ProjectAdministration { pub id: ProjectId, pub settings: ProjectSettingsView }
```

Both lists are for an administrator session only: any other caller is refused with 403 `FORBIDDEN` (FR-ACC-007, FR-AUTH-047). They take `PlanningListInput` and follow the table of [Sprints and Releases](#sprints-and-releases), read by the same code, with these differences:

| Aspect | `IIdentityService::list_users` | `IProjectService::administered_projects` | Source |
|--------|------|---------|--------|
| Content | Every user, deactivated ones included | Every `active` project, whatever the roles of the caller; `role` is the caller's, `members` counts every role, `owners` are by name to display | FR-IDN-035, FR-PRJ-024 |
| Filter | `state`, one literal of `UserState`, and `search`, as that of the [members](#tag-and-member-lists) | `search`: the name, letter case ignored, or `#<id>`, the project `id`, by which the central audit log names it | BR-IDN-002, BR-PRJ-002 |
| Order | The name to display, as the members | The name, by code point | FR-IDN-035, FR-PRJ-025 |
| Counts | `active`, `deactivated`, under the filter without its `state` | None but the total | FR-IDN-035 |
| Statements | The page and one count | The page, the caller's roles, one count of members, one read of owners and one of their users, whatever the page | R1 |
| Refusals cite | FR-IDN-035 | FR-PRJ-025 | |

`ProjectAdministration` is the output of `IProjectService::administered_project(caller, project)`, the page on which one `active` project is administered: its `id`, its name and its `desc` (FR-PRJ-036…038). The session of an administrator is checked before the project is looked up, so that any other caller gets 403 `FORBIDDEN` whether or not it exists; to an administrator, one that does not exist is `NOT_FOUND`. The edits made there are the operations of the project's own pages, with their own rules (FR-PRJ-041).

The initial `owner` of a new project is picked from a `UserSearchResult` (FR-ACC-015, FR-ACC-021). A profile, the caller's own or another user's, is a `ProfileView` ([below](#users-and-profiles)).

## Users and profiles

```rust
pub struct UserCard    { pub user: UserRef, pub has_photo: bool }
pub struct ProfileView { pub user: UserRef, pub name: Option<String>, pub email: Option<String>,
                         pub displayname: Option<Name200>, pub photo: Option<PhotoVersion> }
```

| Type | Field | Content | Source |
|------|-------|---------|--------|
| `UserCard` | `user`, `has_photo` | The user card of `/users/{id}`: the name to display, and whether the user has a photo to show from `/users/{id}/photo`. | FR-IDN-006, FR-IDN-021, FR-IDN-030, FR-AUTH-027 |
| `ProfileView` | `user` | The user `id` and name to display; the page title uses the name to display, or `User #<id>` (LA32). | FR-IDN-021, FR-IDN-030 |
| | `name`, `email`, `displayname` | The profile fields the page shows and edits, at `/profile` (own) or `/admin/users/{id}` (administrator). It does not carry the domain `User`, whose IdP subject must not be exposed. (U, 2026-12-01) | FR-IDN-006, FR-IDN-007, FR-IDN-022, FR-IDN-027 |
| | `photo` | The version of the profile's photo, as [`CallerContext`](#caller-and-projects) `photo`; `None` without a photo. The photo and its "Remove photo" control are shown only when it is set. (coordinator, 2026-12-29, rmp #309) | FR-IDN-006, FR-IDN-007, FR-IDN-034 |

(U, 2026-12-01)

## Rights and state flags

LA29. A flag is true when the caller, a session user, holds the right ([security.md](security.md#authorisation)) and the item's own state allows the operation. A flag never reflects a rule that involves other rows (for example the closing rules, FR-WI-024, FR-SPR-008, FR-SPR-009, FR-ACC-014): such a rule is checked when the operation runs, and a refusal is rendered as an error ([web-api.md](web-api.md#website-routes)). A flag decides only what the WEBSITE offers: the operation, when submitted, is checked in full by the business layer. (U, 2026-12-01)

| Output | Flag | True when | Source |
|--------|------|-----------|--------|
| `ProjectContext` | `can_write` | role `member` or `owner`, or administrator | FR-ACC-004, BR-ACC-003 |
| `ProjectContext` | `can_manage_settings` | role `owner`, or administrator; governs settings, membership, board configuration and the project user search | FR-ACC-003, FR-ACC-008, FR-ACC-009, FR-ACC-019, FR-KBN-016, FR-PRJ-010 |
| `WorkItemDetail` | `can_close` | `can_write`, and the Work Item is open | FR-WI-007, FR-CLS-007 |
| `WorkItemDetail` | `can_reopen` | `can_write`, and the Work Item is closed | FR-WI-008, FR-CLS-008 |
| `WorkItemDetail` | `can_block` | `can_write`, and the Work Item is an Issue (U, 2026-12-01) | FR-WI-009 |
| `CommentView` | `can_edit`, `can_delete` | the caller is the author and holds `member` or `owner`; or holds `owner`; or is an administrator | FR-CMT-006, FR-CMT-007, FR-CMT-010 |
| `SprintView` | `can_edit`, `can_delete` | `can_write`, and the Sprint is not `closed` | FR-SPR-022, FR-SPR-023 |
| `SprintView` | `can_activate` | `can_write`, and the Sprint is `planned` | FR-SPR-007 |
| `SprintView` | `can_close` | `can_write`, and the Sprint is `active` | FR-SPR-007 |
| `ReleaseView` | `can_edit`, `can_release`, `can_delete` | `can_write`, and the Release is unreleased | FR-REL-013, FR-REL-019, FR-REL-020 |
| `BoardView`, `ColumnCardsView`, `CardPlacesView` | `can_move` | `can_write` | FR-KBN-015, UC-KBN-001 |
| `BoardColumnView` | `can_create` | `can_write`, and the column is not `closed` (P, rmp #295) | FR-KBN-042 |
| `BoardColumnView` | `can_configure` | `can_manage_settings`, and the column is a tag column: its drag, its WIP limit and `Remove list` (P, rmp #300) | FR-KBN-016, FR-KBN-036, FR-KBN-047, FR-KBN-049 |
| `WorkItemPageView` | `can_add_child` | `can_write`, the Work Item is open and its kind admits children (P, rmp #295) | FR-VIEW-076, FR-CLS-002 |
| `TokenView` | `can_revoke` | the opposite of `revoked`: true in the list, which holds active tokens only; false in the row answered by a revocation ([web-api.md](web-api.md#website-routes), `/tokens/{id}/revoke`; U, 2026-12-04) | FR-AUTH-004, FR-AUTH-028, FR-AUTH-044 |
| `AdminUserView` | `can_deactivate` / `can_reactivate` | the user is active / deactivated | FR-IDN-010, FR-IDN-015, FR-IDN-028, FR-IDN-029 |
| `AdminUserView` | `can_grant_admin` / `can_remove_admin` | the user is not / is an administrator | FR-ACC-013 |

The project navigation holds no settings link. The settings controls (membership, board configuration, project description: FR-ACC-008) stay on their own pages (`/projects/{p}/members`, `/projects/{p}/boards/…`, `/projects/{p}`, [web-api.md](web-api.md#website-routes)), each shown when `can_manage_settings` allows (U, 2026-12-01).

Controls with no flag above follow `ProjectContext` (Work Item edit and delete, tag management and comment creation: `can_write`; FR-ACC-004, FR-TAG-011; the assignee select: `can_write`, FR-WI-029, P, rmp #217; on a board, `Move to start` and `Move to end`: `BoardView::can_move`, FR-KBN-043; `Configure`, `Create list` and `Create new board`: `can_manage_settings`, FR-KBN-016, FR-KBN-048, FR-KBN-056; P, rmp #223) or `CallerContext::is_admin` (administrator pages).
