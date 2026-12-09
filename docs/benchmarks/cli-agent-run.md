# CLI agent validation run

Whether an AI agent can operate the `planner` CLI from its machine-readable description alone
(NFR-USE-001, NFR-USE-002; rmp #144). A fresh agent, given only the output of `planner schema`
and ten plain-language tasks, drives the CLI against a seeded server. Every command it issued
and every failure caused by unclear help, schema or output is recorded here; each such finding
is fixed in the help text or the schema, then the run is repeated with a new agent.

Acceptance: the final run completes all ten tasks with no command failure caused by CLI help,
schema or output ambiguity.

## Method

| Item | Value |
|------|-------|
| Driver | A fresh agent with no access to the source code or the documentation: only `schema.json` (the output of `planner schema`) and the task list, and a shell that sources the environment file |
| Server | `planner-server` on 127.0.0.1 over its own `planner-testkit` MariaDB container (not the dev stack), started and seeded by the ignored harness test [`crates/planner-cli/tests/e2e_agent_env.rs`](../../crates/planner-cli/tests/e2e_agent_env.rs) |
| Seed | Project `clie2e`, owned by the driver's user; Epic "Account self-service" > Feature "Password reset"; Issue "Staging database is out of disk space" (tag `area::backend`); tags `doing`, `review`, `area::backend`, `area::frontend`; board "Delivery" with columns open, `doing`, `review`, closed; no Sprint, no Release |
| Credentials | A read+write CLI token of the owner, bound to the environment's DEVICE-ID, given through `PLANNER_SERVER_URL` and `PLANNER_TOKEN` (no token is reproduced here) |
| Machine | Raspberry Pi 5, Debian GNU/Linux 12, kernel 6.12.115+rpt-rpi-2712; rustc 1.100.0 |
| Failure classes | CLI-AMBIGUITY (the help, schema or output misled the agent), BUSINESS-RULE (a refusal the task provoked), AGENT-ERROR (the agent's own mistake) |

## Tasks

The driver acts as the owner of project `clie2e`. Dates are UTC; "today" is today's UTC date.

1. Create a User Story "Reset a forgotten password", with a given description, as a child of
   the Feature "Password reset". Expected: it exists, is open, its parent is the Feature.
2. Create a Task "Add the password reset endpoint", with a given description, as a child of
   the Story. Expected: it exists, is open, its parent is the Story.
3. Create a second Task "Send the password reset e-mail", with a given description, under the
   same Story. Expected: as task 2.
4. Create "Sprint 1" from today to 13 days after today with the goal "Users can reset a
   forgotten password", assign the Story and both Tasks to it, then start it. Expected: the
   Sprint is active and holds the three items.
5. Close the Task "Add the password reset endpoint". Expected: it is closed; the other Task and
   the Story are open.
6. Close the remaining Task, then the Story. Expected: all three closed, the Story after both
   Tasks.
7. On board "Delivery", move the Issue from the open column to the `doing` column. Expected: it
   is in `doing`, not in open; still open; it has the tag `doing` and kept its earlier tag.
8. Close "Sprint 1". Expected: closed.
9. Create Release "1.0.0" with the description "Password reset" and today as planned date,
   assign the Story and both Tasks, release it today. Expected: released today, holding the
   three items.
10. Report the five most recent audit log entries, newest first (id, date-time, action, entity
    kind, entity id). Expected: descending ids; the newest is the modification of Release
    "1.0.0" by task 9.

## Run 1

| Item | Value |
|------|-------|
| Date | 2026-12-04 |
| Code | branch `feature/6-planner-cli-ai-agent-oriented-client-of-the-web-ap`, CLI source of commit `989ca23` (that commit only adds the harness test; the binary was built from the same `src/`) |
| Result | All 10 tasks completed; about 33 `planner` invocations; 0 failures of any class. The driver never needed `--help`: the schema was enough. |

### Commands

Every command exited 0. `--project clie2e` is on every command and omitted below.

| # | Task | Command | Exit | Result |
|---|------|---------|-----:|--------|
| D1 | discovery | `date -u +%F` | 0 | `2026-12-04` |
| D2 | discovery | `planner wi list` | 0 | items 1 epic, 2 feature "Password reset", 3 issue; `next: null` |
| 1.1 | 1 | `planner wi create --kind userstory --title "Reset a forgotten password" --desc "…" --parent 2` | 0 | Story 4, parent 2, `closeddt: null` |
| 2.1 | 2 | `planner wi create --kind task --title "Add the password reset endpoint" --desc "…" --parent 4` | 0 | Task 5, parent 4 |
| 3.1 | 3 | `planner wi create --kind task --title "Send the password reset e-mail" --desc "…" --parent 4` | 0 | Task 6, parent 4 |
| 3.2 | 3 | `planner wi list --parent 4` | 0 | items 5 and 6, both open |
| 4.1 | 4 | `planner sprint list` | 0 | empty |
| 4.2 | 4 | `planner sprint create --name "Sprint 1" --startdt 2026-12-04 --enddt 2026-12-17 --goal "…"` | 0 | Sprint 1, `state: planned` |
| 4.3–4.5 | 4 | `planner wi update {4,5,6} --sprint 1` (3 calls) | 0 | `sprint: 1` on each |
| 4.6 | 4 | `planner sprint activate 1` | 0 | `state: active` |
| 4.7 | 4 | `planner wi list --sprint 1` | 0 | items 4, 5, 6 |
| 5.1 | 5 | `planner wi close 5` | 0 | `closeddt: 2026-12-04T10:11:45Z` |
| 5.2 | 5 | `planner wi show 4`, `planner wi show 6` | 0 | both `closeddt: null` |
| 6.1 | 6 | `planner wi close 6` | 0 | `closeddt: 2026-12-04T10:11:48Z` |
| 6.2 | 6 | `planner wi close 4` | 0 | `closeddt: 2026-12-04T10:11:48Z` |
| 7.1 | 7 | `planner board list` | 0 | board 1 "Delivery", columns `1 open`, `2 tag:1`, `3 tag:2`, `4 closed` |
| 7.2 | 7 | `planner tag list` | 0 | tag 1 `doing`, 2 `review`, 3 `area=backend`, 4 `area=frontend` |
| 7.3 | 7 | `planner wi show 3` | 0 | tags `[area=backend]`, open |
| 7.4 | 7 | `planner board move 1 --wi 3 --from 1 --to 2` | 0 | `{}` |
| 7.5 | 7 | `planner board show 1` | 0 | open [1, 2]; `doing` [3]; `review` []; closed [5, 6, 4] |
| 7.6 | 7 | `planner wi show 3` | 0 | open; tags `doing`, `area=backend` |
| 8.1 | 8 | `planner sprint close 1` | 0 | `state: closed` |
| 9.1 | 9 | `planner release list` | 0 | empty |
| 9.2 | 9 | `planner release create --name 1.0.0 --desc "Password reset" --plandt 2026-12-04` | 0 | Release 1, `releaseddt: null` |
| 9.3–9.5 | 9 | `planner wi update {4,5,6} --release 1` (3 calls) | 0 | `release: 1` on each |
| 9.6 | 9 | `planner release release 1 --releaseddt 2026-12-04` | 0 | `releaseddt: 2026-12-04` |
| 9.7 | 9 | `planner wi list --release 1` | 0 | items 4, 5, 6 |
| 10.1 | 10 | `planner audit list --order desc --limit 5` | 0 | ids 28 to 24, `next: 24` |
| 10.2 | 10 | `planner audit list --limit 50`, `planner sprint show 1`, `planner release show 1` | 0 | full log 1 to 28; Sprint closed; Release released 2026-12-04 |

Task 10 answer: 28 `modify release 1` (2026-12-04T10:12:09Z), 27 `modify workitem 6`, 26 `modify
workitem 5`, 25 `modify workitem 4` (all 10:12:06Z), 24 `create release 1` (10:12:03Z).

### Summary

| Task | Done | Commands | Failures |
|-----:|------|---------:|----------|
| 1 | yes | 1 (+1 shared discovery) | none |
| 2 | yes | 1 | none |
| 3 | yes | 2 | none |
| 4 | yes | 7 | none |
| 5 | yes | 3 | none |
| 6 | yes | 2 (+ audit order check in task 10) | none |
| 7 | yes | 6 | none |
| 8 | yes | 1 | none |
| 9 | yes | 7 | none |
| 10 | yes | 2 (+2 final shows) | none |

### Findings

No command failed. The findings are hesitations (the agent paused or had to reason around the
description) and friction (extra calls the CLI or API made necessary).

| Id | Class | Finding |
|----|-------|---------|
| A1 | CLI-AMBIGUITY (hesitation) | The schema listed each command's problem codes by name only. Before task 9 the agent could not tell whether `REL_ASSIGNMENT_FROZEN` or `SPR_ASSIGNMENT_FROZEN` would refuse assigning closed Work Items, or items of a closed Sprint, to a Release. |
| A2 | CLI-AMBIGUITY (hesitation) | The `board move` purpose did not state the move's effects (target column tag applied, source column tag removed, closing and reopening on the closed column, other tags kept), nor that it prints `{}`. Before task 7 the agent could not predict whether the Issue would keep its `area::backend` tag. |
| A3 | CLI-AMBIGUITY (hesitation) | `wi create` makes a description mandatory only through `groups: exactly_one` (`--desc` or `--desc-file`), while each argument says `required: false`; easy to miss. |
| A4 | CLI-AMBIGUITY (hesitation) | Naming: the task says "start" a Sprint, the verb is `activate` (also friction F2); the Story kind value is `userstory`, not `story`. Both were resolved from the schema. |
| F1 | Friction | `wi list` has no filter by kind, title or state: finding "Password reset" means listing every Work Item. |
| F2 | Friction | `sprint activate` is not found by the keyword "start" (see A4). |
| F3 | Friction | Assigning N Work Items to a Sprint or a Release takes N `wi update` calls (tasks 4 and 9: 3 calls each). |
| F4 | Friction | `closeddt` has second resolution: Task 6 and Story 4 closed in the same second, so "the Story was closed after both Tasks" could only be checked from the audit log order. |
| F5 | Friction | `board list` columns carry the tag id only, so finding the `doing` column needed `tag list` too; that `board show` carries the whole Tag was not said. |
| F6 | Friction | `board move` prints `{}`: verifying the move took two more calls. |
| F7 | Friction | Audit entries do not say what changed (close, assignment, tag): many entries read `modify workitem N`. |

### Fixed

| Finding | Commit | Change |
|---------|--------|--------|
| A1 | `1cc8281` | `planner schema` gains `api_codes`: for every server code a command can return, its HTTP status, exit code, requirement and a one-line meaning (from web-api.md and architecture.md, Messages); `local_codes` and `field_codes` entries gain a `meaning`. Per-command `codes` stay references into it; unit tests check that every referenced code is catalogued and every catalogued code referenced. |
| A3 | `1cc8281` | Each argument of an `exactly_one` group carries `required_one_of` (the group's arguments), the help of each says "Required: give this or …" (`wi create --desc/--desc-file`, `comment add` and `comment edit --text/--text-file`, `project update --desc/--clear-desc`), and `conventions.groups` explains the group rules. |
| A2 | `33eaeae` | The `board move` purpose states the move rules (FR-KBN-007 to FR-KBN-014, FR-KBN-019, BR-KBN-003), the `--anchor`/`--place` placement (FR-KBN-021, FR-KBN-026), and that it prints `{}`, to be checked with `wi show` or `board show`. |
| A4, F2 | `33eaeae` | The `sprint activate` purpose says planned to active (FR-SPR-007) and that no other command starts a Sprint. Each `wi --kind` value description opens with the type's name (`userstory`: "User Story: …"). No alias was added. |
| F5 (documentation) | `33eaeae` | The `board list` purpose and the `BoardColumn` shape say a listed column holds only its tag id, whose name and value are in `board show` or `tag show`; the `board show` purpose says its columns carry the whole Tag. |

### Deferred: API and specification suggestions for the user

These need a change to the WEB API or the functional specification, outside the CLI's help and
schema; none caused a failure.

| Finding | Suggestion |
|---------|------------|
| F1 | `wi list` filters by kind, by title (text search) and by state (open or closed). |
| F3 | Bulk assignment to a Sprint or a Release: several Work Item ids in one request. |
| F4 | Sub-second `closeddt`, or another way to order closes made in the same second. |
| F5 (API) | Embed the tag's name and value in the columns of `board list`. |
| F6 | `board move` returns the moved card (with its tags) instead of an empty body. |
| F7 | Audit entries carry a summary of what changed. |

## Run 2

| Item | Value |
|------|-------|
| Date | 2026-12-06 |
| Code | branch `feature/6-planner-cli-ai-agent-oriented-client-of-the-web-ap`, CLI binary built on 2026-12-04 at 16:25 UTC from the tree at commit `96312a1` (the last commit touching `crates/planner-cli/src` is `d9fa4fe`); the binary given to the driver is byte-identical (`cmp`) to `target/debug/planner` |
| Credentials | A setup token of the owner, given through `PLANNER_SERVER_URL`, `PLANNER_TOKEN` and `PLANNER_DEVICE_ID` (`auth status` reports `kind: setup-token`); no token is reproduced here |
| Result | All 10 tasks completed; 35 `planner` invocations; 0 command failures; 1 AGENT-ERROR (a breach of the run rules, not a CLI failure). The driver never needed `--help`: the schema was enough. |

### Changes since run 1

- The run 1 fixes A1 to A4 (with F2 and the F5 documentation): the `api_codes` catalogue with a
  meaning per code, `required_one_of` on `exactly_one` groups, the `board move` rules and its
  `{}` output, the `sprint activate` purpose, the `wi --kind` value names, and the `board list`
  column documentation (commits `1cc8281`, `33eaeae`).
- The Claude-Code-style login: the CLI authenticates by a setup token through `PLANNER_TOKEN`
  together with `PLANNER_DEVICE_ID` instead of a CLI token bound to a DEVICE-ID (rmp #204).
- `planner schema` describes 61 commands.

### Commands

Every command exited 0. `--project clie2e` is on every project command and omitted below.

| # | Task | Command | Exit | Result |
|---|------|---------|-----:|--------|
| 1 | setup | `planner auth status` | 0 | `kind: setup-token`, `logged_in: true`, user 2 `owner`; `date -u` gives 2026-12-06 |
| 2 | setup | `planner auth status` (re-check after a resume) | 0 | logged in |
| 3 | setup | `planner project list` | 0 | `clie2e`, role `owner` |
| 4 | setup | `planner wi list --limit 200` | 0 | items 1 epic, 2 feature "Password reset" (parent 1), 3 issue |
| 5 | 1 | `planner wi create --kind userstory --title "Reset a forgotten password" --desc "…" --parent 2` | 0 | Story 4, parent 2, `closeddt: null` |
| 6 | 2 | `planner wi create --kind task --title "Add the password reset endpoint" --desc "…" --parent 4` | 0 | Task 5, parent 4 |
| 7 | 3 | `planner wi create --kind task --title "Send the password reset e-mail" --desc "…" --parent 4` | 0 | Task 6, parent 4 |
| 8 | 2, 3 | `planner wi list --parent 4` | 0 | items 5 and 6, both open |
| 9 | 4 | `planner sprint create --name "Sprint 1" --startdt 2026-12-06 --enddt 2026-12-19 --goal "…"` | 0 | Sprint 1, `state: planned` |
| 10–12 | 4 | `planner wi update {4,5,6} --sprint 1` (3 calls) | 0 | `sprint: 1` on each (output piped to `head`, so the recorded exit is `head`'s; the bodies show success) |
| 13 | 4 | `planner sprint activate 1` | 0 | `state: active` |
| 14 | 4 | `planner wi list --sprint 1` | 0 | items 4, 5, 6 |
| 15 | 5 | `planner wi close 5` | 0 | `closeddt: 2026-12-06T20:24:32Z` |
| 16 | 5 | `planner wi list --parent 2` | 0 | Story 4 open |
| 17 | 5 | `planner wi show 6` | 0 | open |
| 18 | 6 | `planner wi close 6` | 0 | `closeddt: 2026-12-06T20:24:35Z` |
| 19 | 6 | `planner wi close 4` | 0 | `closeddt: 2026-12-06T20:24:35Z` |
| 20 | 7 | `planner board list` | 0 | board 1 "Delivery", columns `1 open`, `2 tag:1`, `3 tag:2`, `4 closed` |
| 21 | 7 | `planner board show 1` | 0 | column 2 is tag `doing`, column 3 `review`; Issue 3 in open with `area=backend` |
| 22 | 7 | `planner wi show 3` | 0 | open; tags `[area=backend]` (redundant with 21) |
| 23 | 7 | `planner board move 1 --wi 3 --from 1 --to 2` | 0 | `{}` |
| 24 | 7 | `planner board show 1` | 0 | open [1, 2]; `doing` [3]; `review` []; closed [5, 6, 4] |
| 25 | 7 | `planner wi show 3` | 0 | open; tags `doing`, `area=backend` |
| 26 | 8 | `planner sprint close 1` | 0 | `state: closed` |
| 27 | 9 | `planner release create --name 1.0.0 --desc "Password reset" --plandt 2026-12-06` | 0 | Release 1, `releaseddt: null` |
| 28–30 | 9 | `planner wi update {4,5,6} --release 1` (3 calls) | 0 | `release: 1` on each |
| 31 | 9 | `planner release release 1 --releaseddt 2026-12-06` | 0 | `releaseddt: 2026-12-06` |
| 32 | 9 | `planner wi list --release 1` | 0 | items 4, 5, 6 |
| 33 | 8 | `planner sprint show 1` | 0 | `state: closed` |
| 34 | 10 | `planner audit list --order desc --limit 5` | 0 | ids 28 to 24 |
| 35 | 6, 10 | `planner audit list --order desc --after 24 --limit 15` | 0 | ids 23 to 9; closes 19 (wi 5), 20 (wi 6), 21 (wi 4) |

Task 10 answer: 28 `modify release 1` (2026-12-06T20:25:03Z), 27 `modify workitem 6`, 26 `modify
workitem 5`, 25 `modify workitem 4` (all 20:24:59Z), 24 `create release 1` (20:24:55Z). Command
35 confirmed the task 6 order from the audit ids and that `--after` with `--order desc` pages
downwards.

### Summary

| Task | Done | Commands | Failures |
|-----:|------|---------:|----------|
| setup | yes | 4 | none |
| 1 | yes | 1 | none |
| 2 | yes | 1 (+1 shared check) | none |
| 3 | yes | 1 (+1 shared check) | none |
| 4 | yes | 6 | none |
| 5 | yes | 3 | none |
| 6 | yes | 2 (+ audit order check in task 10) | none |
| 7 | yes | 6 | none |
| 8 | yes | 1 (+1 check) | none |
| 9 | yes | 6 | 1 AGENT-ERROR |
| 10 | yes | 2 | none |

35 commands, 0 command failures: no CLI-AMBIGUITY, no BUSINESS-RULE refusal. The AGENT-ERROR is
a breach of the run rules, not a CLI failure: in task 9 the driver redirected the output of the
three `wi update` calls to a temporary file, against the rule to modify no file but its run log,
and deleted it at once. The commands themselves succeeded.

### Findings

No command failed. Remaining hesitations:

| Id | Class | Finding |
|----|-------|---------|
| H1 | CLI-AMBIGUITY (hesitation) | Before task 9 the driver could not tell beforehand what makes `REL_ASSIGNMENT_FROZEN` or `SPR_ASSIGNMENT_FROZEN` fire (a closed Release, a closed Sprint, a closed Work Item): the `api_codes` meaning added for A1 did not settle it. The assignment was accepted. |
| H2 | CLI-AMBIGUITY (hesitation, resolved) | The task says "start" a Sprint, the verb is `activate`; the purpose text added for A4 ("no other command starts a Sprint") made it unambiguous. |

Friction (extra calls the CLI or API made necessary; none caused a failure):

| Id | New in run 2 | Finding |
|----|--------------|---------|
| F1 | no | `wi list` has no filter by kind or title: finding the Feature meant listing every Work Item (command 4). |
| F3 | no | Assigning N Work Items to a Sprint or a Release takes N `wi update` calls (commands 10–12, 28–30). |
| F4 | no | `closeddt` has second resolution: Task 6 and Story 4 closed in the same second; only the audit ids prove the order (command 35). |
| F5 | no | `board list` columns carry the tag id only, so mapping the `doing` column took `board show` as well (commands 20–21). |
| F6 | no | `board move` prints `{}`: verifying the move took two more calls (commands 24–25). |
| F7 | no | Audit entries do not say what changed: close, Sprint assignment and board move all read `modify workitem N`. |
| F8 | yes | `board move` requires `--from`, although the server knows the card's current column; `--from` could be optional. |

### Acceptance verdict

Met. The final run (run 2) completed all ten tasks with no command failure caused by CLI help,
schema or output ambiguity (NFR-USE-001, NFR-USE-002). The remaining items are hesitations that
did not cause a failure and friction that needs API or specification changes, listed below for
the user.

### Deferred: API and specification suggestions for the user (updated)

These need a change to the WEB API, the functional specification or the server-code meanings,
outside the CLI's help and schema; none caused a failure.

| Finding | Suggestion |
|---------|------------|
| F1 | `wi list` filters by kind, by title (text search) and by state (open or closed). |
| F3 | Bulk assignment to a Sprint or a Release: several Work Item ids in one request. |
| F4 | Sub-second `closeddt`, or another way to order closes made in the same second (or say in the schema that the audit ids are the order). |
| F5 (API) | Embed the tag's name and value in the columns of `board list`. |
| F6 | `board move` returns the moved card (with its tags) instead of an empty body. |
| F7 | Audit entries carry a summary of what changed (fields or a sub-action: close, assign, tag). |
| F8 (new) | `board move --from` optional: the server infers the source column from the card's current column. |
| H1 | State in the meaning of `REL_ASSIGNMENT_FROZEN` and `SPR_ASSIGNMENT_FROZEN` which states freeze an assignment (closed Release, closed Sprint, closed Work Item). |
