//! Smoke test: the `planner` binary runs without a server (Linux, macOS and Windows).

use assert_cmd::Command;

#[test]
fn help_exits_zero() {
    Command::new(env!("CARGO_BIN_EXE_planner"))
        .arg("--help")
        .assert()
        .success();
}

/// cli.md, Local validation: a bulk command without `--wi`, and a value that leaves a request
/// without its address, are refused before any request: one `USAGE` problem on stderr, exit 2,
/// nothing on stdout. No server URL is configured, so a request would fail differently.
#[test]
fn a_command_without_a_required_part_is_a_usage_error() {
    for (args, named) in [
        (&["sprint", "assign", "--project", "p1", "4"][..], "--wi"),
        (&["release", "unassign", "--project", "p1", "4"], "--wi"),
        (
            &["wi", "bulk-edit", "--project", "p1", "--state", "closed"],
            "--wi",
        ),
        (&["wi", "show", "--project", "p1"], "<ID>"),
        (
            &[
                "board",
                "wip-limit",
                "1",
                "--project",
                "p1",
                "--column",
                "2",
            ],
            "--limit",
        ),
    ] {
        let detail = usage_detail(args);
        assert!(detail.contains(named), "{args:?}: {detail}");
    }
}

/// FR-PLT-034, cli.md, Local validation: the CLI refuses no value by itself. Each command goes on to
/// its request, which fails here for want of a server URL (exit 8).
#[test]
fn fr_plt_034_no_value_is_refused_before_the_request() {
    for args in [
        &["wi", "list", "--project", "p1", "--kind", "story"][..],
        &["wi", "list", "--project", "p1", "--state", "OPEN"],
        &["wi", "list", "--project", "p1", "--offset", "-1"],
        &["wi", "list", "--project", "p1", "--limit", "-1"],
        &["wi", "list", "--project", "p1", "--limit", "1001"],
        &["project", "list", "--limit", "x", "--order", "up"],
        &["wi", "show", "-1", "--project", "p1"],
        &["wi", "show", "abc", "--project", "p1"],
        &["sprint", "assign", "4", "--project", "p1", "--wi", "39,31"],
        &["wi", "bulk-edit", "--project", "p1", "--wi", "39"],
        &[
            "wi",
            "bulk-edit",
            "--project",
            "p1",
            "--wi",
            "x",
            "--state",
            "done",
            "--sprint",
            "-1",
        ],
        &["board", "cards", "1", "--project", "p1", "--column", "-2"],
        // FR-KBN-083: that the starting configuration is required is the server's rule.
        &["board", "update", "1", "--project", "p1", "--name", "B"],
        &[
            "board",
            "update",
            "1",
            "--project",
            "p1",
            "--name",
            "B",
            "--base",
            "x",
        ],
        &[
            "board",
            "move-column",
            "1",
            "--project",
            "p1",
            "--column",
            "2",
            "--anchor",
            "x",
            "--place",
            "up",
        ],
        &[
            "board",
            "wip-limit",
            "1",
            "--project",
            "p1",
            "--column",
            "2",
            "--limit",
            "0",
        ],
        &[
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
        ],
        &[
            "member",
            "add",
            "--project",
            "p1",
            "--user",
            "",
            "--role",
            "Owner",
        ],
    ] {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(8), "{args:?}: {stderr}");
        assert_eq!(stdout, "", "{args:?}");
        assert!(stderr.contains("SERVER_URL_MISSING"), "{args:?}: {stderr}");
    }
}

/// Runs `planner <args>` with no server URL, no token and a configuration directory of its own;
/// returns exit code, stdout, stderr.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_planner"))
        .args(args)
        .env("HOME", env!("CARGO_TARGET_TMPDIR"))
        .env_remove("XDG_CONFIG_HOME")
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
        // The cards of a column have a default of their own (FR-PLT-033).
        let default = if path == ["board", "cards"] {
            "from 1 to 1000 (default 50)"
        } else {
            "from 1 to 1000 (default 100)"
        };
        for part in ["--limit <N>", default, "--offset <N>", "(default 0)"] {
            assert!(text.contains(part), "{path:?}: {part}: {text}");
        }
        assert!(!text.contains("--after"), "{path:?}: {text}");
    }
    let cards = help(&["board", "cards"]);
    assert!(!cards.contains("--order"), "{cards}");
}

/// FR-CLI-027: the help of `sprint list` and of `release list` states both filter options, the values
/// of `--state`, how `--search` matches, and that the two combine.
#[test]
fn fr_cli_027_the_help_of_the_planning_lists_states_the_filter() {
    for (noun, states) in [
        ("sprint", &["planned", "active", "closed"][..]),
        ("release", &["unreleased", "released"]),
    ] {
        let text = help(&[noun, "list"]);
        // The help is wrapped: its words are compared.
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for part in [
            "--state <STATE>",
            "--search <TEXT>",
            "whose name contains this text, ignoring letter case but not accents",
            "`#<id>` selects only the",
            "so are two different ones (`SINGLE_VALUE`)",
            "two different texts are refused (`SINGLE_VALUE`)",
            "combine with AND",
        ] {
            assert!(words.contains(part), "{noun}: {part}: {text}");
        }
        for state in states {
            assert!(
                text.contains(&format!("- {state}:")),
                "{noun}: {state}: {text}"
            );
        }
    }
}

/// FR-CLI-028: the help of `tag list` and of `member list` states both filter options, the values of
/// `--type` or `--role`, what `--search` looks in, and the order; that of `member list` and of
/// `member search` tells the two apart.
#[test]
fn fr_cli_028_the_help_of_the_lists_of_tags_and_members_states_the_filter() {
    // The help is wrapped: its words are compared.
    let words = |path: &[&str]| help(path).split_whitespace().collect::<Vec<_>>().join(" ");
    let both = [
        "--search <TEXT>",
        "`#<id>` selects only the",
        "two different texts are refused (`SINGLE_VALUE`)",
        "combine with AND",
    ];
    for (noun, parts) in [
        (
            "tag",
            &[
                "--type <TYPE>",
                "- simple:",
                "- scoped:",
                "whose written form, `name` or `name::value`, contains this text",
                "ignoring letter case",
                "Order by name, then by value, not by id",
            ][..],
        ),
        (
            "member",
            &[
                "--role <ROLE>",
                "- owner:",
                "- member:",
                "- viewer:",
                "whose name to display (`display`) or `email` contains this text",
                "ignoring letter case and accents",
                "unlike the --search of the other lists",
                "Order by name to display, ignoring letter case and accents",
                "`member search` finds those",
            ],
        ),
    ] {
        let text = words(&[noun, "list"]);
        for part in both.iter().chain(parts) {
            assert!(text.contains(part), "{noun}: {part}: {text}");
        }
    }
    let search = words(&["member", "search"]);
    assert!(search.contains("use `member list --search`"), "{search}");
}

/// FR-CLI-030: the help of `project list` and of `board list` states `--search`, that it looks in
/// the name and ignores letter case, `#<id>` for the boards alone, and the order.
#[test]
fn fr_cli_030_the_help_of_the_lists_of_projects_and_boards_states_the_filter() {
    let words = |path: &[&str]| help(path).split_whitespace().collect::<Vec<_>>().join(" ");
    for (noun, parts) in [
        (
            "project",
            [
                "Only projects whose name contains this text, ignoring letter case",
                "`#<id>` has no special meaning",
                "Order by project name: asc, from A to Z, or desc, the exact reverse (default asc)",
            ],
        ),
        (
            "board",
            [
                "Only boards whose name contains this text, ignoring letter case",
                "`#<id>` selects only the board with that id",
                "asc, from A to Z, or desc, the exact reverse (default asc)",
            ],
        ),
    ] {
        let text = words(&[noun, "list"]);
        for part in ["--search <TEXT>", "`SINGLE_VALUE`"].iter().chain(&parts) {
            assert!(text.contains(part), "{noun}: {part}: {text}");
        }
    }
}

/// FR-CLI-029: the help of `audit list` states the four options, the values of `--action`, that both
/// dates are included, the order and what `--search` does.
#[test]
fn fr_cli_029_the_help_of_the_audit_log_states_the_filter() {
    let text = help(&["audit", "list"])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "--action <ACTION>",
        "- create:",
        "- modify:",
        "- delete:",
        "--from <DATE>",
        "Only entries of this day or later: a UTC date YYYY-MM-DD, that day included",
        "--to <DATE>",
        "Only entries of this day or earlier: a UTC date YYYY-MM-DD, that day included in full",
        "--search <TEXT>",
        "whose name to display contains this text, ignoring letter case and accents",
        "the user who performed the operation",
        "`#<id>` selects instead the entries of the objects with that id, whatever their type",
        "combine with AND",
        "Order by entry id: asc, the oldest first, or desc, the newest first (default asc)",
        "the central one is not offered",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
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
        for wi in [&["--wi", "39", "31"][..], &["--wi=39", "31"]] {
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

/// FR-KBN-083, FR-KBN-084: the help of `board update` says where --base comes from, what a refusal
/// asks for, and which commands need none; that of the changes of one column, that they need none.
#[test]
fn board_configuration_help_states_the_base() {
    let update = help(&["board", "update"]);
    for text in [
        "--base <JSON>",
        "planner board show <ID>",
        "KBN_BOARD_CHANGED",
        "decide again",
        "board add-column, board remove-column or board move-column",
    ] {
        assert!(update.contains(text), "{text}: {update}");
    }
    for verb in ["add-column", "remove-column", "move-column"] {
        let text = help(&["board", verb]);
        assert!(text.contains("no --base is needed"), "{verb}: {text}");
        assert!(!text.contains("--base <JSON>"), "{verb}: {text}");
    }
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

/// FR-CLI-026: the help of each bulk command says that Work Items are changed one by one, the exit
/// code of a refused one, what refuses the whole operation, the limit and that what is already so is
/// accepted; the top-level help has the exit code with the others (FR-CLI-016). FR-CLI-024: that of
/// `wi bulk-edit` has the rule of one tag of each name.
#[test]
fn fr_cli_026_the_help_of_the_bulk_commands() {
    let top = help(&[]);
    assert!(top.contains("\n  9  Work Items refused"), "{top}");
    for path in [
        ["wi", "bulk-edit"],
        ["sprint", "assign"],
        ["sprint", "unassign"],
        ["release", "assign"],
        ["release", "unassign"],
    ] {
        let text = help(&path);
        for part in [
            "changed one by one, at most 100",
            "accepted and stays unchanged",
            "exit 9",
            "Refused as a whole",
            "more than 100 (`LIMIT_EXCEEDED`)",
            "`REPEATED`",
        ] {
            assert!(text.contains(part), "{path:?}: {part}: {text}");
        }
        assert!(!text.contains("all-or-nothing"), "{path:?}");
    }
    let edit = help(&["wi", "bulk-edit"]);
    for part in [
        "at most one tag of each name",
        "replaced_tags",
        "`TAG_NAME_CONFLICT`",
        "API field `wiids`",
        "--wi <ID>...",
    ] {
        assert!(edit.contains(part), "{part}: {edit}");
    }
}
