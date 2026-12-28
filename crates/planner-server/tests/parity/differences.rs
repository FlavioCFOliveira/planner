//! The differences between the WEBSITE and the WEB API that the test accepts.
//!
//! * [`ALLOWED`]: those of FR-PLT-035; each one gives its requirement.
//! * [`PENDING_MERGE`]: deviations that work in hand corrects; each one gives its number in the
//!   layer audit, or `N1` to `N5`, those of level 1. **It is emptied when that work is merged.**
//! * [`KNOWN`]: deviations that this test found and that nobody corrects yet, `L1` and on.
//!
//! An entry that no longer differs fails the test until it is taken out.

/// What of two outcomes is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    /// The answer or the refusal, and the rows changed, audit entries included.
    Result,
    /// The data that a refusal names (FR-PLT-010), when both have the same code.
    DataNamed,
    /// The result that the case expects: here "differs" is that neither application gives it, or
    /// that both give another one.
    Expected,
}

impl Aspect {
    /// Every aspect.
    pub const ALL: [Self; 3] = [Self::Result, Self::DataNamed, Self::Expected];

    /// Its name in the failure messages.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Result => "the result",
            Self::DataNamed => "the data the refusal names",
            Self::Expected => "the expected result",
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
    /// The cases, by name.
    pub cases: &'static [&'static str],
    /// Every case that the WEB API refuses with one of these codes, naming data.
    pub codes: &'static [&'static str],
    /// A part of what the WEBSITE does.
    pub website: &'static str,
    /// A part of what the WEB API does.
    pub web_api: &'static str,
}

/// The differences that FR-PLT-035 names.
pub const ALLOWED: &[Difference] = &[
    Difference {
        id: "FR-AUTH-046",
        why: "an administrator who acts through a token has only the roles held in projects",
        aspect: Aspect::Result,
        cases: &["read a Work Item as an administrator without a role"],
        codes: &[],
        website: "shows A userstory",
        web_api: "refused 403 FORBIDDEN (FR-ACC-024)",
    },
    Difference {
        id: "FR-PLT-025, FR-PLT-032",
        why: "a page beyond the last: the WEBSITE shows the last one, the WEB API an empty one",
        aspect: Aspect::Result,
        cases: &["list Work Items: beyond the last page"],
        codes: &[],
        website: r#"shows ["51""#,
        web_api: "shows [] of 70",
    },
];

/// The deviations that the work on the main branch corrects (#295): empty it at the merge.
pub const PENDING_MERGE: &[Difference] = &[
    Difference {
        id: "D3",
        why: "the handler of the WEB API resolves the e-mail address before the filter is judged",
        aspect: Aspect::Result,
        cases: &[
            "filter: nobody by e-mail address, and a field that does not exist",
            "filter: nobody by e-mail address, and a wrong kind",
        ],
        codes: &[],
        website: "refused 400 VALIDATION_FAILED",
        web_api: "refused 404 NOT_FOUND (FR-CLI-019)",
    },
    Difference {
        id: "D23",
        why: "the handler of the WEB API resolves the e-mail address before the fields are judged",
        aspect: Aspect::Result,
        cases: &[
            "member: add nobody with a wrong role",
            "new item: no title, and nobody by e-mail address",
            "edit item: no title, and nobody by e-mail address",
        ],
        codes: &[],
        website: "refused 400 VALIDATION_FAILED",
        web_api: "refused 404 NOT_FOUND (FR-CLI-019)",
    },
    Difference {
        id: "D23",
        why: "as above: the permission is judged before the fields",
        aspect: Aspect::Result,
        cases: &["new item: no title, by e-mail address as a viewer"],
        codes: &[],
        website: "refused 400 VALIDATION_FAILED",
        web_api: "refused 403 FORBIDDEN (FR-ACC-024)",
    },
    Difference {
        id: "D24",
        why: "the WEBSITE takes the first of two values, and ignores a name that does not exist",
        aspect: Aspect::Result,
        cases: &[
            "a field given twice",
            "a field that does not exist",
            "a field that does not exist, in a board",
        ],
        codes: &[],
        website: "accepted, changes rows",
        web_api: "refused 400 INVALID_REQUEST",
    },
    Difference {
        id: "D24",
        why: "as above, in the filter of the Gantt chart",
        aspect: Aspect::Result,
        cases: &[
            "Gantt chart: a field given twice",
            "Gantt chart: a field that does not exist",
        ],
        codes: &[],
        website: "shows [",
        web_api: "refused 400 INVALID_REQUEST",
    },
    Difference {
        id: "D25",
        why: "the WEB API takes no tag by its written form (FR-TAG-021)",
        aspect: Aspect::Result,
        cases: &[
            "new item: tags by their written form",
            "new item: no title, and an unknown tag by its written form",
            "new board: tags by their written form",
            "apply a tag: by its written form",
            "apply a tag: an unknown written form",
            "apply a tag: an unknown written form as a viewer",
            "a tag that is a fraction",
        ],
        codes: &[],
        website: "",
        web_api: "refused 400 INVALID_REQUEST",
    },
    Difference {
        id: "D25",
        why: "the WEBSITE does not say which tag is not there (FR-PLT-010)",
        aspect: Aspect::DataNamed,
        cases: &["new item: a tag that is not there"],
        codes: &[],
        website: "names []",
        web_api: "names [#9999]",
    },
    Difference {
        id: "D25",
        why: "a tag that is not there: another code, by the constraint or by the form of the number \
              (FR-TAG-021)",
        aspect: Aspect::Expected,
        cases: &[
            "new board: a tag that is not there",
            "a tag that is a fraction",
        ],
        codes: &[],
        website: "refused",
        web_api: "refused",
    },
    Difference {
        id: "D26",
        why: "a start without seconds is refused",
        aspect: Aspect::Expected,
        cases: &["edit item: a start without seconds"],
        codes: &[],
        website: "[starteddt MALFORMED FR-WI-012]",
        web_api: "[starteddt MALFORMED FR-WI-012]",
    },
    Difference {
        id: "D34",
        why: "a number that does not parse: each application refuses it in its own way (FR-PLT-036)",
        aspect: Aspect::Result,
        cases: &[
            "a number that is a fraction",
            "a number out of range",
            "a number that is negative, and no title",
            "a wrong number as a viewer",
            "a wrong number in a move",
            "a wrong number for a user",
        ],
        codes: &[],
        website: "refused 400 VALIDATION_FAILED",
        web_api: "refused 400 INVALID_REQUEST",
    },
    Difference {
        id: "N2",
        why: "the comments of the drawer ignore `order`",
        aspect: Aspect::Result,
        cases: &["list comments: newest first"],
        codes: &[],
        website: r#"["1", "2"]"#,
        web_api: r#"["2", "1"]"#,
    },
    Difference {
        id: "N5",
        why: "a new Release with an empty release date: refused in the form, `null` is taken",
        aspect: Aspect::Result,
        cases: &["new Release: with an empty release date"],
        codes: &[],
        website: "[releaseddt NOT_SETTABLE",
        web_api: "accepted, changes rows",
    },
];

/// The deviations that this test found and that are still to correct.
pub const KNOWN: &[Difference] = &[
    Difference {
        id: "L1",
        why: "the alert of the WEBSITE states the rule and not the data: which children are open, \
              which Sprint is active, which role is needed (FR-PLT-010, FR-PLT-034)",
        aspect: Aspect::DataNamed,
        cases: &[
            "member: add one who is no user",
            "new item: nobody",
            "filter: a tag that is not there",
            "filter: a tag by its id",
            "filter: a user that is not there",
        ],
        codes: &[
            "FORBIDDEN",
            "ACC_ALREADY_MEMBER",
            "WI_PARENT_NOT_ALLOWED",
            "WI_ASSIGNEE_INELIGIBLE",
            "WI_DELETE_FROZEN",
            "CLS_OPEN_CHILDREN",
            "CLS_BLOCKED_BY_OPEN_ISSUE",
            "CLS_PARENT_CLOSED",
            "CLS_NEW_PARENT_CLOSED",
            "CLS_REOPEN_FROZEN",
            "SPR_ALREADY_ACTIVE",
            "SPR_ASSIGNMENT_FROZEN",
            "SPR_HAS_ITEMS",
            "SPR_OPEN_ITEMS",
            "REL_ASSIGNMENT_FROZEN",
            "REL_HAS_ITEMS",
            "REL_OPEN_ITEMS",
            // Which card is given twice, or is not in the column.
            "VALIDATION_FAILED",
        ],
        website: "names [",
        web_api: "names [",
    },
    Difference {
        id: "L2",
        why: "a JSON text where a number is expected is a malformed request, not a refusal of the \
              field, as the acceptance criterion of FR-PLT-036 asks",
        aspect: Aspect::Result,
        cases: &["a number that is a text"],
        codes: &[],
        website: "[parent MALFORMED FR-WI-015]",
        web_api: "refused 400 INVALID_REQUEST",
    },
];
