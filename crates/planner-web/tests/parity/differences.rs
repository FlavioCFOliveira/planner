//! The differences between the WEBSITE and the WEB API that the test accepts.
//!
//! * [`ALLOWED`]: the specification asks for them; each one gives its requirement.
//! * [`KNOWN`]: deviations still to correct (#295); each one gives its number in the layer audit,
//!   or `N` and a number when this test found it.
//!   **When one is corrected the test fails until it is removed from here.**
//!
//! An entry covers the cases that have one of its operations, one of its fields and one of its
//! variants, and **every** case it covers must differ, in the way it states.

use crate::cases::{
    ABOVE_16_BITS, ABSENT, BEYOND_64_BITS, BEYOND_THE_LAST, CHOSEN, CLEARED, Case, EMAIL, EMPTY,
    EMPTY_TEXT, EXPONENT, FRACTION, LEFT_OUT, NOT_A_NUMBER, PADDED, SIGNED, SPACES, UNKNOWN, VALID,
    WHOLE_FRACTION, ZERO,
};

/// What of an outcome is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    /// What is asked of the business layer before the operation.
    Before,
    /// The input of the operation, or the refusal when it is never asked.
    Operation,
    /// The answer to an accepted operation.
    Answer,
}

impl Aspect {
    /// Every aspect.
    pub const ALL: [Self; 3] = [Self::Before, Self::Operation, Self::Answer];

    /// Its name in the failure messages.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Before => "asked before the operation",
            Self::Operation => "the operation",
            Self::Answer => "the answer once accepted",
        }
    }
}

/// A difference accepted for some cases.
pub struct Difference {
    /// The requirement, or the number of the deviation.
    pub id: &'static str,
    /// What differs, for the reader.
    #[allow(dead_code, reason = "documentation of the entry")]
    pub why: &'static str,
    /// Where it shows.
    pub aspect: Aspect,
    /// The operations; empty for any.
    pub operations: &'static [&'static str],
    /// The fields; empty for any.
    pub fields: &'static [&'static str],
    /// The variants; empty for any.
    pub variants: &'static [&'static str],
    /// A part of what the WEBSITE does.
    pub website: &'static str,
    /// A part of what the WEB API does.
    pub web_api: &'static str,
}

impl Difference {
    /// Whether it is about `case`.
    pub fn covers(&self, case: &Case) -> bool {
        let one_of = |names: &[&str], name: &str| names.is_empty() || names.contains(&name);
        one_of(self.operations, case.operation)
            && one_of(self.fields, &case.field)
            && one_of(self.variants, &case.variant)
    }

    /// The names it gives that no case it covers has: a mistake, or a case that is gone.
    pub fn names_without_a_case<'c>(&self, cases: impl Iterator<Item = &'c Case>) -> Vec<String> {
        let covered: Vec<&Case> = cases.filter(|case| self.covers(case)).collect();
        let mut unused = Vec::new();
        for (what, names, of) in [
            (
                "operation",
                self.operations,
                (|case| case.operation) as fn(&Case) -> &str,
            ),
            ("field", self.fields, |case| &case.field),
            ("variant", self.variants, |case| &case.variant),
        ] {
            for name in names {
                if !covered.iter().any(|case| of(case) == *name) {
                    unused.push(format!("{}: no case has the {what} `{name}`", self.id));
                }
            }
        }
        if covered.is_empty() {
            unused.push(format!("{}: it covers no case", self.id));
        }
        unused
    }
}

/// The lists that show one page at a time on the WEBSITE.
const LISTS: &[&str] = &[
    "List members",
    "List Work Items",
    "List comments",
    "List tags",
    "List Sprints",
    "List Releases",
    "List boards",
    "Read the audit log",
];

/// The refusal of a request that cannot be read.
const UNREADABLE: &str = "never asks business; refused 400 INVALID_REQUEST";

/// The differences that the specification asks for.
///
/// FR-AUTH-046 (an administrator without a role in the project: the WEBSITE allows, the WEB API
/// refuses) is a rule of the business layer, which sees who asks: no case here can show it.
pub const ALLOWED: &[Difference] = &[
    Difference {
        id: "FR-PRJ-012",
        why: "the project list page shows the whole list, in name order; the WEB API pages it",
        aspect: Aspect::Operation,
        operations: &["List projects"],
        fields: &["(nothing)", "(refusal)"],
        variants: &[],
        website: "asks business (None)",
        web_api: "asks business (PageInput {",
    },
    Difference {
        id: "FR-PLT-027",
        why: "the pages of the WEBSITE have numbers: it reads its own parameter `page` (P6)",
        aspect: Aspect::Operation,
        operations: LISTS,
        fields: &["page"],
        variants: &[SPACES, ZERO, NOT_A_NUMBER, FRACTION],
        website: UNREADABLE,
        web_api: "asks business (",
    },
    Difference {
        id: "FR-PLT-030",
        why: "an address without a page shows the first one; an empty `offset` is refused",
        aspect: Aspect::Operation,
        operations: LISTS,
        fields: &["page"],
        variants: &[EMPTY],
        website: r#"offset: Some("0")"#,
        web_api: r#"offset: Some("")"#,
    },
    Difference {
        id: "FR-PLT-024",
        why: "the client of the WEB API chooses the size of the page; the WEBSITE does not offer it \
              and refuses the name, as any other that the route does not have",
        aspect: Aspect::Operation,
        operations: &[
            "List members",
            "List comments",
            "List tags",
            "List Sprints",
            "List Releases",
            "List boards",
            "Read the audit log",
        ],
        fields: &["limit"],
        variants: &[CHOSEN],
        website: UNREADABLE,
        web_api: r#"limit: Some("10")"#,
    },
    Difference {
        id: "FR-PLT-024",
        why: "as above, where every name is a key of the filter: business refuses the unknown key",
        aspect: Aspect::Operation,
        operations: &["List Work Items", "List the cards of a column"],
        fields: &["limit"],
        variants: &[CHOSEN],
        website: r#"pairs: [("limit", "10")]"#,
        web_api: r#"limit: Some("10")"#,
    },
    Difference {
        id: "FR-PLT-032",
        why: "a page beyond the last: the WEBSITE shows the last one, the WEB API an empty one",
        aspect: Aspect::Answer,
        operations: &[
            "List members",
            "List Work Items",
            "List tags",
            "List Sprints",
            "List Releases",
            "List boards",
            "Read the audit log",
        ],
        fields: &["page"],
        variants: &[BEYOND_THE_LAST],
        website: "instead",
        web_api: "succeeds",
    },
    Difference {
        id: "FR-PLT-006",
        why: "a form clears an optional text with an empty value, JSON with `null` too",
        aspect: Aspect::Operation,
        operations: &[],
        fields: &[
            "desc",
            "planstart",
            "planend",
            "starteddt",
            "value",
            "color",
            "goal",
            "plandt",
        ],
        variants: &[CLEARED],
        website: r#"Some("")"#,
        web_api: "None",
    },
    Difference {
        id: "FR-PLT-006",
        why: "as above, for a number",
        aspect: Aspect::Operation,
        operations: &[
            "Create a Work Item",
            "Edit a Work Item",
            "Move a card",
            "Set a WIP limit",
        ],
        fields: &[
            "parent",
            "sprint",
            "release",
            "wiid",
            "from",
            "to",
            "anchor",
            "wip_limit",
        ],
        variants: &[CLEARED],
        website: r#"Some("")"#,
        web_api: "None",
    },
    Difference {
        id: "FR-PLT-006",
        why: "as above, for a user",
        aspect: Aspect::Operation,
        operations: &["Add a member", "Create a Work Item", "Edit a Work Item"],
        fields: &["user", "assignee"],
        variants: &[CLEARED],
        website: r#"Some(Id(""))"#,
        web_api: "None",
    },
    Difference {
        id: "FR-PLT-006",
        why: "as above, for the one card of a reorder to an end",
        aspect: Aspect::Operation,
        operations: &["Reorder a column"],
        fields: &["wiid and place"],
        variants: &[EMPTY],
        website: r#"wiid: Some("")"#,
        web_api: "wiid: None",
    },
    Difference {
        id: "FR-PLT-006",
        why: "business takes the spaces off a number: a JSON number has none",
        aspect: Aspect::Operation,
        operations: &[
            "Add a member",
            "Create a Work Item",
            "Edit a Work Item",
            "Move a card",
        ],
        fields: &[
            "user", "parent", "sprint", "release", "assignee", "wiid", "from", "to", "anchor",
        ],
        variants: &[PADDED],
        website: r#"(" "#,
        web_api: "asks business (",
    },
    Difference {
        id: "FR-PLT-006",
        why: "as above, for the release date of a Release",
        aspect: Aspect::Operation,
        operations: &["Create a Release", "Edit a Release"],
        fields: &["releaseddt"],
        variants: &[CLEARED],
        website: r#"Some("")"#,
        web_api: "None",
    },
    Difference {
        id: "a JSON text for a number (#295, D34)",
        why: "the form has only texts and business refuses the field, MALFORMED; in JSON a text where \
              a number is expected is a malformed request. The acceptance criterion of FR-PLT-036 \
              asks for the refusal of the field here too: this entry goes if it is to be so",
        aspect: Aspect::Operation,
        operations: &[
            "Create a Work Item",
            "Edit a Work Item",
            "Move a card",
            "Reorder a column",
        ],
        fields: &[
            "parent",
            "sprint",
            "release",
            "wiid",
            "from",
            "to",
            "anchor",
            "wiid and place",
        ],
        variants: &[NOT_A_NUMBER],
        website: r#""abc""#,
        web_api: UNREADABLE,
    },
    Difference {
        id: "FR-CLI-018",
        why: "a JSON text names a user by e-mail address, which the WEBSITE does not take \
              (FR-IDN-026): its text is an id, and business refuses it",
        aspect: Aspect::Operation,
        operations: &["Add a member", "Create a Work Item", "Edit a Work Item"],
        fields: &["user", "assignee"],
        variants: &[EMAIL, EMPTY_TEXT, SPACES],
        website: "(Id(",
        web_api: "(IdOrEmail(",
    },
    Difference {
        id: "FR-CLI-018",
        why: "as above, in the path, where the WEBSITE takes digits only",
        aspect: Aspect::Operation,
        operations: &["Change the role of a member", "Remove a member"],
        fields: &["path {user_id}"],
        variants: &[EMAIL],
        website: UNREADABLE,
        web_api: "IdOrEmail(",
    },
    Difference {
        id: "FR-IDN-032",
        why: "a user without a photo: an `<img>` gets a bare 404, the WEB API says why",
        aspect: Aspect::Operation,
        operations: &["Read a photo"],
        fields: &["photo"],
        variants: &[],
        website: "refused 404 without a code",
        web_api: "refused 404 IDN_NO_PHOTO (FR-IDN-032)",
    },
    Difference {
        id: "FR-KBN-071",
        why: "only the form of the WEBSITE states the board it was opened with",
        aspect: Aspect::Operation,
        operations: &["Edit a board"],
        fields: &["base"],
        variants: &[],
        website: "base: Some(BoardBase",
        web_api: "base: None",
    },
    Difference {
        id: "FR-KBN-036",
        why: "the same number: JSON has no text for it, so `5.0` arrives as `5`, and business reads \
              both alike",
        aspect: Aspect::Operation,
        operations: &["Set a WIP limit"],
        fields: &["wip_limit"],
        variants: &[WHOLE_FRACTION, EXPONENT, BEYOND_64_BITS],
        website: "asks business (",
        web_api: "asks business (",
    },
    Difference {
        id: "web-api.md, List pages (Drawer)",
        why: "the section takes the id of the Work Item from business (LA10); the refusal of a Work \
              Item that does not exist is the same",
        aspect: Aspect::Before,
        operations: &["List comments"],
        fields: &["(refusal)", "path {p}", "order"],
        variants: &[
            "the caller has no permission",
            "another name",
            "asc",
            "desc",
            "in capitals",
            "another value",
            EMPTY,
            SPACES,
        ],
        website: "work_items.get_work_item(",
        web_api: "nothing",
    },
    Difference {
        id: "web-api.md, List pages (Drawer)",
        why: "as above, for the pages that the WEBSITE can read",
        aspect: Aspect::Before,
        operations: &["List comments"],
        fields: &["page", "limit"],
        variants: &[ABSENT, EMPTY, "the second", BEYOND_THE_LAST, LEFT_OUT],
        website: "work_items.get_work_item(",
        web_api: "nothing",
    },
    Difference {
        id: "web-api.md, List pages (Writes: comments)",
        why: "the answer is the list of comments of the Work Item, which only the comment names",
        aspect: Aspect::Before,
        operations: &["Delete a comment"],
        fields: &[],
        variants: &[
            VALID,
            UNKNOWN,
            "another name",
            SIGNED,
            ZERO,
            ABOVE_16_BITS,
            "the caller has no permission",
        ],
        website: "comments.get_comment(",
        web_api: "nothing",
    },
];

/// The deviations still to correct, by their number in the layer audit; `N` for those that this
/// test found and the audit does not have.
pub const KNOWN: &[Difference] = &[Difference {
    id: "D33",
    why: "the WEBSITE sends the stored milliseconds instead of the value given",
    aspect: Aspect::Operation,
    operations: &["Edit a Work Item"],
    fields: &["starteddt"],
    variants: &["the stored value without its milliseconds"],
    website: "2026-12-01T09:00:00.750Z",
    web_api: r#""2026-12-01T09:00:00""#,
}];
