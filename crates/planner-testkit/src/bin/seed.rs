//! Performance data seeder (testing.md T11 and › Performance test; NFR-PERF-001, NFR-PERF-005).
//!
//! Loads the data of the performance test into a database set that a running `planner-server`
//! serves, connected with `sqlx` as the runtime account and configured from the server's own
//! environment (`PLANNER_DB_*`, `PLANNER_LISTEN_ADDR`, `PLANNER_PUBLIC_URL`):
//!
//! 1. inserts the users (one administrator among them), a session of that administrator and
//!    one token per user;
//! 2. creates the projects through the running server, `POST /admin/projects` with that
//!    session (cookie, `X-CSRF-Token`, `Origin`), so the server provisions their databases;
//! 3. inserts the volume rows (Work Items, comments, project audit entries and the Sprints,
//!    Releases, tags, board and cards they refer to) with multi-row `INSERT`s into the
//!    provisioned project databases.
//!
//! Every count is a flag whose default is the T11 volume; a smaller scale is chosen with the
//! flags (`seed --help`). The seeder expects no earlier seed with the same `--prefix`. It writes
//! a manifest (JSON, holding the token secrets) that `perf/load.js` reads.
//!
//! Project roles: non-administrator user `n` (0-based) owns every project `j` with
//! `j % owner-groups == n % owner-groups`, and its token holds `read+write` on exactly those
//! projects. With at most `owner-groups` k6 virtual users, each using the token of user `n` =
//! its own index, no two virtual users act on the same project, so the Sprint activation of one
//! never meets the active Sprint of another (FR-SPR-008).

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clap::Parser;
use planner_testkit::fixtures::{
    Fixtures, GrantLevel, NewSession, NewToken, NewUser, SessionFixture, TokenFixture,
};
use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};
use sqlx::{AssertSqlSafe, ConnectOptions as _, Connection as _, MySqlConnection};
use tokio::task::JoinSet;

type Result<T, E = Box<dyn Error + Send + Sync>> = std::result::Result<T, E>;

/// The session cookie of the WEBSITE (security.md › WEBSITE sessions).
const SESSION_COOKIE: &str = "__Host-planner_session";

/// Work Items are generated in blocks of 20 positions: the kind of each position and the
/// position of its parent in the same block, if any (BR-WI-014: Epic > Feature > User Story >
/// Task; a Task may also sit under a Defect, Refactoring or Spike).
const BLOCK: [(&str, Option<usize>); 20] = [
    ("epic", None),
    ("feature", Some(0)),
    ("userstory", Some(1)),
    ("userstory", Some(1)),
    ("task", Some(2)),
    ("task", Some(3)),
    ("defect", None),
    ("task", Some(6)),
    ("refactoring", None),
    ("spike", None),
    ("task", None),
    ("task", None),
    ("task", None),
    ("task", None),
    ("task", None),
    ("task", None),
    ("issue", None),
    ("issue", None),
    ("userstory", Some(1)),
    ("issue", None),
];

/// The position of the Issue that blocks the Work Item at [`BLOCKED_POS`] in every open block.
const BLOCKER_POS: usize = 19;
/// The position blocked by [`BLOCKER_POS`].
const BLOCKED_POS: usize = 10;

/// Comment kinds (FR-CMT, `comments.kind`).
const COMMENT_KINDS: [&str; 15] = [
    "HYPOTHESIS",
    "TEST",
    "FINDING",
    "DECISION",
    "PROGRESS",
    "UPDATE",
    "NOTE",
    "QUESTION",
    "FOLLOW-UP",
    "BLOCKER",
    "HANDOFF",
    "ASSUMPTION",
    "RISK",
    "REVIEW",
    "DEBT",
];

/// Seconds in the year over which the generated date-times are spread.
const YEAR_SECS: u64 = 365 * 86_400;

/// Performance data seeder (testing.md T11). Defaults are the full performance-test volume.
///
/// Database and server settings come from the server's environment: `PLANNER_DB_HOST`,
/// `PLANNER_DB_PORT`, `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD`,
/// `PLANNER_DB_SSL_MODE`, `PLANNER_DB_SSL_CA`, `PLANNER_LISTEN_ADDR` and `PLANNER_PUBLIC_URL`
/// (load `dev/planner.env` or the production configuration first).
#[derive(Debug, Parser)]
#[command(name = "seed", version)]
struct Args {
    /// Projects to create through the server.
    #[arg(long, default_value_t = 500)]
    projects: u16,
    /// User profiles, the administrator included.
    #[arg(long, default_value_t = 500)]
    users: u32,
    /// Work Items per project.
    #[arg(long, default_value_t = 10_000)]
    work_items: u32,
    /// Comments per project.
    #[arg(long, default_value_t = 100_000)]
    comments: u32,
    /// Project audit-log entries per project.
    #[arg(long, default_value_t = 500_000)]
    audit: u32,
    /// Sprints per project: the first half closed, the rest planned.
    #[arg(long, default_value_t = 20)]
    sprints: u16,
    /// Releases per project: the first half released, the rest unreleased.
    #[arg(long, default_value_t = 10)]
    releases: u16,
    /// Tags per project: tag 1 defines the board's tag column, the others are labels.
    #[arg(long, default_value_t = 10)]
    tags: u16,
    /// Owner groups: user `n` owns project `j` when `j % groups == n % groups`. At most this
    /// many k6 virtual users act on disjoint projects.
    #[arg(long, default_value_t = 100)]
    owner_groups: u32,
    /// Projects whose volume rows are inserted concurrently (one connection each).
    #[arg(long, default_value_t = 4)]
    jobs: usize,
    /// Rows per multi-row `INSERT`.
    #[arg(long, default_value_t = 1_000)]
    batch: usize,
    /// Prefix of the user subjects (`<prefix>-user-0000`) and project names (`<prefix>_0000`):
    /// lowercase letter first, then lowercase letters and digits.
    #[arg(long, default_value = "perf")]
    prefix: String,
    /// Validity of the seeded tokens, in days from now.
    #[arg(long, default_value_t = 30)]
    token_days: u32,
    /// Where the manifest for `perf/load.js` is written (it holds the token secrets).
    #[arg(long, default_value = "target/perf/seed.json")]
    manifest: PathBuf,
    /// Base URL of the running server; default `http://$PLANNER_LISTEN_ADDR`.
    #[arg(long)]
    server_url: Option<String>,
    /// Public URL of the server, whose origin the CSRF check expects in `Origin`; default
    /// `$PLANNER_PUBLIC_URL`.
    #[arg(long)]
    public_url: Option<String>,
}

/// The volume of one project and the users who act in it.
struct Volume {
    work_items: u32,
    comments: u32,
    audit: u32,
    sprints: u16,
    releases: u16,
    tags: u16,
    batch: usize,
}

/// One project to fill: its name and its owners (user id and token device).
struct ProjectPlan {
    name: String,
    owners: Vec<(u32, String)>,
}

/// Row counts of one project after seeding.
struct Counts {
    work_items: i64,
    comments: i64,
    audit: i64,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run(Args::parse()).await {
        eprintln!("seed: {e}");
        std::process::exit(1);
    }
}

async fn run(args: Args) -> Result<()> {
    validate(&args)?;
    let options = connect_options()?;
    let server_url = match &args.server_url {
        Some(url) => url.trim_end_matches('/').to_owned(),
        None => format!("http://{}", env("PLANNER_LISTEN_ADDR")?),
    };
    let public_url = match &args.public_url {
        Some(url) => url.clone(),
        None => env("PLANNER_PUBLIC_URL")?,
    };
    let origin = reqwest::Url::parse(&public_url)?
        .origin()
        .ascii_serialization();
    let started = Instant::now();

    let mut fx = Fixtures::from_connection(options.connect().await?);
    refuse_earlier_seed(&options, &args.prefix).await?;

    // Step 1: users, the administrator's session, later one token per user.
    let admin = fx
        .insert_user(&NewUser::new(&format!("{}-admin", args.prefix)).admin())
        .await;
    let mut users = Vec::with_capacity(usize::try_from(args.users - 1)?);
    for n in 0..args.users - 1 {
        users.push(
            fx.insert_user(&NewUser::new(&format!("{}-user-{n:04}", args.prefix)))
                .await,
        );
    }
    let session = fx.insert_session(&NewSession::new(admin)).await;
    println!("users: {} (administrator id {admin})", args.users);

    // Step 2: projects through the server.
    let client = reqwest::Client::new();
    let mut projects = Vec::with_capacity(usize::from(args.projects));
    for j in 0..args.projects {
        let name = format!("{}_{j:04}", args.prefix);
        let owners: Vec<u32> = owned_by(&users, args.owner_groups, u32::from(j));
        create_project(&client, &server_url, &origin, &session, &name, &owners).await?;
        let id = fx.project_id(&name).await;
        projects.push((id, name, owners));
    }
    println!("projects: {} created through {server_url}", projects.len());

    // Step 1 (end): tokens, whose grants name the projects.
    let expires = i64::from(args.token_days) * 86_400;
    let mut admin_token = NewToken::new(admin);
    admin_token.expires_offset_secs = expires;
    for (id, _, _) in &projects {
        admin_token = admin_token.grant(*id, GrantLevel::ReadWrite);
    }
    let admin_token = fx.insert_token(&admin_token).await;
    let mut tokens: Vec<(u32, TokenFixture, Vec<usize>)> = Vec::with_capacity(users.len());
    for (n, user) in users.iter().enumerate() {
        let group = u32::try_from(n)? % args.owner_groups;
        let mut token = NewToken::new(*user);
        token.expires_offset_secs = expires;
        let mut owned = Vec::new();
        for (index, (id, _, _)) in projects.iter().enumerate() {
            if u32::try_from(index)? % args.owner_groups == group {
                token = token.grant(*id, GrantLevel::ReadWrite);
                owned.push(index);
            }
        }
        tokens.push((*user, fx.insert_token(&token).await, owned));
    }
    fx.close().await;
    println!("tokens: {}", tokens.len() + 1);

    // Step 3: the volume rows, `--jobs` projects at a time.
    let device_of = |user: u32| {
        tokens
            .iter()
            .find(|(id, _, _)| *id == user)
            .map(|(_, token, _)| token.device_id.clone())
            .expect("every user has a token")
    };
    let plans: Vec<ProjectPlan> = projects
        .iter()
        .map(|(_, name, owners)| ProjectPlan {
            name: name.clone(),
            owners: owners.iter().map(|o| (*o, device_of(*o))).collect(),
        })
        .collect();
    let volume = Arc::new(Volume {
        work_items: args.work_items,
        comments: args.comments,
        audit: args.audit,
        sprints: args.sprints,
        releases: args.releases,
        tags: args.tags,
        batch: args.batch,
    });
    fill_projects(&options, plans, &volume, args.jobs).await?;
    println!("volume rows inserted in {:.1?}", started.elapsed());

    write_manifest(&args, &volume, &projects, &admin_token, &tokens)?;
    println!("manifest: {}", args.manifest.display());

    verify(&options, &args, &projects).await?;
    println!("done in {:.1?}", started.elapsed());
    Ok(())
}

/// Refuses counts outside the column types and settings that make no sense.
fn validate(args: &Args) -> Result<()> {
    let prefix_ok = args.prefix.len() <= 40
        && args.prefix.starts_with(|c: char| c.is_ascii_lowercase())
        && args
            .prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !prefix_ok {
        return Err(
            "--prefix: 1-40 characters, a lowercase letter then lowercase letters or \
                    digits"
                .into(),
        );
    }
    if args.users < 2 {
        return Err("--users: at least 2 (the administrator and one user)".into());
    }
    if args.owner_groups == 0
        || args.owner_groups > args.users - 1
        || args.owner_groups > u32::from(args.projects.max(1))
    {
        return Err(
            "--owner-groups: between 1 and both --projects and --users minus 1, so that \
                    every project has an owner and every user owns a project"
                .into(),
        );
    }
    if args.work_items > 16_777_215 {
        return Err("--work-items: at most 16,777,215 (work_items.id MEDIUMINT UNSIGNED)".into());
    }
    if args.work_items == 0 && args.comments > 0 {
        return Err("--comments needs at least one Work Item".into());
    }
    if args.jobs == 0 || args.batch == 0 {
        return Err("--jobs and --batch: at least 1".into());
    }
    Ok(())
}

/// A required environment variable.
fn env(name: &str) -> Result<String> {
    std::env::var(name)
        .map_err(|_| format!("{name} is not set (load the server's environment)").into())
}

/// The runtime account's connection to `planner`, as the server configures it (operations.md
/// › Configuration).
fn connect_options() -> Result<MySqlConnectOptions> {
    let port = match std::env::var("PLANNER_DB_PORT") {
        Ok(port) => port.parse()?,
        Err(_) => 3306,
    };
    let mut options = MySqlConnectOptions::new()
        .host(&env("PLANNER_DB_HOST")?)
        .port(port)
        .username(&env("PLANNER_DB_RUNTIME_USER")?)
        .password(&env("PLANNER_DB_RUNTIME_PASSWORD")?)
        .database("planner");
    let mode = std::env::var("PLANNER_DB_SSL_MODE").unwrap_or_else(|_| "disabled".to_owned());
    options = options.ssl_mode(mode.parse::<MySqlSslMode>()?);
    if let Ok(ca) = std::env::var("PLANNER_DB_SSL_CA")
        && !ca.is_empty()
    {
        options = options.ssl_ca(ca);
    }
    Ok(options)
}

/// Refuses to seed over an earlier seed with the same prefix.
async fn refuse_earlier_seed(options: &MySqlConnectOptions, prefix: &str) -> Result<()> {
    let mut conn = options.connect().await?;
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE idp_subject LIKE ?")
        .bind(format!("{prefix}-%"))
        .fetch_one(&mut conn)
        .await?;
    let projects: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE name LIKE ?")
        .bind(format!("{prefix}\\_%"))
        .fetch_one(&mut conn)
        .await?;
    conn.close().await?;
    if users > 0 || projects > 0 {
        return Err(format!(
            "an earlier seed with prefix {prefix:?} exists ({users} users, {projects} \
             projects): use another --prefix or a clean database"
        )
        .into());
    }
    Ok(())
}

/// The users that own project `index` (0-based).
fn owned_by(users: &[u32], groups: u32, index: u32) -> Vec<u32> {
    users
        .iter()
        .enumerate()
        .filter(|(n, _)| u32::try_from(*n).is_ok_and(|n| n % groups == index % groups))
        .map(|(_, id)| *id)
        .collect()
}

/// `POST /admin/projects` as the administrator's session (web-api.md › WEBSITE routes;
/// security.md › CSRF).
async fn create_project(
    client: &reqwest::Client,
    server_url: &str,
    origin: &str,
    session: &SessionFixture,
    name: &str,
    owners: &[u32],
) -> Result<()> {
    // The name is `[a-z][a-z0-9_]*` and the owners are numbers: nothing to percent-encode.
    let mut body = format!("name={name}");
    for owner in owners {
        write!(body, "&owner={owner}")?;
    }
    let response = client
        .post(format!("{server_url}/admin/projects"))
        .header("Cookie", format!("{SESSION_COOKIE}={}", session.cookie))
        .header("X-CSRF-Token", &session.csrf_token)
        .header("Origin", origin)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await?;
    let status = response.status();
    if status != reqwest::StatusCode::OK {
        let text = response.text().await.unwrap_or_default();
        let excerpt: String = text.chars().take(600).collect();
        return Err(format!("POST /admin/projects {name}: {status}: {excerpt}").into());
    }
    Ok(())
}

/// Fills every project, `jobs` at a time, each worker on its own connection.
async fn fill_projects(
    options: &MySqlConnectOptions,
    plans: Vec<ProjectPlan>,
    volume: &Arc<Volume>,
    jobs: usize,
) -> Result<()> {
    let total = plans.len();
    let mut queues: Vec<Vec<ProjectPlan>> = (0..jobs).map(|_| Vec::new()).collect();
    for (index, plan) in plans.into_iter().enumerate() {
        queues[index % jobs].push(plan);
    }
    let mut set = JoinSet::new();
    for queue in queues.into_iter().filter(|q| !q.is_empty()) {
        let options = options.clone();
        let volume = Arc::clone(volume);
        set.spawn(async move {
            let mut conn = options.connect().await?;
            for plan in &queue {
                let started = Instant::now();
                fill_project(&mut conn, plan, &volume).await?;
                println!("  {} filled in {:.1?}", plan.name, started.elapsed());
            }
            conn.close().await?;
            Ok::<_, Box<dyn Error + Send + Sync>>(queue.len())
        });
    }
    let mut done = 0;
    while let Some(joined) = set.join_next().await {
        done += joined??;
    }
    if done != total {
        return Err(format!("{done} of {total} projects filled").into());
    }
    Ok(())
}

/// Accumulates rows into one multi-row `INSERT` and runs it when it holds `limit` rows.
///
/// Every value is generated here (numbers and fixed ASCII words), never outside input, so the
/// statement is assembled as text.
struct Batch<'c> {
    conn: &'c mut MySqlConnection,
    head: String,
    sql: String,
    rows: usize,
    limit: usize,
}

impl<'c> Batch<'c> {
    fn new(conn: &'c mut MySqlConnection, head: String, limit: usize) -> Self {
        Self {
            conn,
            sql: String::new(),
            head,
            rows: 0,
            limit,
        }
    }

    /// The buffer to write the next row's `(...)` into.
    fn row(&mut self) -> &mut String {
        if self.rows == 0 {
            self.sql.clear();
            self.sql.push_str(&self.head);
        } else {
            self.sql.push(',');
        }
        self.rows += 1;
        &mut self.sql
    }

    /// Runs the statement once it holds `limit` rows.
    async fn done(&mut self) -> Result<()> {
        if self.rows >= self.limit {
            self.flush().await?;
        }
        Ok(())
    }

    /// Runs the pending rows, if any.
    async fn flush(&mut self) -> Result<()> {
        if self.rows == 0 {
            return Ok(());
        }
        let sql = std::mem::take(&mut self.sql);
        let done = sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut *self.conn)
            .await?;
        if done.rows_affected() != u64::try_from(self.rows)? {
            return Err(format!(
                "{}: {} of {} rows inserted",
                self.head,
                done.rows_affected(),
                self.rows
            )
            .into());
        }
        self.rows = 0;
        Ok(())
    }
}

/// The derived attributes of Work Item `id` (1-based).
struct Item {
    block: u64,
    pos: usize,
    kind: &'static str,
    parent: Option<(u64, &'static str)>,
    closed: bool,
}

fn item(id: u64) -> Item {
    let block = (id - 1) / 20;
    let pos = usize::try_from((id - 1) % 20).expect("a position below 20");
    let (kind, parent) = BLOCK[pos];
    Item {
        block,
        pos,
        kind,
        parent: parent.map(|p| (block * 20 + p as u64 + 1, BLOCK[p].0)),
        // A whole block is closed or open, so a closed parent never has an open child
        // (BR-CLS-001, FR-CLS-002).
        closed: block.is_multiple_of(3),
    }
}

/// Inserts the volume rows of one freshly provisioned project.
#[allow(clippy::too_many_lines)] // one linear sequence of tables, in foreign-key order
async fn fill_project(conn: &mut MySqlConnection, plan: &ProjectPlan, vol: &Volume) -> Result<()> {
    let db = format!("`planner_{}`", plan.name);
    let existing: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT (SELECT COUNT(*) FROM {db}.work_items) + (SELECT COUNT(*) FROM {db}.sprints) \
         + (SELECT COUNT(*) FROM {db}.releases) + (SELECT COUNT(*) FROM {db}.tags) \
         + (SELECT COUNT(*) FROM {db}.boards) + (SELECT COUNT(*) FROM {db}.comments)"
    )))
    .fetch_one(&mut *conn)
    .await?;
    if existing != 0 {
        return Err(format!("{db} is not freshly provisioned ({existing} rows)").into());
    }
    sqlx::raw_sql(
        "SET @base = UTC_TIMESTAMP() - INTERVAL 365 DAY, @base_date = UTC_DATE() - INTERVAL 365 DAY",
    )
    .execute(&mut *conn)
    .await?;
    let items = u64::from(vol.work_items);
    let owner = |k: u64| &plan.owners[usize::try_from(k).unwrap_or(0) % plan.owners.len()];

    // Sprints: the first half closed, the rest planned; none active (FR-SPR-008 is left to
    // the load). Releases: the first half released.
    let closed_sprints = u64::from(vol.sprints / 2);
    let planned_sprints = u64::from(vol.sprints) - closed_sprints;
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.sprints (id, name, goal, startdt, enddt, state) VALUES "),
        vol.batch,
    );
    for s in 1..=u64::from(vol.sprints) {
        let state = if s <= closed_sprints {
            "closed"
        } else {
            "planned"
        };
        let day = (s - 1) * 14;
        write!(
            batch.row(),
            "({s}, 'Sprint {s}', 'Seeded Sprint {s}', @base_date + INTERVAL {day} DAY, \
             @base_date + INTERVAL {} DAY, '{state}')",
            day + 13
        )?;
        batch.done().await?;
    }
    batch.flush().await?;
    let released = u64::from(vol.releases / 2);
    let unreleased = u64::from(vol.releases) - released;
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.releases (id, name, description, plandt, releaseddt) VALUES "),
        vol.batch,
    );
    for r in 1..=u64::from(vol.releases) {
        let day = (r - 1) * 30;
        let releaseddt = if r <= released {
            format!("@base_date + INTERVAL {} DAY", day + 2)
        } else {
            "NULL".to_owned()
        };
        write!(
            batch.row(),
            "({r}, 'Release {r}', 'Seeded Release {r}', @base_date + INTERVAL {day} DAY, \
             {releaseddt})"
        )?;
        batch.done().await?;
    }
    batch.flush().await?;

    // Tags: tag 1 defines the board's tag column; the others are labels.
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.tags (id, name) VALUES "),
        vol.batch,
    );
    for t in 1..=u64::from(vol.tags) {
        let name = if t == 1 {
            "doing".to_owned()
        } else {
            format!("label-{t}")
        };
        write!(batch.row(), "({t}, '{name}')")?;
        batch.done().await?;
    }
    batch.flush().await?;
    let label_tags = u64::from(vol.tags.saturating_sub(1));
    let column_tag = |id: u64| {
        let it = item(id);
        vol.tags >= 1 && !it.closed && it.pos.is_multiple_of(5)
    };

    // Work Items, parents before children (lower ids).
    let mut batch = Batch::new(
        conn,
        format!(
            "INSERT INTO {db}.work_items (id, kind, title, description, parent_id, parent_kind, \
             planstart, planend, starteddt, closeddt, sprint_id, release_id) VALUES "
        ),
        vol.batch,
    );
    for id in 1..=items {
        let it = item(id);
        let (parent_id, parent_kind) = match it.parent {
            Some((p, kind)) => (p.to_string(), format!("'{kind}'")),
            None => ("NULL".to_owned(), "NULL".to_owned()),
        };
        let (planstart, planend) = if it.pos.is_multiple_of(2) {
            let day = it.block % 365;
            (
                format!("@base_date + INTERVAL {day} DAY"),
                format!("@base_date + INTERVAL {} DAY", day + 14),
            )
        } else {
            ("NULL".to_owned(), "NULL".to_owned())
        };
        let start = (id * YEAR_SECS / (items + 1)).min(YEAR_SECS - 7 * 86_400);
        let starteddt = if it.closed || it.pos.is_multiple_of(2) {
            format!("@base + INTERVAL {start} SECOND")
        } else {
            "NULL".to_owned()
        };
        let closeddt = if it.closed {
            format!("@base + INTERVAL {} SECOND", start + 3 * 86_400)
        } else {
            "NULL".to_owned()
        };
        let sprintable = !matches!(it.kind, "epic" | "feature");
        let sprint = if !sprintable {
            None
        } else if it.closed && closed_sprints > 0 {
            Some((it.block / 3) % closed_sprints + 1)
        } else if !it.closed && planned_sprints > 0 && (2..=9).contains(&it.pos) {
            Some(closed_sprints + it.block % planned_sprints + 1)
        } else {
            None
        };
        let release = if it.kind == "issue" {
            None
        } else if it.closed && released > 0 {
            Some(it.block % released + 1)
        } else if !it.closed && unreleased > 0 && (2..=5).contains(&it.pos) {
            Some(released + it.block % unreleased + 1)
        } else {
            None
        };
        write!(
            batch.row(),
            "({id}, '{}', 'Seeded {} {id}', 'Seeded description of work item {id}.', \
             {parent_id}, {parent_kind}, {planstart}, {planend}, {starteddt}, {closeddt}, {}, {})",
            it.kind,
            it.kind,
            opt(sprint),
            opt(release)
        )?;
        batch.done().await?;
    }
    batch.flush().await?;

    // Blockings: in every complete open block, the last Issue blocks position 10.
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.blockings (blocker_id, blocker_kind, blocked_id) VALUES "),
        vol.batch,
    );
    for block in 0..items / 20 {
        if block % 3 != 0 {
            let first = block * 20 + 1;
            write!(
                batch.row(),
                "({}, 'issue', {})",
                first + BLOCKER_POS as u64,
                first + BLOCKED_POS as u64
            )?;
            batch.done().await?;
        }
    }
    batch.flush().await?;

    // Tag applications: the column tag on some open Work Items, a label on a quarter of all.
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.work_item_tags (work_item_id, tag_id) VALUES "),
        vol.batch,
    );
    for id in 1..=items {
        let it = item(id);
        if column_tag(id) {
            write!(batch.row(), "({id}, 1)")?;
            batch.done().await?;
        }
        if label_tags > 0 && it.pos % 4 == 1 {
            write!(batch.row(), "({id}, {})", 2 + it.block % label_tags)?;
            batch.done().await?;
        }
    }
    batch.flush().await?;

    // One board: `open`, the tag column of tag 1 (when there is a tag), `closed`; and its
    // cards (FR-KBN-004…006), positions 1…n per column in id order.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "INSERT INTO {db}.boards (id, name) VALUES (1, 'Delivery')"
    )))
    .execute(&mut *conn)
    .await?;
    let (open_col, tag_col, closed_col) = board_columns(vol.tags);
    let mut columns = format!(
        "INSERT INTO {db}.board_columns (id, board_id, kind, tag_id, position) VALUES \
         ({open_col}, 1, 'open', NULL, NULL)"
    );
    if let Some(tag_col) = tag_col {
        write!(columns, ", ({tag_col}, 1, 'tag', 1, 1)")?;
    }
    write!(columns, ", ({closed_col}, 1, 'closed', NULL, NULL)")?;
    sqlx::raw_sql(AssertSqlSafe(columns))
        .execute(&mut *conn)
        .await?;
    let mut positions = [0_u64; 3];
    let mut batch = Batch::new(
        conn,
        format!("INSERT INTO {db}.board_cards (column_id, work_item_id, position) VALUES "),
        vol.batch,
    );
    for id in 1..=items {
        let (slot, column) = if item(id).closed {
            (2, closed_col)
        } else if let Some(tag_col) = tag_col.filter(|_| column_tag(id)) {
            (1, tag_col)
        } else {
            (0, open_col)
        };
        positions[slot] += 1;
        write!(batch.row(), "({column}, {id}, {})", positions[slot])?;
        batch.done().await?;
    }
    batch.flush().await?;

    // Comments, spread over the Work Items and the owners.
    let mut batch = Batch::new(
        conn,
        format!(
            "INSERT INTO {db}.comments (id, work_item_id, kind, text, author_id, createddt) \
             VALUES "
        ),
        vol.batch,
    );
    let comments = u64::from(vol.comments);
    for k in 1..=comments {
        let wi = (k - 1) % items + 1;
        let kind = COMMENT_KINDS[usize::try_from(k % 15)?];
        let at = k * YEAR_SECS / (comments + 1);
        write!(
            batch.row(),
            "({k}, {wi}, '{kind}', 'Seeded comment {k} on work item {wi}.', {}, \
             @base + INTERVAL {at} SECOND)",
            owner(k).0
        )?;
        batch.done().await?;
    }
    batch.flush().await?;

    // Project audit entries: the creation of every Work Item and comment, then changes to
    // Work Items, in time order; by the owners, from their token device or the WEBSITE.
    let mut batch = Batch::new(
        conn,
        format!(
            "INSERT INTO {db}.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
             VALUES "
        ),
        vol.batch,
    );
    let entries = u64::from(vol.audit);
    for k in 1..=entries {
        let (action, entity, entityid) = if k <= items {
            ("create", "workitem", k)
        } else if k <= items + comments {
            ("create", "comment", k - items)
        } else if items > 0 {
            ("modify", "workitem", k % items + 1)
        } else {
            ("modify", "project", 1)
        };
        let (user, device) = owner(k);
        let device = if k % 2 == 0 { device.as_str() } else { "GUI" };
        let at = k * YEAR_SECS / (entries + 1);
        write!(
            batch.row(),
            "(@base + INTERVAL {at} SECOND, {user}, '{device}', '{action}', '{entity}', \
             {entityid})"
        )?;
        batch.done().await?;
    }
    batch.flush().await?;
    Ok(())
}

/// The ids of the board's `open`, tag (when there is a tag) and `closed` columns.
fn board_columns(tags: u16) -> (u16, Option<u16>, u16) {
    if tags >= 1 {
        (1, Some(2), 3)
    } else {
        (1, None, 2)
    }
}

/// A number or `NULL`.
fn opt(value: Option<u64>) -> String {
    value.map_or_else(|| "NULL".to_owned(), |v| v.to_string())
}

/// Writes the manifest that `perf/load.js` reads. Every string in it is ASCII without quotes
/// or backslashes (names, base64url secrets, alphanumeric device ids), so no escaping is
/// needed.
fn write_manifest(
    args: &Args,
    v: &Volume,
    projects: &[(u16, String, Vec<u32>)],
    admin: &TokenFixture,
    tokens: &[(u32, TokenFixture, Vec<usize>)],
) -> Result<()> {
    let (open_col, tag_col, closed_col) = board_columns(v.tags);
    let mut json = String::new();
    writeln!(json, "{{")?;
    writeln!(json, "  \"prefix\": \"{}\",", args.prefix)?;
    writeln!(json, "  \"work_items\": {},", v.work_items)?;
    writeln!(json, "  \"comments\": {},", v.comments)?;
    writeln!(json, "  \"board\": 1,")?;
    writeln!(
        json,
        "  \"columns\": {{\"open\": {open_col}, \"doing\": {}, \"closed\": {closed_col}}},",
        tag_col.map_or_else(|| "null".to_owned(), |c| c.to_string())
    )?;
    writeln!(
        json,
        "  \"label_tag\": {},",
        if v.tags >= 2 { "2" } else { "null" }
    )?;
    let names: Vec<String> = projects
        .iter()
        .map(|(_, n, _)| format!("\"{n}\""))
        .collect();
    writeln!(json, "  \"projects\": [{}],", names.join(", "))?;
    writeln!(
        json,
        "  \"admin_token\": {{\"secret\": \"{}\", \"device\": \"{}\"}},",
        admin.secret, admin.device_id
    )?;
    writeln!(json, "  \"tokens\": [")?;
    for (i, (user, token, owned)) in tokens.iter().enumerate() {
        let owned: Vec<String> = owned.iter().map(ToString::to_string).collect();
        let comma = if i + 1 < tokens.len() { "," } else { "" };
        writeln!(
            json,
            "    {{\"user\": {user}, \"secret\": \"{}\", \"device\": \"{}\", \"projects\": [{}]}}{comma}",
            token.secret,
            token.device_id,
            owned.join(", ")
        )?;
    }
    writeln!(json, "  ]")?;
    writeln!(json, "}}")?;
    if let Some(dir) = args.manifest.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&args.manifest, &json)?;
    Ok(())
}

/// Writes `text` to `path`, readable by its owner only on Unix (the file holds token secrets).
fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())?;
    Ok(())
}

/// Prints the central counts and the `COUNT(*)` of three sampled projects (first, middle,
/// last), and fails when one differs from the requested volume.
async fn verify(
    options: &MySqlConnectOptions,
    args: &Args,
    projects: &[(u16, String, Vec<u32>)],
) -> Result<()> {
    let mut conn = options.connect().await?;
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE idp_subject LIKE ?")
        .bind(format!("{}-%", args.prefix))
        .fetch_one(&mut conn)
        .await?;
    let seeded_projects: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE name LIKE ? AND state = 'active'")
            .bind(format!("{}\\_%", args.prefix))
            .fetch_one(&mut conn)
            .await?;
    println!("central: users {users}, active projects {seeded_projects}");
    let mut failures = Vec::new();
    if users != i64::from(args.users) {
        failures.push(format!("users {users} != {}", args.users));
    }
    if seeded_projects != i64::from(args.projects) {
        failures.push(format!("projects {seeded_projects} != {}", args.projects));
    }
    let mut samples: Vec<usize> = vec![0, projects.len() / 2, projects.len().saturating_sub(1)];
    samples.dedup();
    for index in samples.into_iter().filter(|i| *i < projects.len()) {
        let name = &projects[index].1;
        let counts = count(&mut conn, name).await?;
        println!(
            "{name}: work_items {}, comments {}, audit_log {}",
            counts.work_items, counts.comments, counts.audit
        );
        if counts.work_items != i64::from(args.work_items)
            || counts.comments != i64::from(args.comments)
            || counts.audit != i64::from(args.audit)
        {
            failures.push(format!("{name}: counts differ from the requested volume"));
        }
    }
    conn.close().await?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; ").into())
    }
}

/// `COUNT(*)` of the volume tables of one project.
async fn count(conn: &mut MySqlConnection, name: &str) -> Result<Counts> {
    let db = format!("`planner_{name}`");
    let (work_items, comments, audit): (i64, i64, i64) = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT (SELECT COUNT(*) FROM {db}.work_items), (SELECT COUNT(*) FROM {db}.comments), \
         (SELECT COUNT(*) FROM {db}.audit_log)"
    )))
    .fetch_one(&mut *conn)
    .await?;
    Ok(Counts {
        work_items,
        comments,
        audit,
    })
}
