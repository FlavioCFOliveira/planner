//! One file per `I<Unit>Service` of the business units, plus the `IServices` registry
//! (layered-architecture.md, Business units; LA14, LA15).
//!
//! Every method is declared `fn … -> impl Future<Output = Result<…, BusinessError>> + Send`,
//! so that its future runs on tokio's multi-threaded runtime (layered-architecture.md, Backend
//! and connection object). Every operation driven by a request takes the [`Caller`] that the
//! Authentication unit returned; the login, the authentication itself and the maintenance
//! operations have none. No backend parameter appears in any contract.
//!
//! # Authentication of a request
//!
//! | Request | Method |
//! |---------|--------|
//! | every `/api/v1` request | [`authentication::IAuthenticationService::authenticate_token`] |
//! | every WEBSITE `GET` that needs a session | [`authentication::IAuthenticationService::authenticate_session`] |
//! | every WEBSITE `POST`, `PUT`, `PATCH`, `DELETE` that needs a session | [`authentication::IAuthenticationService::authenticate_session_write`] |
//!
//! # Resource map
//!
//! Each method of each row of web-api.md Resource map (prefix `/api/v1`).
//!
//! | Resource | Method | Operation |
//! |----------|--------|-----------|
//! | `/projects` | GET | [`projects::IProjectService::list_projects`] (by name, web-api.md Project listing) |
//! | `/projects/{p}` | GET | [`projects::IProjectService::get_settings`] |
//! | `/projects/{p}` | PATCH | [`projects::IProjectService::update_settings`] |
//! | `/projects/{p}/members` | GET | [`access::IAccessService::list_members`] |
//! | `/projects/{p}/members` | POST | [`access::IAccessService::add_member`] |
//! | `/projects/{p}/members/{user_id}` | PATCH | [`access::IAccessService::update_member`] |
//! | `/projects/{p}/members/{user_id}` | DELETE | [`access::IAccessService::remove_member`] |
//! | `/projects/{p}/workitems` | GET | [`work_items::IWorkItemService::list_work_items`] |
//! | `/projects/{p}/workitems` | POST | [`work_items::IWorkItemService::create_work_item`] |
//! | `/projects/{p}/workitems/bulk` | POST | [`work_items::IWorkItemService::bulk_update_work_items`] |
//! | `/projects/{p}/workitems/{id}` | GET | [`work_items::IWorkItemService::get_work_item`] |
//! | `/projects/{p}/workitems/{id}` | PATCH | [`work_items::IWorkItemService::update_work_item`] |
//! | `/projects/{p}/workitems/{id}` | DELETE | [`work_items::IWorkItemService::delete_work_item`] |
//! | `/projects/{p}/workitems/{id}/close` | POST | [`work_items::IWorkItemService::close_work_item`] |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | [`work_items::IWorkItemService::reopen_work_item`] |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT | [`work_items::IWorkItemService::apply_tag`] |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | DELETE | [`work_items::IWorkItemService::remove_tag`] |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT | [`work_items::IWorkItemService::add_blocking`] |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | DELETE | [`work_items::IWorkItemService::remove_blocking`] |
//! | `/projects/{p}/workitems/{id}/comments` | GET | [`comments::ICommentService::list_comments`] |
//! | `/projects/{p}/workitems/{id}/comments` | POST | [`comments::ICommentService::create_comment`] |
//! | `/projects/{p}/comments/{id}` | GET | [`comments::ICommentService::get_comment`] |
//! | `/projects/{p}/comments/{id}` | PATCH | [`comments::ICommentService::update_comment`] |
//! | `/projects/{p}/comments/{id}` | DELETE | [`comments::ICommentService::delete_comment`] |
//! | `/projects/{p}/tags` | GET | [`tags::ITagService::list_tags`] |
//! | `/projects/{p}/tags` | POST | [`tags::ITagService::create_tag`] |
//! | `/projects/{p}/tags/{id}` | GET | [`tags::ITagService::get_tag`] |
//! | `/projects/{p}/tags/{id}` | PATCH | [`tags::ITagService::update_tag`] |
//! | `/projects/{p}/tags/{id}` | DELETE | [`tags::ITagService::delete_tag`] |
//! | `/projects/{p}/sprints` | GET | [`sprints::ISprintService::list_sprints`] |
//! | `/projects/{p}/sprints` | POST | [`sprints::ISprintService::create_sprint`] |
//! | `/projects/{p}/sprints/{id}` | GET | [`sprints::ISprintService::get_sprint`] |
//! | `/projects/{p}/sprints/{id}` | PATCH | [`sprints::ISprintService::update_sprint`] |
//! | `/projects/{p}/sprints/{id}` | DELETE | [`sprints::ISprintService::delete_sprint`] |
//! | `/projects/{p}/sprints/{id}/activate` | POST | [`sprints::ISprintService::activate_sprint`] |
//! | `/projects/{p}/sprints/{id}/close` | POST | [`sprints::ISprintService::close_sprint`] |
//! | `/projects/{p}/releases` | GET | [`releases::IReleaseService::list_releases`] |
//! | `/projects/{p}/releases` | POST | [`releases::IReleaseService::create_release`] |
//! | `/projects/{p}/releases/{id}` | GET | [`releases::IReleaseService::get_release`] |
//! | `/projects/{p}/releases/{id}` | PATCH | [`releases::IReleaseService::update_release`] |
//! | `/projects/{p}/releases/{id}` | DELETE | [`releases::IReleaseService::delete_release`] |
//! | `/projects/{p}/releases/{id}/release` | POST | [`releases::IReleaseService::release_release`] |
//! | `/projects/{p}/boards` | GET | [`boards::IBoardService::list_boards`] |
//! | `/projects/{p}/boards` | POST | [`boards::IBoardService::create_board`] |
//! | `/projects/{p}/boards/{id}` | GET | [`boards::IBoardService::get_board`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET | [`boards::IBoardService::column_cards`] |
//! | `/projects/{p}/boards/{id}` | PATCH | [`boards::IBoardService::update_board`] |
//! | `/projects/{p}/boards/{id}` | DELETE | [`boards::IBoardService::delete_board`] |
//! | `/projects/{p}/boards/{id}/columns` | POST | [`boards::IBoardService::add_column`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}` | DELETE | [`boards::IBoardService::remove_column`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/place` | PUT | [`boards::IBoardService::place_column`] |
//! | `/projects/{p}/boards/{id}/moves` | POST | [`boards::IBoardService::move_card`] |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT | [`boards::IBoardService::reorder_column`] |
//! | `/projects/{p}/gantt` | GET | [`views::IViewService::gantt`] |
//! | `/projects/{p}/audit` | GET | [`audit::IAuditService::project_audit`] |
//! | `/projects/{p}/user-search` | GET | [`access::IAccessService::search_project_users`] |
//! | `/users/{id}` | GET | [`identity::IIdentityService::user_card`] |
//! | `/users/{id}/photo` | GET | [`identity::IIdentityService::user_photo`] |
//!
//! # WEBSITE routes
//!
//! Each method of each row of web-api.md WEBSITE routes, except `/static/{name}`, `/health`
//! and `/ready` (P9; `/ready` asks
//! [`maintenance::IMaintenanceService::readiness`]). A create or edit form (`…/new`,
//! `…/{id}/edit`) has the level and role of the write it submits to (web-api.md WEBSITE
//! routes, Forms): its operation refuses a caller without them, and the form's data comes from
//! the reads named in the last column. A page also renders the [`crate::dto::CallerContext`]
//! returned with the session `Caller`, a project page the
//! [`projects::IProjectService::project_context`], and every full page the project switcher,
//! [`projects::IProjectService::project_switcher`], called once per page (web-api.md Project
//! switcher targets; the error page excepted).
//!
//! | Route | Method | Operation | Also read |
//! |-------|--------|-----------|-----------|
//! | `/` | GET | [`projects::IProjectService::project_switcher`]: 303 to the current project's Overview, else the project list page | |
//! | `/projects` | GET | [`projects::IProjectService::project_switcher`]: the project list page, unpaged | |
//! | `/projects/{p}` | GET | [`projects::IProjectService::get_settings`] | |
//! | `/projects/{p}` | PATCH | [`projects::IProjectService::update_settings`] | |
//! | `/projects/{p}/edit` | GET | [`projects::IProjectService::settings_context`] | `get_settings` |
//! | `/projects/{p}/members` | GET | [`access::IAccessService::list_members`] | |
//! | `/projects/{p}/members` | POST | [`access::IAccessService::add_member`] | |
//! | `/projects/{p}/members/new` | GET | [`projects::IProjectService::settings_context`] | |
//! | `/projects/{p}/members/{user_id}` | PATCH | [`access::IAccessService::update_member`] | |
//! | `/projects/{p}/members/{user_id}` | DELETE | [`access::IAccessService::remove_member`] | |
//! | `/projects/{p}/members/{user_id}/edit` | GET | [`projects::IProjectService::settings_context`] | `get_member` |
//! | `/projects/{p}/user-search` | GET | [`access::IAccessService::search_project_users`] | |
//! | `/projects/{p}/workitems` | GET | [`work_items::IWorkItemService::list_work_item_rows`] | `filter_options` |
//! | `/projects/{p}/workitems` | POST | [`work_items::IWorkItemService::create_work_item`] | |
//! | `/projects/{p}/workitems/new` | GET | [`views::IViewService::creation_options`] | |
//! | `/projects/{p}/workitems/bulk` | GET | [`views::IViewService::bulk_edit_options`] | `write_context`, `assignee_options`, `tag_options` |
//! | `/projects/{p}/workitems/bulk` | POST | [`work_items::IWorkItemService::bulk_update_work_items`] | `project_context` |
//! | `/projects/{p}/workitems/bulk/fields` | GET | [`work_items::IWorkItemService::bulk_edit_fields`] | |
//! | `/projects/{p}/workitems/bulk/parents` | GET | [`work_items::IWorkItemService::parent_candidates`] | |
//! | `/projects/{p}/workitems/{id}` | GET | [`work_items::IWorkItemService::work_item_page`] | `list_work_item_rows` (children), `work_item_activity`, `tag_options` |
//! | `/projects/{p}/workitems/{id}` | PATCH | [`work_items::IWorkItemService::update_work_item`] | |
//! | `/projects/{p}/workitems/{id}` | DELETE | [`work_items::IWorkItemService::delete_work_item`] | |
//! | `/projects/{p}/workitems/{id}/close` | POST | [`work_items::IWorkItemService::close_work_item`] | |
//! | `/projects/{p}/workitems/{id}/reopen` | POST | [`work_items::IWorkItemService::reopen_work_item`] | |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | PUT | [`work_items::IWorkItemService::apply_tag`] | `tag_options` |
//! | `/projects/{p}/workitems/{id}/tags/{tag_id}` | DELETE | [`work_items::IWorkItemService::remove_tag`] | `tag_options` |
//! | `/projects/{p}/workitems/{id}/links/new` | GET | [`projects::IProjectService::write_context`] | `get_work_item` |
//! | `/projects/{p}/workitems/{id}/links/search` | GET | [`work_items::IWorkItemService::link_candidates`] | `project_context` |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | PUT | [`work_items::IWorkItemService::add_blocking`] | `work_item_page` (the Work Item shown) |
//! | `/projects/{p}/workitems/{id}/blocks/{blocked_id}` | DELETE | [`work_items::IWorkItemService::remove_blocking`] | `work_item_page` (the Work Item shown) |
//! | `/projects/{p}/workitems/{id}/comments` | GET | [`comments::ICommentService::list_comments`] | |
//! | `/projects/{p}/workitems/{id}/comments` | POST | [`comments::ICommentService::create_comment`] | |
//! | `/projects/{p}/workitems/{id}/comments/new` | GET | [`projects::IProjectService::write_context`] | |
//! | `/projects/{p}/comments/{id}` | GET | [`comments::ICommentService::get_comment`] | |
//! | `/projects/{p}/comments/{id}` | PATCH | [`comments::ICommentService::update_comment`] | |
//! | `/projects/{p}/comments/{id}` | DELETE | [`comments::ICommentService::delete_comment`] | |
//! | `/projects/{p}/comments/{id}/edit` | GET | [`comments::ICommentService::edit_comment_form`] | |
//! | `/projects/{p}/tags` | GET | [`tags::ITagService::list_tags`] | |
//! | `/projects/{p}/tags` | POST | [`tags::ITagService::create_tag`] | |
//! | `/projects/{p}/tags/new` | GET | [`projects::IProjectService::write_context`] | |
//! | `/projects/{p}/tags/{id}` | GET | [`tags::ITagService::get_tag`] | |
//! | `/projects/{p}/tags/{id}` | PATCH | [`tags::ITagService::update_tag`] | |
//! | `/projects/{p}/tags/{id}` | DELETE | [`tags::ITagService::delete_tag`] | |
//! | `/projects/{p}/tags/{id}/edit` | GET | [`projects::IProjectService::write_context`] | `get_tag` |
//! | `/projects/{p}/tag-search` | GET | [`views::IViewService::search_tags`] | |
//! | `/projects/{p}/sprints` | GET | [`sprints::ISprintService::list_sprints`] | |
//! | `/projects/{p}/sprints` | POST | [`sprints::ISprintService::create_sprint`] | |
//! | `/projects/{p}/sprints/new` | GET | [`projects::IProjectService::write_context`] | |
//! | `/projects/{p}/sprints/{id}` | GET | [`sprints::ISprintService::get_sprint`] | `planning_items` |
//! | `/projects/{p}/sprints/{id}` | PATCH | [`sprints::ISprintService::update_sprint`] | |
//! | `/projects/{p}/sprints/{id}` | DELETE | [`sprints::ISprintService::delete_sprint`] | |
//! | `/projects/{p}/sprints/{id}/edit` | GET | [`projects::IProjectService::write_context`] | `get_sprint` |
//! | `/projects/{p}/sprints/{id}/activate` | POST | [`sprints::ISprintService::activate_sprint`] | |
//! | `/projects/{p}/sprints/{id}/close` | POST | [`sprints::ISprintService::close_sprint`] | |
//! | `/projects/{p}/releases` | GET | [`releases::IReleaseService::list_releases`] | |
//! | `/projects/{p}/releases` | POST | [`releases::IReleaseService::create_release`] | |
//! | `/projects/{p}/releases/new` | GET | [`projects::IProjectService::write_context`] | |
//! | `/projects/{p}/releases/{id}` | GET | [`releases::IReleaseService::get_release`] | `planning_items` |
//! | `/projects/{p}/releases/{id}` | PATCH | [`releases::IReleaseService::update_release`] | |
//! | `/projects/{p}/releases/{id}` | DELETE | [`releases::IReleaseService::delete_release`] | |
//! | `/projects/{p}/releases/{id}/edit` | GET | [`projects::IProjectService::write_context`] | `get_release` |
//! | `/projects/{p}/releases/{id}/release` | POST | [`releases::IReleaseService::release_release`] | |
//! | `/projects/{p}/boards` | GET | [`boards::IBoardService::list_boards`] | |
//! | `/projects/{p}/boards` | POST | [`boards::IBoardService::create_board`] | |
//! | `/projects/{p}/boards/new` | GET | [`projects::IProjectService::settings_context`] | `new_board_tags` |
//! | `/projects/{p}/boards/{id}` | GET | [`boards::IBoardService::get_board`] | `filter_options` |
//! | `/projects/{p}/boards/{id}` | PATCH | [`boards::IBoardService::update_board`] | |
//! | `/projects/{p}/boards/{id}` | DELETE | [`boards::IBoardService::delete_board`] | |
//! | `/projects/{p}/boards/{id}/edit` | GET | [`boards::IBoardService::board_configuration`] | |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/cards` | GET | [`boards::IBoardService::column_cards`] | |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/new` | GET | [`projects::IProjectService::write_context`] | `creation_column` |
//! | `/projects/{p}/boards/{id}/moves` | POST | [`boards::IBoardService::move_card`] | `card_places` |
//! | `/projects/{p}/boards/{id}/columns/{column_id}/order` | PUT | [`boards::IBoardService::reorder_column`] | |
//! | `/projects/{p}/gantt` | GET | [`views::IViewService::gantt`] | `filter_options` |
//! | `/projects/{p}/audit` | GET | [`audit::IAuditService::project_audit`] | |
//! | `/users/{id}` | GET | [`identity::IIdentityService::user_card`] | |
//! | `/users/{id}/photo` | GET | [`identity::IIdentityService::user_photo`] | |
//! | `/profile` | GET | [`identity::IIdentityService::own_profile`] | |
//! | `/profile` | PATCH | [`identity::IIdentityService::update_own_profile`] | |
//! | `/profile/edit` | GET | [`identity::IIdentityService::own_profile`] | |
//! | `/profile/photo` | PUT | [`identity::IIdentityService::set_own_photo`] | |
//! | `/profile/photo` | DELETE | [`identity::IIdentityService::remove_own_photo`] | |
//! | `/tokens` | GET | [`authentication::IAuthenticationService::list_tokens`] | |
//! | `/tokens` | POST | [`authentication::IAuthenticationService::issue_token`] | |
//! | `/tokens/new` | GET | [`authentication::IAuthenticationService::token_issue_choices`] | |
//! | `/tokens/{id}/revoke` | POST | [`authentication::IAuthenticationService::revoke_token`] | |
//! | `/admin/projects` | GET | [`projects::IProjectService::administered_projects`] (by name) | |
//! | `/admin/projects` | POST | [`projects::IProjectService::create_project`] | |
//! | `/admin/new-project` | GET | [`projects::IProjectService::new_project_form`] | |
//! | `/admin/projects/{p}` | GET | [`projects::IProjectService::administered_project`] | `list_members`, `project_context` |
//! | `/admin/projects/{p}` | DELETE | [`projects::IProjectService::delete_project`] | |
//! | `/admin/user-search` | GET | [`access::IAccessService::search_users`] | |
//! | `/admin/users` | GET | [`identity::IIdentityService::list_users`] | |
//! | `/admin/users/{id}` | GET | [`identity::IIdentityService::user_profile`] | |
//! | `/admin/users/{id}` | PATCH | [`identity::IIdentityService::update_user_profile`] | |
//! | `/admin/users/{id}/edit` | GET | [`identity::IIdentityService::user_profile`] | |
//! | `/admin/users/{id}/photo` | PUT | [`identity::IIdentityService::set_user_photo`] | |
//! | `/admin/users/{id}/photo` | DELETE | [`identity::IIdentityService::remove_user_photo`] | |
//! | `/admin/users/{id}/deactivate` | POST | [`identity::IIdentityService::deactivate_user`] | |
//! | `/admin/users/{id}/reactivate` | POST | [`identity::IIdentityService::reactivate_user`] | |
//! | `/admin/users/{id}/admin` | PUT | [`access::IAccessService::grant_admin`] | |
//! | `/admin/users/{id}/admin` | DELETE | [`access::IAccessService::remove_admin`] | |
//! | `/admin/audit` | GET | [`audit::IAuditService::platform_audit`] | |
//! | `/auth/login` | GET | [`identity::IIdentityService::login_start`] | |
//! | `/auth/callback` | GET | [`identity::IIdentityService::login_callback`] | |
//! | `/auth/logout` | POST | [`authentication::IAuthenticationService::logout`] | |
//!
//! # Maintenance
//!
//! `planner-server` calls [`maintenance::IMaintenanceService::startup`] before the listener,
//! awaits [`maintenance::IMaintenanceService::instance_guard_lost`], and schedules
//! [`maintenance::IMaintenanceService::purge_sessions`] and
//! [`maintenance::IMaintenanceService::sweep_photos`] (architecture.md, Startup sequence;
//! Periodic tasks; A10).
//!
//! [`Caller`]: crate::caller::Caller

pub mod access;
pub mod audit;
pub mod authentication;
pub mod boards;
pub mod comments;
pub mod identity;
pub mod maintenance;
pub mod projects;
pub mod registry;
pub mod releases;
pub mod sprints;
pub mod tags;
pub mod views;
pub mod work_items;
