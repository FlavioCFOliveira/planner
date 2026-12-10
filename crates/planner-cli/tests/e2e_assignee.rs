//! The Work Item assignee through the CLI against the real server (testing.md T3, End-to-end
//! CLI tests, CLI cases of rmp #217; cli.md, Assignee arguments, C23): the acceptance criteria
//! of FR-CLI-018, FR-CLI-019, FR-ACC-027 and FR-WI-028 that name the CLI, and the assignee
//! filters of `wi list`, `board show` and `board cards` (FR-VIEW-039, FR-VIEW-045, FR-KBN-034).
//!
//! Linux only (T8): the whole file sits in the module `e2e`, skipped on macOS and Windows by
//! the filter `--skip e2e::` and compiled on Linux only.

mod support;

#[cfg(target_os = "linux")]
mod e2e {
    use serde_json::{Value, json};

    use crate::support::server::{PROJECT, TestServer};
    use crate::support::{FUTURE, Outcome, Sandbox};

    /// A sandbox holding a fixture `login` token of `user` bound to its DEVICE-ID.
    fn logged_in(server: &mut TestServer, user: u32) -> Sandbox {
        let sandbox = server.sandbox();
        let token = server.insert_login_token(user, &sandbox.device_id());
        let refresh = token.refresh.as_deref().expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, refresh, FUTURE);
        sandbox
    }

    /// Project-scoped runs: `--project` appended to every command.
    struct Agent {
        sandbox: Sandbox,
    }

    impl Agent {
        fn run(&self, args: &[&str]) -> Outcome {
            let mut full: Vec<&str> = args.to_vec();
            full.extend(["--project", PROJECT]);
            self.sandbox.run(&full)
        }

        #[track_caller]
        fn ok(&self, args: &[&str]) -> Value {
            self.run(args).success()
        }

        /// The ids of `<args…>`, a page.
        #[track_caller]
        fn ids(&self, args: &[&str]) -> Vec<u32> {
            ids_of(&self.ok(args))
        }
    }

    fn id(value: &Value) -> u32 {
        value["id"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or_else(|| panic!("no id in {value}"))
    }

    fn ids_of(page: &Value) -> Vec<u32> {
        page["items"]
            .as_array()
            .unwrap_or_else(|| panic!("not a page: {page}"))
            .iter()
            .map(id)
            .collect()
    }

    /// The card ids of each column of a `board show` output.
    fn columns(view: &Value) -> Vec<Vec<u32>> {
        view["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("not a board: {view}"))
            .iter()
            .map(|c| ids_of(&c["cards"]))
            .collect()
    }

    /// Asserts that every item of a page carries the member `assignee` (FR-WI-037).
    #[track_caller]
    fn every_item_has_assignee(page: &Value) {
        for item in page["items"].as_array().expect("items") {
            assert!(
                item.as_object().is_some_and(|o| o.contains_key("assignee")),
                "{item}"
            );
        }
    }

    /// Asserts the FR-CLI-019 failure of an assignee e-mail address of no active user: exit 5,
    /// status 404, `NOT_FOUND`, a `detail` naming `planner member list`, not `planner member
    /// search` (cli.md, Assignee arguments).
    #[track_caller]
    fn assert_unknown_email(outcome: &Outcome) {
        let problem = outcome.api_refused(5, 404, "NOT_FOUND");
        assert_eq!(problem["requirement"], "FR-CLI-019", "{problem}");
        let detail = problem["detail"].as_str().expect("detail");
        assert!(
            detail.contains(&format!("planner member list --project {PROJECT}")),
            "{problem}"
        );
        assert!(!detail.contains("member search"), "{problem}");
    }

    /// FR-WI-028, FR-CLI-018…020, FR-ACC-027, FR-WI-030…032, FR-WI-038, FR-VIEW-034,
    /// FR-KBN-032, FR-KBN-033 through the CLI: `wi assign` by user id and by e-mail address
    /// (case ignored) give the same assignee, `wi unassign`, `wi create --assignee`; an
    /// ineligible user exits 6 with `user_id`; an unknown or deactivated e-mail exits 5 naming
    /// `planner member list` in `wi assign`, `wi create --assignee`, `wi list --assignee` and
    /// `board show --assignee`; two matches exit 6 with `matching_users`; a viewer's `wi assign`
    /// by e-mail exits 4 whether the e-mail matches or not; the filters `--assignee`,
    /// `--no-assignee` and with `--state open` on `wi list`, `board show` and `board cards`;
    /// `wi list --assignee 35` exits 5; `member list` as a viewer prints `email`; every printed
    /// Work Item carries `assignee`.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn wi_assign_unassign_create_and_the_assignee_filters() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let ana = server.insert_user("ana", false);
        let vic = server.insert_user("vic", false);
        let gone = server.insert_user("gone", false);
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        for (user, role) in [(ana, "member"), (vic, "viewer"), (gone, "member")] {
            agent.ok(&["member", "add", "--user", &user.to_string(), "--role", role]);
        }
        server.deactivate(gone);
        let viewer = Agent {
            sandbox: logged_in(&mut server, vic),
        };
        let (ana_s, vic_s) = (ana.to_string(), vic.to_string());

        // FR-ACC-027: a viewer lists the members with their e-mail addresses.
        let members = viewer.ok(&["member", "list"]);
        let listed: Vec<(u64, Value)> = members["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|m| (m["user"]["id"].as_u64().expect("id"), m["email"].clone()))
            .collect();
        assert!(
            listed.contains(&(u64::from(ana), json!("ana@example.test"))),
            "{members}"
        );
        assert!(
            listed.contains(&(u64::from(owner), json!("owner@example.test"))),
            "{members}"
        );
        assert!(
            !listed.iter().any(|(id, _)| *id == u64::from(gone)),
            "a deactivated user holds no role: {members}"
        );

        // FR-WI-028, FR-CLI-018: by id and by e-mail address, the same assignee.
        let task = id(&agent.ok(&[
            "wi", "create", "--kind", "task", "--title", "Task", "--desc", "d",
        ]));
        let task_s = task.to_string();
        let by_id = agent.ok(&["wi", "assign", &task_s, "--user", &ana_s]);
        assert_eq!(
            by_id["assignee"],
            json!({"id": ana, "display": "ana"}),
            "{by_id}"
        );
        let by_email = agent.ok(&["wi", "assign", &task_s, "--user", "ANA@Example.TEST"]);
        assert_eq!(by_email["assignee"], by_id["assignee"], "{by_email}");
        let shown = agent.ok(&["wi", "show", &task_s]);
        assert_eq!(shown["assignee"]["id"], ana, "{shown}");
        let unassigned = agent.ok(&["wi", "unassign", &task_s]);
        assert!(
            unassigned
                .as_object()
                .is_some_and(|o| o.contains_key("assignee"))
                && unassigned["assignee"].is_null(),
            "{unassigned}"
        );
        // FR-WI-038: wi create --assignee, by e-mail address.
        let created = agent.ok(&[
            "wi",
            "create",
            "--kind",
            "defect",
            "--title",
            "Defect",
            "--desc",
            "d",
            "--assignee",
            "ana@example.test",
        ]);
        assert_eq!(created["assignee"]["id"], ana, "{created}");
        let defect = id(&created);
        let free = id(&agent.ok(&[
            "wi", "create", "--kind", "task", "--title", "Free", "--desc", "d",
        ]));
        let closed = id(&agent.ok(&[
            "wi",
            "create",
            "--kind",
            "task",
            "--title",
            "Done",
            "--desc",
            "d",
            "--assignee",
            &ana_s,
        ]));
        agent.ok(&["wi", "close", &closed.to_string()]);

        // FR-WI-030: an ineligible user (a viewer) exits 6 with user_id.
        let problem = agent
            .run(&["wi", "assign", &task_s, "--user", &vic_s])
            .api_refused(6, 409, "WI_ASSIGNEE_INELIGIBLE");
        assert_eq!(problem["user_id"], vic, "{problem}");
        assert_eq!(problem["requirement"], "FR-WI-030", "{problem}");
        // FR-WI-031: a user id of no user exits 5 with user_id.
        let problem = agent
            .run(&["wi", "assign", &task_s, "--user", "35"])
            .api_refused(5, 404, "NOT_FOUND");
        assert_eq!(problem["user_id"], 35, "{problem}");

        // FR-CLI-019: an unknown or deactivated e-mail address names `planner member list`.
        for email in ["nobody@example.test", "gone@example.test"] {
            assert_unknown_email(&agent.run(&["wi", "assign", &task_s, "--user", email]));
        }
        assert_unknown_email(&agent.run(&[
            "wi",
            "create",
            "--kind",
            "task",
            "--title",
            "T",
            "--desc",
            "d",
            "--assignee",
            "nobody@example.test",
        ]));
        assert_unknown_email(&agent.run(&["wi", "list", "--assignee", "nobody@example.test"]));
        // FR-CLI-020: two active users with the address exit 6 with matching_users.
        let twin = server.insert_user("twin", false);
        server.root_execute(&format!(
            "UPDATE planner.users SET email = 'Team@example.test' WHERE id IN ({ana}, {twin})"
        ));
        let problem = agent
            .run(&["wi", "assign", &task_s, "--user", "team@example.test"])
            .api_refused(6, 409, "ACC_USER_AMBIGUOUS");
        let mut twins = vec![ana, twin];
        twins.sort_unstable();
        assert_eq!(problem["matching_users"], json!(twins), "{problem}");
        server.root_execute(&format!(
            "UPDATE planner.users SET email = 'ana@example.test' WHERE id = {ana}"
        ));

        // FR-WI-029, FR-WI-032: a viewer is refused (exit 4) whether the e-mail matches or not.
        for email in ["ana@example.test", "nobody@example.test"] {
            viewer
                .run(&["wi", "assign", &task_s, "--user", email])
                .api_refused(4, 403, "FORBIDDEN");
        }
        viewer
            .run(&["wi", "unassign", &task_s])
            .api_refused(4, 403, "FORBIDDEN");

        // FR-VIEW-034: the list filters; every item carries `assignee`.
        agent.ok(&["wi", "assign", &task_s, "--user", &ana_s]);
        let page = agent.ok(&["wi", "list", "--assignee", &ana_s]);
        every_item_has_assignee(&page);
        assert_eq!(ids_of(&page), [task, defect, closed]);
        assert_eq!(
            agent.ids(&["wi", "list", "--assignee", "Ana@example.test"]),
            [task, defect, closed]
        );
        assert_eq!(agent.ids(&["wi", "list", "--no-assignee"]), [free]);
        assert_eq!(
            agent.ids(&["wi", "list", "--assignee", &ana_s, "--state", "open"]),
            [task, defect]
        );
        let all = agent.ok(&["wi", "list"]);
        every_item_has_assignee(&all);
        let problem =
            agent
                .run(&["wi", "list", "--assignee", "35"])
                .api_refused(5, 404, "NOT_FOUND");
        // FR-VIEW-045 (superseding FR-VIEW-034): the filter value of no entity.
        assert_eq!(problem["requirement"], "FR-VIEW-045", "{problem}");
        assert_eq!(
            problem["filter_value"],
            json!({"field": "assignee", "value": "35"}),
            "{problem}"
        );
        // The viewer filters too (a read).
        assert_eq!(viewer.ids(&["wi", "list", "--no-assignee"]), [free]);

        // FR-KBN-032, FR-KBN-033: board show and board cards.
        let board = agent.ok(&["board", "create", "--name", "Flow"]);
        let board_s = id(&board).to_string();
        let open_col = id(&board["columns"][0]).to_string();
        let view = agent.ok(&["board", "show", &board_s, "--assignee", &ana_s]);
        assert_eq!(columns(&view), [vec![task, defect], vec![closed]], "{view}");
        assert_eq!(
            view["columns"][0]["cards"]["items"][0]["assignee"],
            json!({"id": ana, "display": "ana"}),
            "{view}"
        );
        let view = agent.ok(&["board", "show", &board_s, "--no-assignee"]);
        assert_eq!(columns(&view), [vec![free], vec![]], "{view}");
        assert!(view["columns"][0]["cards"]["items"][0]["assignee"].is_null());
        assert_unknown_email(&agent.run(&[
            "board",
            "show",
            &board_s,
            "--assignee",
            "nobody@example.test",
        ]));
        let cards = agent.ok(&[
            "board",
            "cards",
            &board_s,
            "--column",
            &open_col,
            "--assignee",
            &ana_s,
            "--limit",
            "1",
        ]);
        assert_eq!(ids_of(&cards), [task], "{cards}");
        assert_eq!(cards["next"], task, "{cards}");
        let cards = agent.ok(&[
            "board",
            "cards",
            &board_s,
            "--column",
            &open_col,
            "--assignee",
            &ana_s,
            "--after",
            &task_s,
        ]);
        assert_eq!(ids_of(&cards), [defect], "{cards}");
        let cards = agent.ok(&[
            "board",
            "cards",
            &board_s,
            "--column",
            &open_col,
            "--no-assignee",
        ]);
        assert_eq!(ids_of(&cards), [free], "{cards}");
    }
}
