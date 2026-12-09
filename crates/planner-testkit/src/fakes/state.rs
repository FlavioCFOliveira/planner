//! The in-memory tables of the central and project databases, with the key, foreign-key and
//! cascade rules of database-schema.md.

use std::collections::BTreeMap;

use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::migrator::{SchemaState, SchemaTarget};
use planner_domain::entities::{
    AuditEntry, AuthCode, Blocking, BoardCard, BoardColumn, Comment, Project, ProjectRole,
    ProjectSettings, RefreshCredential, Release, Session, Sprint, Tag, Token, User, WorkItem,
    WorkItemTag,
};
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity, WorkItemKind};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ProjectRoleId, RefreshCredentialId,
    ReleaseId, SprintId, TagId, TokenId, UserId, WorkItemId,
};
use planner_domain::values::ProjectName;

use super::other;

/// One table: its rows by primary key and its `AUTO_INCREMENT` counter.
#[derive(Debug, Clone)]
pub(crate) struct Table<K, V> {
    pub(crate) rows: BTreeMap<K, V>,
    next: u32,
}

impl<K, V> Default for Table<K, V> {
    fn default() -> Self {
        Self {
            rows: BTreeMap::new(),
            next: 1,
        }
    }
}

impl<K: Ord, V> Table<K, V> {
    /// The next `AUTO_INCREMENT` value, converted by `make` to the id type.
    pub(crate) fn next_id<I, E>(
        &mut self,
        make: impl FnOnce(u32) -> Result<I, E>,
    ) -> Result<I, DataError>
    where
        E: std::fmt::Display,
    {
        let id = make(self.next).map_err(|e| other(format!("AUTO_INCREMENT exhausted: {e}")))?;
        self.next += 1;
        Ok(id)
    }

    /// `UniqueViolation` on `PRIMARY` when `key` is taken.
    pub(crate) fn check_primary(&self, key: &K) -> Result<(), DataError> {
        if self.rows.contains_key(key) {
            Err(unique("PRIMARY"))
        } else {
            Ok(())
        }
    }
}

/// A `u16` id from an `AUTO_INCREMENT` value.
pub(crate) fn small(value: u32) -> Result<u16, std::num::TryFromIntError> {
    u16::try_from(value)
}

/// The central database `planner`.
#[derive(Debug, Clone, Default)]
pub(crate) struct CentralDb {
    pub(crate) users: Table<UserId, User>,
    pub(crate) projects: Table<ProjectId, Project>,
    pub(crate) project_roles: Table<ProjectRoleId, ProjectRole>,
    pub(crate) tokens: Table<TokenId, Token>,
    pub(crate) refresh_credentials: Table<RefreshCredentialId, RefreshCredential>,
    /// Login codes by the bytes of their `code_hash`.
    pub(crate) auth_codes: Table<[u8; 32], AuthCode>,
    pub(crate) sessions: Table<[u8; 32], Session>,
    pub(crate) audit_log: Table<AuditEntryId, AuditEntry<PlatformAuditEntity>>,
}

/// A row of `boards`: the board without its columns (read from `board_columns`).
#[derive(Debug, Clone)]
pub(crate) struct BoardRow {
    pub(crate) name: planner_domain::values::Name200,
}

/// A project database `planner_<project>`.
#[derive(Debug, Clone)]
pub(crate) struct ProjectDb {
    /// Whether the runtime account holds its grants on the database.
    pub(crate) grants: bool,
    /// What `ISchemaMigrator::inspect` reports for it.
    pub(crate) schema: SchemaState,
    /// The row `id = 1`.
    pub(crate) settings: Option<ProjectSettings>,
    pub(crate) sprints: Table<SprintId, Sprint>,
    pub(crate) releases: Table<ReleaseId, Release>,
    pub(crate) work_items: Table<WorkItemId, WorkItem>,
    pub(crate) blockings: Table<(WorkItemId, WorkItemId), Blocking>,
    pub(crate) tags: Table<TagId, Tag>,
    pub(crate) work_item_tags: Table<(WorkItemId, TagId), WorkItemTag>,
    pub(crate) comments: Table<CommentId, Comment>,
    pub(crate) boards: Table<BoardId, BoardRow>,
    pub(crate) board_columns: Table<BoardColumnId, BoardColumn>,
    pub(crate) board_cards: Table<(BoardColumnId, WorkItemId), BoardCard>,
    pub(crate) audit_log: Table<AuditEntryId, AuditEntry<ProjectAuditEntity>>,
}

impl ProjectDb {
    /// An empty database with the runtime grants and no `project_settings` row.
    pub(crate) fn new(schema: SchemaState) -> Self {
        Self {
            grants: true,
            schema,
            settings: None,
            sprints: Table::default(),
            releases: Table::default(),
            work_items: Table::default(),
            blockings: Table::default(),
            tags: Table::default(),
            work_item_tags: Table::default(),
            comments: Table::default(),
            boards: Table::default(),
            board_columns: Table::default(),
            board_cards: Table::default(),
            audit_log: Table::default(),
        }
    }
}

/// Every database of the instance.
#[derive(Debug, Clone)]
pub(crate) struct State {
    pub(crate) central: CentralDb,
    pub(crate) central_schema: SchemaState,
    /// Project databases by project name.
    pub(crate) projects: BTreeMap<String, ProjectDb>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            central: CentralDb::default(),
            central_schema: SchemaState::Empty,
            projects: BTreeMap::new(),
        }
    }
}

impl State {
    /// The project database of `project`, as the runtime account sees it.
    ///
    /// # Errors
    ///
    /// `DataError::Other` when the database does not exist or its grants are revoked, as the
    /// server refuses the statement.
    pub(crate) fn project(&self, project: &ProjectName) -> Result<&ProjectDb, DataError> {
        match self.projects.get(project.as_str()) {
            Some(db) if db.grants => Ok(db),
            Some(_) => Err(denied(project)),
            None => Err(unknown_database(project)),
        }
    }

    /// The project database of `project` for writing; same errors as [`State::project`].
    pub(crate) fn project_mut(
        &mut self,
        project: &ProjectName,
    ) -> Result<&mut ProjectDb, DataError> {
        match self.projects.get_mut(project.as_str()) {
            Some(db) if db.grants => Ok(db),
            Some(_) => Err(denied(project)),
            None => Err(unknown_database(project)),
        }
    }
}

fn denied(project: &ProjectName) -> DataError {
    other(format!(
        "access denied for the runtime account to database planner_{}",
        project.as_str()
    ))
}

fn unknown_database(project: &ProjectName) -> DataError {
    other(format!("unknown database planner_{}", project.as_str()))
}

/// Sets the schema facts of `target` (see `FakeData::set_schema_state`).
pub(crate) fn set_schema(state: &mut State, target: &SchemaTarget, schema: SchemaState) {
    match target {
        SchemaTarget::Central => state.central_schema = schema,
        SchemaTarget::Project(project) => {
            if schema == SchemaState::Absent {
                state.projects.remove(project.as_str());
            } else {
                state
                    .projects
                    .entry(project.as_str().to_owned())
                    .or_insert_with(|| ProjectDb::new(SchemaState::Empty))
                    .schema = schema;
            }
        }
    }
}

/// `UniqueViolation` on `constraint`.
pub(crate) fn unique(constraint: &'static str) -> DataError {
    DataError::UniqueViolation { constraint }
}

/// `ForeignKeyViolation` of kind `Missing` on `constraint` unless `present`.
pub(crate) fn require(present: bool, constraint: &'static str) -> Result<(), DataError> {
    if present {
        Ok(())
    } else {
        Err(DataError::ForeignKeyViolation {
            constraint,
            kind: ForeignKeyKind::Missing,
        })
    }
}

/// `ForeignKeyViolation` of kind `Referenced` on `constraint` when `referenced`.
pub(crate) fn restrict(referenced: bool, constraint: &'static str) -> Result<(), DataError> {
    if referenced {
        Err(DataError::ForeignKeyViolation {
            constraint,
            kind: ForeignKeyKind::Referenced,
        })
    } else {
        Ok(())
    }
}

/// Whether two names are equal under the case-insensitive collation of `sprints.name`,
/// `releases.name` and `boards.name` (`utf8mb4_uca1400_nopad_ai_ci`), approximated by Unicode
/// lowercase: accents are not folded.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

// --- foreign keys of the project database ----------------------------------------------------

/// `fk_work_items_parent`, `fk_work_items_sprint`, `fk_work_items_release` for `item`.
pub(crate) fn check_work_item_references(db: &ProjectDb, item: &WorkItem) -> Result<(), DataError> {
    if let Some(parent) = item.parent() {
        let present = db
            .work_items
            .rows
            .get(&parent.id)
            .is_some_and(|p| p.kind() == parent.kind);
        require(present, "fk_work_items_parent")?;
    }
    if let Some(sprint) = item.sprint() {
        require(
            db.sprints.rows.contains_key(&sprint),
            "fk_work_items_sprint",
        )?;
    }
    if let Some(release) = item.release() {
        require(
            db.releases.rows.contains_key(&release),
            "fk_work_items_release",
        )?;
    }
    Ok(())
}

/// Deletes the Work Item `id` with its `ON DELETE` rules: `RESTRICT` on children, `CASCADE` on
/// blockings, tag assignments, comments and board cards.
pub(crate) fn delete_work_item(db: &mut ProjectDb, id: WorkItemId) -> Result<bool, DataError> {
    if !db.work_items.rows.contains_key(&id) {
        return Ok(false);
    }
    let referenced = db
        .work_items
        .rows
        .values()
        .any(|w| w.parent().is_some_and(|p| p.id == id));
    restrict(referenced, "fk_work_items_parent")?;
    db.work_items.rows.remove(&id);
    db.blockings
        .rows
        .retain(|&(blocker, blocked), _| blocker != id && blocked != id);
    db.work_item_tags.rows.retain(|&(wiid, _), _| wiid != id);
    db.comments.rows.retain(|_, c| c.wiid() != id);
    db.board_cards.rows.retain(|&(_, wiid), _| wiid != id);
    Ok(true)
}

/// Deletes the board column `id` and, by cascade, its cards.
pub(crate) fn delete_board_column(db: &mut ProjectDb, id: BoardColumnId) -> bool {
    if db.board_columns.rows.remove(&id).is_none() {
        return false;
    }
    db.board_cards.rows.retain(|&(column, _), _| column != id);
    true
}

/// Deletes the tag `id` and, by cascade, its assignments and its board columns with their
/// cards.
pub(crate) fn delete_tag(db: &mut ProjectDb, id: TagId) -> bool {
    if db.tags.rows.remove(&id).is_none() {
        return false;
    }
    db.work_item_tags.rows.retain(|&(_, tag), _| tag != id);
    let columns: Vec<BoardColumnId> = db
        .board_columns
        .rows
        .values()
        .filter(|c| c.kind == planner_domain::enums::BoardColumnKind::Tag(id))
        .map(|c| c.id)
        .collect();
    for column in columns {
        delete_board_column(db, column);
    }
    true
}

/// Deletes the board `id` and, by cascade, its columns with their cards.
pub(crate) fn delete_board(db: &mut ProjectDb, id: BoardId) -> bool {
    if db.boards.rows.remove(&id).is_none() {
        return false;
    }
    let columns: Vec<BoardColumnId> = db
        .board_columns
        .rows
        .values()
        .filter(|c| c.board() == id)
        .map(|c| c.id)
        .collect();
    for column in columns {
        delete_board_column(db, column);
    }
    true
}

/// Whether the Work Item `id` exists and is an Issue (`fk_blockings_blocker` references
/// `(id, kind)` with `blocker_kind` = `issue`).
pub(crate) fn is_issue(db: &ProjectDb, id: WorkItemId) -> bool {
    db.work_items
        .rows
        .get(&id)
        .is_some_and(|w| w.kind() == WorkItemKind::Issue)
}
