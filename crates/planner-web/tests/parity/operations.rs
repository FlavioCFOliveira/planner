//! The operations offered by both applications, and the routes offered by one only.
//!
//! **To add a route** offered by both: add an [`Operation`] to [`operations`], with the business
//! method it asks and its fields; `cases.rs` makes the cases. A route of one application only goes
//! to [`ONE_PATH_ONLY`], with the requirement that says so.

use crate::cases::{
    ABSENT, CLEARED, EMAIL, EMPTY, EMPTY_AMONG_OTHERS, EMPTY_TEXT, EVERY_FIELD, Extra, FRACTION,
    NEGATIVE, NOT_A_NUMBER, NOTHING_SENT, OTHER, REPEATED, SPACES, TOO_BIG, TWICE, UNKNOWN, VALID,
};

/// One operation offered by both applications under the same method and path (`/api/v1` before it
/// on the WEB API).
pub struct Operation {
    /// Its name in the failure messages and in `differences.rs`.
    pub name: &'static str,
    /// The HTTP method.
    pub method: &'static str,
    /// The path, with the names of the WEBSITE for its parameters.
    pub route: &'static str,
    /// The ids of the path, in order, those of the typical fixture.
    pub ids: &'static [u32],
    /// The business method the WEBSITE asks, `unit.method`.
    pub website: &'static str,
    /// The business method the WEB API asks.
    pub web_api: &'static str,
    /// What the request carries.
    pub input: Input,
    /// Requests that the kinds of the fields do not give.
    pub extra: Vec<Extra>,
    /// Members of the business input that stay empty when every field is sent, as `{:?}` writes
    /// them, by requirement.
    pub left_empty: &'static [&'static str],
    /// A query string the WEBSITE needs to draw its answer.
    pub website_needs: &'static str,
    /// The WEBSITE says in another parameter, too, which Work Item its page shows, always that of the
    /// fixture: other ids are not tried.
    pub fixture_id: bool,
}

/// What a request carries besides its path.
pub enum Input {
    /// Nothing.
    Nothing,
    /// The fields of a form and of a JSON body.
    Fields(Vec<Field>),
    /// A form and a JSON body whose requests are all in [`Operation::extra`], a valid one first.
    ByHand,
    /// The parameters of a query string.
    Query(Vec<Field>),
    /// The page of a list.
    Pages,
    /// The filter of a list, and its page.
    FilteredPages,
    /// The filter of a board.
    Filter,
    /// The filter of the cards of a column, and their offset.
    FilteredCards,
}

/// One field of a form, of a JSON body or of a query string.
#[derive(Clone)]
pub struct Field {
    /// Its name in the form.
    pub form: &'static str,
    /// Its name in the JSON body.
    pub json: &'static str,
    /// A valid value.
    pub valid: &'static str,
    /// What it holds, which gives its cases.
    pub kind: Kind,
}

/// What a field holds.
#[derive(Clone)]
pub enum Kind {
    /// A text, with other texts worth trying.
    Text {
        /// Whether an empty value clears it (`null` in JSON).
        clears: bool,
        /// Other values, passed on as given.
        also: &'static [&'static str],
    },
    /// A whole number up to this one.
    Number(u32),
    /// A user: an id, or on the WEB API an e-mail address.
    User,
    /// Tags, each by its id or its written form: a repeated form field, a JSON array.
    Tags,
    /// A number that the business layer reads from its text.
    NumberAsText,
}

const fn field(name: &'static str, valid: &'static str, kind: Kind) -> Field {
    Field {
        form: name,
        json: name,
        valid,
        kind,
    }
}

/// A text that cannot be cleared.
const fn text(name: &'static str, valid: &'static str) -> Field {
    text_or(name, valid, &[])
}

/// A text that cannot be cleared, with other values to try.
const fn text_or(name: &'static str, valid: &'static str, also: &'static [&'static str]) -> Field {
    field(
        name,
        valid,
        Kind::Text {
            clears: false,
            also,
        },
    )
}

/// A text that an empty value clears, with other values to try.
const fn optional(name: &'static str, valid: &'static str, also: &'static [&'static str]) -> Field {
    field(name, valid, Kind::Text { clears: true, also })
}

/// The id of a Work Item or of a user.
const fn id32(name: &'static str, valid: &'static str) -> Field {
    field(name, valid, Kind::Number(u32::MAX))
}

/// The id of a Sprint, a Release, a board or a column.
const fn id16(name: &'static str, valid: &'static str) -> Field {
    field(name, valid, Kind::Number(65_535))
}

/// The form field `tag`, repeated, and the JSON member `tags`.
const fn tags() -> Field {
    Field {
        form: "tag",
        json: "tags",
        valid: "3",
        kind: Kind::Tags,
    }
}

/// Values of a date.
const DATES: &[&str] = &[
    "2026-02-30",
    "07/12/2026",
    "2026-12-07T00:00:00Z",
    "0026-12-01",
    "0999-12-31",
    "1000-01-01",
    "9999-12-31",
    "10000-01-01",
];

/// Values of `starteddt`: without `Z`, with 1 to 4 fractional digits, with an offset, with spaces
/// inside, a date alone.
const DATE_TIMES: &[&str] = &[
    "2026-12-07T10:11:12",
    "2026-12-07T10:11",
    "2026-12-07T10:11:12.2Z",
    "2026-12-07T10:11:12.25Z",
    "2026-12-07T10:11:12.250Z",
    "2026-12-07T10:11:12.2501Z",
    "2026-12-07T10:11:12.250",
    "2026-12-07T10:11:12+01:00",
    "2026-12-07 10:11:12",
    "2026-12-07",
    "0026-12-01T09:00:00Z",
    "0999-12-31T23:59:59.999Z",
    "1000-01-01T00:00:00Z",
    "1000-01-01T00:30:00+01:00",
    "9999-12-31T23:59:59.999Z",
    "9999-12-31T23:30:00-01:00",
    "10000-01-01T00:00:00Z",
];

/// An operation without input that asks `business` through both applications.
fn operation(
    name: &'static str,
    (method, route): (&'static str, &'static str),
    ids: &'static [u32],
    business: &'static str,
) -> Operation {
    Operation {
        name,
        method,
        route,
        ids,
        website: business,
        web_api: business,
        input: Input::Nothing,
        extra: Vec::new(),
        left_empty: &[],
        website_needs: "",
        fixture_id: false,
    }
}

impl Operation {
    /// Another business method on the WEBSITE, which reads more for its page; the inputs are
    /// compared all the same.
    fn website_asks(self, website: &'static str) -> Self {
        Self { website, ..self }
    }

    fn input(self, input: Input) -> Self {
        Self { input, ..self }
    }

    fn fields(self, fields: Vec<Field>) -> Self {
        self.input(Input::Fields(fields))
    }

    fn extra(self, extra: Vec<Extra>) -> Self {
        Self { extra, ..self }
    }
}

/// Every operation offered by both applications.
#[allow(clippy::too_many_lines, reason = "one table, one row per operation")]
pub fn operations() -> Vec<Operation> {
    vec![
        // Projects and members.
        operation(
            "List projects",
            ("GET", "/projects"),
            &[],
            "projects.list_projects",
        )
        .input(Input::FilteredPages)
        .extra(search_filters()),
        operation(
            "Read a project",
            ("GET", "/projects/{p}"),
            &[],
            "projects.get_settings",
        ),
        operation(
            "Edit a project",
            ("PATCH", "/projects/{p}"),
            &[],
            "projects.update_settings",
        )
        .fields(vec![optional("desc", "A project.", &[])]),
        operation(
            "List members",
            ("GET", "/projects/{p}/members"),
            &[],
            "access.list_members",
        )
        .input(Input::FilteredPages)
        .extra(member_filters()),
        operation(
            "Add a member",
            ("POST", "/projects/{p}/members"),
            &[],
            "access.add_member",
        )
        .fields(vec![
            field("user", "3", Kind::User),
            text_or("role", "member", &["Owner", "admin"]),
        ]),
        operation(
            "Change the role of a member",
            ("PATCH", "/projects/{p}/members/{user_id}"),
            &[3],
            "access.update_member",
        )
        .fields(vec![text_or("role", "viewer", &["Owner", "admin"])]),
        operation(
            "Remove a member",
            ("DELETE", "/projects/{p}/members/{user_id}"),
            &[3],
            "access.remove_member",
        ),
        operation(
            "Search users",
            ("GET", "/projects/{p}/user-search"),
            &[],
            "access.search_project_users",
        )
        .input(Input::Query(vec![text_or(
            "q",
            "ana",
            &["a", "%", "ana silva"],
        )])),
        // Users.
        operation(
            "Read a user",
            ("GET", "/users/{id}"),
            &[3],
            "identity.user_card",
        ),
        operation(
            "Read a photo",
            ("GET", "/users/{id}/photo"),
            &[3],
            "identity.user_photo",
        )
        .extra(vec![Extra::no_photo()]),
        // Work Items.
        operation(
            "List Work Items",
            ("GET", "/projects/{p}/workitems"),
            &[],
            "work_items.list_work_items",
        )
        .website_asks("work_items.list_work_item_rows")
        .input(Input::FilteredPages),
        operation(
            "Create a Work Item",
            ("POST", "/projects/{p}/workitems"),
            &[],
            "work_items.create_work_item",
        )
        .fields(vec![
            text_or("kind", "task", &["Task", "bug"]),
            text("title", "Pay by card"),
            text("desc", "As agreed."),
            id32("parent", "11"),
            optional("planstart", "2026-12-07", DATES),
            optional("planend", "2026-12-08", DATES),
            optional("starteddt", "2026-12-07T10:11:12Z", DATE_TIMES),
            id16("sprint", "2"),
            id16("release", "1"),
            field("assignee", "2", Kind::User),
            tags(),
        ]),
        operation(
            "Read a Work Item",
            ("GET", "/projects/{p}/workitems/{id}"),
            &[10],
            "work_items.get_work_item",
        )
        .website_asks("work_items.work_item_page"),
        operation(
            "Edit a Work Item",
            ("PATCH", "/projects/{p}/workitems/{id}"),
            &[10],
            "work_items.update_work_item",
        )
        .fields(vec![
            text_or("kind", "task", &["Task", "bug"]),
            text("title", "Pay by card"),
            text("desc", "As agreed."),
            id32("parent", "11"),
            optional("planstart", "2026-12-07", DATES),
            optional("planend", "2026-12-08", DATES),
            optional("starteddt", "2026-12-07T10:11:12Z", DATE_TIMES),
            text_or("starteddt_stored", "2026-12-07T10:11:12.250Z", DATE_TIMES),
            id16("sprint", "2"),
            id16("release", "1"),
            field("assignee", "2", Kind::User),
        ])
        .extra(vec![
            Extra::body(
                "starteddt",
                "the stored value without its milliseconds",
                "starteddt=2026-12-01T09:00:00&starteddt_stored=2026-12-01T09:00:00.750Z",
                r#"{"starteddt":"2026-12-01T09:00:00","starteddt_stored":"2026-12-01T09:00:00.750Z"}"#,
            ),
            Extra::body(
                "starteddt",
                "another value than the one stored",
                "starteddt=2026-12-01T09:00:01&starteddt_stored=2026-12-01T09:00:00.750Z",
                r#"{"starteddt":"2026-12-01T09:00:01","starteddt_stored":"2026-12-01T09:00:00.750Z"}"#,
            ),
        ]),
        operation(
            "Edit several Work Items",
            ("POST", "/projects/{p}/workitems/bulk"),
            &[],
            "work_items.bulk_update_work_items",
        )
        .input(Input::ByHand)
        .extra(bulk_edit_requests()),
        operation(
            "Delete a Work Item",
            ("DELETE", "/projects/{p}/workitems/{id}"),
            &[10],
            "work_items.delete_work_item",
        ),
        operation(
            "Close a Work Item",
            ("POST", "/projects/{p}/workitems/{id}/close"),
            &[10],
            "work_items.close_work_item",
        ),
        operation(
            "Reopen a Work Item",
            ("POST", "/projects/{p}/workitems/{id}/reopen"),
            &[10],
            "work_items.reopen_work_item",
        ),
        operation(
            "Apply a tag",
            ("PUT", "/projects/{p}/workitems/{id}/tags/{tag_id}"),
            &[10, 3],
            "work_items.apply_tag",
        ),
        operation(
            "Remove a tag",
            ("DELETE", "/projects/{p}/workitems/{id}/tags/{tag_id}"),
            &[10, 3],
            "work_items.remove_tag",
        ),
        // The WEBSITE says which of the two Work Items its page shows.
        Operation {
            website_needs: "shown=10",
            fixture_id: true,
            ..operation(
                "Add a blocking link",
                ("PUT", "/projects/{p}/workitems/{id}/blocks/{blocked_id}"),
                &[10, 12],
                "work_items.add_blocking",
            )
        },
        Operation {
            website_needs: "shown=10",
            fixture_id: true,
            ..operation(
                "Remove a blocking link",
                ("DELETE", "/projects/{p}/workitems/{id}/blocks/{blocked_id}"),
                &[10, 12],
                "work_items.remove_blocking",
            )
        },
        // Comments.
        operation(
            "List comments",
            ("GET", "/projects/{p}/workitems/{id}/comments"),
            &[10],
            "comments.list_comments",
        )
        .input(Input::Pages),
        operation(
            "Create a comment",
            ("POST", "/projects/{p}/workitems/{id}/comments"),
            &[10],
            "comments.create_comment",
        )
        .fields(vec![
            text_or("kind", "NOTE", &["note", "OTHER"]),
            text("text", "Done."),
        ]),
        operation(
            "Read a comment",
            ("GET", "/projects/{p}/comments/{id}"),
            &[1],
            "comments.get_comment",
        ),
        operation(
            "Edit a comment",
            ("PATCH", "/projects/{p}/comments/{id}"),
            &[1],
            "comments.update_comment",
        )
        .fields(vec![text("text", "Done.")]),
        operation(
            "Delete a comment",
            ("DELETE", "/projects/{p}/comments/{id}"),
            &[1],
            "comments.delete_comment",
        ),
        // Tags.
        operation(
            "List tags",
            ("GET", "/projects/{p}/tags"),
            &[],
            "tags.list_tags",
        )
        .input(Input::FilteredPages)
        .extra(tag_filters()),
        operation(
            "Create a tag",
            ("POST", "/projects/{p}/tags"),
            &[],
            "tags.create_tag",
        )
        .fields(tag_fields())
        .extra(vec![no_colour()]),
        operation(
            "Read a tag",
            ("GET", "/projects/{p}/tags/{id}"),
            &[3],
            "tags.get_tag",
        ),
        operation(
            "Edit a tag",
            ("PATCH", "/projects/{p}/tags/{id}"),
            &[3],
            "tags.update_tag",
        )
        .fields(tag_fields())
        .extra(vec![no_colour()]),
        operation(
            "Delete a tag",
            ("DELETE", "/projects/{p}/tags/{id}"),
            &[3],
            "tags.delete_tag",
        ),
        // Sprints.
        operation(
            "List Sprints",
            ("GET", "/projects/{p}/sprints"),
            &[],
            "sprints.list_sprints",
        )
        .input(Input::FilteredPages)
        .extra(planning_filters()),
        operation(
            "Create a Sprint",
            ("POST", "/projects/{p}/sprints"),
            &[],
            "sprints.create_sprint",
        )
        .fields(sprint_fields()),
        operation(
            "Read a Sprint",
            ("GET", "/projects/{p}/sprints/{id}"),
            &[2],
            "sprints.get_sprint",
        ),
        operation(
            "Edit a Sprint",
            ("PATCH", "/projects/{p}/sprints/{id}"),
            &[2],
            "sprints.update_sprint",
        )
        .fields(sprint_fields()),
        operation(
            "Delete a Sprint",
            ("DELETE", "/projects/{p}/sprints/{id}"),
            &[2],
            "sprints.delete_sprint",
        ),
        operation(
            "Activate a Sprint",
            ("POST", "/projects/{p}/sprints/{id}/activate"),
            &[2],
            "sprints.activate_sprint",
        ),
        operation(
            "Close a Sprint",
            ("POST", "/projects/{p}/sprints/{id}/close"),
            &[2],
            "sprints.close_sprint",
        ),
        // Releases.
        operation(
            "List Releases",
            ("GET", "/projects/{p}/releases"),
            &[],
            "releases.list_releases",
        )
        .input(Input::FilteredPages)
        .extra(planning_filters()),
        operation(
            "Create a Release",
            ("POST", "/projects/{p}/releases"),
            &[],
            "releases.create_release",
        )
        .fields(release_fields()),
        operation(
            "Read a Release",
            ("GET", "/projects/{p}/releases/{id}"),
            &[1],
            "releases.get_release",
        ),
        operation(
            "Edit a Release",
            ("PATCH", "/projects/{p}/releases/{id}"),
            &[1],
            "releases.update_release",
        )
        .fields(release_fields()),
        operation(
            "Delete a Release",
            ("DELETE", "/projects/{p}/releases/{id}"),
            &[1],
            "releases.delete_release",
        ),
        operation(
            "Release a Release",
            ("POST", "/projects/{p}/releases/{id}/release"),
            &[1],
            "releases.release_release",
        )
        .fields(vec![text_or("releaseddt", "2026-12-07", DATES)]),
        // Boards.
        operation(
            "List boards",
            ("GET", "/projects/{p}/boards"),
            &[],
            "boards.list_boards",
        )
        .input(Input::FilteredPages)
        .extra(search_filters()),
        operation(
            "Create a board",
            ("POST", "/projects/{p}/boards"),
            &[],
            "boards.create_board",
        )
        .fields(vec![text("name", "Delivery"), tags()]),
        operation(
            "Read a board",
            ("GET", "/projects/{p}/boards/{id}"),
            &[1],
            "boards.get_board",
        )
        .input(Input::Filter),
        Operation {
            // The configuration that the change started from has its requests below; without it,
            // the request goes on to business, which refuses it (FR-KBN-083).
            left_empty: &["base: None"],
            ..operation(
                "Edit a board",
                ("PATCH", "/projects/{p}/boards/{id}"),
                &[1],
                "boards.update_board",
            )
            .fields(vec![text("name", "Delivery"), tags()])
            .extra(base_requests())
        },
        operation(
            "Add a column to a board",
            ("POST", "/projects/{p}/boards/{id}/columns"),
            &[1],
            "boards.add_column",
        )
        .fields(vec![id16("tag", "3")])
        .extra(vec![Extra::body(
            "tag",
            "by written form",
            "tag=p%3A%3Ahigh",
            r#"{"tag":"p::high"}"#,
        )]),
        operation(
            "Remove a column of a board",
            ("DELETE", "/projects/{p}/boards/{id}/columns/{column_id}"),
            &[1, 2],
            "boards.remove_column",
        ),
        operation(
            "Move a column of a board",
            ("PUT", "/projects/{p}/boards/{id}/columns/{column_id}/place"),
            &[1, 2],
            "boards.place_column",
        )
        .fields(vec![
            id16("anchor", "3"),
            text_or("place", "before", &["after", "BEFORE", "start"]),
        ]),
        operation(
            "Delete a board",
            ("DELETE", "/projects/{p}/boards/{id}"),
            &[1],
            "boards.delete_board",
        ),
        operation(
            "List the cards of a column",
            ("GET", "/projects/{p}/boards/{id}/columns/{column_id}/cards"),
            &[1, 2],
            "boards.column_cards",
        )
        .input(Input::FilteredCards),
        operation(
            "Set a WIP limit",
            ("PATCH", "/projects/{p}/boards/{id}/columns/{column_id}"),
            &[1, 2],
            "boards.set_wip_limit",
        )
        .fields(vec![field("wip_limit", "5", Kind::NumberAsText)]),
        operation(
            "Move a card",
            ("POST", "/projects/{p}/boards/{id}/moves"),
            &[1],
            "boards.move_card",
        )
        .fields(vec![
            id32("wiid", "10"),
            id16("from", "1"),
            id16("to", "2"),
            id32("anchor", "11"),
            text_or("place", "after", &["AFTER", "start"]),
        ]),
        operation(
            "Reorder a column",
            ("PUT", "/projects/{p}/boards/{id}/columns/{column_id}/order"),
            &[1, 2],
            "boards.reorder_column",
        )
        .input(Input::ByHand)
        .extra(reorder_requests()),
        // Views.
        operation(
            "Read the Gantt chart",
            ("GET", "/projects/{p}/gantt"),
            &[],
            "views.gantt",
        )
        .input(Input::Query(vec![
            id16("sprint", "2"),
            id16("release", "1"),
        ])),
        operation(
            "Read the audit log",
            ("GET", "/projects/{p}/audit"),
            &[],
            "audit.project_audit",
        )
        .input(Input::FilteredPages)
        .extra(audit_filters()),
    ]
}

fn tag_fields() -> Vec<Field> {
    vec![
        text_or("name", "bug", &["Bug", "a b"]),
        optional("value", "high", &["High"]),
        optional("color", "#1122aa", &["#1122AA", "red"]),
        optional("desc", "A defect.", &[]),
    ]
}

/// The checkbox "No colour" of the tag form, beside a colour well that always holds one.
fn no_colour() -> Extra {
    Extra::body(
        "color",
        "no colour chosen",
        "name=bug&color=%231122aa&color_none=1",
        r#"{"name":"bug","color":null}"#,
    )
}

/// The filter of the Sprint list and of the Release list, beside what [`Input::FilteredPages`] tries:
/// each state of both, a state that no list has, and what FR-SPR-039 refuses. The business layer
/// tells them apart, so both lists try them all.
fn planning_filters() -> Vec<Extra> {
    vec![
        Extra::query("state", "planned", "state=planned"),
        Extra::query("state", "active", "state=active"),
        Extra::query("state", "closed", "state=closed"),
        Extra::query("state", "unreleased", "state=unreleased"),
        Extra::query("state", "released", "state=released"),
        Extra::query("state", "in capitals", "state=PLANNED"),
        Extra::query("state", "with a space after it", "state=planned%20"),
        Extra::query("state", "nothing and a value", "state=&state=planned"),
        Extra::query("search", "an id and spaces", "search=%20%232%20"),
        Extra::query("search", "accents", "search=Vers%C3%A3o"),
        Extra::query("state and search", "a Sprint", "state=planned&search=pay"),
        Extra::query(
            "state and search",
            "a Release",
            "state=unreleased&search=pay",
        ),
        Extra::query(
            "state and search",
            "twice each",
            "state=planned&search=a&search=b&state=active",
        ),
        Extra::query(
            "state and search",
            "the same twice each",
            "state=planned&search=pay&state=planned&search=pay",
        ),
        Extra::query("state", "with another operator", "not%5Bstate%5D=planned"),
        Extra::query("search", "with an operator", "not%5Bsearch%5D=pay"),
        Extra::query("name", UNKNOWN, "name=pay"),
        Extra::query(
            "state and search",
            "of a Sprint, with an order and a limit",
            "state=planned&search=pay&limit=10&order=desc",
        ),
        Extra::query(
            "state and search",
            "of a Release, with an order and a limit",
            "state=unreleased&search=pay&limit=10&order=desc",
        ),
        Extra::query("search", "the id of the fixture", "search=%232"),
    ]
}

/// The filter of the tag list, beside what [`Input::FilteredPages`] tries: each type, and what
/// FR-TAG-022 refuses.
fn tag_filters() -> Vec<Extra> {
    vec![
        Extra::query("type", "simple", "type=simple"),
        Extra::query("type", "scoped", "type=scoped"),
        Extra::query("type", "in capitals", "type=SCOPED"),
        Extra::query("type", "nothing", "type="),
        Extra::query("type", "nothing and a value", "type=&type=simple"),
        Extra::query("type", "with a space after it", "type=simple%20"),
        Extra::query("type", "with another operator", "not%5Btype%5D=simple"),
        Extra::query("type", "one of", "or%5Btype%5D=simple"),
        Extra::query("search", "a written form", "search=prio%3A%3A1"),
        Extra::query("search", "an id and spaces", "search=%20%232%20"),
        Extra::query("search", "with an operator", "not%5Bsearch%5D=prio"),
        Extra::query("search", "the id of the fixture", "search=%232"),
        Extra::query("type and search", "a tag", "type=scoped&search=prio"),
        Extra::query(
            "type and search",
            "twice each",
            "type=simple&search=a&search=b&type=scoped",
        ),
        Extra::query(
            "type and search",
            "the same twice each",
            "type=scoped&search=prio&type=scoped&search=prio",
        ),
        Extra::query(
            "type and search",
            "with an order and a limit",
            "type=scoped&search=prio&limit=10&order=desc",
        ),
        Extra::query("name", UNKNOWN, "name=prio"),
        Extra::query("role", UNKNOWN, "role=owner"),
    ]
}

/// The filter of the lists of projects and of boards, beside what [`Input::FilteredPages`] tries: a free
/// text alone, so any other name is refused (FR-PRJ-032, FR-KBN-085).
fn search_filters() -> Vec<Extra> {
    vec![
        Extra::query("search", "accents", "search=%C3%89QUIPE"),
        Extra::query("search", "an id and spaces", "search=%20%232%20"),
        Extra::query("search", "with an operator", "or%5Bsearch%5D=a"),
        Extra::query(
            "search",
            "with an order and a limit",
            "search=pay&limit=10&order=desc",
        ),
        Extra::query("name", UNKNOWN, "name=pay"),
        Extra::query("state", UNKNOWN, "state=active"),
    ]
}

/// The filter of an audit log, beside what [`Input::FilteredPages`] tries: each action, the two days, and
/// what FR-AUD-024 refuses.
fn audit_filters() -> Vec<Extra> {
    vec![
        Extra::query("action", "create", "action=create"),
        Extra::query("action", "modify", "action=modify"),
        Extra::query("action", "delete", "action=delete"),
        Extra::query("action", "in capitals", "action=CREATE"),
        Extra::query("action", "nothing", "action="),
        Extra::query("action", "with a space after it", "action=create%20"),
        Extra::query("action", "twice", "action=create&action=delete"),
        Extra::query("action", "with another operator", "not%5Baction%5D=create"),
        Extra::query("from", "a day", "from=2026-12-01"),
        Extra::query("from", "nothing", "from="),
        Extra::query("from", "no day of the calendar", "from=2026-02-30"),
        Extra::query("from", "a date-time", "from=2026-12-01T00:00:00Z"),
        Extra::query("from", "out of the range of dates", "from=0999-12-31"),
        Extra::query("from", "twice", "from=2026-12-01&from=2026-12-02"),
        Extra::query("to", "a day", "to=2026-12-07"),
        Extra::query("to", "another format", "to=07%2F12%2F2026"),
        Extra::query("to", "one of", "or%5Bto%5D=2026-12-07"),
        Extra::query("from and to", "one day", "from=2026-12-01&to=2026-12-01"),
        Extra::query(
            "from and to",
            "the last before the first",
            "from=2026-12-07&to=2026-12-01",
        ),
        Extra::query("search", "an entry", "search=%2310"),
        Extra::query(
            "every field",
            "with an order and a limit",
            "action=modify&from=2026-12-01&to=2026-12-07&search=ana&limit=10&order=asc",
        ),
        Extra::query("user", UNKNOWN, "user=2"),
    ]
}

/// The filter of the member list, beside what [`Input::FilteredPages`] tries: each role, and what
/// FR-ACC-028 refuses.
fn member_filters() -> Vec<Extra> {
    vec![
        Extra::query("role", "owner", "role=owner"),
        Extra::query("role", "member", "role=member"),
        Extra::query("role", "viewer", "role=viewer"),
        Extra::query("role", "in capitals", "role=OWNER"),
        Extra::query("role", "nothing", "role="),
        Extra::query("role", "nothing and a value", "role=&role=owner"),
        Extra::query("role", "with a space after it", "role=owner%20"),
        Extra::query("role", "with another operator", "not%5Brole%5D=owner"),
        Extra::query("role", "one of", "or%5Brole%5D=owner"),
        Extra::query("search", "accents", "search=JOS%C3%89"),
        Extra::query("search", "an e-mail address", "search=ana%40example.com"),
        Extra::query("search", "an id and spaces", "search=%20%232%20"),
        Extra::query("search", "with an operator", "not%5Bsearch%5D=ana"),
        Extra::query("search", "the id of the fixture", "search=%232"),
        Extra::query("role and search", "a member", "role=owner&search=ana"),
        Extra::query(
            "role and search",
            "twice each",
            "role=owner&search=a&search=b&role=viewer",
        ),
        Extra::query(
            "role and search",
            "the same twice each",
            "role=owner&search=ana&role=owner&search=ana",
        ),
        Extra::query(
            "role and search",
            "with an order and a limit",
            "role=owner&search=ana&limit=10&order=desc",
        ),
        Extra::query("email", UNKNOWN, "email=ana"),
        Extra::query("type", UNKNOWN, "type=simple"),
    ]
}

fn sprint_fields() -> Vec<Field> {
    vec![
        text("name", "Sprint 15"),
        optional("goal", "Parity.", &[]),
        text_or("startdt", "2026-12-07", DATES),
        text_or("enddt", "2026-12-18", DATES),
    ]
}

fn release_fields() -> Vec<Field> {
    vec![
        text("name", "1.0.0"),
        optional("desc", "The first one.", &[]),
        optional("plandt", "2026-12-07", DATES),
        optional("releaseddt", "2026-12-08", DATES),
    ]
}

/// The two forms of the reorder, alone and mixed: several cards in their new order, or one card
/// and an end. The form field `wiid` serves both; the JSON body has `wiids` and `wiid`.
/// The form cannot say `{"wiid":10}`, one card without a place: its `wiid=10` is an order of one
/// card, `{"wiids":[10]}`.
#[allow(clippy::too_many_lines, reason = "one table, one row per request")]
fn reorder_requests() -> Vec<Extra> {
    [
        (
            "wiid",
            "several cards",
            "wiid=12&wiid=10",
            r#"{"wiids":[12,10]}"#,
        ),
        ("(body)", NOTHING_SENT, "", "{}"),
        ("wiid", TWICE, "wiid=10&wiid=10", r#"{"wiids":[10,10]}"#),
        ("wiid", "one card", "wiid=10", r#"{"wiids":[10]}"#),
        ("wiid", EMPTY, "wiid=", r#"{"wiids":[""]}"#),
        (
            "wiid",
            EMPTY_AMONG_OTHERS,
            "wiid=10&wiid=",
            r#"{"wiids":[10,""]}"#,
        ),
        ("wiid", NOT_A_NUMBER, "wiid=abc", r#"{"wiids":["abc"]}"#),
        ("wiid", FRACTION, "wiid=1.5", r#"{"wiids":[1.5]}"#),
        ("wiid", NEGATIVE, "wiid=-1", r#"{"wiids":[-1]}"#),
        (
            "wiid",
            TOO_BIG,
            "wiid=4294967296",
            r#"{"wiids":[4294967296]}"#,
        ),
        (
            "wiid and place",
            "one card to an end",
            "wiid=10&place=end",
            r#"{"wiid":10,"place":"end"}"#,
        ),
        (
            "wiid and place",
            EMPTY,
            "wiid=&place=end",
            r#"{"wiid":null,"place":"end"}"#,
        ),
        (
            "wiid and place",
            NOT_A_NUMBER,
            "wiid=abc&place=end",
            r#"{"wiid":"abc","place":"end"}"#,
        ),
        (
            "wiid and place",
            TOO_BIG,
            "wiid=4294967296&place=end",
            r#"{"wiid":4294967296,"place":"end"}"#,
        ),
        (
            "wiid and place",
            "several cards and an end",
            "wiid=10&wiid=12&place=start",
            r#"{"wiids":[10,12],"place":"start"}"#,
        ),
        (
            "wiid and place",
            "several cards and an empty place",
            "wiid=10&wiid=12&place=",
            r#"{"wiids":[10,12],"place":""}"#,
        ),
        (
            "place",
            "without a card",
            "place=start",
            r#"{"place":"start"}"#,
        ),
        (
            "place",
            EMPTY,
            "wiid=10&place=",
            r#"{"wiid":10,"place":""}"#,
        ),
        (
            "place",
            SPACES,
            "wiid=10&place=%20%20",
            r#"{"wiid":10,"place":"  "}"#,
        ),
        (
            "place",
            "another value",
            "wiid=10&place=START",
            r#"{"wiid":10,"place":"START"}"#,
        ),
        (
            "place",
            REPEATED,
            "wiid=10&place=start&place=end",
            r#"{"wiid":10,"place":"start","place":"end"}"#,
        ),
        (
            OTHER,
            UNKNOWN,
            "wiid=10&bogus=1",
            r#"{"wiids":[10],"bogus":1}"#,
        ),
    ]
    .into_iter()
    .map(|(field, variant, form, json)| Extra::body(field, variant, form, json))
    .collect()
}

/// The requests of a bulk edit: in the form, `none` clears and an empty value is no change
/// (FR-VIEW-095); in JSON, `null` clears.
#[allow(clippy::too_many_lines, reason = "one table, one row per request")]
fn bulk_edit_requests() -> Vec<Extra> {
    [
        (
            EVERY_FIELD,
            VALID,
            "wiid=12&wiid=10&state=closed&assignee=2&add_tags=3&remove_tags=1&sprint=2&release=1\
             &parent=11",
            r#"{"wiids":[12,10],"state":"closed","assignee":2,"add_tags":[3],"remove_tags":[1],"sprint":2,"release":1,"parent":11}"#,
        ),
        (
            EVERY_FIELD,
            CLEARED,
            "wiid=10&assignee=none&sprint=none&release=none&parent=none",
            r#"{"wiids":[10],"assignee":null,"sprint":null,"release":null,"parent":null}"#,
        ),
        ("(body)", NOTHING_SENT, "", "{}"),
        ("wiids", ABSENT, "state=closed", r#"{"state":"closed"}"#),
        (
            "wiids",
            EMPTY,
            "wiid=&state=closed",
            r#"{"wiids":[""],"state":"closed"}"#,
        ),
        (
            "wiids",
            TWICE,
            "wiid=10&wiid=10&state=closed",
            r#"{"wiids":[10,10],"state":"closed"}"#,
        ),
        (
            "wiids",
            NOT_A_NUMBER,
            "wiid=abc&state=closed",
            r#"{"wiids":["abc"],"state":"closed"}"#,
        ),
        (
            "wiids",
            FRACTION,
            "wiid=1.5&state=closed",
            r#"{"wiids":[1.5],"state":"closed"}"#,
        ),
        (
            "wiids",
            NEGATIVE,
            "wiid=-1&state=closed",
            r#"{"wiids":[-1],"state":"closed"}"#,
        ),
        (
            "wiids",
            TOO_BIG,
            "wiid=4294967296&state=closed",
            r#"{"wiids":[4294967296],"state":"closed"}"#,
        ),
        ("state", ABSENT, "wiid=10", r#"{"wiids":[10]}"#),
        ("state", EMPTY, "wiid=10&state=", r#"{"wiids":[10],"state":""}"#),
        (
            "state",
            "another value",
            "wiid=10&state=Closed",
            r#"{"wiids":[10],"state":"Closed"}"#,
        ),
        (
            "state",
            REPEATED,
            "wiid=10&state=open&state=closed",
            r#"{"wiids":[10],"state":"open","state":"closed"}"#,
        ),
        (
            "assignee",
            EMPTY_TEXT,
            "wiid=10&assignee=",
            r#"{"wiids":[10],"assignee":""}"#,
        ),
        (
            "assignee",
            EMAIL,
            "wiid=10&assignee=ana%40example.com",
            r#"{"wiids":[10],"assignee":"ana@example.com"}"#,
        ),
        (
            "add_tags",
            "by written form",
            "wiid=10&add_tags=3&add_tags=p%3A%3Ahigh",
            r#"{"wiids":[10],"add_tags":[3,"p::high"]}"#,
        ),
        (
            "add_tags",
            EMPTY,
            "wiid=10&add_tags=",
            r#"{"wiids":[10],"add_tags":[""]}"#,
        ),
        (
            "remove_tags",
            TWICE,
            "wiid=10&remove_tags=3&remove_tags=3",
            r#"{"wiids":[10],"remove_tags":[3,3]}"#,
        ),
        (
            "sprint",
            EMPTY_TEXT,
            "wiid=10&sprint=",
            r#"{"wiids":[10],"sprint":""}"#,
        ),
        (
            "sprint",
            NOT_A_NUMBER,
            "wiid=10&sprint=abc",
            r#"{"wiids":[10],"sprint":"abc"}"#,
        ),
        (
            "release",
            NEGATIVE,
            "wiid=10&release=-1",
            r#"{"wiids":[10],"release":-1}"#,
        ),
        (
            "parent",
            TOO_BIG,
            "wiid=10&parent=4294967296",
            r#"{"wiids":[10],"parent":4294967296}"#,
        ),
        (
            OTHER,
            UNKNOWN,
            "wiid=10&state=closed&bogus=1",
            r#"{"wiids":[10],"state":"closed","bogus":1}"#,
        ),
    ]
    .into_iter()
    .map(|(field, variant, form, json)| Extra::body(field, variant, form, json))
    .collect()
}

/// The configuration that a change of a board started from (FR-KBN-083).
fn base_requests() -> Vec<Extra> {
    [
        (
            "as the board was read",
            "name=Delivery&tag=3&base=1&base_name=Old&base_tag=2",
            r#"{"name":"Delivery","tags":[3],"base":{"name":"Old","tags":[2]}}"#,
        ),
        (
            "without its marker in the form",
            "name=Delivery&base_name=Old&base_tag=2",
            r#"{"name":"Delivery","base":{"name":"Old","tags":[2]}}"#,
        ),
        (
            "a board without tag columns",
            "name=Delivery&base=1&base_name=Old",
            r#"{"name":"Delivery","base":{"name":"Old","tags":[]}}"#,
        ),
        (
            "without the name",
            "name=Delivery&base=1&base_tag=2",
            r#"{"name":"Delivery","base":{"tags":[2]}}"#,
        ),
        (
            "a tag by its written form, an empty one and no number",
            "name=Delivery&base=1&base_name=Old&base_tag=p%3A%3Ahigh&base_tag=&base_tag=-1",
            r#"{"name":"Delivery","base":{"name":"Old","tags":["p::high","",-1]}}"#,
        ),
    ]
    .into_iter()
    .map(|(variant, form, json)| Extra::body("base", variant, form, json))
    .collect()
}

/// Routes that one application only offers.
pub struct OnePathOnly {
    /// Offered by the WEB API; else by the WEBSITE.
    pub web_api: bool,
    /// The requirement, or why the route is no operation of its own.
    pub requirement: &'static str,
    /// The routes: method and path.
    pub routes: &'static [(&'static str, &'static str)],
}

/// Every route that one application only offers.
pub const ONE_PATH_ONLY: &[OnePathOnly] = &[
    OnePathOnly {
        web_api: true,
        requirement: "FR-SPR-029, FR-REL-026: the bulk assignment, a shorter form of the bulk edit, \
                      which the WEBSITE offers",
        routes: &[
            ("POST", "/projects/{p}/sprints/{id}/assign"),
            ("POST", "/projects/{p}/sprints/{id}/unassign"),
            ("POST", "/projects/{p}/releases/{id}/assign"),
            ("POST", "/projects/{p}/releases/{id}/unassign"),
        ],
    },
    OnePathOnly {
        web_api: true,
        requirement: "FR-AUTH-042, FR-AUTH-064: the token in use",
        routes: &[
            ("GET", "/me"),
            ("DELETE", "/me/token"),
            ("POST", "/oauth/token"),
        ],
    },
    OnePathOnly {
        web_api: false,
        requirement: "FR-AUTH-030: signing in and out, and the consent page",
        routes: &[
            ("GET", "/auth/login"),
            ("GET", "/auth/callback"),
            ("POST", "/auth/logout"),
            ("GET", "/oauth/authorize"),
            ("POST", "/oauth/authorize"),
            ("GET", "/oauth/result"),
        ],
    },
    OnePathOnly {
        web_api: false,
        requirement: "FR-CLI-006: administration, own profile and tokens, and the home page",
        routes: &[
            ("GET", "/"),
            ("GET", "/profile"),
            ("PATCH", "/profile"),
            ("GET", "/profile/edit"),
            ("PUT", "/profile/photo"),
            ("DELETE", "/profile/photo"),
            ("GET", "/tokens"),
            ("POST", "/tokens/{id}/revoke"),
            ("GET", "/admin/projects"),
            ("POST", "/admin/projects"),
            ("GET", "/admin/new-project"),
            ("GET", "/admin/projects/{p}"),
            ("DELETE", "/admin/projects/{p}"),
            ("GET", "/admin/user-search"),
            ("GET", "/admin/users"),
            ("GET", "/admin/users/{id}"),
            ("PATCH", "/admin/users/{id}"),
            ("GET", "/admin/users/{id}/edit"),
            ("PUT", "/admin/users/{id}/photo"),
            ("DELETE", "/admin/users/{id}/photo"),
            ("POST", "/admin/users/{id}/deactivate"),
            ("POST", "/admin/users/{id}/reactivate"),
            ("PUT", "/admin/users/{id}/admin"),
            ("DELETE", "/admin/users/{id}/admin"),
            ("GET", "/admin/audit"),
        ],
    },
    OnePathOnly {
        web_api: false,
        requirement: "FR-VIEW-064, FR-VIEW-095, FR-VIEW-096: the panel of the bulk edit",
        routes: &[
            ("GET", "/projects/{p}/workitems/bulk"),
            ("GET", "/projects/{p}/workitems/bulk/fields"),
            ("GET", "/projects/{p}/workitems/bulk/parents"),
        ],
    },
    OnePathOnly {
        web_api: false,
        requirement: "presentation: the forms, sections and searches of the pages; the write that \
                      follows is an operation above",
        routes: &[
            ("GET", "/projects/{p}/edit"),
            ("GET", "/projects/{p}/members/new"),
            // Asks `access.get_member`, which no shared route does (FR-ACC-033).
            ("GET", "/projects/{p}/members/{user_id}/edit"),
            ("GET", "/projects/{p}/workitems/new"),
            ("GET", "/projects/{p}/workitems/{id}/panel"),
            ("GET", "/projects/{p}/workitems/{id}/panel/{section}"),
            ("GET", "/projects/{p}/workitems/{id}/links/new"),
            ("GET", "/projects/{p}/workitems/{id}/links/search"),
            ("GET", "/projects/{p}/workitems/{id}/comments/new"),
            ("GET", "/projects/{p}/comments/{id}/edit"),
            ("GET", "/projects/{p}/tags/new"),
            ("GET", "/projects/{p}/tags/{id}/edit"),
            ("GET", "/projects/{p}/sprints/new"),
            ("GET", "/projects/{p}/sprints/{id}/edit"),
            ("GET", "/projects/{p}/releases/new"),
            ("GET", "/projects/{p}/releases/{id}/edit"),
            ("GET", "/projects/{p}/boards/new"),
            ("GET", "/projects/{p}/boards/switcher"),
            ("GET", "/projects/{p}/boards/{id}/edit"),
            ("GET", "/projects/{p}/boards/{id}/columns/new"),
            ("GET", "/projects/{p}/boards/{id}/columns/{column_id}/new"),
            ("GET", "/projects/{p}/filter-values"),
            ("GET", "/projects/{p}/tag-search"),
        ],
    },
];
