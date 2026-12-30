# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

**planner** — simple platform for software agile management, from planning to release, inspired by **Scrum** and **Kanban**.

## Functional specification

`docs/functional-spec/` is the **single source of truth** for what planner does: domain model, business rules, permissions, views, CLI behaviour and authentication. Start at `docs/functional-spec/README.md` (index, conventions, ID scheme).

- Read the relevant spec files before implementing or changing behaviour, and reference requirement IDs (`FR-`, `NFR-`, `BR-`, `UC-`) in code reviews, commits and tests where useful.
- Do not restate or redefine requirements here or in `README.md`; change them only in the spec (through the `specification-manager` agent).
- Never resolve an ambiguity by assumption: unresolved gaps are recorded in `docs/functional-spec/open-questions.md` and must be put to the user.

## Architecture

Client/server, both in **Rust**:

- **Server** — web application with a **WEB API** (REST) and a **WEBSITE** (GUI); persistence in **MariaDB** (central `planner` database plus one `planner_<project>` database per project).
- **Client** — the **CLI**, client of the WEB API.

**The CLI is COMPLETELY AI-agent-oriented.** Its entire architecture — from command structure to how the help is organised — must be designed and optimised to be operated by AI agents such as Claude Code. Treat AI agents as the primary user of the CLI in every design decision.

### Layers: MANDATORY barriers

The solution has four layers. Each one uses **only the layer immediately below it**, and never does another layer's work. There are no exceptions for convenience, size or urgency.

| Layer | Crates | Uses | Responsibility |
|---|---|---|---|
| **Clients** | `planner-cli`; the script in the browser (`planner.js`) | the applications only: the CLI through the WEB API, the browser through the WEBSITE | Ask and show. They hold no business rule and take every result from the server. |
| **Applications** | `planner-web` (WEB API and WEBSITE), `planner-api-types`, `planner-server` | the business layer only | Receive the request, hand it to the business layer, render the answer or the refusal. |
| **Business** | `planner-domain`, `planner-business-contracts`, `planner-business` | the data layer | **Every** rule, validation, permission, default and calculation, each written once. |
| **Data** | `planner-data`, `planner-data-mariadb`, `planner-data-fs` | the storage | Read and write. It decides nothing. |

- **Only the business layer uses the data layer.** An application never reads or writes data directly. The one place that names data implementations is the dependency-injection container of `planner-server`, only to build them.
- The types of `planner-domain` are the shared vocabulary of the server: the data and application layers read and pass them, and only the business layer builds them from input or applies their rules.
- **The WEBSITE and the WEB API follow exactly the same business rules.** The same operation calls the same business operation, with the same meaning of its input, and gives the same result and the same refusal. It must not be possible to do an operation through one in a way that the other does not allow. An application never drops, defaults, corrects or refuses a value on its own account: it passes it on, and the business layer decides.
- **A rule found outside the business layer is a defect.** Move it; do not copy it, and do not add another beside it.
- **Before writing code, name the layer it belongs to.** Every change to an operation covers both the WEBSITE and the WEB API, with a test that compares them. If a task seems to need a barrier crossed, stop and ask the user.
- Every brief given to a subagent that writes or reviews code repeats these barriers.

Details, and the closed list of what an application may do by itself: `docs/technical-spec/layered-architecture.md`. Automatic checks: `crates/planner-server/tests/architecture.rs`; extend them whenever a new kind of deviation is found, and never weaken them to make a change pass.

## Development workflow (default)

Carry out the planned development in iterations of three phases, **PLANNING → IMPLEMENTATION → TESTS**, converging the work efforts of each delivery:

- **PLANNING** — analyse what is to be delivered and which operations (or pieces of work) are technically or functionally close, so they are joined into a single work effort. Prepare everything the next phase needs so that it happens in **one pass** (including resolving spec gaps with the user first). Goal: recognise the scope of the work to be produced.
- **IMPLEMENTATION** — always write **all** the code needed to deliver what was asked, tests included, based on the previous phase, in **one single moment of writing code**. Do not run tests during this phase. Goal: produce the code that achieves the work objective.
- **TESTS** — run the tests **only at the end**, once all the code is written, and run **only the tests of what was done**, never the whole codebase. Check that what is delivered matches what was asked. When a test fails, write all the corrections first, then run the affected tests again. Goal: confirm the quality of the delivered work.

Tests and checks of the running application may use the planner instance that already runs on this machine. There is no need to set up another one.

- To update it, run `cargo build --release -p planner-server`, then `systemctl --user restart planner-dev.service`. It is a transient user unit which runs `target/release/planner-server` with `dev/planner.env`, on `127.0.0.1:8080`, behind the address of `PLANNER_PUBLIC_URL`.
- Whenever the application is built, update the instance too, with those two commands, so that it always runs the latest code. When several agents work at the same time, only the main conversation updates it.
- It is a debug instance, temporary on purpose. It does not survive a reboot of the machine and must not be made permanent. After a reboot, create it again from the repository root: `systemd-run --user --unit=planner-dev --working-directory="$PWD" /bin/bash -c 'set -a; . dev/planner.env; set +a; exec target/release/planner-server'`.
- Write test data only in a project created for the test, never in the existing ones. Sign in normally.

## Subagents

- **All work happens inside a subagent, never in the main conversation**: code, tests, fixes and spec edits — even small ones — are delegated to an agent. The main conversation only coordinates: planning, questions and decisions with the user, roadmap (rmp) state, and reviewing reports and verifying results.
- **You are not authorised to run more than one subagent at a time.** Launch a subagent only when no other subagent is running. The count includes subagents launched by subagents (forks, children): a subagent never launches other subagents, and every brief given to a subagent says so explicitly.
- Running subagents in parallel requires the user's **explicit** authorisation, given for the work in progress. Never infer it from context, from earlier authorisations, or from the nature of the task.
- That authorisation is **always revoked automatically** when the work in progress ends; from then on the one-at-a-time rule applies again until the user explicitly authorises otherwise.
