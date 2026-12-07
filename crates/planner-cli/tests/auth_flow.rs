//! `planner auth …` against a scripted fake server (no planner server, no database): the wire
//! format of the token endpoint, `/me` and `/me/token`, the stored credentials, refresh and
//! the authentication hints (cli.md, Login, Credential storage and refresh; rmp #203), and the
//! wire format of the commands added for the agent runs' findings F1–F8 (rmp #208).
//!
//! Linux only (FR-CLI-007): `XDG_CONFIG_HOME` isolates the configuration and a fake `xdg-open`
//! script records the browser URL.
#![cfg(target_os = "linux")]
#![allow(
    clippy::too_many_lines,
    reason = "each test is one end-to-end walk, read top to bottom"
)]

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ACCESS_1: &str = "plnr_at_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA1";
const ACCESS_2: &str = "plnr_at_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA2";
const REFRESH_1: &str = "plnr_rt_RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRR1";
const REFRESH_2: &str = "plnr_rt_RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRR2";
const SETUP: &str = "plnr_st_SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS";
const CODE: &str = "plnr_ac_CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";
const SETUP_DEVICE: &str = "EnvDeviceIdForSetupTkn01";

/// One request the fake server received.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: String,
}

impl Seen {
    fn form(&self) -> HashMap<String, String> {
        Url::parse(&format!("form:?{}", self.body))
            .expect("form")
            .query_pairs()
            .into_owned()
            .collect()
    }
}

/// A fake server that answers scripted responses in order and records the requests.
struct Fake {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<VecDeque<(u16, String)>>>,
}

impl Fake {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let script: Arc<Mutex<VecDeque<(u16, String)>>> = Arc::new(Mutex::new(VecDeque::new()));
        let (seen2, script2) = (seen.clone(), script.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let Some(request) = read_request(&stream) else {
                    continue;
                };
                seen2.lock().unwrap().push(request);
                let (status, body) = script2
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or((500, r#"{"code":"INTERNAL"}"#.to_owned()));
                respond(stream, status, &body);
            }
        });
        Self { port, seen, script }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn push(&self, status: u16, body: &Value) {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        self.script.lock().unwrap().push_back((status, body));
    }

    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

fn read_request(stream: &TcpStream) -> Option<Seen> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).ok()?;
    Some(Seen {
        method,
        target,
        headers,
        body: String::from_utf8(body).ok()?,
    })
}

fn respond(mut stream: TcpStream, status: u16, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// A scratch configuration home with a fake `xdg-open` that records its argument.
struct Sandbox {
    root: PathBuf,
    server: String,
}

impl Sandbox {
    fn new(server: String) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("planner-cli-authflow-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).expect("mkdir");
        let opener = root.join("bin").join("xdg-open");
        fs::write(
            &opener,
            format!(
                "#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n",
                root.join("opened").display()
            ),
        )
        .expect("write opener");
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).expect("chmod");
        Self { root, server }
    }

    fn config(&self) -> PathBuf {
        self.root.join("config").join("planner").join("config.toml")
    }

    fn command(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_planner"));
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.join("bin").display()),
            )
            .env("PLANNER_SERVER_URL", &self.server);
        for (k, v) in env {
            command.env(k, v);
        }
        command
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        self.command(args, env)
            .stdin(Stdio::null())
            .output()
            .expect("run planner")
    }

    fn config_text(&self) -> String {
        fs::read_to_string(self.config()).unwrap_or_default()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn json_line(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(bytes)))
}

fn query(url: &str) -> HashMap<String, String> {
    Url::parse(url)
        .expect("url")
        .query_pairs()
        .into_owned()
        .collect()
}

fn grant(access: &str, refresh: &str, access_expires: &str) -> Value {
    json!({
        "access_token": access, "token_type": "Bearer", "expires_in": 28800,
        "refresh_token": refresh, "token_kind": "login",
        "access_expiresdt": access_expires, "expiresdt": "2099-01-30T10:00:00Z",
        "device_id": "ignored",
    })
}

fn me_body(kind: &str) -> Value {
    json!({
        "user": {"id": 7, "name": "ana", "display": "Ana", "displayname": "Ana", "email": "ana@example.org"},
        "token": {"id": 3, "kind": kind, "deviceid": "x", "issueddt": "2026-12-04T10:00:00Z",
                  "refresheddt": "2026-12-04T10:00:00Z", "expiresdt": "2099-01-30T10:00:00Z",
                  "access_expiresdt": "2099-01-01T18:00:00Z"},
    })
}

/// Starts `auth login` (or `setup-token`) with piped stdio and returns the child, its
/// `login_url` event and the rest of stderr.
fn start_login(
    sandbox: &Sandbox,
    args: &[&str],
    env: &[(&str, &str)],
) -> (
    std::process::Child,
    Value,
    BufReader<std::process::ChildStderr>,
) {
    let mut child = sandbox
        .command(args, env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
    let mut line = String::new();
    stderr.read_line(&mut line).expect("login_url line");
    (child, json_line(line.as_bytes()), stderr)
}

fn finish(
    mut child: std::process::Child,
    mut stderr: BufReader<std::process::ChildStderr>,
) -> (i32, Value, String) {
    drop(child.stdin.take());
    let mut out = String::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut out)
        .expect("stdout");
    let mut err = String::new();
    stderr.read_to_string(&mut err).expect("stderr");
    let status = child.wait().expect("wait").code().expect("exit code");
    let out = if out.trim().is_empty() {
        Value::Null
    } else {
        json_line(out.as_bytes())
    };
    (status, out, err)
}

fn device_id(sandbox: &Sandbox) -> String {
    let text = sandbox.config_text();
    let line = text
        .lines()
        .find(|l| l.starts_with("device_id"))
        .expect("device_id");
    line.split('"').nth(1).expect("quoted").to_owned()
}

#[test]
fn paste_login_status_refresh_hint_and_logout() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());

    // auth status without a token needs no server.
    let out = sandbox.run(&["auth", "status"], &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let status = json_line(&out.stdout);
    assert_eq!(status["logged_in"], false);
    assert_eq!(status["server_url"], fake.url());
    assert!(fake.take().is_empty());
    let device = device_id(&sandbox);

    // auth login: the printed URL, then a pasted value on stdin.
    let (mut child, event, stderr) = start_login(&sandbox, &["auth", "login"], &[]);
    assert_eq!(event["event"], "login_url");
    assert_eq!(event["browser_opened"], false, "no DISPLAY");
    let url = event["url"].as_str().expect("url");
    assert!(
        url.starts_with(&format!("{}/oauth/authorize?", fake.url())),
        "{url}"
    );
    let q = query(url);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["client_id"], "planner");
    assert_eq!(q["redirect_uri"], format!("{}/oauth/code", fake.url()));
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["device_id"], device);
    assert_eq!(q["token_kind"], "login");
    assert_eq!(q["state"].len(), 43);
    let pending = sandbox.config_text();
    assert!(pending.contains("[pending_login]"), "{pending}");
    fake.push(200, &grant(ACCESS_1, REFRESH_1, "2099-01-01T18:00:00Z"));
    let stdin = child.stdin.as_mut().expect("stdin");
    writeln!(stdin).expect("an empty line is skipped");
    writeln!(stdin, "{CODE}#{}", q["state"]).expect("paste");
    let (code, result, err) = finish(child, stderr);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        result,
        json!({"logged_in": true, "kind": "login", "device_id": device,
               "access_expires": "2099-01-01T18:00:00Z", "refresh_expires": "2099-01-30T10:00:00Z"})
    );
    let seen = fake.take();
    assert_eq!(seen.len(), 1);
    let token = &seen[0];
    assert_eq!(
        (token.method.as_str(), token.target.as_str()),
        ("POST", "/api/v1/oauth/token")
    );
    assert_eq!(
        token.headers["content-type"],
        "application/x-www-form-urlencoded"
    );
    assert_eq!(token.headers["x-device-id"], device);
    assert!(!token.headers.contains_key("authorization"));
    let form = token.form();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["client_id"], "planner");
    assert_eq!(form["code"], CODE);
    assert_eq!(form["redirect_uri"], format!("{}/oauth/code", fake.url()));
    assert_eq!(form["token_kind"], "login");
    assert!(!form.contains_key("replaced_refresh_token"));
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes())),
        q["code_challenge"],
        "the verifier matches the challenge"
    );
    assert_eq!(form.len(), 6);
    let text = sandbox.config_text();
    assert!(
        text.contains(&format!("access_token = \"{ACCESS_1}\"")),
        "{text}"
    );
    assert!(
        text.contains(&format!("refresh_token = \"{REFRESH_1}\"")),
        "{text}"
    );
    assert!(
        text.contains(&format!("completed_state = \"{}\"", q["state"])),
        "{text}"
    );
    assert!(!text.contains("pending_login"), "{text}");

    // auth status: GET /api/v1/me; a 401 TOKEN_EXPIRED is refreshed once and retried.
    fake.push(
        401,
        &json!({"title": "Unauthorized", "status": 401, "code": "TOKEN_EXPIRED", "detail": "x"}),
    );
    fake.push(200, &grant(ACCESS_2, REFRESH_2, "2099-01-01T19:00:00Z"));
    fake.push(200, &me_body("login"));
    let out = sandbox.run(&["auth", "status"], &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let status = json_line(&out.stdout);
    assert_eq!(status["logged_in"], true, "{status}");
    assert_eq!(status["kind"], "login");
    assert_eq!(status["user"]["email"], "ana@example.org");
    assert_eq!(status["refresh_expires"], "2099-01-30T10:00:00Z");
    let seen = fake.take();
    assert_eq!(seen.len(), 3);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("GET", "/api/v1/me")
    );
    assert_eq!(
        seen[0].headers["authorization"],
        format!("Bearer {ACCESS_1}")
    );
    assert_eq!(seen[0].headers["x-device-id"], device);
    let refresh = seen[1].form();
    assert_eq!(seen[1].target, "/api/v1/oauth/token");
    assert_eq!(refresh["grant_type"], "refresh_token");
    assert_eq!(refresh["client_id"], "planner");
    assert_eq!(refresh["refresh_token"], REFRESH_1);
    assert_eq!(refresh.len(), 3);
    assert_eq!(seen[1].headers["x-device-id"], device);
    assert!(!seen[1].headers.contains_key("authorization"));
    assert_eq!(
        seen[2].headers["authorization"],
        format!("Bearer {ACCESS_2}")
    );
    assert!(sandbox.config_text().contains(REFRESH_2));

    // Any other 401: the detail names `planner auth login`, exit 3, no refresh.
    fake.push(401, &json!({"title": "Unauthorized", "status": 401, "code": "TOKEN_REVOKED", "detail": "server text", "request_id": "r1"}));
    let out = sandbox.run(&["project", "list"], &[]);
    assert_eq!(out.status.code(), Some(3));
    let problem = json_line(&out.stderr);
    assert_eq!(problem["code"], "TOKEN_REVOKED");
    assert_eq!(problem["request_id"], "r1");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("`planner auth login`"),
        "{problem}"
    );
    assert_eq!(fake.take().len(), 1);

    // auth logout: DELETE /api/v1/me/token, credentials removed, revoked true.
    fake.push(204, &Value::Null);
    let out = sandbox.run(&["auth", "logout"], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json_line(&out.stdout), json!({"revoked": true}));
    let seen = fake.take();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("DELETE", "/api/v1/me/token")
    );
    assert_eq!(
        seen[0].headers["authorization"],
        format!("Bearer {ACCESS_2}")
    );
    let text = sandbox.config_text();
    assert!(!text.contains("plnr_"), "{text}");

    // Logged out: logout again is revoked false, a command is TOKEN_MISSING.
    let out = sandbox.run(&["auth", "logout"], &[]);
    assert_eq!(json_line(&out.stdout), json!({"revoked": false}));
    let out = sandbox.run(&["project", "list"], &[]);
    assert_eq!(out.status.code(), Some(3));
    let problem = json_line(&out.stderr);
    assert_eq!(problem["code"], "TOKEN_MISSING");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("`planner auth login`")
    );
    assert!(fake.take().is_empty());
}

#[test]
fn refused_refresh_removes_the_credentials_and_status_reports_it() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    let out = sandbox.run(&["device-id", "show"], &[]);
    assert_eq!(out.status.code(), Some(0));
    // An expired access credential: the next command refreshes first.
    let text = sandbox.config_text();
    fs::write(
        sandbox.config(),
        format!(
            "{text}access_token = \"{ACCESS_1}\"\naccess_expires = \"2020-01-01T00:00:00Z\"\n\
             refresh_token = \"{REFRESH_1}\"\nrefresh_expires = \"2020-01-31T00:00:00Z\"\n"
        ),
    )
    .expect("write");
    let refused = json!({"error": "invalid_grant", "error_description": "expired",
                         "code": "REFRESH_EXPIRED", "requirement": "FR-AUTH-026", "request_id": "r2"});
    fake.push(400, &refused);
    let out = sandbox.run(&["project", "list"], &[]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let problem = json_line(&out.stderr);
    assert_eq!(problem["code"], "REFRESH_EXPIRED");
    assert_eq!(problem["status"], 400);
    assert_eq!(problem["title"], "Bad Request");
    assert_eq!(problem["requirement"], "FR-AUTH-026");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("`planner auth login`")
    );
    let seen = fake.take();
    assert_eq!(seen.len(), 1, "no request after the refused refresh");
    assert_eq!(seen[0].form()["refresh_token"], REFRESH_1);
    assert!(!sandbox.config_text().contains("plnr_"), "removed");

    // The same refusal under auth status: logged_in false with the reason, exit 0.
    let text = sandbox.config_text();
    fs::write(
        sandbox.config(),
        format!("{text}refresh_token = \"{REFRESH_1}\"\n"),
    )
    .expect("write");
    fake.push(400, &refused);
    let out = sandbox.run(&["auth", "status"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let status = json_line(&out.stdout);
    assert_eq!(status["logged_in"], false);
    assert_eq!(status["kind"], "login");
    assert_eq!(status["reason"], "REFRESH_EXPIRED");
    assert_eq!(status["run"], "planner auth login");
}

#[test]
fn setup_token_from_the_environment() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    let env = [
        ("PLANNER_TOKEN", SETUP),
        ("PLANNER_DEVICE_ID", SETUP_DEVICE),
    ];
    fake.push(
        401,
        &json!({"title": "Unauthorized", "status": 401, "code": "TOKEN_EXPIRED", "detail": "x"}),
    );
    let out = sandbox.run(&["project", "list"], &env);
    assert_eq!(out.status.code(), Some(3));
    let problem = json_line(&out.stderr);
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("`planner auth setup-token`"),
        "{problem}"
    );
    let seen = fake.take();
    assert_eq!(seen.len(), 1, "a setup token is never refreshed");
    assert_eq!(seen[0].headers["authorization"], format!("Bearer {SETUP}"));
    assert_eq!(seen[0].headers["x-device-id"], SETUP_DEVICE);

    fake.push(200, &me_body("setup-token"));
    let out = sandbox.run(&["auth", "status"], &env);
    let status = json_line(&out.stdout);
    assert_eq!(status["logged_in"], true);
    assert_eq!(status["kind"], "setup-token");
    assert_eq!(status["device_id"], SETUP_DEVICE);
    assert_eq!(status["refresh_expires"], Value::Null);
    fake.take();

    // Local refusals of the environment.
    let out = sandbox.run(&["project", "list"], &[("PLANNER_TOKEN", SETUP)]);
    assert_eq!(out.status.code(), Some(8));
    assert_eq!(json_line(&out.stderr)["code"], "DEVICE_ID_MISSING");
    let out = sandbox.run(
        &["project", "list"],
        &[("PLANNER_TOKEN", SETUP), ("PLANNER_DEVICE_ID", "short")],
    );
    assert_eq!(out.status.code(), Some(8));
    assert_eq!(json_line(&out.stderr)["code"], "DEVICE_ID_INVALID");
    let not_setup = [
        ("PLANNER_TOKEN", ACCESS_1),
        ("PLANNER_DEVICE_ID", SETUP_DEVICE),
    ];
    let out = sandbox.run(&["project", "list"], &not_setup);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(json_line(&out.stderr)["code"], "TOKEN_INVALID");
    let out = sandbox.run(&["auth", "status"], &not_setup);
    assert_eq!(out.status.code(), Some(0));
    let status = json_line(&out.stdout);
    assert_eq!(
        (status["reason"].as_str(), status["run"].as_str()),
        (Some("TOKEN_INVALID"), Some("planner auth setup-token"))
    );
    assert!(fake.take().is_empty());
}

#[test]
fn loopback_hand_back_with_a_browser() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    let (child, event, stderr) = start_login(&sandbox, &["auth", "login"], &[("DISPLAY", ":0")]);
    assert_eq!(event["browser_opened"], true, "{event}");
    let opened = fs::read_to_string(sandbox.root.join("opened")).expect("the opener ran");
    let q = query(&opened);
    let redirect = Url::parse(&q["redirect_uri"]).expect("redirect");
    assert_eq!(redirect.host_str(), Some("127.0.0.1"));
    assert_eq!(redirect.path(), "/callback");
    assert_eq!(
        q["state"],
        query(event["url"].as_str().unwrap())["state"],
        "one state"
    );
    // A stranger is turned away; the matching hand-back completes the login.
    let port = redirect.port().expect("port");
    let get = |target: &str| loopback_get(port, target);
    assert!(get("/callback?code=x&state=forged").starts_with("HTTP/1.1 400"));
    fake.push(200, &grant(ACCESS_1, REFRESH_1, "2099-01-01T18:00:00Z"));
    let response = get(&format!("/callback?code={CODE}&state={}", q["state"]));
    let device = device_id(&sandbox);
    assert!(response.starts_with("HTTP/1.1 302 Found\r\n"), "{response}");
    assert!(
        response.contains(&format!(
            "Location: {}/oauth/result?outcome=authorized&device_id={device}\r\n",
            fake.url()
        )),
        "{response}"
    );
    let (code, result, err) = finish(child, stderr);
    assert_eq!(code, 0, "{err}");
    assert_eq!(result["logged_in"], true);
    let form = fake.take()[0].form();
    assert_eq!(form["redirect_uri"], q["redirect_uri"]);
    assert!(!form.contains_key("replaced_refresh_token"));

    // A second login sends the held refresh credential as replaced_refresh_token (FR-AUTH-048).
    let (child, _event, stderr) = start_login(&sandbox, &["auth", "login"], &[("DISPLAY", ":0")]);
    let q = query(&fs::read_to_string(sandbox.root.join("opened")).expect("opened"));
    let port = Url::parse(&q["redirect_uri"])
        .expect("redirect")
        .port()
        .expect("port");
    fake.push(200, &grant(ACCESS_2, REFRESH_2, "2099-01-01T18:00:00Z"));
    let response = loopback_get(port, &format!("/callback?code={CODE}&state={}", q["state"]));
    assert!(response.contains("outcome=authorized"), "{response}");
    let (code, _result, err) = finish(child, stderr);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fake.take()[0].form()["replaced_refresh_token"], REFRESH_1);

    // A refused exchange: the browser is sent to outcome=failed, the problem is the token
    // endpoint's.
    let (child, _event, stderr) = start_login(&sandbox, &["auth", "login"], &[("DISPLAY", ":0")]);
    let q = query(&fs::read_to_string(sandbox.root.join("opened")).expect("opened"));
    let port = Url::parse(&q["redirect_uri"])
        .expect("redirect")
        .port()
        .expect("port");
    fake.push(400, &json!({"error": "invalid_grant", "error_description": "used", "code": "AUTH_CODE_INVALID"}));
    let response = loopback_get(port, &format!("/callback?code={CODE}&state={}", q["state"]));
    assert!(response.contains("outcome=failed"), "{response}");
    let (code, _out, err) = finish(child, stderr);
    assert_eq!(code, 3, "{err}");
    let problem = json_line(err.as_bytes());
    assert_eq!(problem["code"], "AUTH_CODE_INVALID");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("`planner auth login`")
    );
    fake.take();

    // The user refuses on the consent page.
    let (child, _event, stderr) = start_login(&sandbox, &["auth", "login"], &[("DISPLAY", ":0")]);
    let q = query(&fs::read_to_string(sandbox.root.join("opened")).expect("opened"));
    let port = Url::parse(&q["redirect_uri"])
        .expect("redirect")
        .port()
        .expect("port");
    let response = loopback_get(
        port,
        &format!("/callback?error=access_denied&state={}", q["state"]),
    );
    assert!(response.contains("outcome=refused"), "{response}");
    let (code, _out, err) = finish(child, stderr);
    assert_eq!(code, 3);
    assert_eq!(json_line(err.as_bytes())["code"], "LOGIN_REFUSED");
    assert!(fake.take().is_empty());
}

fn loopback_get(port: u16, target: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    response
}

#[test]
fn code_option_completes_the_first_invocation_and_errors() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    // --code without a pending login.
    let out = sandbox.run(&["auth", "login", "--code", "a#b"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(json_line(&out.stderr)["code"], "LOGIN_NOT_PENDING");

    let (child, event, stderr) = start_login(&sandbox, &["auth", "login"], &[]);
    let state = query(event["url"].as_str().unwrap())["state"].clone();
    for (value, code) in [
        ("no-hash".to_owned(), "LOGIN_CODE_MALFORMED"),
        (format!("{CODE}#other-state"), "LOGIN_STATE_MISMATCH"),
    ] {
        let out = sandbox.run(&["auth", "login", "--code", &value], &[]);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(json_line(&out.stderr)["code"], code);
    }
    fake.push(200, &grant(ACCESS_1, REFRESH_1, "2099-01-01T18:00:00Z"));
    let out = sandbox.run(
        &["auth", "login", "--code", &format!("{CODE}#{state}")],
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(json_line(&out.stdout)["logged_in"], true);
    // The first invocation notices within a second and succeeds too (FR-AUTH-067).
    let (code, result, err) = finish(child, stderr);
    assert_eq!(code, 0, "{err}");
    assert_eq!(result["logged_in"], true);
    assert_eq!(fake.take().len(), 1, "one exchange");

    // A pasted line with a malformed value ends the invocation; the pending login stays.
    let (mut child, _event, stderr) = start_login(&sandbox, &["auth", "login"], &[]);
    writeln!(child.stdin.as_mut().unwrap(), "garbage").expect("paste");
    let (code, _out, err) = finish(child, stderr);
    assert_eq!(code, 2);
    assert_eq!(json_line(err.as_bytes())["code"], "LOGIN_CODE_MALFORMED");
    assert!(sandbox.config_text().contains("[pending_login]"));

    // A new login supersedes a waiting one.
    let (first, _event, first_err) = start_login(&sandbox, &["auth", "login"], &[]);
    let (second, _event, second_err) = start_login(&sandbox, &["auth", "login"], &[]);
    let (code, _out, err) = finish(first, first_err);
    assert_eq!(code, 3, "{err}");
    assert_eq!(json_line(err.as_bytes())["code"], "LOGIN_SUPERSEDED");
    let (mut second, _second_err) = (second, second_err);
    let _ = second.kill();
    let _ = second.wait();
}

#[test]
fn setup_token_login_prints_the_token_once_and_stores_nothing() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    let (mut child, event, stderr) = start_login(&sandbox, &["auth", "setup-token"], &[]);
    let q = query(event["url"].as_str().unwrap());
    assert_eq!(q["token_kind"], "setup-token");
    let generated = q["device_id"].clone();
    assert_ne!(generated, device_id(&sandbox));
    fake.push(
        200,
        &json!({"access_token": SETUP, "token_type": "Bearer", "expires_in": 31_536_000,
                "token_kind": "setup-token", "access_expiresdt": "2027-12-04T10:00:00Z",
                "expiresdt": "2027-12-04T10:00:00Z", "device_id": generated}),
    );
    writeln!(child.stdin.as_mut().unwrap(), "{CODE}#{}", q["state"]).expect("paste");
    let (code, result, err) = finish(child, stderr);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        result,
        json!({"kind": "setup-token", "token": SETUP, "device_id": generated, "expires": "2027-12-04T10:00:00Z"})
    );
    let seen = fake.take();
    assert_eq!(seen[0].headers["x-device-id"], generated);
    assert_eq!(seen[0].form()["token_kind"], "setup-token");
    let text = sandbox.config_text();
    assert!(
        !text.contains("plnr_") && !text.contains(&generated) && !text.contains("pending"),
        "{text}"
    );
}

#[test]
fn closed_stdout_pipe_exits_quietly() {
    let sandbox = Sandbox::new("http://127.0.0.1:9".to_owned());
    for args in [
        &["--help"][..],
        &["schema"][..],
        &["auth", "login", "--help"][..],
    ] {
        // A pipe whose read end is closed before the CLI starts: every write fails with EPIPE.
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let out = sandbox
            .command(args, &[])
            .stdout(writer)
            .stderr(Stdio::piped())
            .output()
            .expect("run");
        assert!(
            out.stderr.is_empty(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.code(), Some(0), "{args:?}");
    }
}

/// rmp #208: the requests of the F1–F8 commands on the wire, and their outputs passed through
/// unchanged: the moved Work Item on stdout, a bulk refusal with its `failures` and an ambiguous
/// move with its `columns` on stderr (cli.md, Output; web-api.md W10–W13).
#[test]
fn f1_f8_commands_on_the_wire() {
    let fake = Fake::start();
    let sandbox = Sandbox::new(fake.url());
    let env = [
        ("PLANNER_TOKEN", SETUP),
        ("PLANNER_DEVICE_ID", SETUP_DEVICE),
    ];

    let page = json!({"items": [], "next": null});
    fake.push(200, &page);
    let out = sandbox.run(
        &[
            "wi",
            "list",
            "--project",
            "p1",
            "--kind",
            "task",
            "--kind",
            "defect",
            "--title",
            "login form",
            "--state",
            "closed",
        ],
        &env,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json_line(&out.stdout), page);
    let seen = fake.take();
    assert_eq!(seen[0].method, "GET");
    assert_eq!(
        seen[0].target,
        "/api/v1/projects/p1/workitems?kind=task&kind=defect&title=login+form&state=closed\
         &limit=50&order=asc"
    );

    let done = json!({"changed": [5], "unchanged": [4]});
    fake.push(200, &done);
    let out = sandbox.run(
        &[
            "sprint",
            "assign",
            "--project",
            "p1",
            "2",
            "--wi",
            "4",
            "--wi",
            "5",
        ],
        &env,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json_line(&out.stdout), done);
    let seen = fake.take();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("POST", "/api/v1/projects/p1/sprints/2/assign")
    );
    assert_eq!(seen[0].headers["content-type"], "application/json");
    assert_eq!(
        serde_json::from_str::<Value>(&seen[0].body).unwrap(),
        json!({"wiids": [4, 5]})
    );

    let refused = json!({
        "title": "Conflict", "status": 409, "detail": "x", "code": "REL_BULK_REFUSED",
        "requirement": "FR-REL-024",
        "failures": [{"wiid": 9, "code": "REL_NOT_ASSIGNED", "requirement": "FR-REL-023"}],
    });
    fake.push(409, &refused);
    let out = sandbox.run(
        &["release", "unassign", "--project", "p1", "3", "--wi", "9"],
        &env,
    );
    assert_eq!(out.status.code(), Some(6));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert_eq!(json_line(&out.stderr), refused);
    let seen = fake.take();
    assert_eq!(seen[0].target, "/api/v1/projects/p1/releases/3/unassign");
    assert_eq!(
        serde_json::from_str::<Value>(&seen[0].body).unwrap(),
        json!({"wiids": [9]})
    );

    let moved = json!({"id": 9, "kind": "task", "closeddt": "2026-12-07T10:11:12.345Z",
                       "tags": [], "blocked_by": [], "blocks": []});
    fake.push(200, &moved);
    let out = sandbox.run(
        &[
            "board",
            "move",
            "--project",
            "p1",
            "1",
            "--wi",
            "9",
            "--to",
            "3",
        ],
        &env,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json_line(&out.stdout), moved);
    let seen = fake.take();
    assert_eq!(seen[0].target, "/api/v1/projects/p1/boards/1/moves");
    assert_eq!(
        serde_json::from_str::<Value>(&seen[0].body).unwrap(),
        json!({"wiid": 9, "to": 3})
    );

    let ambiguous = json!({
        "title": "Conflict", "status": 409, "detail": "x", "code": "KBN_SOURCE_AMBIGUOUS",
        "requirement": "FR-KBN-030",
        "columns": [{"id": 2, "kind": "tag", "tag": {"id": 7, "name": "doing", "value": null,
                     "color": null, "desc": null}}],
    });
    fake.push(409, &ambiguous);
    let out = sandbox.run(
        &[
            "board",
            "move",
            "--project",
            "p1",
            "1",
            "--wi",
            "9",
            "--to",
            "3",
        ],
        &env,
    );
    assert_eq!(out.status.code(), Some(6));
    assert_eq!(json_line(&out.stderr), ambiguous);
    assert_eq!(fake.take().len(), 1);
}
