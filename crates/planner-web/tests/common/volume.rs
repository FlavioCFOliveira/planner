//! Page fixtures at the volumes of NFR-PERF-001 and NFR-PERF-005, for the render benchmarks
//! and the allocation test (task #68; testing.md T9).
//!
//! Built as the fixtures of [`super::World`]: domain values from test code, outputs directly.
//! The seven pages: a Work Item list of 200 rows (one page of the list, W3 maximum), a Work Item
//! detail with 100 comments, a board of 6 columns × 50 cards, a Gantt chart of 10,000 rows
//! (every Work Item of a project), 50 Sprints and 20 Releases, an audit page of 200 entries,
//! a project list of 500 projects, and the Overview page with its totals of every kind, 10
//! rows of My work, an active Sprint and 5 open Issues.

use planner_business_contracts::dto::{
    ActiveSprint, ActivityItem, ActivityNames, AssigneeOptions, AuditEntryView, AuditListView,
    BoardCardView, BoardView, CallerContext, CommentView, FilterOptions, GanttRow, GanttView,
    MyWork, OpenIssues, OverviewSprint, PlanningItem, ProjectContext, ProjectListView,
    ProjectOverview, ProjectSettingsView, ProjectSwitcher, ReadableProject, ReleaseOption,
    ResultPage, SprintOption, SprintTime, TagOptions, WorkItemActivityView, WorkItemDetail,
    WorkItemPageView, WorkItemPanelView, WorkItemRowView, WorkItemRowsView,
};
use planner_domain::entities::{Board, Tag, WorkItem};
use planner_domain::enums::{AuditAction, ProjectAuditEntity, Role, SprintState, WorkItemKind};
use planner_domain::ids::{ReleaseId, SprintId};
use planner_domain::values::DeviceId;
use planner_web::templates::gantt::GanttFilters;
use planner_web::templates::layout::{PageCaller, SwitcherView};

use super::{
    CSRF, Wi, audit_entry, audit_list, axis, board, board_view, comment, date, datetime,
    datetime_ms, device, gantt_release, gantt_row, gantt_sprint, history, name200, paged,
    photo_version, progress, project_list, project_name, span, sprint, tag, user, whole, wid,
};

/// Days of the Gantt axis: two years.
pub const GANTT_DAYS: u32 = 730;

/// The owned outputs of the seven benchmark pages.
#[derive(Debug)]
pub struct Volume {
    pub caller: PageCaller,
    pub project: ProjectContext,
    pub options: FilterOptions,
    /// 200 Work Items.
    pub wi_rows: WorkItemRowsView,
    pub assignees: AssigneeOptions,
    pub page: WorkItemPageView,
    pub children: ResultPage<WorkItemRowView>,
    /// 100 comments.
    pub activity: WorkItemActivityView,
    pub tags: TagOptions,
    /// 6 columns × 50 cards.
    pub board: BoardView,
    /// 10,000 rows, 50 Sprints, 20 Releases.
    pub gantt: GanttView,
    pub gantt_filters: GanttFilters,
    /// 200 entries.
    pub audit: AuditListView<ProjectAuditEntity>,
    /// 500 projects.
    pub projects: ProjectListView,
    /// The Overview description.
    pub settings: ProjectSettingsView,
    /// 10,000 open Work Items.
    pub overview: ProjectOverview,
}

/// A realistic title of about 50 characters for the Work Item `id`.
fn wi_title(id: u32) -> String {
    format!("Work Item {id}: implement the feature end to end")
}

fn work_item(id: u32) -> WorkItem {
    let title = wi_title(id);
    let closed = id.is_multiple_of(3);
    Wi {
        id,
        kind: WorkItemKind::Task,
        title: &title,
        desc: "Implement, test and document the change.",
        parent: Some((1, WorkItemKind::UserStory)),
        planstart: Some(date(2026, 1, 5)),
        planend: Some(date(2026, 1, 16)),
        starteddt: Some(datetime_ms((2026, 1, 5), (9, 0, 0), 0)),
        closeddt: closed.then(|| datetime_ms((2026, 1, 15), (17, 30, 0), 0)),
        sprint: Some(u16::try_from(id % 50 + 1).expect("sprint")),
        release: Some(u16::try_from(id % 20 + 1).expect("release")),
    }
    .build()
}

impl Volume {
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "fixture data: one field per output")]
    pub fn new() -> Self {
        let mut v = Self::outputs();
        // The switcher of a project page of a platform with the 500 projects (NFR-PERF-001):
        // every page renders the whole project list in its switcher (architecture.md A19).
        v.caller.switcher = Some(SwitcherView {
            list: ProjectSwitcher {
                projects: v.projects.page.items.clone(),
                current: Some(v.project.name.clone()),
            },
            target: "/workitems",
            project_page: true,
        });
        v
    }

    #[allow(clippy::too_many_lines, reason = "fixture data: one field per output")]
    fn outputs() -> Self {
        let tags: Vec<Tag> = (1..=4_u16)
            .map(|i| tag(i, &format!("state-{i}"), None, Some(0x0033_6699), None))
            .collect();
        let card_page = paged(
            (1..=50)
                .map(|i| BoardCardView {
                    item: work_item(i),
                    assignee: None,
                    tags: vec![tags[usize::try_from(i % 4).expect("index")].clone()],
                    assignee_has_photo: false,
                    sprint: None,
                    release: None,
                    overdue: false,
                    open_blockers: 0,
                    children: None,
                })
                .collect(),
            1_000,
            1,
        );
        let board_entity: Board = board(1, "Delivery", &tags, 1);
        let text =
            "The change is implemented as agreed; the tests pass and the documentation is updated.";
        let kinds = planner_web::templates::comments::COMMENT_KINDS;
        Self {
            caller: PageCaller::new(CallerContext {
                user: user(2, Some("Ana Silva")),
                photo: Some(photo_version()),
                is_admin: false,
                csrf_token: CSRF.to_owned(),
            }),
            project: ProjectContext {
                name: project_name("demo"),
                role: Some(Role::Member),
                can_write: true,
                can_manage_settings: false,
            },
            options: FilterOptions {
                sprints: (1..=50)
                    .map(|i| SprintOption {
                        id: SprintId::new(i),
                        name: name200(&format!("Sprint {i}")),
                    })
                    .collect(),
                releases: (1..=20)
                    .map(|i| ReleaseOption {
                        id: ReleaseId::new(i),
                        name: name200(&format!("1.{i}.0")),
                    })
                    .collect(),
                assignees: Vec::new(),
            },
            wi_rows: WorkItemRowsView {
                page: paged(
                    (1..=200_u32)
                        .map(|i| WorkItemRowView {
                            assignee: Some(user(2 + i % 5, Some("Rui Costa"))),
                            tags: vec![tags[usize::try_from(i % 4).expect("index")].clone()],
                            sprint: Some(SprintOption {
                                id: SprintId::new(u16::try_from(i % 50 + 1).expect("sprint")),
                                name: name200(&format!("Sprint {}", i % 50 + 1)),
                            }),
                            ..crate::common::row(work_item(i))
                        })
                        .collect(),
                    1_000,
                    1,
                ),
                filter: planner_business_contracts::dto::AppliedFilter::default(),
                open: 700,
                closed: 300,
                all: 1_000,
                empty: None,
            },
            assignees: AssigneeOptions {
                members: (2..=6).map(|i| user(i, Some("Rui Costa"))).collect(),
            },
            page: WorkItemPageView {
                blocked_by: vec![crate::common::row(work_item(7))],
                ..crate::common::bare_page(WorkItemPanelView {
                    detail: WorkItemDetail {
                        item: work_item(1),
                        assignee: None,
                        tags: tags.clone(),
                        blocked_by: vec![wid(7)],
                        blocks: Vec::new(),
                        can_close: true,
                        can_reopen: false,
                        can_block: false,
                    },
                    parent: None,
                    sprint: None,
                    release: None,
                    open_blockers: 1,
                    children: Some(crate::common::progress(3, 10)),
                    assignee_assignable: false,
                })
            },
            children: whole((2..=11).map(|i| crate::common::row(work_item(i))).collect()),
            settings: ProjectSettingsView {
                name: project_name("demo"),
                desc: Some(
                    planner_domain::values::LongText::new(
                        "The planner project: planning to release.",
                    )
                    .expect("desc"),
                ),
            },
            overview: overview(&tags),
            activity: WorkItemActivityView {
                page: paged(
                    (1..=100_u32)
                        .map(|i| {
                            ActivityItem::Comment(CommentView {
                                comment: comment(
                                    i,
                                    1,
                                    kinds[usize::try_from(i).expect("index") % kinds.len()].0,
                                    text,
                                    2 + i % 5,
                                    (i.is_multiple_of(4)).then(|| datetime(2026, 12, 1, 8, 0, 0)),
                                ),
                                author: user(
                                    2 + i % 5,
                                    (!i.is_multiple_of(7)).then_some("Rui Costa"),
                                ),
                                can_edit: i.is_multiple_of(5),
                                can_delete: i.is_multiple_of(5),
                            })
                        })
                        .collect(),
                    1_000,
                    1,
                ),
                comments: 1_000,
                changes: 0,
                all: 1_000,
                names: ActivityNames::default(),
            },
            board: board_view(&board_entity, &tags, &card_page, true),
            tags: TagOptions { tags },
            gantt: gantt(),
            gantt_filters: GanttFilters::default(),
            audit: audit_list(paged(
                (1..=200_u32)
                    .map(|i| AuditEntryView {
                        entry: audit_entry(
                            i,
                            2 + i % 5,
                            if i.is_multiple_of(2) {
                                DeviceId::Gui
                            } else {
                                DeviceId::Device(device())
                            },
                            [
                                AuditAction::Create,
                                AuditAction::Modify,
                                AuditAction::Delete,
                            ][usize::try_from(i % 3).expect("index")],
                            ProjectAuditEntity::WorkItem,
                            i,
                        ),
                        user: user(2 + i % 5, Some("Rui Costa")),
                    })
                    .collect(),
                1_000,
                1,
            )),
            projects: project_list(whole(
                (0..500)
                    .map(|i| ReadableProject {
                        name: project_name(&format!("project_{i:03}")),
                        role: Some([Role::Owner, Role::Member, Role::Viewer][i % 3]),
                    })
                    .collect(),
            )),
        }
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self::new()
    }
}

/// 10,000 rows over [`GANTT_DAYS`] days, each with a planned bar and a history bar (every
/// fifth open, every seventh inverted), 50 two-week Sprints and 20 Releases.
fn gantt() -> GanttView {
    let rows = (1..=10_000_u32)
        .map(|id| {
            let start = id % (GANTT_DAYS - 30);
            let title = wi_title(id);
            GanttRow {
                plan: Some(span(start, start + 10, id.is_multiple_of(7))),
                history: Some(history(
                    start + 1,
                    start + 12,
                    id.is_multiple_of(7),
                    id.is_multiple_of(5),
                )),
                ..gantt_row(id, &title)
            }
        })
        .collect();
    GanttView {
        sprint: None,
        release: None,
        axis: Some(axis(date(2026, 1, 1), GANTT_DAYS)),
        rows,
        sprints: (0..50_u16)
            .map(|i| {
                let from = u32::from(i) * 14;
                gantt_sprint(
                    i + 1,
                    &format!("Sprint {}", i + 1),
                    span(from, from + 13, false),
                )
            })
            .collect(),
        releases: (0..20_u16)
            .map(|i| {
                let day = u32::from(i) * 36;
                gantt_release(
                    i + 1,
                    &format!("1.{}.0", i + 1),
                    Some(day),
                    (i.is_multiple_of(2)).then_some(day + 2),
                )
            })
            .collect(),
    }
}

/// The Overview page with each block at the most it lists.
fn overview(tags: &[Tag]) -> ProjectOverview {
    ProjectOverview {
        totals: crate::common::maximal_totals(),
        my_work: Some(MyWork {
            rows: (1..=10_u32)
                .map(|i| WorkItemRowView {
                    tags: tags.to_vec(),
                    overdue: true,
                    open_blockers: i,
                    ..crate::common::row(work_item(i))
                })
                .collect(),
            total: 1_000,
            overdue: 100,
            unassigned: None,
        }),
        sprint: OverviewSprint::Active(ActiveSprint {
            sprint: sprint(
                1,
                "Sprint 1",
                Some("Members can sign in."),
                date(2026, 12, 1),
                date(2026, 12, 14),
                SprintState::Active,
            ),
            time: SprintTime::Left(5),
            progress: Some(progress(100, 1_000)),
            unstarted: 500,
            ongoing: 400,
            completed: 100,
        }),
        issues: OpenIssues {
            items: (1..=5_u32)
                .map(|i| PlanningItem {
                    id: wid(i),
                    kind: WorkItemKind::Issue,
                    title: crate::common::title(&wi_title(i)),
                    assignee: Some(user(2, Some("Rui Costa"))),
                })
                .collect(),
            total: 1_000,
        },
    }
}

/// Calls `$visit!(name, &template)` for each of the seven pages of `$volume`, in the order of
/// task #68 (Work Item list, Work Item detail, board, Gantt chart, audit page, project list),
/// then the Overview page of task #196.
#[macro_export]
macro_rules! for_each_page {
    ($volume:expr, $visit:ident) => {{
        let v = &$volume;
        $visit!(
            "wi_list_200",
            &planner_web::templates::work_items::WorkItemList {
                caller: &v.caller,
                project: &v.project,
                rows: &v.wi_rows,
                at: planner_web::templates::pagination::ListAt::FIRST,
            }
        );
        $visit!(
            "wi_detail_100_comments",
            &planner_web::templates::work_items::WorkItemDetailPage {
                caller: &v.caller,
                project: &v.project,
                page: &v.page,
                children: &v.children,
                children_at: planner_web::templates::work_items::ChildrenAt::FIRST,
                activity: planner_web::templates::activity::Activity::new(
                    &v.project.name,
                    v.page.panel.detail.item.id,
                    &v.activity,
                    planner_web::templates::work_items::ChildrenAt::FIRST,
                    planner_web::templates::activity::ActivityAt::FIRST,
                ),
                choices: Some(planner_web::templates::work_items::PanelChoices {
                    assignees: &v.assignees,
                    options: &v.options,
                    tags: &v.tags,
                }),
            }
        );
        $visit!(
            "board_6x50",
            &planner_web::templates::boards::BoardPage {
                caller: &v.caller,
                project: &v.project,
                board: &v.board,
            }
        );
        $visit!(
            "gantt_10000_rows",
            &planner_web::templates::gantt::GanttPage {
                caller: &v.caller,
                project: &v.project,
                view: &v.gantt,
                options: &v.options,
                filters: v.gantt_filters,
            }
        );
        $visit!(
            "audit_200",
            &planner_web::templates::audit::ProjectAuditPage {
                caller: &v.caller,
                project: Some(&v.project),
                list: &v.audit,
                at: planner_web::templates::pagination::ListAt::FIRST,
            }
        );
        $visit!(
            "projects_500",
            &planner_web::templates::projects::Projects {
                caller: &v.caller,
                list: &v.projects,
                at: planner_web::templates::pagination::ListAt::FIRST,
            }
        );
        $visit!(
            "overview",
            &planner_web::templates::projects::ProjectPage {
                caller: &v.caller,
                project: &v.project,
                settings: &v.settings,
                overview: &v.overview,
            }
        );
    }};
}
