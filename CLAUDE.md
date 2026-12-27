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

## Development workflow (default)

Carry out the planned development in iterations of three phases, **PLANNING → IMPLEMENTATION → TESTS**, converging the work efforts of each delivery:

- **PLANNING** — analyse what is to be delivered and which operations (or pieces of work) are technically or functionally close, so they are joined into a single work effort. Prepare everything the next phase needs so that it happens in **one pass** (including resolving spec gaps with the user first). Goal: recognise the scope of the work to be produced.
- **IMPLEMENTATION** — always write **all** the code needed to deliver what was asked, tests included, based on the previous phase, in **one single moment of writing code**. Do not run tests during this phase. Goal: produce the code that achieves the work objective.
- **TESTS** — run the tests **only at the end**, once all the code is written, and run **only the tests of what was done**, never the whole codebase. Check that what is delivered matches what was asked. When a test fails, write all the corrections first, then run the affected tests again. Goal: confirm the quality of the delivered work.

## Subagents

- **All work happens inside a subagent, never in the main conversation**: code, tests, fixes and spec edits — even small ones — are delegated to an agent. The main conversation only coordinates: planning, questions and decisions with the user, roadmap (rmp) state, and reviewing reports and verifying results.
- **You are not authorised to run more than one subagent at a time.** Launch a subagent only when no other subagent is running. The count includes subagents launched by subagents (forks, children): a subagent never launches other subagents, and every brief given to a subagent says so explicitly.
- Running subagents in parallel requires the user's **explicit** authorisation, given for the work in progress. Never infer it from context, from earlier authorisations, or from the nature of the task.
- That authorisation is **always revoked automatically** when the work in progress ends; from then on the one-at-a-time rule applies again until the user explicitly authorises otherwise.
