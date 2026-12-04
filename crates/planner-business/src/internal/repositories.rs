//! The central repositories a unit uses, as one dependency (layered-architecture.md, Business
//! units; LA3, LA20).
//!
//! Every unit that serves a project-scoped operation uses `projects`, `users`, `project_roles`
//! and `tokens` for the permission check, and the central units also use
//! `refresh_credentials`, `auth_codes`, `sessions` and the central audit log (layered-architecture.md, Business units). Rather than
//! one type parameter per central repository on every `<Unit>Service`, a unit is generic over
//! one [`ICentralRepositories`], whose associated types name the repositories; dispatch stays
//! static (LA3). [`CentralRepositories`] is its implementation, built once by the
//! dependency-injection container and shared (LA20).

use planner_data::backend::IDataBackend;
use planner_data::repositories::{
    IAuthCodeRepository, IBlockingRepository, IBoardCardRepository, IBoardColumnRepository,
    IBoardRepository, ICentralAuditLogRepository, ICommentRepository, IProjectAuditLogRepository,
    IProjectRepository, IProjectRoleRepository, IProjectSettingsRepository,
    IRefreshCredentialRepository, IReleaseRepository, ISessionRepository, ISprintRepository,
    ITagRepository, ITokenRepository, IUserRepository, IWorkItemRepository, IWorkItemTagRepository,
};

use crate::internal::cards::CardMaintenance;
use crate::internal::clock::IClock;
use crate::internal::closing::ClosingRules;
use crate::internal::permission::PermissionCheck;

/// The repositories of the central database `planner` (layered-architecture.md, Repository
/// catalogue), one associated type each.
pub trait ICentralRepositories<B: IDataBackend>: Send + Sync {
    /// `planner`.`users`.
    type Users: IUserRepository<B> + Send + Sync;
    /// `planner`.`projects`.
    type Projects: IProjectRepository<B> + Send + Sync;
    /// `planner`.`project_roles`.
    type ProjectRoles: IProjectRoleRepository<B> + Send + Sync;
    /// `planner`.`tokens`.
    type Tokens: ITokenRepository<B> + Send + Sync;
    /// `planner`.`refresh_credentials`.
    type RefreshCredentials: IRefreshCredentialRepository<B> + Send + Sync;
    /// `planner`.`auth_codes`.
    type AuthCodes: IAuthCodeRepository<B> + Send + Sync;
    /// `planner`.`sessions`.
    type Sessions: ISessionRepository<B> + Send + Sync;
    /// `planner`.`audit_log`.
    type AuditLog: ICentralAuditLogRepository<B> + Send + Sync;

    /// `planner`.`users`.
    fn users(&self) -> &Self::Users;
    /// `planner`.`projects`.
    fn projects(&self) -> &Self::Projects;
    /// `planner`.`project_roles`.
    fn project_roles(&self) -> &Self::ProjectRoles;
    /// `planner`.`tokens`.
    fn tokens(&self) -> &Self::Tokens;
    /// `planner`.`refresh_credentials`.
    fn refresh_credentials(&self) -> &Self::RefreshCredentials;
    /// `planner`.`auth_codes`.
    fn auth_codes(&self) -> &Self::AuthCodes;
    /// `planner`.`sessions`.
    fn sessions(&self) -> &Self::Sessions;
    /// `planner`.`audit_log`.
    fn audit_log(&self) -> &Self::AuditLog;

    /// The permission check over these repositories, with `clock` for the token expiry
    /// (data-integrity-and-concurrency.md, Permission check in writes).
    fn permission<'a, C: IClock>(
        &'a self,
        clock: &'a C,
    ) -> PermissionCheck<'a, Self::Projects, Self::Users, Self::ProjectRoles, Self::Tokens, C> {
        PermissionCheck::new(
            self.projects(),
            self.users(),
            self.project_roles(),
            self.tokens(),
            clock,
        )
    }
}

/// The central repositories, one value each (LA2 naming: `ICentralRepositories` /
/// `CentralRepositories`).
#[derive(Debug)]
pub struct CentralRepositories<U, P, R, T, F, C, S, A> {
    users: U,
    projects: P,
    project_roles: R,
    tokens: T,
    refresh_credentials: F,
    auth_codes: C,
    sessions: S,
    audit_log: A,
}

impl<U, P, R, T, F, C, S, A> CentralRepositories<U, P, R, T, F, C, S, A> {
    /// The central repositories.
    #[expect(
        clippy::too_many_arguments,
        reason = "one repository per central table (layered-architecture.md, Repository catalogue)"
    )]
    #[must_use]
    pub const fn new(
        users: U,
        projects: P,
        project_roles: R,
        tokens: T,
        refresh_credentials: F,
        auth_codes: C,
        sessions: S,
        audit_log: A,
    ) -> Self {
        Self {
            users,
            projects,
            project_roles,
            tokens,
            refresh_credentials,
            auth_codes,
            sessions,
            audit_log,
        }
    }
}

impl<B, U, P, R, T, F, C, S, A> ICentralRepositories<B>
    for CentralRepositories<U, P, R, T, F, C, S, A>
where
    B: IDataBackend,
    U: IUserRepository<B> + Send + Sync,
    P: IProjectRepository<B> + Send + Sync,
    R: IProjectRoleRepository<B> + Send + Sync,
    T: ITokenRepository<B> + Send + Sync,
    F: IRefreshCredentialRepository<B> + Send + Sync,
    C: IAuthCodeRepository<B> + Send + Sync,
    S: ISessionRepository<B> + Send + Sync,
    A: ICentralAuditLogRepository<B> + Send + Sync,
{
    type Users = U;
    type Projects = P;
    type ProjectRoles = R;
    type Tokens = T;
    type RefreshCredentials = F;
    type AuthCodes = C;
    type Sessions = S;
    type AuditLog = A;

    fn users(&self) -> &U {
        &self.users
    }

    fn projects(&self) -> &P {
        &self.projects
    }

    fn project_roles(&self) -> &R {
        &self.project_roles
    }

    fn tokens(&self) -> &T {
        &self.tokens
    }

    fn refresh_credentials(&self) -> &F {
        &self.refresh_credentials
    }

    fn auth_codes(&self) -> &C {
        &self.auth_codes
    }

    fn sessions(&self) -> &S {
        &self.sessions
    }

    fn audit_log(&self) -> &A {
        &self.audit_log
    }
}

/// The repositories of a project database `planner_<project>` a unit uses, as one dependency
/// (layered-architecture.md, Business units; LA3, LA20), one associated type each, like
/// [`ICentralRepositories`]. Each call names the project (`Scope = ProjectName`, LA7).
pub trait IProjectRepositories<B: IDataBackend>: Send + Sync {
    /// `project_settings`.
    type Settings: IProjectSettingsRepository<B> + Send + Sync;
    /// `sprints`.
    type Sprints: ISprintRepository<B> + Send + Sync;
    /// `releases`.
    type Releases: IReleaseRepository<B> + Send + Sync;
    /// `work_items`.
    type WorkItems: IWorkItemRepository<B> + Send + Sync;
    /// `blockings`.
    type Blockings: IBlockingRepository<B> + Send + Sync;
    /// `tags`.
    type Tags: ITagRepository<B> + Send + Sync;
    /// `work_item_tags`.
    type WorkItemTags: IWorkItemTagRepository<B> + Send + Sync;
    /// `comments`.
    type Comments: ICommentRepository<B> + Send + Sync;
    /// `boards`.
    type Boards: IBoardRepository<B> + Send + Sync;
    /// `board_columns`.
    type BoardColumns: IBoardColumnRepository<B> + Send + Sync;
    /// `board_cards`.
    type BoardCards: IBoardCardRepository<B> + Send + Sync;
    /// `audit_log` of the project.
    type AuditLog: IProjectAuditLogRepository<B> + Send + Sync;

    /// `project_settings`.
    fn settings(&self) -> &Self::Settings;
    /// `sprints`.
    fn sprints(&self) -> &Self::Sprints;
    /// `releases`.
    fn releases(&self) -> &Self::Releases;
    /// `work_items`.
    fn work_items(&self) -> &Self::WorkItems;
    /// `blockings`.
    fn blockings(&self) -> &Self::Blockings;
    /// `tags`.
    fn tags(&self) -> &Self::Tags;
    /// `work_item_tags`.
    fn work_item_tags(&self) -> &Self::WorkItemTags;
    /// `comments`.
    fn comments(&self) -> &Self::Comments;
    /// `boards`.
    fn boards(&self) -> &Self::Boards;
    /// `board_columns`.
    fn board_columns(&self) -> &Self::BoardColumns;
    /// `board_cards`.
    fn board_cards(&self) -> &Self::BoardCards;
    /// `audit_log` of the project.
    fn audit_log(&self) -> &Self::AuditLog;

    /// Card maintenance over these repositories (data-integrity-and-concurrency.md, Board card
    /// maintenance).
    #[allow(
        clippy::type_complexity,
        reason = "the component is generic over the five repositories it uses"
    )]
    fn cards(
        &self,
    ) -> CardMaintenance<
        '_,
        Self::Boards,
        Self::BoardColumns,
        Self::BoardCards,
        Self::WorkItemTags,
        Self::WorkItems,
    > {
        CardMaintenance::new(
            self.boards(),
            self.board_columns(),
            self.board_cards(),
            self.work_item_tags(),
            self.work_items(),
        )
    }

    /// The closing rules over these repositories (layered-architecture.md, Internal
    /// components).
    fn closing(&self) -> ClosingRules<'_, Self::WorkItems, Self::Blockings> {
        ClosingRules::new(self.work_items(), self.blockings())
    }
}

/// The repositories of a project database, one value each (LA2 naming:
/// `IProjectRepositories` / `ProjectRepositories`). Built once by the dependency-injection
/// container and shared (LA20).
#[derive(Debug)]
#[allow(
    clippy::struct_field_names,
    reason = "one field per repository, named after its table"
)]
pub struct ProjectRepositories<S, Sp, Re, W, Bl, T, WT, Co, Bo, BC, BK, A> {
    settings: S,
    sprints: Sp,
    releases: Re,
    work_items: W,
    blockings: Bl,
    tags: T,
    work_item_tags: WT,
    comments: Co,
    boards: Bo,
    board_columns: BC,
    board_cards: BK,
    audit_log: A,
}

impl<S, Sp, Re, W, Bl, T, WT, Co, Bo, BC, BK, A>
    ProjectRepositories<S, Sp, Re, W, Bl, T, WT, Co, Bo, BC, BK, A>
{
    /// The project repositories.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per repository of the project database"
    )]
    pub const fn new(
        settings: S,
        sprints: Sp,
        releases: Re,
        work_items: W,
        blockings: Bl,
        tags: T,
        work_item_tags: WT,
        comments: Co,
        boards: Bo,
        board_columns: BC,
        board_cards: BK,
        audit_log: A,
    ) -> Self {
        Self {
            settings,
            sprints,
            releases,
            work_items,
            blockings,
            tags,
            work_item_tags,
            comments,
            boards,
            board_columns,
            board_cards,
            audit_log,
        }
    }
}

impl<B, S, Sp, Re, W, Bl, T, WT, Co, Bo, BC, BK, A> IProjectRepositories<B>
    for ProjectRepositories<S, Sp, Re, W, Bl, T, WT, Co, Bo, BC, BK, A>
where
    B: IDataBackend,
    S: IProjectSettingsRepository<B> + Send + Sync,
    Sp: ISprintRepository<B> + Send + Sync,
    Re: IReleaseRepository<B> + Send + Sync,
    W: IWorkItemRepository<B> + Send + Sync,
    Bl: IBlockingRepository<B> + Send + Sync,
    T: ITagRepository<B> + Send + Sync,
    WT: IWorkItemTagRepository<B> + Send + Sync,
    Co: ICommentRepository<B> + Send + Sync,
    Bo: IBoardRepository<B> + Send + Sync,
    BC: IBoardColumnRepository<B> + Send + Sync,
    BK: IBoardCardRepository<B> + Send + Sync,
    A: IProjectAuditLogRepository<B> + Send + Sync,
{
    type Settings = S;
    type Sprints = Sp;
    type Releases = Re;
    type WorkItems = W;
    type Blockings = Bl;
    type Tags = T;
    type WorkItemTags = WT;
    type Comments = Co;
    type Boards = Bo;
    type BoardColumns = BC;
    type BoardCards = BK;
    type AuditLog = A;

    fn settings(&self) -> &S {
        &self.settings
    }

    fn sprints(&self) -> &Sp {
        &self.sprints
    }

    fn releases(&self) -> &Re {
        &self.releases
    }

    fn work_items(&self) -> &W {
        &self.work_items
    }

    fn blockings(&self) -> &Bl {
        &self.blockings
    }

    fn tags(&self) -> &T {
        &self.tags
    }

    fn work_item_tags(&self) -> &WT {
        &self.work_item_tags
    }

    fn comments(&self) -> &Co {
        &self.comments
    }

    fn boards(&self) -> &Bo {
        &self.boards
    }

    fn board_columns(&self) -> &BC {
        &self.board_columns
    }

    fn board_cards(&self) -> &BK {
        &self.board_cards
    }

    fn audit_log(&self) -> &A {
        &self.audit_log
    }
}
