//! The local environment of a developer (CONTRIBUTING.md, Local environment), as the tests read it: the
//! files under `dev/` that the development server uses too (testing.md T5).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The configuration of the development server.
pub const DEV_ENV: &str = "dev/planner.env";

/// `path`, relative to the root of the repository.
pub(crate) fn repository_path(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("a crate is at crates/<name>")
        .join(path)
}

/// The variables of a file of `KEY=value` lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvFile {
    file: &'static str,
    values: HashMap<String, String>,
}

impl EnvFile {
    /// Reads `file`, a path from the root of the repository. `how` tells the reader of the message how
    /// to get it when it is absent.
    ///
    /// # Errors
    ///
    /// A message that names the file and says `how`.
    pub(crate) fn read(file: &'static str, how: &str) -> Result<Self, String> {
        std::fs::read_to_string(repository_path(file))
            .map(|text| Self::parse(file, &text))
            .map_err(|error| format!("cannot read {file}: {error}. {how}"))
    }

    /// The variables of `text`: blank lines and `#` comments are skipped, and a value may be between
    /// quotes, as in a file that a shell loads.
    pub(crate) fn parse(file: &'static str, text: &str) -> Self {
        let values = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| {
                let key = key.trim();
                let key = key.strip_prefix("export ").unwrap_or(key).trim();
                (key.to_owned(), unquoted(value.trim()).to_owned())
            })
            .collect();
        Self { file, values }
    }

    /// The value of `key`.
    ///
    /// # Errors
    ///
    /// A message that names the file and the variable when it is absent or empty. It never holds a value.
    pub(crate) fn get(&self, key: &str) -> Result<&str, String> {
        self.values
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{key} is not set in {}", self.file))
    }
}

/// `value` without the pair of quotes around it.
fn unquoted(value: &str) -> &str {
    ['\'', '"']
        .into_iter()
        .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

/// The configuration of the development server, `dev/planner.env`.
///
/// # Errors
///
/// A message that says how to create the file.
pub(crate) fn dev_env() -> Result<&'static EnvFile, String> {
    static FILE: OnceLock<Result<EnvFile, String>> = OnceLock::new();
    FILE.get_or_init(|| {
        EnvFile::read(
            DEV_ENV,
            "The tests use the local environment of development: copy dev/planner.env.example \
             (CONTRIBUTING.md, Local environment).",
        )
    })
    .as_ref()
    .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_as_a_shell_reads_it() {
        let file = EnvFile::parse(
            "dev/x.env",
            "# comment\n\nA=1\n B = two words \nexport C='quo=ted'\nD=\"x\"\nEMPTY=\n#E=5\nF='\n",
        );
        for (key, value) in [("A", "1"), ("B", "two words"), ("C", "quo=ted"), ("D", "x")] {
            assert_eq!(file.get(key), Ok(value));
        }
        assert_eq!(file.get("F"), Ok("'"));
        for key in ["EMPTY", "E", "#E", "Z"] {
            assert_eq!(file.get(key), Err(format!("{key} is not set in dev/x.env")));
        }
    }

    #[test]
    fn an_absent_file_is_named_with_what_to_do() {
        let error = EnvFile::read("dev/absent.env", "Do this.").expect_err("absent");
        assert!(error.starts_with("cannot read dev/absent.env: "), "{error}");
        assert!(error.ends_with(" Do this."), "{error}");
    }
}
