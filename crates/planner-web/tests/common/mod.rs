//! Fixtures of the WEBSITE render tests, benchmarks and allocation test (testing.md T9).
//!
//! Domain values are built here from test code and the output types directly (task #66): no
//! service, clock or database is involved, so every render is deterministic. Each [`World`]
//! holds the owned outputs one template variant borrows: [`Variant::Empty`] (no optional
//! value, empty lists, every flag false, a nameless user), [`Variant::Typical`] (a `member` of
//! an ordinary project) and [`Variant::Maximal`] (200-code-point texts carrying an HTML
//! payload, the fifteen comment kinds, closed and inverted cases, a closed Sprint, a released
//! Release, a board with 50 tag columns, a nameless user, every flag true).

#![allow(
    dead_code,
    reason = "each test binary and the benchmark use a different subset of the fixtures"
)]

pub mod every_template;
pub mod volume;

use planner_business_contracts::dto::{
    ActiveSprint, ActivityItem, ActivityNames, AdminUserView, AdministeredProject,
    AdministeredProjectListView, AppliedFilter, AppliedToken, AssigneeOptions, AuditEntryView,
    AuditListView, AuthorizeRequest, BoardCardView, BoardColumnSummary, BoardColumnView,
    BoardListView, BoardRef, BoardSummary, BoardSwitcher, BoardTagOption, BoardTagOptions,
    BoardView, BulkEditChange, BulkEditFailure, BulkEditFields, BulkEditItem, BulkEditOptions,
    BulkEditParents, BulkEditRefusal, BulkEditResult, CallerContext, CardColumnView, CardPlace,
    CardPlacesView, ColumnName, CommentListView, CommentView, ConsentView, CreationOptions,
    EmptyList, EmptyPlanningList, FilterField, FilterOp, FilterOptions, FilterSuggestions,
    FilterValue, GanttAxis, GanttHistory, GanttLabel, GanttRelease, GanttRow, GanttSpan,
    GanttSprint, GanttView, KindCount, KindCounts, MemberListView, MyWork, OpenIssues,
    OverviewSprint, ParentTitle, PhotoVersion, PlanningItem, PlanningItems, PlanningTarget,
    ProfileView, Progress, ProjectContext, ProjectListView, ProjectMember, ProjectOverview,
    ProjectSettingsView, ProjectSwitcher, ReadableProject, ReleaseListView, ReleaseOption,
    ReleaseView, ResultPage, SpecialValue, SprintListView, SprintOption, SprintTime, SprintView,
    TagListView, TagOptions, TokenView, UserCard, UserListView, UserRef, UserSearchResult,
    Velocity, WorkItemActivityView, WorkItemCandidates, WorkItemDetail, WorkItemPageView,
    WorkItemPanelView, WorkItemRowView, WorkItemRowsView, WorkItemTotals, WorkItemView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, ErrorKind};
use planner_domain::entities::{
    AuditChange, AuditEntry, AuditValue, Board, Comment, ParentRef, Release, Sprint, Tag, WorkItem,
};
use planner_domain::enums::{
    AuditAction, BoardColumnKind, CommentKind, PlatformAuditEntity, ProjectAuditEntity, Role,
    SprintState, TagType, TokenKind, WorkItemKind,
};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ReleaseId, SprintId, TagId,
    TokenId, UserId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{
    CliDeviceId, Color, DeviceId, LongText, Name200, ProjectName, TagName, TagValue, Title,
    WipLimit,
};
use planner_web::templates::activity::{Activity, ActivityAt};
use planner_web::templates::gantt::GanttFilters;
use planner_web::templates::identity::ProfilePath;
use planner_web::templates::layout::{FieldError, PageCaller, SwitcherView};
use planner_web::templates::pagination::{ListAt, ListOrder};
use planner_web::templates::planning_items::PlanningSection;
use planner_web::templates::work_items::ChildrenAt;
use planner_web::templates::work_items::PanelChoices;
use time::{Date, Month, PrimitiveDateTime, Time};

/// The assignee token of a filter as the former assignee filter read it: a user id, or no
/// assignee (the helpers of the assignee filter tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssigneeInput {
    /// The Work Items of this user id.
    User(u32),
    /// The Work Items without assignee.
    Unassigned,
}

/// One applied token of `field` and `op` with `values`.
#[must_use]
pub fn token(field: FilterField, op: FilterOp, values: Vec<FilterValue>) -> AppliedToken {
    AppliedToken { field, op, values }
}

/// A board of the switcher.
#[must_use]
pub fn board_ref(id: u16, name: &str) -> BoardRef {
    BoardRef {
        id: BoardId::new(id),
        name: name200(name),
    }
}

/// The request id of the error fixtures (P7).
pub const REQUEST_ID: &str = "8f14e45f-ceea-467f-a8f1-9f2b3c1d0e7a";

/// The session's synchronizer token of every fixture (base64url).
pub const CSRF: &str = "dGVzdC1jc3JmLXRva2VuLWZvci10ZW1wbGF0ZXM";

/// Markup that must reach the output as text: it closes an attribute value and opens a script
/// (testing.md T9, escaping).
pub const XSS: &str = "\"'><script>alert(1)</script>";

/// The payload padded with a two-byte code point to exactly `chars` code points.
#[must_use]
pub fn payload(chars: usize) -> String {
    let mut text = String::from(XSS);
    let len = XSS.chars().count();
    text.extend(std::iter::repeat_n('é', chars.saturating_sub(len)));
    text
}

/// The three fixtures of every template struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Empty,
    Typical,
    Maximal,
}

impl Variant {
    pub const ALL: [Self; 3] = [Self::Empty, Self::Typical, Self::Maximal];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Typical => "typical",
            Self::Maximal => "maximal",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Value builders
// ---------------------------------------------------------------------------------------------

#[must_use]
pub fn date(year: i32, month: u8, day: u8) -> UtcDate {
    let month = Month::try_from(month).expect("fixture month");
    UtcDate::new(Date::from_calendar_date(year, month, day).expect("fixture date"))
}

#[must_use]
pub fn datetime(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> UtcDateTime {
    let time = Time::from_hms(hour, minute, second).expect("fixture time");
    UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date(year, month, day).get(), time))
        .expect("whole seconds")
}

/// A fixture millisecond date-time (FR-PLT-009): the WEBSITE shows it truncated to the second.
#[must_use]
pub fn datetime_ms(
    (year, month, day): (i32, u8, u8),
    (hour, minute, second): (u8, u8, u8),
    millisecond: u16,
) -> UtcDateTimeMs {
    let time = Time::from_hms_milli(hour, minute, second, millisecond).expect("fixture time");
    UtcDateTimeMs::from_millis(PrimitiveDateTime::new(date(year, month, day).get(), time))
        .expect("milliseconds")
}

#[must_use]
pub fn uid(id: u32) -> UserId {
    UserId::new(id).expect("fixture user id")
}

#[must_use]
pub fn wid(id: u32) -> WorkItemId {
    WorkItemId::new(id).expect("fixture work item id")
}

#[must_use]
pub fn user(id: u32, display: Option<&str>) -> UserRef {
    UserRef {
        id: uid(id),
        display: display.map(str::to_owned),
    }
}

#[must_use]
pub fn title(text: &str) -> Title {
    Title::new(text).expect("fixture title")
}

#[must_use]
pub fn name200(text: &str) -> Name200 {
    Name200::new(text).expect("fixture name")
}

#[must_use]
pub fn long(text: &str) -> LongText {
    LongText::new(text).expect("fixture text")
}

#[must_use]
pub fn project_name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("fixture project name")
}

#[must_use]
pub fn device() -> CliDeviceId {
    CliDeviceId::new("Ab3dEf6hIj9kLm2nOp5qRs8t").expect("fixture device id")
}

/// A tag: `name`, optional `value`, colour and description.
#[must_use]
pub fn tag(
    id: u16,
    name: &str,
    value: Option<&str>,
    color: Option<u32>,
    desc: Option<&str>,
) -> Tag {
    Tag {
        id: TagId::new(id),
        name: TagName::new(name).expect("fixture tag name"),
        value: value.map(|v| TagValue::new(v).expect("fixture tag value")),
        color: color.map(|c| Color::from_rgb(c).expect("fixture colour")),
        desc: desc.map(long),
    }
}

/// The fields of a Work Item fixture.
#[derive(Debug, Clone)]
pub struct Wi<'a> {
    pub id: u32,
    pub kind: WorkItemKind,
    pub title: &'a str,
    pub desc: &'a str,
    pub parent: Option<(u32, WorkItemKind)>,
    pub planstart: Option<UtcDate>,
    pub planend: Option<UtcDate>,
    pub starteddt: Option<UtcDateTimeMs>,
    pub closeddt: Option<UtcDateTimeMs>,
    pub sprint: Option<u16>,
    pub release: Option<u16>,
}

impl Wi<'_> {
    /// A Task with only the required fields.
    #[must_use]
    pub const fn minimal(id: u32, title: &str) -> Wi<'_> {
        Wi {
            id,
            kind: WorkItemKind::Task,
            title,
            desc: "To do.",
            parent: None,
            planstart: None,
            planend: None,
            starteddt: None,
            closeddt: None,
            sprint: None,
            release: None,
        }
    }

    #[must_use]
    pub fn build(&self) -> WorkItem {
        WorkItem::restore(
            wid(self.id),
            self.kind,
            title(self.title),
            long(self.desc),
            self.parent
                .map(|(id, kind)| ParentRef { id: wid(id), kind }),
            self.planstart,
            self.planend,
            self.starteddt,
            self.closeddt,
            self.sprint.map(SprintId::new),
            self.release.map(ReleaseId::new),
            None,
        )
    }
}

#[must_use]
pub fn sprint(
    id: u16,
    name: &str,
    goal: Option<&str>,
    start: UtcDate,
    end: UtcDate,
    state: SprintState,
) -> Sprint {
    Sprint::restore(
        SprintId::new(id),
        name200(name),
        goal.map(long),
        start,
        end,
        state,
    )
}

/// A Sprint with the flags the business layer derives for a writer (business-outputs.md).
#[must_use]
pub fn sprint_view(sprint: Sprint, can_write: bool) -> SprintView {
    let state = sprint.state();
    SprintView {
        can_edit: can_write && state != SprintState::Closed,
        can_activate: can_write && state == SprintState::Planned,
        can_close: can_write && state == SprintState::Active,
        can_delete: can_write && state != SprintState::Closed,
        sprint,
    }
}

#[must_use]
pub fn release(
    id: u16,
    name: &str,
    desc: Option<&str>,
    plandt: Option<UtcDate>,
    releaseddt: Option<UtcDate>,
) -> Release {
    Release::restore(
        ReleaseId::new(id),
        name200(name),
        desc.map(long),
        plandt,
        releaseddt,
    )
}

/// A Release with the flags the business layer derives for a writer (business-outputs.md).
#[must_use]
pub fn release_view(release: Release, can_write: bool) -> ReleaseView {
    let open = can_write && release.releaseddt().is_none();
    ReleaseView {
        release,
        can_edit: open,
        can_release: open,
        can_delete: open,
    }
}

#[must_use]
pub fn comment(
    id: u32,
    wiid: u32,
    kind: CommentKind,
    text: &str,
    author: u32,
    edited: Option<UtcDateTime>,
) -> Comment {
    Comment::restore(
        CommentId::new(id),
        wid(wiid),
        kind,
        long(text),
        uid(author),
        datetime(2026, 11, 30, 14, 5, 9),
        edited,
    )
}

/// A board with the tag columns of `tags`, in order; column ids from `first_column`.
#[must_use]
pub fn board(id: u16, name: &str, tags: &[Tag], first_column: u16) -> Board {
    let open = BoardColumnId::new(first_column);
    let columns = tags.iter().zip(0_u16..).map(|(t, i)| {
        (
            BoardColumnId::new(first_column + 1 + i),
            t.id,
            u8::try_from(i).expect("position"),
            None,
        )
    });
    let closed = BoardColumnId::new(first_column + 1 + u16::try_from(tags.len()).expect("len"));
    Board::restore(BoardId::new(id), name200(name), open, columns, closed).expect("fixture board")
}

/// The [`BoardSummary`] of `board`, each tag column carrying its tag from `tags` (FR-KBN-027).
#[must_use]
pub fn board_summary(board: &Board, tags: &[Tag]) -> BoardSummary {
    BoardSummary {
        id: board.id,
        name: board.name.clone(),
        columns: board
            .columns()
            .iter()
            .map(|column| BoardColumnSummary {
                id: column.id,
                kind: column.kind,
                tag: column
                    .kind
                    .tag_id()
                    .and_then(|id| tags.iter().find(|t| t.id == id).cloned()),
                wip_limit: column.wip_limit(),
                wip_exceeded: false,
            })
            .collect(),
    }
}

/// `tags` as the choices of the columns of a board whose columns are `columns` (FR-KBN-066).
#[must_use]
pub fn board_tags(tags: &[Tag], columns: &[BoardColumnSummary]) -> BoardTagOptions {
    let tags: Vec<BoardTagOption> = tags
        .iter()
        .map(|tag| BoardTagOption {
            tag: tag.clone(),
            offered: columns.iter().all(|c| c.kind.tag_id() != Some(tag.id)),
        })
        .collect();
    BoardTagOptions {
        any_offered: tags.iter().any(|option| option.offered),
        tags,
    }
}

/// The card of `w` in the first two tag columns of its board, first in one and after the Work Item 7
/// in the other, and in no other column.
fn card_places(w: &World) -> CardPlacesView {
    let columns: Vec<CardColumnView> = w
        .board_view
        .columns
        .iter()
        .enumerate()
        .map(|(i, column)| CardColumnView {
            id: column.id,
            kind: column.kind,
            count: column.count,
            wip_limit: column.wip_limit,
            wip_exceeded: column.wip_exceeded,
            place: match (column.kind, i) {
                (BoardColumnKind::Tag(_), 1) => Some(CardPlace { after: None }),
                (BoardColumnKind::Tag(_), 2) => Some(CardPlace {
                    after: Some(wid(7)),
                }),
                _ => None,
            },
        })
        .collect();
    CardPlacesView {
        card: columns
            .iter()
            .any(|c| c.place.is_some())
            .then(|| w.card.clone()),
        columns,
        filter: w.board_view.filter.clone(),
        can_move: w.board_view.can_move,
    }
}

/// The places of no card, until [`World::new`] sets them.
fn no_places() -> CardPlacesView {
    CardPlacesView {
        columns: Vec::new(),
        card: None,
        filter: AppliedFilter::default(),
        can_move: false,
    }
}

/// The board read of `board`, every column holding `cards`.
#[must_use]
pub fn board_view(
    board: &Board,
    tags: &[Tag],
    cards: &ResultPage<BoardCardView>,
    can_move: bool,
) -> BoardView {
    let columns = board
        .columns()
        .iter()
        .map(|column| BoardColumnView {
            id: column.id,
            kind: column.kind,
            tag: match column.kind {
                BoardColumnKind::Tag(id) => tags.iter().find(|t| t.id == id).cloned(),
                BoardColumnKind::Open | BoardColumnKind::Closed => None,
            },
            cards: cards.clone(),
            count: cards.total,
            wip_limit: column.wip_limit(),
            wip_exceeded: false,
            can_create: can_move && column.kind != BoardColumnKind::Closed,
            can_configure: false,
        })
        .collect();
    BoardView {
        id: board.id,
        name: board.name.clone(),
        columns,
        can_move,
        filter: AppliedFilter::default(),
        switcher: BoardSwitcher::default(),
    }
}

#[must_use]
pub fn audit_entry<E: Copy>(
    id: u32,
    user: u32,
    deviceid: DeviceId,
    action: AuditAction,
    entity: E,
    entityid: u32,
) -> AuditEntry<E> {
    AuditEntry::restore(
        AuditEntryId::new(id),
        datetime_ms((2026, 11, 30), (14, 5, 9), 456),
        uid(user),
        deviceid,
        action,
        entity,
        entityid,
        None,
    )
}

/// The version of the photo of every fixture that has one.
#[must_use]
pub fn photo_version() -> PhotoVersion {
    PhotoVersion::new("9f86d081884c7d65".to_owned())
}

#[must_use]
/// A profile; the name to display is `displayname`, else `name` (FR-IDN-021), as the Identity
/// unit computes it.
pub fn profile(
    id: u32,
    name: Option<&str>,
    email: Option<&str>,
    displayname: Option<&str>,
    has_photo: bool,
) -> ProfileView {
    ProfileView {
        user: user(id, displayname.or(name)),
        name: name.map(str::to_owned),
        email: email.map(str::to_owned),
        displayname: displayname.map(name200),
        photo: has_photo.then(photo_version),
    }
}

/// The consent view of a login from `device` by `user` asking for `kind`, in the pasted-code
/// mode.
#[must_use]
pub fn consent(user: UserRef, kind: TokenKind) -> ConsentView {
    ConsentView {
        deviceid: device(),
        user,
        kind,
        request: AuthorizeRequest {
            response_type: "code".to_owned(),
            client_id: "planner".to_owned(),
            redirect_uri: "https://planner.example/oauth/code".to_owned(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_owned(),
            code_challenge_method: "S256".to_owned(),
            state: "s".repeat(43),
            device_id: device().as_str().to_owned(),
            token_kind: kind.as_str().to_owned(),
        },
    }
}

/// A hand-back target: the loopback listener with the code and the state.
pub const HAND_BACK: &str = "http://127.0.0.1:53682/callback?code=plnr_ac_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcde&state=sssssssssssssssssssssssssssssssssssssssssss";

/// A login code value as the code page shows it.
pub const LOGIN_CODE: &str = "plnr_ac_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcde#sssssssssssssssssssssssssssssssssssssssssss";

#[must_use]
pub fn span(from: u32, to: u32, inverted: bool) -> GanttSpan {
    GanttSpan { from, to, inverted }
}

/// The progress of `total` Work Items, at least one, of which `closed` are closed.
#[must_use]
pub fn progress(closed: u32, total: u32) -> Progress {
    Progress {
        closed,
        total,
        percent: u8::try_from(u64::from(closed) * 100 / u64::from(total)).expect("percent"),
    }
}

/// The Work Items of each kind of `counts`, which are in the order of the kinds, with slices like
/// those of the business layer (FR-VIEW-121): 42 thousandths each and a part of the rest, whose
/// units left by the rounding go to the greatest remainders.
#[must_use]
pub fn kind_counts(counts: &[(WorkItemKind, u32)]) -> KindCounts {
    let total: u32 = counts.iter().map(|&(_, count)| count).sum();
    let rest = 1000 - 42 * u32::try_from(counts.len()).expect("the kinds");
    let part = |count: u32| u64::from(count) * u64::from(rest);
    let share = |count| u32::try_from(part(count) / u64::from(total)).expect("a share");
    let left = rest - counts.iter().map(|&(_, count)| share(count)).sum::<u32>();
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(part(counts[i].1) % u64::from(total)));
    order.truncate(left as usize);
    let mut start = 0;
    let kinds = counts
        .iter()
        .enumerate()
        .map(|(i, &(kind, count))| {
            let length = 42 + share(count) + u32::from(order.contains(&i));
            start += length;
            KindCount {
                kind,
                count,
                start: start - length,
                length,
            }
        })
        .collect();
    KindCounts { total, kinds }
}

/// The totals of a project without Work Items and without a closed Sprint (FR-VIEW-116).
#[must_use]
pub fn no_totals() -> WorkItemTotals {
    WorkItemTotals {
        backlog_kinds: WorkItemKind::ALL
            .into_iter()
            .filter(|kind| kind.may_join_sprint())
            .collect(),
        ..WorkItemTotals::default()
    }
}

/// The totals of a project with Work Items of some kinds.
#[must_use]
pub fn typical_totals() -> WorkItemTotals {
    use WorkItemKind::{Defect, Epic, Feature, Issue, Task, UserStory};
    WorkItemTotals {
        open: kind_counts(&[
            (Epic, 1),
            (Feature, 2),
            (UserStory, 4),
            (Task, 7),
            (Issue, 2),
        ]),
        ongoing: 6,
        blocked: 2,
        completed: kind_counts(&[(UserStory, 2), (Task, 5), (Defect, 1)]),
        progress: Some(progress(8, 24)),
        backlog: kind_counts(&[(Task, 3)]),
        velocity: Some(Velocity {
            tenths: 14,
            sprints: 3,
        }),
        ..no_totals()
    }
}

/// The totals with every kind, and more digits than a project of 10,000 Work Items has.
#[must_use]
pub fn maximal_totals() -> WorkItemTotals {
    let every = |count: u32| {
        let kinds: Vec<_> = WorkItemKind::ALL
            .into_iter()
            .map(|kind| (kind, count))
            .collect();
        kind_counts(&kinds)
    };
    let joined: Vec<_> = no_totals()
        .backlog_kinds
        .into_iter()
        .map(|kind| (kind, 9_999))
        .collect();
    WorkItemTotals {
        open: every(12_345),
        ongoing: 98_765,
        blocked: 98_765,
        completed: every(12_344),
        progress: Some(progress(98_752, 197_512)),
        backlog: kind_counts(&joined),
        velocity: Some(Velocity {
            tenths: 99_999,
            sprints: 5,
        }),
        ..no_totals()
    }
}

/// A Gantt row with only its id and title; the test sets the marks.
#[must_use]
pub fn gantt_row(id: u32, text: &str) -> GanttRow {
    GanttRow {
        wiid: wid(id),
        title: title(text),
        plan: None,
        plan_marker: None,
        history: None,
        close_marker: None,
    }
}

#[must_use]
pub const fn history(from: u32, to: u32, inverted: bool, open: bool) -> GanttHistory {
    GanttHistory {
        span: GanttSpan { from, to, inverted },
        open,
    }
}

/// The axis of `days` days from `start`, with the month labels the business layer computes.
#[must_use]
pub fn axis(start: UtcDate, days: u32) -> GanttAxis {
    let mut month_labels = Vec::new();
    let mut day = start.get();
    for offset in 0..days {
        if day.day() == 1 {
            month_labels.push(GanttLabel {
                day: offset,
                date: UtcDate::new(day),
            });
        }
        day = day.next_day().expect("date in range");
    }
    GanttAxis {
        start,
        days,
        month_labels,
    }
}

#[must_use]
pub fn gantt_sprint(id: u16, name: &str, span: GanttSpan) -> GanttSprint {
    GanttSprint {
        id: SprintId::new(id),
        name: name200(name),
        span,
    }
}

#[must_use]
pub fn gantt_release(
    id: u16,
    name: &str,
    planned: Option<u32>,
    released: Option<u32>,
) -> GanttRelease {
    GanttRelease {
        id: ReleaseId::new(id),
        name: name200(name),
        planned,
        released,
    }
}

// ---------------------------------------------------------------------------------------------
// Worlds
// ---------------------------------------------------------------------------------------------

/// The owned outputs one variant of every template borrows.
#[derive(Debug)]
pub struct World {
    pub variant: Variant,
    pub caller: PageCaller,
    pub project: ProjectContext,
    pub settings: ProjectSettingsView,
    pub projects: ProjectListView,
    /// The projects as an administrator manages them, set by [`World::new`] from `projects`.
    pub administered: AdministeredProjectListView,
    pub project_item: ReadableProject,
    pub members: MemberListView,
    pub member: ProjectMember,
    pub search: UserSearchResult,
    pub search_multiple: bool,
    pub work_items: ResultPage<WorkItemView>,
    pub work_item: WorkItem,
    /// The Work Item list as its page reads it: `work_items` as rows under `wi_filter`, set by
    /// [`World::new`].
    pub wi_rows: WorkItemRowsView,
    /// One row of the list, set by [`World::new`]: for the maximal variant, with every tag.
    pub wi_row: WorkItemRowView,
    /// `work_item` with its assignee, as a list item.
    pub work_item_view: WorkItemView,
    /// The assignable members of the create form (`WorkItemForm::assignees`).
    pub assignee_options: AssigneeOptions,
    /// The parent the create form is opened with: `None` for the empty variant.
    pub form_parent: Option<(WorkItemId, WorkItemKind)>,
    /// The Sprints and Releases of the bulk edit, those of `options`, and an outcome of it, set by
    /// [`World::new`].
    pub bulk_options: BulkEditOptions,
    /// What the bulk edit admits: nothing but a Release (an Epic), everything (a Task), or no
    /// parent in common (a Feature and a User Story).
    pub bulk_fields: BulkEditFields,
    /// What the create form offers for `form_parent`, set by [`World::new`].
    pub creation: CreationOptions,
    /// What the searches of Work Items find, for the parent of a bulk edit and for a blocking
    /// link, set by [`World::new`]: the rows of the list and of `page`.
    pub parents: WorkItemCandidates,
    pub links: WorkItemCandidates,
    pub bulk_result: BulkEditResult,
    pub options: FilterOptions,
    /// The filter of the Work Item list, as applied.
    pub wi_filter: AppliedFilter,
    /// The canonical query of the board's filter, set by [`World::new`].
    pub board_query: String,
    /// The suggestions of the filter bar, with the field and operator asked for.
    pub suggestions: FilterSuggestions,
    pub detail: WorkItemDetail,
    /// `detail` as the board drawer shows it.
    pub panel: WorkItemPanelView,
    /// The rest of the item page of `panel`, set by [`World::new`].
    pub page: WorkItemPageView,
    /// Its activity, set by [`World::new`], and the part of it shown.
    pub activity: WorkItemActivityView,
    pub activity_at: ActivityAt,
    pub children: ResultPage<WorkItemRowView>,
    pub comments: ResultPage<CommentView>,
    pub comment_view: CommentView,
    pub tags: TagListView,
    pub tag_options: TagOptions,
    /// `tag_options` for the configuration of `board`, and for a new board, set by
    /// [`World::new`].
    pub board_tags: BoardTagOptions,
    pub new_board_tags: BoardTagOptions,
    pub tag: Tag,
    pub edited_tag: Option<Tag>,
    pub boards: BoardListView,
    pub board: BoardSummary,
    pub board_view: BoardView,
    pub card: BoardCardView,
    pub column_cards: ResultPage<BoardCardView>,
    /// Where `card` is on `board_view` after a move, set by [`World::new`].
    pub places: CardPlacesView,
    pub sprints: SprintListView,
    pub sprint_view: SprintView,
    pub edited_sprint: Option<Sprint>,
    /// The Work Items of `sprint_view` and of `release_view`.
    pub planning_items: PlanningItems,
    pub releases: ReleaseListView,
    pub release_view: ReleaseView,
    pub edited_release: Option<Release>,
    pub project_audit: AuditListView<ProjectAuditEntity>,
    pub platform_audit: AuditListView<PlatformAuditEntity>,
    /// The order of every list page, as its address carries it.
    pub order: Option<ListOrder>,
    pub tokens: ResultPage<TokenView>,
    pub token: TokenView,
    pub consent: ConsentView,
    pub admin_users: UserListView,
    pub admin_user: AdminUserView,
    pub profile: ProfileView,
    pub profile_path: ProfilePath,
    pub user_card: UserCard,
    pub error_status: u16,
    pub error_heading: &'static str,
    pub error_message: &'static str,
    pub error_fields: Vec<FieldError<'static>>,
    pub error_code: &'static str,
    pub error_requirement: Option<&'static str>,
    pub gantt: GanttView,
    pub gantt_filters: GanttFilters,
    pub overview: ProjectOverview,
}

impl World {
    #[must_use]
    pub fn new(variant: Variant) -> Self {
        let mut w = match variant {
            Variant::Empty => empty(),
            Variant::Typical => typical(),
            Variant::Maximal => maximal(),
        };
        w.caller.switcher = Some(switcher(&w));
        w.administered = administered_list(&w.projects, &w.caller.user);
        w.board_query = planner_web::filter::canonical_query(&w.board_view.filter);
        w.wi_rows = work_item_rows(&w);
        if let Some(first) = w.wi_rows.page.items.first() {
            w.wi_row = first.clone();
        }
        if variant == Variant::Maximal {
            w.wi_row.tags.clone_from(&w.tag_options.tags);
        }
        w.board_tags = board_tags(&w.tag_options.tags, &w.board.columns);
        w.new_board_tags = board_tags(&w.tag_options.tags, &[]);
        for column in &mut w.board_view.columns {
            column.can_configure = w.project.can_manage_settings && column.tag.is_some();
        }
        w.places = card_places(&w);
        w.page = item_page(&w);
        (w.activity, w.activity_at) = item_activity(&w);
        w.bulk_options = BulkEditOptions {
            sprints: w.options.sprints.clone(),
            releases: w.options.releases.clone(),
        };
        w.bulk_result = bulk_result(variant);
        w.bulk_fields = bulk_fields(variant);
        w.creation = creation(&w);
        w.parents = found(&w.wi_rows.page.items, variant);
        w.links = found(&w.page.blocked_by, variant);
        fill_overview(&mut w);
        w
    }
}

/// The Overview page of a project with `totals` and nothing else to show (FR-VIEW-106).
#[must_use]
pub const fn overview_of(totals: WorkItemTotals) -> ProjectOverview {
    ProjectOverview {
        totals,
        my_work: None,
        sprint: OverviewSprint::None,
        issues: OpenIssues {
            items: Vec::new(),
            total: 0,
        },
    }
}

/// `rows` as My work, all of it: none beyond them.
#[must_use]
pub fn my_work(rows: Vec<WorkItemRowView>) -> MyWork {
    let count = |n: usize| u32::try_from(n).expect("count");
    MyWork {
        total: count(rows.len()),
        overdue: count(rows.iter().filter(|row| row.overdue).count()),
        rows,
        unassigned: None,
    }
}

/// The blocks of the Overview page below the totals. Empty keeps none of them: a `viewer` without
/// work, no Sprint and no Issue. Maximal has more than each block lists, a Sprint past its end, and
/// a goal longer than its first lines.
fn fill_overview(w: &mut World) {
    let issue = |id: u32, text: &str, assignee: Option<UserRef>| PlanningItem {
        id: wid(id),
        kind: WorkItemKind::Issue,
        title: title(text),
        assignee,
    };
    match w.variant {
        Variant::Empty => {}
        Variant::Typical => {
            let open = w.wi_rows.page.items.iter();
            let mut rows: Vec<WorkItemRowView> = open
                .filter(|row| row.item.closeddt().is_none())
                .cloned()
                .collect();
            rows.push(WorkItemRowView {
                open_blockers: 1,
                ..row(Wi::minimal(13, "Write the release notes").build())
            });
            w.overview.my_work = Some(my_work(rows));
            w.overview.sprint = OverviewSprint::Active(ActiveSprint {
                sprint: sprint(
                    2,
                    "Sprint 2",
                    Some("Members can sign in."),
                    date(2026, 11, 30),
                    date(2026, 12, 13),
                    SprintState::Active,
                ),
                time: SprintTime::Left(5),
                progress: Some(progress(2, 5)),
                unstarted: 1,
                ongoing: 2,
                completed: 2,
            });
            w.overview.issues = OpenIssues {
                items: vec![
                    issue(20, "The staging server is down", w.wi_row.assignee.clone()),
                    issue(21, "The certificate expires soon", None),
                ],
                total: 2,
            };
        }
        Variant::Maximal => {
            let (spaced, solid) = (payload(200), "W".repeat(200));
            let mut rows = Vec::new();
            for i in 0..10_u32 {
                rows.push(WorkItemRowView {
                    tags: w.tag_options.tags.clone(),
                    sprint: Some(SprintOption {
                        id: SprintId::new(2),
                        name: name200(&spaced),
                    }),
                    overdue: true,
                    open_blockers: i,
                    ..row(Wi {
                        planend: Some(date(2026, 1, 31)),
                        ..Wi::minimal(16_777_200 + i, if i == 0 { &solid } else { &spaced })
                    }
                    .build())
                });
            }
            w.overview.my_work = Some(MyWork {
                rows,
                total: 9_999,
                overdue: 1_234,
                unassigned: None,
            });
            w.overview.sprint = OverviewSprint::Active(ActiveSprint {
                sprint: sprint(
                    65_535,
                    &solid,
                    Some(&format!("{XSS}\nTwo\nThree\nFour\nFive")),
                    date(2026, 1, 1),
                    date(2026, 1, 31),
                    SprintState::Active,
                ),
                time: SprintTime::EndedAgo(334),
                progress: Some(progress(9_998, 9_999)),
                unstarted: 9_999,
                ongoing: 9_999,
                completed: 9_999,
            });
            w.overview.issues = OpenIssues {
                items: (0..5_u32)
                    .map(|i| {
                        issue(
                            16_777_210 + i,
                            if i == 0 { &solid } else { &spaced },
                            maximal_assignee(i),
                        )
                    })
                    .collect(),
                total: 9_999,
            };
        }
    }
}

/// The outcome of a search that found `rows`; more match in the maximal variant.
#[must_use]
pub fn found(rows: &[WorkItemRowView], variant: Variant) -> WorkItemCandidates {
    WorkItemCandidates {
        items: rows.iter().map(|row| row.item.clone()).collect(),
        more: variant == Variant::Maximal,
    }
}

fn bulk_fields(variant: Variant) -> BulkEditFields {
    let parent = match variant {
        Variant::Empty => BulkEditParents::Never,
        Variant::Typical => BulkEditParents::Kinds(vec![
            WorkItemKind::UserStory,
            WorkItemKind::Defect,
            WorkItemKind::Refactoring,
            WorkItemKind::Spike,
        ]),
        Variant::Maximal => BulkEditParents::NoneInCommon,
    };
    BulkEditFields {
        sprint: variant == Variant::Typical,
        release: variant != Variant::Maximal,
        parent,
    }
}

/// The options of the create form opened with the parent of `w`.
fn creation(w: &World) -> CreationOptions {
    CreationOptions {
        project: w.project.name.clone(),
        parent: w.form_parent.map(|(id, _)| id),
        kinds: w.form_parent.map_or_else(
            || WorkItemKind::ALL.to_vec(),
            |(_, kind)| kind.allowed_child_kinds(),
        ),
        sprints: w.options.sprints.clone(),
        releases: w.options.releases.clone(),
        assignees: w.assignee_options.members.clone(),
    }
}

/// The Work Item `wiid` of a bulk edit.
#[must_use]
pub fn bulk_item(wiid: u32, title_text: Option<&str>) -> BulkEditItem {
    BulkEditItem {
        wiid,
        title: title_text.map(title),
    }
}

/// A refusal of `code` that names `extension`.
#[must_use]
pub fn bulk_refusal(
    item: BulkEditItem,
    code: Code,
    extension: Option<ErrorExtension>,
) -> BulkEditRefusal {
    let error = BusinessError::new(ErrorKind::Conflict, code, "Refused.");
    BulkEditRefusal {
        item,
        error: match extension {
            Some(extension) => error.with_extension(extension),
            None => error,
        },
    }
}

/// The Work Item `id`, changed by a bulk edit that replaced none of its tags.
fn bulk_change(id: u32) -> BulkEditChange {
    BulkEditChange {
        id: wid(id),
        replaced: Vec::new(),
    }
}

/// The outcome of a bulk edit: every Work Item accepted; two refused; or, with every kind of
/// reason, one that ended in a failure.
fn bulk_result(variant: Variant) -> BulkEditResult {
    match variant {
        Variant::Empty => BulkEditResult {
            changed: vec![bulk_change(10)],
            ..BulkEditResult::default()
        },
        Variant::Typical => BulkEditResult {
            changed: vec![bulk_change(10)],
            unchanged: vec![wid(20)],
            refused: vec![
                bulk_refusal(
                    bulk_item(24, Some("Pay by card")),
                    Code::ClsBlockedByOpenIssue,
                    Some(ErrorExtension::BlockingIssues(vec![25, 26])),
                ),
                BulkEditRefusal {
                    item: bulk_item(27, None),
                    error: BusinessError::new(ErrorKind::NotFound, Code::NotFound, "Gone."),
                },
            ],
            failure: None,
        },
        Variant::Maximal => BulkEditResult {
            changed: vec![bulk_change(10)],
            unchanged: vec![wid(20)],
            refused: [
                (
                    Code::ClsOpenChildren,
                    Some(ErrorExtension::OpenChildren(vec![42])),
                ),
                (
                    Code::ClsBlocksClosedItem,
                    Some(ErrorExtension::ClosedItems(vec![43, 44])),
                ),
                (Code::ClsNewParentClosed, Some(ErrorExtension::Parent(45))),
                (
                    Code::SprAssignmentFrozen,
                    Some(ErrorExtension::ClosedSprint(Some(3))),
                ),
                (
                    Code::RelAssignmentFrozen,
                    Some(ErrorExtension::ReleasedRelease(Some(4))),
                ),
                (
                    Code::ClsReopenFrozen,
                    Some(ErrorExtension::Frozen {
                        closed_sprint: Some(3),
                        released_release: Some(4),
                    }),
                ),
                (Code::SprKindNotAllowed, None),
            ]
            .into_iter()
            .zip(30..)
            .map(|((code, extension), id)| bulk_refusal(bulk_item(id, Some(XSS)), code, extension))
            .collect(),
            failure: Some(BulkEditFailure {
                error: BusinessError::new(ErrorKind::Internal, Code::Internal, "Internal error."),
                at: bulk_item(50, Some(XSS)),
                not_reached: vec![bulk_item(51, Some(XSS)), bulk_item(52, None)],
            }),
        },
    }
}

/// The activity of `w` as its item page shows it.
#[must_use]
pub fn activity(w: &World) -> Activity<'_> {
    Activity::new(
        &w.project.name,
        w.panel.detail.item.id,
        &w.activity,
        children_at(&w.children),
        w.activity_at,
    )
}

/// The Issue `id`, open or closed, as a row of the blocking links.
#[must_use]
pub fn issue_row(id: u32, title: &str, open: bool) -> WorkItemRowView {
    row(Wi {
        kind: WorkItemKind::Issue,
        closeddt: (!open).then(|| datetime_ms((2026, 12, 1), (10, 0, 0), 0)),
        ..Wi::minimal(id, title)
    }
    .build())
}

/// The item page of `panel` without entries in the audit log and without links.
#[must_use]
pub fn bare_page(panel: WorkItemPanelView) -> WorkItemPageView {
    let kind = panel.detail.item.kind();
    let admits_children = !kind.allowed_child_kinds().is_empty();
    WorkItemPageView {
        admits_children,
        can_add_child: panel.detail.can_close && admits_children,
        may_block: kind == WorkItemKind::Issue,
        panel,
        assignee_has_photo: false,
        overdue: false,
        blocked_by: Vec::new(),
        blocks: Vec::new(),
        created: None,
        updated: None,
    }
}

/// The item page of `w`: bare (empty); with a photo, a blocking Issue and its creation and last
/// change (typical); overdue too, with links in both directions and payload titles (maximal).
fn item_page(w: &World) -> WorkItemPageView {
    let detail = &w.panel.detail;
    let title = match w.variant {
        Variant::Empty => return bare_page(w.panel.clone()),
        Variant::Typical => "Test server unreachable".to_owned(),
        Variant::Maximal => payload(200),
    };
    let maximal = w.variant == Variant::Maximal;
    let rows = |ids: &[WorkItemId]| {
        ids.iter()
            .zip(0..)
            .map(|(id, i): (_, u32)| WorkItemRowView {
                tags: w.tag_options.tags.iter().take(1).cloned().collect(),
                ..issue_row(id.get(), &title, i == 0)
            })
            .collect()
    };
    let wiid = detail.item.id.get();
    let actor = || user(2, (!maximal).then_some("Ana Silva"));
    WorkItemPageView {
        assignee_has_photo: true,
        overdue: maximal,
        blocked_by: rows(&detail.blocked_by),
        blocks: rows(&detail.blocks),
        created: Some(change_view(1, wiid, actor(), DeviceId::Gui, None)),
        updated: Some(change_view(
            9,
            wiid,
            actor(),
            DeviceId::Gui,
            Some(vec![AuditChange::name_only("desc")]),
        )),
        ..bare_page(w.panel.clone())
    }
}

/// An audit entry of the Work Item `wiid` with its actor: a `create` entry without `changes`,
/// otherwise a `modify` entry with them; an empty list stands for an entry older than the change
/// details.
#[must_use]
pub fn change_view(
    id: u32,
    wiid: u32,
    actor: UserRef,
    deviceid: DeviceId,
    changes: Option<Vec<AuditChange>>,
) -> AuditEntryView<ProjectAuditEntity> {
    AuditEntryView {
        entry: AuditEntry::restore(
            AuditEntryId::new(id),
            datetime_ms((2026, 11, 30), (14, 5, 9), 456),
            actor.id,
            deviceid,
            if changes.is_some() {
                AuditAction::Modify
            } else {
                AuditAction::Create
            },
            ProjectAuditEntity::WorkItem,
            wiid,
            changes.filter(|list| !list.is_empty()),
        ),
        user: actor,
    }
}

/// One change of every kind of the table Lines of history (FR-VIEW-085), in the order of the
/// fields of the log, over the names of [`every_name`].
#[must_use]
pub fn every_change() -> Vec<AuditChange> {
    use AuditValue::{Absent, Date, DateTimeMs, Id, Ids, Text};
    let at = |second| DateTimeMs(datetime_ms((2026, 12, 21), (10, 30, second), 0));
    vec![
        AuditChange::values("title", Text("Old title".to_owned()), Text(payload(200))),
        AuditChange::name_only("desc"),
        AuditChange::values("parent", Id(33), Id(34)),
        AuditChange::values("planstart", Absent, Date(date(2026, 12, 21))),
        AuditChange::values(
            "planend",
            Date(date(2026, 12, 30)),
            Date(date(2026, 12, 31)),
        ),
        AuditChange::values("starteddt", at(0), at(5)),
        AuditChange::values("closeddt", Absent, at(9)),
        AuditChange::values("sprint", Id(3), Id(2)),
        AuditChange::values("release", Id(1), Absent),
        AuditChange::values("assignee", Id(1), Id(9)),
        AuditChange::values("tags", Ids(vec![1, 2]), Ids(vec![2, 3])),
        AuditChange::values("blocked_by", Ids(vec![]), Ids(vec![33])),
        AuditChange::values("blocks", Ids(vec![34]), Ids(vec![])),
        AuditChange::board_column(
            BoardId::new(1),
            BoardColumnId::new(1),
            BoardColumnId::new(2),
        ),
    ]
}

/// Changes that name only what no longer exists (FR-VIEW-086).
#[must_use]
pub fn deleted_changes() -> Vec<AuditChange> {
    use AuditValue::{Absent, Id, Ids};
    vec![
        AuditChange::values("parent", Absent, Id(72)),
        AuditChange::values("sprint", Absent, Id(73)),
        AuditChange::values("release", Id(74), Absent),
        AuditChange::values("tags", Ids(vec![]), Ids(vec![905])),
        AuditChange::values("blocked_by", Ids(vec![76]), Ids(vec![])),
        AuditChange::board_column(
            BoardId::new(907),
            BoardColumnId::new(965),
            BoardColumnId::new(966),
        ),
    ]
}

/// The names [`every_change`] refers to: users 1 and 9 (nameless), three tags, Sprints 2 and 3,
/// Release 1, Work Items 33 and 34 titled `title`, and board 1 with its columns `Open`, tag 1 and
/// `Closed`.
#[must_use]
pub fn every_name(title_text: &str) -> ActivityNames {
    let tags = vec![
        tag(1, "bug", None, Some(0x00d6_3a2f), None),
        tag(2, "priority", Some("high"), Some(0x0000_7acc), None),
        tag(3, "frontend", None, None, None),
    ];
    ActivityNames {
        users: vec![
            user(1, Some(XSS)),
            user(2, Some("Ana Silva")),
            user(9, None),
        ],
        with_photo: vec![uid(2)],
        sprints: [2, 3]
            .map(|id| SprintOption {
                id: SprintId::new(id),
                name: name200(&format!("Sprint {id}")),
            })
            .into(),
        releases: vec![ReleaseOption {
            id: ReleaseId::new(1),
            name: name200("1.0.0"),
        }],
        work_items: [33, 34]
            .map(|id| ParentTitle {
                id: wid(id),
                title: title(title_text),
            })
            .into(),
        boards: vec![board_ref(1, "Delivery")],
        columns: vec![
            ColumnName {
                id: BoardColumnId::new(1),
                kind: BoardColumnKind::Open,
                tag: None,
            },
            ColumnName {
                id: BoardColumnId::new(2),
                kind: BoardColumnKind::Tag(tags[0].id),
                tag: Some(tags[0].clone()),
            },
            ColumnName {
                id: BoardColumnId::new(3),
                kind: BoardColumnKind::Closed,
                tag: None,
            },
        ],
        tags,
    }
}

/// The activity of `w` and the part shown: none, by default (empty); comments and changes, one
/// made by the CLI, oldest first (typical); every comment type and every change, deleted objects
/// included, newest first at page 10 (maximal).
fn item_activity(w: &World) -> (WorkItemActivityView, ActivityAt) {
    let wiid = w.panel.detail.item.id.get();
    let comments = w.comments.items.iter().cloned().map(ActivityItem::Comment);
    match w.variant {
        Variant::Empty => (
            WorkItemActivityView {
                page: whole(Vec::new()),
                comments: 0,
                changes: 0,
                all: 0,
                names: ActivityNames::default(),
            },
            ActivityAt::FIRST,
        ),
        Variant::Typical => {
            let ana = || user(2, Some("Ana Silva"));
            let change = |id, device, changes| {
                ActivityItem::Change(change_view(id, wiid, ana(), device, changes))
            };
            let items = [
                change(1, DeviceId::Gui, None),
                change(
                    6,
                    DeviceId::Gui,
                    Some(vec![
                        AuditChange::name_only("desc"),
                        AuditChange::values(
                            "closeddt",
                            AuditValue::DateTimeMs(datetime_ms((2026, 11, 30), (9, 0, 0), 0)),
                            AuditValue::Absent,
                        ),
                    ]),
                ),
                change(
                    7,
                    DeviceId::Device(device()),
                    Some(vec![AuditChange::values(
                        "tags",
                        AuditValue::Ids(vec![1, 2]),
                        AuditValue::Ids(vec![1, 3]),
                    )]),
                ),
            ]
            .into_iter()
            .chain(comments)
            .collect();
            (
                WorkItemActivityView {
                    page: paged(items, 120, 1),
                    comments: 40,
                    changes: 80,
                    all: 120,
                    names: every_name("Identity and access"),
                },
                ActivityAt::FIRST,
            )
        }
        Variant::Maximal => {
            let payload_user = || user(1, Some(XSS));
            let change = |id, device, changes| {
                ActivityItem::Change(change_view(id, wiid, payload_user(), device, changes))
            };
            let items = [
                change(1, DeviceId::Gui, None),
                change(2, DeviceId::Gui, Some(every_change())),
                change(3, DeviceId::Device(device()), Some(deleted_changes())),
                change(4, DeviceId::Gui, Some(Vec::new())),
            ]
            .into_iter()
            .chain(comments)
            .rev()
            .collect();
            (
                WorkItemActivityView {
                    page: paged(items, 1_000, 10),
                    comments: 600,
                    changes: 400,
                    all: 1_000,
                    names: every_name(&payload(200)),
                },
                ActivityAt {
                    order: Some(ListOrder::Desc),
                    page: 10,
                    ..ActivityAt::FIRST
                },
            )
        }
    }
}

/// `item` as a row of the list with nothing but its mandatory fields (FR-VIEW-056).
#[must_use]
pub const fn row(item: WorkItem) -> WorkItemRowView {
    WorkItemRowView {
        item,
        assignee: None,
        assignee_has_photo: false,
        tags: Vec::new(),
        sprint: None,
        overdue: false,
        open_blockers: 0,
    }
}

/// The Work Item list of `w`: `work_items` as rows. The first row has every field of FR-VIEW-056:
/// two tags, an overdue `planend`, open blockers and the photo of its assignee.
fn work_item_rows(w: &World) -> WorkItemRowsView {
    let mut items: Vec<WorkItemRowView> = w
        .work_items
        .items
        .iter()
        .map(|view| WorkItemRowView {
            assignee: view.assignee.clone(),
            sprint: view.item.sprint().and_then(|id| {
                let sprints = &w.options.sprints;
                let named = sprints.iter().find(|s| s.id == id).or(sprints.first())?;
                Some(SprintOption {
                    id,
                    name: named.name.clone(),
                })
            }),
            ..row(view.item.clone())
        })
        .collect();
    if let Some(first) = items.first_mut() {
        first.assignee_has_photo = true;
        first.tags = w.tag_options.tags.iter().take(2).cloned().collect();
        first.overdue = true;
        first.open_blockers = 2;
    }
    let (open, closed) = match w.variant {
        Variant::Empty => (0, 0),
        Variant::Typical => (100, 20),
        Variant::Maximal => (1_000, 200),
    };
    WorkItemRowsView {
        page: ResultPage {
            items,
            total: w.work_items.total,
            limit: w.work_items.limit,
            offset: w.work_items.offset,
            order: w.work_items.order,
        },
        filter: w.wi_filter.clone(),
        open,
        closed,
        all: open + closed,
        empty: matches!(w.variant, Variant::Empty).then_some(EmptyList::Project),
    }
}

/// The rows of a list before [`World::new`] sets them.
fn no_rows() -> WorkItemRowsView {
    WorkItemRowsView {
        page: whole(Vec::new()),
        filter: AppliedFilter::default(),
        open: 0,
        closed: 0,
        all: 0,
        empty: Some(EmptyList::Project),
    }
}

/// The activity of an item page before [`World::new`] sets it.
fn no_activity() -> WorkItemActivityView {
    WorkItemActivityView {
        page: whole(Vec::new()),
        comments: 0,
        changes: 0,
        all: 0,
        names: ActivityNames::default(),
    }
}

/// The project switcher of a variant (architecture.md A19): with no project and so no current
/// project (empty, toggle "Projects"); on the Work Item list of the project page `demo`
/// (typical, `demo` a non-navigating button); on a page outside any project with the first
/// project current (maximal, every entry a link).
fn switcher(w: &World) -> SwitcherView {
    let projects = w.projects.page.items.clone();
    match w.variant {
        Variant::Empty => SwitcherView {
            list: ProjectSwitcher {
                projects,
                current: None,
            },
            target: "/tags",
            project_page: true,
        },
        Variant::Typical => SwitcherView {
            list: ProjectSwitcher {
                projects,
                current: Some(w.project.name.clone()),
            },
            target: "/workitems",
            project_page: true,
        },
        Variant::Maximal => SwitcherView {
            list: current_first(projects),
            target: "",
            project_page: false,
        },
    }
}

fn current_first(projects: Vec<ReadableProject>) -> ProjectSwitcher {
    let current = projects.first().map(|p| p.name.clone());
    ProjectSwitcher { projects, current }
}

/// The choices of the drawer of `w`: `None` for a caller who may not write (FR-KBN-073).
#[must_use]
pub fn panel_choices(w: &World) -> Option<PanelChoices<'_>> {
    w.project.can_write.then_some(PanelChoices {
        assignees: &w.assignee_options,
        options: &w.options,
        tags: &w.tag_options,
    })
}

/// `item` with no assignee, as a list item.
pub const fn view(item: WorkItem) -> WorkItemView {
    WorkItemView {
        item,
        assignee: None,
    }
}

/// `item` with `assignee`, as a list item (FR-WI-037).
#[must_use]
pub const fn assigned(item: WorkItem, assignee: Option<UserRef>) -> WorkItemView {
    WorkItemView { item, assignee }
}

/// The Work Items of a Sprint or a Release: none; the four of the acceptance criteria of
/// sprints.md, Sprint page (2/4, 50 %); or long titles with every form of assignee (2/6, 33 %).
fn planning_items(variant: Variant) -> PlanningItems {
    let item = |id, kind, text: &str, assignee: Option<UserRef>| PlanningItem {
        id: wid(id),
        kind,
        title: title(text),
        assignee,
    };
    let ana = || Some(user(2, Some("Ana Silva")));
    match variant {
        Variant::Empty => PlanningItems::default(),
        Variant::Typical => PlanningItems {
            unstarted: vec![item(4, WorkItemKind::Task, "Write the login page", None)],
            ongoing: vec![item(
                5,
                WorkItemKind::Defect,
                "Logout keeps the session",
                ana(),
            )],
            completed: vec![
                item(6, WorkItemKind::Task, "Register the client", None),
                item(7, WorkItemKind::Spike, "Compare the libraries", ana()),
            ],
            open: 2,
            progress: Some(progress(2, 4)),
        },
        Variant::Maximal => {
            let (spaced, solid) = (payload(200), "W".repeat(200));
            let pair = |first: u32, a: Option<UserRef>, b: Option<UserRef>| {
                vec![
                    item(first, WorkItemKind::UserStory, &spaced, a),
                    item(first + 1, WorkItemKind::Refactoring, &solid, b),
                ]
            };
            let nameless = || Some(user(9, None));
            let long = || Some(user(1, Some(XSS)));
            PlanningItems {
                unstarted: pair(16_777_210, None, None),
                ongoing: pair(16_777_212, long(), nameless()),
                completed: pair(16_777_214, None, long()),
                open: 4,
                progress: Some(progress(2, 6)),
            }
        }
    }
}

/// `n` unassigned Tasks from `first`, for the counts of a group.
#[must_use]
pub fn planning_tasks(first: u32, n: u32) -> Vec<PlanningItem> {
    (first..first + n)
        .map(|id| PlanningItem {
            id: wid(id),
            kind: WorkItemKind::Task,
            title: title(&format!("Task {id}")),
            assignee: None,
        })
        .collect()
}

/// The section of `target` in the page of a Sprint or a Release.
#[must_use]
pub const fn planning_section<'a>(
    project: &'a ProjectContext,
    target: PlanningTarget,
    items: &'a PlanningItems,
) -> PlanningSection<'a> {
    PlanningSection {
        project: &project.name,
        target,
        items,
    }
}

/// A whole list: one page, or none when it is empty.
#[must_use]
pub fn whole<T>(items: Vec<T>) -> ResultPage<T> {
    let total = u32::try_from(items.len()).expect("total");
    paged(items, total, 1)
}

/// The records of a page of the fixtures: not the default page size, so that the WEBSITE is seen to
/// show the size that the business layer applied and to assume none.
pub const SIZE: u16 = 50;

/// The page `page` of a list of `total` records, of which the fixture holds `items`.
#[must_use]
pub fn paged<T>(items: Vec<T>, total: u32, page: u32) -> ResultPage<T> {
    ResultPage {
        items,
        total,
        limit: SIZE,
        offset: u64::from(page - 1) * u64::from(SIZE),
        order: None,
    }
}

/// How many of `items` satisfy `is`.
fn count<T>(items: &[T], is: impl Fn(&T) -> bool) -> u32 {
    u32::try_from(items.iter().filter(|item| is(item)).count()).expect("count")
}

/// The Sprint list `page` without a filter. The Sprints of the other pages are planned.
#[must_use]
pub fn sprint_list(page: ResultPage<SprintView>) -> SprintListView {
    let of = |state| count(&page.items, |view| view.sprint.state() == state);
    let (active, closed) = (of(SprintState::Active), of(SprintState::Closed));
    let all = page.total;
    SprintListView {
        state: None,
        search: None,
        planned: all - active - closed,
        active,
        closed,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The Release list `page` without a filter. The Releases of the other pages are unreleased.
#[must_use]
pub fn release_list(page: ResultPage<ReleaseView>) -> ReleaseListView {
    let released = count(&page.items, |view| view.release.releaseddt().is_some());
    let all = page.total;
    ReleaseListView {
        state: None,
        search: None,
        unreleased: all - released,
        released,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The tag list `page` without a filter. The tags of the other pages are simple. A total below the
/// items given, of a test of the pagination block alone, counts no simple tag.
#[must_use]
pub fn tag_list(page: ResultPage<Tag>) -> TagListView {
    let scoped = count(&page.items, |tag| tag.tag_type() == TagType::Scoped);
    let all = page.total;
    TagListView {
        tag_type: None,
        search: None,
        simple: all.saturating_sub(scoped),
        scoped,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The member list `page` without a filter. The members of the other pages have the role `member`.
#[must_use]
pub fn member_list(page: ResultPage<ProjectMember>) -> MemberListView {
    let of = |role| count(&page.items, |member| member.role == role);
    let (owner, viewer) = (of(Role::Owner), of(Role::Viewer));
    let all = page.total;
    MemberListView {
        role: None,
        search: None,
        owner,
        member: all - owner - viewer,
        viewer,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The list of readable projects `page` without a filter.
#[must_use]
pub fn project_list(page: ResultPage<ReadableProject>) -> ProjectListView {
    ProjectListView {
        search: None,
        empty: (page.total == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The administration list that a [`World`] holds until [`World::new`] builds it.
fn no_administered() -> AdministeredProjectListView {
    AdministeredProjectListView {
        page: whole(Vec::new()),
        search: None,
        empty: Some(EmptyPlanningList::Project),
    }
}

/// `projects` as an administrator manages them: the first with one member, its owner `owner`, each
/// other with one more member and one more owner, the last of them without a name.
#[must_use]
pub fn administered_list(
    projects: &ProjectListView,
    owner: &UserRef,
) -> AdministeredProjectListView {
    let items = projects
        .page
        .items
        .iter()
        .zip(1_u32..)
        .map(|(project, i)| AdministeredProject {
            id: ProjectId::new(u16::try_from(i).expect("project id")),
            name: project.name.clone(),
            role: project.role,
            members: i,
            owners: std::iter::once(owner.clone())
                .chain((2..=i).map(|n| user(40 + n, None)))
                .collect(),
        })
        .collect();
    AdministeredProjectListView {
        search: None,
        empty: projects.empty,
        page: ResultPage {
            items,
            total: projects.page.total,
            limit: projects.page.limit,
            offset: projects.page.offset,
            order: projects.page.order,
        },
    }
}

/// The board list `page` without a filter.
#[must_use]
pub fn board_list(page: ResultPage<BoardSummary>) -> BoardListView {
    BoardListView {
        search: None,
        empty: (page.total == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The user list `page` without a filter. The users of the other pages are active.
#[must_use]
pub fn user_list(page: ResultPage<AdminUserView>) -> UserListView {
    let deactivated = count(&page.items, |view| view.is_deactivated);
    let all = page.total;
    UserListView {
        state: None,
        search: None,
        active: all - deactivated,
        deactivated,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The audit log `page` without a filter, newest first when the page has no order of its own. The
/// entries of the other pages are modifications.
#[must_use]
pub fn audit_list<E: Copy>(page: ResultPage<AuditEntryView<E>>) -> AuditListView<E> {
    let of = |action| count(&page.items, |view| view.entry.action() == action);
    let (create, delete) = (of(AuditAction::Create), of(AuditAction::Delete));
    let all = page.total;
    AuditListView {
        action: None,
        search: None,
        from: None,
        to: None,
        order: page.order.unwrap_or(ListOrder::Desc),
        create,
        modify: all - create - delete,
        delete,
        all,
        empty: (all == 0).then_some(EmptyPlanningList::Project),
        page,
    }
}

/// The list of comments `page`, of the Work Item of its first comment.
#[must_use]
pub fn comment_list(page: ResultPage<CommentView>) -> CommentListView {
    CommentListView {
        wiid: page
            .items
            .first()
            .map_or_else(|| wid(1), |view| view.comment.wiid()),
        page,
    }
}

/// The page number of `page`, for the fixtures: the handlers take it from the address.
#[must_use]
pub fn number<T>(page: &ResultPage<T>) -> u32 {
    u32::try_from(page.offset / u64::from(SIZE)).expect("page") + 1
}

/// The place of `page` in the children of an item page.
#[must_use]
pub fn children_at<T>(page: &ResultPage<T>) -> ChildrenAt {
    ChildrenAt {
        page: number(page),
        limit: None,
    }
}

/// The place of `page` in a list shown in the order `order`.
#[must_use]
pub fn at<T>(page: &ResultPage<T>, order: Option<ListOrder>) -> ListAt {
    ListAt {
        page: number(page),
        order,
        limit: None,
    }
}

#[allow(clippy::too_many_lines, reason = "fixture data: one field per output")]
fn empty() -> World {
    let work_item = Wi::minimal(1, "A").build();
    let closed_sprint = sprint(
        1,
        "S",
        None,
        date(2026, 11, 2),
        date(2026, 11, 15),
        SprintState::Closed,
    );
    let released = release(1, "R", None, None, Some(date(2026, 11, 30)));
    let tag0 = tag(1, "t", None, None, None);
    let board0 = board(1, "B", &[], 1);
    let cards = whole(Vec::new());
    let detail = WorkItemDetail {
        item: work_item.clone(),
        assignee: None,
        tags: Vec::new(),
        blocked_by: Vec::new(),
        blocks: Vec::new(),
        can_close: false,
        can_reopen: false,
        can_block: false,
    };
    let panel = WorkItemPanelView {
        detail: detail.clone(),
        parent: None,
        sprint: None,
        release: None,
        open_blockers: 0,
        children: None,
        assignee_assignable: false,
    };
    World {
        variant: Variant::Empty,
        caller: PageCaller::new(CallerContext {
            user: user(1, None),
            photo: None,
            is_admin: false,
            csrf_token: CSRF.to_owned(),
        }),
        project: ProjectContext {
            name: project_name("demo"),
            role: Some(Role::Viewer),
            can_write: false,
            can_manage_settings: false,
        },
        settings: ProjectSettingsView {
            name: project_name("demo"),
            desc: None,
        },
        projects: project_list(whole(Vec::new())),
        administered: no_administered(),
        project_item: ReadableProject {
            name: project_name("demo"),
            role: None,
        },
        members: member_list(whole(Vec::new())),
        member: ProjectMember {
            user: user(2, None),
            email: None,
            role: Role::Viewer,
            has_photo: false,
        },
        search: UserSearchResult {
            items: Vec::new(),
            more: false,
        },
        search_multiple: false,
        work_items: whole(Vec::new()),
        wi_rows: no_rows(),
        wi_row: row(work_item.clone()),
        work_item: work_item.clone(),
        work_item_view: view(work_item.clone()),
        // The create form offers one nameless member
        // (FR-WI-038, `User #<id>`).
        assignee_options: AssigneeOptions {
            members: vec![user(2, None)],
        },
        form_parent: None,
        bulk_options: BulkEditOptions::default(),
        bulk_fields: bulk_fields(Variant::Empty),
        creation: CreationOptions {
            project: project_name("demo"),
            parent: None,
            kinds: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
            assignees: Vec::new(),
        },
        parents: WorkItemCandidates::default(),
        links: WorkItemCandidates::default(),
        bulk_result: BulkEditResult::default(),
        options: FilterOptions {
            sprints: Vec::new(),
            releases: Vec::new(),
            assignees: Vec::new(),
        },
        wi_filter: AppliedFilter::default(),
        board_query: String::new(),
        suggestions: FilterSuggestions {
            fields: FilterField::ALL[..6].to_vec(),
            ..FilterSuggestions::default()
        },
        detail,
        page: bare_page(panel.clone()),
        activity: no_activity(),
        activity_at: ActivityAt::FIRST,
        panel,
        children: whole(Vec::new()),
        comments: whole(Vec::new()),
        comment_view: CommentView {
            comment: comment(1, 1, CommentKind::Note, "N", 2, None),
            author: user(2, None),
            can_edit: false,
            can_delete: false,
        },
        tags: tag_list(whole(Vec::new())),
        tag_options: TagOptions { tags: Vec::new() },
        board_tags: BoardTagOptions::default(),
        new_board_tags: BoardTagOptions::default(),
        places: no_places(),
        tag: tag0,
        edited_tag: None,
        boards: board_list(whole(Vec::new())),
        board_view: board_view(&board0, &[], &cards, false),
        board: board_summary(&board0, &[]),
        card: BoardCardView {
            item: Wi::minimal(1, "A").build(),
            assignee: None,
            tags: Vec::new(),
            assignee_has_photo: false,
            sprint: None,
            release: None,
            overdue: false,
            open_blockers: 0,
            children: None,
        },
        column_cards: cards,
        sprints: sprint_list(whole(Vec::new())),
        planning_items: planning_items(Variant::Empty),
        sprint_view: sprint_view(closed_sprint, false),
        edited_sprint: None,
        releases: release_list(whole(Vec::new())),
        release_view: release_view(released, false),
        edited_release: None,
        project_audit: audit_list(whole(Vec::new())),
        platform_audit: audit_list(whole(Vec::new())),
        order: None,
        tokens: whole(Vec::new()),
        token: TokenView {
            id: TokenId::new(1).expect("token id"),
            kind: TokenKind::Login,
            deviceid: device(),
            issueddt: datetime(2026, 11, 1, 0, 0, 0),
            expiresdt: datetime(2026, 12, 1, 0, 0, 0),
            last_use: None,
            revoked: true,
            can_revoke: false,
        },
        consent: consent(user(2, None), TokenKind::SetupToken),
        admin_users: user_list(whole(Vec::new())),
        admin_user: AdminUserView {
            user: user(2, None),
            is_admin: false,
            is_deactivated: false,
            can_deactivate: false,
            can_reactivate: false,
            can_grant_admin: false,
            can_remove_admin: false,
            email: None,
            has_photo: false,
        },
        profile: profile(1, None, None, None, false),
        profile_path: ProfilePath::Own,
        user_card: UserCard {
            user: user(2, None),
            has_photo: false,
        },
        error_status: 404,
        error_heading: "Not found",
        error_message: "This item was not found. It may have been deleted, or you may not have access to it.",
        error_fields: Vec::new(),
        error_code: "NOT_FOUND",
        error_requirement: None,
        gantt: GanttView {
            sprint: None,
            release: None,
            axis: None,
            rows: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
        },
        gantt_filters: GanttFilters::default(),
        overview: overview_of(no_totals()),
    }
}

#[allow(clippy::too_many_lines, reason = "fixture data: one field per output")]
fn typical() -> World {
    let tags = vec![
        tag(1, "bug", None, Some(0x00d6_3a2f), Some("A defect to fix.")),
        tag(2, "priority", Some("high"), Some(0x0000_7acc), None),
        tag(3, "frontend", None, None, None),
    ];
    let work_items: Vec<WorkItem> = vec![
        Wi {
            id: 10,
            kind: WorkItemKind::Feature,
            title: "Sign-in with the identity provider",
            desc: "Users sign in through OIDC.",
            parent: Some((2, WorkItemKind::Epic)),
            planstart: Some(date(2026, 12, 1)),
            planend: Some(date(2026, 12, 12)),
            starteddt: Some(datetime_ms((2026, 12, 1), (9, 0, 0), 750)),
            closeddt: None,
            sprint: None,
            release: Some(1),
        }
        .build(),
        Wi {
            id: 11,
            kind: WorkItemKind::UserStory,
            title: "As a user I can see my projects",
            desc: "The project list.",
            parent: Some((10, WorkItemKind::Feature)),
            planstart: Some(date(2026, 12, 1)),
            planend: None,
            starteddt: None,
            closeddt: None,
            sprint: Some(2),
            release: Some(1),
        }
        .build(),
        Wi {
            id: 12,
            kind: WorkItemKind::Defect,
            title: "Logout keeps the session",
            desc: "The session row is not deleted.",
            parent: None,
            planstart: None,
            planend: None,
            starteddt: Some(datetime_ms((2026, 11, 29), (8, 30, 0), 0)),
            closeddt: Some(datetime_ms((2026, 11, 30), (14, 5, 9), 999)),
            sprint: Some(2),
            release: None,
        }
        .build(),
    ];
    let detail_item = work_items[0].clone();
    let card_page = paged(
        vec![
            BoardCardView {
                item: work_items[0].clone(),
                assignee: Some(user(2, Some("Ana Silva"))),
                tags: vec![tags[0].clone(), tags[1].clone()],
                assignee_has_photo: false,
                sprint: None,
                release: None,
                overdue: false,
                open_blockers: 0,
                children: None,
            },
            BoardCardView {
                item: work_items[1].clone(),
                assignee: None,
                tags: Vec::new(),
                assignee_has_photo: false,
                sprint: None,
                release: None,
                overdue: false,
                open_blockers: 0,
                children: None,
            },
        ],
        120,
        1,
    );
    let board0 = board(1, "Delivery", &tags[..2], 1);
    let sprints = vec![
        sprint(
            3,
            "Sprint 3",
            Some("Finish sign-in."),
            date(2026, 11, 30),
            date(2026, 12, 13),
            SprintState::Planned,
        ),
        sprint(
            2,
            "Sprint 2",
            Some("Project list."),
            date(2026, 11, 16),
            date(2026, 11, 29),
            SprintState::Active,
        ),
    ];
    let releases = vec![
        release(
            1,
            "1.0.0",
            Some("First release."),
            Some(date(2026, 12, 15)),
            None,
        ),
        release(
            2,
            "0.9.0",
            None,
            Some(date(2026, 11, 20)),
            Some(date(2026, 11, 21)),
        ),
    ];
    let project = ProjectContext {
        name: project_name("demo"),
        role: Some(Role::Member),
        can_write: true,
        can_manage_settings: false,
    };
    let comment_views = vec![
        CommentView {
            comment: comment(
                1,
                10,
                CommentKind::Decision,
                "Use the authorization code flow.",
                2,
                None,
            ),
            author: user(2, Some("Ana Silva")),
            can_edit: true,
            can_delete: true,
        },
        CommentView {
            comment: comment(
                2,
                10,
                CommentKind::Test,
                "All tests pass.",
                3,
                Some(datetime(2026, 12, 1, 8, 0, 0)),
            ),
            author: user(3, Some("Rui Costa")),
            can_edit: false,
            can_delete: false,
        },
    ];
    let detail = WorkItemDetail {
        item: detail_item,
        assignee: Some(user(2, Some("Ana Silva"))),
        tags: vec![tags[0].clone()],
        blocked_by: vec![wid(12)],
        blocks: Vec::new(),
        can_close: true,
        can_reopen: false,
        // A feature: it cannot block (FR-WI-009).
        can_block: false,
    };
    let panel = WorkItemPanelView {
        detail: detail.clone(),
        parent: Some(ParentTitle {
            id: wid(2),
            title: title("Identity and access"),
        }),
        sprint: None,
        release: Some(ReleaseOption {
            id: releases[0].id,
            name: releases[0].name().clone(),
        }),
        open_blockers: 2,
        children: Some(progress(1, 3)),
        assignee_assignable: true,
    };
    World {
        variant: Variant::Typical,
        caller: PageCaller::new(CallerContext {
            user: user(2, Some("Ana Silva")),
            photo: Some(photo_version()),
            is_admin: false,
            csrf_token: CSRF.to_owned(),
        }),
        settings: ProjectSettingsView {
            name: project_name("demo"),
            desc: Some(long("The planner project.\nScrum and Kanban.")),
        },
        projects: project_list(paged(
            vec![
                ReadableProject {
                    name: project_name("demo"),
                    role: Some(Role::Member),
                },
                ReadableProject {
                    name: project_name("ops"),
                    role: Some(Role::Viewer),
                },
                ReadableProject {
                    name: project_name("website"),
                    role: Some(Role::Owner),
                },
            ],
            120,
            1,
        )),
        administered: no_administered(),
        project_item: ReadableProject {
            name: project_name("website"),
            role: Some(Role::Owner),
        },
        members: member_list(paged(
            vec![
                ProjectMember {
                    user: user(2, Some("Ana Silva")),
                    email: Some("ana.silva@example.com".to_owned()),
                    role: Role::Owner,
                    has_photo: true,
                },
                ProjectMember {
                    user: user(3, Some("Rui Costa")),
                    email: None,
                    role: Role::Member,
                    has_photo: false,
                },
            ],
            120,
            1,
        )),
        member: ProjectMember {
            user: user(3, Some("Rui Costa")),
            email: None,
            role: Role::Member,
            has_photo: false,
        },
        search: UserSearchResult {
            items: vec![user(3, Some("Rui Costa")), user(4, Some("Rita Lopes"))],
            more: false,
        },
        search_multiple: false,
        wi_rows: no_rows(),
        wi_row: row(work_items[0].clone()),
        work_item: work_items[2].clone(),
        // A nameless assignee reads `User #4` (FR-IDN-031).
        work_item_view: assigned(work_items[2].clone(), Some(user(4, None))),
        assignee_options: AssigneeOptions {
            members: vec![user(2, Some("Ana Silva")), user(3, Some("Rui Costa"))],
        },
        form_parent: Some((work_items[0].id, work_items[0].kind())),
        bulk_options: BulkEditOptions::default(),
        bulk_fields: bulk_fields(Variant::Empty),
        creation: CreationOptions {
            project: project_name("demo"),
            parent: None,
            kinds: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
            assignees: Vec::new(),
        },
        parents: WorkItemCandidates::default(),
        links: WorkItemCandidates::default(),
        bulk_result: BulkEditResult::default(),
        options: FilterOptions {
            sprints: sprints
                .iter()
                .map(|s| SprintOption {
                    id: s.id,
                    name: s.name().clone(),
                })
                .collect(),
            releases: releases
                .iter()
                .map(|r| ReleaseOption {
                    id: r.id,
                    name: r.name().clone(),
                })
                .collect(),
            assignees: vec![
                user(2, Some("Ana Silva")),
                user(3, Some("Rui Costa")),
                user(4, None),
            ],
        },
        board_query: String::new(),
        wi_filter: AppliedFilter {
            tokens: vec![
                token(
                    FilterField::Assignee,
                    FilterOp::Is,
                    vec![FilterValue::User(user(3, Some("Rui Costa")))],
                ),
                token(
                    FilterField::Sprint,
                    FilterOp::Is,
                    vec![FilterValue::Sprint(SprintOption {
                        id: SprintId::new(2),
                        name: name200("Sprint 2"),
                    })],
                ),
            ],
            search: Some("sign in".to_owned()),
        },
        suggestions: FilterSuggestions {
            field: Some(FilterField::Assignee),
            op: Some(FilterOp::IsNot),
            values: vec![
                FilterValue::Special(SpecialValue::Me),
                FilterValue::User(user(2, Some("Ana Silva"))),
                FilterValue::User(user(4, None)),
            ],
            ..FilterSuggestions::default()
        },
        detail,
        page: bare_page(panel.clone()),
        activity: no_activity(),
        activity_at: ActivityAt::FIRST,
        panel,
        children: whole(vec![WorkItemRowView {
            assignee: Some(user(3, Some("Rui Costa"))),
            assignee_has_photo: true,
            tags: vec![tags[0].clone()],
            sprint: Some(SprintOption {
                id: sprints[1].id,
                name: sprints[1].name().clone(),
            }),
            ..row(work_items[1].clone())
        }]),
        comments: paged(comment_views.clone(), 120, 1),
        comment_view: comment_views[0].clone(),
        work_items: paged(
            work_items
                .into_iter()
                .zip([
                    Some(user(2, Some("Ana Silva"))),
                    Some(user(3, Some("Rui Costa"))),
                    None,
                ])
                .map(|(item, assignee)| assigned(item, assignee))
                .collect(),
            120,
            1,
        ),
        tag: tags[1].clone(),
        edited_tag: Some(tags[0].clone()),
        boards: board_list(whole(vec![
            board_summary(&board0, &tags),
            board_summary(&board(2, "Support", &tags[2..], 10), &tags),
        ])),
        board_view: {
            let mut view = board_view(&board0, &tags, &card_page, true);
            view.filter = AppliedFilter {
                tokens: vec![
                    token(
                        FilterField::Assignee,
                        FilterOp::Is,
                        vec![FilterValue::Special(SpecialValue::None)],
                    ),
                    token(
                        FilterField::Tag,
                        FilterOp::Is,
                        vec![FilterValue::Tag(tags[0].clone())],
                    ),
                ],
                search: None,
            };
            view.switcher = BoardSwitcher {
                boards: vec![board_ref(1, "Development"), board_ref(2, "Support")],
                more: false,
                recent: Vec::new(),
            };
            // FR-KBN-037: `2/1` over its limit (red, stated in text), `2/5` within it.
            view.columns[1].wip_limit = Some(WipLimit::new(1).expect("limit"));
            view.columns[1].wip_exceeded = true;
            view.columns[2].wip_limit = Some(WipLimit::new(5).expect("limit"));
            view
        },
        board: board_summary(&board0, &tags),
        tag_options: TagOptions { tags: tags.clone() },
        board_tags: BoardTagOptions::default(),
        new_board_tags: BoardTagOptions::default(),
        places: no_places(),
        tags: tag_list(whole(tags)),
        card: card_page.items[0].clone(),
        column_cards: card_page,
        planning_items: planning_items(Variant::Typical),
        sprint_view: sprint_view(sprints[0].clone(), true),
        edited_sprint: Some(sprints[0].clone()),
        sprints: sprint_list(paged(
            sprints.into_iter().map(|s| sprint_view(s, true)).collect(),
            120,
            1,
        )),
        release_view: release_view(releases[0].clone(), true),
        edited_release: Some(releases[0].clone()),
        releases: release_list(whole(
            releases
                .into_iter()
                .map(|r| release_view(r, true))
                .collect(),
        )),
        project_audit: audit_list(paged(
            vec![
                AuditEntryView {
                    entry: audit_entry(
                        1,
                        2,
                        DeviceId::Gui,
                        AuditAction::Create,
                        ProjectAuditEntity::WorkItem,
                        123,
                    ),
                    user: user(2, Some("Ana Silva")),
                },
                AuditEntryView {
                    entry: audit_entry(
                        2,
                        3,
                        DeviceId::Device(device()),
                        AuditAction::Modify,
                        ProjectAuditEntity::Comment,
                        7,
                    ),
                    user: user(3, Some("Rui Costa")),
                },
            ],
            120,
            1,
        )),
        platform_audit: audit_list(whole(vec![AuditEntryView {
            entry: audit_entry(
                1,
                1,
                DeviceId::Gui,
                AuditAction::Create,
                PlatformAuditEntity::Project,
                1,
            ),
            user: user(1, Some("Admin")),
        }])),
        order: None,
        tokens: paged(
            vec![TokenView {
                id: TokenId::new(5).expect("token id"),
                kind: TokenKind::Login,
                deviceid: device(),
                issueddt: datetime(2026, 11, 30, 14, 5, 9),
                expiresdt: datetime(2026, 12, 30, 14, 5, 9),
                last_use: Some(datetime(2026, 11, 30, 14, 5, 9)),
                revoked: false,
                can_revoke: true,
            }],
            120,
            1,
        ),
        token: TokenView {
            id: TokenId::new(5).expect("token id"),
            kind: TokenKind::Login,
            deviceid: device(),
            issueddt: datetime(2026, 11, 30, 14, 5, 9),
            expiresdt: datetime(2026, 12, 30, 14, 5, 9),
            last_use: Some(datetime(2026, 12, 1, 9, 15, 0)),
            revoked: false,
            can_revoke: true,
        },
        consent: consent(user(1, Some("Admin")), TokenKind::Login),
        admin_users: user_list(paged(
            vec![
                AdminUserView {
                    user: user(1, Some("Admin")),
                    is_admin: true,
                    is_deactivated: false,
                    can_deactivate: true,
                    can_reactivate: false,
                    can_grant_admin: false,
                    can_remove_admin: true,
                    email: Some("admin@example.com".to_owned()),
                    has_photo: true,
                },
                AdminUserView {
                    user: user(3, Some("Rui Costa")),
                    is_admin: false,
                    is_deactivated: false,
                    can_deactivate: true,
                    can_reactivate: false,
                    can_grant_admin: true,
                    can_remove_admin: false,
                    email: None,
                    has_photo: false,
                },
            ],
            120,
            1,
        )),
        admin_user: AdminUserView {
            user: user(3, Some("Rui Costa")),
            is_admin: false,
            is_deactivated: false,
            can_deactivate: true,
            can_reactivate: false,
            can_grant_admin: true,
            can_remove_admin: false,
            email: None,
            has_photo: false,
        },
        profile: profile(
            2,
            Some("Ana Silva"),
            Some("ana@example.com"),
            Some("Ana"),
            true,
        ),
        profile_path: ProfilePath::Own,
        user_card: UserCard {
            user: user(3, Some("Rui Costa")),
            has_photo: true,
        },
        error_status: 409,
        error_heading: "Could not make this change",
        error_message: "Another Sprint of this project is already active. Close it first.",
        error_fields: Vec::new(),
        error_code: "SPRINT_ALREADY_ACTIVE",
        error_requirement: Some("FR-SPR-008"),
        gantt: GanttView {
            sprint: None,
            release: Some(ReleaseId::new(1)),
            axis: Some(axis(date(2026, 11, 16), 30)),
            rows: vec![
                GanttRow {
                    plan: Some(span(15, 26, false)),
                    history: Some(history(15, 15, false, true)),
                    ..gantt_row(10, "Sign-in with the identity provider")
                },
                GanttRow {
                    plan_marker: Some(15),
                    ..gantt_row(11, "As a user I can see my projects")
                },
                GanttRow {
                    history: Some(history(13, 14, false, false)),
                    ..gantt_row(12, "Logout keeps the session")
                },
            ],
            sprints: vec![
                gantt_sprint(2, "Sprint 2", span(0, 13, false)),
                gantt_sprint(3, "Sprint 3", span(14, 27, false)),
            ],
            releases: vec![
                gantt_release(1, "1.0.0", Some(29), None),
                gantt_release(2, "0.9.0", Some(4), Some(5)),
            ],
        },
        gantt_filters: GanttFilters {
            sprint: None,
            release: Some(1),
        },
        overview: overview_of(typical_totals()),
        project,
    }
}

/// The project name of 50 characters, the maximum of FR-PRJ-005.
#[must_use]
pub fn long_project_name() -> ProjectName {
    project_name(&format!("p{}", "x_9".repeat(16) + "z"))
}

/// The assignee of the `i`-th maximal Work Item: the payload user, a nameless user, or none, in
/// turn.
fn maximal_assignee(i: u32) -> Option<UserRef> {
    match i % 3 {
        1 => Some(user(1, Some(XSS))),
        2 => Some(user(9, None)),
        _ => None,
    }
}

#[allow(clippy::too_many_lines, reason = "fixture data: one field per output")]
fn maximal() -> World {
    let t200 = payload(200);
    let text = format!("{XSS}\nSecond line of a long description.");
    let tags: Vec<Tag> = (1..=50_u16)
        .map(|i| {
            let name = format!("tag-{i:02}-{}", "n".repeat(42));
            tag(
                i,
                &name,
                Some(&"v".repeat(50)),
                Some(0x00ff_ffff - u32::from(i)),
                Some(&text),
            )
        })
        .collect();
    let work_items: Vec<WorkItem> = (1..=10_u32)
        .map(|i| {
            let closed = i % 2 == 0;
            Wi {
                id: 100 + i,
                kind: if i == 10 {
                    WorkItemKind::Issue
                } else {
                    WorkItemKind::Task
                },
                title: &t200,
                desc: &text,
                parent: (i != 10).then_some((99, WorkItemKind::UserStory)),
                // Inverted dates (FR-WI-014): the start is later than the end.
                planstart: Some(date(2026, 12, 20)),
                planend: Some(date(2026, 12, 1)),
                starteddt: Some(datetime_ms((2026, 12, 31), (23, 59, 59), 999)),
                closeddt: closed.then(|| datetime_ms((2026, 12, 1), (0, 0, 0), 0)),
                sprint: (i != 10).then_some(u16::MAX),
                release: (i != 10).then_some(u16::MAX),
            }
            .build()
        })
        .collect();
    let all_kinds = planner_web::templates::comments::COMMENT_KINDS;
    let comment_views: Vec<CommentView> = all_kinds
        .iter()
        .zip(1_u32..)
        .map(|((kind, _), i)| CommentView {
            comment: comment(
                i,
                101,
                *kind,
                &text,
                if i % 2 == 0 { 9 } else { 1 },
                Some(datetime(2026, 12, 31, 23, 59, 59)),
            ),
            author: if i % 2 == 0 {
                user(9, None)
            } else {
                user(1, Some(XSS))
            },
            can_edit: true,
            can_delete: true,
        })
        .collect();
    // The card fixture carries every tag (FR-KBN-019); the board's cards carry two each, so the
    // 52 columns stay readable in the snapshot.
    // Every element of FR-KBN-040: Sprint, Release, overdue `planend`, open blockers, child
    // progress and the assignee's photo.
    let card = BoardCardView {
        item: work_items[0].clone(),
        assignee: Some(user(1, Some(XSS))),
        tags: tags.clone(),
        assignee_has_photo: true,
        sprint: Some(SprintOption {
            id: SprintId::new(3),
            name: name200(&t200),
        }),
        release: Some(ReleaseOption {
            id: ReleaseId::new(2),
            name: name200(&t200),
        }),
        overdue: true,
        open_blockers: 2,
        children: Some((1, 3)),
    };
    let cards = paged(
        work_items
            .iter()
            .take(3)
            .zip([Some(user(9, None)), None, Some(user(1, Some(XSS)))])
            .map(|(item, assignee)| BoardCardView {
                item: item.clone(),
                assignee,
                assignee_has_photo: false,
                tags: tags[..2].to_vec(),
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
    let board0 = board(u16::MAX - 1, &t200, &tags, 100);
    let sprints = vec![
        sprint(
            3,
            &t200,
            Some(&text),
            date(2026, 12, 14),
            date(2026, 12, 27),
            SprintState::Planned,
        ),
        sprint(
            2,
            &t200,
            Some(&text),
            date(2026, 11, 30),
            date(2026, 12, 13),
            SprintState::Active,
        ),
        sprint(
            1,
            &t200,
            Some(&text),
            date(2026, 11, 16),
            date(2026, 11, 29),
            SprintState::Closed,
        ),
    ];
    let releases = vec![
        release(2, &t200, Some(&text), Some(date(2026, 12, 31)), None),
        release(
            1,
            &t200,
            Some(&text),
            Some(date(2024, 2, 29)),
            Some(date(2024, 3, 1)),
        ),
    ];
    let name = long_project_name();
    let nameless_admin = AdminUserView {
        user: user(9, None),
        is_admin: true,
        is_deactivated: true,
        can_deactivate: true,
        can_reactivate: true,
        can_grant_admin: true,
        can_remove_admin: true,
        email: Some(XSS.to_owned()),
        has_photo: true,
    };
    let detail = WorkItemDetail {
        item: work_items[9].clone(),
        assignee: Some(user(9, None)),
        tags: tags[..25].to_vec(),
        blocked_by: vec![wid(1), wid(2)],
        blocks: vec![wid(3), wid(16_777_215)],
        can_close: true,
        can_reopen: true,
        can_block: true,
    };
    let panel = WorkItemPanelView {
        detail: detail.clone(),
        parent: Some(ParentTitle {
            id: wid(99),
            title: title(&t200),
        }),
        sprint: Some(SprintOption {
            id: sprints[0].id,
            name: sprints[0].name().clone(),
        }),
        release: Some(ReleaseOption {
            id: releases[0].id,
            name: releases[0].name().clone(),
        }),
        open_blockers: 1,
        children: Some(progress(0, 1_000)),
        // User 9 is not in `assignee_options` (FR-WI-034).
        assignee_assignable: false,
    };
    World {
        variant: Variant::Maximal,
        caller: PageCaller::new(CallerContext {
            user: user(1, Some(XSS)),
            photo: Some(photo_version()),
            is_admin: true,
            csrf_token: CSRF.to_owned(),
        }),
        project: ProjectContext {
            name: name.clone(),
            role: None,
            can_write: true,
            can_manage_settings: true,
        },
        settings: ProjectSettingsView {
            name: name.clone(),
            desc: Some(long(&text)),
        },
        projects: project_list(paged(
            vec![
                ReadableProject {
                    name: name.clone(),
                    role: None,
                },
                ReadableProject {
                    name: project_name("demo"),
                    role: Some(Role::Owner),
                },
            ],
            1_000,
            10,
        )),
        administered: no_administered(),
        project_item: ReadableProject {
            name: name.clone(),
            role: None,
        },
        members: member_list(paged(
            vec![
                ProjectMember {
                    user: user(1, Some(XSS)),
                    email: Some(format!("{XSS}@example.com")),
                    role: Role::Owner,
                    has_photo: true,
                },
                ProjectMember {
                    user: user(9, None),
                    email: None,
                    role: Role::Viewer,
                    has_photo: false,
                },
            ],
            1_000,
            10,
        )),
        member: ProjectMember {
            user: user(9, None),
            email: Some("nameless@example.com".to_owned()),
            role: Role::Viewer,
            has_photo: false,
        },
        search: UserSearchResult {
            items: (1..=20)
                .map(|i| {
                    if i % 2 == 0 {
                        user(i, None)
                    } else {
                        user(i, Some(XSS))
                    }
                })
                .collect(),
            more: true,
        },
        search_multiple: true,
        wi_rows: no_rows(),
        wi_row: row(work_items[0].clone()),
        work_item: work_items[1].clone(),
        work_item_view: assigned(work_items[1].clone(), Some(user(9, None))),
        // The detail's assignee (user 9) is not among them: "(not assignable)" (FR-WI-034).
        assignee_options: AssigneeOptions {
            members: vec![user(1, Some(XSS))],
        },
        form_parent: Some((wid(99), WorkItemKind::UserStory)),
        bulk_options: BulkEditOptions::default(),
        bulk_fields: bulk_fields(Variant::Empty),
        creation: CreationOptions {
            project: project_name("demo"),
            parent: None,
            kinds: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
            assignees: Vec::new(),
        },
        parents: WorkItemCandidates::default(),
        links: WorkItemCandidates::default(),
        bulk_result: BulkEditResult::default(),
        options: FilterOptions {
            sprints: sprints
                .iter()
                .map(|s| SprintOption {
                    id: s.id,
                    name: s.name().clone(),
                })
                .collect(),
            releases: releases
                .iter()
                .map(|r| ReleaseOption {
                    id: r.id,
                    name: r.name().clone(),
                })
                .collect(),
            assignees: vec![user(1, Some(XSS)), user(9, None)],
        },
        board_query: String::new(),
        wi_filter: AppliedFilter {
            tokens: vec![
                token(
                    FilterField::Assignee,
                    FilterOp::Is,
                    vec![FilterValue::User(user(35, None))],
                ),
                token(
                    FilterField::Assignee,
                    FilterOp::IsNot,
                    vec![
                        FilterValue::Special(SpecialValue::Me),
                        FilterValue::User(user(1, Some(XSS))),
                    ],
                ),
                token(
                    FilterField::Tag,
                    FilterOp::IsOneOf,
                    tags[..3].iter().cloned().map(FilterValue::Tag).collect(),
                ),
                token(
                    FilterField::Release,
                    FilterOp::IsNot,
                    vec![FilterValue::Special(SpecialValue::Released)],
                ),
                token(
                    FilterField::Kind,
                    FilterOp::IsOneOf,
                    vec![
                        FilterValue::Kind(WorkItemKind::Defect),
                        FilterValue::Kind(WorkItemKind::Issue),
                    ],
                ),
                token(
                    FilterField::Parent,
                    FilterOp::Is,
                    vec![FilterValue::WorkItem(wid(99))],
                ),
                token(
                    FilterField::State,
                    FilterOp::Is,
                    vec![FilterValue::State(
                        planner_business_contracts::dto::WorkItemState::Open,
                    )],
                ),
            ],
            search: Some(XSS.to_owned()),
        },
        suggestions: FilterSuggestions {
            field: Some(FilterField::Tag),
            op: Some(FilterOp::Is),
            values: std::iter::once(FilterValue::Special(SpecialValue::None))
                .chain(std::iter::once(FilterValue::Special(SpecialValue::Any)))
                .chain(tags[..20].iter().cloned().map(FilterValue::Tag))
                .collect(),
            more: true,
            ..FilterSuggestions::default()
        },
        detail,
        page: bare_page(panel.clone()),
        activity: no_activity(),
        activity_at: ActivityAt::FIRST,
        panel,
        children: paged(
            work_items
                .iter()
                .cloned()
                .zip((1..).map(maximal_assignee))
                .map(|(item, assignee)| WorkItemRowView {
                    assignee,
                    ..row(item)
                })
                .collect(),
            1_000,
            10,
        ),
        comments: paged(comment_views.clone(), 1_000, 10),
        comment_view: comment_views[1].clone(),
        work_items: paged(
            work_items
                .into_iter()
                .zip((1..).map(maximal_assignee))
                .map(|(item, assignee)| assigned(item, assignee))
                .collect(),
            1_000,
            10,
        ),
        tag: tags[0].clone(),
        edited_tag: Some(tags[0].clone()),
        boards: board_list(paged(vec![board_summary(&board0, &tags)], 1_000, 10)),
        board_view: {
            let mut view = board_view(&board0, &tags, &cards, true);
            view.filter = AppliedFilter {
                tokens: vec![
                    token(
                        FilterField::Assignee,
                        FilterOp::IsOneOf,
                        vec![
                            FilterValue::Special(SpecialValue::Me),
                            FilterValue::User(user(9, None)),
                        ],
                    ),
                    token(
                        FilterField::Tag,
                        FilterOp::Is,
                        tags[..2].iter().cloned().map(FilterValue::Tag).collect(),
                    ),
                    token(
                        FilterField::Sprint,
                        FilterOp::Is,
                        vec![FilterValue::Special(SpecialValue::Current)],
                    ),
                ],
                search: Some(XSS.to_owned()),
            };
            view.switcher = BoardSwitcher {
                boards: (1..=200)
                    .map(|i| board_ref(i, &format!("Board {i}")))
                    .collect(),
                more: true,
                recent: vec![board_ref(7, XSS), board_ref(3, "Board 3")],
            };
            if let Some(column) = view.columns.get_mut(1) {
                column.wip_exceeded = true;
            }
            view
        },
        board: board_summary(&board0, &tags),
        card,
        column_cards: cards,
        tag_options: TagOptions { tags: tags.clone() },
        board_tags: BoardTagOptions::default(),
        new_board_tags: BoardTagOptions::default(),
        places: no_places(),
        tags: tag_list(paged(tags, 1_000, 10)),
        planning_items: planning_items(Variant::Maximal),
        sprint_view: SprintView {
            sprint: sprints[1].clone(),
            can_edit: true,
            can_activate: true,
            can_close: true,
            can_delete: true,
        },
        edited_sprint: Some(sprints[1].clone()),
        sprints: sprint_list(paged(
            sprints.into_iter().map(|s| sprint_view(s, true)).collect(),
            1_000,
            10,
        )),
        release_view: ReleaseView {
            release: releases[0].clone(),
            can_edit: true,
            can_release: true,
            can_delete: true,
        },
        edited_release: Some(releases[0].clone()),
        releases: release_list(paged(
            releases
                .into_iter()
                .map(|r| release_view(r, true))
                .collect(),
            1_000,
            10,
        )),
        project_audit: audit_list(paged(
            [
                ProjectAuditEntity::WorkItem,
                ProjectAuditEntity::Comment,
                ProjectAuditEntity::Tag,
                ProjectAuditEntity::Board,
                ProjectAuditEntity::Sprint,
                ProjectAuditEntity::Release,
                ProjectAuditEntity::Project,
            ]
            .into_iter()
            .zip(1_u32..)
            .map(|(entity, i)| AuditEntryView {
                entry: audit_entry(
                    i,
                    9,
                    DeviceId::Device(device()),
                    [
                        AuditAction::Create,
                        AuditAction::Modify,
                        AuditAction::Delete,
                    ][i as usize % 3],
                    entity,
                    16_777_215,
                ),
                user: if i % 2 == 0 {
                    user(9, None)
                } else {
                    user(1, Some(XSS))
                },
            })
            .collect(),
            1_000,
            10,
        )),
        platform_audit: audit_list(paged(
            [
                PlatformAuditEntity::Project,
                PlatformAuditEntity::User,
                PlatformAuditEntity::Role,
                PlatformAuditEntity::Token,
            ]
            .into_iter()
            .zip(1_u32..)
            .map(|(entity, i)| AuditEntryView {
                entry: audit_entry(i, 9, DeviceId::Gui, AuditAction::Delete, entity, i),
                user: user(9, None),
            })
            .collect(),
            1_000,
            10,
        )),
        order: Some(ListOrder::Desc),
        tokens: paged(
            vec![
                TokenView {
                    id: TokenId::new(16_777_215).expect("token id"),
                    kind: TokenKind::Login,
                    deviceid: device(),
                    issueddt: datetime(2024, 2, 29, 0, 0, 0),
                    expiresdt: datetime(2025, 2, 28, 23, 59, 59),
                    last_use: Some(datetime(2025, 1, 29, 23, 59, 59)),
                    revoked: false,
                    can_revoke: true,
                },
                TokenView {
                    id: TokenId::new(2).expect("token id"),
                    kind: TokenKind::SetupToken,
                    deviceid: device(),
                    issueddt: datetime(2026, 11, 30, 14, 5, 9),
                    expiresdt: datetime(2027, 11, 30, 14, 5, 9),
                    last_use: None,
                    revoked: true,
                    can_revoke: false,
                },
            ],
            1_000,
            10,
        ),
        token: TokenView {
            id: TokenId::new(16_777_215).expect("token id"),
            kind: TokenKind::Login,
            deviceid: device(),
            issueddt: datetime(2024, 2, 29, 0, 0, 0),
            expiresdt: datetime(2025, 2, 28, 23, 59, 59),
            last_use: None,
            revoked: false,
            can_revoke: true,
        },
        consent: consent(user(9, Some(XSS)), TokenKind::SetupToken),
        admin_users: user_list(paged(
            vec![
                nameless_admin.clone(),
                AdminUserView {
                    user: user(1, Some(XSS)),
                    ..nameless_admin.clone()
                },
            ],
            1_000,
            10,
        )),
        admin_user: nameless_admin,
        profile: profile(9, Some(XSS), Some(XSS), Some(&t200), true),
        profile_path: ProfilePath::Admin(uid(16_777_215)),
        user_card: UserCard {
            user: user(9, None),
            has_photo: true,
        },
        error_status: 400,
        error_heading: XSS,
        error_message: XSS,
        error_fields: vec![
            FieldError {
                field: XSS,
                code: XSS,
                requirement: Some(XSS),
                message: XSS,
            },
            FieldError::new("enddt", "END_BEFORE_START", Some("FR-SPR-017")),
        ],
        error_code: "VALIDATION_FAILED",
        error_requirement: Some("FR-SPR-017"),
        gantt: maximal_gantt(&t200),
        gantt_filters: GanttFilters {
            sprint: Some(2),
            release: Some(1),
        },
        overview: overview_of(maximal_totals()),
    }
}

/// Every mark of the chart, inverted bars included, over three months.
fn maximal_gantt(t200: &str) -> GanttView {
    GanttView {
        sprint: Some(SprintId::new(2)),
        release: Some(ReleaseId::new(1)),
        axis: Some(axis(date(2026, 11, 16), 62)),
        rows: vec![
            GanttRow {
                plan: Some(span(14, 34, true)),
                history: Some(history(15, 45, true, false)),
                ..gantt_row(101, t200)
            },
            GanttRow {
                plan_marker: Some(20),
                history: Some(history(20, 61, false, true)),
                ..gantt_row(102, t200)
            },
            GanttRow {
                plan: Some(span(0, 0, false)),
                close_marker: Some(30),
                ..gantt_row(103, t200)
            },
        ],
        sprints: vec![
            gantt_sprint(1, t200, span(0, 13, false)),
            gantt_sprint(2, t200, span(14, 27, true)),
        ],
        releases: vec![
            gantt_release(1, t200, Some(45), Some(46)),
            gantt_release(2, t200, None, Some(61)),
        ],
    }
}

/// The assignee token of `filter`, read as the pages' former assignee filter: a user id, or no
/// assignee (`assignee=None`, `assignee=none` or `no_assignee=true`); `None` without one.
#[must_use]
pub fn assignee_of(filter: &planner_business_contracts::dto::FilterInput) -> Option<AssigneeInput> {
    filter
        .pairs
        .iter()
        .find_map(|(key, value)| match (key.as_str(), value.as_str()) {
            ("assignee", "None" | "none") | ("no_assignee", "true") => {
                Some(AssigneeInput::Unassigned)
            }
            ("assignee", id) => id.parse().ok().map(AssigneeInput::User),
            _ => None,
        })
}
