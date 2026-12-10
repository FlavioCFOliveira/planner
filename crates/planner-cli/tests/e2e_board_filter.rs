//! The Work Item filter, the board columns' counts and WIP limits, the reorder to an end and
//! the creation with tags through the CLI against the real server (testing.md T3, End-to-end
//! CLI tests, CLI cases of rmp #223; cli.md, Filter options, C24, C25): the acceptance criteria
//! that name the CLI in project-views.md (FR-VIEW-035…046), kanban-boards.md (FR-KBN-034…043)
//! and work-items.md (FR-WI-039).
//!
//! Linux only (T8): the whole file sits in the module `e2e`, skipped on macOS and Windows by
//! the filter `--skip e2e::` and compiled on Linux only.

mod support;

#[cfg(target_os = "linux")]
mod e2e {
    use serde_json::Value;

    use crate::support::server::{PROJECT, TestServer};
    use crate::support::{FUTURE, Outcome, Sandbox};

    fn logged_in(server: &mut TestServer, user: u32) -> Sandbox {
        let sandbox = server.sandbox();
        let token = server.insert_login_token(user, &sandbox.device_id());
        let refresh = token.refresh.as_deref().expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, refresh, FUTURE);
        sandbox
    }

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

        #[track_caller]
        fn wi(&self, kind: &str, title: &str, extra: &[&str]) -> u32 {
            let mut args = vec![
                "wi", "create", "--kind", kind, "--title", title, "--desc", "d",
            ];
            args.extend_from_slice(extra);
            id(&self.ok(&args))
        }

        /// The ids of `wi list <filters…>` (one page of 200).
        #[track_caller]
        fn list(&self, filters: &[&str]) -> Vec<u32> {
            let mut args = vec!["wi", "list", "--limit", "200"];
            args.extend_from_slice(filters);
            ids_of(&self.ok(&args))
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

    /// The UTC date `offset_days` from today, `YYYY-MM-DD`.
    fn date(offset_days: i64) -> String {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_secs();
        let days = i64::try_from(secs / 86_400).expect("days fit") + offset_days;
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!("{y:04}-{m:02}-{d:02}")
    }

    /// `(id, kind, count, wip_limit, wip_exceeded, card ids)` of each column of `board show`.
    fn columns(view: &Value) -> Vec<(u64, String, u64, Value, bool, Vec<u32>)> {
        view["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("not a board: {view}"))
            .iter()
            .map(|c| {
                (
                    c["id"].as_u64().expect("id"),
                    c["kind"].as_str().expect("kind").to_owned(),
                    c["count"].as_u64().unwrap_or_else(|| panic!("count: {c}")),
                    c["wip_limit"].clone(),
                    c["wip_exceeded"]
                        .as_bool()
                        .unwrap_or_else(|| panic!("wip_exceeded: {c}")),
                    ids_of(&c["cards"]),
                )
            })
            .collect()
    }

    /// FR-VIEW-035…046, FR-KBN-034…039, FR-KBN-043, FR-WI-039 through the CLI: `wi list` with
    /// each filter option (`--kind` twice, `--not-kind`, `--tag` twice, `--or-tag`,
    /// `--not-tag`, `--tag None`, `--assignee Me`, `--sprint Current`, `--release Released`,
    /// `--parent None`, `--state open`, `--search '#<id>'`, `--title`, `--no-assignee`); a tag
    /// given as an id and as a written form selects the same; an id of no tag exits 5 locally;
    /// `--sprint current` exits 2 with `MALFORMED` and `value`; two `--assignee` exit 2 with
    /// `SINGLE_VALUE`; `--sprint 99` exits 5 with `filter_value`; `board show` prints each
    /// column's `count`, `wip_limit` and `wip_exceeded`; `board wip-limit --limit` and
    /// `--clear`, on `closed` exits 2 with `NOT_SETTABLE`, as a `member` exits 4; `board
    /// reorder --wi --place end`; `wi create --tag doing --tag frontend`.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn wi_list_filters_board_wip_limit_reorder_and_create_with_tags() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let ana = server.insert_user("ana", false);
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        agent.ok(&[
            "member",
            "add",
            "--user",
            &ana.to_string(),
            "--role",
            "member",
        ]);
        let member = Agent {
            sandbox: logged_in(&mut server, ana),
        };
        let doing = id(&agent.ok(&["tag", "create", "--name", "doing"]));
        let frontend = id(&agent.ok(&["tag", "create", "--name", "frontend"]));
        let (doing_s, frontend_s) = (doing.to_string(), frontend.to_string());
        let board = id(&agent.ok(&["board", "create", "--name", "Flow", "--column-tag", "doing"]));
        let board_s = board.to_string();

        // FR-WI-039: created with two tags, the card in the `doing` column.
        let a = id(&agent.ok(&[
            "wi", "create", "--kind", "task", "--title", "Alpha", "--desc", "d", "--tag", "doing",
            "--tag", "frontend",
        ]));
        let shown = agent.ok(&["wi", "show", &a.to_string()]);
        let mut tags: Vec<u64> = shown["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t["id"].as_u64().expect("tag id"))
            .collect();
        tags.sort_unstable();
        assert_eq!(tags, [u64::from(doing), u64::from(frontend)], "{shown}");
        let story = agent.wi("userstory", "Story", &[]);
        let story_s = story.to_string();
        let b = agent.wi("task", "Bravo", &["--tag", &doing_s, "--parent", &story_s]);
        let s1 = id(&agent.ok(&[
            "sprint",
            "create",
            "--name",
            "S1",
            "--startdt",
            &date(0),
            "--enddt",
            &date(14),
        ]));
        let s1_s = s1.to_string();
        agent.ok(&["sprint", "activate", &s1_s]);
        agent.ok(&["wi", "update", &b.to_string(), "--sprint", &s1_s]);
        agent.ok(&["wi", "assign", &a.to_string(), "--user", &owner.to_string()]);
        let release = id(&agent.ok(&["release", "create", "--name", "R1"])).to_string();
        agent.ok(&["wi", "update", &story_s, "--release", &release]);

        // The filter options of `wi list`.
        assert_eq!(
            agent.list(&["--kind", "task", "--kind", "userstory"]),
            [a, story, b]
        );
        assert_eq!(agent.list(&["--not-kind", "task"]), [story]);
        assert_eq!(agent.list(&["--tag", "doing", "--tag", "frontend"]), [a]);
        assert_eq!(
            agent.list(&["--or-tag", "frontend", "--or-tag", "doing"]),
            [a, b]
        );
        assert_eq!(agent.list(&["--not-tag", "frontend"]), [story, b]);
        assert_eq!(agent.list(&["--tag", "None"]), [story]);
        assert_eq!(agent.list(&["--assignee", "Me"]), [a]);
        assert_eq!(agent.list(&["--sprint", "Current"]), [b]);
        assert_eq!(agent.list(&["--release", "Released"]), Vec::<u32>::new());
        assert_eq!(agent.list(&["--release", "Unreleased"]), [story]);
        assert_eq!(agent.list(&["--parent", "None"]), [a, story]);
        assert_eq!(agent.list(&["--state", "open", "--parent", &story_s]), [b]);
        assert_eq!(agent.list(&["--search", &format!("#{b}")]), [b]);
        assert_eq!(
            agent.list(&["--title", "alph"]),
            [a],
            "--title sends search"
        );
        assert_eq!(agent.list(&["--no-assignee"]), [story, b]);
        // A tag by id and by written form select the same; an id of no tag exits 5 locally
        // (cli.md Tag arguments, Filter direction); a written form of no tag is sent as given
        // and refused by the server with `filter_value` (FR-VIEW-045).
        assert_eq!(
            agent.list(&["--tag", &frontend_s]),
            agent.list(&["--tag", "frontend"])
        );
        let unknown = agent.run(&["wi", "list", "--tag", "999"]).failure(5);
        assert!(unknown.get("status").is_none(), "local: {unknown}");
        let problem =
            agent
                .run(&["wi", "list", "--tag", "nosuch"])
                .api_refused(5, 404, "NOT_FOUND");
        assert_eq!(problem["filter_value"]["value"], "nosuch", "{problem}");
        // Refusals of the server, with the field and the value.
        let problem = agent
            .run(&["wi", "list", "--sprint", "current"])
            .api_refused(2, 400, "VALIDATION_FAILED");
        assert_eq!(problem["errors"][0]["code"], "MALFORMED", "{problem}");
        assert_eq!(problem["errors"][0]["value"], "current", "{problem}");
        let problem = agent
            .run(&["wi", "list", "--assignee", "1", "--assignee", "2"])
            .api_refused(2, 400, "VALIDATION_FAILED");
        assert_eq!(problem["errors"][0]["code"], "SINGLE_VALUE", "{problem}");
        let problem = agent
            .run(&["wi", "list", "--sprint", "99"])
            .api_refused(5, 404, "NOT_FOUND");
        assert_eq!(problem["filter_value"]["field"], "sprint", "{problem}");
        assert_eq!(problem["filter_value"]["value"], "99", "{problem}");

        // `board show`: counts and WIP state; `board wip-limit`.
        let view = agent.ok(&["board", "show", &board_s]);
        let cols = columns(&view);
        let doing_col = cols[1].0.to_string();
        let closed_col = cols[2].0.to_string();
        assert_eq!(
            cols.iter()
                .map(|c| (c.1.as_str(), c.2, c.4, c.5.clone()))
                .collect::<Vec<_>>(),
            [
                ("open", 1, false, vec![story]),
                ("tag", 2, false, vec![a, b]),
                ("closed", 0, false, vec![]),
            ]
        );
        assert!(cols.iter().all(|c| c.3.is_null()), "no limit yet");
        let limited = agent.ok(&[
            "board",
            "wip-limit",
            &board_s,
            "--column",
            &doing_col,
            "--limit",
            "1",
        ]);
        let column = limited["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .find(|c| {
                c["id"].as_u64().map(|n| n.to_string()).as_deref() == Some(doing_col.as_str())
            })
            .expect("column")
            .clone();
        assert_eq!(
            (
                column["wip_limit"].as_u64(),
                column["wip_exceeded"].as_bool()
            ),
            (Some(1), Some(true))
        );
        let cols = columns(&agent.ok(&["board", "show", &board_s]));
        assert_eq!(
            (cols[1].2, cols[1].3.as_u64(), cols[1].4),
            (2, Some(1), true)
        );
        // Under a filter the count is 1 of 1: not exceeded (FR-KBN-037).
        let cols = columns(&agent.ok(&["board", "show", &board_s, "--tag", "frontend"]));
        assert_eq!(
            (cols[1].2, cols[1].4, cols[1].5.clone()),
            (1, false, vec![a])
        );
        let cleared = agent.ok(&[
            "board",
            "wip-limit",
            &board_s,
            "--column",
            &doing_col,
            "--clear",
        ]);
        assert!(
            cleared["columns"]
                .as_array()
                .expect("columns")
                .iter()
                .all(|c| c["wip_limit"].is_null()),
            "{cleared}"
        );
        let problem = agent
            .run(&[
                "board",
                "wip-limit",
                &board_s,
                "--column",
                &closed_col,
                "--limit",
                "2",
            ])
            .api_refused(2, 400, "VALIDATION_FAILED");
        assert_eq!(problem["errors"][0]["code"], "NOT_SETTABLE", "{problem}");
        member
            .run(&[
                "board",
                "wip-limit",
                &board_s,
                "--column",
                &doing_col,
                "--limit",
                "2",
            ])
            .api_refused(4, 403, "FORBIDDEN");

        // `board reorder --place end` (FR-KBN-043).
        agent.ok(&[
            "board",
            "reorder",
            &board_s,
            "--column",
            &doing_col,
            "--wi",
            &a.to_string(),
            "--place",
            "end",
        ]);
        let cols = columns(&agent.ok(&["board", "show", &board_s]));
        assert_eq!(cols[1].5, [b, a]);
        let cards = agent.ok(&[
            "board",
            "cards",
            &board_s,
            "--column",
            &doing_col,
            "--assignee",
            "Me",
        ]);
        assert_eq!(ids_of(&cards), [a]);
        drop(server);
    }
}
