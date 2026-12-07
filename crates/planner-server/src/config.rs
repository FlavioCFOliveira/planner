//! Configuration loading from `PLANNER_*` environment variables (operations.md, Configuration;
//! O5, O11).
//!
//! Every variable of operations.md is read once, at startup step 1 (architecture.md, Startup
//! sequence), and validated here; a refused value ends the start with a [`ConfigError`] naming
//! the variable. Rules of this loader:
//!
//! * A variable set to the empty string is treated as unset, so an `EnvironmentFile` line
//!   `NAME=` takes the default (or is refused as missing when the variable is required).
//! * A secret variable may instead be given as `NAME_FILE`, the path of a file whose contents
//!   are the value, trailing line breaks removed (O5). Setting both is refused.
//! * Durations are a positive integer followed by `s`, `m`, `h` or `d` (`48h`, `8h`, `7d`).
//! * O11: `PLANNER_DB_RUNTIME_USER` and `PLANNER_DB_RUNTIME_HOST` are refused when they contain
//!   `'`, `\` or a control character.
//!
//! `Debug` never prints a secret.

use std::fmt;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cookie::Key;
use planner_domain::values::IdpSubject;
use planner_web::http::p1_client_address::TrustedProxies;
use planner_web::http::p2_rate_limit::RateLimitConfig;
use planner_web::http::p4_origin::PublicOrigin;

/// `PLANNER_LISTEN_ADDR` default (operations.md; O6).
const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:8080";
/// `PLANNER_TRUSTED_PROXIES` default (operations.md; O7).
const DEFAULT_TRUSTED_PROXIES: &str = "127.0.0.1/32,::1/128";
/// `PLANNER_DB_PORT` default.
const DEFAULT_DB_PORT: u16 = 3306;
/// `PLANNER_DB_POOL_MAX` default (DA5).
const DEFAULT_POOL_MAX: u32 = 32;
/// `PLANNER_PHOTO_DELETE_DELAY` default, 48 h.
const DEFAULT_PHOTO_DELETE_DELAY: Duration = Duration::from_hours(48);
/// `PLANNER_SESSION_IDLE_TIMEOUT` default, 8 h (SE2).
const DEFAULT_SESSION_IDLE_TIMEOUT: Duration = Duration::from_hours(8);
/// `PLANNER_SESSION_ABSOLUTE_TIMEOUT` default, 7 days (SE2).
const DEFAULT_SESSION_ABSOLUTE_TIMEOUT: Duration = Duration::from_hours(7 * 24);
/// `PLANNER_LOG` default.
pub const DEFAULT_LOG: &str = "info";
/// The variable of the `tracing` level filter (O2).
pub const LOG_VARIABLE: &str = "PLANNER_LOG";

/// TLS mode of the MariaDB connections (`PLANNER_DB_SSL_MODE`, DA9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbSslMode {
    /// `disabled` (default).
    #[default]
    Disabled,
    /// `preferred`.
    Preferred,
    /// `required`.
    Required,
    /// `verify_ca`.
    VerifyCa,
    /// `verify_identity`.
    VerifyIdentity,
}

/// One MariaDB account: user and password (database-schema.md D17).
#[derive(Clone, PartialEq, Eq)]
pub struct DbAccountConfig {
    /// User name.
    pub user: String,
    /// Password (secret).
    pub password: String,
}

impl fmt::Debug for DbAccountConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbAccountConfig")
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// The `PLANNER_DB_*` values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbConfig {
    /// `PLANNER_DB_HOST`.
    pub host: String,
    /// `PLANNER_DB_PORT`.
    pub port: u16,
    /// `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD`.
    pub runtime: DbAccountConfig,
    /// `PLANNER_DB_RUNTIME_HOST`.
    pub runtime_host: String,
    /// `PLANNER_DB_PROVISIONING_USER`, `PLANNER_DB_PROVISIONING_PASSWORD`.
    pub provisioning: DbAccountConfig,
    /// `PLANNER_DB_MIGRATION_USER`, `PLANNER_DB_MIGRATION_PASSWORD`.
    pub migration: DbAccountConfig,
    /// `PLANNER_DB_POOL_MAX`.
    pub pool_max: NonZeroU32,
    /// `PLANNER_DB_SSL_MODE`.
    pub ssl_mode: DbSslMode,
    /// `PLANNER_DB_SSL_CA`.
    pub ssl_ca: Option<PathBuf>,
}

/// The explicit endpoints of a provider without discovery (SE1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcEndpoints {
    /// `PLANNER_OIDC_AUTH_ENDPOINT`.
    pub authorization: String,
    /// `PLANNER_OIDC_TOKEN_ENDPOINT`.
    pub token: String,
    /// `PLANNER_OIDC_JWKS_URI`.
    pub jwks: String,
    /// `PLANNER_OIDC_USERINFO_ENDPOINT`, optional.
    pub userinfo: Option<String>,
}

/// The `PLANNER_OIDC_*` values (SE1).
#[derive(Clone, PartialEq, Eq)]
pub struct OidcConfig {
    /// `PLANNER_OIDC_ISSUER`.
    pub issuer: String,
    /// `PLANNER_OIDC_CLIENT_ID`.
    pub client_id: String,
    /// `PLANNER_OIDC_CLIENT_SECRET` (secret).
    pub client_secret: String,
    /// The explicit endpoints, when `PLANNER_OIDC_AUTH_ENDPOINT` is set; `None` uses discovery.
    pub endpoints: Option<OidcEndpoints>,
}

impl fmt::Debug for OidcConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OidcConfig")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("endpoints", &self.endpoints)
            .finish()
    }
}

/// Every value of operations.md, Configuration, validated.
#[derive(Clone)]
pub struct Config {
    /// `PLANNER_LISTEN_ADDR`.
    pub listen_addr: SocketAddr,
    /// The origin of `PLANNER_PUBLIC_URL`, an `https` origin (SE1, SE3).
    pub public_origin: PublicOrigin,
    /// `PLANNER_TRUSTED_PROXIES` (SE6, O7).
    pub trusted_proxies: TrustedProxies,
    /// `PLANNER_DB_*`.
    pub db: DbConfig,
    /// `PLANNER_OIDC_*`.
    pub oidc: OidcConfig,
    /// `PLANNER_COOKIE_KEY` (secret).
    pub cookie_key: Key,
    /// `PLANNER_COOKIE_KEY_PREVIOUS` (secret).
    pub cookie_key_previous: Option<Key>,
    /// `PLANNER_FIRST_ADMIN_SUB` (FR-ACC-012).
    pub first_admin_sub: IdpSubject,
    /// `PLANNER_PHOTO_DIR`.
    pub photo_dir: PathBuf,
    /// `PLANNER_PHOTO_DELETE_DELAY`.
    pub photo_delete_delay: Duration,
    /// `PLANNER_SESSION_IDLE_TIMEOUT` (SE2).
    pub session_idle_timeout: Duration,
    /// `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (SE2).
    pub session_absolute_timeout: Duration,
    /// `PLANNER_RATE_*` (SE5).
    pub rate_limits: RateLimitConfig,
    /// `PLANNER_LOG` (O2).
    pub log: String,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("listen_addr", &self.listen_addr)
            .field("public_origin", &self.public_origin)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("db", &self.db)
            .field("oidc", &self.oidc)
            .field("cookie_key", &"<redacted>")
            .field(
                "cookie_key_previous",
                &self.cookie_key_previous.as_ref().map(|_| "<redacted>"),
            )
            .field("first_admin_sub", &self.first_admin_sub)
            .field("photo_dir", &self.photo_dir)
            .field("photo_delete_delay", &self.photo_delete_delay)
            .field("session_idle_timeout", &self.session_idle_timeout)
            .field("session_absolute_timeout", &self.session_absolute_timeout)
            .field("rate_limits", &self.rate_limits)
            .field("log", &self.log)
            .finish()
    }
}

impl Config {
    /// The OIDC redirect URI: `PLANNER_PUBLIC_URL` + `/auth/callback` (security.md, OIDC login,
    /// step 2).
    #[must_use]
    pub fn redirect_url(&self) -> String {
        format!("{}/auth/callback", self.public_origin.as_str())
    }
}

/// A configuration value refused at load; the start is refused (operations.md, Configuration).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// The variable whose value is refused.
    pub variable: String,
    /// Why it is refused; never contains a secret value.
    pub reason: String,
}

impl ConfigError {
    fn new(variable: &str, reason: impl Into<String>) -> Self {
        Self {
            variable: variable.to_owned(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.variable, self.reason)
    }
}

impl std::error::Error for ConfigError {}

/// Where the values come from: the process environment, or a map in tests.
trait Source {
    /// The value of `name`, `None` when unset.
    fn var(&self, name: &str) -> Option<String>;
    /// The contents of the file at `path`.
    fn read_file(&self, path: &str) -> std::io::Result<String>;
}

/// The process environment and the file system.
struct Environment;

impl Source for Environment {
    fn var(&self, name: &str) -> Option<String> {
        std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
    }

    fn read_file(&self, path: &str) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }
}

/// Reads and validates the variables of one [`Source`].
struct Loader<'a, S> {
    source: &'a S,
}

impl<S: Source> Loader<'_, S> {
    /// The value of `name`; the empty string is unset.
    fn optional(&self, name: &str) -> Option<String> {
        self.source.var(name).filter(|v| !v.is_empty())
    }

    /// The value of `name`, required.
    fn required(&self, name: &str) -> Result<String, ConfigError> {
        self.optional(name)
            .ok_or_else(|| ConfigError::new(name, "is required and not set"))
    }

    /// The value of the secret `name`, from `name` or from the file named by `name_FILE` (O5).
    fn optional_secret(&self, name: &str) -> Result<Option<String>, ConfigError> {
        let file_variable = format!("{name}_FILE");
        match (self.optional(name), self.optional(&file_variable)) {
            (Some(_), Some(_)) => Err(ConfigError::new(
                name,
                format!("both {name} and {file_variable} are set; set only one"),
            )),
            (Some(value), None) => Ok(Some(value)),
            (None, Some(path)) => {
                let contents = self.source.read_file(&path).map_err(|e| {
                    ConfigError::new(&file_variable, format!("cannot read {path}: {e}"))
                })?;
                let value = contents.trim_end_matches(['\n', '\r']);
                if value.is_empty() {
                    Err(ConfigError::new(&file_variable, format!("{path} is empty")))
                } else {
                    Ok(Some(value.to_owned()))
                }
            }
            (None, None) => Ok(None),
        }
    }

    /// The value of the secret `name`, required.
    fn required_secret(&self, name: &str) -> Result<String, ConfigError> {
        self.optional_secret(name)?.ok_or_else(|| {
            ConfigError::new(
                name,
                format!("is required and neither it nor {name}_FILE is set"),
            )
        })
    }

    /// The value of `name` parsed with `FromStr`, or `default` when unset.
    fn parsed<T: FromStr>(&self, name: &str, default: T, what: &str) -> Result<T, ConfigError> {
        match self.optional(name) {
            None => Ok(default),
            Some(text) => text
                .parse()
                .map_err(|_| ConfigError::new(name, format!("is not {what}: {text:?}"))),
        }
    }

    /// A positive integer, or `default` when unset.
    fn non_zero(&self, name: &str, default: u32) -> Result<NonZeroU32, ConfigError> {
        let default = NonZeroU32::new(default).unwrap_or(NonZeroU32::MIN);
        self.parsed(name, default, "a positive integer")
    }

    /// A duration (`<n>s`, `<n>m`, `<n>h`, `<n>d`, n ≥ 1), or `default` when unset.
    fn duration(&self, name: &str, default: Duration) -> Result<Duration, ConfigError> {
        match self.optional(name) {
            None => Ok(default),
            Some(text) => parse_duration(&text).ok_or_else(|| {
                ConfigError::new(
                    name,
                    format!(
                        "is not a duration (a positive integer followed by s, m, h or d, such \
                         as 48h): {text:?}"
                    ),
                )
            }),
        }
    }

    /// The cookie key of the secret `name`: standard base64 of at least 64 bytes, loaded with
    /// `Key::try_from` (security.md, Pre-login cookie).
    fn cookie_key(value: &str, name: &str) -> Result<Key, ConfigError> {
        let bytes = STANDARD
            .decode(value.as_bytes())
            .map_err(|_| ConfigError::new(name, "is not standard base64"))?;
        Key::try_from(bytes.as_slice()).map_err(|_| {
            ConfigError::new(
                name,
                format!("decodes to {} bytes; at least 64 are required", bytes.len()),
            )
        })
    }

    fn load(&self) -> Result<Config, ConfigError> {
        let listen_addr = self.parsed(
            "PLANNER_LISTEN_ADDR",
            DEFAULT_LISTEN_ADDR
                .parse()
                .map_err(|_| ConfigError::new("PLANNER_LISTEN_ADDR", "invalid default"))?,
            "a socket address (host:port)",
        )?;
        let public_origin = public_origin(&self.required("PLANNER_PUBLIC_URL")?)?;
        let trusted_proxies = self
            .optional("PLANNER_TRUSTED_PROXIES")
            .as_deref()
            .unwrap_or(DEFAULT_TRUSTED_PROXIES)
            .parse::<TrustedProxies>()
            .map_err(|e| ConfigError::new("PLANNER_TRUSTED_PROXIES", e.to_string()))?;

        let db = self.db()?;
        let oidc = self.oidc()?;

        let cookie_key = Self::cookie_key(
            &self.required_secret("PLANNER_COOKIE_KEY")?,
            "PLANNER_COOKIE_KEY",
        )?;
        let cookie_key_previous = self
            .optional_secret("PLANNER_COOKIE_KEY_PREVIOUS")?
            .map(|value| Self::cookie_key(&value, "PLANNER_COOKIE_KEY_PREVIOUS"))
            .transpose()?;

        let first_admin_sub =
            IdpSubject::new(&self.required("PLANNER_FIRST_ADMIN_SUB")?).map_err(|_| {
                ConfigError::new(
                    "PLANNER_FIRST_ADMIN_SUB",
                    "is not an OIDC subject (1-255 printable ASCII characters, no space at \
                     either end; DM1)",
                )
            })?;
        let photo_dir = PathBuf::from(self.required("PLANNER_PHOTO_DIR")?);

        let defaults = RateLimitConfig::default();
        let rate_limits = RateLimitConfig {
            ip_rps: self.non_zero("PLANNER_RATE_IP_RPS", defaults.ip_rps.get())?,
            ip_burst: self.non_zero("PLANNER_RATE_IP_BURST", defaults.ip_burst.get())?,
            token_rps: self.non_zero("PLANNER_RATE_TOKEN_RPS", defaults.token_rps.get())?,
            token_burst: self.non_zero("PLANNER_RATE_TOKEN_BURST", defaults.token_burst.get())?,
            login_per_min: self
                .non_zero("PLANNER_RATE_LOGIN_PER_MIN", defaults.login_per_min.get())?,
            login_burst: self.non_zero("PLANNER_RATE_LOGIN_BURST", defaults.login_burst.get())?,
            oauth_per_min: self
                .non_zero("PLANNER_RATE_OAUTH_PER_MIN", defaults.oauth_per_min.get())?,
            oauth_burst: self.non_zero("PLANNER_RATE_OAUTH_BURST", defaults.oauth_burst.get())?,
            authfail_per_min: self.non_zero(
                "PLANNER_RATE_AUTHFAIL_PER_MIN",
                defaults.authfail_per_min.get(),
            )?,
            authfail_burst: self
                .non_zero("PLANNER_RATE_AUTHFAIL_BURST", defaults.authfail_burst.get())?,
        };

        Ok(Config {
            listen_addr,
            public_origin,
            trusted_proxies,
            db,
            oidc,
            cookie_key,
            cookie_key_previous,
            first_admin_sub,
            photo_dir,
            photo_delete_delay: self
                .duration("PLANNER_PHOTO_DELETE_DELAY", DEFAULT_PHOTO_DELETE_DELAY)?,
            session_idle_timeout: self
                .duration("PLANNER_SESSION_IDLE_TIMEOUT", DEFAULT_SESSION_IDLE_TIMEOUT)?,
            session_absolute_timeout: self.duration(
                "PLANNER_SESSION_ABSOLUTE_TIMEOUT",
                DEFAULT_SESSION_ABSOLUTE_TIMEOUT,
            )?,
            rate_limits,
            log: self
                .optional(LOG_VARIABLE)
                .unwrap_or_else(|| DEFAULT_LOG.to_owned()),
        })
    }

    fn db(&self) -> Result<DbConfig, ConfigError> {
        let account = |user: &str, password: &str| -> Result<DbAccountConfig, ConfigError> {
            Ok(DbAccountConfig {
                user: self.required(user)?,
                password: self.required_secret(password)?,
            })
        };
        let runtime = account("PLANNER_DB_RUNTIME_USER", "PLANNER_DB_RUNTIME_PASSWORD")?;
        grant_safe("PLANNER_DB_RUNTIME_USER", &runtime.user)?;
        let runtime_host = self.required("PLANNER_DB_RUNTIME_HOST")?;
        grant_safe("PLANNER_DB_RUNTIME_HOST", &runtime_host)?;
        let ssl_mode = match self.optional("PLANNER_DB_SSL_MODE").as_deref() {
            None | Some("disabled") => DbSslMode::Disabled,
            Some("preferred") => DbSslMode::Preferred,
            Some("required") => DbSslMode::Required,
            Some("verify_ca") => DbSslMode::VerifyCa,
            Some("verify_identity") => DbSslMode::VerifyIdentity,
            Some(other) => {
                return Err(ConfigError::new(
                    "PLANNER_DB_SSL_MODE",
                    format!(
                        "is not one of disabled, preferred, required, verify_ca, \
                         verify_identity: {other:?}"
                    ),
                ));
            }
        };
        Ok(DbConfig {
            host: self.required("PLANNER_DB_HOST")?,
            port: self.parsed("PLANNER_DB_PORT", DEFAULT_DB_PORT, "a port number")?,
            runtime,
            runtime_host,
            provisioning: account(
                "PLANNER_DB_PROVISIONING_USER",
                "PLANNER_DB_PROVISIONING_PASSWORD",
            )?,
            migration: account("PLANNER_DB_MIGRATION_USER", "PLANNER_DB_MIGRATION_PASSWORD")?,
            pool_max: self.non_zero("PLANNER_DB_POOL_MAX", DEFAULT_POOL_MAX)?,
            ssl_mode,
            ssl_ca: self.optional("PLANNER_DB_SSL_CA").map(PathBuf::from),
        })
    }

    fn oidc(&self) -> Result<OidcConfig, ConfigError> {
        // SE1: setting the authorization endpoint switches discovery off; the token endpoint and
        // the JWKS URI are then required, UserInfo optional.
        let endpoints = match self.optional("PLANNER_OIDC_AUTH_ENDPOINT") {
            None => None,
            Some(authorization) => {
                let with_auth = |name: &str| {
                    self.optional(name).ok_or_else(|| {
                        ConfigError::new(
                            name,
                            "is required when PLANNER_OIDC_AUTH_ENDPOINT is set (SE1)",
                        )
                    })
                };
                Some(OidcEndpoints {
                    authorization,
                    token: with_auth("PLANNER_OIDC_TOKEN_ENDPOINT")?,
                    jwks: with_auth("PLANNER_OIDC_JWKS_URI")?,
                    userinfo: self.optional("PLANNER_OIDC_USERINFO_ENDPOINT"),
                })
            }
        };
        Ok(OidcConfig {
            issuer: self.required("PLANNER_OIDC_ISSUER")?,
            client_id: self.required("PLANNER_OIDC_CLIENT_ID")?,
            client_secret: self.required_secret("PLANNER_OIDC_CLIENT_SECRET")?,
            endpoints,
        })
    }
}

impl Config {
    /// Reads and validates every variable from the process environment (startup step 1).
    ///
    /// # Errors
    ///
    /// [`ConfigError`] naming the first variable refused.
    pub fn from_env() -> Result<Self, ConfigError> {
        Loader {
            source: &Environment,
        }
        .load()
    }
}

/// The origin of `PLANNER_PUBLIC_URL`: an absolute `https` URL whose path is empty or `/`
/// (SE1, SE3: the public origin, with the routes and the `__Host-` cookies at its root).
fn public_origin(url: &str) -> Result<PublicOrigin, ConfigError> {
    const NAME: &str = "PLANNER_PUBLIC_URL";
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(ConfigError::new(NAME, "is not an absolute URL"));
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(ConfigError::new(NAME, "must be an https URL"));
    }
    let tail = rest.find(['/', '?', '#']).map_or("", |at| &rest[at..]);
    if !(tail.is_empty() || tail == "/") {
        return Err(ConfigError::new(
            NAME,
            "must be an origin (scheme, host and optional port), without path, query or fragment",
        ));
    }
    PublicOrigin::from_url(url).map_err(|e| ConfigError::new(NAME, e.to_string()))
}

/// O11: refuses `'`, `\` and control characters, which would break or alter a GRANT or REVOKE
/// statement (D27).
fn grant_safe(name: &str, value: &str) -> Result<(), ConfigError> {
    if value
        .chars()
        .any(|c| c == '\'' || c == '\\' || c.is_control())
    {
        Err(ConfigError::new(
            name,
            "contains a quote, a backslash or a control character (O11)",
        ))
    } else {
        Ok(())
    }
}

/// `<n><unit>` with n ≥ 1 and unit `s`, `m`, `h` or `d`.
fn parse_duration(text: &str) -> Option<Duration> {
    let unit = text.chars().last()?;
    let seconds_per_unit: u64 = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86_400,
        _ => return None,
    };
    let digits = &text[..text.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let count: u64 = digits.parse().ok().filter(|n| *n > 0)?;
    count.checked_mul(seconds_per_unit).map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const KEY: &str =
        "IoiNWbS+E60YbN9oc0RrtNwWex+GcVw7QYccUfig64UoE1g5v7a7PTTthjLemoZ7iFwu/RLKkHbGsJmwsZXR4w==";

    #[derive(Default)]
    struct Map {
        vars: HashMap<String, String>,
        files: HashMap<String, String>,
    }

    impl Source for Map {
        fn var(&self, name: &str) -> Option<String> {
            self.vars.get(name).cloned()
        }

        fn read_file(&self, path: &str) -> std::io::Result<String> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
        }
    }

    fn minimal() -> Map {
        let mut map = Map::default();
        for (name, value) in [
            ("PLANNER_PUBLIC_URL", "https://planner.example"),
            ("PLANNER_DB_HOST", "db"),
            ("PLANNER_DB_RUNTIME_USER", "planner_runtime"),
            ("PLANNER_DB_RUNTIME_PASSWORD", "r"),
            ("PLANNER_DB_RUNTIME_HOST", "10.0.0.5"),
            ("PLANNER_DB_PROVISIONING_USER", "planner_provisioning"),
            ("PLANNER_DB_PROVISIONING_PASSWORD", "p"),
            ("PLANNER_DB_MIGRATION_USER", "planner_migration"),
            ("PLANNER_DB_MIGRATION_PASSWORD", "m"),
            ("PLANNER_OIDC_ISSUER", "https://idp.example/realms/planner"),
            ("PLANNER_OIDC_CLIENT_ID", "planner"),
            ("PLANNER_OIDC_CLIENT_SECRET", "s3cret"),
            ("PLANNER_COOKIE_KEY", KEY),
            ("PLANNER_FIRST_ADMIN_SUB", "0b9f6c1e-4d2a"),
            ("PLANNER_PHOTO_DIR", "/var/lib/planner/photos"),
        ] {
            map.vars.insert(name.to_owned(), value.to_owned());
        }
        map
    }

    fn load(map: &Map) -> Result<Config, ConfigError> {
        Loader { source: map }.load()
    }

    fn refused(map: &Map) -> ConfigError {
        load(map).expect_err("the configuration must be refused")
    }

    fn with(name: &str, value: &str) -> Map {
        let mut map = minimal();
        map.vars.insert(name.to_owned(), value.to_owned());
        map
    }

    fn without(name: &str) -> Map {
        let mut map = minimal();
        map.vars.remove(name);
        map
    }

    #[test]
    fn minimal_configuration_takes_the_defaults() {
        let config = load(&minimal()).expect("valid");
        assert_eq!(config.listen_addr, "127.0.0.1:8080".parse().unwrap());
        assert_eq!(config.public_origin.as_str(), "https://planner.example");
        assert_eq!(
            config.redirect_url(),
            "https://planner.example/auth/callback"
        );
        assert!(
            config
                .trusted_proxies
                .contains("127.0.0.1".parse().unwrap())
        );
        assert!(config.trusted_proxies.contains("::1".parse().unwrap()));
        assert!(!config.trusted_proxies.contains("10.0.0.1".parse().unwrap()));
        assert_eq!(config.db.port, 3306);
        assert_eq!(config.db.pool_max.get(), 32);
        assert_eq!(config.db.ssl_mode, DbSslMode::Disabled);
        assert_eq!(config.db.ssl_ca, None);
        assert_eq!(config.oidc.endpoints, None);
        assert!(config.cookie_key_previous.is_none());
        assert_eq!(config.photo_delete_delay, Duration::from_hours(48));
        assert_eq!(config.session_idle_timeout, Duration::from_hours(8));
        assert_eq!(
            config.session_absolute_timeout,
            Duration::from_hours(7 * 24)
        );
        assert_eq!(config.rate_limits, RateLimitConfig::default());
        assert_eq!(config.log, "info");
    }

    #[test]
    fn every_required_variable_is_named_when_missing() {
        for name in minimal().vars.keys() {
            assert_eq!(&refused(&without(name)).variable, name);
        }
    }

    #[test]
    fn an_empty_value_is_unset() {
        assert_eq!(
            refused(&with("PLANNER_DB_HOST", "")).variable,
            "PLANNER_DB_HOST"
        );
        let config = load(&with("PLANNER_DB_PORT", "")).unwrap();
        assert_eq!(config.db.port, 3306);
    }

    #[test]
    fn a_secret_may_come_from_a_file_but_not_from_both() {
        let mut map = without("PLANNER_OIDC_CLIENT_SECRET");
        map.vars.insert(
            "PLANNER_OIDC_CLIENT_SECRET_FILE".into(),
            "/run/secrets/oidc".into(),
        );
        map.files
            .insert("/run/secrets/oidc".into(), "from-file\r\n".into());
        assert_eq!(load(&map).unwrap().oidc.client_secret, "from-file");

        map.vars
            .insert("PLANNER_OIDC_CLIENT_SECRET".into(), "inline".into());
        let error = refused(&map);
        assert_eq!(error.variable, "PLANNER_OIDC_CLIENT_SECRET");
        assert!(error.reason.contains("PLANNER_OIDC_CLIENT_SECRET_FILE"));

        let mut unreadable = without("PLANNER_DB_MIGRATION_PASSWORD");
        unreadable.vars.insert(
            "PLANNER_DB_MIGRATION_PASSWORD_FILE".into(),
            "/missing".into(),
        );
        assert_eq!(
            refused(&unreadable).variable,
            "PLANNER_DB_MIGRATION_PASSWORD_FILE"
        );
    }

    #[test]
    fn the_public_url_must_be_an_https_origin() {
        for value in [
            "http://planner.example",
            "planner.example",
            "https://planner.example/app",
            "https://planner.example/?x=1",
            "https://user@planner.example",
        ] {
            assert_eq!(
                refused(&with("PLANNER_PUBLIC_URL", value)).variable,
                "PLANNER_PUBLIC_URL",
                "{value}"
            );
        }
        let config = load(&with("PLANNER_PUBLIC_URL", "HTTPS://Planner.Example:443/")).unwrap();
        assert_eq!(config.public_origin.as_str(), "https://planner.example");
    }

    #[test]
    fn o11_refuses_quotes_backslashes_and_control_characters() {
        for name in ["PLANNER_DB_RUNTIME_USER", "PLANNER_DB_RUNTIME_HOST"] {
            for value in ["a'b", "a\\b", "a\nb", "a\u{7f}b"] {
                assert_eq!(refused(&with(name, value)).variable, name, "{value:?}");
            }
        }
        assert!(load(&with("PLANNER_DB_RUNTIME_HOST", "%")).is_ok());
    }

    #[test]
    fn values_that_do_not_parse_are_named() {
        for (name, value) in [
            ("PLANNER_LISTEN_ADDR", "localhost"),
            ("PLANNER_TRUSTED_PROXIES", "10.0.0.0/33"),
            ("PLANNER_DB_PORT", "70000"),
            ("PLANNER_DB_POOL_MAX", "0"),
            ("PLANNER_DB_SSL_MODE", "on"),
            ("PLANNER_PHOTO_DELETE_DELAY", "48"),
            ("PLANNER_SESSION_IDLE_TIMEOUT", "0h"),
            ("PLANNER_SESSION_ABSOLUTE_TIMEOUT", "7w"),
            ("PLANNER_RATE_IP_RPS", "-1"),
            ("PLANNER_RATE_AUTHFAIL_BURST", "0"),
            ("PLANNER_FIRST_ADMIN_SUB", " leading-space"),
        ] {
            assert_eq!(refused(&with(name, value)).variable, name, "{value}");
        }
    }

    #[test]
    fn cookie_keys_are_base64_of_at_least_64_bytes() {
        assert_eq!(
            refused(&with("PLANNER_COOKIE_KEY", "not base64!")).variable,
            "PLANNER_COOKIE_KEY"
        );
        let short = STANDARD.encode([7_u8; 63]);
        let error = refused(&with("PLANNER_COOKIE_KEY", &short));
        assert_eq!(error.variable, "PLANNER_COOKIE_KEY");
        assert!(error.reason.contains("63 bytes"));
        assert_eq!(
            refused(&with("PLANNER_COOKIE_KEY_PREVIOUS", &short)).variable,
            "PLANNER_COOKIE_KEY_PREVIOUS"
        );
        let config = load(&with("PLANNER_COOKIE_KEY_PREVIOUS", KEY)).unwrap();
        assert!(config.cookie_key_previous.is_some());
    }

    #[test]
    fn explicit_endpoints_require_token_and_jwks() {
        let map = with("PLANNER_OIDC_AUTH_ENDPOINT", "https://idp.example/auth");
        assert_eq!(refused(&map).variable, "PLANNER_OIDC_TOKEN_ENDPOINT");
        let mut map = map;
        map.vars.insert(
            "PLANNER_OIDC_TOKEN_ENDPOINT".into(),
            "https://idp.example/token".into(),
        );
        assert_eq!(refused(&map).variable, "PLANNER_OIDC_JWKS_URI");
        map.vars.insert(
            "PLANNER_OIDC_JWKS_URI".into(),
            "https://idp.example/jwks".into(),
        );
        let endpoints = load(&map).unwrap().oidc.endpoints.unwrap();
        assert_eq!(endpoints.authorization, "https://idp.example/auth");
        assert_eq!(endpoints.userinfo, None);
    }

    #[test]
    fn durations_take_seconds_minutes_hours_and_days() {
        assert_eq!(parse_duration("30s"), Some(Duration::from_secs(30)));
        assert_eq!(parse_duration("15m"), Some(Duration::from_mins(15)));
        assert_eq!(parse_duration("8h"), Some(Duration::from_hours(8)));
        assert_eq!(parse_duration("7d"), Some(Duration::from_hours(168)));
        for text in [
            "",
            "h",
            "0d",
            "1.5h",
            "+1h",
            "1 h",
            "1H",
            "99999999999999999999d",
        ] {
            assert_eq!(parse_duration(text), None, "{text:?}");
        }
    }

    /// The variables marked "(secret)" in operations.md, Configuration (O5).
    const SECRETS: [&str; 6] = [
        "PLANNER_DB_RUNTIME_PASSWORD",
        "PLANNER_DB_PROVISIONING_PASSWORD",
        "PLANNER_DB_MIGRATION_PASSWORD",
        "PLANNER_OIDC_CLIENT_SECRET",
        "PLANNER_COOKIE_KEY",
        "PLANNER_COOKIE_KEY_PREVIOUS",
    ];

    /// A valid value of the secret `name`: a cookie key for the two key variables.
    fn secret_value(name: &str) -> &'static str {
        if name.starts_with("PLANNER_COOKIE_KEY") {
            KEY
        } else {
            "from-file-value"
        }
    }

    #[test]
    fn defaults_are_the_operations_md_values() {
        // O6, O7 and the Default column of operations.md, Configuration, value by value.
        let config = load(&minimal()).expect("valid");
        assert_eq!(config.listen_addr, "127.0.0.1:8080".parse().unwrap());
        assert!(config.listen_addr.ip().is_loopback());
        for (address, trusted) in [
            ("127.0.0.1", true),
            ("::1", true),
            ("127.0.0.2", false),
            ("192.168.1.1", false),
            ("::2", false),
        ] {
            assert_eq!(
                config.trusted_proxies.contains(address.parse().unwrap()),
                trusted,
                "{address}"
            );
        }
        let rates = &config.rate_limits;
        assert_eq!(
            [
                rates.ip_rps.get(),
                rates.ip_burst.get(),
                rates.token_rps.get(),
                rates.token_burst.get(),
                rates.login_per_min.get(),
                rates.login_burst.get(),
                rates.authfail_per_min.get(),
                rates.authfail_burst.get(),
            ],
            [200, 400, 20, 40, 10, 10, 10, 10]
        );
        assert_eq!(config.photo_dir, PathBuf::from("/var/lib/planner/photos"));
        assert_eq!(config.first_admin_sub.as_str(), "0b9f6c1e-4d2a");
    }

    #[test]
    fn every_variable_overrides_its_default() {
        let mut map = minimal();
        for (name, value) in [
            ("PLANNER_LISTEN_ADDR", "0.0.0.0:9000"),
            ("PLANNER_TRUSTED_PROXIES", "10.0.0.0/8"),
            ("PLANNER_DB_PORT", "3307"),
            ("PLANNER_DB_POOL_MAX", "8"),
            ("PLANNER_DB_SSL_MODE", "verify_identity"),
            ("PLANNER_DB_SSL_CA", "/etc/ssl/ca.pem"),
            ("PLANNER_PHOTO_DELETE_DELAY", "72h"),
            ("PLANNER_SESSION_IDLE_TIMEOUT", "30m"),
            ("PLANNER_SESSION_ABSOLUTE_TIMEOUT", "2d"),
            ("PLANNER_RATE_IP_RPS", "1"),
            ("PLANNER_RATE_IP_BURST", "2"),
            ("PLANNER_RATE_TOKEN_RPS", "3"),
            ("PLANNER_RATE_TOKEN_BURST", "4"),
            ("PLANNER_RATE_LOGIN_PER_MIN", "5"),
            ("PLANNER_RATE_LOGIN_BURST", "6"),
            ("PLANNER_RATE_AUTHFAIL_PER_MIN", "7"),
            ("PLANNER_RATE_AUTHFAIL_BURST", "8"),
            ("PLANNER_RATE_OAUTH_PER_MIN", "9"),
            ("PLANNER_RATE_OAUTH_BURST", "10"),
            ("PLANNER_LOG", "planner=debug"),
        ] {
            map.vars.insert(name.to_owned(), value.to_owned());
        }
        let config = load(&map).expect("valid");
        assert_eq!(config.listen_addr, "0.0.0.0:9000".parse().unwrap());
        assert!(config.trusted_proxies.contains("10.1.2.3".parse().unwrap()));
        assert!(
            !config
                .trusted_proxies
                .contains("127.0.0.1".parse().unwrap())
        );
        assert_eq!(config.db.port, 3307);
        assert_eq!(config.db.pool_max.get(), 8);
        assert_eq!(config.db.ssl_mode, DbSslMode::VerifyIdentity);
        assert_eq!(config.db.ssl_ca, Some(PathBuf::from("/etc/ssl/ca.pem")));
        assert_eq!(config.photo_delete_delay, Duration::from_hours(72));
        assert_eq!(config.session_idle_timeout, Duration::from_mins(30));
        assert_eq!(config.session_absolute_timeout, Duration::from_hours(48));
        let rates = &config.rate_limits;
        assert_eq!(
            [
                rates.ip_rps.get(),
                rates.ip_burst.get(),
                rates.token_rps.get(),
                rates.token_burst.get(),
                rates.login_per_min.get(),
                rates.login_burst.get(),
                rates.authfail_per_min.get(),
                rates.authfail_burst.get(),
                rates.oauth_per_min.get(),
                rates.oauth_burst.get(),
            ],
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
        );
        assert_eq!(config.log, "planner=debug");
    }

    #[test]
    fn every_ssl_mode_is_accepted() {
        for (text, mode) in [
            ("disabled", DbSslMode::Disabled),
            ("preferred", DbSslMode::Preferred),
            ("required", DbSslMode::Required),
            ("verify_ca", DbSslMode::VerifyCa),
            ("verify_identity", DbSslMode::VerifyIdentity),
        ] {
            let config = load(&with("PLANNER_DB_SSL_MODE", text)).expect(text);
            assert_eq!(config.db.ssl_mode, mode, "{text}");
        }
        for text in ["Disabled", "REQUIRED", "verify-ca"] {
            assert_eq!(
                refused(&with("PLANNER_DB_SSL_MODE", text)).variable,
                "PLANNER_DB_SSL_MODE",
                "{text}"
            );
        }
    }

    #[test]
    fn spec_durations_load_through_their_variables() {
        // The examples of operations.md, Configuration: 48h, 8h, 7d.
        let mut map = minimal();
        for (name, value) in [
            ("PLANNER_PHOTO_DELETE_DELAY", "48h"),
            ("PLANNER_SESSION_IDLE_TIMEOUT", "8h"),
            ("PLANNER_SESSION_ABSOLUTE_TIMEOUT", "7d"),
        ] {
            map.vars.insert(name.to_owned(), value.to_owned());
        }
        let config = load(&map).expect("valid");
        assert_eq!(config.photo_delete_delay, Duration::from_hours(48));
        assert_eq!(config.session_idle_timeout, Duration::from_hours(8));
        assert_eq!(
            config.session_absolute_timeout,
            Duration::from_hours(7 * 24)
        );
        assert_eq!(parse_duration("48h"), Some(Duration::from_hours(48)));
    }

    #[test]
    fn every_secret_accepts_the_file_form() {
        // O5: each secret variable may be given as `<NAME>_FILE`; trailing line breaks removed.
        for name in SECRETS {
            let mut map = without(name);
            let file_variable = format!("{name}_FILE");
            let path = format!("/run/secrets/{name}");
            map.vars.insert(file_variable, path.clone());
            map.files
                .insert(path, format!("{}\n\r\n", secret_value(name)));
            let config = load(&map).unwrap_or_else(|e| panic!("{name}_FILE: {e}"));
            match name {
                "PLANNER_DB_RUNTIME_PASSWORD" => {
                    assert_eq!(config.db.runtime.password, "from-file-value");
                }
                "PLANNER_DB_PROVISIONING_PASSWORD" => {
                    assert_eq!(config.db.provisioning.password, "from-file-value");
                }
                "PLANNER_DB_MIGRATION_PASSWORD" => {
                    assert_eq!(config.db.migration.password, "from-file-value");
                }
                "PLANNER_OIDC_CLIENT_SECRET" => {
                    assert_eq!(config.oidc.client_secret, "from-file-value");
                }
                "PLANNER_COOKIE_KEY" => {
                    let expected = Key::from(&STANDARD.decode(KEY).unwrap());
                    assert_eq!(config.cookie_key.master(), expected.master());
                }
                _ => assert!(config.cookie_key_previous.is_some()),
            }
        }
    }

    #[test]
    fn every_secret_refuses_both_forms() {
        for name in SECRETS {
            let mut map = with(name, secret_value(name));
            let file_variable = format!("{name}_FILE");
            map.vars.insert(file_variable.clone(), "/run/secret".into());
            map.files
                .insert("/run/secret".into(), secret_value(name).into());
            let error = refused(&map);
            assert_eq!(error.variable, name);
            assert!(error.reason.contains(&file_variable), "{}", error.reason);
        }
    }

    #[test]
    fn a_secret_file_that_is_empty_or_unreadable_is_refused_by_its_file_variable() {
        for contents in ["", "\n", "\r\n\n"] {
            let mut map = without("PLANNER_DB_RUNTIME_PASSWORD");
            map.vars.insert(
                "PLANNER_DB_RUNTIME_PASSWORD_FILE".into(),
                "/run/secrets/runtime".into(),
            );
            map.files
                .insert("/run/secrets/runtime".into(), contents.into());
            assert_eq!(
                refused(&map).variable,
                "PLANNER_DB_RUNTIME_PASSWORD_FILE",
                "{contents:?}"
            );
        }
        // An empty `_FILE` variable is unset (#71 DECISION): the required secret is missing.
        let mut map = without("PLANNER_OIDC_CLIENT_SECRET");
        map.vars
            .insert("PLANNER_OIDC_CLIENT_SECRET_FILE".into(), String::new());
        assert_eq!(refused(&map).variable, "PLANNER_OIDC_CLIENT_SECRET");
        // Only line breaks are trimmed: other whitespace is part of the secret.
        let mut map = without("PLANNER_OIDC_CLIENT_SECRET");
        map.vars
            .insert("PLANNER_OIDC_CLIENT_SECRET_FILE".into(), "/s".into());
        map.files.insert("/s".into(), " padded \n".into());
        assert_eq!(load(&map).unwrap().oidc.client_secret, " padded ");
    }

    #[test]
    fn a_cookie_key_of_exactly_64_bytes_is_accepted() {
        let exact = STANDARD.encode([9_u8; 64]);
        assert!(load(&with("PLANNER_COOKIE_KEY", &exact)).is_ok());
        let long = STANDARD.encode([9_u8; 96]);
        assert!(load(&with("PLANNER_COOKIE_KEY", &long)).is_ok());
        // URL-safe base64 is not standard base64.
        let url_safe = KEY.replace('+', "-").replace('/', "_");
        assert_eq!(
            refused(&with("PLANNER_COOKIE_KEY", &url_safe)).variable,
            "PLANNER_COOKIE_KEY"
        );
    }

    #[test]
    fn o11_refuses_every_control_character_in_runtime_user_and_host() {
        for name in ["PLANNER_DB_RUNTIME_USER", "PLANNER_DB_RUNTIME_HOST"] {
            for value in [
                "'", "\\", "a\tb", "a\0b", "a\rb", "a\u{1b}b", "a\u{85}b", "x'",
            ] {
                let error = refused(&with(name, value));
                assert_eq!(error.variable, name, "{value:?}");
                assert!(error.reason.contains("O11"), "{}", error.reason);
            }
        }
        // O10: the development and test host `%`, and ordinary names, are accepted.
        for (name, value) in [
            ("PLANNER_DB_RUNTIME_HOST", "%"),
            ("PLANNER_DB_RUNTIME_HOST", "10.0.0.%"),
            ("PLANNER_DB_RUNTIME_HOST", "app.internal"),
            ("PLANNER_DB_RUNTIME_USER", "planner_runtime"),
        ] {
            assert!(load(&with(name, value)).is_ok(), "{name}={value}");
        }
    }

    #[test]
    fn the_public_url_accepts_a_port_and_rejects_a_fragment() {
        let config = load(&with("PLANNER_PUBLIC_URL", "https://planner.example:8443")).unwrap();
        assert_eq!(
            config.public_origin.as_str(),
            "https://planner.example:8443"
        );
        assert_eq!(
            config.redirect_url(),
            "https://planner.example:8443/auth/callback"
        );
        for value in ["https://planner.example/#top", "ftp://planner.example"] {
            assert_eq!(
                refused(&with("PLANNER_PUBLIC_URL", value)).variable,
                "PLANNER_PUBLIC_URL",
                "{value}"
            );
        }
    }

    #[test]
    fn explicit_endpoints_take_an_optional_userinfo_and_are_ignored_without_auth() {
        let mut map = minimal();
        for (name, value) in [
            ("PLANNER_OIDC_AUTH_ENDPOINT", "https://idp.example/auth"),
            ("PLANNER_OIDC_TOKEN_ENDPOINT", "https://idp.example/token"),
            ("PLANNER_OIDC_JWKS_URI", "https://idp.example/jwks"),
            ("PLANNER_OIDC_USERINFO_ENDPOINT", "https://idp.example/me"),
        ] {
            map.vars.insert(name.to_owned(), value.to_owned());
        }
        let endpoints = load(&map).unwrap().oidc.endpoints.unwrap();
        assert_eq!(endpoints.token, "https://idp.example/token");
        assert_eq!(endpoints.jwks, "https://idp.example/jwks");
        assert_eq!(
            endpoints.userinfo.as_deref(),
            Some("https://idp.example/me")
        );

        // #71 DECISION: without PLANNER_OIDC_AUTH_ENDPOINT the others are not read.
        map.vars.remove("PLANNER_OIDC_AUTH_ENDPOINT");
        assert_eq!(load(&map).unwrap().oidc.endpoints, None);
        // An empty authorization endpoint is unset (discovery).
        map.vars
            .insert("PLANNER_OIDC_AUTH_ENDPOINT".into(), String::new());
        assert_eq!(load(&map).unwrap().oidc.endpoints, None);
    }

    #[test]
    fn debug_redacts_secrets_given_in_either_form() {
        let mut map = minimal();
        for (name, value) in [
            ("PLANNER_DB_RUNTIME_PASSWORD", "runtime-pw-7c1"),
            ("PLANNER_DB_PROVISIONING_PASSWORD", "provisioning-pw-9e4"),
            ("PLANNER_OIDC_CLIENT_SECRET", "oidc-secret-2b8"),
        ] {
            map.vars.insert(name.to_owned(), value.to_owned());
        }
        map.vars.remove("PLANNER_DB_MIGRATION_PASSWORD");
        map.vars
            .insert("PLANNER_DB_MIGRATION_PASSWORD_FILE".into(), "/m".into());
        map.files.insert("/m".into(), "migration-pw-5d3\n".into());
        let previous = STANDARD.encode([3_u8; 64]);
        map.vars
            .insert("PLANNER_COOKIE_KEY_PREVIOUS".into(), previous.clone());
        let config = load(&map).unwrap();
        let text = format!("{config:?}");
        for secret in [
            "runtime-pw-7c1",
            "provisioning-pw-9e4",
            "migration-pw-5d3",
            "oidc-secret-2b8",
            KEY,
            previous.as_str(),
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        // The raw key bytes, in any Debug rendering of a byte array, are absent too.
        let master = format!("{:?}", config.cookie_key.master());
        assert!(!text.contains(&master[1..master.len() - 1]));
        // Non-secret values stay visible for diagnosis.
        assert!(text.contains("planner_runtime"));
        assert!(text.contains("https://planner.example"));
    }

    #[test]
    fn debug_redacts_every_secret() {
        let mut map = minimal();
        map.vars
            .insert("PLANNER_COOKIE_KEY_PREVIOUS".into(), KEY.into());
        let text = format!("{:?}", load(&map).unwrap());
        for secret in [
            "s3cret",
            KEY,
            "password: \"r\"",
            "password: \"p\"",
            "password: \"m\"",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert!(text.contains("<redacted>"));
    }
}
