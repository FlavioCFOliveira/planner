//! The CLI login, refresh, revocation and user-wide access against the real server (rmp #204;
//! testing.md T3, End-to-end CLI tests, Logging in; cli.md, Login, Credential storage and
//! refresh; cli-authentication.md).
//!
//! Logins are real: `planner auth login` (or `auth setup-token`) runs with a fake `xdg-open`,
//! the test plays the browser with a WEBSITE session row of `planner-testkit` (consent `GET`,
//! then the form `POST`ed with the CSRF token and `Origin`) and follows the hand-back page to
//! the CLI's loopback listener (testing.md, Loopback). Pasted-code logins take the printed URL
//! of the `login_url` line, play the consent the same way and hand the code page's
//! `<code>#<state>` to the CLI on its standard input or through `auth login --code`. The server
//! sits behind the harness's https front, so the pasted-code redirect URI matches
//! `PLANNER_PUBLIC_URL`. Where only access matters, fixture tokens are written into the
//! isolated configuration instead.
//!
//! Linux and macOS (T8): the whole file sits in the module `e2e`, skipped by the filter
//! `--skip e2e::`.

mod support;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod e2e {
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use crate::support::server::{PROJECT, TestServer, code_page_value};
    use crate::support::{FUTURE, LoginRun, Outcome, PAST, Sandbox, setup_env};
    use planner_testkit::fixtures::SessionFixture;

    fn is_device_id(text: &str) -> bool {
        text.len() == 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
    }

    /// The stored `access_token`, `refresh_token` and `refresh_expires` of `sandbox`.
    fn stored(sandbox: &Sandbox) -> (String, String, String) {
        let value = |key: &str| {
            sandbox
                .config_value(key)
                .unwrap_or_else(|| panic!("{key} is stored"))
        };
        (
            value("access_token"),
            value("refresh_token"),
            value("refresh_expires"),
        )
    }

    /// A sandbox whose server URL is `server`'s.
    fn sandbox_of(server: &TestServer) -> Sandbox {
        let sandbox = server.sandbox();
        sandbox
            .run(&["config", "set-server", &server.url()])
            .success();
        sandbox
    }

    /// FR-AUTH-030, FR-AUTH-033, FR-AUTH-054, FR-AUTH-057, FR-AUTH-064: a loopback login, then
    /// `auth status`. FR-AUTH-038, FR-AUTH-039, FR-AUTH-049: a refresh after a 401
    /// `TOKEN_EXPIRED` (the row backdated, T10) and before expiry, each rotating both stored
    /// credentials. C12: four CLI processes refreshing at once keep the token active.
    /// FR-AUTH-053, FR-AUTH-063: a replaced refresh credential presented again revokes the
    /// token and removes the stored credentials, exit 3 with the `planner auth login` hint.
    /// FR-AUTH-026: a refresh credential unused for 30 days is refused, `auth status` reports
    /// why. FR-AUTH-042, FR-AUTH-044: `auth logout` revokes the token, which leaves the WEBSITE
    /// list. FR-AUTH-004, FR-AUTH-069: a WEBSITE revocation refuses the next call. FR-AUTH-071:
    /// a login code presented again revokes its token. FR-AUTH-035: a refused consent creates
    /// no token. FR-AUTH-055 (`LOGIN_SUPERSEDED`): a second `auth login` replaces the pending
    /// login of a first one, which ends.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one server for the whole login walk")]
    fn login_status_refresh_revocation_and_logout() {
        let mut server = TestServer::start();
        let ana = server.insert_user("ana", false);
        let session = server.session(ana);
        let sandbox = sandbox_of(&server);
        let device = sandbox.device_id();

        // Login (loopback) and status.
        let (result, _) = server.login(&sandbox, &session);
        assert_eq!(result["logged_in"], true, "{result}");
        assert_eq!(result["kind"], "login");
        assert_eq!(result["device_id"], device.as_str());
        assert!(result["access_expires"].is_string() && result["refresh_expires"].is_string());
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(status["logged_in"], true, "{status}");
        assert_eq!(status["kind"], "login");
        assert_eq!(status["device_id"], device.as_str());
        assert_eq!(status["user"]["id"], ana);
        assert_eq!(status["user"]["email"], "ana@example.test");
        assert_eq!(status["access_expires"], result["access_expires"]);
        assert_eq!(status["refresh_expires"], result["refresh_expires"]);
        let id = server.active_login(ana, &device);

        // Refresh after a 401 TOKEN_EXPIRED: the access credential issued 9 h ago.
        let (a0, r0, rexp) = stored(&sandbox);
        server.backdate_token(id, -9 * 3_600, -3_600, 29 * 86_400);
        sandbox.run(&["project", "list"]).success();
        let (a1, r1, _) = stored(&sandbox);
        assert!(a1 != a0 && r1 != r0, "both credentials rotated");
        let row = server.token_row(id);
        assert!(!row.revoked);
        assert!(
            row.refreshed_offset_secs > -60,
            "refresheddt moved: {row:?}"
        );
        assert!(
            row.access_expires_offset_secs > 7 * 3_600,
            "8 h again: {row:?}"
        );

        // Refresh before expiry: the stored access expiry has passed, the server's has not.
        sandbox.set_login(&a1, PAST, &r1, &rexp);
        sandbox.run(&["project", "list"]).success();
        let (a2, r2, rexp) = stored(&sandbox);
        assert!(a2 != a1 && r2 != r1, "refreshed before sending");
        assert_ne!(
            sandbox.config_value("access_expires").as_deref(),
            Some(PAST)
        );

        // Four processes refresh at once under config.lock: one refresh, no reuse.
        sandbox.set_login(&a2, PAST, &r2, &rexp);
        let children: Vec<_> = (0..4)
            .map(|_| {
                let mut command = sandbox.std_command();
                command
                    .args(["project", "list"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("spawn planner")
            })
            .collect();
        for child in children {
            let output = child.wait_with_output().expect("wait for planner");
            Outcome::of(&["project", "list"], &output).success();
        }
        assert!(
            !server.token_row(id).revoked,
            "C12: no refresh credential reused"
        );
        let (a3, r3, rexp) = stored(&sandbox);
        assert!(a3 != a2 && r3 != r2);
        sandbox.run(&["project", "list"]).success();

        // A replaced refresh credential presented again: the token is revoked.
        sandbox.set_login(&a3, PAST, &r1, &rexp);
        let out = sandbox.run(&["project", "list"]);
        out.auth_refused("REFRESH_REUSED", "planner auth login");
        assert!(!out.stderr.contains(&r1));
        assert!(server.token_row(id).revoked, "FR-AUTH-053");
        assert_eq!(sandbox.config_value("refresh_token"), None);
        assert_eq!(sandbox.config_value("access_token"), None);
        sandbox
            .run(&["project", "list"])
            .auth_refused("TOKEN_MISSING", "planner auth login");
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(status["logged_in"], false, "{status}");
        assert_eq!(status["device_id"], device.as_str());

        // A refresh credential unused for 30 days.
        server.login(&sandbox, &session);
        let id = server.active_login(ana, &device);
        server.backdate_token(id, -31 * 86_400, -30 * 86_400, -86_400);
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(
            status,
            json!({
                "logged_in": false, "server_url": status["server_url"], "device_id": device,
                "kind": "login", "reason": "REFRESH_EXPIRED", "run": "planner auth login",
            })
        );
        sandbox
            .run(&["project", "list"])
            .auth_refused("TOKEN_MISSING", "planner auth login");

        // Logout: revoked, and gone from the WEBSITE list of active tokens.
        server.login(&sandbox, &session);
        let id = server.active_login(ana, &device);
        let row_marker = format!("#{id}</td>");
        assert!(server.tokens_page(&session).contains(&row_marker));
        assert_eq!(
            sandbox.run(&["auth", "logout"]).success(),
            json!({ "revoked": true })
        );
        assert!(server.token_row(id).revoked);
        assert!(!server.tokens_page(&session).contains(&row_marker));
        assert_eq!(sandbox.config_value("refresh_token"), None);
        assert_eq!(
            sandbox.run(&["auth", "logout"]).success(),
            json!({ "revoked": false })
        );

        // A WEBSITE revocation refuses the next call.
        server.login(&sandbox, &session);
        let id = server.active_login(ana, &device);
        server.revoke_on_website(&session, id);
        sandbox
            .run(&["project", "list"])
            .auth_refused("TOKEN_REVOKED", "planner auth login");
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(status["logged_in"], false, "{status}");
        assert_eq!(status["reason"], "TOKEN_REVOKED");
        assert_eq!(status["run"], "planner auth login");

        // A login code presented again revokes the token it produced.
        let (_, target) = server.login(&sandbox, &session);
        let id = server.active_login(ana, &device);
        let url = reqwest::Url::parse(&target).expect("hand-back target");
        let code = url
            .query_pairs()
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v.into_owned())
            .expect("code");
        let redirect = format!(
            "http://127.0.0.1:{}/callback",
            url.port().expect("loopback port")
        );
        let verifier = "v".repeat(43);
        let (status, body) = server.token_endpoint(
            &device,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", "planner"),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("token_kind", "login"),
            ],
        );
        assert_eq!(status, 400, "{body}");
        assert_eq!(body["error"], "invalid_grant");
        assert_eq!(body["code"], "AUTH_CODE_INVALID");
        assert!(server.token_row(id).revoked, "FR-AUTH-071");
        sandbox
            .run(&["project", "list"])
            .auth_refused("TOKEN_REVOKED", "planner auth login");

        // A refused consent: the result page says so and no token is created.
        let before = server.tokens_of(ana).len();
        let (outcome, _, location) =
            server.browser_login(&sandbox, &session, &["auth", "login"], "deny");
        outcome.local(3, "LOGIN_REFUSED");
        assert_eq!(
            location,
            format!(
                "{}/oauth/result?outcome=refused&device_id={device}",
                server.url()
            )
        );
        assert_eq!(server.tokens_of(ana).len(), before);

        // A second `auth login` replaces the pending login of a first one, which ends.
        let first = LoginRun::start(&sandbox, &["auth", "login"], &[], false, false);
        assert_eq!(first.event["browser_opened"], false, "no browser");
        server.login(&sandbox, &session);
        first.finish().local(3, "LOGIN_SUPERSEDED");
        sandbox.run(&["project", "list"]).success();
        drop(server);
    }

    /// The query parameter `name` of `url`.
    fn query(url: &str, name: &str) -> String {
        reqwest::Url::parse(url)
            .expect("a URL")
            .query_pairs()
            .find(|(k, _)| k == name)
            .map_or_else(|| panic!("{name} in {url}"), |(_, v)| v.into_owned())
    }

    /// Starts `planner <args>` with no usable browser and stdin piped, approves the consent of
    /// its printed URL as the user of `session`, and returns the run and the code page's
    /// `<code>#<state>`. Asserts the printed URL's pasted-code redirect URI (cli.md, URLs).
    fn pasted(
        server: &TestServer,
        sandbox: &Sandbox,
        session: &SessionFixture,
        args: &[&str],
    ) -> (LoginRun, String) {
        let run = LoginRun::start(sandbox, args, &[], false, true);
        assert_eq!(run.event["browser_opened"], false, "{}", run.event);
        let printed = run.printed_url();
        assert_eq!(
            query(&printed, "redirect_uri"),
            format!("{}/oauth/code", server.url())
        );
        let value = code_page_value(&server.consent(session, &printed, "approve"));
        let (_, state) = value.split_once('#').expect("<code>#<state>");
        assert_eq!(
            state,
            query(&printed, "state"),
            "the value answers this login"
        );
        (run, value)
    }

    /// Sets `created` of the stored `pending_login` (cli.md, Contents) to `created`.
    fn backdate_pending(sandbox: &Sandbox, created: &str) {
        let text = std::fs::read_to_string(sandbox.config_path()).expect("read the configuration");
        assert!(text.contains("[pending_login]"), "a pending login: {text}");
        let out: String = text
            .lines()
            .map(|line| {
                if line.starts_with("created = ") {
                    format!("created = \"{created}\"\n")
                } else {
                    format!("{line}\n")
                }
            })
            .collect();
        // Replaced atomically, owner-only, as the CLI writes it (cli.md, Protection): a running
        // invocation re-reads the file every second and must never see it half-written.
        let temporary = sandbox.config_path().with_extension("toml.test-tmp");
        std::fs::write(&temporary, out).expect("write the configuration");
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
            .expect("chmod the configuration");
        std::fs::rename(&temporary, sandbox.config_path()).expect("replace the configuration");
    }

    /// The pasted-code mode and `auth login --code` (cli.md, Login).
    ///
    /// FR-AUTH-054, FR-AUTH-056, FR-AUTH-033: with no browser, the `<code>#<state>` of the code
    /// page pasted on stdin completes `auth login`; `auth status` is logged in, the refresh
    /// credential is stored and one active token is bound to the CLI's DEVICE-ID.
    /// FR-AUTH-055, FR-AUTH-067: `auth login --code` in a second process completes the pending
    /// login of a running first invocation, which reports the same success and exits 0.
    /// FR-AUTH-056: a pasted value of another login ends the run with `LOGIN_STATE_MISMATCH`
    /// (exit 2) and creates no token; the pending login stays and `--code` completes it. A
    /// value that is not `<code>#<state>` ends it with `LOGIN_CODE_MALFORMED` (exit 2), on stdin
    /// and through `--code`. FR-AUTH-055, FR-AUTH-066: `--code` with no pending login, or with a
    /// pending login 10 minutes old or more, is refused with `LOGIN_NOT_PENDING` (exit 2), and
    /// that login code, never exchanged, creates no token (FR-AUTH-033). FR-AUTH-066: a running
    /// `auth login` whose saved `created` becomes 10 minutes old ends promptly with
    /// `LOGIN_TIMEOUT` (exit 3), its pending login removed, and its code then creates no token. FR-AUTH-058…061: `auth
    /// setup-token` by pasted code prints the setup token once on stdout, stores nothing, and the
    /// printed token works through `PLANNER_TOKEN` and `PLANNER_DEVICE_ID`.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one server for the whole pasted-code walk"
    )]
    fn pasted_code_and_code_option() {
        let mut server = TestServer::start();
        let ana = server.insert_user("ana", false);
        let session = server.session(ana);
        let sandbox = sandbox_of(&server);
        let device = sandbox.device_id();

        // Nothing pending yet.
        sandbox
            .run(&["auth", "login", "--code", "abc#def"])
            .local(2, "LOGIN_NOT_PENDING");

        // Pasted on stdin.
        let (mut run, value) = pasted(&server, &sandbox, &session, &["auth", "login"]);
        run.write_line(&value);
        let result = run.finish().success();
        assert_eq!(result["logged_in"], true, "{result}");
        assert_eq!(result["kind"], "login");
        assert_eq!(result["device_id"], device.as_str());
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(status["logged_in"], true, "{status}");
        assert_eq!(status["user"]["id"], ana);
        assert_eq!(status["refresh_expires"], result["refresh_expires"]);
        let (_, refresh, _) = stored(&sandbox);
        assert!(
            refresh.starts_with("plnr_rt_"),
            "the refresh credential is stored"
        );
        let first_token = server.active_login(ana, &device);
        sandbox.run(&["project", "list"]).success();
        // Completed: nothing pending any more, the same value included.
        sandbox
            .run(&["auth", "login", "--code", &value])
            .local(2, "LOGIN_NOT_PENDING");

        // `--code` from a second process while the first still runs.
        let (first, value) = pasted(&server, &sandbox, &session, &["auth", "login"]);
        let second = sandbox.run(&["auth", "login", "--code", &value]).success();
        assert_eq!(second["logged_in"], true, "{second}");
        assert_eq!(second["device_id"], device.as_str());
        let first = first.finish().success();
        assert_eq!(
            first, second,
            "FR-AUTH-067: the first reports the same login"
        );
        assert!(
            server.token_row(first_token).revoked,
            "FR-AUTH-048: replaced"
        );
        let second_token = server.active_login(ana, &device);
        sandbox.run(&["project", "list"]).success();

        // A pasted value of another login: refused, no token; `--code` completes the login.
        let before = server.tokens_of(ana).len();
        let (mut run, value) = pasted(&server, &sandbox, &session, &["auth", "login"]);
        let code = value.split_once('#').expect("<code>#<state>").0;
        let other_state = "s".repeat(43);
        run.write_line(&format!("{code}#{other_state}"));
        run.finish().local(2, "LOGIN_STATE_MISMATCH");
        assert_eq!(server.tokens_of(ana).len(), before, "no token created");
        sandbox
            .run(&["auth", "login", "--code", &format!("{code}#{other_state}")])
            .local(2, "LOGIN_STATE_MISMATCH");
        sandbox.run(&["auth", "login", "--code", &value]).success();
        assert!(server.token_row(second_token).revoked);
        server.active_login(ana, &device);

        // A malformed value, then a pending login 10 minutes old: its code creates no token.
        let (mut run, value) = pasted(&server, &sandbox, &session, &["auth", "login"]);
        run.write_line("not-a-login-code");
        run.finish().local(2, "LOGIN_CODE_MALFORMED");
        for malformed in ["no-hash", "#state-only", "code#", "a#b#c"] {
            sandbox
                .run(&["auth", "login", "--code", malformed])
                .local(2, "LOGIN_CODE_MALFORMED");
        }
        let before = server.tokens_of(ana).len();
        backdate_pending(&sandbox, PAST);
        sandbox
            .run(&["auth", "login", "--code", &value])
            .local(2, "LOGIN_NOT_PENDING");
        assert_eq!(server.tokens_of(ana).len(), before, "FR-AUTH-033: no token");
        sandbox.run(&["project", "list"]).success();

        // A running login ends on its saved deadline: `created` moved 10 minutes back while it
        // waits (FR-AUTH-066). It re-reads the pending login once per second.
        let before = server.tokens_of(ana).len();
        let (run, value) = pasted(&server, &sandbox, &session, &["auth", "login"]);
        backdate_pending(&sandbox, PAST);
        let backdated = Instant::now();
        run.finish().local(3, "LOGIN_TIMEOUT");
        assert!(
            backdated.elapsed() < Duration::from_secs(10),
            "ended within a few one-second ticks: {:?}",
            backdated.elapsed()
        );
        let text = std::fs::read_to_string(sandbox.config_path()).expect("config");
        assert!(
            !text.contains("[pending_login]"),
            "the pending login ended: {text}"
        );
        sandbox
            .run(&["auth", "login", "--code", &value])
            .local(2, "LOGIN_NOT_PENDING");
        assert_eq!(server.tokens_of(ana).len(), before, "FR-AUTH-033: no token");
        sandbox.run(&["project", "list"]).success();

        // auth setup-token by pasted code; the token is taken from its stdout.
        let config_before = std::fs::read_to_string(sandbox.config_path()).expect("config");
        let (mut run, value) = pasted(&server, &sandbox, &session, &["auth", "setup-token"]);
        let printed = run.printed_url();
        assert_eq!(query(&printed, "token_kind"), "setup-token");
        let setup_device = query(&printed, "device_id");
        assert!(is_device_id(&setup_device) && setup_device != device);
        run.write_line(&value);
        let setup = run.finish().success();
        assert_eq!(setup["kind"], "setup-token", "{setup}");
        assert_eq!(setup["device_id"], setup_device.as_str());
        let token = setup["token"].as_str().expect("token");
        assert!(
            token.starts_with("plnr_st_") && token.len() == 51,
            "{setup}"
        );
        assert_eq!(
            std::fs::read_to_string(sandbox.config_path()).expect("config"),
            config_before,
            "FR-AUTH-060: nothing stored"
        );
        let automation = sandbox_of(&server);
        let env = setup_env(token, &setup_device);
        automation
            .run_with(&["project", "list"], &env, None)
            .success();
        let status = automation
            .run_with(&["auth", "status"], &env, None)
            .success();
        assert_eq!(status["logged_in"], true, "{status}");
        assert_eq!(status["kind"], "setup-token");
        assert_eq!(status["user"]["id"], ana);
        drop(server);
    }

    /// FR-AUTH-048: a login on a device revokes the token of another user the CLI held there,
    /// and never a setup token bound to the same DEVICE-ID. FR-AUTH-058…061: `auth
    /// setup-token` prints a setup token and its own DEVICE-ID once, stores nothing, and the
    /// token works through `PLANNER_TOKEN` and `PLANNER_DEVICE_ID`. FR-AUTH-059, FR-AUTH-068:
    /// it is never refreshed; expired, it is refused with the `planner auth setup-token` hint.
    /// FR-AUTH-064: `auth status` for a setup token, usable and expired. BR-AUTH-004,
    /// FR-AUTH-029: deactivating a user revokes the user's tokens.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one server for the whole walk")]
    fn device_replacement_setup_tokens_and_deactivation() {
        let mut server = TestServer::start();
        let ana = server.insert_user("ana", false);
        let bob = server.insert_user("bob", false);
        let ana_session = server.session(ana);
        let bob_session = server.session(bob);
        let sandbox = sandbox_of(&server);
        let device = sandbox.device_id();

        server.login(&sandbox, &ana_session);
        let ana_login = server.active_login(ana, &device);
        let ana_setup = server.insert_setup_token(ana, &device);
        server.login(&sandbox, &bob_session);
        assert!(server.token_row(ana_login).revoked, "the replaced token");
        assert!(
            !server.token_row(ana_setup.id).revoked,
            "never a setup token"
        );
        let bob_login = server.active_login(bob, &device);
        let status = sandbox.run(&["auth", "status"]).success();
        assert_eq!(status["user"]["id"], bob, "{status}");
        let status = sandbox
            .run_with(
                &["auth", "status"],
                &setup_env(&ana_setup.secret, &device),
                None,
            )
            .success();
        assert_eq!(
            status["user"]["id"], ana,
            "the setup token takes precedence"
        );

        // auth setup-token.
        let config_before = std::fs::read_to_string(sandbox.config_path()).expect("config");
        let (outcome, _, location) =
            server.browser_login(&sandbox, &bob_session, &["auth", "setup-token"], "approve");
        let setup = outcome.success();
        let token = setup["token"].as_str().expect("token").to_owned();
        let setup_device = setup["device_id"].as_str().expect("device_id").to_owned();
        assert_eq!(setup["kind"], "setup-token", "{setup}");
        assert!(token.starts_with("plnr_st_") && token.len() == 51);
        assert!(is_device_id(&setup_device) && setup_device != device);
        assert!(setup["expires"].is_string());
        assert_eq!(
            location,
            format!(
                "{}/oauth/result?outcome=authorized&device_id={setup_device}",
                server.url()
            )
        );
        assert_eq!(
            std::fs::read_to_string(sandbox.config_path()).expect("config"),
            config_before,
            "FR-AUTH-058, FR-AUTH-060: nothing stored"
        );
        let setup_id = server
            .tokens_of(bob)
            .into_iter()
            .find(|(_, kind, dev, _)| kind == "setup-token" && *dev == setup_device)
            .map(|(id, ..)| id)
            .expect("the setup token row");

        // Used from another sandbox through the environment.
        let automation = sandbox_of(&server);
        let env = setup_env(&token, &setup_device);
        automation
            .run_with(&["project", "list"], &env, None)
            .success();
        let status = automation
            .run_with(&["auth", "status"], &env, None)
            .success();
        assert_eq!(status["logged_in"], true, "{status}");
        assert_eq!(status["kind"], "setup-token");
        assert_eq!(status["device_id"], setup_device.as_str());
        assert_eq!(status["user"]["id"], bob);
        assert!(status["refresh_expires"].is_null());

        // Expired: refused with the setup-token hint, and never refreshed.
        server.backdate_token(setup_id, -366 * 86_400, -86_400, -86_400);
        automation
            .run_with(&["project", "list"], &env, None)
            .auth_refused("TOKEN_EXPIRED", "planner auth setup-token");
        let status = automation
            .run_with(&["auth", "status"], &env, None)
            .success();
        assert_eq!(status["logged_in"], false, "{status}");
        assert_eq!(status["kind"], "setup-token");
        assert_eq!(status["reason"], "TOKEN_EXPIRED");
        assert_eq!(status["run"], "planner auth setup-token");
        let row = server.token_row(setup_id);
        assert!(
            row.refreshed_offset_secs < -365 * 86_400,
            "not refreshed: {row:?}"
        );
        assert!(!row.revoked);

        // Deactivation revokes the user's tokens; the call is refused as revoked.
        server.deactivate(bob);
        assert!(server.token_row(bob_login).revoked);
        sandbox
            .run(&["project", "list"])
            .auth_refused("TOKEN_REVOKED", "planner auth login");
        sandbox
            .run_with(
                &["project", "list"],
                &setup_env(&ana_setup.secret, &device),
                None,
            )
            .success();
        drop(server);
    }

    /// Stores a fixture `login` token of `user` bound to a new sandbox.
    fn logged_in(server: &mut TestServer, user: u32) -> Sandbox {
        let sandbox = server.sandbox();
        let device = sandbox.device_id();
        let token = server.insert_login_token(user, &device);
        let refresh = token.refresh.expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, &refresh, FUTURE);
        sandbox
    }

    fn names(page: &Value) -> Vec<(String, String)> {
        page["items"]
            .as_array()
            .unwrap_or_else(|| panic!("a page: {page}"))
            .iter()
            .map(|p| {
                (
                    p["name"].as_str().expect("name").to_owned(),
                    p["role"].as_str().expect("role").to_owned(),
                )
            })
            .collect()
    }

    /// FR-AUTH-008, BR-AUTH-005: a token has, in each project, its user's role at the time of
    /// the request: owner in `alpha`, viewer in `beta`, nothing in `gamma` → `alpha` and `beta`
    /// listed, a write in `beta` refused (4), `gamma` refused for holding no role (4,
    /// FR-ACC-024, W18); promoted in `beta`, the same token writes. FR-AUTH-046: an
    /// administrator's token gives nothing where the administrator holds no role (empty list,
    /// 403 with no role), and the role's rights where one is held.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one server for the whole matrix")]
    fn role_based_access_across_projects() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let admin = server.admin_id;
        let carol = server.insert_user("carol", false);
        server.create_project("alpha", carol);
        server.create_project("beta", owner);
        server.create_project("gamma", owner);
        let owner_box = logged_in(&mut server, owner);
        let carol_s = carol.to_string();
        owner_box
            .run(&[
                "member",
                "add",
                "--project",
                "beta",
                "--user",
                &carol_s,
                "--role",
                "viewer",
            ])
            .success();

        let carol_box = logged_in(&mut server, carol);
        let page = carol_box.run(&["project", "list"]).success();
        assert_eq!(
            names(&page),
            [
                ("alpha".to_owned(), "owner".to_owned()),
                ("beta".to_owned(), "viewer".to_owned())
            ]
        );
        carol_box
            .run(&["tag", "create", "--project", "alpha", "--name", "mine"])
            .success();
        carol_box
            .run(&["tag", "list", "--project", "beta"])
            .success();
        let problem = carol_box
            .run(&["tag", "create", "--project", "beta", "--name", "nope"])
            .refused(4, "FORBIDDEN");
        assert_eq!(
            (
                &problem["requirement"],
                &problem["caller_role"],
                &problem["required_role"]
            ),
            (&json!("FR-ACC-024"), &json!("viewer"), &json!("member"))
        );
        // W18: an existing active project where the caller holds no role is 403, not 404.
        for project in ["gamma", PROJECT] {
            let problem = carol_box
                .run(&["project", "show", "--project", project])
                .refused(4, "FORBIDDEN");
            assert_eq!(
                (&problem["caller_role"], &problem["required_role"]),
                (&Value::Null, &json!("viewer")),
                "{problem}"
            );
        }
        // The role changes; the same token follows at its next request.
        owner_box
            .run(&[
                "member",
                "set-role",
                "--project",
                "beta",
                "--user",
                &carol_s,
                "--role",
                "member",
            ])
            .success();
        carol_box
            .run(&["tag", "create", "--project", "beta", "--name", "now"])
            .success();

        // An administrator without a role: no project, nothing readable.
        let admin_box = logged_in(&mut server, admin);
        let page = admin_box.run(&["project", "list"]).success();
        assert_eq!(names(&page), Vec::<(String, String)>::new());
        for project in ["alpha", "beta", "gamma", PROJECT] {
            let problem = admin_box
                .run(&["wi", "list", "--project", project])
                .refused(4, "FORBIDDEN");
            assert_eq!(problem["caller_role"], Value::Null, "{problem}");
        }
        // With a viewer role in `gamma`: that project only, read-only.
        owner_box
            .run(&[
                "member",
                "add",
                "--project",
                "gamma",
                "--user",
                &admin.to_string(),
                "--role",
                "viewer",
            ])
            .success();
        let page = admin_box.run(&["project", "list"]).success();
        assert_eq!(names(&page), [("gamma".to_owned(), "viewer".to_owned())]);
        admin_box
            .run(&["wi", "list", "--project", "gamma"])
            .success();
        admin_box
            .run(&["tag", "create", "--project", "gamma", "--name", "nope"])
            .refused(4, "FORBIDDEN");
        drop(server);
    }
}
