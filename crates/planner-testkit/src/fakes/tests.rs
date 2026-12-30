//! Tests of the fakes: the contracts business tests rely on.

use crate::clock::{now, now_ms};
use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::guard::IInstanceGuard;
use planner_data::migrator::{
    CatalogueDescription, CatalogueKind, ISchemaMigrator, MigrationChecksum, MigrationDescription,
    MigrationKind, MigrationStatus, SchemaState, SchemaTarget,
};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::photo_store::{IPhotoStore, PhotoFileName};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::query::{AuditQuery, AuditSearch, Condition, NameSearch, WorkItemQuery};
use planner_data::repositories::{
    IAuthCodeRepository, IBlockingRepository, IBoardCardRepository, ICentralAuditLogRepository,
    IProjectRepository, IProjectRoleRepository, IRefreshCredentialRepository, IReleaseRepository,
    ISprintRepository, ITagRepository, ITokenRepository, IUserRepository, IWorkItemRepository,
    IWorkItemTagRepository, MemberCounts, MemberFilter, ProjectFilter, ProjectListFilter,
    ReleaseCounts, ReleaseFilter, SprintCounts, SprintFilter, TagCounts, TagFilter, UserFound,
    UserListFilter, UserSearch,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    Blocking, NewAuditEntry, NewAuthCode, NewBoard, NewComment, NewProject, NewProjectRole,
    NewRefreshCredential, NewRelease, NewSprint, NewTag, NewToken, NewUser, NewWorkItem, ParentRef,
    WorkItemTag,
};
use planner_domain::enums::{
    AuditAction, CommentKind, PlatformAuditEntity, ProjectState, ReleaseState, Role, SprintState,
    TagType, TokenKind, UserState, WorkItemKind,
};
use planner_domain::ids::{ProjectId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{
    CliDeviceId, CredentialHash, DeviceId, IdpSubject, LongText, Name200, PhotoKey, PkceChallenge,
    ProjectName, RedirectTarget, TagName, TagValue, Title,
};

use super::*;

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

fn new_user(subject: &str, admin: bool) -> NewUser {
    NewUser::from_idp(
        IdpSubject::new(subject).expect("subject"),
        Some(subject),
        None,
        admin,
    )
}

fn project_name() -> ProjectName {
    ProjectName::new("alpha").expect("project name")
}

fn catalogue(migrations: u16) -> CatalogueDescription {
    CatalogueDescription {
        expected_version: migrations,
        migrations: (1..=migrations)
            .map(|number| MigrationDescription {
                number,
                name: "m",
                app_version: "0.1.0",
                steps: 1,
                checksum: MigrationChecksum([0; 32]),
            })
            .collect(),
    }
}

/// A project database provisioned in `data`.
async fn provisioned(data: &FakeData) -> ProjectName {
    let project = project_name();
    FakeProjectProvisioner::new(data, catalogue(2))
        .create(&project, now())
        .await
        .expect("provision");
    project
}

fn work_item(kind: WorkItemKind, parent: Option<ParentRef>) -> NewWorkItem {
    NewWorkItem::new(
        kind,
        Title::new("title").expect("title"),
        LongText::new("description").expect("description"),
        parent,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .expect("work item")
}

/// testing.md Pagination tests, Data: each interval of a filtered list, the total whatever the
/// interval, both orders, beyond the end, an empty list and the refusal of `limit` = 0.
#[tokio::test]
async fn pagination_follows_r1() {
    let data = FakeData::new();
    let projects = FakeProjectRepository::new(&data);
    let filter = ProjectFilter {
        state: Some(ProjectState::Active),
    };
    let list = async |offset, limit, order| {
        let page = projects
            .list(None, &CentralScope, &filter, &page(offset, limit, order))
            .await?;
        let ids: Vec<ProjectId> = page.items.iter().map(|p| p.id).collect();
        Ok::<_, DataError>((ids, page.total))
    };
    assert_eq!(list(0, 2, Order::Asc).await.expect("list"), (vec![], 0));

    // Five active projects, each followed by one that does not match the filter.
    let mut ids = Vec::new();
    for i in 0..10 {
        let name = ProjectName::new(&format!("p{i}")).expect("project name");
        let id = projects
            .create(None, &CentralScope, &NewProject::new(name))
            .await
            .expect("create");
        if i % 2 == 0 {
            let mut project = projects
                .get(None, &CentralScope, &id)
                .await
                .expect("get")
                .expect("present");
            project.activate().expect("activate");
            projects
                .update(None, &CentralScope, &project)
                .await
                .expect("update");
            ids.push(id);
        }
    }
    let mut reversed = ids.clone();
    reversed.reverse();
    for (order, all) in [(Order::Asc, &ids), (Order::Desc, &reversed)] {
        assert_eq!(
            list(0, 2, order).await.expect("list"),
            (all[..2].to_vec(), 5)
        );
        assert_eq!(
            list(2, 2, order).await.expect("list"),
            (all[2..4].to_vec(), 5)
        );
        assert_eq!(
            list(4, 2, order).await.expect("list"),
            (all[4..].to_vec(), 5)
        );
        assert_eq!(list(5, 2, order).await.expect("list"), (vec![], 5));
        assert_eq!(list(u64::MAX, 2, order).await.expect("list"), (vec![], 5));
    }
    assert!(matches!(
        list(0, 0, Order::Asc).await,
        Err(DataError::InvalidInput {
            column: "limit",
            ..
        })
    ));

    let every = projects
        .list_all(None, &CentralScope, &filter)
        .await
        .expect("list_all");
    assert_eq!(every.iter().map(|p| p.id).collect::<Vec<_>>(), ids);
}

#[tokio::test]
async fn update_and_delete_report_absent_rows() {
    let data = FakeData::new();
    let projects = FakeProjectRepository::new(&data);
    let id = projects
        .create(None, &CentralScope, &NewProject::new(project_name()))
        .await
        .expect("create");
    let mut project = projects
        .get(None, &CentralScope, &id)
        .await
        .expect("get")
        .expect("present");
    project.activate().expect("activate");
    assert!(
        projects
            .update(None, &CentralScope, &project)
            .await
            .expect("update")
    );
    let filter = ProjectFilter {
        state: Some(ProjectState::Active),
    };
    let active = projects
        .list(None, &CentralScope, &filter, &page(0, 10, Order::Asc))
        .await
        .expect("list");
    assert_eq!(active.items, [project.clone()]);
    assert!(
        projects
            .delete(None, &CentralScope, &id)
            .await
            .expect("delete")
    );
    assert!(
        !projects
            .update(None, &CentralScope, &project)
            .await
            .expect("update")
    );
    assert!(
        !projects
            .delete(None, &CentralScope, &id)
            .await
            .expect("delete")
    );
    assert!(
        !projects
            .exists(None, &CentralScope, &id)
            .await
            .expect("exists")
    );
}

#[tokio::test]
async fn unique_and_foreign_keys_are_enforced() {
    let data = FakeData::new();
    let users = FakeUserRepository::new(&data);
    let roles = FakeProjectRoleRepository::new(&data);
    let projects = FakeProjectRepository::new(&data);
    let user = users
        .create(None, &CentralScope, &new_user("a", false))
        .await
        .expect("create");
    assert!(matches!(
        users
            .create(None, &CentralScope, &new_user("a", false))
            .await,
        Err(DataError::UniqueViolation {
            constraint: "uq_users_idp_subject"
        })
    ));
    let missing = roles
        .create(
            None,
            &CentralScope,
            &NewProjectRole::new(ProjectId::new(9), user, Role::Owner),
        )
        .await;
    assert!(matches!(
        missing,
        Err(DataError::ForeignKeyViolation {
            constraint: "fk_project_roles_project",
            kind: ForeignKeyKind::Missing
        })
    ));
    let project = projects
        .create(None, &CentralScope, &NewProject::new(project_name()))
        .await
        .expect("project");
    roles
        .create(
            None,
            &CentralScope,
            &NewProjectRole::new(project, user, Role::Owner),
        )
        .await
        .expect("role");
    assert_eq!(
        roles.list_owners(None, project).await.expect("owners"),
        [user]
    );
    // ON DELETE CASCADE from projects.
    projects
        .delete(None, &CentralScope, &project)
        .await
        .expect("delete");
    assert_eq!(
        roles
            .find_by_project_user(None, project, user)
            .await
            .expect("find"),
        None
    );
}

#[tokio::test]
async fn transactions_stage_commit_and_roll_back() {
    let data = FakeData::new();
    let source = FakeDataSource::new(&data);
    let users = FakeUserRepository::new(&data);

    let mut tx = source.begin().await.expect("begin");
    let id = users
        .create(Some(&mut tx), &CentralScope, &new_user("a", false))
        .await
        .expect("create");
    assert!(
        users
            .exists(Some(&mut tx), &CentralScope, &id)
            .await
            .expect("exists")
    );
    assert!(
        !users
            .exists(None, &CentralScope, &id)
            .await
            .expect("exists")
    );
    source.rollback(tx).await.expect("rollback");
    assert!(
        !users
            .exists(None, &CentralScope, &id)
            .await
            .expect("exists")
    );

    let mut tx = source.begin().await.expect("begin");
    let id = users
        .create(Some(&mut tx), &CentralScope, &new_user("b", false))
        .await
        .expect("create");
    source.commit(tx).await.expect("commit");
    assert!(
        users
            .exists(None, &CentralScope, &id)
            .await
            .expect("exists")
    );

    // A write that interleaves with an autocommit write is a snapshot conflict.
    let mut tx = source.begin().await.expect("begin");
    users
        .create(Some(&mut tx), &CentralScope, &new_user("c", false))
        .await
        .expect("create");
    users
        .create(None, &CentralScope, &new_user("d", false))
        .await
        .expect("create");
    assert!(matches!(source.commit(tx).await, Err(DataError::Retryable)));
}

#[tokio::test]
async fn injected_errors_are_returned_once_each() {
    let data = FakeData::new();
    let source = FakeDataSource::new(&data);
    let users = FakeUserRepository::new(&data);
    source.fail_next(DataError::PoolExhausted);
    assert!(matches!(
        source.begin().await,
        Err(DataError::PoolExhausted)
    ));
    assert!(source.begin().await.is_ok());
    users.fail_next(DataError::Retryable);
    users.fail_next(DataError::NotFound);
    let id = UserId::new(1).expect("id");
    assert!(matches!(
        users.get(None, &CentralScope, &id).await,
        Err(DataError::Retryable)
    ));
    assert!(matches!(
        users.exists(None, &CentralScope, &id).await,
        Err(DataError::NotFound)
    ));
    assert!(
        !users
            .exists(None, &CentralScope, &id)
            .await
            .expect("exists")
    );
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one scenario over the three token tables"
)]
async fn tokens_credentials_and_codes_are_found_listed_revoked_and_purged() {
    let data = FakeData::new();
    let source = FakeDataSource::new(&data);
    let user = FakeUserRepository::new(&data)
        .create(None, &CentralScope, &new_user("a", false))
        .await
        .expect("user");
    let tokens = FakeTokenRepository::new(&data);
    let device = CliDeviceId::new("abcdefghijklmnopqrstuvwx").expect("device");
    let now = now();
    let new =
        NewToken::login(user, device.clone(), CredentialHash::new([1; 32]), now).expect("token");
    let id = tokens
        .create(None, &CentralScope, &new)
        .await
        .expect("create");
    let setup = NewToken::setup(user, device.clone(), CredentialHash::new([2; 32]), now)
        .expect("setup token");
    let setup_id = tokens
        .create(None, &CentralScope, &setup)
        .await
        .expect("create");
    let token = tokens
        .find_by_access_hash(None, &CredentialHash::new([1; 32]))
        .await
        .expect("find")
        .expect("present");
    assert_eq!((token.id, token.kind()), (id, TokenKind::Login));
    let active = tokens
        .list_active_of_user(None, user, now, &page(0, 10, Order::Asc))
        .await
        .expect("list");
    assert_eq!(active.items.len(), 2);
    let mut tx = source.begin().await.expect("begin");
    let logins = tokens
        .lock_active_logins_on_device(&mut tx, user, &device, now)
        .await
        .expect("lock");
    assert_eq!(logins.iter().map(|t| t.id).collect::<Vec<_>>(), [id]);
    assert_eq!(
        tokens
            .revoke_all_of_user(&mut tx, user)
            .await
            .expect("revoke"),
        [(id, device.clone()), (setup_id, device.clone())]
    );
    assert_eq!(
        tokens
            .revoke_all_of_user(&mut tx, user)
            .await
            .expect("revoke"),
        []
    );
    source.commit(tx).await.expect("commit");

    let credentials = FakeRefreshCredentialRepository::new(&data);
    let credential = credentials
        .create(
            None,
            &CentralScope,
            &NewRefreshCredential::new(id, CredentialHash::new([3; 32]), now),
        )
        .await
        .expect("credential");
    let mut found = credentials
        .find_by_secret_hash(None, &CredentialHash::new([3; 32]))
        .await
        .expect("find")
        .expect("present");
    assert_eq!(found.id, credential);
    found.replace().expect("replace");
    credentials
        .update(None, &CentralScope, &found)
        .await
        .expect("update");
    let later = UtcDateTime::from_whole_seconds(
        now.get()
            + planner_domain::entities::REPLACED_REFRESH_RETENTION
            + planner_domain::entities::LOGIN_CODE_LIFETIME,
    )
    .expect("whole seconds");
    assert_eq!(
        credentials
            .delete_replaced_until(None, later)
            .await
            .expect("purge"),
        1
    );

    let codes = FakeAuthCodeRepository::new(&data);
    let code = NewAuthCode::new(
        CredentialHash::new([4; 32]),
        user,
        TokenKind::Login,
        device,
        PkceChallenge::new("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").expect("challenge"),
        RedirectTarget::PastedCode,
        now,
    )
    .expect("code");
    codes
        .create(None, &CentralScope, &code)
        .await
        .expect("create");
    assert_eq!(codes.delete_expired(None, now).await.expect("purge"), 0);
    assert_eq!(codes.delete_expired(None, later).await.expect("purge"), 1);
}

#[tokio::test]
async fn user_search_and_admin_lock() {
    let data = FakeData::new();
    let source = FakeDataSource::new(&data);
    let users = FakeUserRepository::new(&data);
    let b = users
        .create(None, &CentralScope, &new_user("Bruno", true))
        .await
        .expect("create");
    let a = users
        .create(None, &CentralScope, &new_user("alberto", false))
        .await
        .expect("create");
    let hits = users
        .search_by_display_name(
            None,
            &UserSearch {
                term: "R",
                active_only: true,
                nameless_prefix: "User #",
                limit: 10,
            },
        )
        .await
        .expect("search");
    assert_eq!(
        hits,
        [
            UserFound {
                id: a,
                name: Some("alberto".to_owned()),
                displayname: None,
            },
            UserFound {
                id: b,
                name: Some("Bruno".to_owned()),
                displayname: None,
            },
        ]
    );
    let mut tx = source.begin().await.expect("begin");
    let admins = users
        .lock_admins(&mut tx, LockMode::Shared)
        .await
        .expect("lock");
    assert_eq!(admins.iter().map(|u| u.id).collect::<Vec<_>>(), [b]);
}

#[tokio::test]
async fn project_repositories_need_the_provisioned_database() {
    let data = FakeData::new();
    let settings = FakeProjectSettingsRepository::new(&data);
    let project = project_name();
    assert!(matches!(
        settings.get(None, &project, &()).await,
        Err(DataError::Other(_))
    ));
    let provisioner = FakeProjectProvisioner::new(&data, catalogue(2));
    provisioner.create(&project, now()).await.expect("create");
    let mut row = settings
        .get(None, &project, &())
        .await
        .expect("get")
        .expect("settings row");
    row.desc = Some(LongText::new("about").expect("text"));
    assert!(settings.update(None, &project, &row).await.expect("update"));
    provisioner.revoke_grants(&project).await.expect("revoke");
    assert!(settings.get(None, &project, &()).await.is_err());
    provisioner.drop_database(&project).await.expect("drop");
    let migrator = FakeSchemaMigrator::new(&data, catalogue(0), catalogue(2));
    assert_eq!(
        migrator
            .inspect(&SchemaTarget::Project(project))
            .await
            .expect("inspect"),
        SchemaState::Absent
    );
}

/// A User Story and its Task in `project`.
async fn parent_and_child(
    items: &FakeWorkItemRepository,
    project: &ProjectName,
) -> (WorkItemId, WorkItemId) {
    let parent = items
        .create(None, project, &work_item(WorkItemKind::UserStory, None))
        .await
        .expect("parent");
    let child = items
        .create(
            None,
            project,
            &work_item(
                WorkItemKind::Task,
                Some(ParentRef {
                    id: parent,
                    kind: WorkItemKind::UserStory,
                }),
            ),
        )
        .await
        .expect("child");
    (parent, child)
}

#[tokio::test]
async fn work_item_parent_rules_of_the_schema() {
    let data = FakeData::new();
    let project = provisioned(&data).await;
    let items = FakeWorkItemRepository::new(&data);
    let (parent, child) = parent_and_child(&items, &project).await;
    let missing_parent = items
        .create(
            None,
            &project,
            &work_item(
                WorkItemKind::Task,
                Some(ParentRef {
                    id: WorkItemId::new(99).expect("id"),
                    kind: WorkItemKind::UserStory,
                }),
            ),
        )
        .await;
    assert!(matches!(
        missing_parent,
        Err(DataError::ForeignKeyViolation {
            constraint: "fk_work_items_parent",
            kind: ForeignKeyKind::Missing
        })
    ));
    // RESTRICT: the parent still has a child.
    assert!(matches!(
        items.delete(None, &project, &parent).await,
        Err(DataError::ForeignKeyViolation {
            kind: ForeignKeyKind::Referenced,
            ..
        })
    ));

    let mut stored = items
        .get(None, &project, &child)
        .await
        .expect("get")
        .expect("child");
    stored.close(now_ms()).expect("close");
    assert!(items.update(None, &project, &stored).await.expect("update"));
    let open = WorkItemQuery {
        conditions: vec![Condition::Open],
        search: None,
    };
    let listed = items
        .list_view(None, &project, &open, &page(0, 10, Order::Asc))
        .await
        .expect("list");
    assert_eq!(
        listed.items.iter().map(|w| w.id).collect::<Vec<_>>(),
        [parent]
    );

    items
        .clear_parent_of_children(None, &project, parent)
        .await
        .expect("clear");
    assert!(items.delete(None, &project, &parent).await.expect("delete"));
}

/// BR-SPR-004, BR-REL-003: the fakes filter and count Sprints and Releases as the data layer does.
#[tokio::test]
async fn sprints_and_releases_are_filtered_and_counted() {
    let data = FakeData::new();
    let project = provisioned(&data).await;
    let sprints = FakeSprintRepository::new(&data);
    let releases = FakeReleaseRepository::new(&data);
    let day = now().date();
    let name = |text: &str| Name200::new(text).expect("name");
    let mut ids = Vec::new();
    for text in ["Versão 1", "Beta"] {
        let new = NewSprint::new(name(text), None, day, day).expect("sprint");
        ids.push(sprints.create(None, &project, &new).await.expect("create"));
    }
    let first = ids[0];
    let mut active = sprints
        .get(None, &project, &first)
        .await
        .expect("get")
        .expect("exists");
    active.activate().expect("activate");
    sprints
        .update(None, &project, &active)
        .await
        .expect("update");
    for (state, search, planned, running) in [
        (None, None, 1, 1),
        (Some(SprintState::Active), None, 0, 1),
        (None, Some(NameSearch::Name("VERSÃO".into())), 0, 1),
        (None, Some(NameSearch::Name("versao".into())), 0, 0),
        (None, Some(NameSearch::Id(first)), 0, 1),
        (None, Some(NameSearch::Nothing), 0, 0),
    ] {
        let filter = SprintFilter { state, search };
        let counts = sprints
            .count_by_state(None, &project, &filter)
            .await
            .expect("counts");
        let expected = SprintCounts {
            planned,
            active: running,
            closed: 0,
        };
        assert_eq!(counts, expected, "{filter:?}");
        let listed = sprints
            .list(None, &project, &filter, &page(0, 10, Order::Asc))
            .await
            .expect("list");
        assert_eq!(listed.total, planned + running, "{filter:?}");
    }

    let mut ids = Vec::new();
    for text in ["1.0", "2.0"] {
        let new = NewRelease::new(name(text), None, None);
        ids.push(releases.create(None, &project, &new).await.expect("create"));
    }
    let mut out = releases
        .get(None, &project, &ids[0])
        .await
        .expect("get")
        .expect("exists");
    out.release(day).expect("release");
    releases.update(None, &project, &out).await.expect("update");
    for (state, unreleased, released) in [
        (None, 1, 1),
        (Some(ReleaseState::Unreleased), 1, 0),
        (Some(ReleaseState::Released), 0, 1),
    ] {
        let filter = ReleaseFilter {
            state,
            search: None,
        };
        let counts = releases
            .count_by_state(None, &project, &filter)
            .await
            .expect("counts");
        let expected = ReleaseCounts {
            unreleased,
            released,
        };
        assert_eq!(counts, expected, "{filter:?}");
    }
}

#[tokio::test]
async fn work_item_deletion_cascades() {
    let data = FakeData::new();
    let project = provisioned(&data).await;
    let items = FakeWorkItemRepository::new(&data);
    let comments = FakeCommentRepository::new(&data);
    let blockings = FakeBlockingRepository::new(&data);
    let tags = FakeTagRepository::new(&data);
    let item_tags = FakeWorkItemTagRepository::new(&data);
    let (_, child) = parent_and_child(&items, &project).await;

    let issue = items
        .create(None, &project, &work_item(WorkItemKind::Issue, None))
        .await
        .expect("issue");
    let link = Blocking::new((issue, WorkItemKind::Issue), child).expect("link");
    blockings
        .create(None, &project, &link)
        .await
        .expect("blocking");
    let source = FakeDataSource::new(&data);
    let mut tx = source.begin().await.expect("begin");
    assert!(
        blockings
            .lock_is_reachable(&mut tx, &project, issue, child, LockMode::Shared)
            .await
            .expect("reach")
    );
    assert!(
        !blockings
            .lock_is_reachable(&mut tx, &project, child, issue, LockMode::Shared)
            .await
            .expect("reach")
    );
    source.rollback(tx).await.expect("rollback");
    let tag = tags
        .create(
            None,
            &project,
            &planner_domain::entities::NewTag::new(
                TagName::new("ui").expect("tag"),
                None,
                None,
                None,
            ),
        )
        .await
        .expect("tag");
    item_tags
        .create(None, &project, &WorkItemTag::new(child, tag))
        .await
        .expect("assign");
    let comment = comments
        .create(
            None,
            &project,
            &NewComment::new(
                child,
                CommentKind::Note,
                LongText::new("note").expect("text"),
                UserId::new(1).expect("id"),
                now(),
            ),
        )
        .await
        .expect("comment");

    assert!(items.delete(None, &project, &child).await.expect("delete"));
    assert!(
        !comments
            .exists(None, &project, &comment)
            .await
            .expect("exists")
    );
    assert!(
        !blockings
            .exists(None, &project, &link.key())
            .await
            .expect("exists")
    );
    assert_eq!(
        item_tags
            .list_tags_of_work_item(None, &project, child)
            .await
            .expect("tags"),
        []
    );
}

#[tokio::test]
async fn boards_are_read_with_columns_and_cards_paged() {
    let data = FakeData::new();
    let project = provisioned(&data).await;
    let boards = FakeBoardRepository::new(&data);
    let columns = FakeBoardColumnRepository::new(&data);
    let cards = FakeBoardCardRepository::new(&data);
    let items = FakeWorkItemRepository::new(&data);

    let new = NewBoard::new(Name200::new("Main").expect("name"), []).expect("board");
    let board = boards.create(None, &project, &new).await.expect("board");
    // Readable only once its fixed columns exist.
    assert!(boards.get(None, &project, &board).await.is_err());
    let mut ids = Vec::new();
    for column in new.columns(board) {
        ids.push(
            columns
                .create(None, &project, &column)
                .await
                .expect("column"),
        );
    }
    let read = boards
        .get(None, &project, &board)
        .await
        .expect("get")
        .expect("board");
    assert_eq!(read.columns().iter().map(|c| c.id).collect::<Vec<_>>(), ids);
    let duplicate = NewBoard::new(Name200::new("MAIN").expect("name"), []).expect("board");
    assert!(matches!(
        boards.create(None, &project, &duplicate).await,
        Err(DataError::UniqueViolation {
            constraint: "uq_boards_name"
        })
    ));

    let open = ids[0];
    let mut wiids = Vec::new();
    for _ in 0..3 {
        wiids.push(
            items
                .create(None, &project, &work_item(WorkItemKind::Task, None))
                .await
                .expect("item"),
        );
    }
    cards
        .append(None, &project, open, 1, &wiids)
        .await
        .expect("append");
    let source = FakeDataSource::new(&data);
    let mut tx = source.begin().await.expect("begin");
    assert_eq!(
        cards
            .max_position(&mut tx, &project, open)
            .await
            .expect("max"),
        Some(3)
    );
    source.rollback(tx).await.expect("rollback");
    cards
        .set_positions(
            None,
            &project,
            open,
            &[(wiids[2], 1), (wiids[0], 2), (wiids[1], 3)],
        )
        .await
        .expect("set the positions");
    let filter = WorkItemQuery::default();
    let order = [wiids[2], wiids[0], wiids[1]];
    for (offset, expected) in [
        (0, &order[..2]),
        (2, &order[2..]),
        (3, &[]),
        (u64::MAX, &[]),
    ] {
        let page = cards
            .page(None, &project, open, &filter, offset, 2)
            .await
            .expect("page");
        assert_eq!(
            page.iter().map(|(c, _)| c.wiid()).collect::<Vec<_>>(),
            expected
        );
    }
    assert!(matches!(
        cards.page(None, &project, open, &filter, 0, 0).await,
        Err(DataError::InvalidInput {
            column: "limit",
            ..
        })
    ));

    // CASCADE from boards to columns and cards.
    assert!(boards.delete(None, &project, &board).await.expect("delete"));
    let mut tx = source.begin().await.expect("begin");
    assert_eq!(
        cards
            .max_position(&mut tx, &project, open)
            .await
            .expect("max"),
        None
    );
    source.rollback(tx).await.expect("rollback");
}

#[tokio::test]
async fn migrator_records_the_migration_history() {
    let data = FakeData::new();
    let migrator = FakeSchemaMigrator::new(&data, catalogue(1), catalogue(1));
    let at = now();
    assert_eq!(
        migrator
            .inspect(&SchemaTarget::Central)
            .await
            .expect("inspect"),
        SchemaState::Empty
    );
    assert_eq!(
        migrator.catalogue(CatalogueKind::Central).expected_version,
        1
    );
    migrator.bootstrap(at).await.expect("bootstrap");
    migrator
        .start_migration(&SchemaTarget::Central, 1, at)
        .await
        .expect("start");
    migrator
        .run_step(&SchemaTarget::Central, 1, 0, at)
        .await
        .expect("step");
    migrator
        .complete_migration(&SchemaTarget::Central, 1, at)
        .await
        .expect("complete");
    let SchemaState::Versioned(schema) = migrator
        .inspect(&SchemaTarget::Central)
        .await
        .expect("inspect")
    else {
        panic!("not versioned");
    };
    assert_eq!((schema.version, schema.step), (1, 0));
    assert_eq!(schema.history[0].kind, MigrationKind::Migration);
    assert_eq!(schema.history[0].status, MigrationStatus::Applied);
    assert!(
        migrator
            .start_migration(&SchemaTarget::Central, 2, at)
            .await
            .is_err()
    );

    let project = provisioned(&data).await;
    let SchemaState::Versioned(schema) = migrator
        .inspect(&SchemaTarget::Project(project))
        .await
        .expect("inspect")
    else {
        panic!("not versioned");
    };
    assert_eq!(schema.version, 2);
    assert!(
        schema
            .history
            .iter()
            .all(|r| r.kind == MigrationKind::Baseline)
    );
}

#[tokio::test]
async fn closed_migrator_refuses_every_later_call() {
    let data = FakeData::new();
    let migrator = FakeSchemaMigrator::new(&data, catalogue(1), catalogue(1));
    let at = now();
    migrator.bootstrap(at).await.expect("bootstrap");
    assert!(!migrator.is_closed());

    migrator.close().await.expect("close");
    assert!(migrator.clone().is_closed(), "shared by every clone");
    assert!(migrator.inspect(&SchemaTarget::Central).await.is_err());
    assert!(migrator.bootstrap(at).await.is_err());
    assert!(
        migrator
            .start_migration(&SchemaTarget::Central, 1, at)
            .await
            .is_err()
    );
    assert!(
        migrator
            .run_step(&SchemaTarget::Central, 1, 0, at)
            .await
            .is_err()
    );
    // The catalogue needs no connection; a second close succeeds.
    assert_eq!(
        migrator.catalogue(CatalogueKind::Central).expected_version,
        1
    );
    migrator.close().await.expect("close again");
}

#[tokio::test]
async fn photo_store_keeps_files_in_memory() {
    let store = FakePhotoStore::new();
    let key = PhotoKey::new([7; 16]);
    assert!(matches!(
        store.write(&key, &[]).await,
        Err(DataError::InvalidInput { .. })
    ));
    store.write(&key, b"jpeg").await.expect("write");
    assert_eq!(
        store.read(&key).await.expect("read").as_deref(),
        Some(&b"jpeg"[..])
    );
    assert!(store.touch(&key, now()).await.expect("touch"));
    store.insert(&PhotoFileName::Temporary(key), b"x", now());
    assert_eq!(store.list().await.expect("list").len(), 2);
    assert!(
        store
            .delete(&PhotoFileName::Photo(key))
            .await
            .expect("delete")
    );
    assert!(!store.touch(&key, now()).await.expect("touch"));
}

#[tokio::test]
async fn instance_guard_acquires_releases_and_loses() {
    let guard = FakeInstanceGuard::new();
    guard.set_held_elsewhere(true);
    assert!(guard.acquire().await.expect("acquire").is_none());
    guard.set_held_elsewhere(false);
    let mut lock = guard.acquire().await.expect("acquire").expect("lock");
    assert!(guard.acquire().await.expect("acquire").is_none());
    assert!(guard.lose(DataError::Retryable));
    assert!(matches!(guard.lost(&mut lock).await, DataError::Retryable));
    drop(lock);
    assert!(guard.acquire().await.expect("acquire").is_some());
}

/// BR-TAG-004, BR-ACC-004: the fakes filter and count tags and members as the data layer does.
#[tokio::test]
async fn tags_and_members_are_filtered_and_counted() {
    let data = FakeData::new();
    let project = provisioned(&data).await;
    let tags = FakeTagRepository::new(&data);
    let tag = |name: &str, value: Option<&str>| {
        NewTag::new(
            TagName::new(name).expect("name"),
            value.map(|value| TagValue::new(value).expect("value")),
            None,
            None,
        )
    };
    let mut ids = Vec::new();
    for new in [tag("a", Some("b")), tag("a", None)] {
        ids.push(tags.create(None, &project, &new).await.expect("create"));
    }
    for (tag_type, search, simple, scoped) in [
        (None, None, 1, 1),
        (Some(TagType::Simple), None, 1, 0),
        (Some(TagType::Scoped), None, 0, 1),
        (None, Some(NameSearch::Name("A::B".into())), 0, 1),
        (None, Some(NameSearch::Id(ids[1])), 1, 0),
        (None, Some(NameSearch::Nothing), 0, 0),
    ] {
        let filter = TagFilter { tag_type, search };
        let counts = tags
            .count_by_type(None, &project, &filter)
            .await
            .expect("counts");
        assert_eq!(counts, TagCounts { simple, scoped }, "{filter:?}");
        let listed = tags
            .list(None, &project, &filter, &page(0, 10, Order::Asc))
            .await
            .expect("list");
        assert_eq!(listed.total, simple + scoped, "{filter:?}");
    }

    let users = FakeUserRepository::new(&data);
    let roles = FakeProjectRoleRepository::new(&data);
    let home = FakeProjectRepository::new(&data)
        .create(None, &CentralScope, &NewProject::new(project))
        .await
        .expect("project");
    let mut ids = Vec::new();
    for (subject, name, email, role) in [
        ("s1", Some("José"), None, Role::Owner),
        ("s2", None, Some("x@example.com"), Role::Viewer),
    ] {
        let subject = IdpSubject::new(subject).expect("subject");
        let new = NewUser::from_idp(subject, name, email, false);
        let user = users
            .create(None, &CentralScope, &new)
            .await
            .expect("create");
        let new = NewProjectRole::new(home, user, role);
        roles
            .create(None, &CentralScope, &new)
            .await
            .expect("create");
        ids.push(user);
    }
    for (role, search, owner, viewer) in [
        (None, None, 1, 1),
        (Some(Role::Viewer), None, 0, 1),
        (None, Some(NameSearch::Name("JOSE".into())), 1, 0),
        (None, Some(NameSearch::Name("Example".into())), 0, 1),
        (None, Some(NameSearch::Id(ids[1])), 0, 1),
        (None, Some(NameSearch::Nothing), 0, 0),
    ] {
        let filter = MemberFilter {
            project: home,
            role,
            search,
        };
        let expected = MemberCounts {
            owner,
            member: 0,
            viewer,
        };
        let counts = roles.count_members(None, &filter).await.expect("counts");
        assert_eq!(counts, expected, "{filter:?}");
        let listed = roles
            .list_members(None, &filter, "User #", &page(0, 10, Order::Asc))
            .await
            .expect("list");
        assert_eq!(listed.total, owner + viewer, "{filter:?}");
    }
}

/// BR-IDN-002, BR-PRJ-002: the fakes filter and count users and projects as the data layer does.
#[tokio::test]
async fn users_and_projects_are_filtered_and_counted() {
    let data = FakeData::new();
    let users = FakeUserRepository::new(&data);
    let mut ids = Vec::new();
    for (subject, name, email) in [
        ("s1", Some("José"), None),
        ("s2", None, Some("x@example.com")),
        ("s3", Some("ana"), None),
    ] {
        let subject = IdpSubject::new(subject).expect("subject");
        let new = NewUser::from_idp(subject, name, email, false);
        ids.push(
            users
                .create(None, &CentralScope, &new)
                .await
                .expect("create"),
        );
    }
    let mut gone = users
        .get(None, &CentralScope, &ids[0])
        .await
        .expect("get")
        .expect("exists");
    gone.deactivate().expect("deactivate");
    users
        .update(None, &CentralScope, &gone)
        .await
        .expect("update");
    for (state, search, found, deactivated) in [
        (None, None, vec![ids[2], ids[0], ids[1]], 1),
        (Some(UserState::Active), None, vec![ids[2], ids[1]], 0),
        (None, Some(NameSearch::Name("JOSE".into())), vec![ids[0]], 1),
        (
            None,
            Some(NameSearch::Name("Example".into())),
            vec![ids[1]],
            0,
        ),
        (None, Some(NameSearch::Id(ids[2])), vec![ids[2]], 0),
        (None, Some(NameSearch::Nothing), vec![], 0),
    ] {
        let filter = UserListFilter { state, search };
        let listed = users
            .list_by_display_name(None, &filter, "User #", &page(0, 10, Order::Asc))
            .await
            .expect("list");
        let listed: Vec<_> = listed.items.iter().map(|user| user.id).collect();
        assert_eq!(listed, found, "{filter:?}");
        let counts = users.count_by_state(None, &filter).await.expect("counts");
        assert_eq!(counts.deactivated, deactivated, "{filter:?}");
        assert_eq!((counts.active + deactivated) as usize, found.len());
    }
    let named = users.ids_by_display_name(None, "JOSE").await.expect("ids");
    assert_eq!(named, [ids[0]]);
    let by_email = users.ids_by_display_name(None, "example").await;
    assert_eq!(by_email.expect("ids"), []);

    let projects = FakeProjectRepository::new(&data);
    for name in ["web_a", "web"] {
        let name = ProjectName::new(name).expect("name");
        projects
            .create(None, &CentralScope, &NewProject::new(name))
            .await
            .expect("project");
    }
    let filter = ProjectListFilter {
        state: None,
        search: Some(NameSearch::Name("WEB".into())),
    };
    let listed = projects
        .list_by_name(None, &filter, &page(0, 10, Order::Desc))
        .await
        .expect("list");
    let found: Vec<_> = listed.items.iter().map(|p| p.name().as_str()).collect();
    assert_eq!(found, ["web_a", "web"]);
}

/// BR-AUD-003: the fakes filter and count audit entries as the data layer does.
#[tokio::test]
async fn audit_entries_are_filtered_and_counted() {
    let data = FakeData::new();
    let ids = [1, 2].map(|id| UserId::new(id).expect("id"));
    let log = FakeCentralAuditLogRepository::new(&data);
    for (at, action, user) in [
        ("2026-12-28T23:59:59.999Z", AuditAction::Create, ids[0]),
        ("2026-12-29T00:00:00.000Z", AuditAction::Delete, ids[1]),
    ] {
        let new = NewAuditEntry::new(
            UtcDateTimeMs::parse(at).expect("instant"),
            user,
            DeviceId::new("GUI").expect("device"),
            action,
            PlatformAuditEntity::User,
            5,
            None,
        )
        .expect("entry");
        log.create(None, &CentralScope, &new).await.expect("create");
    }
    let day = |text: &str| Some(UtcDate::parse(text).expect("date"));
    for (query, total, counts) in [
        (AuditQuery::default(), 2, (1, 1)),
        (
            AuditQuery {
                action: Some(AuditAction::Delete),
                ..AuditQuery::default()
            },
            1,
            (1, 1),
        ),
        (
            AuditQuery {
                to: day("2026-12-28"),
                ..AuditQuery::default()
            },
            1,
            (1, 0),
        ),
        (
            AuditQuery {
                search: Some(AuditSearch::Users(vec![ids[1]])),
                ..AuditQuery::default()
            },
            1,
            (0, 1),
        ),
        (
            AuditQuery {
                search: Some(AuditSearch::Object(6)),
                ..AuditQuery::default()
            },
            0,
            (0, 0),
        ),
    ] {
        let found = log
            .page(None, &query, &page(0, 10, Order::Asc))
            .await
            .expect("page");
        assert_eq!(found.page.total, total, "{query:?}");
        assert_eq!(
            (found.counts.create, found.counts.delete),
            counts,
            "{query:?}"
        );
    }
}
