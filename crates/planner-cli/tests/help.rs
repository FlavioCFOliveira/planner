//! Smoke test: the `planner` binary runs without a server (Linux, macOS and Windows).

use assert_cmd::Command;

#[test]
fn help_exits_zero() {
    Command::new(env!("CARGO_BIN_EXE_planner"))
        .arg("--help")
        .assert()
        .success();
}

/// cli.md C15: an unknown `wi list --kind` or `--state`, and a bulk command without `--wi`, are
/// refused before any request: one `USAGE` problem on stderr naming the value, exit 2, nothing
/// on stdout. No server URL is configured, so a request would fail differently.
#[test]
fn invalid_list_filters_and_missing_wi_are_usage_errors() {
    for (args, named) in [
        (
            &["wi", "list", "--project", "p1", "--kind", "story"][..],
            "'story'",
        ),
        (
            &["wi", "list", "--project", "p1", "--state", "done"],
            "'done'",
        ),
        (&["sprint", "assign", "--project", "p1", "4"], "--wi"),
        (&["release", "unassign", "--project", "p1", "4"], "--wi"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_planner"))
            .args(args)
            .env_remove("PLANNER_SERVER_URL")
            .env_remove("PLANNER_TOKEN")
            .output()
            .expect("run planner");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "", "{args:?}");
        let problem: serde_json::Value = serde_json::from_slice(&out.stderr)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)));
        assert_eq!(problem["code"], "USAGE", "{args:?}");
        assert!(
            problem["detail"]
                .as_str()
                .unwrap_or_default()
                .contains(named),
            "{args:?}: {problem}"
        );
    }
}

/// Runs `planner <args>` with no server URL and no token; returns exit code, stdout, stderr.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_planner"))
        .args(args)
        .env_remove("PLANNER_SERVER_URL")
        .env_remove("PLANNER_TOKEN")
        .output()
        .expect("run planner");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The `detail` of the one USAGE problem of an invalid invocation (exit 2, nothing on stdout).
fn usage_detail(args: &[&str]) -> String {
    let (code, stdout, stderr) = run(args);
    assert_eq!(code, Some(2), "{args:?}: {stderr}");
    assert_eq!(stdout, "", "{args:?}");
    let problem: serde_json::Value =
        serde_json::from_str(&stderr).unwrap_or_else(|e| panic!("{args:?}: {e}: {stderr}"));
    assert_eq!(problem["code"], "USAGE", "{args:?}");
    assert!(problem.get("status").is_none(), "{args:?}");
    problem["detail"].as_str().unwrap_or_default().to_owned()
}

/// The text of `planner <args> --help`.
fn help(args: &[&str]) -> String {
    let mut all = args.to_vec();
    all.push("--help");
    let (code, stdout, _) = run(&all);
    assert_eq!(code, Some(0), "{args:?}");
    stdout
}

/// NFR-USE-003, cli.md Usage failures item 3: a positional argument given as an option names
/// the positional and the correct form, and no `-- --user` tip.
#[test]
fn nfr_use_003_positional_given_as_option() {
    for (args, expected) in [
        (
            &["user", "show", "--user", "35"][..],
            "<USER> is a positional argument, not an option; run: planner user show 35; see \
             planner user show --help",
        ),
        (
            &["user", "show", "--user=35"],
            "<USER> is a positional argument, not an option; run: planner user show 35; see \
             planner user show --help",
        ),
        (
            &["user", "photo", "--user", "35", "--out", "f.webp"],
            "<USER> is a positional argument, not an option; run: planner user photo 35 --out \
             f.webp; see planner user photo --help",
        ),
        (
            &["wi", "show", "--project", "p1", "--id", "5"],
            "<ID> is a positional argument, not an option; run: planner wi show 5 --project p1; \
             see planner wi show --help",
        ),
    ] {
        let detail = usage_detail(args);
        assert_eq!(detail, expected, "{args:?}");
        assert!(!detail.contains("-- --"), "{detail}");
    }
}

/// NFR-USE-003 item 3: the group name (and `<group>-id`) of the command's first positional, and
/// the value name with `-` for `_`, are recognised as the positional too.
#[test]
fn nfr_use_003_group_name_and_value_name_aliases_of_a_positional() {
    for (args, expected) in [
        (
            &["sprint", "close", "--sprint", "9", "--project", "p1"][..],
            "<ID> is a positional argument, not an option; run: planner sprint close 9 \
             --project p1; see planner sprint close --help",
        ),
        (
            &["board", "show", "--board", "5", "--project", "p1"],
            "<ID> is a positional argument, not an option; run: planner board show 5 --project \
             p1; see planner board show --help",
        ),
        (
            &["release", "show", "--project", "p1", "--release=3"],
            "<ID> is a positional argument, not an option; run: planner release show 3 \
             --project p1; see planner release show --help",
        ),
        (
            &[
                "release",
                "assign",
                "--release",
                "3",
                "--project",
                "p1",
                "--wi",
                "8",
            ],
            "<ID> is a positional argument, not an option; run: planner release assign 3 \
             --project p1 --wi 8; see planner release assign --help",
        ),
        (
            &["wi", "close", "--wi", "12", "--project", "p1"],
            "<ID> is a positional argument, not an option; run: planner wi close 12 --project \
             p1; see planner wi close --help",
        ),
        (
            &["wi", "show", "--wi-id", "12", "--project", "p1"],
            "<ID> is a positional argument, not an option; run: planner wi show 12 --project \
             p1; see planner wi show --help",
        ),
        (
            &[
                "wi",
                "block",
                "--issue-id",
                "28",
                "--blocked",
                "3",
                "--project",
                "p1",
            ],
            "<ISSUE_ID> is a positional argument, not an option; run: planner wi block 28 \
             --blocked 3 --project p1; see planner wi block --help",
        ),
        (
            &[
                "wi",
                "unblock",
                "--issue",
                "28",
                "--blocked",
                "3",
                "--project",
                "p1",
            ],
            "<ISSUE_ID> is a positional argument, not an option; run: planner wi unblock 28 \
             --blocked 3 --project p1; see planner wi unblock --help",
        ),
        (
            &["comment", "show", "--comment", "4", "--project", "p1"],
            "<ID> is a positional argument, not an option; run: planner comment show 4 \
             --project p1; see planner comment show --help",
        ),
    ] {
        let detail = usage_detail(args);
        assert_eq!(detail, expected, "{args:?}");
    }
}

/// NFR-USE-003: an unknown option that is no positional keeps clap's sentence, without the tip
/// to pass it after `--`; the name of another group is no alias.
#[test]
fn unknown_option_never_suggests_double_dash() {
    for args in [
        &["wi", "close", "--bogus", "1", "--project", "p1"][..],
        &["wi", "close", "--sprint", "9", "--project", "p1"],
        &["sprint", "close", "--bogus"],
    ] {
        let detail = usage_detail(args);
        assert!(
            detail.starts_with("unexpected argument '--"),
            "{args:?}: {detail}"
        );
        assert!(!detail.contains("-- --"), "{args:?}: {detail}");
        assert!(!detail.contains("as a value"), "{args:?}: {detail}");
    }
}

/// NFR-USE-003: a negative number given to a numeric option or positional reaches its parser,
/// whose failure names the range, as for `--limit -1`.
#[test]
fn negative_numbers_get_the_argument_message() {
    for (args, expected) in [
        (
            &["wi", "list", "--project", "p1", "--offset", "-1"][..],
            "invalid value '-1' for '--offset <N>': expected an offset: a whole number of at \
             least 0 (default 0)",
        ),
        (
            &["wi", "list", "--project", "p1", "--limit", "-1"],
            "invalid value '-1' for '--limit <N>': expected a page size: a whole number from 1 \
             to 200",
        ),
        (
            &["board", "cards", "1", "--project", "p1", "--column", "-2"],
            "invalid value '-2' for '--column <ID>': expected a board column id",
        ),
        (
            &[
                "board",
                "cards",
                "1",
                "--project",
                "p1",
                "--column",
                "2",
                "--offset",
                "-3",
            ],
            "invalid value '-3' for '--offset <N>': expected an offset",
        ),
        (
            &["wi", "show", "-1", "--project", "p1"],
            "invalid value '-1' for '<ID>': expected a Work Item id",
        ),
        (
            &["sprint", "assign", "4", "--project", "p1", "--wi", "-5"],
            "invalid value '-5' for '--wi <ID>': expected a Work Item id",
        ),
    ] {
        let detail = usage_detail(args);
        assert!(detail.starts_with(expected), "{args:?}: {detail}");
        assert!(
            !detail.contains("unexpected argument"),
            "{args:?}: {detail}"
        );
    }
}

/// The help of `user photo` shows its own example, not that of `user show`; that of `board
/// reorder` maps the field `wiid` of its refusals to --wi.
#[test]
fn user_photo_and_board_reorder_help() {
    let photo = help(&["user", "photo"]);
    assert!(
        photo.contains("`planner user photo 35 --out photo.webp`"),
        "{photo}"
    );
    assert!(!photo.contains("planner user show 35"), "{photo}");
    let show = help(&["user", "show"]);
    assert!(show.contains("`planner user show 35`"), "{show}");
    let reorder = help(&["board", "reorder"]);
    assert!(reorder.contains("field `wiid` means --wi"), "{reorder}");
}

/// A value of the wrong letter case names the value as it must be written; the values stay
/// upper case only (FR-CMT-003).
#[test]
fn comment_kind_in_the_wrong_case_names_the_upper_case_value() {
    let detail = usage_detail(&[
        "comment",
        "add",
        "--project",
        "p1",
        "--wi",
        "1",
        "--kind",
        "decision",
        "--text",
        "x",
    ]);
    assert!(detail.contains("[possible values: HYPOTHESIS"), "{detail}");
    assert!(
        detail.contains("values are case-sensitive: write 'DECISION', not 'decision'"),
        "{detail}"
    );
    assert!(
        detail.ends_with("; see planner comment add --help"),
        "{detail}"
    );
}

/// A negative `--limit` gets the page-size message, not an unexpected argument.
#[test]
fn negative_limit_gets_the_page_size_message() {
    for args in [
        &["wi", "list", "--project", "p1", "--limit", "-1"][..],
        &["project", "list", "--limit", "-1"],
        &[
            "board",
            "cards",
            "--project",
            "p1",
            "1",
            "--column",
            "2",
            "--limit",
            "-3",
        ],
    ] {
        let detail = usage_detail(args);
        assert!(
            detail.contains("expected a page size: a whole number from 1 to 200"),
            "{args:?}: {detail}"
        );
        assert!(!detail.contains("unexpected argument"), "{detail}");
    }
}

/// FR-CLI-022 (cli.md, Command map): the cursor option does not exist, on any paged list; the
/// help of each states `--limit` and `--offset` with their defaults.
#[test]
fn fr_cli_022_after_is_an_unknown_option_and_the_help_states_the_interval() {
    for path in [
        &["project", "list"][..],
        &["member", "list"],
        &["wi", "list"],
        &["comment", "list"],
        &["tag", "list"],
        &["sprint", "list"],
        &["release", "list"],
        &["board", "list"],
        &["board", "cards"],
        &["audit", "list"],
    ] {
        let mut args = path.to_vec();
        args.extend(["--after", "1"]);
        let detail = usage_detail(&args);
        assert!(
            detail.starts_with("unexpected argument '--after'"),
            "{path:?}: {detail}"
        );
        let text = help(path);
        for part in ["--limit <N>", "(default 50)", "--offset <N>", "(default 0)"] {
            assert!(text.contains(part), "{path:?}: {part}: {text}");
        }
        assert!(!text.contains("--after"), "{path:?}: {text}");
    }
    let cards = help(&["board", "cards"]);
    assert!(!cards.contains("--order"), "{cards}");
}

/// The help texts the agent-driven test asked for (FR-SPR-009, FR-REL-005, FR-CLS-002/003/006,
/// FR-KBN-031, FR-WI-014, FR-AUTH-064).
#[test]
fn help_texts_name_the_refusals_and_the_next_command() {
    let top = help(&[]);
    assert!(top.contains("Who am I: `planner auth status`"), "{top}");
    let close = help(&["sprint", "close"]);
    assert!(
        close.contains("planner sprint assign <other-id> --project <p> --wi <id>"),
        "{close}"
    );
    assert!(close.contains("open_items"), "{close}");
    let release = help(&["release", "release"]);
    for text in [
        "REL_OPEN_ITEMS",
        "open_items",
        "planner release assign <other-id> --project <p> --wi <id>",
        "planner release unassign <this-id> --project <p> --wi <id>",
    ] {
        assert!(release.contains(text), "{text}: {release}");
    }
    let reopen = help(&["wi", "reopen"]);
    for text in [
        "CLS_NOT_CLOSED",
        "CLS_PARENT_CLOSED",
        "CLS_BLOCKS_CLOSED_ITEM",
        "CLS_REOPEN_FROZEN",
        "closed_sprint",
        "released_release",
    ] {
        assert!(reopen.contains(text), "{text}: {reopen}");
    }
    let moved = help(&["board", "move"]);
    assert!(moved.contains("NOT_IN_COLUMN"), "{moved}");
    assert!(!moved.contains("that column is `NOT_FOUND`"), "{moved}");
    for verb in ["create", "update"] {
        let text = help(&["wi", verb]);
        assert!(text.contains("FR-WI-014"), "wi {verb}: {text}");
    }
    let status = help(&["auth", "status"]);
    assert!(
        status.contains("DEVICE_ID_INVALID") && status.contains("fix"),
        "{status}"
    );
    // The one failure among unusable credentials, and the two TOKEN_INVALID readings.
    for text in [
        "fails with `DEVICE_ID_MISSING`, exit 8",
        "reported without sending anything: `reason` `TOKEN_INVALID` and `fix`",
        "A well-formed setup token the server refuses is reported with the server's code",
    ] {
        assert!(status.contains(text), "{text}: {status}");
    }
    let show = help(&["user", "show"]);
    assert!(show.contains("<USER>"), "{show}");
}

/// A value that differs from an allowed one only in letter case gets one wording, whichever the
/// argument, in place of clap's "a similar value exists" tip.
#[test]
fn wrong_case_values_get_one_wording() {
    for (args, expected) in [
        (
            &[
                "wi",
                "create",
                "--project",
                "p1",
                "--kind",
                "Task",
                "--title",
                "t",
                "--desc",
                "d",
            ][..],
            "values are case-sensitive: write 'task', not 'Task'",
        ),
        (
            &["wi", "list", "--project", "p1", "--state", "OPEN"],
            "values are case-sensitive: write 'open', not 'OPEN'",
        ),
        (
            &[
                "member",
                "add",
                "--project",
                "p1",
                "--user",
                "3",
                "--role",
                "Owner",
            ],
            "values are case-sensitive: write 'owner', not 'Owner'",
        ),
        (
            &[
                "board",
                "move",
                "1",
                "--project",
                "p1",
                "--wi",
                "2",
                "--to",
                "3",
                "--anchor",
                "4",
                "--place",
                "Before",
            ],
            "values are case-sensitive: write 'before', not 'Before'",
        ),
    ] {
        let detail = usage_detail(args);
        assert!(detail.contains(expected), "{args:?}: {detail}");
        assert!(
            !detail.contains("a similar value exists"),
            "{args:?}: {detail}"
        );
    }
}

/// NFR-USE-003: a repeatable `--wi` shows `--wi <ID>...` in its usage line; several ids in one
/// `--wi` name the repeated form; the help of the bulk commands maps their refusals' field
/// `wiids` to --wi (cli.md, Field names in refusals).
#[test]
fn repeatable_wi_usage_and_errors() {
    for (group, verb) in [
        ("sprint", "assign"),
        ("sprint", "unassign"),
        ("release", "assign"),
        ("release", "unassign"),
        ("board", "reorder"),
    ] {
        let text = help(&[group, verb]);
        let usage = text
            .lines()
            .find(|line| line.starts_with("Usage: "))
            .expect("usage line");
        assert!(usage.contains("--wi <ID>... <ID>"), "{usage}");
        assert!(text.contains("repeat --wi for each"), "{text}");
        if group != "board" {
            assert!(text.contains("API field `wiids`"), "{text}");
        }
        for wi in [
            &["--wi", "39", "31"][..],
            &["--wi", "39,31"],
            &["--wi=39", "31"],
        ] {
            let mut args = vec![group, verb, "4", "--project", "p1"];
            if group == "board" {
                args.extend(["--column", "2"]);
            }
            args.extend(wi);
            let detail = usage_detail(&args);
            assert!(
                detail.contains("repeat --wi for each Work Item: --wi 39 --wi 31"),
                "{args:?}: {detail}"
            );
        }
    }
    // A single --wi keeps one value per occurrence; board move's --wi is not repeatable.
    let usage = help(&["board", "move"]);
    assert!(!usage.contains("--wi <ID>..."), "{usage}");
}

/// FR-ACC-019: `member search` lists every active user, members included.
#[test]
fn member_search_lists_members_too() {
    let text = help(&["member"]);
    assert!(
        text.contains("Search active users (members included)"),
        "{text}"
    );
}
