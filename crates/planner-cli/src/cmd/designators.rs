//! The values of the arguments that name an entity or carry a number (cli.md, Argument
//! designators, Local validation; FR-CLI-014…020).
//!
//! Each is the text given: the server reads it and refuses it (FR-PLT-034). Its type tells the
//! request what it is (an id is a JSON number, FR-PLT-036) and `planner schema` what it takes.

use std::fmt;

use planner_api_types::dto::{MemberUser, Number};
use planner_api_types::limits::filter_special_values;

/// Declares the types of values that are passed on as given.
macro_rules! given {
    ($($(#[$meta:meta])* $name:ident;)+) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name(pub String);

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )+};
}

given! {
    /// The id of a Sprint, a Release, a board or a column.
    Id16;
    /// The id of a Work Item, a comment or a user.
    Id32;
    /// The page size of `--limit` (web-api.md W3, Pagination).
    PageLimit;
    /// The page size of the `--limit` of `board cards`, which has a default of its own (FR-PLT-033).
    CardLimit;
    /// The offset of `--offset` (web-api.md W3, Pagination; FR-PLT-024).
    PageOffset;
    /// A WIP limit (FR-KBN-036).
    WipLimit;
    /// A tag argument (C17, FR-CLI-014): only digits are a tag id; any other value is the written
    /// form, `name` or `name::value`. The server reads it.
    TagArg;
    /// `--user` of `member add`, `set-role` and `remove` (C18), and the assignee arguments (C23)
    /// (FR-CLI-018): only digits are a user id; any other value is an `email`. The server resolves it.
    UserArg;
    /// A value of an assignee filter option (C24; cli.md, Filter options, Assignee arguments): a
    /// special value (`None`, `Any`, `Me`, exact), a user id or an `email`.
    FilterUser;
    /// A value of a tag filter option (C24; cli.md, Tag arguments): the special value `None` or
    /// `Any`, exact, or a tag id or written form; an id is sent as its written form.
    FilterTag;
    /// A value of a Sprint filter option (C24): a Sprint id or `None`, `Any`, `Current`.
    FilterSprint;
    /// A value of a Release filter option (C24): a Release id or `None`, `Any`, `Unreleased`,
    /// `Released`.
    FilterRelease;
    /// A value of a parent filter option (C24): a Work Item id or `None`, `Any`.
    FilterParent;
}

/// Whether `value` is only digits, which is what tells an id from another designation.
fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

impl Id16 {
    /// The value as the member of a body.
    #[must_use]
    pub fn number(self) -> Number {
        Number(self.0)
    }
}

impl Id32 {
    /// The value as the member of a body.
    #[must_use]
    pub fn number(self) -> Number {
        Number(self.0)
    }
}

impl TagArg {
    /// The value as the member of a body.
    #[must_use]
    pub fn number(self) -> Number {
        Number(self.0)
    }
}

impl UserArg {
    /// The `email` this argument designates; `None` for a user id.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        (!is_digits(&self.0)).then_some(self.0.as_str())
    }

    /// The value as the member of a body: a JSON number for a user id, a JSON string for an
    /// `email` (cli.md, User arguments, Assignee arguments).
    #[must_use]
    pub fn member(self) -> MemberUser {
        if is_digits(&self.0) {
            MemberUser::Id(Number(self.0))
        } else {
            MemberUser::Text(self.0)
        }
    }
}

impl FilterUser {
    /// The `email` this value designates, when it is neither a special value nor a user id.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        // The operator `=` takes every special value of the field.
        let special = filter_special_values("assignee", "eq").contains(&self.0.as_str());
        (!special && !is_digits(&self.0)).then_some(self.0.as_str())
    }
}

impl FilterTag {
    /// The tag id this value designates, the one designation that the filter of the server does
    /// not take (FR-VIEW-040); `None` for a written form or a special value.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        is_digits(&self.0).then_some(self.0.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FR-CLI-018 (C18, C23): digits are a user id, sent as a number of any size; anything else is
    /// an e-mail address, an empty value included.
    #[test]
    fn fr_cli_018_a_user_is_an_id_or_an_email() {
        let member = |value: &str| UserArg(value.to_owned()).member();
        for id in ["7", "4294967296"] {
            assert_eq!(member(id), MemberUser::Id(Number(id.to_owned())));
            assert_eq!(UserArg(id.to_owned()).email(), None);
        }
        for email in ["Ana@Example.com", "bruno", "7a", "+7", ""] {
            assert_eq!(member(email), MemberUser::Text(email.to_owned()));
            assert_eq!(UserArg(email.to_owned()).email(), Some(email));
        }
        for special in ["None", "Any", "Me", "7"] {
            assert_eq!(FilterUser(special.to_owned()).email(), None, "{special}");
        }
        assert_eq!(FilterUser("me".to_owned()).email(), Some("me"));
    }

    /// FR-VIEW-040: only digits are a tag id in a filter option.
    #[test]
    fn fr_view_040_a_filter_tag_id_is_only_digits() {
        assert_eq!(FilterTag("12".to_owned()).id(), Some("12"));
        for other in ["None", "bug", "12a", "prioridade::1", ""] {
            assert_eq!(FilterTag(other.to_owned()).id(), None, "{other}");
        }
    }
}
