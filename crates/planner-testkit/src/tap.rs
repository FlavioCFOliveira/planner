//! The relay between a database set and the server (testing.md T5): the names of the set, what its accounts
//! say to the server, and the errors it answers.
//!
//! The product names its databases in full in every statement, `planner` and `planner_<project>` (DA2), and
//! the server is the user's, where those are the user's. Every connection of a set goes through its [`Tap`],
//! on the loopback address, which changes the names on the way ([`SetName`]):
//!
//! * in the text of a statement, sent as such or to be prepared, a name of an installation becomes that of
//!   the set;
//! * so does the value of a parameter of a statement on `information_schema`, the only ones that the
//!   product gives a database name to. Every other value is data, and passes as it is;
//! * in the message of an error, the names of the set become those of an installation.
//!
//! A name that escaped would reach nothing of the user's: the accounts of a set have no privilege there, so
//! the server refuses the statement and the test fails (`tests/database_sets.rs`).
//!
//! The server is shared, so a test cannot read what it proves from the state of the whole server: its
//! general query log or its counters, which others move too, and which only a change of the server's
//! configuration may turn on. The relay reads the MariaDB client/server protocol as far as three
//! questions need:
//!
//! * which statements ran, on which connection and as which account ([`Tap::record`]);
//! * how many statements the server ended as the victim of a deadlock, error 1213 ([`Tap::deadlocks`]);
//! * the counters of the sessions themselves ([`Tap::session_status`]).
//!
//! The connections use no TLS, as [`crate::DbSet`] opens them and as the server does by default: one that
//! asks for it is closed.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::set_name::SetName;

/// `ER_LOCK_DEADLOCK`.
const DEADLOCK: u16 = 1213;
const COM_QUERY: u8 = 0x03;
const COM_STMT_PREPARE: u8 = 0x16;
const COM_STMT_EXECUTE: u8 = 0x17;
/// `CLIENT_SSL` and `CLIENT_DEPRECATE_EOF`, capabilities of the client.
const CLIENT_SSL: u32 = 1 << 11;
const CLIENT_DEPRECATE_EOF: u32 = 1 << 24;
/// The commands that the server does not answer: the end of the connection, a part of a long value, the
/// end of a statement.
const UNANSWERED: [u8; 3] = [0x01, 0x18, 0x19];
/// In the status of the server: another result follows.
const MORE_RESULTS: u16 = 0x0008;
/// The first byte of a success, of the end of a list and of an error.
const OK: u8 = 0x00;
const EOF: u8 = 0xfe;
const ERR: u8 = 0xff;
/// The largest payload of one packet; a longer one, or one of this size, goes on in the next.
const FULL: usize = 0xff_ffff;
/// Where a statement asks about the databases themselves, whose names it takes as values.
const INFORMATION_SCHEMA: &str = "information_schema.";

/// How a statement was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// As text.
    Query,
    /// To be prepared.
    Prepare,
    /// An execution of a prepared one.
    Execute,
}

/// A statement that a connection of the set sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// The connection, by its number on this tap.
    pub connection: u64,
    /// The account of the connection.
    pub account: String,
    /// How it was sent.
    pub command: Command,
    /// The text, with the names that the client wrote; `?` for the values of a prepared one.
    pub sql: String,
}

#[derive(Default)]
struct State {
    /// `None` while no statement is recorded.
    statements: Option<Vec<Statement>>,
    deadlocks: u64,
    /// Where each open connection takes the questions of [`Tap::session_status`].
    connections: HashMap<u64, (String, mpsc::UnboundedSender<Probe>)>,
}

/// A session variable to read, and where its value goes.
type Probe = (String, oneshot::Sender<u64>);

/// The relay of one set.
#[derive(Debug)]
pub struct Tap {
    port: u16,
    state: Arc<Shared>,
    listener: AbortHandle,
}

#[derive(Default)]
struct Shared {
    next: AtomicU64,
    state: Mutex<State>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

/// The runtime of the relays: its own, so that a test that blocks its runtime does not stop them.
fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tap")
            .enable_all()
            .build()
            .expect("the runtime of the taps")
    })
}

impl Tap {
    /// Relays the connections of the set `name` to the server at `host`:`port`.
    pub(crate) async fn start(name: SetName, host: String, port: u16) -> Self {
        let state = Arc::new(Shared::default());
        let shared = Arc::clone(&state);
        let (port, listener) = runtime()
            .spawn(async move {
                let listener = TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .expect("bind a tap");
                let own = listener.local_addr().expect("the address of a tap").port();
                let accept = tokio::spawn(async move {
                    while let Ok((client, _)) = listener.accept().await {
                        let id = shared.next.fetch_add(1, Ordering::Relaxed);
                        let (name, host, shared) =
                            (name.clone(), host.clone(), Arc::clone(&shared));
                        tokio::spawn(async move {
                            let Ok(server) = TcpStream::connect((host.as_str(), port)).await else {
                                return;
                            };
                            let _ = client.set_nodelay(true);
                            let _ = server.set_nodelay(true);
                            Relay::new(id, name, &shared).run(client, server).await;
                            shared.state().connections.remove(&id);
                        });
                    }
                });
                (own, accept.abort_handle())
            })
            .await
            .expect("start a tap");
        Self {
            port,
            state,
            listener,
        }
    }

    /// The port of the relay on the loopback address.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Records the statements from now on, until [`Tap::recorded`].
    pub fn record(&self) {
        self.state.state().statements = Some(Vec::new());
    }

    /// The statements sent since [`Tap::record`], in the order they came; none is recorded any more.
    #[must_use]
    pub fn recorded(&self) -> Vec<Statement> {
        self.state.state().statements.take().unwrap_or_default()
    }

    /// The statements that the server ended with error 1213 since the set exists. Every deadlock has one
    /// victim, and a deadlock of the set has it on a connection of the set, whose rows no one else locks.
    #[must_use]
    pub fn deadlocks(&self) -> u64 {
        self.state.state().deadlocks
    }

    /// The sum of the session status variable `name` over the open connections of `account`, read on
    /// those connections. None of them may have a statement on its way.
    ///
    /// # Panics
    ///
    /// Panics when `account` has no open connection, or one closes meanwhile.
    pub async fn session_status(&self, account: &str, name: &str) -> u64 {
        let connections: Vec<_> = self
            .state
            .state()
            .connections
            .values()
            .filter(|(user, _)| user == account)
            .map(|(_, probes)| probes.clone())
            .collect();
        assert!(!connections.is_empty(), "no connection of {account}");
        let mut sum = 0;
        for connection in connections {
            let (sender, value) = oneshot::channel();
            connection
                .send((name.to_owned(), sender))
                .expect("an open connection");
            sum += value.await.expect("the status of a session");
        }
        sum
    }
}

/// The bytes of one direction of a connection that are not read yet.
#[derive(Default)]
struct Packets(Vec<u8>);

impl Packets {
    /// The next complete payload, joined from its packets, with the sequence number of the first.
    fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        let (mut first, mut payload, mut at) = (None, Vec::new(), 0);
        loop {
            let &[a, b, c, sequence, ref rest @ ..] = self.0.get(at..)? else {
                return None;
            };
            let length = u32::from_le_bytes([a, b, c, 0]) as usize;
            payload.extend_from_slice(rest.get(..length)?);
            first = first.or(Some(sequence));
            at += 4 + length;
            if length < FULL {
                self.0.drain(..at);
                return first.map(|first| (first, payload));
            }
        }
    }
}

/// Adds `payload` to `bytes` as the packets that carry it, numbered from `sequence`.
fn pack(bytes: &mut Vec<u8>, mut sequence: u8, payload: &[u8]) {
    let mut rest = payload;
    loop {
        let (part, after) = rest.split_at(rest.len().min(FULL));
        let length = u32::try_from(part.len())
            .expect("at most FULL")
            .to_le_bytes();
        bytes.extend_from_slice(&[length[0], length[1], length[2], sequence]);
        bytes.extend_from_slice(part);
        if part.len() < FULL {
            return;
        }
        rest = after;
        sequence = sequence.wrapping_add(1);
    }
}

/// `text` with `change` applied, or as it is when it is not UTF-8.
fn changed(text: &[u8], change: impl Fn(&str) -> String) -> Vec<u8> {
    std::str::from_utf8(text).map_or_else(|_| text.to_vec(), |text| change(text).into_bytes())
}

/// The text that starts `bytes`, after its length, and what follows it.
fn text_at(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = integer_at(bytes)?;
    rest.split_at_checked(usize::try_from(length).ok()?)
}

/// Adds `text` to `bytes`, after its length.
fn put_text(bytes: &mut Vec<u8>, text: &[u8]) {
    if let Ok(length @ 0..=0xfa) = u8::try_from(text.len()) {
        bytes.push(length);
    } else {
        bytes.push(0xfe);
        bytes.extend_from_slice(&(text.len() as u64).to_le_bytes());
    }
    bytes.extend_from_slice(text);
}

/// The execution `rest` of a statement with `parameters`, all of them texts, with `change` applied to each
/// value. `None` when it is not of that form.
fn with_values(rest: &[u8], parameters: u16, change: impl Fn(&str) -> String) -> Option<Vec<u8>> {
    let count = usize::from(parameters);
    if count == 0 {
        return Some(rest.to_vec());
    }
    // The statement (4 bytes), its flags (1) and the number of iterations (4); a bit for each NULL; 1, for
    // the types that follow, of 2 bytes each; the values.
    let nulls = 9..9 + count.div_ceil(8);
    let types = nulls.end + 1..nulls.end + 1 + 2 * count;
    let texts = |kind: &[u8]| matches!(kind, [0x0f | 0xfc..=0xfe, _]);
    if rest.get(nulls.end) != Some(&1) || !rest.get(types.clone())?.chunks(2).all(texts) {
        return None;
    }
    let nulls = &rest[nulls];
    let (head, mut values) = rest.split_at(types.end);
    let mut bytes = head.to_vec();
    for _ in (0..count).filter(|i| nulls[i / 8] & (1 << (i % 8)) == 0) {
        let (value, after) = text_at(values)?;
        put_text(&mut bytes, &changed(value, &change));
        values = after;
    }
    values.is_empty().then_some(bytes)
}

fn u32_at(payload: &[u8], at: usize) -> Option<u32> {
    let bytes = payload.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// What the server has yet to say of an answer.
#[derive(Debug, PartialEq, Eq)]
enum Expected {
    /// Whether the account may enter.
    Login,
    /// One packet.
    One,
    /// The answer to the preparation of this statement.
    Preparation(String),
    /// A success, or the number of columns of a result.
    Result,
    /// This many packets that describe columns or parameters, then the rows when there are any.
    Definitions { left: u64, rows: bool },
    /// Rows, up to the end of the list.
    Rows,
}

/// The integer of variable length that starts `bytes`, and what follows it.
fn integer_at(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let (first, rest) = bytes.split_first()?;
    let width = match first {
        0..=0xfa => return Some((u64::from(*first), rest)),
        0xfc => 2,
        0xfd => 3,
        0xfe => 8,
        _ => return None,
    };
    let (value, rest) = rest.split_at_checked(width)?;
    let mut bytes = [0; 8];
    bytes[..width].copy_from_slice(value);
    Some((u64::from_le_bytes(bytes), rest))
}

/// Whether another result follows the one that `payload`, a success, ends.
fn more_results(payload: &[u8]) -> bool {
    // After the first byte: the rows affected, the last identifier and the status of the server.
    let status = payload.get(1..).and_then(|rest| {
        let (_, rest) = integer_at(rest)?;
        let (_, rest) = integer_at(rest)?;
        Some(u16::from_le_bytes([*rest.first()?, *rest.get(1)?]))
    });
    status.is_some_and(|status| status & MORE_RESULTS != 0)
}

/// A statement that the server has prepared.
struct Prepared {
    sql: String,
    parameters: u16,
}

/// One connection.
struct Relay<'a> {
    id: u64,
    name: SetName,
    shared: &'a Shared,
    account: Option<String>,
    capabilities: u32,
    from_client: Packets,
    from_server: Packets,
    /// The answers that the server has yet to end, in order.
    expected: VecDeque<Expected>,
    prepared: HashMap<u32, Prepared>,
    probes: (mpsc::UnboundedSender<Probe>, mpsc::UnboundedReceiver<Probe>),
}

impl<'a> Relay<'a> {
    fn new(id: u64, name: SetName, shared: &'a Shared) -> Self {
        Self {
            id,
            name,
            shared,
            account: None,
            capabilities: 0,
            from_client: Packets::default(),
            from_server: Packets::default(),
            expected: VecDeque::new(),
            prepared: HashMap::new(),
            probes: mpsc::unbounded_channel(),
        }
    }

    async fn run(mut self, client: TcpStream, server: TcpStream) {
        let (mut client_reads, mut client_writes) = client.into_split();
        let (mut server_reads, mut server_writes) = server.into_split();
        let mut sent = vec![0; 16 * 1024];
        let mut answered = vec![0; 16 * 1024];
        // What passes is read before it is passed on: when the client has an answer, it is counted.
        loop {
            tokio::select! {
                read = client_reads.read(&mut sent) => match read {
                    Ok(n @ 1..) => {
                        let Some(bytes) = self.sent(&sent[..n]) else {
                            return;
                        };
                        if server_writes.write_all(&bytes).await.is_err() {
                            return;
                        }
                    }
                    _ => return,
                },
                read = server_reads.read(&mut answered) => match read {
                    Ok(n @ 1..) => {
                        let bytes = self.answered(&answered[..n]);
                        if client_writes.write_all(&bytes).await.is_err() {
                            return;
                        }
                    }
                    _ => return,
                },
                // Only between two statements: `sqlx` pings a connection in the background when it returns to
                // the pool, and the answer to that is the client's.
                Some((name, answer)) = self.probes.1.recv(), if self.expected.is_empty() => {
                    match self.ask(&name, &mut server_reads, &mut server_writes).await {
                        Some(value) => { let _ = answer.send(value); }
                        None => return,
                    }
                }
            }
        }
    }

    /// What to pass on to the server of what the client sends; `None` ends the connection.
    fn sent(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        self.from_client.0.extend_from_slice(bytes);
        let mut passed = Vec::new();
        while let Some((sequence, mut payload)) = self.from_client.next() {
            if self.account.is_none() {
                self.greet(&payload)?;
            } else if sequence == 0 {
                payload = self.command(payload)?;
            }
            pack(&mut passed, sequence, &payload);
        }
        Some(passed)
    }

    /// The answer of the client to the server's greeting: its capabilities and its account.
    fn greet(&mut self, payload: &[u8]) -> Option<()> {
        self.capabilities = u32_at(payload, 0).unwrap_or_default();
        if self.capabilities & CLIENT_SSL != 0 {
            eprintln!("planner-testkit: a connection asks for TLS, which the relay does not read");
            return None;
        }
        let user = payload.get(32..).unwrap_or_default();
        let user = user.split(|b| *b == 0).next().unwrap_or_default();
        let user = String::from_utf8_lossy(user).into_owned();
        self.shared
            .state()
            .connections
            .insert(self.id, (user.clone(), self.probes.0.clone()));
        self.account = Some(user);
        self.expected.push_back(Expected::Login);
        Some(())
    }

    /// The command `payload` with the names of the set; `None` when they cannot be put in it.
    fn command(&mut self, payload: Vec<u8>) -> Option<Vec<u8>> {
        let Some((&code, rest)) = payload.split_first() else {
            return Some(payload);
        };
        if !UNANSWERED.contains(&code) {
            self.expected.push_back(match code {
                COM_QUERY | COM_STMT_EXECUTE => Expected::Result,
                COM_STMT_PREPARE => {
                    Expected::Preparation(String::from_utf8_lossy(rest).into_owned())
                }
                _ => Expected::One,
            });
        }
        let name = &self.name;
        let text = || String::from_utf8_lossy(rest).into_owned();
        let (command, sql, rest) = match code {
            COM_QUERY | COM_STMT_PREPARE => {
                let command = if code == COM_QUERY {
                    Command::Query
                } else {
                    Command::Prepare
                };
                (command, text(), changed(rest, |sql| name.sql(sql)))
            }
            COM_STMT_EXECUTE => {
                let id = u32_at(rest, 0).unwrap_or_default();
                let statement = self.prepared.get(&id)?;
                let rest = if statement.sql.contains(INFORMATION_SCHEMA) {
                    let rest = with_values(rest, statement.parameters, |value| name.sql(value));
                    if rest.is_none() {
                        eprintln!(
                            "planner-testkit: the relay reads only texts as the values of: {}",
                            statement.sql
                        );
                    }
                    rest?
                } else {
                    rest.to_vec()
                };
                (Command::Execute, statement.sql.clone(), rest)
            }
            _ => return Some(payload),
        };
        if let Some(statements) = &mut self.shared.state().statements {
            statements.push(Statement {
                connection: self.id,
                account: self.account.clone().unwrap_or_default(),
                command,
                sql,
            });
        }
        let mut payload = rest;
        payload.insert(0, code);
        Some(payload)
    }

    /// What to pass on to the client of what the server answers.
    fn answered(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.from_server.0.extend_from_slice(bytes);
        let mut passed = Vec::new();
        while let Some((sequence, mut payload)) = self.from_server.next() {
            self.follow(&payload);
            // An error: its number, the state (`#` and 5 characters) and the message.
            if payload.first() == Some(&ERR) {
                if payload.get(1..3) == Some(&DEADLOCK.to_le_bytes()) {
                    self.shared.state().deadlocks += 1;
                }
                let message = payload.split_off(payload.len().min(3));
                payload.extend(changed(&message, |text| self.name.installed(text)));
            }
            pack(&mut passed, sequence, &payload);
        }
        passed
    }

    /// Takes `payload` from what the server has yet to say.
    fn follow(&mut self, payload: &[u8]) {
        let Some(expected) = self.expected.pop_front() else {
            return;
        };
        let Some(&first) = payload.first() else {
            return;
        };
        if first == ERR {
            return;
        }
        let new_ends = self.capabilities & CLIENT_DEPRECATE_EOF != 0;
        let next = match expected {
            Expected::One => None,
            Expected::Login => (first != OK).then_some(Expected::Login),
            Expected::Preparation(sql) => {
                let count = |at| match payload.get(at..at + 2) {
                    Some(&[low, high]) => u16::from_le_bytes([low, high]),
                    _ => 0,
                };
                let (columns, parameters) = (count(5), count(7));
                if let Some(id) = u32_at(payload, 1) {
                    self.prepared.insert(id, Prepared { sql, parameters });
                }
                // Each of the two lists that is not empty has an end, but in the newer protocol.
                let end = |count: u16| u64::from(count > 0 && !new_ends);
                let left =
                    u64::from(columns) + end(columns) + u64::from(parameters) + end(parameters);
                (left > 0).then_some(Expected::Definitions { left, rows: false })
            }
            Expected::Result if first == OK => more_results(payload).then_some(Expected::Result),
            Expected::Result => integer_at(payload).map(|(columns, _)| Expected::Definitions {
                left: columns + u64::from(!new_ends),
                rows: true,
            }),
            Expected::Definitions { left: 0 | 1, rows } => rows.then_some(Expected::Rows),
            Expected::Definitions { left, rows } => Some(Expected::Definitions {
                left: left - 1,
                rows,
            }),
            // A row that starts with the same byte has a text of 16 MiB or more.
            Expected::Rows if first == EOF && payload.len() < FULL => {
                let more = if new_ends {
                    more_results(payload)
                } else {
                    // The warnings, then the status.
                    payload
                        .get(3)
                        .is_some_and(|low| u16::from(*low) & MORE_RESULTS != 0)
                };
                more.then_some(Expected::Result)
            }
            Expected::Rows => Some(Expected::Rows),
        };
        if let Some(next) = next {
            self.expected.push_front(next);
        }
    }

    /// Asks the server for a status variable of this session, between two statements of the client,
    /// which sees neither the question nor the answer.
    async fn ask(
        &mut self,
        name: &str,
        reads: &mut OwnedReadHalf,
        writes: &mut OwnedWriteHalf,
    ) -> Option<u64> {
        let sql = format!("SHOW SESSION STATUS LIKE '{name}'");
        let length = u32::try_from(sql.len() + 1).ok()?.to_le_bytes();
        let mut packet = vec![length[0], length[1], length[2], 0, COM_QUERY];
        packet.extend_from_slice(sql.as_bytes());
        writes.write_all(&packet).await.ok()?;
        // Number of columns, their definitions, then the rows, each part ended by an EOF packet; without
        // the first one when the client asked for that.
        let mut ends = if self.capabilities & CLIENT_DEPRECATE_EOF == 0 {
            2
        } else {
            1
        };
        let mut packets = Packets::default();
        let mut last = Vec::new();
        let mut buffer = [0; 1024];
        loop {
            while let Some((_, payload)) = packets.next() {
                // In a row, 0xfe is the length of a text longer than any status value.
                if payload.first() == Some(&0xfe) {
                    ends -= 1;
                    if ends == 0 {
                        return value_of(&last);
                    }
                } else {
                    last = payload;
                }
            }
            let n = reads.read(&mut buffer).await.ok().filter(|n| *n > 0)?;
            packets.0.extend_from_slice(&buffer[..n]);
        }
    }
}

/// The number in the second column of a row of two short texts.
fn value_of(row: &[u8]) -> Option<u64> {
    let (length, rest) = row.split_first()?;
    let (_, value) = rest.split_at_checked(usize::from(*length))?;
    let (length, value) = value.split_first()?;
    let value = value.get(..usize::from(*length))?;
    std::str::from_utf8(value).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(sequence: u8, payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        pack(&mut bytes, sequence, payload);
        bytes
    }

    fn set() -> SetName {
        SetName::of("pt1x0").expect("a set")
    }

    /// The answer to the preparation of statement 42, with `parameters` and no column.
    fn prepared(parameters: u8) -> Vec<u8> {
        let mut bytes = packet(1, &[OK, 42, 0, 0, 0, 0, 0, parameters, 0, 0, 0, 0]);
        for _ in 0..parameters {
            bytes.extend(packet(2, b"def ?"));
        }
        bytes.extend(packet(3, &[EOF, 0, 0, 0, 0]));
        bytes
    }

    /// The runtime account enters.
    fn enter(relay: &mut Relay<'_>) {
        relay.sent(&greeting("pt1x0_runtime"));
        relay.answered(&packet(2, &[OK, 0, 0, 0, 0, 0, 0]));
    }

    /// The execution of statement 42 with the texts `values`; `None` is NULL.
    fn execution(values: &[Option<&str>]) -> Vec<u8> {
        let mut payload = vec![COM_STMT_EXECUTE, 42, 0, 0, 0, 0, 1, 0, 0, 0];
        let mut nulls = vec![0; values.len().div_ceil(8)];
        for (i, _) in values.iter().enumerate().filter(|(_, v)| v.is_none()) {
            nulls[i / 8] |= 1 << (i % 8);
        }
        payload.extend(nulls);
        payload.push(1);
        payload.extend([0xfd, 0].repeat(values.len()));
        for value in values.iter().flatten() {
            put_text(&mut payload, value.as_bytes());
        }
        packet(0, &payload)
    }

    fn greeting(user: &str) -> Vec<u8> {
        let mut payload = vec![0; 32];
        payload.extend_from_slice(user.as_bytes());
        payload.push(0);
        packet(1, &payload)
    }

    #[test]
    fn statements_and_deadlocks_are_read_from_the_packets() {
        let shared = Shared::default();
        shared.state().statements = Some(Vec::new());
        let mut relay = Relay::new(7, set(), &shared);
        enter(&mut relay);
        // A preparation cut in two reads, its answer, and an execution of it.
        let prepare = packet(0, b"\x16SELECT ?");
        relay.sent(&prepare[..6]);
        relay.sent(&prepare[6..]);
        relay.answered(&prepared(1));
        relay.sent(&execution(&[Some("a")]));
        relay.sent(&packet(0, b"\x03COMMIT"));
        // Two errors: a deadlock and another one.
        let mut errors = packet(1, b"\xff\xbd\x04#40001Deadlock found");
        errors.extend(packet(1, b"\xff\xb5\x04#HY000Lock wait timeout exceeded"));
        relay.answered(&errors);
        let statement = |command, sql: &str| Statement {
            connection: 7,
            account: "pt1x0_runtime".to_owned(),
            command,
            sql: sql.to_owned(),
        };
        let mut state = shared.state();
        assert_eq!(
            state.statements.take().expect("recorded"),
            [
                statement(Command::Prepare, "SELECT ?"),
                statement(Command::Execute, "SELECT ?"),
                statement(Command::Query, "COMMIT"),
            ]
        );
        assert_eq!(state.deadlocks, 1);
        assert!(state.connections.contains_key(&7));
    }

    #[test]
    fn a_statement_reaches_the_server_with_the_names_of_the_set() {
        let shared = Shared::default();
        let mut relay = Relay::new(7, set(), &shared);
        let greeting = greeting("pt1x0_runtime");
        assert_eq!(relay.sent(&greeting), Some(greeting), "passed as it is");
        for (client, server) in [
            (
                &b"\x16SELECT t.`id` FROM `planner`.`users` AS t"[..],
                &b"\x16SELECT t.`id` FROM `pt1x0`.`users` AS t"[..],
            ),
            (
                b"\x03DROP TABLE `planner_mercado_fresco`.`tags`",
                b"\x03DROP TABLE `pt1x0_mercado_fresco`.`tags`",
            ),
            (
                b"\x03SELECT GET_LOCK('planner.instance', 1)",
                b"\x03SELECT GET_LOCK('pt1x0.instance', 1)",
            ),
            (b"\x01", b"\x01"),
        ] {
            assert_eq!(relay.sent(&packet(0, client)), Some(packet(0, server)));
        }
    }

    #[test]
    fn only_a_value_asked_of_information_schema_is_a_name() {
        let shared = Shared::default();
        let mut relay = Relay::new(7, set(), &shared);
        enter(&mut relay);
        let names = [Some("planner_alpha"), None, Some("tags")];
        let long = "planner ".repeat(9_000);
        let mut passed = |sql: &str, values: &[Option<&str>]| {
            relay.sent(&packet(0, format!("\x16{sql}").as_bytes()));
            relay.answered(&prepared(u8::try_from(values.len()).expect("few")));
            let sent = relay.sent(&execution(values));
            relay.answered(&packet(1, &[OK, 0, 0, 0, 0, 0, 0]));
            sent
        };
        let sql = "SELECT 1 FROM information_schema.TABLES WHERE a = ? AND b = ? AND c = ?";
        assert_eq!(
            passed(sql, &names),
            Some(execution(&[Some("pt1x0_alpha"), None, Some("tags")]))
        );
        let renamed = long.replace("planner", "pt1x0");
        let sql = "SELECT 1 FROM information_schema.TABLES WHERE a = ?";
        assert_eq!(
            passed(sql, &[Some(&long)]),
            Some(execution(&[Some(&renamed)]))
        );
        let sql = "INSERT INTO `planner`.`users` VALUES (?, ?, ?)";
        assert_eq!(passed(sql, &names), Some(execution(&names)), "data");
    }

    /// The relay's own question goes only when every answer has ended, in either form of the protocol.
    #[test]
    fn an_answer_is_followed_to_its_end() {
        for new_ends in [false, true] {
            let shared = Shared::default();
            let mut relay = Relay::new(7, set(), &shared);
            let mut hello = vec![0; 32];
            if new_ends {
                hello[..4].copy_from_slice(&CLIENT_DEPRECATE_EOF.to_le_bytes());
            }
            hello.extend_from_slice(b"u\0");
            relay.sent(&packet(1, &hello));
            // The end of a list, and the status that another result follows.
            // The bytes are the same in both: warnings and status, or two counts and the status.
            let end = |more: u8| vec![EOF, 0, 0, more, 0];
            let lists = |list: &[&[u8]]| -> Vec<Vec<u8>> {
                let mut list: Vec<_> = list.iter().map(|p| p.to_vec()).collect();
                if !new_ends {
                    list.push(end(0));
                }
                list
            };
            let ok = |more: u8| vec![OK, 0, 0, more, 0, 0, 0];
            let mut follow = |command: Option<&[u8]>, answers: &[Vec<u8>]| {
                if let Some(command) = command {
                    assert!(relay.sent(&packet(0, command)).is_some());
                }
                for (i, answer) in answers.iter().enumerate() {
                    assert!(!relay.expected.is_empty(), "{new_ends}: {command:?}, {i}");
                    relay.answered(&packet(1, answer));
                }
                assert!(relay.expected.is_empty(), "{new_ends}: {command:?}");
            };

            follow(None, &[vec![EOF, b'x'], ok(0)]);
            follow(Some(&[0x0e]), &[ok(0)]);
            follow(Some(&[0x19, 42, 0, 0, 0]), &[]);
            follow(Some(b"\x03COMMIT"), &[ok(0)]);
            follow(Some(b"\x03SET a; SET b"), &[ok(8), ok(0)]);
            follow(Some(b"\x03BAD"), &[b"\xff\x28\x04#42000no".to_vec()]);
            let mut rows = vec![vec![2]];
            rows.extend(lists(&[b"def a", b"def b"]));
            rows.extend([b"\x011\x012".to_vec(), vec![0, 0, 1], end(0)]);
            follow(Some(b"\x03SELECT 1, 2"), &rows);
            rows.pop();
            rows.extend([end(8), ok(0)]);
            follow(Some(b"\x03SELECT 1, 2; SET a"), &rows);
            let mut prepared = vec![vec![OK, 42, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0]];
            prepared.extend(lists(&[b"def ?", b"def ?"]));
            prepared.extend(lists(&[b"def a"]));
            follow(Some(b"\x16SELECT ? + ?"), &prepared);
            let mut one = vec![vec![1]];
            one.extend(lists(&[b"def a"]));
            one.push(b"\xff\x25\x05#70100interrupted".to_vec());
            follow(Some(&[COM_STMT_EXECUTE, 42, 0, 0, 0]), &one);
        }
    }

    /// What the relay does not understand does not pass.
    #[test]
    fn an_unknown_value_or_statement_ends_the_connection() {
        let shared = Shared::default();
        let mut relay = Relay::new(7, set(), &shared);
        enter(&mut relay);
        assert_eq!(relay.sent(&execution(&[Some("a")])), None, "not prepared");

        let mut relay = Relay::new(8, set(), &shared);
        enter(&mut relay);
        relay.sent(&packet(0, b"\x16SELECT ? FROM information_schema.TABLES"));
        relay.answered(&prepared(1));
        // An integer of 8 bytes.
        let mut number = vec![COM_STMT_EXECUTE, 42, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 8, 0];
        number.extend([0; 8]);
        assert_eq!(relay.sent(&packet(0, &number)), None);

        let mut relay = Relay::new(9, set(), &shared);
        let mut tls = vec![0; 32];
        tls[..4].copy_from_slice(&CLIENT_SSL.to_le_bytes());
        assert_eq!(relay.sent(&packet(1, &tls)), None, "TLS");
    }

    #[test]
    fn an_error_names_the_databases_of_an_installation_and_a_row_is_untouched() {
        let shared = Shared::default();
        let mut relay = Relay::new(7, set(), &shared);
        let error = b"\xff\x7a\x04#42S02Table 'pt1x0_alpha.tags' doesn't exist";
        let expected = b"\xff\x7a\x04#42S02Table 'planner_alpha.tags' doesn't exist";
        assert_eq!(relay.answered(&packet(1, error)), packet(1, expected));
        let row = packet(4, b"\x05pt1x0");
        assert_eq!(relay.answered(&row), row);
    }

    #[test]
    fn a_payload_of_several_packets_is_joined_and_split_again() {
        for length in [0, 1, FULL - 1, FULL, FULL + 1, 2 * FULL] {
            let payload = vec![7; length];
            let bytes = packet(255, &payload);
            assert_eq!(bytes.len(), length + 4 * (length / FULL + 1), "{length}");
            let mut packets = Packets(bytes[..bytes.len() - 1].to_vec());
            assert_eq!(packets.next(), None, "{length}: one byte is missing");
            packets.0.push(*bytes.last().expect("a header"));
            assert!(packets.next() == Some((255, payload)), "{length}");
            assert!(packets.0.is_empty(), "{length}");
        }
        // A name moves the end of the statement over that of the packet.
        let shared = Shared::default();
        let mut relay = Relay::new(7, SetName::of("pt400000xffff").expect("a set"), &shared);
        relay.sent(&greeting("u"));
        let filler = "x".repeat(FULL - 20);
        let sql = |name: &str| format!("\x03SELECT '{filler}', {name}.a");
        let sent = relay.sent(&packet(0, sql("planner").as_bytes()));
        let expected = packet(0, sql("pt400000xffff").as_bytes());
        assert!(sent.is_some_and(|sent| sent == expected));
    }

    #[test]
    fn the_value_of_a_status_row_is_read() {
        assert_eq!(value_of(b"\x07Threads\x0212"), Some(12));
        for bad in [
            &b""[..],
            b"\x09Threads",
            b"\x07Threads\x05ab",
            b"\x01a\x02ab",
        ] {
            assert_eq!(value_of(bad), None);
        }
    }
}
