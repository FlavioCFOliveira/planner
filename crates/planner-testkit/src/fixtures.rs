//! Row fixtures for tests that run a real server over a fresh database set (testing.md ›
//! Integration tests, T10, T11).
//!
//! Users and sessions are otherwise created only by an OIDC login, and tokens only by a CLI
//! login (FR-IDN-017, FR-AUTH-045); `planner-testkit` holds no Identity Provider, so tests
//! insert these rows directly, connected as the runtime account (which holds `INSERT` on
//! `users`, `sessions`, `tokens` and `refresh_credentials`; database-schema.md › Privileges).
//! A token carries no grant: its permissions are its user's roles (FR-AUTH-008). Projects are
//! not inserted here: they are created through the server so that it provisions their
//! databases itself (T11).
//!
//! The rows follow the formats of security.md: a session id and a credential are 32 CSPRNG
//! bytes (drawn by MariaDB's `RANDOM_BYTES`) in base64url without padding, a credential
//! prefixed with its type (`plnr_at_`, `plnr_rt_`, `plnr_st_`); only SHA-256 of the session id
//! and of each credential is stored; the session's `csrf_token` is stored as its 32 raw bytes
//! and presented as their base64url text.
//!
//! Date-times are written as offsets from the current UTC time, never through a controlled clock
//! (T10): a negative offset backdates the row. The time is the database server's for tokens and
//! this host's for sessions. Where the database runs in a virtual machine (Docker on macOS) the
//! two clocks differ by milliseconds, and a session created "now" by the one that is ahead is
//! created after the server's current second: the server, which runs on this host, refuses it.
//!
//! The central tables exist only once the server under test has run its startup migration, so
//! [`Fixtures::connect`] is called after the server has started.

use crate::clock::now;
use sqlx::{AssertSqlSafe, Connection, MySqlConnection, Row as _};

use crate::mariadb::{Conn, DbSet};
use crate::set_name::SetName;

/// The kind of a token (`tokens.kind`, FR-AUTH-062).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// `login`: an access credential (8 h) and a refresh credential (30 days from its issue).
    Login,
    /// `setup-token`: one credential valid for 365 days, no refresh.
    SetupToken,
}

impl TokenKind {
    /// The `tokens.kind` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::SetupToken => "setup-token",
        }
    }

    /// The prefix of the credential presented as `Authorization: Bearer` (security.md SE4).
    #[must_use]
    pub const fn access_prefix(self) -> &'static str {
        match self {
            Self::Login => "plnr_at_",
            Self::SetupToken => "plnr_st_",
        }
    }
}

/// A `users` row to insert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewUser {
    /// `idp_subject` (DM1: 1–255 printable ASCII characters, no space at either end).
    pub idp_subject: String,
    /// `name`.
    pub name: Option<String>,
    /// `email`.
    pub email: Option<String>,
    /// `displayname`.
    pub displayname: Option<String>,
    /// `is_admin`.
    pub is_admin: bool,
    /// `is_deactivated`.
    pub is_deactivated: bool,
}

impl NewUser {
    /// An active, non-administrator user with subject `idp_subject` and display name, name and
    /// e-mail derived from it.
    #[must_use]
    pub fn new(idp_subject: &str) -> Self {
        Self {
            idp_subject: idp_subject.to_owned(),
            name: Some(idp_subject.to_owned()),
            email: Some(format!("{idp_subject}@example.test")),
            displayname: Some(idp_subject.to_owned()),
            is_admin: false,
            is_deactivated: false,
        }
    }

    /// The same user as an administrator.
    #[must_use]
    pub fn admin(mut self) -> Self {
        self.is_admin = true;
        self
    }

    /// The same user, deactivated.
    #[must_use]
    pub fn deactivated(mut self) -> Self {
        self.is_deactivated = true;
        self
    }
}

/// A `tokens` row to insert, with the first `refresh_credentials` row of a `login` token.
///
/// Offsets are seconds from the database server's current UTC time (negative: in the past).
/// The rows must satisfy `ck_tokens_expiry` (`expiresdt` after `issueddt`) and
/// `ck_tokens_refreshed` (`refresheddt` not before `issueddt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewToken {
    /// `user_id`.
    pub user_id: u32,
    /// `kind`.
    pub kind: TokenKind,
    /// `deviceid` (24 ASCII letters and digits, FR-AUTH-013); `None` draws a random one.
    pub device_id: Option<String>,
    /// `issueddt`.
    pub issued_offset_secs: i64,
    /// `refresheddt`, and the `issueddt` of the refresh credential of a `login` token.
    pub refreshed_offset_secs: i64,
    /// `access_expiresdt` (negative or zero: the access credential is expired, FR-AUTH-002).
    pub access_expires_offset_secs: i64,
    /// `expiresdt` (negative or zero: the token is expired, FR-AUTH-026, FR-AUTH-059).
    pub expires_offset_secs: i64,
    /// `revoked`.
    pub revoked: bool,
}

impl NewToken {
    /// A valid token of kind `login` of `user_id`, as a login one minute ago creates it:
    /// issued and refreshed one minute ago, access credential valid 8 h from then, expiring 30
    /// days after its last use, not revoked, on a random device.
    #[must_use]
    pub const fn new(user_id: u32) -> Self {
        Self {
            user_id,
            kind: TokenKind::Login,
            device_id: None,
            issued_offset_secs: -60,
            refreshed_offset_secs: -60,
            access_expires_offset_secs: 8 * 3_600 - 60,
            expires_offset_secs: 30 * 86_400 - 60,
            revoked: false,
        }
    }

    /// A valid setup token of `user_id`: created one minute ago, valid 365 days from then
    /// (`access_expiresdt` = `expiresdt`), not revoked, on a random device.
    #[must_use]
    pub const fn setup(user_id: u32) -> Self {
        Self {
            user_id,
            kind: TokenKind::SetupToken,
            device_id: None,
            issued_offset_secs: -60,
            refreshed_offset_secs: -60,
            access_expires_offset_secs: 365 * 86_400 - 60,
            expires_offset_secs: 365 * 86_400 - 60,
            revoked: false,
        }
    }

    /// The same token bound to `device_id`.
    #[must_use]
    pub fn on_device(mut self, device_id: &str) -> Self {
        self.device_id = Some(device_id.to_owned());
        self
    }

    /// The same token, revoked.
    #[must_use]
    pub const fn revoked(mut self) -> Self {
        self.revoked = true;
        self
    }
}

/// A token as inserted: what a CLI presents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenFixture {
    /// `tokens.id`.
    pub id: u32,
    /// `tokens.kind`.
    pub kind: TokenKind,
    /// The access credential (`plnr_at_…`) or the setup token (`plnr_st_…`), for
    /// `Authorization: Bearer`.
    pub secret: String,
    /// The refresh credential (`plnr_rt_…`) of a `login` token; `None` for a setup token.
    pub refresh: Option<String>,
    /// The device id, for `X-Device-Id`.
    pub device_id: String,
}

/// A `tokens` row as read back, its date-times as offsets from the database server's current
/// UTC time (T10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRow {
    /// `user_id`.
    pub user_id: u32,
    /// `kind`: `login` or `setup-token`.
    pub kind: String,
    /// `deviceid`.
    pub device_id: String,
    /// `revoked`.
    pub revoked: bool,
    /// Seconds from now to `refresheddt` (negative: in the past).
    pub refreshed_offset_secs: i64,
    /// Seconds from now to `access_expiresdt`.
    pub access_expires_offset_secs: i64,
    /// Seconds from now to `expiresdt`.
    pub expires_offset_secs: i64,
}

/// A `sessions` row to insert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewSession {
    /// `user_id`.
    pub user_id: u32,
    /// `createddt`, in seconds from now (negative: in the past).
    pub created_offset_secs: i64,
    /// `lastseendt`, in seconds from now; not earlier than `createddt` (`ck_sessions_seen`).
    pub last_seen_offset_secs: i64,
}

impl NewSession {
    /// A session of `user_id` created and last seen now.
    #[must_use]
    pub const fn new(user_id: u32) -> Self {
        Self {
            user_id,
            created_offset_secs: 0,
            last_seen_offset_secs: 0,
        }
    }

    /// The same session with `createddt` and `lastseendt` at the given offsets from now.
    #[must_use]
    pub const fn at(mut self, created_offset_secs: i64, last_seen_offset_secs: i64) -> Self {
        self.created_offset_secs = created_offset_secs;
        self.last_seen_offset_secs = last_seen_offset_secs;
        self
    }
}

/// A session as inserted: what a browser presents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFixture {
    /// The session id, the value of the `__Host-planner_session` cookie.
    pub cookie: String,
    /// The synchronizer token (base64url), for `X-CSRF-Token` or the `csrf_token` field.
    pub csrf_token: String,
}

/// A `users` row as read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    /// `id`.
    pub id: u32,
    /// `name`.
    pub name: Option<String>,
    /// `email`.
    pub email: Option<String>,
    /// `displayname`.
    pub displayname: Option<String>,
    /// `is_admin`.
    pub is_admin: bool,
    /// `is_deactivated`.
    pub is_deactivated: bool,
}

/// A `users` row as decoded: id, name, email, displayname, `is_admin`, `is_deactivated`.
type UserTuple = (u64, Option<String>, Option<String>, Option<String>, u8, u8);

/// A `sessions` row as read back, its date-times as ages against this host's current UTC time
/// (T10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionRow {
    /// `user_id`.
    pub user_id: u32,
    /// Seconds since `createddt`.
    pub created_secs_ago: i64,
    /// Seconds since `lastseendt`.
    pub last_seen_secs_ago: i64,
}

/// A central `audit_log` entry as read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CentralEntry {
    /// `action`: `create`, `modify` or `delete`.
    pub action: String,
    /// `user_id`.
    pub user_id: u32,
    /// `deviceid`: `GUI` or a token's device.
    pub device_id: String,
    /// `createddt`, `YYYY-MM-DD hh:mm:ss`.
    pub createddt: String,
}

/// A connection to the central database `planner` as the runtime account, which inserts the
/// fixture rows.
pub struct Fixtures {
    conn: MySqlConnection,
    /// `None` on an installation, whose names the statements have.
    set: Option<SetName>,
}

impl Fixtures {
    /// Connects to `planner` on `set` as its runtime account.
    ///
    /// # Panics
    ///
    /// Panics when the connection fails: test support fails the test loudly.
    pub async fn connect(set: &DbSet) -> Self {
        let conn = set.connect(&set.runtime, Some("planner")).await;
        Self {
            conn: conn.into_inner(),
            set: Some(set.name.clone()),
        }
    }

    /// Wraps a connection already open to `planner` as the runtime account (the performance
    /// seeder connects with the server's own configuration, T11).
    #[must_use]
    pub fn from_connection(conn: MySqlConnection) -> Self {
        Self { conn, set: None }
    }

    /// `sql`, or the name of a database, with the names of the set (`planner_<project>` in the text).
    fn named(&self, sql: &str) -> String {
        self.set
            .as_ref()
            .map_or_else(|| sql.to_owned(), |set| set.sql(sql))
    }

    /// Inserts a `users` row and returns its id.
    ///
    /// # Panics
    ///
    /// Panics when the insert fails (for example a duplicate subject or a CHECK violation).
    pub async fn insert_user(&mut self, user: &NewUser) -> u32 {
        let result = sqlx::query(
            "INSERT INTO users (idp_subject, name, email, displayname, is_admin, is_deactivated) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&user.idp_subject)
        .bind(&user.name)
        .bind(&user.email)
        .bind(&user.displayname)
        .bind(u8::from(user.is_admin))
        .bind(u8::from(user.is_deactivated))
        .execute(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("insert user {}: {e}", user.idp_subject));
        u32::try_from(result.last_insert_id()).expect("users.id fits MEDIUMINT UNSIGNED")
    }

    /// Inserts a `tokens` row and, for a `login` token, its current `refresh_credentials` row;
    /// returns the credentials and device to present.
    ///
    /// # Panics
    ///
    /// Panics when an insert fails (unknown user, a CHECK violation of the offsets).
    pub async fn insert_token(&mut self, token: &NewToken) -> TokenFixture {
        let secret = format!(
            "{}{}",
            token.kind.access_prefix(),
            base64url(&self.random_bytes().await)
        );
        let device_id = match &token.device_id {
            Some(device) => device.clone(),
            None => alphanumeric(&self.random_bytes().await[..24]),
        };
        let result = sqlx::query(
            "INSERT INTO tokens (user_id, kind, access_hash, access_expiresdt, deviceid, \
             issueddt, refresheddt, expiresdt, revoked) \
             VALUES (?, ?, UNHEX(SHA2(?, 256)), UTC_TIMESTAMP() + INTERVAL ? SECOND, ?, \
             UTC_TIMESTAMP() + INTERVAL ? SECOND, UTC_TIMESTAMP() + INTERVAL ? SECOND, \
             UTC_TIMESTAMP() + INTERVAL ? SECOND, ?)",
        )
        .bind(token.user_id)
        .bind(token.kind.as_str())
        .bind(&secret)
        .bind(token.access_expires_offset_secs)
        .bind(&device_id)
        .bind(token.issued_offset_secs)
        .bind(token.refreshed_offset_secs)
        .bind(token.expires_offset_secs)
        .bind(u8::from(token.revoked))
        .execute(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("insert token of user {}: {e}", token.user_id));
        let id = u32::try_from(result.last_insert_id()).expect("tokens.id fits MEDIUMINT");
        let refresh = match token.kind {
            TokenKind::Login => {
                let refresh = format!("plnr_rt_{}", base64url(&self.random_bytes().await));
                sqlx::query(
                    "INSERT INTO refresh_credentials (token_id, secret_hash, issueddt, replaced) \
                     VALUES (?, UNHEX(SHA2(?, 256)), UTC_TIMESTAMP() + INTERVAL ? SECOND, 0)",
                )
                .bind(id)
                .bind(&refresh)
                .bind(token.refreshed_offset_secs)
                .execute(&mut self.conn)
                .await
                .unwrap_or_else(|e| panic!("insert the refresh credential of token {id}: {e}"));
                Some(refresh)
            }
            TokenKind::SetupToken => None,
        };
        TokenFixture {
            id,
            kind: token.kind,
            secret,
            refresh,
            device_id,
        }
    }

    /// The `tokens` row `id`, if any.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn token_row(&mut self, id: u32) -> Option<TokenRow> {
        let row: Option<(u64, String, String, u8, i64, i64, i64)> = sqlx::query_as(
            "SELECT CAST(user_id AS UNSIGNED), CAST(kind AS CHAR), deviceid, revoked, \
             TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(), refresheddt), \
             TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(), access_expiresdt), \
             TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(), expiresdt) \
             FROM tokens WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("read token {id}: {e}"));
        row.map(
            |(user_id, kind, device_id, revoked, refreshed, access, expires)| TokenRow {
                user_id: u32::try_from(user_id).expect("tokens.user_id fits MEDIUMINT"),
                kind,
                device_id,
                revoked: revoked == 1,
                refreshed_offset_secs: refreshed,
                access_expires_offset_secs: access,
                expires_offset_secs: expires,
            },
        )
    }

    /// Moves the lifetimes of token `id` to the given offsets from the database server's
    /// current UTC time (T10: negative backdates): `access_expiresdt` and `expiresdt`; with
    /// `issueddt` and `refresheddt` moved to `issued_offset_secs` so the CHECK constraints
    /// hold. For a `login` token, the `issueddt` of its current refresh credential follows
    /// `refresheddt`.
    ///
    /// # Panics
    ///
    /// Panics when the update fails (a CHECK violation) or matches no token.
    pub async fn backdate_token(
        &mut self,
        id: u32,
        issued_offset_secs: i64,
        access_expires_offset_secs: i64,
        expires_offset_secs: i64,
    ) {
        let result = sqlx::query(
            "UPDATE tokens SET issueddt = UTC_TIMESTAMP() + INTERVAL ? SECOND, \
             refresheddt = UTC_TIMESTAMP() + INTERVAL ? SECOND, \
             access_expiresdt = UTC_TIMESTAMP() + INTERVAL ? SECOND, \
             expiresdt = UTC_TIMESTAMP() + INTERVAL ? SECOND WHERE id = ?",
        )
        .bind(issued_offset_secs)
        .bind(issued_offset_secs)
        .bind(access_expires_offset_secs)
        .bind(expires_offset_secs)
        .bind(id)
        .execute(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("backdate token {id}: {e}"));
        assert_eq!(result.rows_affected(), 1, "token {id} exists");
        sqlx::query(
            "UPDATE refresh_credentials SET issueddt = UTC_TIMESTAMP() + INTERVAL ? SECOND \
             WHERE token_id = ? AND replaced = 0",
        )
        .bind(issued_offset_secs)
        .bind(id)
        .execute(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("backdate the refresh credential of token {id}: {e}"));
    }

    /// Inserts a `sessions` row; returns the cookie value and the CSRF token to present.
    ///
    /// # Panics
    ///
    /// Panics when the insert fails (unknown user, `lastseendt` before `createddt`).
    pub async fn insert_session(&mut self, session: &NewSession) -> SessionFixture {
        let cookie = base64url(&self.random_bytes().await);
        let csrf = self.random_bytes().await;
        let now = now().get();
        sqlx::query(
            "INSERT INTO sessions (id_hash, user_id, csrf_token, createddt, lastseendt) \
             VALUES (UNHEX(SHA2(?, 256)), ?, ?, ? + INTERVAL ? SECOND, ? + INTERVAL ? SECOND)",
        )
        .bind(&cookie)
        .bind(session.user_id)
        .bind(&csrf)
        .bind(now)
        .bind(session.created_offset_secs)
        .bind(now)
        .bind(session.last_seen_offset_secs)
        .execute(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("insert session of user {}: {e}", session.user_id));
        SessionFixture {
            cookie,
            csrf_token: base64url(&csrf),
        }
    }

    /// The id of the project named `name`.
    ///
    /// # Panics
    ///
    /// Panics when no such project exists.
    pub async fn project_id(&mut self, name: &str) -> u16 {
        let id: u64 =
            sqlx::query_scalar("SELECT CAST(id AS UNSIGNED) FROM projects WHERE name = ?")
                .bind(name)
                .fetch_one(&mut self.conn)
                .await
                .unwrap_or_else(|e| panic!("project {name}: {e}"));
        u16::try_from(id).expect("projects.id fits SMALLINT UNSIGNED")
    }

    /// The cards of board column `column_id` in project `project`, as `(work_item_id,
    /// position)` in the column's order `(position, work_item_id)` (FR-KBN-015, FR-KBN-025).
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn card_positions(&mut self, project: &str, column_id: u16) -> Vec<(u32, u32)> {
        let sql = format!(
            "SELECT CAST(work_item_id AS UNSIGNED), CAST(position AS UNSIGNED) \
             FROM `planner_{project}`.board_cards \
             WHERE column_id = ? ORDER BY position, work_item_id"
        );
        let sql = self.named(&sql);
        // MEDIUMINT UNSIGNED decodes through `u8` in sqlx 0.9: read both columns as BIGINT.
        let rows: Vec<(u64, u64)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(column_id)
            .fetch_all(&mut self.conn)
            .await
            .unwrap_or_else(|e| panic!("read the cards of column {column_id}: {e}"));
        rows.into_iter()
            .map(|(id, position)| {
                (
                    u32::try_from(id).expect("work_item_id fits MEDIUMINT"),
                    u32::try_from(position).expect("position fits INT UNSIGNED"),
                )
            })
            .collect()
    }

    /// Sets the stored position of the card of `work_item_id` in board column `column_id` of
    /// `project` (to reach the `board_cards.position` bound, FR-KBN-021).
    ///
    /// # Panics
    ///
    /// Panics when the update fails or matches no card.
    pub async fn set_card_position(
        &mut self,
        project: &str,
        column_id: u16,
        work_item_id: u32,
        position: u32,
    ) {
        let sql = format!(
            "UPDATE `planner_{project}`.board_cards SET position = ? \
             WHERE column_id = ? AND work_item_id = ?"
        );
        let sql = self.named(&sql);
        let result = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(position)
            .bind(column_id)
            .bind(work_item_id)
            .execute(&mut self.conn)
            .await
            .unwrap_or_else(|e| panic!("set the position of card {work_item_id}: {e}"));
        assert_eq!(
            result.rows_affected(),
            1,
            "card {work_item_id} in {column_id}"
        );
    }

    /// Tries to `UPDATE` and to `DELETE` the rows of `database`.`audit_log` as the runtime
    /// account; returns the MariaDB error of each attempt, `None` when it succeeded
    /// (FR-AUD-006, BR-AUD-001).
    pub async fn try_change_audit_log(
        &mut self,
        database: &str,
    ) -> (Option<String>, Option<String>) {
        let database = self.named(database);
        let update = format!("UPDATE `{database}`.audit_log SET entityid = entityid + 1");
        let delete = format!("DELETE FROM `{database}`.audit_log");
        let update = sqlx::query(sqlx::AssertSqlSafe(update))
            .execute(&mut self.conn)
            .await
            .err()
            .map(|e| e.to_string());
        let delete = sqlx::query(sqlx::AssertSqlSafe(delete))
            .execute(&mut self.conn)
            .await
            .err()
            .map(|e| e.to_string());
        (update, delete)
    }

    /// The number of `project_roles` rows of project `project_id` (FR-PRJ-009).
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn role_count(&mut self, project_id: u16) -> u64 {
        let roles: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM project_roles WHERE project_id = ?")
                .bind(project_id)
                .fetch_one(&mut self.conn)
                .await
                .expect("count project_roles");
        u64::try_from(roles).expect("a count")
    }

    /// The `users` row whose `idp_subject` is `subject`, if any (an OIDC login creates it,
    /// FR-IDN-017).
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn user_by_subject(&mut self, subject: &str) -> Option<UserRow> {
        // MEDIUMINT UNSIGNED decodes through `u8` in sqlx 0.9: read the id as BIGINT.
        let row: Option<UserTuple> = sqlx::query_as(
            "SELECT CAST(id AS UNSIGNED), name, email, displayname, is_admin, \
                 is_deactivated FROM users WHERE idp_subject = ?",
        )
        .bind(subject)
        .fetch_optional(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("read the user {subject}: {e}"));
        row.map(
            |(id, name, email, displayname, is_admin, is_deactivated)| UserRow {
                id: u32::try_from(id).expect("users.id fits MEDIUMINT"),
                name,
                email,
                displayname,
                is_admin: is_admin == 1,
                is_deactivated: is_deactivated == 1,
            },
        )
    }

    /// The number of `users` rows.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn user_count(&mut self) -> u64 {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&mut self.conn)
            .await
            .expect("count users");
        u64::try_from(count).expect("a count")
    }

    /// Sets `users.name` of user `user_id` (a profile edit made outside the login, for
    /// FR-IDN-005).
    ///
    /// # Panics
    ///
    /// Panics when the update fails or matches no user.
    pub async fn set_user_name(&mut self, user_id: u32, name: Option<&str>) {
        let result = sqlx::query("UPDATE users SET name = ? WHERE id = ?")
            .bind(name)
            .bind(user_id)
            .execute(&mut self.conn)
            .await
            .unwrap_or_else(|e| panic!("set the name of user {user_id}: {e}"));
        assert_eq!(result.rows_affected(), 1, "user {user_id}");
    }

    /// The number of `sessions` rows of user `user_id`.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn session_count(&mut self, user_id: u32) -> u64 {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = ?")
            .bind(user_id)
            .fetch_one(&mut self.conn)
            .await
            .unwrap_or_else(|e| panic!("count the sessions of user {user_id}: {e}"));
        u64::try_from(count).expect("a count")
    }

    /// The `sessions` row presented by the cookie value `cookie` (its `id_hash` is
    /// SHA-256 of the cookie value), if any.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn session_row(&mut self, cookie: &str) -> Option<SessionRow> {
        let now = now().get();
        let row: Option<(u64, i64, i64)> = sqlx::query_as(
            "SELECT CAST(user_id AS UNSIGNED), \
             TIMESTAMPDIFF(SECOND, createddt, ?), \
             TIMESTAMPDIFF(SECOND, lastseendt, ?) \
             FROM sessions WHERE id_hash = UNHEX(SHA2(?, 256))",
        )
        .bind(now)
        .bind(now)
        .bind(cookie)
        .fetch_optional(&mut self.conn)
        .await
        .expect("read a session");
        row.map(
            |(user_id, created_secs_ago, last_seen_secs_ago)| SessionRow {
                user_id: u32::try_from(user_id).expect("sessions.user_id fits MEDIUMINT"),
                created_secs_ago,
                last_seen_secs_ago,
            },
        )
    }

    /// Moves `createddt` and `lastseendt` of the session presented by `cookie` to the given
    /// offsets from this host's current UTC time (T10: negative backdates).
    ///
    /// # Panics
    ///
    /// Panics when the update fails (`lastseendt` before `createddt`) or matches no session.
    pub async fn backdate_session(
        &mut self,
        cookie: &str,
        created_offset_secs: i64,
        last_seen_offset_secs: i64,
    ) {
        let now = now().get();
        let result = sqlx::query(
            "UPDATE sessions SET createddt = ? + INTERVAL ? SECOND, \
             lastseendt = ? + INTERVAL ? SECOND \
             WHERE id_hash = UNHEX(SHA2(?, 256))",
        )
        .bind(now)
        .bind(created_offset_secs)
        .bind(now)
        .bind(last_seen_offset_secs)
        .bind(cookie)
        .execute(&mut self.conn)
        .await
        .expect("backdate a session");
        assert_eq!(result.rows_affected(), 1, "the session exists");
    }

    /// The central `audit_log` entries about `entity` `entity_id` (`entity` is one of
    /// `project`, `user`, `role`, `token`), in id order.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn central_audit(&mut self, entity: &str, entity_id: u32) -> Vec<CentralEntry> {
        let rows: Vec<(String, u64, String, String)> = sqlx::query_as(
            "SELECT CAST(action AS CHAR), CAST(user_id AS UNSIGNED), deviceid, \
             DATE_FORMAT(createddt, '%Y-%m-%d %H:%i:%s') \
             FROM audit_log WHERE entity = ? AND entityid = ? ORDER BY id",
        )
        .bind(entity)
        .bind(entity_id)
        .fetch_all(&mut self.conn)
        .await
        .unwrap_or_else(|e| panic!("read the audit entries of {entity} {entity_id}: {e}"));
        rows.into_iter()
            .map(|(action, user_id, device_id, createddt)| CentralEntry {
                action,
                user_id: u32::try_from(user_id).expect("audit_log.user_id fits MEDIUMINT"),
                device_id,
                createddt,
            })
            .collect()
    }

    /// Closes the connection.
    ///
    /// # Panics
    ///
    /// Panics when the close fails.
    pub async fn close(self) {
        self.conn
            .close()
            .await
            .expect("close the fixture connection");
    }

    /// 32 bytes from MariaDB's CSPRNG (`RANDOM_BYTES`).
    async fn random_bytes(&mut self) -> Vec<u8> {
        let bytes: Vec<u8> = sqlx::query_scalar("SELECT RANDOM_BYTES(32)")
            .fetch_one(&mut self.conn)
            .await
            .expect("SELECT RANDOM_BYTES(32)");
        assert_eq!(bytes.len(), 32, "RANDOM_BYTES(32) length");
        bytes
    }
}

/// Whether the database `name` exists on `set`, as the provisioning account sees it (it holds
/// privileges on every `planner\_%` database; FR-PRJ-002, FR-PRJ-009).
///
/// # Panics
///
/// Panics when the connection or the read fails.
pub async fn database_exists(set: &DbSet, name: &str) -> bool {
    let mut conn = set.connect(&set.provisioning, None).await;
    let count: i64 = conn
        .scalar(&format!(
            "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '{name}'"
        ))
        .await;
    conn.close()
        .await
        .expect("close the provisioning connection");
    count > 0
}

/// A connection as the administrator of a database set ([`DbSet::admin`]), for the operations tests that
/// put it in a state no account of planner can reach by itself: a project left by a crashed sequence, a
/// database newer than the binary, a revoked privilege of the migration account (testing.md ›
/// Integration tests: Migrations, Recovery).
///
/// Statements are SQL text written by the test itself (fixed names, no outside input), with the names of an
/// installation, `planner` and `planner_<project>`; so are the names in what is read back ([`Conn`]). Every
/// value read back is read as text: the statement casts a non-text column (`CAST(x AS CHAR)`).
pub struct RootSql {
    conn: Conn,
}

impl RootSql {
    /// Connects as the administrator of `set`, with no default database.
    ///
    /// # Panics
    ///
    /// Panics when the connection fails: test support fails the test loudly.
    pub async fn connect(set: &DbSet) -> Self {
        Self {
            conn: set.connect_admin().await,
        }
    }

    /// Runs `sql` (one statement, text protocol) and returns the affected row count.
    ///
    /// # Panics
    ///
    /// Panics when the statement fails.
    pub async fn execute(&mut self, sql: &str) -> u64 {
        self.conn.execute(sql).await
    }

    /// Runs `sql` (one statement, text protocol); returns the affected row count or the
    /// MariaDB error text.
    ///
    /// # Errors
    ///
    /// The error text when the statement fails.
    pub async fn try_execute(&mut self, sql: &str) -> Result<u64, String> {
        self.conn
            .try_execute(sql)
            .await
            .map_err(|e| self.conn.installed(&e.to_string()))
    }

    /// The single integer `sql` returns (for example a `COUNT(*)`); a `NULL` reads as 0.
    ///
    /// # Panics
    ///
    /// Panics when the read fails or returns no row.
    pub async fn count(&mut self, sql: &str) -> i64 {
        let value: Option<i64> = self.conn.scalar(sql).await;
        value.unwrap_or(0)
    }

    /// Every row `sql` returns, each column as text (`None` for `NULL`). Non-text columns are
    /// cast by the statement.
    ///
    /// # Panics
    ///
    /// Panics when the read fails or a column is not text.
    pub async fn rows(&mut self, sql: &str) -> Vec<Vec<Option<String>>> {
        let statement = self.conn.sql(sql);
        let rows = sqlx::query(AssertSqlSafe(statement))
            .fetch_all(&mut *self.conn)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
        rows.iter()
            .map(|row| {
                (0..row.len())
                    .map(|i| {
                        row.try_get::<Option<String>, _>(i)
                            .unwrap_or_else(|e| panic!("{sql}: column {i}: {e}"))
                            .map(|text| self.conn.installed(&text))
                    })
                    .collect()
            })
            .collect()
    }

    /// Whether a transaction of the set waits for a row lock ([`Conn::waits_for_a_lock`]).
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn waits_for_a_lock(&mut self) -> bool {
        self.conn.waits_for_a_lock().await
    }

    /// The last deadlock that the server found ([`Conn::latest_deadlock`]).
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn latest_deadlock(&mut self) -> String {
        self.conn.latest_deadlock().await
    }

    /// Closes the connection.
    ///
    /// # Panics
    ///
    /// Panics when the close fails.
    pub async fn close(self) {
        self.conn.close().await.expect("close the connection");
    }
}

/// base64url without padding (RFC 4648 §5).
#[must_use]
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let sextets = [n >> 18, n >> 12, n >> 6, n];
        for sextet in &sextets[..=chunk.len()] {
            text.push(char::from(ALPHABET[(sextet & 0x3f) as usize]));
        }
    }
    text
}

/// One ASCII letter or digit per byte.
fn alphanumeric(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    bytes
        .iter()
        .map(|b| char::from(ALPHABET[usize::from(*b) % ALPHABET.len()]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{alphanumeric, base64url};

    #[test]
    fn base64url_matches_rfc_4648_vectors() {
        // RFC 4648 §10, with the URL-safe alphabet and no padding.
        for (input, expected) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64url(input.as_bytes()), expected, "{input}");
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(base64url(&[0_u8; 32]).len(), 43);
    }

    #[test]
    fn alphanumeric_device_ids() {
        let id = alphanumeric(&[
            0, 61, 62, 255, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
            25, 26,
        ]);
        assert_eq!(id.len(), 24);
        assert!(id.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert!(id.starts_with("A9A"));
    }
}
