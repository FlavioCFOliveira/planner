---
title: Domain model
status: draft
last-reviewed: 2026-12-28
related: [layered-architecture.md, database-schema.md, data-integrity-and-concurrency.md, security.md, web-api.md, ../functional-spec/work-items.md, ../functional-spec/audit-log.md, ../functional-spec/glossary.md]
---

# Domain model

## Overview

These are the server's domain types, at modelling level, in Rust (NFR-ARCH-002). The model's only crate is `time` 0.3.55, behind `UtcDate` and `UtcDateTime` ([architecture.md](architecture.md#decisions) A8). The types live in the `planner-domain` crate, which belongs to the business layer. They are the shared vocabulary of the server: the data and application layers read and pass them; only the business layer builds them from input or applies their rules. The data layer separately validates what it writes against the storage schema ([layered-architecture.md](layered-architecture.md) LA8, LA10, LA19, LA21). Column definitions are in [database-schema.md](database-schema.md). Locks and multi-row rules are in [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md).

Invariant placement key, used in every table below:

| Code | Where | Meaning |
|------|-------|---------|
| **T** | Type | Enforced by a constructor or by the type's shape. An invalid value cannot exist in memory. |
| **D** | Database | A declarative constraint (PK, UNIQUE, FK, CHECK, ENUM) rejects it. |
| **S** | Service | Checked by the business layer inside the writing transaction, under the locks given in [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement), taken through the repositories ([layered-architecture.md](layered-architecture.md)). |

## Decisions

Decider key: [README.md](README.md#conventions). Source ids `[Sn]` refer to the [source register](database-schema.md#sources).

| # | Decision | Rationale | By |
|---|----------|-----------|----|
| DM1 | `IdpSubject` holds 1 to 255 characters, each in 0x20–0x7E (printable ASCII and space), with no space as first or last character. The input is not trimmed. Any other value, including the empty string and any control character, is refused, and the login fails ([security.md](security.md#oidc-login) step 4). | OIDC Core limits `sub` to 255 ASCII characters and makes it case-sensitive; it states no rule on space, control characters or the empty value [S21 §2, §5.1, §5.7]. The printable range without edge spaces is therefore planner's own rule. Not trimmed: values from the Identity Provider are exempt from FR-PLT-006. | U (2026-11-30) |
| DM2 | Every state change that the requirements need is a creation constructor or a method of the entity. A field whose rule involves another field, the entity's state or a system-set value is private and changes only through a method that enforces the rule (**T**). The business layer never calls `restore` to create or change an entity. | No entity can be created or changed in breach of a **T** invariant. | U (2026-11-30) |
| DM3 | Where the database assigns the id (`AUTO_INCREMENT`, [database-schema.md](database-schema.md#decisions) D2), the creation constructor builds `New<Entity>`: the entity without its id, with private fields and read accessors. It is the `New` type of `ICreateRepository::create`, which returns the id ([layered-architecture.md](layered-architecture.md#capability-traits) R6, LA8). The constructors and `New<Entity>` types live in `planner-domain`. `Session` and the [link types](#link-tables), whose keys the business layer supplies, are created as themselves. | The id does not exist before the insert (D2), so a constructor cannot return the entity itself. | U (2026-11-30) |
| DM4 | `restore(..)` is the data layer's only way to rebuild a stored entity (LA8). It validates nothing beyond the types: a stored row already satisfies the **D** constraints. Sole exception: `Board::restore` builds the column order and refuses a repeated tag ([Board](#board-aggregate-with-columns)). | FR-KBN-002 is held by the shape of `Board`, which every constructor builds; FR-KBN-020 is checked in the same pass. | U (2026-11-30) |
| DM5 | A method that changes a state refuses to repeat it: `close` of a closed Work Item (FR-CLS-007), `reopen` of an open one (FR-CLS-008), `deactivate` of a deactivated user (FR-IDN-028), `reactivate` of an active one (FR-IDN-029), `revoke` of a revoked token (FR-AUTH-028). The other transitions already refuse their repetition: `Sprint::activate`/`close` (FR-SPR-007), `Release::release` (FR-REL-019), `Project::activate`/`start_deletion` (DM2). | The user decided that a repetition is an error; the requirements cited record it. | U (2026-11-30) |
| DM6 | Two creation rules with no functional requirement: a comment's `kind` is fixed at creation; a Release is always created unreleased. | No requirement allows a `kind` change or a release date at creation. | U (2026-11-30) |
| DM8 | The date-times of FR-PLT-009 have their own type, `UtcDateTimeMs`, UTC truncated to the millisecond; every other date-time stays `UtcDateTime`, whole seconds. The clock gives one `UtcDateTimeMs` instant per operation; a whole-second field takes that instant truncated to the second. | The scope of FR-PLT-009 is then held by the types: a millisecond value cannot reach a whole-second column, nor the reverse, and L5's single instant serves both. `time` 0.3.55 truncates to the millisecond and to the second [S155]. | P (rmp #206) |
| DM9 | An `AuditEntry` holds its `changes` as `Option<Vec<AuditChange>>`: `None` for `create` and `delete` and for a `modify` entry written before the migration (U, 2026-12-07); a new `modify` entry always has a non-empty list (TOQ-052). A long-text field is `ChangeDetail::NameOnly`, a variant that holds no value. | FR-AUD-017…021 are held by the type: no previous or new value of a long-text field can be represented. | P (rmp #206) |
| DM7 | `WorkItem.parent` and `NewWorkItem` carry `Option<ParentRef>`, where `ParentRef { id: WorkItemId, kind: WorkItemKind }`, not the id alone. The business layer supplies `kind` from the parent it already reads under an S lock ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement), FR-CLS-002, FR-CLS-005). `NewWorkItem::new` and `set_parent` check `may_have_parent_of` (BR-WI-014, BR-WI-016). | `work_items` stores `parent_kind` (composite FK, `ck_work_items_hierarchy`, `ck_work_items_parent_pair`), so the data layer writes and validates it (LA19) from the entity, without an extra query. | U (2026-11-30) |

## Primitive and identifier types

```rust
pub struct UtcDate(time::Date);               // calendar date, UTC (FR-PLT-005); DATE
pub struct UtcDateTime(time::PrimitiveDateTime); // UTC by construction, whole seconds; DATETIME, NFR-DATA-001
pub struct UtcDateTimeMs(time::PrimitiveDateTime); // UTC, truncated to the millisecond; DATETIME(3), FR-PLT-009 (DM8)

// Ids: AUTO_INCREMENT, never reused, gaps allowed; width per entity (database-schema.md D2).
// u16 = SMALLINT UNSIGNED; u32 = MEDIUMINT UNSIGNED (checked ≤ THREE_BYTE_ID_MAX, 16,777,215) or INT UNSIGNED.
pub struct ProjectId(u16);     pub struct SprintId(u16);       pub struct ReleaseId(u16);
pub struct BoardId(u16);       pub struct BoardColumnId(u16);  pub struct TagId(u16);
pub struct UserId(u32);        pub struct ProjectRoleId(u32);  pub struct TokenId(u32);   // MEDIUMINT
pub struct WorkItemId(u32);                                                              // MEDIUMINT
pub struct CommentId(u32);     pub struct RefreshCredentialId(u32);                      // INT
pub struct AuditEntryId(u32);  // INT in project databases, MEDIUMINT in the central database
```

sqlx maps `time::Date` to `DATE` and `time::PrimitiveDateTime` to `DATETIME` [S29], microseconds included in the binary protocol [S156]. `PrimitiveDateTime` carries no offset; `UtcDateTime` is constructed only from a UTC instant truncated to whole seconds, and `UtcDateTimeMs` only from one truncated to the millisecond (`Time::truncate_to_millisecond` [S155]), or from a stored or parsed value whose sub-millisecond part is zero, so every value either holds is UTC (NFR-DATA-001). `UtcDateTimeMs::to_whole_seconds()` truncates; there is no conversion the other way. Neither type reads a clock: `UtcDateTimeMs::from_system_time` converts the instant it is given. `parse_local`, on both types, parses the form of `parse` without the final `Z`.

Ids are distinct types, so ids of different entities cannot be confused at compile time. Project-scoped ids are unique only within their project (BR-PRJ-001). They are meaningful only together with the `ProjectId` of the request.

## Enumerations

Each variant maps one-to-one to the ENUM literal in the schema. `as_str` gives the literal and `from_literal` reads it: it is the same in the API, the pages and the storage. The trait `ILiteralEnum` gives the literals and `from_literal` to code generic over the enumeration.

| Enum | Variants → DB literal | Source |
|------|-----------------------|--------|
| `WorkItemKind` | `Epic` `epic`, `Feature` `feature`, `UserStory` `userstory`, `Task` `task`, `Defect` `defect`, `Refactoring` `refactoring`, `Spike` `spike`, `Issue` `issue` | FR-WI-001 |
| `CommentKind` | `Hypothesis`, `Test`, `Finding`, `Decision`, `Progress`, `Update`, `Note`, `Question`, `FollowUp` (`FOLLOW-UP`), `Blocker`, `Handoff`, `Assumption`, `Risk`, `Review`, `Debt`. The literal is the upper-case name. | BR-CMT-001 |
| `SprintState` | `Planned`, `Active`, `Closed` | FR-SPR-005 |
| `ReleaseState` | `Unreleased`, `Released`. Not stored: `Release::state` derives it from `releaseddt`, and `has_releaseddt` tells the storage which rows are in it. | FR-REL-004, BR-REL-003 |
| `TagType` | `Simple`, `Scoped`. Not stored: `Tag::tag_type` derives it from `value`, and `has_value` tells the storage which rows are of it. | BR-TAG-004 |
| `UserState` | `Active`, `Deactivated`. Not stored: `User::state` derives it from `is_deactivated`, and `UserState::is_deactivated` tells the storage which rows are in it. | FR-IDN-010, BR-IDN-002 |
| `Role` | `Owner`, `Member`, `Viewer` | FR-ACC-002, BR-ACC-001 |
| `TokenKind` | `Login` `login`, `SetupToken` `setup-token` | FR-AUTH-062 |
| `AuditAction` | `Create`, `Modify`, `Delete` | audit-log.md Inputs / Outputs |
| `ProjectAuditEntity` | `WorkItem` `workitem`, `Comment`, `Tag`, `Board`, `Sprint`, `Release`, `Project` | FR-AUD-009, FR-AUD-015 |
| `PlatformAuditEntity` | `Project`, `User`, `Role`, `Token` | FR-AUD-007 |
| `BoardColumnKind` | `Open`, `Tag(TagId)`, `Closed`. In the database: `kind` + `tag_id`. | FR-KBN-002, FR-KBN-003 |
| `ProjectState` | `Provisioning`, `Active`, `Deleting` (technical, not part of the API) | [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion) |

`WorkItemKind` carries the kind-dependent rules as constant functions. They encode the functional tables, which they do not restate:

```rust
impl WorkItemKind {
    pub const fn may_have_parent_of(self, parent: WorkItemKind) -> bool; // BR-WI-014, BR-WI-016
    pub fn may_have_parent(self) -> bool;                                // some kind may be its parent; BR-WI-014, BR-WI-016
    pub fn allowed_parent_kinds(self) -> Vec<WorkItemKind>;              // `common_parent_kinds` of this kind alone
    pub fn common_parent_kinds(kinds: &[WorkItemKind]) -> Vec<WorkItemKind>; // those that all of `kinds` may have as parent; FR-VIEW-096
    pub fn allowed_child_kinds(self) -> Vec<WorkItemKind>;               // those that may have it as parent; FR-VIEW-076
    pub fn parent_kinds() -> Vec<WorkItemKind>;                          // those that admit a child; FR-WI-016
    pub const fn may_block(self) -> bool;                                // FR-WI-009
    pub fn blocking_kinds() -> Vec<WorkItemKind>;                        // those that may block
    pub const fn may_join_sprint(self) -> bool;                          // FR-SPR-011
    pub const fn may_join_release(self) -> bool;                         // FR-REL-007
}
```

## Value objects

All text value objects except `IdpSubject` (DM1) receive the input after trimming (FR-PLT-006). Lengths are in Unicode code points unless stated otherwise. The constructor returns an error on violation (**T**). The database repeats each rule where noted.

| Type | Rule | Source | DB |
|------|------|--------|----|
| `Title` | 1–200 code points | FR-WI-005, FR-WI-025 | `VARCHAR(200)`, `<> ''` |
| `Name200` | 1–200 code points | FR-SPR-024, FR-REL-021, FR-KBN-022, FR-IDN-022 (`displayname`) | `VARCHAR(200)` |
| `Name64` | 1–64 code points | FR-IDN-022 (`name` on planner edits) | `VARCHAR(64)` |
| `LongText` | ≥ 1 code point, ≤ 16,777,215 UTF-8 bytes | FR-WI-025, FR-CMT-012, FR-SPR-024, FR-REL-021, FR-PRJ-010; byte limit: [database-schema.md](database-schema.md#decisions) D7 | `MEDIUMTEXT` |
| `TagName` | `^[a-z0-9_-]{1,50}$` | FR-TAG-012, FR-TAG-014 | CHECK |
| `TagValue` | `^[a-z0-9_-]{1,50}$`. Absence is `Option::None`, never `""`. | FR-TAG-012, FR-TAG-014 | CHECK. `''` stores `None`. |
| `Color` | Parsed from `#RRGGBB` in either case into a 24-bit RGB value (`u32` < 2²⁴); formatted back in uppercase. Case-only differences are the same value (FR-TAG-015). | FR-TAG-013, FR-TAG-015 | `MEDIUMINT UNSIGNED` (range = 24 bits) |
| `ProjectName` | `^[a-z][a-z0-9_]{0,49}$` | FR-PRJ-005 | CHECK |
| `CliDeviceId` | `^[A-Za-z0-9]{24}$` | FR-AUTH-013, FR-AUTH-023 | CHECK |
| `DeviceId` | `enum DeviceId { Gui, Device(CliDeviceId) }`. Literal `GUI` for `Gui`. | FR-AUTH-015, FR-AUTH-016, FR-AUD-005 | CHECK |
| `Email` | 1–64 code points, WHATWG "valid e-mail address" | FR-IDN-022 (planner edits only) | `VARCHAR(64)` |
| `IdpSubject` | OIDC `sub`: 1–255 characters in 0x20–0x7E, no space at either end, not trimmed (DM1). The single issuer is server configuration. | FR-IDN-001, FR-IDN-003, DM1; [database-schema.md](database-schema.md#central-database-planner) | `VARCHAR(255)` ascii, UNIQUE, CHECK |
| `PhotoKey` | `[u8; 16]`, random, generated by planner on each upload | decision U ([architecture.md](architecture.md#user-photo-storage)) | `BINARY(16)` |
| `CredentialHash` | `[u8; 32]`, SHA-256 of a credential | NFR-SEC-001, SE4 | `BINARY(32)` UNIQUE or PK |
| `Credential` | `^plnr_(at\|rt\|st\|ac)_[A-Za-z0-9_-]{43}$`, one variant per prefix (access, refresh, setup token, login code); exists only in memory, at issue and per request | SE4 ([security.md](security.md#credentials)) | not stored |
| `PkceChallenge` | `^[A-Za-z0-9_-]{43}$`, BASE64URL(SHA256(verifier)) | SE9, [S37 §4.2] | `CHAR(43)` ascii, CHECK |
| `RedirectTarget` | `enum { Loopback(NonZeroU16), PastedCode }`: `http://127.0.0.1:<port>/callback` or `PLANNER_PUBLIC_URL` + `/oauth/code` | SE9 | `redirect_port`, NULL for `PastedCode`, CHECK |
| `SessionIdHash` | `[u8; 32]`, SHA-256 of the session cookie value | decision U ([security.md](security.md#website-sessions)) | `BINARY(32)` PK |
| `WipLimit` | Whole number 1–65,535 (`NonZeroU16`) | FR-KBN-036; maximum: [database-schema.md](database-schema.md#decisions) D33 (P, rmp #223) | `SMALLINT UNSIGNED`, CHECK `ck_board_columns_wip` |

An optional text that is empty after trimming becomes `None` and is stored as NULL, never `''` (FR-PLT-006). Optional text columns carry `CHECK (col IS NULL OR col <> '')`.

## Construction and change

DM2–DM4 apply to every entity below. Each entity lists its operations: the creation constructor, then the methods that change it. A private field has a read accessor of the same name. A refused operation returns `EntityError`, which names the requirement, and changes nothing. Where no functional requirement applies, it names the technical decision instead: `Project::activate` DM2 (`start_deletion` FR-PRJ-009), `Session::touch` SE2. A refusal by `Project::activate`, `Project::start_deletion` or `Session::touch` can arise only from system code paths: the business layer treats it as a defect, `INTERNAL` with an ERROR log ([web-api.md](web-api.md#field-error-codes); U, 2026-12-01). Checks marked **S** are made by the business layer around the call.

## Entities — project database

### WorkItem

```rust
pub struct WorkItem {
    pub id: WorkItemId,
    kind: WorkItemKind,                // no setter (FR-WI-010)
    pub title: Title,
    pub desc: LongText,                // column `description`
    parent: Option<ParentRef>,         // `parent_id`, `parent_kind` (DM7)
    pub planstart: Option<UtcDate>,
    pub planend: Option<UtcDate>,
    pub starteddt: Option<UtcDateTimeMs>, // FR-WI-026 (DM8)
    closeddt: Option<UtcDateTimeMs>,   // changed only by close/reopen (FR-WI-007, FR-WI-008, FR-WI-013, FR-WI-026)
    sprint: Option<SprintId>,          // `sprint_id`
    release: Option<ReleaseId>,        // `release_id`
    assignee: Option<UserId>,          // `assignee_id` (D32); a logical reference to `users` (D10)
}
pub struct ParentRef { pub id: WorkItemId, pub kind: WorkItemKind }
```

Tags (`work_item_tags`), blocking links (`blockings`), comments and board cards are associations. They are loaded separately.

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewWorkItem::new(kind, title, desc, parent, planstart, planend, starteddt, sprint, release, assignee)` | Open: no `closeddt`. `parent` is a `ParentRef` (DM7). Refuses a parent pair outside `may_have_parent_of`, a Sprint for an Epic or Feature, and a Release for an Issue. | FR-WI-003, FR-WI-005, FR-WI-006, FR-WI-013, FR-WI-016, FR-SPR-011, FR-REL-007 |
| `set_parent(Option<ParentRef>)` | Sets, changes or clears `parent`. Refuses a pair outside `may_have_parent_of`. | FR-WI-022, FR-WI-016, DM7 |
| `set_sprint(Option<SprintId>)` | Assigns, moves or removes. Refuses a Sprint for an Epic or Feature. | FR-SPR-010, FR-SPR-011, FR-SPR-012 |
| `set_release(Option<ReleaseId>)` | Assigns, moves or removes. Refuses a Release for an Issue. | FR-REL-006, FR-REL-007 |
| `set_assignee(Option<UserId>)` | Assigns, replaces or clears the assignee. No **T** refusal: eligibility is **S**. | FR-WI-027, FR-WI-028, FR-WI-034 |
| `close(at: UtcDateTimeMs)` | `closeddt` = `at`, the UTC instant of the close operation, with its milliseconds. Refuses a closed Work Item, leaving `closeddt` unchanged. | FR-WI-007, FR-WI-026, FR-CLS-007 |
| `reopen()` | Clears `closeddt`. Refuses an open Work Item. | FR-WI-008, FR-CLS-008 |

| Invariant | Source | Where |
|-----------|--------|-------|
| `kind`, `title` and `desc` are present and valid | FR-WI-005, FR-WI-025 | T, D |
| `kind` is immutable | FR-WI-010 | T (no setter), S, D (FK `ON UPDATE RESTRICT` while children exist) |
| `closeddt` is set only by the system | FR-WI-006, FR-WI-007, FR-WI-013 | T (private field) |
| The parent/child pair is allowed. No parent for epic, issue, defect, refactoring or spike. | BR-WI-014, BR-WI-016, FR-WI-016 | T (`may_have_parent_of` in `NewWorkItem::new` and `set_parent`), D (composite FK + CHECK) |
| Strict tree, no cycles | BR-WI-015 | D (follows from the kind ranks) |
| The parent exists in the same project | FR-WI-015 | D (FK) |
| Date order is not validated | FR-WI-014 | none, by design |
| Sprint and Release kind rules | FR-SPR-011, FR-REL-007 | T (`NewWorkItem::new`, `set_sprint`, `set_release`), D (CHECK) |
| Closing rules, reopen rules, parent and blocker state | BR-CLS-001, BR-CLS-002, FR-CLS-002…006 | S |
| Assignment frozen for a closed Sprint or released Release | FR-SPR-020, FR-REL-015 | S |
| Deletion refused when frozen | FR-WI-024 | S |
| A newly given assignee exists (FR-WI-031) and holds `owner` or `member` in the project at the request (FR-WI-030); never re-checked afterwards (FR-WI-033) | FR-WI-030, FR-WI-031, FR-WI-033, FR-WI-038 | S ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)) |
| The assignee is independent of closed state and of a closed Sprint or released Release | FR-WI-035 | none, by design: `set_assignee` checks neither |
| Blocking: only Issues block, no self-link, no cycle, open Issue → closed WI refused | FR-WI-009, FR-WI-023, FR-CLS-004 | T (blocker kind, not-self: [`Blocking::new`](#link-tables)), S (cycle, state), D (blocker kind, not-self; safety net, [layered-architecture.md](layered-architecture.md#decisions) LA22) |

### Comment

```rust
pub struct Comment {
    pub id: CommentId,
    wiid: WorkItemId,                  // `work_item_id`, fixed
    kind: CommentKind,
    text: LongText,                    // changed only by edit() (FR-CMT-008)
    author: UserId,                    // `author_id`, set from the acting user (FR-CMT-011)
    createddt: UtcDateTime,
    editeddt: Option<UtcDateTime>,     // set on each edit (FR-CMT-008)
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewComment::new(wiid, kind, text, author, createddt)` | `author` is the acting user; `createddt` is the UTC date-time of creation; no `editeddt`. | FR-CMT-004, FR-CMT-005, FR-CMT-011 |
| `edit(text, at)` | Replaces `text`; `editeddt` = `at`, the UTC date-time of the edit. | FR-CMT-008 |

`kind` is fixed at creation; no method changes it (DM6).

| Invariant | Source | Where |
|-----------|--------|-------|
| `wiid`, `kind` and `text` are present | FR-CMT-005 | T, D |
| `kind` is fixed at creation | DM6 | T (private field, no setter) |
| Belongs to one Work Item of the same project | FR-CMT-002 | D (FK) |
| `author` is immutable and never taken from the request | FR-CMT-011 | T |
| Every edit sets `editeddt` | FR-CMT-008 | T (private `text`; `edit`) |
| Edit and delete rights (author while `member`/`owner`, `owner`, admin) | FR-CMT-006, FR-CMT-007, FR-CMT-010 | S |
| Deleted with its Work Item | FR-CMT-009 | D (cascade) |

### Tag

```rust
pub struct Tag {
    pub id: TagId,
    pub name: TagName,
    pub value: Option<TagValue>,       // None = simple tag; stored as ''
    pub color: Option<Color>,
    pub desc: Option<LongText>,        // column `description`
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewTag::new(name, value, color, desc)` | No rule beyond the value types. | FR-TAG-002, FR-TAG-012…015 |
| `Tag::tag_type()` | `TagType`: `Scoped` with a `value`, `Simple` without one. | BR-TAG-004 |
| `Tag::written()`, `written_form()`, `cmp_written(other)` | The written form, `name` or `name::value`, as text and as a value to display; and its order, by bytes. No other code writes or orders it. | BR-TAG-002 |

Every field is editable (FR-TAG-009) and its rules are those of its type, so the fields stay public.

| Invariant | Source | Where |
|-----------|--------|-------|
| Character set and lengths of `name` and `value`; `color` form | FR-TAG-012…015 | T, D |
| `(name, value)` is unique in the project | FR-TAG-007, BR-TAG-002 | D |
| Not applied twice to the same WI | FR-TAG-006, BR-TAG-001 | D (PK) |
| Deleting it removes its assignments and columns | FR-TAG-010, FR-KBN-017 | D (cascade), S (audit and card placement) |

### Sprint

```rust
pub struct Sprint {
    pub id: SprintId,
    name: Name200,
    goal: Option<LongText>,
    startdt: UtcDate,
    enddt: UtcDate,
    state: SprintState,                // transitions only via activate()/close()
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewSprint::new(name, goal, startdt, enddt)` | State `planned`. Refuses `enddt` < `startdt`. | FR-SPR-003, FR-SPR-006, FR-SPR-015, FR-SPR-017 |
| `rename(name)`, `set_goal(goal)` | Refuse a closed Sprint. | FR-SPR-022 |
| `set_dates(startdt, enddt)` | Sets both dates. Refuses a closed Sprint and `enddt` < `startdt`. | FR-SPR-017, FR-SPR-022 |
| `activate()` | `planned → active`; refuses any other current state. | FR-SPR-007 |
| `close()` | `active → closed`; refuses any other current state. | FR-SPR-007 |
| `is_closed()`, `can_edit()`, `can_activate()`, `can_close()`, `can_delete()` | What the state allows. The methods above, the refusal of the deletion and the flags of `SprintView` all ask these (rmp #302). | FR-SPR-007, FR-SPR-022, FR-SPR-023 |

| Invariant | Source | Where |
|-----------|--------|-------|
| `name`, `startdt` and `enddt` are present; `enddt ≥ startdt` | FR-SPR-003, FR-SPR-017 | T (`NewSprint::new`, `set_dates`), D |
| Name unique, ignoring case and diacritics | FR-SPR-016 | D (collation, [database-schema.md](database-schema.md#decisions) D5) |
| Created as `planned`. Only `planned→active` and `active→closed`. | FR-SPR-006, FR-SPR-007 | T (methods), S |
| At most one active Sprint | BR-SPR-001, FR-SPR-008 | D (`active_marker`) |
| Closes only when all assigned WIs are closed | FR-SPR-009 | S |
| Closed means fully frozen and not deletable | FR-SPR-022, FR-SPR-023 | T (edit methods refuse a closed Sprint), S (deletion) |
| Not deletable while WIs are assigned | FR-SPR-021 | S (locking read, [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)), D (FK RESTRICT) as safety net |

### Release

```rust
pub struct Release {
    pub id: ReleaseId,
    name: Name200,
    desc: Option<LongText>,            // column `description`
    plandt: Option<UtcDate>,
    releaseddt: Option<UtcDate>,       // set once via release(); never cleared
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewRelease::new(name, desc, plandt)` | Always unreleased: takes no `releaseddt`. | FR-REL-004, FR-REL-010, FR-REL-011, FR-REL-013, DM6 |
| `rename(name)`, `set_desc(desc)`, `set_plandt(plandt)` | Refuse a released Release. | FR-REL-019 |
| `release(date)` | `releaseddt` = `date`. Refuses a released Release. | FR-REL-013, FR-REL-019 |
| `state()` | `ReleaseState`, by `is_released()`. | FR-REL-004 |
| `is_released()`, `can_edit()`, `can_release()`, `can_delete()` | As for a Sprint, for the methods, the deletion and the flags of `ReleaseView` (rmp #302). | FR-REL-019, FR-REL-020 |

| Invariant | Source | Where |
|-----------|--------|-------|
| `name` is present and unique, ignoring case and diacritics | FR-REL-011, FR-REL-012 | T, D |
| Release only when all assigned WIs are closed | FR-REL-005 | S |
| `releaseddt` ≤ current UTC date | FR-REL-018 | S (a CHECK cannot use the current date) |
| A released Release is frozen, not deletable and not un-releasable | FR-REL-014, FR-REL-019, FR-REL-020 | T (edit methods and `release` refuse a released Release; no method clears `releaseddt`), S (deletion) |
| Not deletable while WIs are assigned | FR-REL-016 | S (locking read), D (FK RESTRICT) as safety net |

### Board (aggregate with columns)

```rust
pub struct Board {
    pub id: BoardId,
    pub name: Name200,
    columns: Vec<BoardColumn>,         // always [Open, Tag.., Closed]
}
pub struct BoardColumn {
    pub id: BoardColumnId,
    board: BoardId,                    // `board_id`; accessor `board()`
    pub kind: BoardColumnKind,
    position: Option<u8>,              // `position`: 1…n for the tag columns in order, None for open/closed
    wip_limit: Option<WipLimit>,       // `wip_limit`: None for open/closed and for a tag column without one (D33)
}
pub struct NewBoardColumn { board: BoardId, kind: BoardColumnKind, position: Option<u8> }  // wip_limit None
```

`IBoardRepository` writes only the `boards` row. Every column write is made by the business layer through `IBoardColumnRepository`, in the same transaction and under the X lock on the `boards` row ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#rule-enforcement)), from values the `Board` methods produce: `create` takes a `NewBoardColumn`, `delete` the removed column's id, and `update` a `BoardColumn` whose `position` or `wip_limit` a method changed. `position` and `wip_limit` therefore change only through the `Board` methods. (U, 2026-11-30; `wip_limit`: P, rmp #223)

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `check_tag_columns(tags)` | The tags of the tag columns, in column order. Refuses a tag given twice and more than 50 tags. | FR-KBN-020, FR-KBN-024 |
| `NewBoard::new(name, tags)` | Columns `open`, one per tag in the given order, `closed`. Refuses as `check_tag_columns`. | FR-KBN-002, FR-KBN-003, FR-KBN-020, FR-KBN-022, FR-KBN-023, FR-KBN-024 |
| `NewBoard::columns(board)` | After `create` returns the board's id: the `NewBoardColumn` values `open` (no position), each tag at positions 1…n in order, `closed` (no position). The business layer creates each one. | FR-KBN-002, FR-KBN-023 |
| `add_tag_column(tag, index)` | Returns `NewBoardColumn`, the tag column to create at `index`, with position `index` + 1, and the existing columns whose position changed (id, new position). `index` counts from 0 among the tag columns and accepts `0..=n`, where n is the number of tag columns; n appends after the last one. The tag columns from `index` on move up one position; the business layer updates each returned column through `IBoardColumnRepository::update`. Refuses a tag that already defines a column of the board, a board that already has 50 tag columns, and `index` > n. | FR-KBN-003, FR-KBN-020, FR-KBN-023, FR-KBN-024 |
| `remove_tag_column(column)` | Removes a tag column; the tag columns after it move down one position. Returns the existing columns whose position changed (id, new position); the business layer deletes the column and updates each returned one. Refuses `open` and `closed` (FR-KBN-002). A column not on the board is not found: `NOT_FOUND`, 404 ([web-api.md](web-api.md#status-mapping)); no requirement applies. (U, 2026-11-30) | FR-KBN-002, FR-KBN-003 |
| `move_tag_column(column, anchor, place: Place)` | Moves a tag column immediately before or after (`Place::Before`, `Place::After`) the tag column `anchor`, or after the last one when `anchor` is the column itself or not a tag column of the board. The others keep their order; positions become 1…n. Returns the columns whose position changed. Refuses `column` as `remove_tag_column`. (U, 2026-12-27; beside itself: coordinator default, OQ-243) | FR-KBN-047, FR-KBN-070, FR-KBN-084 |
| `tags()` | The tags of the tag columns, in column order. | FR-KBN-023 |
| `reorder_tag_columns(order)` | Sets the order of the tag columns and their positions 1…n. Returns the columns whose position changed (id, new position); the business layer updates each one. Refuses any `order` that is not a permutation of the board's tag column ids. | FR-KBN-002, FR-KBN-023 |
| `set_wip_limit(column, limit: Option<WipLimit>)` | Sets or clears the WIP limit of a tag column. Returns the column and its previous value; equal values return `None`, so no write and no audit entry follow (FR-WI-034 principle, TOQ-052). Refuses `open` and `closed` (FR-KBN-036): field error `NOT_SETTABLE` on `wip_limit` ([web-api.md](web-api.md#board-column-pages)). A column not on the board: `NOT_FOUND`, as `remove_tag_column`. (P, rmp #223) | FR-KBN-036, FR-KBN-039 |
| `BoardColumn::restore(id, board, kind, position, wip_limit)` | Rebuilds a stored column; the data layer's rebuild path for `BoardColumn` (DM4). (U, 2026-11-30) | LA8 |
| `restore(id, name, open, tags, closed)` | Rebuilds a stored board: `open`, the tag columns (id, tag, `position`) in `position` order, `closed`. Refuses a repeated tag (DM4). | LA8, FR-KBN-002, FR-KBN-020 |

The removal of a column whose tag is deleted is a database cascade, not a `Board` operation (FR-KBN-017).

| Invariant | Source | Where |
|-----------|--------|-------|
| Name present and unique, ignoring case and diacritics | FR-KBN-022 | T, D |
| First column `open`, last column `closed`, exactly one of each | FR-KBN-002 | T (every constructor builds both; no method removes or moves them), D (`fixed_kind`), S (created in the same transaction) |
| No tag twice | FR-KBN-020 | T, D |
| At most 50 tag columns | FR-KBN-024 | T (`check_tag_columns` in `NewBoard::new`, `add_tag_column`, on the board as read) |
| WIP limit only on tag columns, ≥ 1 | FR-KBN-036 | T (`WipLimit`, `set_wip_limit`), D (`ck_board_columns_wip`) |
| Order of the intermediate columns | FR-KBN-023 | T (`add_tag_column`, `remove_tag_column`, `move_tag_column`, `reorder_tag_columns`: positions 1…n in order), D (`position`) |
| Column contents follow FR-KBN-004…006; persisted order; append at bottom | FR-KBN-015, FR-KBN-021 | S ([board card maintenance](data-integrity-and-concurrency.md#board-card-maintenance)) |

### ProjectSettings

```rust
pub struct ProjectSettings { pub desc: Option<LongText> }  // project_settings.description, row id = 1
```

The row is created by project provisioning ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion)), never by the business layer. Only an `owner` or an administrator may edit it (FR-PRJ-010). Edits are audited as `project` in the project log (FR-AUD-015). Both are **S**.

### AuditEntry

```rust
pub struct AuditEntry<E> {            // E = ProjectAuditEntity | PlatformAuditEntity
    pub id: AuditEntryId,
    createddt: UtcDateTimeMs,          // FR-AUD-020 (DM8)
    user: UserId,                      // `user_id`
    deviceid: DeviceId,
    action: AuditAction,
    entity: E,
    entityid: u32,                     // id of the entity named by `entity` (INT in projects, MEDIUMINT centrally)
    changes: Option<Vec<AuditChange>>, // `changes`; None for create and delete, and for modify entries written before the migration (TOQ-051, U, 2026-12-07) (DM9)
}
pub struct AuditChange { field: &'static str, detail: ChangeDetail }   // field: the API name (web-api.md)
pub enum ChangeDetail {
    Values { before: AuditValue, after: AuditValue },                  // FR-AUD-018
    NameOnly,                                                          // long-text field, FR-AUD-019
    CardOrder { column: BoardColumnId },                               // FR-AUD-019, FR-KBN-015
    BoardColumn { board: BoardId, before: BoardColumnId, after: BoardColumnId }, // FR-AUD-021
    WipLimit { tag: TagId, before: Option<WipLimit>, after: Option<WipLimit> },  // FR-KBN-039 (P, rmp #223)
}
pub enum AuditValue { Absent, Bool(bool), Id(u32), Ids(Vec<u32>), Text(String), Literal(&'static str),
                      Date(UtcDate), DateTime(UtcDateTime), DateTimeMs(UtcDateTimeMs), Color(Color) }
```

`Ids` is a set in ascending order (tags, blocking links) or an ordered list (a board's columns), per the field ([web-api.md](web-api.md#audit-entries)). `Literal` holds an enum literal (`state`, `role`).

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewAuditEntry::new(createddt, user, deviceid, action, entity, entityid, changes)` | Refuses `Some` for `create` or `delete`, and `None` or an empty list for `modify`. One `createddt` per operation is **S** ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#locking-protocol) L5). | FR-AUD-002, FR-AUD-005, FR-AUD-007, FR-AUD-014, FR-AUD-017 |

Every field is private and no method changes it, so an entry is immutable in memory (FR-AUD-006). The repositories expose no update or delete, and server privileges enforce the same rule (**D**, [database-schema.md](database-schema.md#privileges)). FR-AUD-019 holds by construction: `NameOnly` and `CardOrder` hold no value (DM9). (FR-AUD-004, which forbade any changed data, is deprecated since 2026-12-07.)

#### Change capture

How a business unit builds the `changes` of a `modify` entry, inside the operation's transaction. (P, rmp #206)

1. **Before.** The unit reads the object with the locking read the operation already takes (L1, L2): the entity row under X, or, for an association set (a Work Item's tags or blocking links), a locking read of that set's index range (L8). It keeps an immutable copy.
2. **Apply.** It calls the entity methods (DM2) or writes the association rows, as today.
3. **Diff.** A per-entity function of the business layer, `changes_of(before, after) -> Vec<AuditChange>`, compares the two copies field by field, in the order of [web-api.md](web-api.md#audit-entries), and emits `Values` for a changed field, `NameOnly` for a changed long-text field (FR-AUD-019), nothing for an unchanged one (FR-AUD-017). Association sets are compared as sets. The card move adds `BoardColumn` from its source, given or inferred, and its target (FR-AUD-021); a reorder adds `CardOrder` per column; a WIP limit change adds `WipLimit` for the column's tag (FR-KBN-039).
4. **Record.** When the diff is empty, the unit writes no `modify` entry for that object (U, 2026-12-07, TOQ-052). Otherwise it passes the changes to the audit writer with the entry ([layered-architecture.md](layered-architecture.md#internal-components)); the writer stamps every entry with the operation's one instant (L5, L9).

Consequence entries (FR-AUD-014) follow the same steps on the affected object. The functions are hand-written, like the audit entries themselves (CG7); a unit test per entity checks that every field of the entity, and no other, is compared.

### Link tables

Link types are created as themselves: the business layer supplies the key (DM3). Each is the `Entity` of its repository, and its key struct is the `Id` ([layered-architecture.md](layered-architecture.md#capability-traits) R3).

```rust
pub struct Blocking { blocker: WorkItemId, blocked: WorkItemId }          // blockings; blocker_kind is a persistence-only copy, always 'issue'
pub struct BlockingKey { pub blocker: WorkItemId, pub blocked: WorkItemId }
pub struct WorkItemTag { wiid: WorkItemId, tag: TagId }                  // work_item_tags (work_item_id, tag_id)
pub struct WorkItemTagKey { pub wiid: WorkItemId, pub tag: TagId }
pub struct BoardCard { column: BoardColumnId, wiid: WorkItemId, position: u32 } // board_cards (column_id, work_item_id, position)
pub struct BoardCardKey { pub column: BoardColumnId, pub wiid: WorkItemId }
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `Blocking::new(blocker, blocked)` | `blocker` is the blocking Work Item's id and kind. Refuses a blocker that is not an Issue, and `blocker` = `blocked`. | FR-WI-009, FR-WI-017 |
| `WorkItemTag::new(wiid, tag)` | No rule beyond the types. That a Work Item has one tag of each `name` spans rows, so the business layer keeps it ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#one-tag-of-each-name)). | FR-TAG-005 |
| `BoardCard::new(column, wiid, position)` | `position` is computed by the business layer (`MAX(position) + 1`). | FR-KBN-021 |
| `BoardCard::set_position(position)` | Manual reorder: the business layer renumbers the column `1…n`. | FR-KBN-015 |

Each type has `key()`, returning its key struct, and `restore(..)` (DM4). No method changes a key: a move or a re-tag deletes one row and creates another.

| Invariant | Source | Where |
|-----------|--------|-------|
| Only an Issue blocks; no self-link | FR-WI-009 | T (`Blocking::new`), D (CHECK) |
| No duplicate link, tag assignment or card | FR-WI-017, FR-TAG-006, BR-TAG-001 | D (PK) |
| No blocking cycle; open Issue → closed WI refused | FR-WI-023, FR-CLS-004 | S |
| Position within `INT UNSIGNED` | FR-KBN-021 | S (`KBN_POSITION_EXHAUSTED`, [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#board-card-maintenance)) |

## Entities — central database

### User

```rust
pub struct User {
    pub id: UserId,
    idp: IdpSubject,                   // immutable key (FR-IDN-003, BR-IDN-001); internal, no getter on API/CLI paths (FR-IDN-027)
    name: Option<String>,              // IdP value truncated to 64 code points (FR-IDN-023), or a Name64 edit
    email: Option<String>,             // IdP value truncated to 64 code points, or an Email edit
    pub displayname: Option<Name200>,
    pub photo: Option<PhotoKey>,       // `photo_key`
    is_admin: bool,
    is_deactivated: bool,
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewUser::from_idp(idp, name, email, is_admin)` | Profile at first login. `name` and `email` are the IdP values, truncated to their first 64 code points; an absent value stays absent. No `displayname`, no `photo`, not deactivated. `is_admin` is true only under the [first-administrator rule](security.md#first-administrator). | FR-IDN-004, FR-IDN-006, FR-IDN-017, FR-IDN-023, FR-ACC-012 |
| `set_name(Option<Name64>)`, `set_email(Option<Email>)` | Planner edit of `name`, `email`. | FR-IDN-007, FR-IDN-008, FR-IDN-022 |
| `set_admin(bool)` | Grants or removes administrator status. | FR-ACC-013 |
| `deactivate()` | `is_deactivated` = true; `is_admin` unchanged. Refuses a deactivated user. | FR-IDN-010, FR-IDN-019, FR-IDN-028 |
| `reactivate()` | `is_deactivated` = false. Restores no role or token. Refuses an active user. | FR-IDN-015, FR-IDN-016, FR-IDN-029 |

| Invariant | Source | Where |
|-----------|--------|-------|
| One profile per IdP identity | FR-IDN-003 | D (UNIQUE) |
| `id` is assigned at creation, increasing, never changed or reused; it is the only external designation of the user (comment `author`, audit `user`, membership, search) | FR-IDN-025, FR-IDN-026 | D (`AUTO_INCREMENT`, D2), S (no update path) |
| The IdP subject is never exposed by project-level operations, user search or token reads | FR-IDN-027 | T (private field; response types carry `UserId` and display name only) |
| Never deleted | FR-IDN-011 | S (no delete path), D (FK RESTRICT from roles and tokens) |
| Planner edits validated; IdP values only truncated to 64 code points | FR-IDN-022, FR-IDN-023 | T (`set_name`, `set_email`, `NewUser::from_idp`), D (`VARCHAR(64)`) |
| Administrator status survives deactivation | FR-IDN-019 | T (`deactivate`) |
| Last active administrator kept | FR-ACC-016, FR-IDN-020 | S |
| Deactivation: refused for the last owner; revokes tokens and removes roles | FR-IDN-012, FR-IDN-018 | S |

### Project, ProjectRole

```rust
pub struct Project { pub id: ProjectId, name: ProjectName, state: ProjectState } // name immutable (FR-PRJ-007)
pub struct ProjectRole { pub id: ProjectRoleId, project: ProjectId, user: UserId, pub role: Role }
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewProject::new(name)` | State `provisioning`. | FR-PRJ-005, FR-PRJ-008; [creation](data-integrity-and-concurrency.md#project-provisioning-and-deletion) step 1 |
| `Project::activate()` | `provisioning → active`; refuses any other current state. | DM2; [creation](data-integrity-and-concurrency.md#project-provisioning-and-deletion) step 3 |
| `Project::start_deletion()` | `active → deleting`; refuses any other current state. | FR-PRJ-009; [deletion](data-integrity-and-concurrency.md#project-provisioning-and-deletion) step 1 |
| `NewProjectRole::new(project, user, role)` | No rule beyond the types. `project` and `user` never change; `role` changes in place ([data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#other-composite-operations), Role change). | FR-ACC-002, FR-ACC-009, FR-ACC-015 |

Recovery deletes a project left in `provisioning` or `deleting`; that is a row deletion, not a state change.

| Invariant | Source | Where |
|-----------|--------|-------|
| Name valid and unique on the platform | FR-PRJ-005, FR-PRJ-006 | T, D |
| State changes only `provisioning → active → deleting` | [data-integrity-and-concurrency.md](data-integrity-and-concurrency.md#project-provisioning-and-deletion) | T (methods) |
| One role per user per project | FR-ACC-002 | D (UNIQUE) |
| Roles only for existing profiles | FR-ACC-018 | D (FK) |
| At least one owner; one named at creation | FR-ACC-014, FR-ACC-015 | S |
| Deletion removes roles | FR-PRJ-009 | D (cascade) |

### Token

```rust
pub struct Token {
    pub id: TokenId,
    user: UserId,
    kind: TokenKind,                   // immutable (FR-AUTH-062)
    deviceid: CliDeviceId,             // a Gui token is unrepresentable (FR-AUTH-023)
    access_hash: CredentialHash,       // current access credential, or the setup token
    access_expiresdt: UtcDateTime,
    issueddt: UtcDateTime,             // immutable (FR-AUTH-026)
    refresheddt: UtcDateTime,          // FR-AUTH-049
    expiresdt: UtcDateTime,            // login: refresheddt + 30 days; setup-token: issueddt + 365 days
    revoked: bool,
}
pub struct RefreshCredential { pub id: RefreshCredentialId, token: TokenId, secret_hash: CredentialHash, issueddt: UtcDateTime, replaced: bool }
pub struct AuthCode { code_hash: CredentialHash, user: UserId, kind: TokenKind, deviceid: CliDeviceId,
                      challenge: PkceChallenge, redirect: RedirectTarget, createddt: UtcDateTime,
                      expiresdt: UtcDateTime, used: bool, token: Option<TokenId> }
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `NewToken::login(user, deviceid, access_hash, at)` | `kind` `Login`; `issueddt` = `refresheddt` = `at`; `access_expiresdt` = `at` + 8 h; `expiresdt` = `at` + 30 days; not revoked. The business layer creates the first `NewRefreshCredential` (`issueddt` = `at`) in the same transaction. | FR-AUTH-002, FR-AUTH-009, FR-AUTH-025, FR-AUTH-026, FR-AUTH-049 |
| `NewToken::setup(user, deviceid, access_hash, at)` | `kind` `SetupToken`; `issueddt` = `refresheddt` = `at`; `access_expiresdt` = `expiresdt` = `at` + 365 days. | FR-AUTH-058, FR-AUTH-059 |
| `refresh(access_hash, at)` | New `access_hash`; `access_expiresdt` = `at` + 8 h; `refresheddt` = `at`; `expiresdt` = `at` + 30 days. Refuses a `SetupToken`, a revoked token, and `at` ≥ `expiresdt`. | FR-AUTH-039, FR-AUTH-040, FR-AUTH-049, FR-AUTH-059 |
| `is_expired(now)`, `is_access_expired(now)`, `AuthCode::is_expired(now)` | Expired from the moment `now` reaches the expiry: the only comparisons of an expiry in the server, but the SQL ones (rmp #302). | FR-AUTH-002, FR-AUTH-026, FR-AUTH-041, FR-AUTH-052 |
| `revoke()` | `revoked` = true. Refuses a revoked token. Deactivation revokes only the user's tokens not yet revoked, so FR-AUTH-028 never refuses it. | FR-AUTH-004, FR-AUTH-028, FR-AUTH-043, FR-IDN-012 |
| `RefreshCredential::replace()` | `replaced` = true. Refuses a replaced credential: its reuse is detected by the business layer before (FR-AUTH-053). | FR-AUTH-039 |
| `NewAuthCode::new(…, at)` | `createddt` = `at`, `expiresdt` = `at` + 10 min, not used. | FR-AUTH-052 |
| `AuthCode::redeem(at)` | `used` = true. Refuses a used code and `at` ≥ `expiresdt`. | FR-AUTH-052 |
| `AuthCode::record_token(token)` | `token` = the token the redemption created, in the same transaction. Refuses an unused code or one already recorded. A second use revokes that token. | FR-AUTH-052, FR-AUTH-071, FR-AUD-016 |

Every constructor that adds a duration refuses a result past the largest representable `UtcDateTime` (`TokenExpiryOutOfRange`), a technical guard that cannot occur in practice; the business layer maps it to `INTERNAL`.

| Invariant | Source | Where |
|-----------|--------|-------|
| `kind`, `issueddt` and `deviceid` never change; `expiresdt` changes only by refresh | FR-AUTH-009, FR-AUTH-026, FR-AUTH-062 | T (private fields, no setter) |
| Bound to one valid device id | FR-AUTH-009, FR-AUTH-023 | T, D |
| `refresheddt ≥ issueddt`; `expiresdt > issueddt` | FR-AUTH-026, FR-AUTH-049 | T, D |
| A setup token has no refresh credential | FR-AUTH-059 | T (`refresh` refuses), S |
| Each refresh credential is used at most once; reuse of a kept replaced credential revokes the token | FR-AUTH-039, FR-AUTH-053, FR-AUTH-070 | T (`replace`), S (under lock) |
| A login code completes at most one login, within 10 min; a second use revokes the token of the first | FR-AUTH-052, FR-AUTH-071 | T (`redeem`), D (`ck_auth_codes_token`), S (under lock) |
| Effective permission = the user's current role; none without a role, administrators included | FR-AUTH-008, FR-AUTH-046 | S (per request) |
| Deactivated users obtain no token | FR-AUTH-036, FR-IDN-014 | S (no session for consent; check at exchange) |

### Session

```rust
pub struct Session {
    id_hash: SessionIdHash,            // the cookie value itself is never stored
    user: UserId,
    csrf_token: [u8; 32],
    createddt: UtcDateTime,            // absolute timeout reference
    lastseendt: UtcDateTime,           // idle timeout reference
}
```

| Operation | Effect; **T** refusal | Source |
|-----------|-----------------------|--------|
| `Session::new(id_hash, user, csrf_token, at)` | `createddt` = `lastseendt` = `at`, the UTC date-time of login. | [SE2](security.md#website-sessions), DM3 |
| `touch(at)` | `lastseendt` = `at`, the UTC date-time of the request. Refuses `at` < `createddt`. | [SE2](security.md#website-sessions) (per request) |

| Invariant | Source | Where |
|-----------|--------|-------|
| Expires after the idle or the absolute timeout | decision U ([security.md](security.md#website-sessions)) | S (per request) |
| No session for a deactivated user | FR-IDN-014 | S (deleted in the deactivation transaction; login refused) |
| `lastseendt ≥ createddt` | SE2 | T (`new`, `touch`), D (`ck_sessions_seen`) |

## Entity-relationship diagrams

Solid lines are FKs. The dotted line (`..`) is a logical reference with no FK ([database-schema.md](database-schema.md#decisions) D10).

### Central database `planner`

```mermaid
erDiagram
    users ||--o{ project_roles : "holds"
    projects ||--o{ project_roles : "has"
    users ||--o{ tokens : "issues"
    users ||--o{ sessions : "signed in as"
    tokens ||--o{ refresh_credentials : "rotates"
    users ||--o{ auth_codes : "authorises"
    users ||..o{ audit_log : "performs (logical)"
```

### Project database `planner_<project>`

```mermaid
erDiagram
    work_items |o--o{ work_items : "parent of"
    sprints |o--o{ work_items : "assigned"
    releases |o--o{ work_items : "assigned"
    work_items ||--o{ comments : "has"
    work_items ||--o{ blockings : "blocks (Issue)"
    work_items ||--o{ blockings : "is blocked"
    work_items ||--o{ work_item_tags : "tagged"
    tags ||--o{ work_item_tags : "applied"
    boards ||--|{ board_columns : "has"
    tags |o--o{ board_columns : "defines"
    board_columns ||--o{ board_cards : "orders"
    work_items ||--o{ board_cards : "shown as"
    project_settings {
        tinyint id
    }
    audit_log {
        mediumint user_id "logical ref to planner.users"
    }
    schema_version {
        tinyint id
    }
```
