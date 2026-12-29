//! The names of a database set, and the one rule that tells them from every other name of the server
//! (testing.md T5).
//!
//! The server of the tests is the one of development, with the data of its user. What the tests create
//! there is named after a [`SetName`], and nothing is dropped, and no connection ended, unless
//! [`SetName::of`] accepts its name. `accounts.sql` grants privileges on every database whose name starts
//! with `planner_`: no name of a set starts with `planner`.

use std::fmt;

/// What an installation calls its central database, and what every other name of it starts with.
const PRODUCT: &str = "planner";

/// The name of a database set: `pt<process id>x<number>`, both hexadecimal.
///
/// It is the name of the central database. That of the project `alpha` is `<name>_alpha`, and that of the
/// runtime account `<name>_runtime`. At most 13 characters, so that the database of a project with the
/// longest name, 50 characters, stays within the 64 of MariaDB.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SetName(String);

impl fmt::Debug for SetName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for SetName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl SetName {
    const PREFIX: &str = "pt";
    const PID_DIGITS: usize = 6;
    const NUMBER_DIGITS: usize = 4;

    /// The name of set `number` of process `pid`.
    ///
    /// # Panics
    ///
    /// Panics when a value does not fit: more than 65,536 sets, or a process id over 16,777,215, which
    /// neither Linux nor macOS gives.
    pub(crate) fn new(pid: u32, number: u32) -> Self {
        let name = format!("{}{pid:x}x{number:x}", Self::PREFIX);
        Self::of(&name).unwrap_or_else(|| panic!("no name for set {number} of process {pid}"))
    }

    /// The set that `name`, of a database or of an account, belongs to: `None` unless it is exactly the
    /// name of a set, alone or followed by `_` and `[a-z0-9_]*`.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        let (set, rest) = match name.split_once('_') {
            Some((set, rest)) => (set, rest),
            None => (name, ""),
        };
        let (pid, number) = set.strip_prefix(Self::PREFIX)?.split_once('x')?;
        let valid = is_hex(pid, Self::PID_DIGITS)
            && is_hex(number, Self::NUMBER_DIGITS)
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        valid.then(|| Self(set.to_owned()))
    }

    /// The process that the set belongs to.
    pub(crate) fn pid(&self) -> u32 {
        self.0
            .strip_prefix(Self::PREFIX)
            .and_then(|rest| rest.split_once('x'))
            .and_then(|(pid, _)| u32::from_str_radix(pid, 16).ok())
            .expect("a set name holds a process id")
    }

    /// The name of the central database.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `<name>_<suffix>`: the database of a project, or an account.
    ///
    /// # Panics
    ///
    /// Panics when `suffix` is not `[a-z0-9_]*`.
    #[must_use]
    pub fn with(&self, suffix: &str) -> String {
        let name = format!("{}_{suffix}", self.0);
        assert_eq!(Self::of(&name).as_ref(), Some(self), "{suffix:?}");
        name
    }

    /// `text` with the names of an installation replaced by those of the set: `planner` as a word of its
    /// own, or at the start of `planner_…`. So a test writes its SQL as an installation would run it.
    #[must_use]
    pub fn sql(&self, text: &str) -> String {
        renamed(text, PRODUCT, &self.0)
    }

    /// The opposite of [`SetName::sql`]: what the server answers, with the names of an installation.
    #[must_use]
    pub fn installed(&self, text: &str) -> String {
        renamed(text, &self.0, PRODUCT)
    }
}

/// A lowercase hexadecimal number of at most `longest` digits, written the one way `{:x}` does.
fn is_hex(text: &str, longest: usize) -> bool {
    (1..=longest).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && (text == "0" || !text.starts_with('0'))
}

/// `text` with each `from` replaced by `to` where a name starts and either ends or goes on with `_`.
fn renamed(text: &str, from: &str, to: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len() + 64);
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let (before, tail) = rest.split_at(at);
        let after = &tail[from.len()..];
        out.push_str(before);
        let starts = !out.ends_with(word);
        let ends = !after.starts_with(word) || after.starts_with('_');
        out.push_str(if starts && ends { to } else { from });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_names_of_a_set_are_accepted() {
        for (name, set) in [
            ("pt1x0", "pt1x0"),
            ("pt400000xffff", "pt400000xffff"),
            ("pt1a2bx3_alpha", "pt1a2bx3"),
            ("pt1a2bx3_runtime", "pt1a2bx3"),
            ("pt1a2bx3_mercado_fresco", "pt1a2bx3"),
            ("pt1a2bx3_planner", "pt1a2bx3"),
        ] {
            assert_eq!(SetName::of(name).expect(name).as_str(), set, "{name}");
        }
        for name in [
            // The development installation: its databases and its accounts.
            "planner",
            "planner_",
            "planner_mercado_fresco",
            "planner_alpha",
            "planner_pt1x0",
            "planner_runtime",
            "planner_provisioning",
            "planner_migration",
            // The server's own.
            "mysql",
            "information_schema",
            "performance_schema",
            "sys",
            "test",
            "root",
            "mariadb.sys",
            "healthcheck",
            "PUBLIC",
            "",
            // Near misses.
            "pt",
            "pt_alpha",
            "ptx",
            "ptx0",
            "pt1x",
            "pt1",
            "pt1_x0",
            "pt01x0",
            "pt1x00",
            "PT1x0",
            "pt1X0",
            "ptgx0",
            "pt1xg",
            "pt1234567x0",
            "pt1x12345",
            "pt1x0x1",
            "pt1x0-a",
            "pt1x0_A",
            "pt1x0_a`b",
            "pt1x0_a'b",
            "pt1x0_%",
            "pt1x0%",
            "pt1x0.users",
            " pt1x0",
            "pt1x0 ",
            "apt1x0",
        ] {
            assert_eq!(SetName::of(name), None, "{name:?}");
        }
    }

    #[test]
    fn a_name_fits_and_holds_its_process() {
        let name = SetName::new(0x40_0000, 0xffff);
        assert_eq!(name.as_str(), "pt400000xffff");
        assert_eq!(name.pid(), 0x40_0000);
        assert_eq!(name.with(&"p".repeat(50)).len(), 64);
        assert_eq!(
            SetName::new(std::process::id(), 0).pid(),
            std::process::id()
        );
        // One set is not taken for another whose number starts with the same digits.
        assert_ne!(SetName::of("pt1x1_a"), SetName::of("pt1x11_a"));
    }

    #[test]
    #[should_panic(expected = "no name for set 65536 of process 1")]
    fn a_number_that_does_not_fit_is_refused() {
        let _ = SetName::new(1, 0x1_0000);
    }

    #[test]
    fn sql_is_written_with_the_names_of_an_installation() {
        let set = SetName::new(1, 2);
        for (installed, renamed) in [
            (
                "SELECT * FROM planner.users JOIN `planner_alpha`.`tags`",
                "SELECT * FROM pt1x2.users JOIN `pt1x2_alpha`.`tags`",
            ),
            ("GRANT ALL ON `planner\\_%`.*", "GRANT ALL ON `pt1x2\\_%`.*"),
            (
                "GET_LOCK('planner.instance', 1)",
                "GET_LOCK('pt1x2.instance', 1)",
            ),
            ("'planner'", "'pt1x2'"),
            ("planner", "pt1x2"),
        ] {
            assert_eq!(set.sql(installed), renamed);
            assert_eq!(set.installed(renamed), installed);
        }
        // Not a name of the installation.
        for text in [
            "replanner",
            "_planner",
            "planners",
            "planner1",
            "my_planner.x",
        ] {
            assert_eq!(set.sql(text), text);
        }
        // Another set's names are not this one's.
        assert_eq!(set.installed("pt1x21_a pt1x2"), "pt1x21_a planner");
    }
}
