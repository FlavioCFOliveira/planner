//! The differences between the WEBSITE and the WEB API that the test accepts.
//!
//! * [`ALLOWED`]: those of FR-PLT-035; each one gives its requirement.
//! * [`KNOWN`]: deviations still to correct, each with the task that corrects it.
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
    /// The requirement, or the task that corrects the deviation.
    pub id: &'static str,
    /// What differs, for the reader.
    #[allow(dead_code, reason = "documentation of the entry")]
    pub why: &'static str,
    /// Where it shows.
    pub aspect: Aspect,
    /// The cases, by name.
    pub cases: &'static [&'static str],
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
        website: "shows A userstory",
        web_api: "refused 403 FORBIDDEN (FR-ACC-024)",
    },
    Difference {
        id: "FR-PLT-025, FR-PLT-032",
        why: "a page beyond the last: the WEBSITE shows the last one, the WEB API an empty one",
        aspect: Aspect::Result,
        cases: &["list Work Items: beyond the last page"],
        website: r#"shows ["51""#,
        web_api: "shows [] of 70",
    },
    Difference {
        id: "FR-VIEW-046",
        why: "a deprecated alias of the WEB API, which the WEBSITE never had: there it is a field that \
              the filter does not have (FR-VIEW-036)",
        aspect: Aspect::Result,
        cases: &["filter: of nobody, by the old parameter"],
        website: "[no_assignee UNKNOWN_FIELD FR-VIEW-036]",
        web_api: "of 69",
    },
    Difference {
        id: "FR-AUD-023",
        why: "an audit log without an order: the WEBSITE shows the newest entries first, the WEB API \
              gives the oldest first",
        aspect: Aspect::Result,
        cases: &["audit log: no order"],
        website: r#"shows ["2"#,
        web_api: "what=\"created tag #1\"",
    },
];

/// The deviations still to correct.
pub const KNOWN: &[Difference] = &[];
