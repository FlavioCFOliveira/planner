//! The list of every template struct with a fixture, shared by the render tests, which
//! snapshot each on its three fixtures, and by the allocation test, which counts the
//! allocations of each on its typical fixture (testing.md T9).
//!
//! [`every_template!`](crate::every_template) passes the list to `$callback`, a macro taking
//! `name, text => |w| template;` items, where `text` marks a struct with a text field and `w`
//! is a `&World`. Paths are written from `t`, which the calling file binds with
//! `use planner_web::templates as t;`.

/// Passes the list of every template struct with a fixture to `$callback`.
#[macro_export]
macro_rules! every_template {
    ($callback:ident) => {
        $callback! {
            layout, true => |w| t::layout::Layout { caller: &w.caller };
            nav_project, false => |w| t::layout::NavProject { project: &w.project, section: "tags" };
            error_page, false => |w| t::layout::ErrorPage {
                status: w.error_status,
                heading: w.error_heading,
                message: w.error_message,
                fields: &w.error_fields,
                code: w.error_code,
                requirement: w.error_requirement,
                request_id: $crate::common::REQUEST_ID,
            };
            error_fragment, false => |w| t::layout::ErrorFragment {
                status: w.error_status,
                heading: w.error_heading,
                message: w.error_message,
                fields: &w.error_fields,
                code: w.error_code,
                requirement: w.error_requirement,
                request_id: $crate::common::REQUEST_ID,
            };
            profile_page, true => |w| t::identity::ProfilePage { caller: &w.caller, profile: &w.profile, base: w.profile_path };
            profile_fragment, true => |w| t::identity::ProfileFragment { profile: &w.profile, base: w.profile_path };
            profile_form, true => |w| t::identity::ProfileForm { profile: &w.profile, base: w.profile_path, csrf_token: $crate::common::CSRF };
            photo_fragment, false => |w| t::identity::PhotoFragment { profile: &w.profile, base: w.profile_path, csrf_token: $crate::common::CSRF, own: w.profile.user.id == w.caller.user.id };
            user_card, false => |w| t::identity::UserCardFragment { card: &w.user_card };
            projects, true => |w| t::projects::Projects { caller: &w.caller, list: &w.projects, at: $crate::common::at(&w.projects.page, w.order) };
            project_page, true => |w| t::projects::ProjectPage { caller: &w.caller, project: &w.project, settings: &w.settings, overview: &w.overview };
            project_desc, true => |w| t::projects::ProjectDesc { project: &w.project, settings: &w.settings, place: t::projects::DescPlace::Overview };
            project_desc_admin, true => |w| t::projects::ProjectDesc { project: &w.project, settings: &w.settings, place: t::projects::DescPlace::Administration };
            project_desc_dialog, true => |w| t::projects::ProjectDescDialog { project: &w.project, settings: &w.settings, csrf_token: $crate::common::CSRF };
            project_desc_form, true => |w| t::projects::ProjectDescForm { project: &w.project, settings: &w.settings, csrf_token: $crate::common::CSRF };
            members, true => |w| t::projects::Members { caller: &w.caller, project: &w.project, list: &w.members, at: $crate::common::at(&w.members.page, w.order) };
            member_add_dialog, false => |w| t::projects::MemberAddDialog { project: &w.project, csrf_token: $crate::common::CSRF };
            member_dialog, false => |w| t::projects::MemberDialog { project: &w.project, member: &w.member, csrf_token: $crate::common::CSRF };
            user_search, true => |w| t::projects::UserSearch {
                result: &w.search,
                field: if w.search_multiple { t::admin::OWNER_FIELD } else { "user" },
                form: if w.search_multiple { t::admin::PROJECT_ADD_FORM } else { t::projects::MEMBER_ADD_FORM },
                multiple: w.search_multiple,
            };
            wi_list, true => |w| t::work_items::WorkItemList {
                caller: &w.caller,
                project: &w.project,
                rows: &w.wi_rows, at: $crate::common::at(&w.wi_rows.page, w.order),
            };
            wi_bulk, true => |w| t::work_items::WorkItemBulk {
                project: &w.project,
                assignees: &w.assignee_options,
                options: &w.bulk_options,
                tags: &w.tag_options,
            };
            wi_bulk_fields, false => |w| t::work_items::WorkItemBulkFields { fields: &w.bulk_fields };
            wi_bulk_parents, true => |w| t::work_items::WorkItemBulkParents { found: &w.parents };
            wi_bulk_result, true => |w| t::work_items::WorkItemBulkResult { project: &w.project.name, result: &w.bulk_result, request_id: $crate::common::REQUEST_ID };
            wi_row_body, true => |w| t::work_items::WorkItemRowBody { project: &w.project, row: &w.wi_row, filter: &w.wi_filter, order: w.order, limit: None, oob: true, place: t::work_items::RowPlace::LIST };
            wi_detail, true => |w| t::work_items::WorkItemDetailPage {
                caller: &w.caller,
                project: &w.project,
                page: &w.page,
                children: &w.children,
                children_at: $crate::common::children_at(&w.children),
                activity: $crate::common::activity(w),
                choices: $crate::common::panel_choices(w),
            };
            wi_form, false => |w| t::work_items::WorkItemForm {
                options: &w.creation,
                csrf_token: $crate::common::CSRF,
            };
            wi_links, true => |w| t::work_items::WorkItemLinks { project: &w.project, page: &w.page };
            wi_links_form, false => |w| t::work_items::WorkItemLinksForm {
                project: &w.project,
                wiid: w.detail.item.id,
                can_block: w.detail.can_block,
                csrf_token: $crate::common::CSRF,
            };
            wi_links_results, true => |w| t::work_items::WorkItemLinksResults {
                project: &w.project,
                wiid: w.detail.item.id.get(),
                role: planner_business_contracts::dto::LinkRole::BlockedBy,
                found: &w.links,
            };
            wi_activity, true => |w| t::activity::ActivitySection {
                project: &w.project,
                wiid: w.detail.item.id,
                activity: $crate::common::activity(w),
                csrf_token: $crate::common::CSRF,
            };
            wi_panel, true => |w| t::work_items::WorkItemPanel {
                project: &w.project,
                view: &w.panel,
                choices: $crate::common::panel_choices(w),
                csrf_token: $crate::common::CSRF,
            };
            wi_panel_main, true => |w| t::work_items::WorkItemPanelMain { project: &w.project, view: &w.panel, edit: false, place: t::work_items::PanelPlace::Drawer, csrf_token: $crate::common::CSRF };
            wi_panel_main_edit, true => |w| t::work_items::WorkItemPanelMain { project: &w.project, view: &w.panel, edit: true, place: t::work_items::PanelPlace::Drawer, csrf_token: $crate::common::CSRF };
            wi_page_main, true => |w| t::work_items::WorkItemPanelMain { project: &w.project, view: &w.panel, edit: false, place: t::work_items::PanelPlace::of_page(&w.page), csrf_token: $crate::common::CSRF };
            wi_page_main_edit, true => |w| t::work_items::WorkItemPanelMain { project: &w.project, view: &w.panel, edit: true, place: t::work_items::PanelPlace::of_page(&w.page), csrf_token: $crate::common::CSRF };
            wi_panel_field, true => |w| t::work_items::WorkItemPanelField {
                project: &w.project,
                view: &w.panel,
                section: t::work_items::PanelSection::Parent,
                edit: false,
                oob_parent: true,
                place: t::work_items::PanelPlace::Drawer,
                choices: None,
                csrf_token: $crate::common::CSRF,
            };
            wi_panel_field_edit, false => |w| t::work_items::WorkItemPanelField {
                project: &w.project,
                view: &w.panel,
                section: t::work_items::PanelSection::PlanEnd,
                edit: true,
                oob_parent: false,
                place: t::work_items::PanelPlace::Drawer,
                choices: None,
                csrf_token: $crate::common::CSRF,
            };
            wi_panel_tags, false => |w| t::work_items::WorkItemPanelTags { tags: &w.panel.detail.tags };
            comments_drawer, true => |w| t::comments::Comments { project: &w.project, wiid: w.detail.item.id, page: &w.comments, number: $crate::common::number(&w.comments), limit: None };
            comment, true => |w| t::comments::CommentFragment { project: &w.project, view: &w.comment_view, at: $crate::common::activity(w).comments_at(), photo: w.variant == $crate::common::Variant::Typical };
            comment_drawer, true => |w| t::comments::CommentFragment { project: &w.project, view: &w.comment_view, at: t::comments::CommentsAt::Drawer { page: $crate::common::number(&w.comments), limit: None }, photo: false };
            comment_form, false => |w| t::comments::CommentForm { project: &w.project, wiid: w.detail.item.id, drawer: false, limit: None, csrf_token: $crate::common::CSRF };
            comment_form_drawer, false => |w| t::comments::CommentForm { project: &w.project, wiid: w.detail.item.id, drawer: true, limit: None, csrf_token: $crate::common::CSRF };
            comment_edit_drawer, true => |w| t::comments::CommentEdit { project: &w.project, view: &w.comment_view, at: t::comments::CommentsAt::Drawer { page: $crate::common::number(&w.comments), limit: None }, csrf_token: $crate::common::CSRF };
            comment_edit, true => |w| t::comments::CommentEdit { project: &w.project, view: &w.comment_view, at: $crate::common::activity(w).comments_at(), csrf_token: $crate::common::CSRF };
            boards, true => |w| t::boards::BoardsPage { caller: &w.caller, project: &w.project, list: &w.boards, at: $crate::common::at(&w.boards.page, w.order) };
            board, true => |w| t::boards::BoardPage {
                caller: &w.caller,
                project: &w.project,
                board: &w.board_view,
            };
            card, true => |w| t::boards::CardFragment { project: &w.project, card: &w.card, board_id: w.board_view.id.get(), column_id: w.board_view.columns[0].id.get(), column_tag: t::boards::ColumnTag::of(&w.board_view.columns[0]), filter: &w.board_view.filter, can_move: w.board_view.can_move };
            column_cards, true => |w| t::boards::ColumnCards {
                project: &w.project,
                board_id: w.board_view.id.get(),
                column_id: w.board_view.columns[0].id.get(),
                column_tag: t::boards::ColumnTag::of(&w.board_view.columns[0]),
                page: &w.column_cards,
                filter: &w.board_view.filter, following: false, can_move: w.board_view.can_move,
            };
            card_places, true => |w| t::boards::CardPlaces { project: &w.project, board_id: w.board_view.id.get(), places: &w.places };
            column_order, false => |w| t::boards::ColumnOrder { columns: &w.board.columns };
            column_header, false => |w| t::boards::ColumnHeader {
                project: &w.project,
                board_id: w.board_view.id.get(),
                column: w.board_view.columns.iter().find(|c| c.tag.is_some()).unwrap_or(&w.board_view.columns[0]),
            };
            card_body, true => |w| t::boards::CardBody {
                project: &w.project,
                board_id: w.board_view.id.get(),
                body_column: None,
                column_tag: t::boards::ColumnTag::default(),
                card: &w.card,
                filter: &w.board_view.filter,
                oob: true,
            };
            board_switcher, true => |w| t::boards::BoardSwitcherItems {
                project_name: &w.project.name,
                switcher: &w.board_view.switcher,
                current: Some(w.board_view.id.get()),
                query: &w.board_query,
            };
            column_new, false => |w| t::boards::ColumnNew { project: &w.project, board: &w.board, tags: &w.board_tags, csrf_token: $crate::common::CSRF };
            column_item_new, false => |w| t::boards::ColumnItemNew {
                project: &w.project,
                column: w.board.columns.iter().find(|c| c.tag.is_some()).unwrap_or(&w.board.columns[0]),
                kinds: &planner_domain::enums::WorkItemKind::ALL,
                csrf_token: $crate::common::CSRF,
            };
            filter_values, false => |w| t::filter_bar::FilterValues {
                suggestions: &w.suggestions,
            };
            board_new, false => |w| t::boards::BoardNew { project: &w.project, tags: &w.new_board_tags, csrf_token: $crate::common::CSRF };
            board_config, true => |w| t::boards::BoardConfig { project: &w.project, board: &w.board, tags: &w.board_tags, csrf_token: $crate::common::CSRF };
            gantt, true => |w| t::gantt::GanttPage {
                caller: &w.caller,
                project: &w.project,
                view: &w.gantt,
                options: &w.options,
                filters: w.gantt_filters,
            };
            sprints, true => |w| t::planning::SprintsPage { caller: &w.caller, project: &w.project, list: &w.sprints, at: $crate::common::at(&w.sprints.page, w.order) };
            sprint_page, true => |w| t::planning::SprintPage { caller: &w.caller, project: &w.project, view: &w.sprint_view, section: $crate::common::planning_section(&w.project, planner_business_contracts::dto::PlanningTarget::Sprint(w.sprint_view.sprint.id), &w.planning_items) };
            sprint, true => |w| t::planning::SprintFragment { project: &w.project, view: &w.sprint_view, csrf_token: $crate::common::CSRF };
            sprint_form, true => |w| t::planning::SprintForm { project: &w.project, sprint: &w.sprint_view.sprint, csrf_token: $crate::common::CSRF };
            sprint_dialog, true => |w| t::planning::SprintDialog { project: &w.project, sprint: w.edited_sprint.as_ref(), csrf_token: $crate::common::CSRF };
            releases, true => |w| t::planning::ReleasesPage { caller: &w.caller, project: &w.project, list: &w.releases, at: $crate::common::at(&w.releases.page, w.order) };
            release_page, true => |w| t::planning::ReleasePage { caller: &w.caller, project: &w.project, view: &w.release_view, section: $crate::common::planning_section(&w.project, planner_business_contracts::dto::PlanningTarget::Release(w.release_view.release.id), &w.planning_items) };
            release, true => |w| t::planning::ReleaseFragment { project: &w.project, view: &w.release_view, csrf_token: $crate::common::CSRF };
            release_form, true => |w| t::planning::ReleaseForm { project: &w.project, release: &w.release_view.release, csrf_token: $crate::common::CSRF };
            release_dialog, true => |w| t::planning::ReleaseDialog { project: &w.project, release: w.edited_release.as_ref(), csrf_token: $crate::common::CSRF };
            project_audit, true => |w| t::audit::ProjectAuditPage {
                caller: &w.caller,
                project: Some(&w.project),
                list: &w.project_audit, at: $crate::common::at(&w.project_audit.page, w.order),
            };
            platform_audit, true => |w| t::audit::PlatformAuditPage {
                caller: &w.caller,
                project: None,
                list: &w.platform_audit, at: $crate::common::at(&w.platform_audit.page, w.order),
            };
            tags, true => |w| t::tags::TagsPage { caller: &w.caller, project: &w.project, list: &w.tags, at: $crate::common::at(&w.tags.page, w.order) };
            tag_row, true => |w| t::tags::TagRow { project: &w.project, tag: &w.tag };
            tag_matches, false => |w| t::tags::TagMatches { tags: &w.tag_options.tags };
            tag_dialog, true => |w| t::tags::TagDialog { project: &w.project, tag: w.edited_tag.as_ref(), csrf_token: $crate::common::CSRF };
            admin_projects, true => |w| t::admin::AdminProjectsPage { caller: &w.caller, list: &w.administered, at: $crate::common::at(&w.administered.page, w.order) };
            admin_project, true => |w| t::admin::AdminProjectPage {
                caller: &w.caller,
                project: &w.project,
                id: planner_domain::ids::ProjectId::new(5),
                settings: &w.settings,
                list: &w.members,
                at: $crate::common::at(&w.members.page, w.order),
            };
            admin_users, true => |w| t::admin::AdminUsersPage { caller: &w.caller, list: &w.admin_users, at: $crate::common::at(&w.admin_users.page, w.order) };
            tokens, true => |w| t::tokens::TokensPage { caller: &w.caller, page: &w.tokens, at: $crate::common::at(&w.tokens, w.order) };
            oauth_consent, true => |w| t::oauth::ConsentPage { view: &w.consent, csrf_token: $crate::common::CSRF };
            oauth_handback, false => |_w| t::oauth::HandBackPage { location: $crate::common::HAND_BACK };
            oauth_code, false => |_w| t::oauth::CodePage { value: $crate::common::LOGIN_CODE };
            oauth_result, false => |_w| t::oauth::LoginResultPage::new(t::oauth::LoginOutcome::Authorized, "Ab3dEf6hIj9kLm2nOp5qRs8t");
        }
    };
}
