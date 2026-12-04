//! Shared support of the CLI integration tests (testing.md T3, T8, End-to-end CLI tests).
//!
//! * [`Sandbox`]: runs the built `planner` binary with an isolated configuration directory and
//!   none of the caller's `PLANNER_*` variables, and checks the stream contract of every run
//!   ([`Outcome::success`], [`Outcome::failure`]: one JSON value on exactly one stream).
//! * [`FakeServer`]: a loopback HTTP server that answers canned responses, for the exit codes
//!   and streams of statuses a real server is not asked to produce. Needs no database, so it
//!   runs on every platform.
//! * `server` (Linux only, T8): the real `planner-server` binary over a `planner-testkit`
//!   database set.
//!
//! Isolation of the configuration directory (`ProjectDirs::config_dir`, cli.md C9): Linux
//! `XDG_CONFIG_HOME`; macOS `HOME` (`$HOME/Library/Application Support/planner`). On Windows
//! the directory is the known folder `FOLDERID_RoamingAppData`, read from the user's registry
//! profile and not from `%APPDATA%`, so no environment variable moves it: there the sandbox
//! uses the real directory, only under CI (`CI` set, as on GitHub-hosted runners), one test
//! at a time, with any existing `config.toml` moved aside and restored.

#![allow(dead_code, reason = "each test binary uses a part of the support")]

#[cfg(target_os = "linux")]
pub mod server;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use assert_cmd::Command;
use serde_json::Value;

/// A scratch directory under the system temporary directory, removed on drop.
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    /// A new empty directory, unique per process and per call.
    #[must_use]
    pub fn new(tag: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Unique per process and per call: a relaxed counter is enough.
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("planner-cli-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create a scratch directory");
        Self(path)
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Best effort: make every entry writable again (a test may have removed permissions).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for entry in walk(&self.0) {
                let _ = std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o700));
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![dir.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
    }
    out
}

/// The `planner` binary with an isolated configuration (module documentation).
pub struct Sandbox {
    scratch: Scratch,
    config: PathBuf,
    #[cfg(windows)]
    _real: windows_real::RealConfig,
}

impl Sandbox {
    /// A sandbox with an empty configuration, or `None` where isolation is not possible
    /// (Windows outside CI): the caller then skips the test.
    #[must_use]
    #[allow(
        clippy::unnecessary_wraps,
        reason = "`None` on Windows outside CI; always `Some` elsewhere"
    )]
    pub fn new() -> Option<Self> {
        let scratch = Scratch::new("sandbox");
        #[cfg(windows)]
        {
            let real = windows_real::RealConfig::acquire()?;
            let config = real.path().to_path_buf();
            Some(Self {
                scratch,
                config,
                _real: real,
            })
        }
        #[cfg(target_os = "macos")]
        {
            let config = scratch
                .path()
                .join("home/Library/Application Support/planner/config.toml");
            Some(Self { scratch, config })
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let config = scratch.path().join("xdg/planner/config.toml");
            Some(Self { scratch, config })
        }
    }

    /// The path of `config.toml` the CLI uses in this sandbox.
    #[must_use]
    pub fn config_path(&self) -> &Path {
        &self.config
    }

    /// A scratch directory of this sandbox for other files (photo output, text files).
    #[must_use]
    pub fn scratch(&self) -> &Path {
        self.scratch.path()
    }

    /// The `planner` command with the isolated environment and no `PLANNER_*` variable.
    #[must_use]
    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_planner"));
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("PLANNER_") {
                command.env_remove(&name);
            }
        }
        #[cfg(not(windows))]
        {
            let home = self.scratch.path().join("home");
            std::fs::create_dir_all(&home).expect("create the sandbox home");
            command.env("HOME", &home);
            command.env("XDG_CONFIG_HOME", self.scratch.path().join("xdg"));
        }
        command.timeout(Duration::from_secs(60));
        command
    }

    /// Runs `planner <args>`.
    pub fn run(&self, args: &[&str]) -> Outcome {
        self.run_with(args, &[], None)
    }

    /// Runs `planner <args>` with extra environment variables and optional stdin.
    pub fn run_with(&self, args: &[&str], env: &[(&str, &str)], stdin: Option<&str>) -> Outcome {
        let mut command = self.command();
        command.args(args);
        for (name, value) in env {
            command.env(name, value);
        }
        command.write_stdin(stdin.unwrap_or("").as_bytes().to_vec());
        let output = command.output().expect("run planner");
        Outcome {
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            code: output.status.code().expect("planner exits with a code"),
            stdout: String::from_utf8(output.stdout).expect("stdout is UTF-8"),
            stderr: String::from_utf8(output.stderr).expect("stderr is UTF-8"),
        }
    }

    /// The `DEVICE-ID` of this sandbox (`planner device-id show`).
    pub fn device_id(&self) -> String {
        let value = self.run(&["device-id", "show"]).success();
        value["device_id"]
            .as_str()
            .expect("device_id string")
            .to_owned()
    }

    /// Saves `url` and `token` with `config set-server` and `config set-token`.
    pub fn configure(&self, url: &str, token: &str) {
        self.run(&["config", "set-server", url]).success();
        let out = self.run_with(&["config", "set-token"], &[], Some(token));
        assert_eq!(out.success(), serde_json::json!({}));
    }
}

/// One run of the binary.
#[derive(Debug)]
pub struct Outcome {
    /// The arguments, for messages.
    pub args: Vec<String>,
    /// The exit code.
    pub code: i32,
    /// stdout.
    pub stdout: String,
    /// stderr.
    pub stderr: String,
}

impl Outcome {
    /// Asserts exit 0, nothing on stderr and exactly one JSON value on stdout; returns it.
    #[track_caller]
    pub fn success(&self) -> Value {
        assert_eq!(self.code, 0, "planner {:?} failed: {self:#?}", self.args);
        assert!(self.stderr.is_empty(), "stderr on success: {self:#?}");
        one_json(&self.stdout).unwrap_or_else(|e| panic!("stdout of {:?}: {e}", self.args))
    }

    /// Asserts exit `code`, nothing on stdout and exactly one JSON object on stderr; returns
    /// the problem object.
    #[track_caller]
    pub fn failure(&self, code: i32) -> Value {
        assert_eq!(self.code, code, "planner {:?}: {self:#?}", self.args);
        assert!(self.stdout.is_empty(), "stdout on failure: {self:#?}");
        let problem =
            one_json(&self.stderr).unwrap_or_else(|e| panic!("stderr of {:?}: {e}", self.args));
        assert!(problem.is_object(), "problem is not an object: {problem}");
        assert!(
            problem["code"].is_string(),
            "problem without code: {problem}"
        );
        assert!(
            problem["title"].is_string(),
            "problem without title: {problem}"
        );
        assert!(
            problem["status"].is_u64(),
            "problem without status: {problem}"
        );
        problem
    }

    /// Asserts a failure with exit `code` and problem `code` `problem_code`; returns it.
    #[track_caller]
    pub fn refused(&self, code: i32, problem_code: &str) -> Value {
        let problem = self.failure(code);
        assert_eq!(problem["code"], problem_code, "{self:#?}");
        problem
    }

    /// Asserts a local problem: `status` equals the exit code (cli.md, Output).
    #[track_caller]
    pub fn local(&self, code: i32, problem_code: &str) -> Value {
        let problem = self.refused(code, problem_code);
        assert_eq!(
            problem["status"], code,
            "local status is the exit code: {problem}"
        );
        assert!(problem["detail"].is_string(), "{problem}");
        problem
    }
}

/// `text` as exactly one JSON value followed by one newline.
pub fn one_json(text: &str) -> Result<Value, String> {
    let body = text
        .strip_suffix('\n')
        .ok_or_else(|| format!("not newline-terminated: {text:?}"))?;
    if body.contains('\n') {
        return Err(format!("more than one line: {text:?}"));
    }
    let mut values = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    let first = values
        .next()
        .ok_or_else(|| format!("no JSON value: {text:?}"))?
        .map_err(|e| format!("not JSON ({e}): {text:?}"))?;
    if values.next().is_some() {
        return Err(format!("more than one JSON value: {text:?}"));
    }
    Ok(first)
}

/// A canned HTTP response of the [`FakeServer`].
#[derive(Debug, Clone)]
pub struct Canned {
    /// Status line code and reason, e.g. `404 Not Found`.
    pub status: &'static str,
    /// Extra header lines, without CRLF.
    pub headers: Vec<String>,
    /// The body.
    pub body: Vec<u8>,
}

impl Canned {
    /// A response with a `Content-Type` and a body.
    #[must_use]
    pub fn new(status: &'static str, content_type: &str, body: &str) -> Self {
        Self {
            status,
            headers: vec![format!("Content-Type: {content_type}")],
            body: body.as_bytes().to_vec(),
        }
    }

    /// A problem details response (`application/problem+json`).
    #[must_use]
    pub fn problem(status: &'static str, code: &str) -> Self {
        let number: u16 = status[..3].parse().expect("status code");
        let body = serde_json::json!({
            "type": "about:blank",
            "title": "Canned problem",
            "status": number,
            "detail": "a canned problem of the fake server",
            "code": code,
        });
        Self::new(status, "application/problem+json", &body.to_string())
    }
}

/// A request received by the [`FakeServer`]: request line and headers, lower-cased names.
#[derive(Debug, Clone)]
pub struct Received {
    /// `GET /api/v1/… HTTP/1.1`.
    pub request_line: String,
    /// Header (lower-cased name, value) pairs.
    pub headers: Vec<(String, String)>,
}

impl Received {
    /// The value of header `name` (lower case).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A loopback HTTP/1.1 server answering every request with one canned response
/// (`Connection: close`), recording what it received.
pub struct FakeServer {
    addr: SocketAddr,
    received: Arc<Mutex<Vec<Received>>>,
    _thread: JoinHandle<()>,
}

impl FakeServer {
    /// Starts the server on `127.0.0.1:0`.
    #[must_use]
    pub fn start(response: Canned) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local address");
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&received);
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                if let Some(request) = serve(stream, &response) {
                    log.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(request);
                }
            }
        });
        Self {
            addr,
            received,
            _thread: thread,
        }
    }

    /// `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The requests received so far.
    #[must_use]
    pub fn received(&self) -> Vec<Received> {
        self.received
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

fn serve(mut stream: TcpStream, response: &Canned) -> Option<Received> {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).ok()?;
    let mut out = format!("HTTP/1.1 {}\r\nConnection: close\r\n", response.status);
    for header in &response.headers {
        out.push_str(header);
        out.push_str("\r\n");
    }
    let _ = write!(out, "Content-Length: {}\r\n\r\n", response.body.len());
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&response.body);
    let _ = stream.write_all(&bytes);
    let _ = stream.flush();
    Some(Received {
        request_line,
        headers,
    })
}

/// A loopback URL on which nothing listens (a port bound then released).
#[must_use]
pub fn closed_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("local address").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

/// A token-shaped value that no server knows.
pub const UNKNOWN_TOKEN: &str = "plnr_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

#[cfg(windows)]
mod windows_real {
    //! The real configuration file, one test at a time, under CI only.

    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard};

    static LOCK: Mutex<()> = Mutex::new(());

    /// Exclusive use of the real `config.toml`; restores the previous file on drop.
    pub struct RealConfig {
        path: PathBuf,
        backup: Option<Vec<u8>>,
        _guard: MutexGuard<'static, ()>,
    }

    impl RealConfig {
        /// `None` outside CI: the real configuration of a developer is never touched.
        pub fn acquire() -> Option<Self> {
            std::env::var_os("CI")?;
            let guard = LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // `%APPDATA%` mirrors FOLDERID_RoamingAppData on a default profile.
            let roaming = PathBuf::from(std::env::var_os("APPDATA")?);
            let dir = roaming.join("planner").join("config");
            let path = dir.join("config.toml");
            let backup = std::fs::read(&path).ok();
            let _ = std::fs::remove_dir_all(&dir);
            Some(Self {
                path,
                backup,
                _guard: guard,
            })
        }

        pub fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for RealConfig {
        fn drop(&mut self) {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::remove_dir_all(dir);
                if let Some(bytes) = &self.backup {
                    let _ = std::fs::create_dir_all(dir);
                    let _ = std::fs::write(&self.path, bytes);
                }
            }
        }
    }
}
