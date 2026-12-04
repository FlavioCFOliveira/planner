//! The CLI login, refresh, revocation and user-wide access against the real server (rmp #204;
//! testing.md T3, End-to-end CLI tests, Logging in; cli.md, Login, Credential storage and
//! refresh; cli-authentication.md).
//!
//! Logins are real: `planner auth login` (or `auth setup-token`) runs with a fake `xdg-open`,
//! the test plays the browser with a WEBSITE session row of `planner-testkit` (consent `GET`,
//! then the form `POST`ed with the CSRF token and `Origin`) and follows the hand-back page to
//! the CLI's loopback listener (testing.md, Loopback). Where only access matters, fixture tokens
//! are written into the isolated configuration instead.
//!
//! Linux only (T8): the whole file sits in the module `e2e`, skipped by the filter
//! `--skip e2e::` and compiled on Linux only.

mod support;

#[cfg(target_os = "linux")]
mod e2e {
    use std::process::Stdio;

    use serde_json::{Value, json};

    use crate::support::server::{PROJECT, TestServer};
    use crate::support::{FUTURE, LoginRun, Outcome, PAST, Sandbox, setup_env};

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
        let sandbox = Sandbox::new().expect("sandbox");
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
        let sandbox = Sandbox::new().expect("sandbox");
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
    /// listed, a write in `beta` refused (4), `gamma` not found (5); promoted in `beta`, the
    /// same token writes. FR-AUTH-046: an administrator's token gives nothing where the
    /// administrator holds no role (empty list, 404), and the role's rights where one is held.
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
        carol_box
            .run(&["tag", "create", "--project", "beta", "--name", "nope"])
            .refused(4, "FORBIDDEN");
        for project in ["gamma", PROJECT] {
            carol_box
                .run(&["project", "show", "--project", project])
                .refused(5, "NOT_FOUND");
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
            admin_box
                .run(&["wi", "list", "--project", project])
                .refused(5, "NOT_FOUND");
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
