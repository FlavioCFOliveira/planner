//! The identity provider of the OIDC tests: the one of the quality environment, which development signs
//! in at (testing.md › Integration tests, OIDC; CONTRIBUTING.md, Local environment).
//!
//! * The issuer, the client and the public URL are those of `dev/planner.env`, so the redirect URI is the
//!   one registered for that client. No one has to serve it: a test reads the redirect to it.
//! * The accounts to sign in with are in [`ACCOUNTS_ENV`], which git ignores. A test that needs one fails
//!   while the file is missing, and names it.
//! * The provider belongs to others too: the tests only sign in, as rarely as they can.

use std::fmt;
use std::path::Path;

use reqwest::Url;
use tokio::sync::OnceCell;

use crate::dev_env::{EnvFile, dev_env, repository_path};

/// The accounts of the OIDC tests, a copy of `dev/test-accounts.env.example` with its values.
pub const ACCOUNTS_ENV: &str = "dev/data/quality-idp/test-accounts.env";

/// The most code points of the provider's `name` that planner keeps (FR-IDN-023).
const NAME_KEPT: usize = 64;

/// An account of the provider.
#[derive(Clone, PartialEq, Eq)]
pub struct IdpAccount {
    /// E-mail, the sign-in name and the `email` claim, verified.
    pub email: String,
    /// Password.
    pub password: String,
    /// The ID Token `sub`.
    pub subject: String,
    /// The `name` claim.
    pub name: String,
}

impl fmt::Debug for IdpAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdpAccount")
            .field("subject", &self.subject)
            .finish_non_exhaustive()
    }
}

impl IdpAccount {
    /// The account whose variables in `file` start with `prefix`.
    fn read(file: &EnvFile, prefix: &str) -> Result<Self, String> {
        let value = |name: &str| file.get(&format!("{prefix}_{name}")).map(str::to_owned);
        Ok(Self {
            email: value("EMAIL")?,
            password: value("PASSWORD")?,
            subject: value("SUB")?,
            name: value("NAME")?,
        })
    }
}

/// The accounts of [`ACCOUNTS_ENV`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Accounts {
    user: IdpAccount,
    long_name: IdpAccount,
}

impl Accounts {
    fn of(file: &EnvFile) -> Result<Self, String> {
        let accounts = Self {
            user: IdpAccount::read(file, "TEST_USER")?,
            long_name: IdpAccount::read(file, "TEST_LONG_NAME")?,
        };
        let length = |account: &IdpAccount| account.name.chars().count();
        if length(&accounts.user) > NAME_KEPT || length(&accounts.long_name) <= NAME_KEPT {
            return Err(format!(
                "{ACCOUNTS_ENV}: TEST_USER_NAME must have at most {NAME_KEPT} characters and \
                 TEST_LONG_NAME_NAME more than {NAME_KEPT}"
            ));
        }
        if accounts.user.subject == accounts.long_name.subject {
            return Err(format!("{ACCOUNTS_ENV}: the two accounts are the same"));
        }
        Ok(accounts)
    }
}

/// The identity provider, its client and the accounts of the tests.
#[derive(Debug, Clone)]
pub struct TestIdp {
    issuer: String,
    client_id: String,
    client_secret: String,
    public_url: String,
    accounts: Result<Accounts, String>,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    userinfo_endpoint: String,
}

impl TestIdp {
    /// The provider, read once for every test of the process.
    ///
    /// # Panics
    ///
    /// Panics when `dev/planner.env` is missing or incomplete, when the provider's certificate authority is
    /// not trusted, or when the provider does not answer.
    pub async fn shared() -> &'static Self {
        static SHARED: OnceCell<Result<TestIdp, String>> = OnceCell::const_new();
        SHARED
            .get_or_init(Self::read)
            .await
            .as_ref()
            .unwrap_or_else(|error| panic!("{error}"))
    }

    async fn read() -> Result<Self, String> {
        let accounts = EnvFile::read(
            ACCOUNTS_ENV,
            "The OIDC tests sign in at the identity provider of the quality environment with the \
             accounts of this file: copy dev/test-accounts.env.example to it and fill it in \
             (CONTRIBUTING.md, Local environment).",
        )
        .and_then(|file| Accounts::of(&file));
        let env = dev_env()?;
        // The server under test runs in this process: it trusts what the process trusts. On macOS that
        // is the keychain, which holds the authority already. Whether the variable is set says nothing:
        // cargo sets it to the roots of the system for what it runs.
        if let Ok(roots) = env.get("SSL_CERT_FILE")
            && cfg!(not(target_os = "macos"))
        {
            let roots = repository_path(roots);
            if std::env::var_os("SSL_CERT_FILE").is_none_or(|set| roots != Path::new(&set)) {
                return Err(format!(
                    "the OIDC tests need the certificate authority of the quality environment: run them with \
                     `make test`, or with SSL_CERT_FILE={}",
                    roots.display()
                ));
            }
        }
        let value = |name: &str| env.get(name).map(str::to_owned);
        let issuer = value("PLANNER_OIDC_ISSUER")?;
        let discovery = Self::discovery(&issuer)
            .await
            .map_err(|error| format!("the discovery document of {issuer}: {error}"))?;
        let endpoint = |name: &str| {
            discovery
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .ok_or_else(|| format!("the discovery document of {issuer} has no {name}"))
        };
        Ok(Self {
            client_id: value("PLANNER_OIDC_CLIENT_ID")?,
            client_secret: value("PLANNER_OIDC_CLIENT_SECRET")?,
            public_url: value("PLANNER_PUBLIC_URL")?
                .trim_end_matches('/')
                .to_owned(),
            accounts,
            authorization_endpoint: endpoint("authorization_endpoint")?,
            token_endpoint: endpoint("token_endpoint")?,
            jwks_uri: endpoint("jwks_uri")?,
            userinfo_endpoint: endpoint("userinfo_endpoint")?,
            issuer,
        })
    }

    /// The members of the discovery document that are texts.
    async fn discovery(issuer: &str) -> Result<Vec<(String, String)>, String> {
        let url = format!(
            "{}/.well-known/openid-configuration",
            issuer.trim_end_matches('/')
        );
        let url = Url::parse(&url).map_err(|e| e.to_string())?;
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| causes(&e))?;
        let answer = http.get(url).send().await.map_err(|e| causes(&e))?;
        let answer = answer.error_for_status().map_err(|e| causes(&e))?;
        let members: serde_json::Map<String, serde_json::Value> =
            answer.json().await.map_err(|e| causes(&e))?;
        Ok(members
            .into_iter()
            .filter_map(|(key, value)| Some((key, value.as_str()?.to_owned())))
            .collect())
    }

    /// The issuer (`PLANNER_OIDC_ISSUER`).
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The client (`PLANNER_OIDC_CLIENT_ID`).
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The client's secret (`PLANNER_OIDC_CLIENT_SECRET`).
    #[must_use]
    pub fn client_secret(&self) -> &str {
        &self.client_secret
    }

    /// The origin of the client's redirect URI (`PLANNER_PUBLIC_URL`).
    #[must_use]
    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    fn accounts(&self) -> &Accounts {
        self.accounts
            .as_ref()
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// The account of every login but one.
    ///
    /// # Panics
    ///
    /// Panics when [`ACCOUNTS_ENV`] is missing or incomplete: a test that cannot sign in fails, it is not
    /// skipped.
    #[must_use]
    pub fn user(&self) -> &IdpAccount {
        &self.accounts().user
    }

    /// The account whose name is longer than planner keeps (FR-IDN-023).
    ///
    /// # Panics
    ///
    /// As [`TestIdp::user`].
    #[must_use]
    pub fn long_name(&self) -> &IdpAccount {
        &self.accounts().long_name
    }

    /// The authorization endpoint (`PLANNER_OIDC_AUTH_ENDPOINT`).
    #[must_use]
    pub fn authorization_endpoint(&self) -> &str {
        &self.authorization_endpoint
    }

    /// The token endpoint (`PLANNER_OIDC_TOKEN_ENDPOINT`).
    #[must_use]
    pub fn token_endpoint(&self) -> &str {
        &self.token_endpoint
    }

    /// The JWKS URI (`PLANNER_OIDC_JWKS_URI`).
    #[must_use]
    pub fn jwks_uri(&self) -> &str {
        &self.jwks_uri
    }

    /// The `UserInfo` endpoint (`PLANNER_OIDC_USERINFO_ENDPOINT`).
    #[must_use]
    pub fn userinfo_endpoint(&self) -> &str {
        &self.userinfo_endpoint
    }
}

/// `error` and what caused it: an untrusted certificate is only in the causes.
fn causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text = format!("{text}: {cause}");
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev_env::repository_path;

    /// The accounts file with a long name of `long` characters.
    fn file(long: usize) -> String {
        format!(
            "TEST_USER_EMAIL=a@example.org\nTEST_USER_PASSWORD='one two'\nTEST_USER_SUB=s1\n\
             TEST_USER_NAME='Ana Silva'\nTEST_LONG_NAME_EMAIL=b@example.org\n\
             TEST_LONG_NAME_PASSWORD=three\nTEST_LONG_NAME_SUB=s2\nTEST_LONG_NAME_NAME={}\n",
            "n".repeat(long)
        )
    }

    fn accounts(text: &str) -> Result<Accounts, String> {
        Accounts::of(&EnvFile::parse(ACCOUNTS_ENV, text))
    }

    #[test]
    fn the_accounts_are_read_and_a_missing_value_is_named() {
        let read = accounts(&file(65)).expect("complete");
        assert_eq!(read.user.name, "Ana Silva");
        assert_eq!(read.user.password, "one two");
        assert_eq!(read.long_name.subject, "s2");
        assert!(!format!("{read:?}").contains("one two"), "{read:?}");

        assert_eq!(
            accounts(&file(65).replace("TEST_USER_SUB=s1", "")),
            Err(format!("TEST_USER_SUB is not set in {ACCOUNTS_ENV}"))
        );
        let short = accounts(&file(64)).expect_err("the name is not long");
        assert!(short.contains("TEST_LONG_NAME_NAME"), "{short}");
        let same = accounts(&file(65).replace("=s2", "=s1")).expect_err("one account");
        assert!(same.contains(ACCOUNTS_ENV), "{same}");
    }

    /// The tracked example names every variable, and holds no value.
    #[test]
    fn the_example_has_every_variable_and_no_value() {
        let example = std::fs::read_to_string(repository_path("dev/test-accounts.env.example"))
            .expect("the example");
        let mut names: Vec<&str> = Vec::new();
        for line in example.lines().filter(|line| !line.starts_with('#')) {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            assert_eq!(value, "", "{name}");
            names.push(name);
        }
        let complete = file(65);
        let expected: Vec<&str> = complete
            .lines()
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .collect();
        names.sort_unstable();
        let mut expected = expected;
        expected.sort_unstable();
        assert_eq!(names, expected);
    }
}
