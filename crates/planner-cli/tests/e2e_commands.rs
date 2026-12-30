//! Every command of the command map against the real server (testing.md T3, End-to-end CLI
//! tests; cli.md, Command map; FR-CLI-001, FR-CLI-003, BR-CLI-001).
//!
//! Linux and macOS (T8): the whole file sits in the module `e2e`, skipped by the filter
//! `--skip e2e::`.

mod support;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod e2e {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};

    use crate::support::server::{PROJECT, TestServer};
    use crate::support::{FUTURE, Sandbox};

    /// The UTC date `offset_days` from today, `YYYY-MM-DD` (civil-from-days, H. Hinnant).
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

    /// Runs one project-scoped command (`--project` appended) that must succeed.
    struct Agent<'a> {
        sandbox: &'a Sandbox,
        /// Every `noun verb` run successfully, to prove the whole map was covered.
        covered: BTreeSet<String>,
    }

    impl Agent<'_> {
        #[track_caller]
        fn ok(&mut self, args: &[&str]) -> Value {
            let value = self.sandbox.run(args).success();
            self.covered.insert(args[..2.min(args.len())].join(" "));
            value
        }

        #[track_caller]
        fn ok_p(&mut self, args: &[&str]) -> Value {
            let mut full: Vec<&str> = args.to_vec();
            full.extend(["--project", PROJECT]);
            self.ok(&full)
        }
    }

    fn id(value: &Value) -> String {
        value["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("no id in {value}"))
            .to_string()
    }

    fn page_ids(page: &Value) -> Vec<u64> {
        page["items"]
            .as_array()
            .unwrap_or_else(|| panic!("not a page: {page}"))
            .iter()
            .map(|item| item["id"].as_u64().expect("id"))
            .collect()
    }

    /// Every noun and verb once, exit 0 and the expected JSON shape, logged in by a real
    /// `planner auth login` (loopback, FR-AUTH-030, FR-AUTH-033, FR-AUTH-054); then the audit
    /// entries written by these calls carry the token's user id and the CLI's DEVICE-ID
    /// (FR-CLI-003, BR-CLI-001, BR-AUTH-002); a setup token is created (FR-AUTH-058…060) and the
    /// CLI logs out (FR-AUTH-042).
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one walk through the whole command map"
    )]
    fn every_command_once() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let bob = server.insert_user("bob", false);
        let photo = server.set_photo(owner);

        let sandbox = server.sandbox();
        let mut agent = Agent {
            sandbox: &sandbox,
            covered: BTreeSet::new(),
        };
        // Local commands.
        let device = agent.ok(&["device-id", "show"])["device_id"]
            .as_str()
            .expect("device_id")
            .to_owned();
        let set = agent.ok(&["config", "set-server", &server.url()]);
        assert_eq!(set["server_url"], format!("{}/", server.url()));
        let status = agent.ok(&["auth", "status"]);
        assert_eq!(status["logged_in"], false, "{status}");
        let session = server.session(owner);
        let (login, _) = server.login(&sandbox, &session);
        assert_eq!(login["device_id"], device.as_str());
        agent.covered.insert("auth login".to_owned());
        let status = agent.ok(&["auth", "status"]);
        assert_eq!(status["logged_in"], true, "{status}");
        assert_eq!(status["user"]["id"], owner, "{status}");
        let schema = agent.ok(&["schema"]);
        assert!(schema["commands"].is_array());

        // project
        let page = agent.ok(&["project", "list"]);
        assert_eq!(
            page,
            json!({
                "items": [{ "name": PROJECT, "role": "owner" }],
                "total": 1, "limit": 100, "offset": 0
            })
        );
        // FR-CLI-030, BR-PRJ-003: the name contains the text; `#<id>` is a text as any other.
        let shorter = PROJECT[1..].to_uppercase();
        for (search, total) in [
            (PROJECT, 1),
            (shorter.as_str(), 1),
            (" ", 1),
            ("no-such-name", 0),
            ("#1", 0),
        ] {
            let page = agent.ok(&["project", "list", "--search", search, "--order", "desc"]);
            assert_eq!(page["total"], total, "{search:?}: {page}");
        }
        let project = agent.ok_p(&["project", "show"]);
        assert_eq!(project["name"], PROJECT);
        let project = agent.ok_p(&["project", "update", "--desc", "Driven by the CLI"]);
        assert_eq!(project["desc"], "Driven by the CLI");

        // member
        let found = agent.ok_p(&["member", "search", "--q", "bob"]);
        assert!(
            found["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|u| u["id"] == bob),
            "{found}"
        );
        assert!(found["more"].is_boolean());
        let bob_s = bob.to_string();
        // FR-CLI-018: an e-mail address designates the active user, letter case ignored; the
        // server resolves it after the permission check (W17).
        server.root_execute(&format!(
            "UPDATE planner.users SET email = 'Bob+cli@Example.com' WHERE id = {bob}"
        ));
        let member = agent.ok_p(&[
            "member",
            "add",
            "--user",
            "bob+CLI@example.COM",
            "--role",
            "member",
        ]);
        assert_eq!(member["user"]["id"], bob);
        assert_eq!(member["role"], "member");
        let member = agent.ok_p(&["member", "set-role", "--user", &bob_s, "--role", "viewer"]);
        assert_eq!(member["role"], "viewer");
        // FR-ACC-025: adding a member again is ACC_ALREADY_MEMBER with current_role; the detail
        // ends with the set-role command for the values given.
        let problem = sandbox
            .run(&[
                "member",
                "add",
                "--project",
                PROJECT,
                "--user",
                &bob_s,
                "--role",
                "owner",
            ])
            .api_refused(6, 409, "ACC_ALREADY_MEMBER");
        assert_eq!(problem["current_role"], "viewer", "{problem}");
        assert_eq!(
            problem["detail"],
            format!(
                "The user already holds a role in this project (viewer); to change it, run \
                 planner member set-role --project {PROJECT} --user {bob_s} --role <ROLE>"
            ),
            "{problem}"
        );
        let members = agent.ok_p(&["member", "list"]);
        assert_eq!(
            members["items"].as_array().expect("items").len(),
            2,
            "{members}"
        );
        // FR-CLI-028, BR-ACC-004: the filter of the list; letter case and accents are ignored.
        for (options, found) in [
            (&["--role", "viewer"][..], &[bob][..]),
            (&["--role", "owner"], &[owner]),
            (&["--role", "member"], &[]),
            (&["--search", " BÓB+cli "], &[bob]),
            (&["--search", "bob+cli", "--role", "owner"], &[]),
            (&["--search", &format!("#{bob}")], &[bob]),
            (&["--search", "#4294967295"], &[]),
            (&["--search", "", "--role", "viewer"], &[bob]),
            // By name, not in the order in which they were added (FR-ACC-028).
            (&[], &[bob, owner]),
            (&["--order", "desc"], &[owner, bob]),
        ] {
            let page = agent.ok_p(&[&["member", "list"], options].concat());
            let users: Vec<Value> = page["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| item["user"]["id"].clone())
                .collect();
            let found: Vec<Value> = found.iter().map(|id| json!(id)).collect();
            assert_eq!(users, found, "{options:?}: {page}");
            assert_eq!(page["total"], found.len(), "{options:?}: {page}");
        }
        assert_eq!(
            agent.ok_p(&["member", "remove", "--user", "bob+cli@example.com"]),
            json!({})
        );
        // FR-CLI-019: no active user has the address: NOT_FOUND naming `planner member search`.
        let problem = sandbox
            .run(&[
                "member",
                "add",
                "--project",
                PROJECT,
                "--user",
                "nobody@example.com",
                "--role",
                "member",
            ])
            .api_refused(5, 404, "NOT_FOUND");
        assert_eq!(problem["requirement"], "FR-CLI-019", "{problem}");
        assert!(
            problem["detail"]
                .as_str()
                .is_some_and(|d| d.contains("planner member search")),
            "{problem}"
        );

        // tag
        let tag = agent.ok_p(&[
            "tag", "create", "--name", "area", "--value", "cli", "--color", "#112233", "--desc",
            "Area",
        ]);
        let tag_id = id(&tag);
        assert_eq!(tag["value"], "cli");
        let column_tag = agent.ok_p(&["tag", "create", "--name", "doing"]);
        let column_tag_id = id(&column_tag);
        assert_eq!(page_ids(&agent.ok_p(&["tag", "list"])).len(), 2);
        assert_eq!(agent.ok_p(&["tag", "show", &tag_id])["name"], "area");
        // FR-CLI-014: the written form designates the same tag.
        assert_eq!(agent.ok_p(&["tag", "show", "area::cli"])["id"], tag["id"]);
        let tag = agent.ok_p(&[
            "tag",
            "update",
            &tag_id,
            "--clear-color",
            "--desc",
            "Area 2",
        ]);
        assert!(tag["color"].is_null());
        assert_eq!(tag["desc"], "Area 2");
        // FR-TAG-022: the list is ordered by name and value, not by id.
        let simple = id(&agent.ok_p(&["tag", "create", "--name", "area"]));
        for (order, first) in [("asc", &simple), ("desc", &column_tag_id)] {
            let ids = page_ids(&agent.ok_p(&["tag", "list", "--order", order]));
            assert_eq!(ids[0].to_string(), *first, "{order}: {ids:?}");
            assert_eq!(ids[1].to_string(), tag_id, "{order}: {ids:?}");
        }
        agent.ok_p(&["tag", "delete", &simple]);
        // FR-CLI-028, BR-TAG-004: the filter of the list, over the written form.
        for (options, found) in [
            (&["--type", "scoped"][..], &[&tag_id][..]),
            (&["--type", "simple"], &[&column_tag_id]),
            (&["--search", " AREA::C "], &[&tag_id]),
            // The description is not searched.
            (&["--search", "area 2"], &[]),
            (&["--type", "simple", "--search", "area"], &[]),
            (
                &["--search", &format!("#{column_tag_id}")],
                &[&column_tag_id],
            ),
            // The same value given twice counts once.
            (&["--type", "scoped", "--type", "scoped"], &[&tag_id]),
            (&["--search", ""], &[&tag_id, &column_tag_id]),
        ] {
            let page = agent.ok_p(&[&["tag", "list"], options].concat());
            let ids: Vec<String> = page_ids(&page).iter().map(u64::to_string).collect();
            let found: Vec<&str> = found.iter().map(|id| id.as_str()).collect();
            assert_eq!(ids, found, "{options:?}");
            assert_eq!(page["total"], found.len(), "{options:?}: {page}");
        }
        // FR-TAG-022, FR-ACC-028: the server refuses, naming the field and the value given and
        // stating the values accepted.
        for (noun, option, value, accepted) in [
            ("tag", "--type", "Scoped", "simple, scoped"),
            ("tag", "--type", "", "simple, scoped"),
            ("member", "--role", "Owner", "owner, member, viewer"),
            ("member", "--role", "admin", "owner, member, viewer"),
        ] {
            let problem = sandbox
                .run(&[noun, "list", "--project", PROJECT, option, value])
                .api_refused(2, 400, "VALIDATION_FAILED");
            let error = &problem["errors"][0];
            assert_eq!(
                (&error["field"], &error["value"], &error["code"]),
                (
                    &json!(option.trim_start_matches('-')),
                    &json!(value),
                    &json!("MALFORMED")
                ),
                "{noun}: {problem}"
            );
            let detail = problem["detail"].as_str().expect("a detail");
            assert!(detail.contains(accepted), "{noun}: {problem}");
        }
        for (noun, option, values) in [
            ("tag", "--type", ["simple", "scoped"]),
            ("tag", "--search", ["area", "doing"]),
            ("member", "--role", ["owner", "viewer"]),
            ("member", "--search", ["ana", "bob"]),
            ("audit", "--action", ["create", "delete"]),
            ("audit", "--from", ["2026-01-01", "2026-01-02"]),
            ("board", "--search", ["a", "b"]),
        ] {
            let problem = sandbox
                .run(&[
                    noun,
                    "list",
                    "--project",
                    PROJECT,
                    option,
                    values[0],
                    option,
                    values[1],
                ])
                .api_refused(2, 400, "VALIDATION_FAILED");
            let error = &problem["errors"][0];
            assert_eq!(
                (&error["field"], &error["code"]),
                (
                    &json!(option.trim_start_matches('-')),
                    &json!("SINGLE_VALUE")
                ),
                "{noun}: {problem}"
            );
        }

        // sprint
        let (today, in_two_weeks) = (date(0), date(14));
        let sprint = agent.ok_p(&[
            "sprint",
            "create",
            "--name",
            "S1",
            "--startdt",
            &today,
            "--enddt",
            &in_two_weeks,
        ]);
        let sprint_id = id(&sprint);
        assert_eq!(sprint["state"], "planned");
        assert_eq!(page_ids(&agent.ok_p(&["sprint", "list"])).len(), 1);
        assert_eq!(agent.ok_p(&["sprint", "show", &sprint_id])["name"], "S1");
        let sprint = agent.ok_p(&["sprint", "update", &sprint_id, "--goal", "Ship the CLI"]);
        assert_eq!(sprint["goal"], "Ship the CLI");

        // FR-CLI-027, BR-SPR-004: the filter of the list.
        let by_id = format!("#{sprint_id}");
        for (options, found) in [
            (&["--state", "planned", "--search", " s1 "][..], 1),
            // The same value given twice counts once (FR-SPR-039).
            (
                &[
                    "--state", "planned", "--state", "planned", "--search", "s1", "--search", "s1",
                ],
                1,
            ),
            (&["--state", "active", "--search", "s1"], 0),
            (&["--state", "planned", "--search", "s2"], 0),
            (&["--search", &by_id], 1),
            (&["--search", "#999"], 0),
            (&["--search", "  "], 1),
        ] {
            let page = agent.ok_p(&[&["sprint", "list"], options].concat());
            assert_eq!(page_ids(&page).len(), found, "{options:?}");
            assert_eq!(page["total"], found, "{options:?}: {page}");
        }

        // release
        let release = agent.ok_p(&["release", "create", "--name", "R1", "--plandt", &date(30)]);
        let release_id = id(&release);
        assert!(release["releaseddt"].is_null());
        assert_eq!(page_ids(&agent.ok_p(&["release", "list"])).len(), 1);
        assert_eq!(agent.ok_p(&["release", "show", &release_id])["name"], "R1");
        // FR-CLI-027, BR-REL-003.
        for (options, found) in [
            (&["--state", "unreleased", "--search", "r1"][..], 1),
            (&["--state", "released", "--search", "r1"], 0),
            (&["--search", &format!("#{release_id}")], 1),
        ] {
            let page = agent.ok_p(&[&["release", "list"], options].concat());
            assert_eq!(page_ids(&page).len(), found, "{options:?}");
        }
        // FR-SPR-039, FR-REL-031: the server refuses, naming the field and the value given
        // and stating the states accepted.
        for (noun, state) in [
            ("sprint", "Planned"),
            ("sprint", "unreleased"),
            ("sprint", ""),
            ("release", "Released"),
            ("release", "closed"),
        ] {
            let problem = sandbox
                .run(&[noun, "list", "--project", PROJECT, "--state", state])
                .api_refused(2, 400, "VALIDATION_FAILED");
            let error = &problem["errors"][0];
            assert_eq!(
                (&error["field"], &error["value"]),
                (&json!("state"), &json!(state)),
                "{noun}: {problem}"
            );
            let accepted = match noun {
                "sprint" => "planned, active, closed",
                _ => "unreleased, released",
            };
            let detail = problem["detail"].as_str().expect("a detail");
            assert!(detail.contains(accepted), "{noun}: {problem}");
        }
        for option in ["--state", "--search"] {
            let problem = sandbox
                .run(&[
                    "sprint",
                    "list",
                    "--project",
                    PROJECT,
                    option,
                    "planned",
                    option,
                    "closed",
                ])
                .api_refused(2, 400, "VALIDATION_FAILED");
            let error = &problem["errors"][0];
            assert_eq!(
                (&error["field"], &error["code"]),
                (
                    &json!(option.trim_start_matches('-')),
                    &json!("SINGLE_VALUE")
                ),
                "{problem}"
            );
        }
        let release = agent.ok_p(&["release", "update", &release_id, "--desc", "First"]);
        assert_eq!(release["desc"], "First");

        // wi
        let epic = agent.ok_p(&[
            "wi", "create", "--kind", "epic", "--title", "Epic", "--desc", "e",
        ]);
        let epic_id = id(&epic);
        let feature = agent.ok_p(&[
            "wi", "create", "--kind", "feature", "--title", "Feature", "--desc", "f", "--parent",
            &epic_id,
        ]);
        let feature_id = id(&feature);
        let desc_file = sandbox.scratch().join("story.md");
        std::fs::write(&desc_file, "As an agent, I want a CLI.").expect("write");
        let story = agent.ok_p(&[
            "wi",
            "create",
            "--kind",
            "userstory",
            "--title",
            "Story",
            "--desc-file",
            desc_file.to_str().expect("UTF-8 path"),
            "--parent",
            &feature_id,
            "--sprint",
            &sprint_id,
            "--release",
            &release_id,
            "--planstart",
            &today,
            "--planend",
            &in_two_weeks,
        ]);
        let story_id = id(&story);
        assert_eq!(story["desc"], "As an agent, I want a CLI.");
        assert_eq!(story["parent"], feature["id"]);
        // Bulk assignment (FR-SPR-025…027, FR-REL-022…024, web-api.md W11): out and back in, so
        // the Story keeps its Sprint and Release for the life cycle below.
        let story_n = story["id"].clone();
        let all_changed = |id: &Value| {
            json!({
                "outcome": "all", "changed": [id], "unchanged": [], "replaced_tags": [],
                "refused": [],
            })
        };
        assert_eq!(
            agent.ok_p(&["sprint", "unassign", &sprint_id, "--wi", &story_id]),
            all_changed(&story_n)
        );
        assert_eq!(
            agent.ok_p(&["sprint", "assign", &sprint_id, "--wi", &story_id]),
            all_changed(&story_n)
        );
        assert_eq!(
            agent.ok_p(&["release", "unassign", &release_id, "--wi", &story_id]),
            all_changed(&story_n)
        );
        assert_eq!(
            agent.ok_p(&["release", "assign", &release_id, "--wi", &story_id]),
            all_changed(&story_n)
        );
        let issue = agent.ok_p(&[
            "wi", "create", "--kind", "issue", "--title", "Issue", "--desc", "i",
        ]);
        let issue_id = id(&issue);
        assert_eq!(page_ids(&agent.ok_p(&["wi", "list"])).len(), 4);
        assert_eq!(
            page_ids(
                &sandbox
                    .run(&["wi", "list", "--project", PROJECT, "--parent", &feature_id])
                    .success()
            ),
            [story["id"].as_u64().expect("id")]
        );
        assert_eq!(
            page_ids(
                &sandbox
                    .run(&["wi", "list", "--project", PROJECT, "--sprint", &sprint_id])
                    .success()
            )
            .len(),
            1
        );
        let detail = agent.ok_p(&["wi", "show", &story_id]);
        assert!(detail["tags"].is_array() && detail["blocked_by"].is_array());
        let detail = agent.ok_p(&[
            "wi",
            "update",
            &story_id,
            "--title",
            "Story 2",
            "--clear-planend",
        ]);
        assert_eq!(detail["title"], "Story 2");
        assert!(detail["planend"].is_null());
        // C23: assign the story to its owner (an owner can be assigned, FR-WI-030), then
        // unassign it; both print the Work Item with its `assignee`.
        let owner_id = owner.to_string();
        let detail = agent.ok_p(&["wi", "assign", &story_id, "--user", &owner_id]);
        assert_eq!(detail["assignee"]["id"], owner, "{detail}");
        let detail = agent.ok_p(&["wi", "unassign", &story_id]);
        assert!(detail["assignee"].is_null(), "{detail}");
        // FR-VIEW-104: the bulk edit, with a change that is already so (FR-VIEW-100).
        let result = agent.ok_p(&["wi", "bulk-edit", "--wi", &story_id, "--clear-assignee"]);
        assert_eq!(result["outcome"], "all", "{result}");
        assert_eq!(result["unchanged"], json!([story_n]), "{result}");
        let detail = agent.ok_p(&["wi", "tag", &story_id, "--tag", &tag_id]);
        assert_eq!(detail["tags"][0]["name"], "area");
        assert_eq!(detail["replaced_tags"], json!([]), "FR-CLI-024");
        // FR-TAG-016, FR-CLI-024: another tag of the name replaces it, and the output names it.
        let area = id(&agent.ok_p(&["tag", "create", "--name", "area"]));
        let detail = agent.ok_p(&["wi", "tag", &story_id, "--tag", "area"]);
        assert_eq!(detail["tags"][0]["id"].to_string(), area, "{detail}");
        assert_eq!(detail["tags"].as_array().map(Vec::len), Some(1));
        assert_eq!(detail["replaced_tags"][0]["value"], "cli", "{detail}");
        assert_eq!(
            agent.ok_p(&["wi", "tag", &story_id, "--tag", &tag_id])["replaced_tags"][0]["id"]
                .to_string(),
            area
        );
        assert_eq!(agent.ok_p(&["tag", "delete", &area]), json!({}));
        let detail = agent.ok_p(&["wi", "untag", &story_id, "--tag", &tag_id]);
        assert_eq!(detail["tags"], json!([]));
        assert_eq!(
            agent.ok_p(&["wi", "block", &issue_id, "--blocked", &story_id]),
            json!({})
        );
        assert_eq!(
            sandbox
                .run(&["wi", "show", "--project", PROJECT, &story_id])
                .success()["blocked_by"],
            json!([issue["id"]])
        );
        // A closing-rule violation through the CLI: exit 6 with the CLS_* code (BR-CLS).
        sandbox
            .run(&["wi", "close", "--project", PROJECT, &story_id])
            .refused(6, "CLS_BLOCKED_BY_OPEN_ISSUE");
        assert_eq!(
            agent.ok_p(&["wi", "unblock", &issue_id, "--blocked", &story_id]),
            json!({})
        );

        // comment
        let comment = agent.ok_p(&[
            "comment", "add", "--wi", &story_id, "--kind", "DECISION", "--text", "Use clap",
        ]);
        let comment_id = id(&comment);
        assert_eq!(comment["author"]["id"], owner);
        assert_eq!(
            page_ids(&agent.ok_p(&["comment", "list", "--wi", &story_id])).len(),
            1
        );
        assert_eq!(
            agent.ok_p(&["comment", "show", &comment_id])["text"],
            "Use clap"
        );
        let comment = agent.ok_p(&["comment", "edit", &comment_id, "--text", "Use clap 4"]);
        assert_eq!(comment["text"], "Use clap 4");
        assert_eq!(agent.ok_p(&["comment", "delete", &comment_id]), json!({}));

        // board
        let board = agent.ok_p(&[
            "board",
            "create",
            "--name",
            "Flow",
            "--column-tag",
            &column_tag_id,
        ]);
        let board_id = id(&board);
        let columns = board["columns"].as_array().expect("columns").clone();
        let kinds: Vec<&str> = columns
            .iter()
            .map(|c| c["kind"].as_str().expect("kind"))
            .collect();
        assert_eq!(kinds, ["open", "tag", "closed"], "{board}");
        let (open_col, tag_col) = (id(&columns[0]), id(&columns[1]));
        assert_eq!(page_ids(&agent.ok_p(&["board", "list"])).len(), 1);
        // FR-CLI-030, BR-KBN-008, FR-KBN-085: by name, not by id, and the filter of the list.
        let second = id(&agent.ok_p(&["board", "create", "--name", "archive"]));
        for (options, found) in [
            (&[][..], &[&second, &board_id][..]),
            (&["--order", "desc"], &[&board_id, &second]),
            (&["--search", " FLO "], &[&board_id]),
            (&["--search", &format!("#{second}")], &[&second]),
            // The tags of the columns are not searched.
            (&["--search", "doing"], &[]),
        ] {
            let page = agent.ok_p(&[&["board", "list"], options].concat());
            let ids: Vec<String> = page_ids(&page).iter().map(u64::to_string).collect();
            let found: Vec<&str> = found.iter().map(|id| id.as_str()).collect();
            assert_eq!(ids, found, "{options:?}");
            assert_eq!(page["total"], found.len(), "{options:?}: {page}");
        }
        agent.ok_p(&["board", "delete", &second]);
        let view = agent.ok_p(&["board", "show", &board_id]);
        assert_eq!(view["columns"].as_array().expect("columns").len(), 3);
        let cards = agent.ok_p(&["board", "cards", &board_id, "--column", &open_col]);
        let open_cards = page_ids(&cards);
        assert_eq!(open_cards.len(), 4, "{cards}");
        // FR-KBN-028, web-api.md W12: the move prints the moved Work Item as `wi show` reads it
        // after the move: the column's tag applied, still open.
        let moved_wi = agent.ok_p(&[
            "board", "move", &board_id, "--wi", &story_id, "--from", &open_col, "--to", &tag_col,
        ]);
        assert_eq!(moved_wi["id"], story["id"], "{moved_wi}");
        assert_eq!(moved_wi["tags"][0]["id"], column_tag["id"], "{moved_wi}");
        assert_eq!(
            moved_wi["tags"].as_array().map(Vec::len),
            Some(1),
            "{moved_wi}"
        );
        assert!(moved_wi["closeddt"].is_null(), "{moved_wi}");
        assert_eq!(
            moved_wi,
            sandbox
                .run(&["wi", "show", "--project", PROJECT, &story_id])
                .success()
        );
        let moved = sandbox
            .run(&[
                "board",
                "cards",
                "--project",
                PROJECT,
                &board_id,
                "--column",
                &tag_col,
            ])
            .success();
        assert_eq!(page_ids(&moved), [story["id"].as_u64().expect("id")]);
        assert_eq!(
            agent.ok_p(&[
                "board", "reorder", &board_id, "--column", &open_col, "--wi", &issue_id, "--wi",
                &epic_id
            ]),
            json!({})
        );
        // C25, FR-KBN-036: set and clear the WIP limit of the tag column; the output is the
        // board as `board list` gives it.
        let limited = agent.ok_p(&[
            "board",
            "wip-limit",
            &board_id,
            "--column",
            &tag_col,
            "--limit",
            "3",
        ]);
        assert!(
            limited["columns"]
                .as_array()
                .expect("columns")
                .iter()
                .any(|c| c["wip_limit"] == 3),
            "{limited}"
        );
        agent.ok_p(&[
            "board",
            "wip-limit",
            &board_id,
            "--column",
            &tag_col,
            "--clear",
        ]);
        let base = view["base"].to_string();
        let board = agent.ok_p(&[
            "board", "update", &board_id, "--name", "Flow 2", "--base", &base,
        ]);
        assert_eq!(board["name"], "Flow 2");
        // FR-KBN-084: one column at a time, without --base; each prints the board.
        let spare = id(&agent.ok_p(&["tag", "create", "--name", "spare"]));
        let added = agent.ok_p(&["board", "add-column", &board_id, "--column-tag", "spare"]);
        let spare_col = id(&added["columns"][2]);
        assert_eq!(added["columns"][2]["tag"]["name"], "spare", "{added}");
        let moved = agent.ok_p(&[
            "board",
            "move-column",
            &board_id,
            "--column",
            &spare_col,
            "--anchor",
            &tag_col,
            "--place",
            "before",
        ]);
        assert_eq!(id(&moved["columns"][1]), spare_col, "{moved}");
        let removed = agent.ok_p(&["board", "remove-column", &board_id, "--column", &spare_col]);
        assert_eq!(removed["base"], board["base"], "{removed}");
        assert_eq!(agent.ok_p(&["tag", "delete", &spare]), json!({}));

        // gantt
        let gantt = agent.ok_p(&["gantt", "show"]);
        assert!(
            gantt["rows"].is_array() && gantt["sprints"].is_array(),
            "{gantt}"
        );
        sandbox
            .run(&[
                "gantt",
                "show",
                "--project",
                PROJECT,
                "--sprint",
                &sprint_id,
            ])
            .success();

        // Life cycle: activate, close and reopen a Work Item, close the Sprint, release.
        assert_eq!(
            agent.ok_p(&["sprint", "activate", &sprint_id])["state"],
            "active"
        );
        let closed = agent.ok_p(&["wi", "close", &story_id]);
        assert!(closed["closeddt"].is_string(), "{closed}");
        let reopened = agent.ok_p(&["wi", "reopen", &story_id]);
        assert!(reopened["closeddt"].is_null(), "{reopened}");
        sandbox
            .run(&["wi", "close", "--project", PROJECT, &story_id])
            .success();
        assert_eq!(
            agent.ok_p(&["sprint", "close", &sprint_id])["state"],
            "closed"
        );
        let released = agent.ok_p(&["release", "release", &release_id, "--releaseddt", &today]);
        assert_eq!(released["releaseddt"], today);
        for (noun, state, found) in [
            ("sprint", "closed", 1),
            ("sprint", "planned", 0),
            ("release", "released", 1),
            ("release", "unreleased", 0),
        ] {
            let page = agent.ok_p(&[noun, "list", "--state", state]);
            assert_eq!(page_ids(&page).len(), found, "{noun} {state}");
        }

        // Deletions.
        let spare = agent.ok_p(&[
            "sprint",
            "create",
            "--name",
            "S2",
            "--startdt",
            &date(20),
            "--enddt",
            &date(30),
        ]);
        assert_eq!(agent.ok_p(&["sprint", "delete", &id(&spare)]), json!({}));
        let spare = agent.ok_p(&["release", "create", "--name", "R2"]);
        assert_eq!(agent.ok_p(&["release", "delete", &id(&spare)]), json!({}));
        assert_eq!(agent.ok_p(&["wi", "delete", &issue_id]), json!({}));
        assert_eq!(agent.ok_p(&["board", "delete", &board_id]), json!({}));
        assert_eq!(agent.ok_p(&["tag", "delete", &tag_id]), json!({}));

        // user
        let owner_s = owner.to_string();
        let user = agent.ok(&["user", "show", &owner_s]);
        assert_eq!(user, json!({ "id": owner, "display": "owner" }));
        let out_file = sandbox.scratch().join("owner.webp");
        let saved = agent.ok(&[
            "user",
            "photo",
            &owner_s,
            "--out",
            out_file.to_str().expect("UTF-8 path"),
        ]);
        assert_eq!(saved["path"], out_file.to_str().expect("UTF-8 path"));
        assert_eq!(std::fs::read(&out_file).expect("photo written"), photo);
        // FR-IDN-032: a user without a photo is IDN_NO_PHOTO, a not-found failure (exit 5).
        let none_file = sandbox.scratch().join("bob.webp");
        let problem = sandbox
            .run(&[
                "user",
                "photo",
                &bob_s,
                "--out",
                none_file.to_str().expect("UTF-8 path"),
            ])
            .api_refused(5, 404, "IDN_NO_PHOTO");
        assert_eq!(problem["requirement"], "FR-IDN-032", "{problem}");
        assert!(!none_file.exists());

        // audit: FR-CLI-003, BR-CLI-001.
        let audit = agent.ok_p(&["audit", "list", "--limit", "200"]);
        let entries = audit["items"].as_array().expect("items");
        assert!(entries.len() >= 20, "{audit}");
        for entry in entries {
            assert_eq!(entry["user"]["id"], owner, "{entry}");
            assert_eq!(entry["deviceid"], device.as_str(), "{entry}");
        }
        let entities: BTreeSet<&str> = entries
            .iter()
            .map(|e| e["entity"].as_str().expect("entity"))
            .collect();
        assert!(entities.len() >= 5, "{entities:?}");
        // FR-CLI-029, BR-AUD-003: the filter; without an order the oldest first.
        let all = page_ids(&audit);
        assert!(all.is_sorted(), "{all:?}");
        let by_tag = format!("#{tag_id}");
        let of = |keep: &dyn Fn(&Value) -> bool| -> Vec<u64> {
            let kept = entries.iter().filter(|entry| keep(entry));
            kept.map(|entry| entry["id"].as_u64().expect("id"))
                .collect()
        };
        let mut reversed = all.clone();
        reversed.reverse();
        for (options, found) in [
            (&["--order", "desc"][..], reversed),
            (&["--action", "delete"], of(&|e| e["action"] == "delete")),
            (&["--search", &by_tag], of(&|e| e["entityid"] == tag["id"])),
            (
                &["--search", &by_tag, "--action", "create"],
                of(&|e| e["entityid"] == tag["id"] && e["action"] == "create"),
            ),
            (&["--from", "2000-01-01", "--to", "9999-12-31"], all.clone()),
            (&["--to", "2000-01-01"], vec![]),
            (&["--search", "no such user"], vec![]),
        ] {
            let page = agent.ok_p(&[&["audit", "list", "--limit", "200"], options].concat());
            assert_eq!(page_ids(&page), found, "{options:?}");
            assert_eq!(page["total"], found.len(), "{options:?}: {page}");
        }
        // The server refuses, naming each field and its value (FR-AUD-024).
        for (options, errors) in [
            (
                &["--action", "Create"][..],
                &[("action", "Create", "MALFORMED")][..],
            ),
            (&["--from", ""], &[("from", "", "MALFORMED")]),
            (
                &["--to", "2026-02-30"],
                &[("to", "2026-02-30", "MALFORMED")],
            ),
            (
                &["--from", "2026-12-30", "--to", "2026-12-29"],
                &[
                    ("from", "2026-12-30", "END_BEFORE_START"),
                    ("to", "2026-12-29", "END_BEFORE_START"),
                ],
            ),
        ] {
            let args = [&["audit", "list", "--project", PROJECT], options].concat();
            let problem = sandbox.run(&args).api_refused(2, 400, "VALIDATION_FAILED");
            let given: Vec<_> = problem["errors"]
                .as_array()
                .expect("errors")
                .iter()
                .map(|e| (e["field"].clone(), e["value"].clone(), e["code"].clone()))
                .collect();
            let expected: Vec<_> = errors
                .iter()
                .map(|(field, value, code)| (json!(field), json!(value), json!(code)))
                .collect();
            assert_eq!(given, expected, "{problem}");
        }

        // auth setup-token: a token for automation on a DEVICE-ID of its own, shown once.
        let (outcome, _, _) =
            server.browser_login(&sandbox, &session, &["auth", "setup-token"], "approve");
        let setup = outcome.success();
        agent.covered.insert("auth setup-token".to_owned());
        assert_eq!(setup["kind"], "setup-token", "{setup}");
        assert!(
            setup["token"]
                .as_str()
                .is_some_and(|t| t.starts_with("plnr_st_"))
        );
        assert_ne!(setup["device_id"], device.as_str());
        // auth logout revokes the stored login token.
        assert_eq!(agent.ok(&["auth", "logout"]), json!({ "revoked": true }));

        // The whole command map was run.
        let expected: BTreeSet<String> = schema["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|c| {
                c["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .map(|s| s.as_str().expect("segment"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let missing: Vec<&String> = expected.difference(&agent.covered).collect();
        assert!(missing.is_empty(), "commands not run: {missing:?}");
        drop(server);
    }

    /// A sandbox holding a fixture `login` token of `user` bound to its DEVICE-ID.
    fn logged_in(server: &mut TestServer, user: u32) -> Sandbox {
        let sandbox = server.sandbox();
        let token = server.insert_login_token(user, &sandbox.device_id());
        let refresh = token.refresh.as_deref().expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, refresh, FUTURE);
        sandbox
    }

    /// One representative refusal per business code family: `CLS_*` → 6, `FORBIDDEN` → 4,
    /// unknown id → 5, validation → 2 (testing.md T3).
    #[test]
    fn one_refusal_per_family() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let viewer = server.insert_user("viewer", false);

        let sandbox = logged_in(&mut server, owner);
        let p = PROJECT;

        // CLS_*: closing an Epic with an open child.
        let epic = sandbox
            .run(&[
                "wi",
                "create",
                "--project",
                p,
                "--kind",
                "epic",
                "--title",
                "E",
                "--desc",
                "e",
            ])
            .success();
        let epic_id = id(&epic);
        sandbox
            .run(&[
                "wi",
                "create",
                "--project",
                p,
                "--kind",
                "feature",
                "--title",
                "F",
                "--desc",
                "f",
                "--parent",
                &epic_id,
            ])
            .success();
        let problem = sandbox
            .run(&["wi", "close", "--project", p, &epic_id])
            .refused(6, "CLS_OPEN_CHILDREN");
        assert_eq!(problem["status"], 409);
        // Other 409 families: a duplicate name.
        sandbox
            .run(&["tag", "create", "--project", p, "--name", "dup"])
            .success();
        sandbox
            .run(&["tag", "create", "--project", p, "--name", "dup"])
            .refused(6, "TAG_DUPLICATE");

        // FORBIDDEN: a viewer's token cannot write: the token has its user's role (FR-AUTH-008).
        let viewer_s = viewer.to_string();
        sandbox
            .run(&[
                "member",
                "add",
                "--project",
                p,
                "--user",
                &viewer_s,
                "--role",
                "viewer",
            ])
            .success();
        let viewer_box = logged_in(&mut server, viewer);
        viewer_box.run(&["wi", "list", "--project", p]).success();
        let problem = viewer_box
            .run(&["tag", "create", "--project", p, "--name", "nope"])
            .refused(4, "FORBIDDEN");
        assert_eq!(problem["status"], 403);

        // Unknown id.
        for args in [
            &["wi", "show", "--project", p, "4242"][..],
            &["tag", "show", "--project", p, "4242"],
            &["sprint", "show", "--project", p, "4242"],
            &["comment", "show", "--project", p, "4242"],
        ] {
            let problem = sandbox.run(args).refused(5, "NOT_FOUND");
            assert_eq!(problem["status"], 404);
        }

        // Validation.
        let problem = sandbox
            .run(&[
                "tag",
                "create",
                "--project",
                p,
                "--name",
                "c",
                "--color",
                "red",
            ])
            .refused(2, "VALIDATION_FAILED");
        assert_eq!(problem["errors"][0]["field"], "color", "{problem}");
        drop(server);
    }

    /// FR-CLI-022, FR-PLT-024, FR-PLT-025, FR-PLT-033 (testing.md, Pagination tests, CLI): with
    /// 120 Work Items, `wi list --limit 50 --offset 100` prints the last 20 and the total 120, an
    /// offset beyond the total succeeds with no item, and `board cards --offset` continues
    /// `board show`; a tag of the second page of 1,000 is resolved by its written form (C17).
    #[test]
    fn fr_cli_022_lists_are_read_by_limit_and_offset() {
        let mut server = TestServer::start();
        let sandbox = server.sandbox();
        let token = server.insert_login_token(server.owner_id, &sandbox.device_id());
        let refresh = token.refresh.as_deref().expect("refresh credential");
        sandbox.store_login(&server.url(), &token.secret, FUTURE, refresh, FUTURE);
        let mut agent = Agent {
            sandbox: &sandbox,
            covered: BTreeSet::new(),
        };
        let interval = |page: &Value| {
            (
                page["total"].as_u64(),
                page["limit"].as_u64(),
                page["offset"].as_u64(),
            )
        };

        let ids: Vec<u64> = (1..=120)
            .map(|n| {
                let title = format!("Item {n}");
                let item = agent.ok_p(&[
                    "wi", "create", "--kind", "task", "--title", &title, "--desc", "d",
                ]);
                item["id"].as_u64().expect("id")
            })
            .collect();
        let page = agent.ok_p(&["wi", "list"]);
        assert_eq!(page_ids(&page), ids[..100]);
        assert_eq!(interval(&page), (Some(120), Some(100), Some(0)));
        let page = agent.ok_p(&["wi", "list", "--limit", "50", "--offset", "100"]);
        assert_eq!(page_ids(&page), ids[100..]);
        assert_eq!(interval(&page), (Some(120), Some(50), Some(100)));
        let page = agent.ok_p(&["wi", "list", "--offset", "200"]);
        assert_eq!(page_ids(&page), [0_u64; 0]);
        assert_eq!(interval(&page), (Some(120), Some(100), Some(200)));

        // The pages of the open column hold every card once, in the order of `board show`.
        let board = agent.ok_p(&["board", "create", "--name", "Flow"]);
        let (board_id, open) = (id(&board), id(&board["columns"][0]));
        let view = agent.ok_p(&["board", "show", &board_id]);
        let first = &view["columns"][0];
        assert_eq!(first["count"], 120, "{first}");
        assert_eq!(interval(&first["cards"]), (Some(120), Some(50), Some(0)));
        let mut cards = page_ids(&first["cards"]);
        for offset in ["50", "100"] {
            let page = agent.ok_p(&[
                "board", "cards", &board_id, "--column", &open, "--offset", offset,
            ]);
            assert_eq!(page["total"], 120, "{offset}");
            cards.extend(page_ids(&page));
        }
        assert_eq!(cards.len(), 120);
        cards.sort_unstable();
        assert_eq!(cards, ids);

        // 1,001 tags: the last one is alone on the second page of the listing.
        for n in 1..=1_001 {
            agent.ok_p(&["tag", "create", "--name", &format!("t{n}")]);
        }
        let item = agent.ok_p(&["wi", "tag", &ids[0].to_string(), "--tag", "t1001"]);
        assert_eq!(item["tags"][0]["name"], "t1001", "{item}");
    }
}
