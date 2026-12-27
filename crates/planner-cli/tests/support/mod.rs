//! Shared support of the CLI integration tests (testing.md T3, T8, End-to-end CLI tests).
//!
//! * [`Sandbox`]: runs the built `planner` binary with an isolated configuration directory and
//!   none of the caller's `PLANNER_*` variables, and checks the stream contract of every run
//!   ([`Outcome::success`], [`Outcome::failure`]: one JSON value on exactly one stream).
//! * [`FakeServer`]: a loopback HTTP server that answers canned responses, for the exit codes
//!   and streams of statuses a real server is not asked to produce. Needs no database, so it
//!   runs on every platform.
//! * `server` (Linux and macOS, T8): the real `planner-server` binary over a `planner-testkit`
//!   database set.
//!
//! Isolation of the configuration directory (`ProjectDirs::config_dir`, cli.md C9): Linux
//! `XDG_CONFIG_HOME`; macOS `HOME` (`$HOME/Library/Application Support/planner`). On Windows
//! the directory is the known folder `FOLDERID_RoamingAppData`, read from the user's registry
//! profile and not from `%APPDATA%`, so no environment variable moves it: there the sandbox
//! uses the real directory, only under CI (`CI` set, as on GitHub-hosted runners), one test
//! at a time, with any existing `config.toml` moved aside and restored.

#![allow(dead_code, reason = "each test binary uses a part of the support")]

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod loopback;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod server;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod tls;

use std::ffi::OsString;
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
    /// Extra environment of every command ([`Sandbox::trusting`]).
    env: Vec<(&'static str, OsString)>,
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
                env: Vec::new(),
                _real: real,
            })
        }
        #[cfg(target_os = "macos")]
        {
            let config = scratch
                .path()
                .join("home/Library/Application Support/planner/config.toml");
            Some(Self {
                scratch,
                config,
                env: Vec::new(),
            })
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let config = scratch.path().join("xdg/planner/config.toml");
            Some(Self {
                scratch,
                config,
                env: Vec::new(),
            })
        }
    }

    /// This sandbox with `ca` (a PEM bundle) as the CLI's whole trust store: `SSL_CERT_FILE`
    /// set and `SSL_CERT_DIR` removed. On Linux the TLS stack of the CLI (reqwest with
    /// rustls-platform-verifier, which reads the system roots through `rustls-native-certs`)
    /// then loads its roots from that file only, as for any user of a private CA.
    #[must_use]
    pub fn trusting(mut self, ca: &Path) -> Self {
        self.env.push(("SSL_CERT_FILE", ca.as_os_str().to_owned()));
        self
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

    /// The `planner` command as a `std::process::Command`, with the isolated environment, no
    /// `PLANNER_*` variable, the system trust store unless [`Sandbox::trusting`] replaced it,
    /// and no browser: `DISPLAY` and `WAYLAND_DISPLAY` removed, so no
    /// login opens one (cli.md, Browser opening). [`Sandbox::with_browser`] adds the fake one.
    #[must_use]
    pub fn std_command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_planner"));
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("PLANNER_") {
                command.env_remove(&name);
            }
        }
        for name in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
        ] {
            command.env_remove(name);
        }
        for (name, value) in &self.env {
            command.env(name, value);
        }
        #[cfg(not(windows))]
        {
            let home = self.scratch.path().join("home");
            std::fs::create_dir_all(&home).expect("create the sandbox home");
            command.env("HOME", &home);
            command.env("XDG_CONFIG_HOME", self.scratch.path().join("xdg"));
        }
        command
    }

    /// The `planner` command with the isolated environment ([`Sandbox::std_command`]).
    #[must_use]
    pub fn command(&self) -> Command {
        let mut command = Command::from_std(self.std_command());
        command.timeout(Duration::from_secs(60));
        command
    }

    /// Makes `command` see a usable browser (cli.md, Browser opening; testing.md, Loopback):
    /// `DISPLAY` set, no `SSH_CONNECTION` or `SSH_TTY`, and `PATH` starting with a directory
    /// whose `xdg-open` writes its argument to [`Sandbox::opened_url`] and exits 0.
    /// The CLI opens no browser on macOS (cli.md, Browser opening: future scope), so there the
    /// script is never run and [`LoginRun::browser_url`] supplies the URL.
    #[cfg(unix)]
    pub fn with_browser(&self, command: &mut std::process::Command) {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.scratch.path().join("browser-bin");
        std::fs::create_dir_all(&bin).expect("create the fake browser directory");
        let opener = bin.join("xdg-open");
        let target = self.scratch.path().join("opened-url");
        std::fs::write(
            &opener,
            format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", target.display()),
        )
        .expect("write the fake xdg-open");
        std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755))
            .expect("chmod the fake xdg-open");
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![bin];
        paths.extend(std::env::split_paths(&path));
        command
            .env("PATH", std::env::join_paths(paths).expect("PATH"))
            .env("DISPLAY", ":99")
            .env_remove("SSH_CONNECTION")
            .env_remove("SSH_TTY");
    }

    /// The URL the fake `xdg-open` of [`Sandbox::with_browser`] received last, if any.
    #[must_use]
    pub fn opened_url(&self) -> Option<String> {
        std::fs::read_to_string(self.scratch.path().join("opened-url")).ok()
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
        Outcome::of(args, &output)
    }

    /// The `DEVICE-ID` of this sandbox (`planner device-id show`).
    pub fn device_id(&self) -> String {
        let value = self.run(&["device-id", "show"]).success();
        value["device_id"]
            .as_str()
            .expect("device_id string")
            .to_owned()
    }

    /// Saves `url` with `config set-server`, then stores a `login` token as `planner auth
    /// login` would (cli.md, Contents): `access`, valid until `access_expires`, and `refresh`,
    /// valid until `refresh_expires` (RFC 3339 UTC). The keys are appended to the file the
    /// CLI wrote, which holds no table yet, so its owner-only mode is kept.
    pub fn store_login(
        &self,
        url: &str,
        access: &str,
        access_expires: &str,
        refresh: &str,
        refresh_expires: &str,
    ) {
        self.run(&["config", "set-server", url]).success();
        self.set_login(access, access_expires, refresh, refresh_expires);
    }

    /// Replaces the stored `login` token keys of the configuration file (the rest is kept).
    pub fn set_login(
        &self,
        access: &str,
        access_expires: &str,
        refresh: &str,
        refresh_expires: &str,
    ) {
        let text = std::fs::read_to_string(&self.config).expect("read the configuration");
        let mut kept: Vec<&str> = text
            .lines()
            .filter(|line| {
                ![
                    "access_token",
                    "access_expires",
                    "refresh_token",
                    "refresh_expires",
                ]
                .iter()
                .any(|key| line.starts_with(&format!("{key} =")))
            })
            .collect();
        // Plain keys go before the first table (`[pending_login]`).
        let at = kept
            .iter()
            .position(|line| line.starts_with('['))
            .unwrap_or(kept.len());
        let keys = [
            format!("access_token = \"{access}\""),
            format!("access_expires = \"{access_expires}\""),
            format!("refresh_token = \"{refresh}\""),
            format!("refresh_expires = \"{refresh_expires}\""),
        ];
        for (offset, key) in keys.iter().enumerate() {
            kept.insert(at + offset, key);
        }
        let mut out = kept.join("\n");
        out.push('\n');
        // Truncating rewrite in place: the file keeps its owner-only mode.
        std::fs::write(&self.config, out).expect("write the configuration");
    }

    /// The value of the top-level string key `key` of the configuration file, if any.
    #[must_use]
    pub fn config_value(&self, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(&self.config).ok()?;
        text.lines()
            .take_while(|line| !line.starts_with('['))
            .find_map(|line| line.strip_prefix(&format!("{key} = ")))
            .map(|value| value.trim_matches('"').to_owned())
    }
}

/// The environment that supplies a setup token (cli.md, Overrides; FR-AUTH-061).
#[must_use]
pub fn setup_env<'a>(token: &'a str, device_id: &'a str) -> [(&'static str, &'a str); 2] {
    [("PLANNER_TOKEN", token), ("PLANNER_DEVICE_ID", device_id)]
}

/// A valid expiry for stored credentials.
pub const FUTURE: &str = "2099-01-01T00:00:00Z";
/// An expiry already passed: the CLI refreshes before the next request (cli.md, Proactive
/// refresh).
pub const PAST: &str = "2000-01-01T00:00:00Z";

/// One run of the binary.
#[derive(Debug, Clone)]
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
    /// The outcome of a finished run of `planner <args>`.
    #[must_use]
    pub fn of(args: &[&str], output: &std::process::Output) -> Self {
        Self {
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            code: output.status.code().expect("planner exits with a code"),
            stdout: String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8"),
            stderr: String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8"),
        }
    }

    /// Asserts an authentication failure (exit 3) with problem `code` whose `detail` names
    /// `command` (`planner auth login` or `planner auth setup-token`; cli.md, Authentication
    /// hints); returns the problem.
    #[track_caller]
    pub fn auth_refused(&self, problem_code: &str, command: &str) -> Value {
        let problem = self.refused(3, problem_code);
        let detail = problem["detail"].as_str().expect("detail");
        assert!(
            detail.contains(&format!("run {command} ")),
            "the hint names {command}: {problem}"
        );
        problem
    }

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
        // FR-CLI-013, C16: `exit` always, equal to the process exit code.
        assert_eq!(
            problem["exit"], code,
            "the failure object states the exit code: {problem}"
        );
        problem
    }

    /// Asserts a failure caused by a WEB API response: `status` is that HTTP status and `exit`
    /// the exit code (cli.md, Failure object).
    #[track_caller]
    pub fn api_refused(&self, code: i32, status: u16, problem_code: &str) -> Value {
        let problem = self.refused(code, problem_code);
        assert_eq!(problem["status"], status, "{problem}");
        problem
    }

    /// Asserts a failure with exit `code` and problem `code` `problem_code`; returns it.
    #[track_caller]
    pub fn refused(&self, code: i32, problem_code: &str) -> Value {
        let problem = self.failure(code);
        assert_eq!(problem["code"], problem_code, "{self:#?}");
        problem
    }

    /// Asserts a local problem: exactly `{title, detail, code, exit}`, in this order, with no
    /// `status` (cli.md, Failure object; C16, FR-CLI-013).
    #[track_caller]
    pub fn local(&self, code: i32, problem_code: &str) -> Value {
        let problem = self.refused(code, problem_code);
        assert_eq!(
            member_names(&self.stderr),
            ["title", "detail", "code", "exit"],
            "a local failure has no status: {problem}"
        );
        assert!(problem["detail"].is_string(), "{problem}");
        problem
    }
}

/// The member names of the JSON object in `text`, in document order.
pub fn member_names(text: &str) -> Vec<String> {
    use serde::de::{Deserializer as _, IgnoredAny, MapAccess, Visitor};
    struct Names;
    impl<'de> Visitor<'de> for Names {
        type Value = Vec<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Vec<String>, A::Error> {
            let mut names = Vec::new();
            while let Some((name, IgnoredAny)) = map.next_entry::<String, IgnoredAny>()? {
                names.push(name);
            }
            Ok(names)
        }
    }
    serde_json::Deserializer::from_str(text.trim_end())
        .deserialize_map(Names)
        .unwrap_or_else(|e| panic!("not a JSON object ({e}): {text}"))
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

/// An access credential no server knows (`plnr_at_` + 43 base64url characters).
pub const UNKNOWN_ACCESS: &str = "plnr_at_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
/// A refresh credential no server knows.
pub const UNKNOWN_REFRESH: &str = "plnr_rt_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
/// A setup token no server knows.
pub const UNKNOWN_SETUP: &str = "plnr_st_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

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

/// A run of `planner auth login` or `planner auth setup-token` in progress: its first stderr
/// line, the `login_url` event (cli.md, Login), has been read.
pub struct LoginRun {
    child: std::process::Child,
    stderr: std::io::BufReader<std::process::ChildStderr>,
    args: Vec<String>,
    /// The `login_url` event.
    pub event: Value,
}

impl LoginRun {
    /// Starts `planner <args>` in `sandbox` with `env`, a usable fake browser when `browser`,
    /// and stdin piped (kept open until [`LoginRun::finish`] or [`LoginRun::close_stdin`]) when
    /// `stdin` is true, else the null device; reads the `login_url` event.
    #[cfg(unix)]
    pub fn start(
        sandbox: &Sandbox,
        args: &[&str],
        env: &[(&str, &str)],
        browser: bool,
        stdin: bool,
    ) -> Self {
        use std::io::BufRead as _;
        use std::process::Stdio;
        let mut command = sandbox.std_command();
        if browser {
            sandbox.with_browser(&mut command);
        }
        command.args(args).envs(env.iter().copied());
        let mut child = command
            .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn planner");
        let mut stderr = std::io::BufReader::new(child.stderr.take().expect("stderr piped"));
        let mut line = String::new();
        stderr
            .read_line(&mut line)
            .expect("read the login_url line");
        let event = one_json(&line).unwrap_or_else(|e| panic!("login_url line of {args:?}: {e}"));
        assert_eq!(event["event"], "login_url", "{event}");
        assert!(event["url"].is_string(), "{event}");
        assert!(event["browser_opened"].is_boolean(), "{event}");
        Self {
            child,
            stderr,
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            event,
        }
    }

    /// The URL of this run's browser, started with `browser`: what the fake `xdg-open` received,
    /// `browser_opened` being `true`.
    #[cfg(target_os = "linux")]
    #[must_use]
    pub fn browser_url(&self, sandbox: &Sandbox) -> String {
        assert_eq!(self.event["browser_opened"], true, "{}", self.event);
        sandbox.opened_url().expect("the browser received the URL")
    }

    /// The URL a browser on this device would be opened on. The CLI opens none on macOS (cli.md,
    /// Browser opening: future scope), but its loopback listener runs as on Linux: the URL is
    /// built from the printed one and the port the process listens on ([`loopback`]).
    #[cfg(target_os = "macos")]
    #[must_use]
    pub fn browser_url(&self, sandbox: &Sandbox) -> String {
        assert_eq!(self.event["browser_opened"], false, "{}", self.event);
        assert_eq!(sandbox.opened_url(), None, "no opener is run on macOS");
        loopback::browser_url(self.child.id(), &self.printed_url())
    }

    /// The printed URL of the event (the pasted-code URL, cli.md, Login).
    #[must_use]
    pub fn printed_url(&self) -> String {
        self.event["url"].as_str().expect("url").to_owned()
    }

    /// Writes `line` and a newline to the run's stdin.
    pub fn write_line(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().expect("stdin piped");
        writeln!(stdin, "{line}").expect("write stdin");
        stdin.flush().expect("flush stdin");
    }

    /// Closes the run's stdin (end of input).
    pub fn close_stdin(&mut self) {
        drop(self.child.stdin.take());
    }

    /// Waits for the run to end; returns its outcome, the `login_url` line excluded from
    /// stderr, so [`Outcome::success`] and [`Outcome::failure`] apply.
    pub fn finish(mut self) -> Outcome {
        self.close_stdin();
        let mut stdout = String::new();
        self.child
            .stdout
            .take()
            .expect("stdout piped")
            .read_to_string(&mut stdout)
            .expect("read stdout");
        let mut stderr = String::new();
        self.stderr
            .read_to_string(&mut stderr)
            .expect("read stderr");
        let status = self.child.wait().expect("wait for planner");
        Outcome {
            args: self.args,
            code: status.code().expect("planner exits with a code"),
            stdout,
            stderr,
        }
    }
}
