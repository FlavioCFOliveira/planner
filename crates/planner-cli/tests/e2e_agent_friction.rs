//! The AI-agent frictions F1–F8 through the CLI against the real server (testing.md T3,
//! End-to-end CLI tests, rmp #206 cases): the Work Item list filters (FR-VIEW-028…033), bulk
//! assignment to Sprints and Releases (FR-SPR-025…029, FR-REL-022…026), the card move result
//! and inferred source (FR-KBN-028…030), the board list columns (FR-KBN-027), the audit
//! `changes` (FR-AUD-017…021) and the millisecond date-times (FR-PLT-009, FR-WI-026,
//! FR-AUD-020; web-api.md W10…W15).
//!
//! Linux and macOS (T8): the whole file sits in the module `e2e`, skipped by the filter
//! `--skip e2e::`.

mod support;

#[cfg(any(target_os = "linux", target_os = "macos"))]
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

        /// Creates a Work Item; returns its id.
        #[track_caller]
        fn wi(&self, kind: &str, title: &str, extra: &[&str]) -> u32 {
            let mut args = vec![
                "wi", "create", "--kind", kind, "--title", title, "--desc", "d",
            ];
            args.extend_from_slice(extra);
            id(&self.ok(&args))
        }

        #[track_caller]
        fn show(&self, wi: u32) -> Value {
            self.ok(&["wi", "show", &wi.to_string()])
        }

        #[track_caller]
        fn close(&self, wi: u32) -> Value {
            self.ok(&["wi", "close", &wi.to_string()])
        }

        /// The ids of `wi list <filters…>` (one page of 200).
        #[track_caller]
        fn list(&self, filters: &[&str]) -> Vec<u32> {
            let mut args = vec!["wi", "list", "--limit", "200"];
            args.extend_from_slice(filters);
            ids_of(&self.ok(&args))
        }

        /// The id of the newest audit entry (0 when there is none).
        #[track_caller]
        fn last_audit_id(&self) -> u32 {
            let page = self.ok(&["audit", "list", "--order", "desc", "--limit", "1"]);
            page["items"]
                .as_array()
                .expect("items")
                .first()
                .map_or(0, id)
        }

        /// The audit entries after entry `after`, oldest first (at most 200, the largest page).
        #[track_caller]
        fn audit_after(&self, after: u32) -> Vec<Value> {
            let page = self.ok(&["audit", "list", "--order", "desc", "--limit", "200"]);
            let mut entries = page["items"].as_array().expect("items").clone();
            entries.retain(|entry| id(entry) > after);
            entries.reverse();
            entries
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

    /// `YYYY-MM-DDTHH:MM:SS.sssZ`: the W15 form, exactly three fractional digits.
    #[track_caller]
    fn assert_ms(value: &Value) -> &str {
        let text = value
            .as_str()
            .unwrap_or_else(|| panic!("not a date-time: {value}"));
        let bytes = text.as_bytes();
        assert_eq!(bytes.len(), 24, "{text}");
        assert_eq!(&text[19..20], ".", "{text}");
        assert!(text[20..23].bytes().all(|b| b.is_ascii_digit()), "{text}");
        assert!(text.ends_with('Z'), "{text}");
        text
    }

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

    /// Creates a Sprint over the next two weeks; returns its id.
    fn sprint(agent: &Agent, name: &str) -> u32 {
        id(&agent.ok(&[
            "sprint",
            "create",
            "--name",
            name,
            "--startdt",
            &date(0),
            "--enddt",
            &date(14),
        ]))
    }

    /// FR-VIEW-028…033 (web-api.md W10): `wi list` with `--kind` repeated, `--title` and
    /// `--state`, alone and combined with `--sprint`, `--release` and `--parent`; then the
    /// millisecond date-times of FR-PLT-009 in the CLI's output (W15).
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn wi_list_filters_and_millisecond_date_times() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };

        // FR-VIEW-030: Feature, User Story, Task, Defect; kind userstory and defect.
        let feature = agent.wi("feature", "Login page", &[]);
        let story = agent.wi("userstory", "Password reset", &[]);
        let task = agent.wi("task", "PASSWORD RESET form", &[]);
        let defect = agent.wi("defect", "Versão 2", &[]);
        let defect2 = agent.wi("defect", "Versao 2", &[]);
        assert_eq!(
            agent.list(&["--kind", "userstory", "--kind", "defect"]),
            [story, defect, defect2]
        );
        // A kind given twice counts once.
        assert_eq!(agent.list(&["--kind", "task", "--kind", "task"]), [task]);
        // FR-VIEW-031: case-insensitive, diacritics not ignored, spaces only = no filter.
        assert_eq!(agent.list(&["--title", "password reset"]), [story, task]);
        assert_eq!(agent.list(&["--title", "versao"]), [defect2]);
        let everything = agent.list(&[]);
        assert_eq!(everything, [feature, story, task, defect, defect2]);
        assert_eq!(agent.list(&["--title", "   "]), everything);
        // FR-VIEW-032: open and closed.
        agent.close(task);
        assert_eq!(
            agent.list(&["--state", "open"]),
            [feature, story, defect, defect2]
        );
        assert_eq!(agent.list(&["--state", "closed"]), [task]);
        // FR-VIEW-030, FR-VIEW-032, FR-PLT-024: a bad value is refused by the server, naming it, exit
        // 2 (cli.md, Local validation).
        for (args, field, value, code) in [
            (["--kind", "story"], "kind", "story", "MALFORMED"),
            (["--state", "all"], "state", "all", "MALFORMED"),
            (["--parent", "x"], "parent", "x", "MALFORMED"),
            (["--limit", "0"], "limit", "0", "OUT_OF_RANGE"),
            (["--limit", "1001"], "limit", "1001", "OUT_OF_RANGE"),
            (["--limit", "many"], "limit", "many", "MALFORMED"),
            (["--offset", "-1"], "offset", "-1", "OUT_OF_RANGE"),
            (["--offset", "1.5"], "offset", "1.5", "MALFORMED"),
        ] {
            let problem = agent
                .run(&["wi", "list", args[0], args[1]])
                .refused(2, "VALIDATION_FAILED");
            let error = &problem["errors"][0];
            assert_eq!(
                (&error["field"], &error["value"], &error["code"]),
                (&json!(field), &json!(value), &json!(code)),
                "{problem}"
            );
        }
        // An id of an address that does not parse: exit 2 too.
        agent
            .run(&["wi", "show", "abc"])
            .refused(2, "INVALID_REQUEST");

        // FR-VIEW-033: Sprint S1 with open Task #7, closed Task #8 and open Defect #9, all
        // titled `Reset email`; Sprint S2 with open Task #10 titled `Reset email`.
        let s1 = sprint(&agent, "S1").to_string();
        let s2 = sprint(&agent, "S2").to_string();
        let t7 = agent.wi("task", "Reset email", &["--sprint", &s1]);
        let t8 = agent.wi("task", "Reset email", &["--sprint", &s1]);
        agent.close(t8);
        let d9 = agent.wi("defect", "Reset email", &["--sprint", &s1]);
        let t10 = agent.wi("task", "Reset email", &["--sprint", &s2]);
        assert_eq!(
            agent.list(&[
                "--sprint", &s1, "--kind", "task", "--title", "reset", "--state", "open"
            ]),
            [t7]
        );
        assert_eq!(
            agent.list(&["--sprint", &s1, "--title", "RESET"]),
            [t7, t8, d9]
        );
        assert_eq!(
            agent.list(&["--title", "reset email", "--kind", "task"]),
            [t7, t8, t10]
        );
        // FR-VIEW-029, FR-VIEW-033: User Story #11 with open Task #12, closed Task #13, and
        // open parentless Task #14, all titled `Write tests`.
        let s11 = agent.wi("userstory", "Story", &[]).to_string();
        let t12 = agent.wi("task", "Write tests", &["--parent", &s11]);
        let t13 = agent.wi("task", "Write tests", &["--parent", &s11]);
        agent.close(t13);
        agent.wi("task", "Write tests", &[]);
        assert_eq!(agent.list(&["--parent", &s11, "--state", "open"]), [t12]);
        assert_eq!(
            agent.list(&["--parent", &s11, "--state", "closed", "--title", "write"]),
            [t13]
        );
        // The Release filter combined with kind and state.
        let release = id(&agent.ok(&["release", "create", "--name", "R1"])).to_string();
        let r_task = agent.wi("task", "In release", &["--release", &release]);
        let r_feature = agent.wi("feature", "In release", &["--release", &release]);
        let r_closed = agent.wi("task", "In release", &["--release", &release]);
        agent.close(r_closed);
        assert_eq!(
            agent.list(&["--release", &release, "--kind", "task", "--kind", "feature"]),
            [r_task, r_feature, r_closed]
        );
        assert_eq!(
            agent.list(&["--release", &release, "--kind", "task", "--state", "open"]),
            [r_task]
        );
        // Pagination runs over the filtered rows (web-api.md W3, FR-PLT-025).
        let first = agent.ok(&["wi", "list", "--title", "reset email", "--limit", "2"]);
        assert_eq!(ids_of(&first), [t7, t8]);
        assert_eq!(first["total"], 4, "{first}");
        let second = agent.ok(&[
            "wi",
            "list",
            "--title",
            "reset email",
            "--limit",
            "2",
            "--offset",
            "2",
        ]);
        assert_eq!(ids_of(&second), [d9, t10]);
        assert_eq!(second["total"], 4, "{second}");

        // FR-WI-026, W15: `starteddt` with milliseconds, read back with three digits.
        let timed = agent.ok(&[
            "wi",
            "create",
            "--kind",
            "task",
            "--title",
            "Timed",
            "--desc",
            "t",
            "--starteddt",
            "2026-12-07T09:00:00.250Z",
        ]);
        assert_eq!(timed["starteddt"], "2026-12-07T09:00:00.250Z", "{timed}");
        let timed_id = id(&timed);
        let timed_s = timed_id.to_string();
        assert_eq!(
            agent.show(timed_id)["starteddt"],
            "2026-12-07T09:00:00.250Z"
        );
        for (input, stored) in [
            ("2026-12-07T09:00:01.25Z", "2026-12-07T09:00:01.250Z"),
            ("2026-12-07T09:00:02Z", "2026-12-07T09:00:02.000Z"),
        ] {
            let updated = agent.ok(&["wi", "update", &timed_s, "--starteddt", input]);
            assert_eq!(updated["starteddt"], stored, "{input}");
        }
        let problem = agent
            .run(&[
                "wi",
                "update",
                &timed_s,
                "--starteddt",
                "2026-12-07T09:00:00.2501Z",
            ])
            .refused(2, "VALIDATION_FAILED");
        assert_eq!(
            problem["errors"],
            json!([{"field": "starteddt", "code": "MALFORMED", "requirement": "FR-WI-026"}]),
            "no value is truncated"
        );
        // A Task and its User Story closed one after the other: increasing `closeddt` and audit
        // `createddt`, each with three fractional digits, so the text order is the time order.
        let parent = agent.wi("userstory", "Closing", &[]);
        let child = agent.wi("task", "Closing", &["--parent", &parent.to_string()]);
        let before = agent.last_audit_id();
        let child_closed = agent.close(child);
        let parent_closed = agent.close(parent);
        let (c, p) = (
            assert_ms(&child_closed["closeddt"]).to_owned(),
            assert_ms(&parent_closed["closeddt"]).to_owned(),
        );
        assert!(p > c, "the Story's {p} after the Task's {c}");
        assert_eq!(agent.show(parent)["closeddt"], p.as_str());
        let entries = agent.audit_after(before);
        assert_eq!(entries.len(), 2, "{entries:?}");
        let (e0, e1) = (
            assert_ms(&entries[0]["createddt"]),
            assert_ms(&entries[1]["createddt"]),
        );
        assert_eq!(entries[0]["entityid"], child);
        assert_eq!(entries[1]["entityid"], parent);
        assert!(e1 > e0, "{e1} after {e0}");
        assert_eq!(e0, c, "the entry carries the close instant");
        assert_eq!(
            entries[0]["changes"],
            json!([{"field": "closeddt", "before": null, "after": c}])
        );
        drop(server);
    }

    /// FR-SPR-025…029 and FR-REL-022…026 (web-api.md W11) through `sprint assign|unassign` and
    /// `release assign|unassign`: the result on stdout when every Work Item is accepted; with one
    /// refused, exit 9 and the same result on stderr, the others being changed all the same
    /// (FR-CLI-025).
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn bulk_assignment_to_sprints_and_releases() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        let s1 = sprint(&agent, "S1");
        let s2 = sprint(&agent, "S2");
        let (s1_s, s2_s) = (s1.to_string(), s2.to_string());
        assert_eq!(agent.ok(&["sprint", "activate", &s2_s])["state"], "active");

        // FR-SPR-025, FR-SPR-028: open Task #4, closed Defect #5, User Story #6 in S1 → S2.
        let t4 = agent.wi("task", "T4", &[]);
        let d5 = agent.wi("defect", "D5", &[]);
        agent.close(d5);
        let u6 = agent.wi("userstory", "U6", &["--sprint", &s1_s]);
        let (t4_s, d5_s, u6_s) = (t4.to_string(), d5.to_string(), u6.to_string());
        let before = agent.last_audit_id();
        assert_eq!(
            agent.ok(&[
                "sprint", "assign", &s2_s, "--wi", &t4_s, "--wi", &d5_s, "--wi", &u6_s,
            ]),
            all_accepted(&json!([t4, d5, u6]), &json!([]))
        );
        for wi in [t4, d5, u6] {
            assert_eq!(agent.show(wi)["sprint"], s2, "#{wi}");
        }
        let entries = agent.audit_after(before);
        let summary: Vec<Value> = entries
            .iter()
            .map(|e| json!([e["action"], e["entity"], e["entityid"], e["changes"]]))
            .collect();
        assert_eq!(
            summary,
            [
                json!(["modify", "workitem", t4, [{"field": "sprint", "before": null, "after": s2}]]),
                json!(["modify", "workitem", d5, [{"field": "sprint", "before": null, "after": s2}]]),
                json!(["modify", "workitem", u6, [{"field": "sprint", "before": s1, "after": s2}]]),
            ]
        );
        // An item already in the target is accepted unchanged and writes no entry.
        let before = agent.last_audit_id();
        assert_eq!(
            agent.ok(&["sprint", "assign", &s2_s, "--wi", &t4_s]),
            all_accepted(&json!([]), &json!([t4]))
        );
        assert_eq!(agent.audit_after(before), Vec::<Value>::new());

        // FR-SPR-011, FR-SPR-027: Feature #7 between two unassigned Tasks: it is refused, and they
        // are assigned.
        let a = agent.wi("task", "A", &[]);
        let f7 = agent.wi("feature", "F7", &[]);
        let b = agent.wi("task", "B", &[]);
        let before = agent.last_audit_id();
        let outcome = agent.run(&[
            "sprint",
            "assign",
            &s2_s,
            "--wi",
            &a.to_string(),
            "--wi",
            &f7.to_string(),
            "--wi",
            &b.to_string(),
        ]);
        let result = outcome.refused(9, "WORK_ITEMS_REFUSED");
        assert!(result.get("status").is_none(), "{result}");
        assert_eq!(result["outcome"], "some", "{result}");
        assert_eq!(result["changed"], json!([a, b]), "{result}");
        assert_eq!(result["unchanged"], json!([]), "{result}");
        assert_eq!(result["refused"].as_array().map(Vec::len), Some(1));
        assert_eq!(result["refused"][0]["id"], f7);
        assert_eq!(result["refused"][0]["code"], "SPR_KIND_NOT_ALLOWED");
        assert_eq!(result["refused"][0]["requirement"], "FR-SPR-011");
        assert_eq!(agent.show(a)["sprint"], s2);
        assert!(agent.show(f7)["sprint"].is_null());
        assert_eq!(agent.show(b)["sprint"], s2);
        assert_eq!(agent.audit_after(before).len(), 2);

        // FR-SPR-026: out of S2: #4 leaves it, #9 in no Sprint is unchanged, and #10 in S1 is refused
        // and stays there; then #5 alone.
        let t9 = agent.wi("task", "T9", &[]);
        let t10 = agent.wi("task", "T10", &["--sprint", &s1_s]);
        let (t9_s, t10_s) = (t9.to_string(), t10.to_string());
        let result = agent
            .run(&[
                "sprint", "unassign", &s2_s, "--wi", &t4_s, "--wi", &t9_s, "--wi", &t10_s,
            ])
            .refused(9, "WORK_ITEMS_REFUSED");
        assert_eq!(result["changed"], json!([t4]), "{result}");
        assert_eq!(result["unchanged"], json!([t9]), "{result}");
        assert_eq!(result["refused"][0]["id"], t10, "{result}");
        assert_eq!(result["refused"][0]["code"], "SPR_NOT_ASSIGNED", "{result}");
        assert_eq!(agent.show(t10)["sprint"], s1);
        assert_eq!(
            agent.ok(&["sprint", "unassign", &s2_s, "--wi", &d5_s]),
            all_accepted(&json!([d5]), &json!([]))
        );
        assert!(agent.show(t4)["sprint"].is_null());
        assert!(agent.show(d5)["sprint"].is_null());

        // FR-REL-022, FR-REL-025: open Feature #2, closed Task #3, User Story #4 in 1.0.0 →
        // 1.1.0.
        let r10 = id(&agent.ok(&["release", "create", "--name", "1.0.0"]));
        let r11 = id(&agent.ok(&["release", "create", "--name", "1.1.0"]));
        let (r10_s, r11_s) = (r10.to_string(), r11.to_string());
        let f2 = agent.wi("feature", "F2", &[]);
        let t3 = agent.wi("task", "T3", &[]);
        agent.close(t3);
        let u4 = agent.wi("userstory", "U4", &["--release", &r10_s]);
        let i6 = agent.wi("issue", "I6", &[]);
        let (f2_s, t3_s, u4_s) = (f2.to_string(), t3.to_string(), u4.to_string());
        // FR-REL-024: with every Work Item refused, nothing changes and the result says so.
        let before = agent.last_audit_id();
        let result = agent
            .run(&["release", "assign", &r11_s, "--wi", &i6.to_string()])
            .refused(9, "WORK_ITEMS_REFUSED");
        assert_eq!(result["outcome"], "none", "{result}");
        assert_eq!(result["refused"][0]["code"], "REL_KIND_NOT_ALLOWED");
        assert_eq!(agent.audit_after(before), Vec::<Value>::new());
        let before = agent.last_audit_id();
        assert_eq!(
            agent.ok(&[
                "release", "assign", &r11_s, "--wi", &f2_s, "--wi", &t3_s, "--wi", &u4_s,
            ]),
            all_accepted(&json!([f2, t3, u4]), &json!([]))
        );
        let changes: Vec<Value> = agent
            .audit_after(before)
            .iter()
            .map(|e| json!([e["entityid"], e["changes"]]))
            .collect();
        assert_eq!(
            changes,
            [
                json!([f2, [{"field": "release", "before": null, "after": r11}]]),
                json!([t3, [{"field": "release", "before": null, "after": r11}]]),
                json!([u4, [{"field": "release", "before": r10, "after": r11}]]),
            ]
        );
        assert_eq!(
            agent.ok(&["release", "assign", &r11_s, "--wi", &u4_s]),
            all_accepted(&json!([]), &json!([u4]))
        );
        // FR-REL-023: one in another Release is refused.
        let result = agent
            .run(&["release", "unassign", &r10_s, "--wi", &u4_s])
            .refused(9, "WORK_ITEMS_REFUSED");
        assert_eq!(result["outcome"], "none", "{result}");
        assert_eq!(result["refused"][0]["code"], "REL_NOT_ASSIGNED");
        assert_eq!(
            agent.ok(&["release", "unassign", &r11_s, "--wi", &t3_s, "--wi", &u4_s]),
            all_accepted(&json!([t3, u4]), &json!([]))
        );
        assert!(agent.show(t3)["release"].is_null());
        assert!(agent.show(u4)["release"].is_null());
        assert_eq!(agent.show(f2)["release"], r11);
        drop(server);
    }

    /// FR-VIEW-104, FR-VIEW-105, FR-CLI-024, FR-CLI-025 through `wi bulk-edit`: a user by e-mail
    /// address and a tag by its written form; the tags replaced; exit 0 with the result on stdout,
    /// exit 9 with it on stderr when a Work Item is refused, and the exit code of its class, with
    /// nothing changed, when the whole operation is refused.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn bulk_edit_of_work_items() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        for value in ["1-critica", "2-alta"] {
            agent.ok(&["tag", "create", "--name", "prioridade", "--value", value]);
        }
        let s1 = sprint(&agent, "S1");
        let s1_s = s1.to_string();
        let story = agent.wi("userstory", "US", &[]);
        let task = agent.wi("task", "T", &["--parent", &story.to_string()]);
        let epic = agent.wi("epic", "E", &[]);
        let (story_s, task_s, epic_s) = (story.to_string(), task.to_string(), epic.to_string());
        agent.ok(&["wi", "tag", &task_s, "--tag", "prioridade::1-critica"]);

        let result = agent.ok(&[
            "wi",
            "bulk-edit",
            "--wi",
            &story_s,
            "--wi",
            &task_s,
            "--add-tag",
            "prioridade::2-alta",
            "--assignee",
            &owner.to_string(),
        ]);
        assert_eq!(result["outcome"], "all", "{result}");
        assert_eq!(result["changed"], json!([story, task]), "{result}");
        let replaced = result["replaced_tags"].as_array().expect("replaced_tags");
        assert_eq!(replaced.len(), 1, "{result}");
        assert_eq!(replaced[0]["id"], task);
        assert_eq!(replaced[0]["tags"][0]["value"], "1-critica");
        assert_eq!(agent.show(task)["assignee"]["id"], owner);

        // The parent, named first, closes with its child; the Epic cannot join a Sprint, so none of
        // its changes is made.
        let result = agent
            .run(&[
                "wi",
                "bulk-edit",
                "--wi",
                &story_s,
                "--wi",
                &epic_s,
                "--wi",
                &task_s,
                "--state",
                "closed",
                "--sprint",
                &s1_s,
            ])
            .refused(9, "WORK_ITEMS_REFUSED");
        assert_eq!(result["exit"], 9, "{result}");
        assert_eq!(result["outcome"], "some", "{result}");
        assert_eq!(result["changed"], json!([story, task]), "{result}");
        assert_eq!(result["refused"][0]["id"], epic, "{result}");
        assert!(agent.show(epic)["closeddt"].is_null());
        assert_eq!(
            agent.ok(&[
                "wi",
                "bulk-edit",
                "--wi",
                &task_s,
                "--state",
                "closed",
                "--sprint",
                &s1_s,
            ]),
            all_accepted(&json!([]), &json!([task]))
        );

        let before = agent.last_audit_id();
        let missing = agent
            .run(&["wi", "bulk-edit", "--wi", &epic_s, "--add-tag", "nope"])
            .refused(5, "NOT_FOUND");
        assert_eq!(missing["missing_tags"], json!(["nope"]), "{missing}");
        assert!(
            missing["detail"]
                .as_str()
                .is_some_and(|text| text.contains("planner tag list")),
            "{missing}"
        );
        let missing = agent
            .run(&[
                "wi",
                "bulk-edit",
                "--wi",
                &epic_s,
                "--assignee",
                "no@example.com",
            ])
            .refused(5, "NOT_FOUND");
        assert!(
            missing["detail"]
                .as_str()
                .is_some_and(|text| text.contains("planner member list")),
            "{missing}"
        );
        agent
            .run(&["wi", "bulk-edit", "--wi", &epic_s, "--sprint", "999"])
            .refused(2, "REFERENCE_NOT_FOUND");
        let empty = agent
            .run(&["wi", "bulk-edit", "--wi", &epic_s])
            .refused(2, "VALIDATION_FAILED");
        assert_eq!(empty["errors"][0]["field"], "changes", "{empty}");
        let twice = agent
            .run(&[
                "wi",
                "bulk-edit",
                "--wi",
                &epic_s,
                "--wi",
                &epic_s,
                "--state",
                "closed",
            ])
            .refused(2, "VALIDATION_FAILED");
        assert_eq!(twice["errors"][0]["duplicates"], json!([epic]), "{twice}");
        assert_eq!(agent.audit_after(before), Vec::<Value>::new());
        drop(server);
    }

    /// The result of a bulk operation that accepted every Work Item and replaced no tag.
    fn all_accepted(changed: &Value, unchanged: &Value) -> Value {
        json!({
            "outcome": "all", "changed": changed, "unchanged": unchanged, "replaced_tags": [],
            "refused": [],
        })
    }

    /// FR-KBN-027…030 and FR-AUD-017…021 through the CLI: `board list` columns with the whole
    /// tag; `board move` without `--from` (source inferred from a tag column, from `open`, from
    /// `closed`) printing the moved Work Item as `wi show` reads it; the ambiguous and
    /// not-on-board refusals; the audit `changes` of the move and of an edit, as `audit list`
    /// prints them.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn board_move_list_and_audit_changes() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        let doing = id(&agent.ok(&[
            "tag", "create", "--name", "status", "--value", "doing", "--color", "#1e90ff",
        ]));
        let review = id(&agent.ok(&["tag", "create", "--name", "review"]));
        let (doing_s, review_s) = (doing.to_string(), review.to_string());
        let board = agent.ok(&[
            "board",
            "create",
            "--name",
            "Delivery",
            "--column-tag",
            &doing_s,
            "--column-tag",
            &review_s,
        ]);
        let board_id = id(&board);
        let board_s = board_id.to_string();
        let column_ids: Vec<u32> = board["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .map(id)
            .collect();
        let [open, doing_col, review_col, closed] = column_ids[..] else {
            panic!("four columns: {board}");
        };

        // FR-KBN-027: columns in board order, each tag column with its whole tag; W22: the WIP
        // state of each column (no limit yet).
        let page = agent.ok(&["board", "list"]);
        let doing_tag = json!({"id": doing, "name": "status", "value": "doing", "color": "#1E90FF", "desc": null});
        let review_tag =
            json!({"id": review, "name": "review", "value": null, "color": null, "desc": null});
        assert_eq!(
            page["items"][0]["columns"],
            json!([
                {"id": open, "kind": "open", "tag": null, "wip_limit": null, "wip_exceeded": false},
                {"id": doing_col, "kind": "tag", "tag": doing_tag, "wip_limit": null, "wip_exceeded": false},
                {"id": review_col, "kind": "tag", "tag": review_tag, "wip_limit": null, "wip_exceeded": false},
                {"id": closed, "kind": "closed", "tag": null, "wip_limit": null, "wip_exceeded": false}
            ])
        );

        // FR-KBN-029, FR-KBN-028, FR-AUD-021: #3 tagged `doing` moved to `review` without a
        // source column: `doing` is the source; the output is the Work Item as read after.
        let w3 = agent.wi("task", "W3", &[]);
        let w3_s = w3.to_string();
        agent.ok(&["wi", "tag", &w3_s, "--tag", &doing_s]);
        let before = agent.last_audit_id();
        let moved = agent.ok(&[
            "board",
            "move",
            &board_s,
            "--wi",
            &w3_s,
            "--to",
            &review_col.to_string(),
        ]);
        assert_eq!(moved["id"], w3, "{moved}");
        assert_eq!(moved["tags"], json!([review_tag]), "{moved}");
        assert!(moved["closeddt"].is_null(), "{moved}");
        assert_eq!(moved, agent.show(w3));
        let entries = agent.audit_after(before);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0]["action"], "modify");
        assert_eq!(entries[0]["entity"], "workitem");
        assert_eq!(entries[0]["entityid"], w3);
        assert_eq!(
            entries[0]["changes"],
            json!([
                {"field": "tags", "before": [doing], "after": [review]},
                {"field": "board_column", "board": board_id, "before": doing_col, "after": review_col}
            ])
        );
        assert_ms(&entries[0]["createddt"]);

        // FR-KBN-029, BR-KBN-004: #4 with no column tag: `open` is the source; closed, then
        // back to `open` from `closed` (reopened).
        let w4 = agent.wi("task", "W4", &[]);
        let w4_s = w4.to_string();
        let closed_wi = agent.ok(&[
            "board",
            "move",
            &board_s,
            "--wi",
            &w4_s,
            "--to",
            &closed.to_string(),
        ]);
        let closeddt = assert_ms(&closed_wi["closeddt"]).to_owned();
        assert_eq!(closed_wi, agent.show(w4));
        let before = agent.last_audit_id();
        let reopened = agent.ok(&[
            "board",
            "move",
            &board_s,
            "--wi",
            &w4_s,
            "--to",
            &open.to_string(),
        ]);
        assert!(reopened["closeddt"].is_null(), "{reopened}");
        assert_eq!(reopened, agent.show(w4));
        let entries = agent.audit_after(before);
        assert_eq!(
            entries[0]["changes"],
            json!([
                {"field": "closeddt", "before": closeddt, "after": null},
                {"field": "board_column", "board": board_id, "before": closed, "after": open}
            ])
        );

        // FR-KBN-030: #5 tagged `doing` and `review` moved to `closed` without a source column:
        // exit 6, KBN_SOURCE_AMBIGUOUS naming both columns; nothing changes.
        let w5 = agent.wi("task", "W5", &[]);
        let w5_s = w5.to_string();
        agent.ok(&["wi", "tag", &w5_s, "--tag", &doing_s]);
        agent.ok(&["wi", "tag", &w5_s, "--tag", &review_s]);
        let w5_before = agent.show(w5);
        let before = agent.last_audit_id();
        let problem = agent
            .run(&[
                "board",
                "move",
                &board_s,
                "--wi",
                &w5_s,
                "--to",
                &closed.to_string(),
            ])
            .refused(6, "KBN_SOURCE_AMBIGUOUS");
        assert_eq!(problem["status"], 409, "{problem}");
        assert_eq!(problem["requirement"], "FR-KBN-030", "{problem}");
        assert_eq!(
            problem["columns"],
            json!([
                // Each column in the W13 form, the WIP state included (W22).
                {"id": doing_col, "kind": "tag", "tag": doing_tag, "wip_limit": null, "wip_exceeded": false},
                {"id": review_col, "kind": "tag", "tag": review_tag, "wip_limit": null, "wip_exceeded": false}
            ])
        );
        assert_eq!(agent.show(w5), w5_before, "nothing changed");
        assert_eq!(agent.audit_after(before), Vec::<Value>::new());
        // FR-KBN-030 safeguard: a card in no column of the board (BR-KBN-004 broken by hand).
        server.root_execute(&format!(
            "DELETE FROM planner_{PROJECT}.board_cards WHERE work_item_id = {w3}"
        ));
        let w3_before = agent.show(w3);
        let problem = agent
            .run(&[
                "board",
                "move",
                &board_s,
                "--wi",
                &w3_s,
                "--to",
                &open.to_string(),
            ])
            .refused(6, "KBN_CARD_NOT_ON_BOARD");
        assert_eq!(problem["requirement"], "FR-KBN-030", "{problem}");
        assert_eq!(agent.show(w3), w3_before, "nothing changed");

        // FR-AUD-017…019: a create entry has `changes` null; a title and desc edit lists the
        // title with its values and the desc by name only, and nothing else.
        let before = agent.last_audit_id();
        let w6 = agent.wi("task", "Old title", &[]);
        agent.ok(&[
            "wi",
            "update",
            &w6.to_string(),
            "--title",
            "New title",
            "--desc",
            "New text",
        ]);
        agent.ok(&["wi", "update", &w6.to_string(), "--desc", "Newer text"]);
        let entries = agent.audit_after(before);
        let summary: Vec<Value> = entries
            .iter()
            .map(|e| json!([e["action"], e["entityid"], e["changes"]]))
            .collect();
        assert_eq!(
            summary,
            [
                json!(["create", w6, null]),
                json!(["modify", w6, [
                    {"field": "title", "before": "Old title", "after": "New title"},
                    {"field": "desc"}
                ]]),
                json!(["modify", w6, [{"field": "desc"}]]),
            ]
        );
        drop(server);
    }

    /// The names of the tag columns of `board`, in order.
    fn column_names(board: &Value) -> Vec<&str> {
        board["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("no columns: {board}"))
            .iter()
            .filter_map(|column| column["tag"]["name"].as_str())
            .collect()
    }

    /// The id of the column `name` of `board`.
    fn column_id(board: &Value, name: &str) -> String {
        let columns = board["columns"].as_array().expect("columns");
        let column = columns.iter().find(|c| c["tag"]["name"] == name);
        id(column.unwrap_or_else(|| panic!("no column {name}: {board}"))).to_string()
    }

    /// FR-KBN-068, FR-KBN-070, FR-KBN-083, FR-KBN-084: an agent states the board it read; a board
    /// changed meanwhile, or no statement, refuses the update naming the command that reads the
    /// board; a WIP limit is no change; the changes of one column need no statement and keep the
    /// others. Two commands at once: both changes of different columns stay, and of two
    /// replacements from one configuration exactly one applies.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per acceptance criterion"
    )]
    fn board_changes_are_protected() {
        let mut server = TestServer::start();
        let owner = server.owner_id;
        let agent = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        let other = Agent {
            sandbox: logged_in(&mut server, owner),
        };
        for name in ["doing", "review", "qa", "test"] {
            agent.ok(&["tag", "create", "--name", name]);
        }
        let created = agent.ok(&[
            "board",
            "create",
            "--name",
            "Ana's \"flow\"",
            "--column-tag",
            "doing",
            "--column-tag",
            "review",
        ]);
        let board = id(&created).to_string();
        let show = || agent.ok(&["board", "show", &board]);
        let read = show();
        assert_eq!(read["base"], created["base"]);
        assert_eq!(
            agent.ok(&["board", "list"])["items"][0]["base"],
            read["base"]
        );
        let base = |board: &Value| board["base"].to_string();
        let replace = |agent: &Agent, tags: &[&str], base: Option<&str>| {
            let mut args = vec!["board", "update", &board];
            args.extend(tags.iter().flat_map(|tag| ["--column-tag", tag]));
            args.extend(base.iter().flat_map(|base| ["--base", base]));
            agent.run(&args)
        };
        let reads = format!("planner board show {board} --project {PROJECT}");

        // Without --base: exit 2, what is missing and where to read it.
        let problem = replace(&agent, &["qa"], None).refused(2, "VALIDATION_FAILED");
        assert_eq!(
            problem["errors"],
            json!([{"field": "base", "code": "REQUIRED", "requirement": "FR-KBN-083"}])
        );
        let detail = problem["detail"].as_str().expect("detail");
        assert!(
            detail.contains("--base") && detail.contains(&reads),
            "{detail}"
        );
        // What is no configuration is the server's to refuse.
        replace(&agent, &["qa"], Some("x")).refused(2, "INVALID_REQUEST");

        // `test` is added after the agent read the board: refused, and nothing changes.
        other.ok(&["board", "add-column", &board, "--column-tag", "test"]);
        let problem =
            replace(&agent, &["review", "qa"], Some(&base(&read))).refused(6, "KBN_BOARD_CHANGED");
        assert_eq!(
            (&problem["status"], &problem["requirement"]),
            (&json!(409), &json!("FR-KBN-068"))
        );
        let detail = problem["detail"].as_str().expect("detail");
        assert!(
            detail.contains("changed meanwhile") && detail.contains(&reads),
            "{detail}"
        );
        let now = show();
        assert_eq!(column_names(&now), ["doing", "review", "test"]);

        // Read again; a WIP limit set meanwhile is no change of the board.
        let doing = column_id(&now, "doing");
        other.ok(&[
            "board",
            "wip-limit",
            &board,
            "--column",
            &doing,
            "--limit",
            "2",
        ]);
        let saved = replace(&agent, &["review", "doing"], Some(&base(&now))).success();
        assert_eq!(column_names(&saved), ["review", "doing"]);

        // One column at a time, from what was read before: every other change is kept.
        let review = column_id(&saved, "review");
        other.ok(&["board", "add-column", &board, "--column-tag", "qa"]);
        let moved = agent.ok(&[
            "board",
            "move-column",
            &board,
            "--column",
            &doing,
            "--anchor",
            &review,
            "--place",
            "before",
        ]);
        assert_eq!(column_names(&moved), ["doing", "review", "qa"]);
        let qa = column_id(&moved, "qa");
        let removed = agent.ok(&["board", "remove-column", &board, "--column", &qa]);
        assert_eq!(column_names(&removed), ["doing", "review"]);
        let problem = agent
            .run(&["board", "remove-column", &board, "--column", &qa])
            .refused(5, "NOT_FOUND");
        assert_eq!(problem["requirement"], "FR-KBN-070");
        let open = id(&moved["columns"][0]).to_string();
        let problem = agent
            .run(&["board", "remove-column", &board, "--column", &open])
            .refused(2, "VALIDATION_FAILED");
        assert_eq!(problem["errors"][0]["code"], "NOT_SETTABLE");
        agent
            .run(&["board", "add-column", &board, "--column-tag", "doing"])
            .refused(6, "KBN_DUPLICATE_COLUMN");
        // FR-CLI-015.
        let problem = agent
            .run(&["board", "add-column", &board, "--column-tag", "nosuch"])
            .refused(5, "NOT_FOUND");
        let detail = problem["detail"].as_str().expect("detail");
        assert!(detail.contains("planner tag list"), "{detail}");

        // Two commands at once.
        for i in 0..5 {
            let start = base(&show());
            let start = replace(&agent, &["doing", "review"], Some(&start)).success();
            let review = column_id(&start, "review");
            std::thread::scope(|scope| {
                let add = scope
                    .spawn(|| agent.run(&["board", "add-column", &board, "--column-tag", "qa"]));
                let remove = scope
                    .spawn(|| other.run(&["board", "remove-column", &board, "--column", &review]));
                add.join().expect("add").success();
                remove.join().expect("remove").success();
            });
            let now = show();
            assert_eq!(column_names(&now), ["doing", "qa"], "#{i}");
            let start = base(&now);
            let codes = std::thread::scope(|scope| {
                let first = scope.spawn(|| replace(&agent, &["doing"], Some(&start)));
                let second = scope.spawn(|| replace(&other, &["test"], Some(&start)));
                [first, second].map(|run| {
                    let outcome = run.join().expect("update");
                    if outcome.code != 0 {
                        outcome.refused(6, "KBN_BOARD_CHANGED");
                    }
                    outcome.code
                })
            });
            assert!(codes == [0, 6] || codes == [6, 0], "#{i}: {codes:?}");
        }
        drop(server);
    }
}
