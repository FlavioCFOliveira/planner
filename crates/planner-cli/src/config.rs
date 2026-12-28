//! Configuration file, device id, stored credentials, lock and file permissions (C6, C9, C12).
//!
//! docs/technical-spec/cli.md#configuration-and-credentials: `config.toml` in
//! `ProjectDirs::from("", "", "planner")?.config_dir()`, with the keys `server_url`,
//! `device_id`, the `login` token (`access_token`, `access_expires`, `refresh_token`,
//! `refresh_expires`), the table `pending_login` and `completed_state`. A legacy `token` key is
//! accepted, ignored and dropped at the next write. Linux and macOS: directory 0700, file 0600,
//! and a file readable by group or others is refused. Windows: an owner-only protected DACL
//! (`acl_windows`), and a file whose DACL grants anyone else access is refused. The same rules
//! apply to `config.lock`, whose exclusive lock serialises credential writes across processes
//! (C12). `PLANNER_SERVER_URL` overrides `server_url`; `PLANNER_TOKEN` with `PLANNER_DEVICE_ID`
//! supplies a setup token. Every refusal is exit 8.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use planner_api_types::limits::{CREDENTIAL_BODY_LEN, DEVICE_ID_LEN};
use rand::TryRng;
use rand::rngs::SysRng;
use serde::{Deserialize, Serialize};

use crate::output::{self, CliError, ErrorCode};
use crate::utc;

/// The environment variable that supplies a setup token (FR-AUTH-061).
pub const ENV_TOKEN: &str = "PLANNER_TOKEN";
/// The environment variable that supplies the setup token's `DEVICE-ID` (FR-AUTH-061).
pub const ENV_DEVICE_ID: &str = "PLANNER_DEVICE_ID";
/// The environment variable that replaces `server_url`.
pub const ENV_SERVER_URL: &str = "PLANNER_SERVER_URL";

/// The configuration file name inside the configuration directory.
const FILE_NAME: &str = "config.toml";
/// The lock file name inside the configuration directory (C12).
const LOCK_NAME: &str = "config.lock";

/// The prefix of a setup token (security.md, Credentials).
const SETUP_TOKEN_PREFIX: &str = "plnr_st_";

/// How long a login waits, and a pending login stays completable: as long as the server keeps its
/// code (FR-AUTH-066).
pub const LOGIN_LIFETIME_SECS: i64 = planner_api_types::limits::LOGIN_MINUTES as i64 * 60;

/// Whether a login started at `created` (Unix seconds; `None` when unreadable) can still
/// complete at `now` (Unix seconds, wall clock): younger than [`LOGIN_LIFETIME_SECS`]. The one
/// deadline of a waiting `auth login` (the saved `pending_login.created`), of `auth login
/// --code`, and of a waiting `auth setup-token` (its in-memory `created`) (FR-AUTH-055,
/// FR-AUTH-066).
#[must_use]
pub fn login_live(created: Option<i64>, now: i64) -> bool {
    created.is_some_and(|created| now < created + LOGIN_LIFETIME_SECS)
}

/// A proactive refresh happens when the access credential expires within this many seconds
/// (cli.md, Proactive refresh).
pub const REFRESH_MARGIN_SECS: i64 = 60;

/// A secret value (a credential, a PKCE verifier): never printed, never in `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps `value` and registers it for redaction from every output.
    #[must_use]
    pub fn new(value: String) -> Self {
        output::register_secret(&value);
        Self(value)
    }

    /// The secret value, for the `Authorization` header only.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}

/// A `DEVICE-ID`: 24 characters from `[A-Za-z0-9]` (FR-AUTH-013, FR-AUTH-023). `GUI` can never
/// be one (FR-AUTH-016).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceId(String);

impl DeviceId {
    /// The length of a `DEVICE-ID`.
    pub const LEN: usize = DEVICE_ID_LEN;

    /// The alphabet `[A-Za-z0-9]`.
    const ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

    /// The largest multiple of 62 that fits a byte: bytes at or above it are rejected, so
    /// `byte % 62` is uniform (no modulo bias).
    const REJECT_FROM: u8 = 248;

    /// `value` when it matches `[A-Za-z0-9]{24}`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        (value.len() == Self::LEN && value.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then(|| Self(value.to_owned()))
    }

    /// Draws a new `DEVICE-ID` from the operating system's CSPRNG by rejection sampling
    /// (FR-AUTH-013).
    ///
    /// Errors: the OS random source fails (exit 8, `IO_ERROR`).
    pub fn generate() -> Result<Self, CliError> {
        let mut id = String::with_capacity(Self::LEN);
        let mut buf = [0_u8; 32];
        while id.len() < Self::LEN {
            SysRng.try_fill_bytes(&mut buf).map_err(|e| {
                CliError::new(
                    ErrorCode::IoError,
                    format!("the operating system random source failed: {e}"),
                )
            })?;
            for &byte in buf.iter().filter(|&&b| b < Self::REJECT_FROM) {
                if id.len() == Self::LEN {
                    break;
                }
                id.push(char::from(Self::ALPHABET[usize::from(byte % 62)]));
            }
        }
        Ok(Self(id))
    }

    /// The `DEVICE-ID` text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The on-disk contents of `config.toml` (cli.md, Contents). Unknown keys are refused, so a
/// misspelt key is reported instead of silently ignored.
///
/// No `Debug`: it holds credentials in clear.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access_expires: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_expires: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed_state: Option<String>,
    /// The token of the CLI before the CLI login: accepted, ignored, never written back
    /// (central migration 2 revoked every such token).
    #[serde(default, skip_serializing)]
    #[expect(dead_code, reason = "read only to accept the legacy key")]
    token: Option<toml::Value>,
    /// Last: a TOML table follows the plain keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_login: Option<PendingFile>,
}

/// The `[pending_login]` table.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingFile {
    state: String,
    code_verifier: String,
    created: String,
}

/// The stored `login` token (cli.md, Contents). It exists when `refresh_token` is stored; a
/// missing or unreadable access credential or expiry only forces a refresh.
#[derive(Debug, Clone)]
pub struct LoginTokens {
    /// The access credential, `plnr_at_…`.
    pub access: Option<Secret>,
    /// Its expiry, Unix seconds.
    pub access_expires: Option<i64>,
    /// The refresh credential, `plnr_rt_…`.
    pub refresh: Secret,
    /// The refresh credential's expiry as stored (RFC 3339), for `auth login` output.
    pub refresh_expires: Option<String>,
    /// The access expiry as stored (RFC 3339), for output.
    pub access_expires_text: Option<String>,
}

impl LoginTokens {
    /// The access credential when it is usable at `now`: present and expiring later than
    /// `now` + 60 s (cli.md, Proactive refresh).
    #[must_use]
    pub fn usable_access(&self, now: i64) -> Option<&Secret> {
        self.access
            .as_ref()
            .filter(|_| !needs_refresh(self.access_expires, now))
    }
}

/// Whether a request must first refresh: the access expiry is unknown or at most 60 s away
/// (cli.md, Proactive refresh).
#[must_use]
pub fn needs_refresh(access_expires: Option<i64>, now: i64) -> bool {
    access_expires.is_none_or(|expires| expires <= now + REFRESH_MARGIN_SECS)
}

/// The credentials a successful token request returned, as they are stored.
#[derive(Debug)]
pub struct NewLoginTokens<'a> {
    /// `access_token`.
    pub access: &'a Secret,
    /// `access_expiresdt`.
    pub access_expires: Option<&'a str>,
    /// `refresh_token`.
    pub refresh: &'a Secret,
    /// `expiresdt`.
    pub refresh_expires: Option<&'a str>,
}

/// The pending login of this device (cli.md, Start).
#[derive(Debug, Clone)]
pub struct PendingLogin {
    /// The `state`, 43 base64url characters.
    pub state: String,
    /// The PKCE verifier.
    pub code_verifier: Secret,
    /// When the login started, Unix seconds (`None` when unreadable: then it is expired).
    pub created: Option<i64>,
}

impl PendingLogin {
    /// Whether the pending login can still be completed at `now`: younger than 10 minutes
    /// (FR-AUTH-055, FR-AUTH-066).
    #[must_use]
    pub fn is_live(&self, now: i64) -> bool {
        login_live(self.created, now)
    }
}

/// The configuration file: its path and its stored values, before environment overrides.
///
/// Writes go through [`ConfigStore::save`]: atomic (temporary file and rename) with owner-only
/// permissions.
pub struct ConfigStore {
    path: PathBuf,
    file: FileConfig,
}

impl ConfigStore {
    /// Opens the configuration file of the current user. A missing file is an empty
    /// configuration; nothing is created until [`ConfigStore::save`].
    ///
    /// Errors: no home directory, unreadable or invalid file (exit 8, `CONFIG_UNREADABLE`);
    /// file accessible by anyone else (exit 8, `CONFIG_PERMISSIONS`).
    pub fn open() -> Result<Self, CliError> {
        let path = config_path()?;
        Self::open_at(path)
    }

    /// Opens the configuration file at `path` (see [`ConfigStore::open`]).
    pub fn open_at(path: PathBuf) -> Result<Self, CliError> {
        let mut handle = match File::open(&path) {
            Ok(handle) => handle,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path,
                    file: FileConfig::default(),
                });
            }
            Err(e) => return Err(unreadable(&path, &e)),
        };
        check_owner_only(&handle, &path)?;
        let mut text = String::new();
        handle
            .read_to_string(&mut text)
            .map_err(|e| unreadable(&path, &e))?;
        let file: FileConfig = toml::from_str(&text).map_err(|e| invalid_toml(&path, &text, &e))?;
        for secret in [&file.access_token, &file.refresh_token]
            .into_iter()
            .flatten()
        {
            output::register_secret(secret);
        }
        // The verifier is never printed; the `state` is not registered: it is part of the
        // printed login URL.
        if let Some(pending) = &file.pending_login {
            output::register_secret(&pending.code_verifier);
        }
        Ok(Self { path, file })
    }

    /// Re-reads the file from disk: under the lock, the values another process wrote.
    pub fn reopen(&self) -> Result<Self, CliError> {
        Self::open_at(self.path.clone())
    }

    /// Takes the exclusive lock of this file's directory (C12); see [`ConfigLock`].
    pub fn lock(&self) -> Result<ConfigLock, CliError> {
        ConfigLock::acquire(self.dir()?)
    }

    /// The stored `server_url`, before the environment override.
    #[cfg(test)]
    #[must_use]
    pub fn server_url(&self) -> Option<&str> {
        self.file.server_url.as_deref()
    }

    /// The stored `login` token, when a refresh credential is stored.
    #[must_use]
    pub fn login_tokens(&self) -> Option<LoginTokens> {
        let refresh = self.file.refresh_token.as_ref()?;
        Some(LoginTokens {
            access: self.file.access_token.clone().map(Secret::new),
            access_expires: self.file.access_expires.as_deref().and_then(utc::parse),
            refresh: Secret::new(refresh.clone()),
            refresh_expires: self.file.refresh_expires.clone(),
            access_expires_text: self.file.access_expires.clone(),
        })
    }

    /// Replaces the stored `login` token (not saved until [`ConfigStore::save`]).
    pub fn set_login_tokens(&mut self, tokens: &NewLoginTokens<'_>) {
        self.file.access_token = Some(tokens.access.expose().to_owned());
        self.file.access_expires = tokens.access_expires.map(str::to_owned);
        self.file.refresh_token = Some(tokens.refresh.expose().to_owned());
        self.file.refresh_expires = tokens.refresh_expires.map(str::to_owned);
    }

    /// Removes the stored `login` token (not saved until [`ConfigStore::save`]).
    pub fn clear_login_tokens(&mut self) {
        self.file.access_token = None;
        self.file.access_expires = None;
        self.file.refresh_token = None;
        self.file.refresh_expires = None;
    }

    /// The pending login, if any.
    #[must_use]
    pub fn pending_login(&self) -> Option<PendingLogin> {
        self.file.pending_login.as_ref().map(|p| PendingLogin {
            state: p.state.clone(),
            code_verifier: Secret::new(p.code_verifier.clone()),
            created: utc::parse(&p.created),
        })
    }

    /// Stores `pending` as the pending login, replacing any earlier one (not saved until
    /// [`ConfigStore::save`]).
    pub fn set_pending_login(&mut self, state: &str, code_verifier: &Secret, created: i64) {
        self.file.pending_login = Some(PendingFile {
            state: state.to_owned(),
            code_verifier: code_verifier.expose().to_owned(),
            created: utc::format(created),
        });
    }

    /// Removes the pending login (not saved until [`ConfigStore::save`]).
    pub fn clear_pending_login(&mut self) {
        self.file.pending_login = None;
    }

    /// The `state` of the last login completed on this device.
    #[must_use]
    pub fn completed_state(&self) -> Option<&str> {
        self.file.completed_state.as_deref()
    }

    /// Records `state` as the last completed login (not saved until [`ConfigStore::save`]).
    pub fn set_completed_state(&mut self, state: &str) {
        self.file.completed_state = Some(state.to_owned());
    }

    fn dir(&self) -> Result<&Path, CliError> {
        self.path.parent().ok_or_else(|| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                format!("{} has no parent directory", self.path.display()),
            )
        })
    }

    /// Stores `url` as `server_url` and saves the file.
    pub fn set_server_url(&mut self, url: String) -> Result<(), CliError> {
        self.file.server_url = Some(url);
        self.save()
    }

    /// The stored `DEVICE-ID`, or a new one generated and saved when there is none
    /// (FR-AUTH-012, FR-AUTH-021). An existing value is reused unchanged, also after the
    /// binary is replaced: it lives in the file only.
    ///
    /// Errors: a stored value that does not match `[A-Za-z0-9]{24}` (exit 8,
    /// `CONFIG_UNREADABLE`; it is never overwritten); the file cannot be written (exit 8).
    pub fn ensure_device_id(&mut self) -> Result<DeviceId, CliError> {
        if let Some(stored) = &self.file.device_id {
            return DeviceId::parse(stored).ok_or_else(|| {
                CliError::new(
                    ErrorCode::ConfigUnreadable,
                    format!(
                        "device_id in {} does not match [A-Za-z0-9]{{24}}",
                        self.path.display()
                    ),
                )
            });
        }
        let id = DeviceId::generate()?;
        self.file.device_id = Some(id.as_str().to_owned());
        self.save()?;
        Ok(id)
    }

    /// Writes the file atomically: a new owner-only temporary file in the same directory,
    /// flushed to disk, then renamed over `config.toml`. The directory is created owner-only
    /// when missing and made owner-only when present.
    pub fn save(&self) -> Result<(), CliError> {
        let dir = self.dir()?;
        create_owner_only_dir(dir)?;
        let text = toml::to_string(&self.file).map_err(|e| {
            CliError::new(
                ErrorCode::IoError,
                format!("cannot serialise the configuration: {e}"),
            )
        })?;
        let tmp = dir.join(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
        // A leftover of a crashed run that had the same process id.
        let _ = fs::remove_file(&tmp);
        let result = write_owner_only(&tmp, text.as_bytes())
            .and_then(|()| fs::rename(&tmp, &self.path).map_err(|e| write_error(&self.path, &e)));
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result?;
        sync_dir(dir);
        Ok(())
    }
}

/// The exclusive lock on `config.lock` (C12): held while refreshing, completing a login,
/// logging out and writing `pending_login`; released when dropped or when the process ends
/// (`std::fs::File::lock`).
#[derive(Debug)]
pub struct ConfigLock {
    _file: File,
}

impl ConfigLock {
    /// Creates `config.lock` owner-only in `dir` when missing (never deleted), refuses one
    /// accessible by anyone else, and blocks until its exclusive lock is free.
    ///
    /// Errors: the directory or the file cannot be created or locked (exit 8,
    /// `CONFIG_UNREADABLE`); the file is accessible by anyone else (exit 8,
    /// `CONFIG_PERMISSIONS`).
    pub fn acquire(dir: &Path) -> Result<Self, CliError> {
        create_owner_only_dir(dir)?;
        let path = dir.join(LOCK_NAME);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path).map_err(|e| write_error(&path, &e))?;
        #[cfg(windows)]
        crate::acl_windows::protect_file(&path)?;
        check_owner_only(&file, &path)?;
        file.lock().map_err(|e| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                format!("cannot lock {}: {e}", path.display()),
            )
        })?;
        Ok(Self { _file: file })
    }
}

/// The credential supplied by the environment (cli.md, Overrides; FR-AUTH-061).
#[derive(Debug)]
pub enum EnvCredential {
    /// `PLANNER_TOKEN` unset or empty: the stored `login` token applies.
    None,
    /// A setup token and its `DEVICE-ID`.
    Setup {
        /// `PLANNER_TOKEN`.
        token: Secret,
        /// `PLANNER_DEVICE_ID`.
        device_id: DeviceId,
    },
    /// `PLANNER_TOKEN` is set but is not a setup token (`TOKEN_INVALID`, FR-AUTH-045).
    NotSetupToken {
        /// `PLANNER_DEVICE_ID`.
        device_id: DeviceId,
    },
}

impl EnvCredential {
    /// Reads `PLANNER_TOKEN` and `PLANNER_DEVICE_ID`. `PLANNER_DEVICE_ID` applies only with
    /// `PLANNER_TOKEN` and is ignored otherwise.
    ///
    /// Errors: `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` (exit 8, `DEVICE_ID_MISSING`);
    /// a `PLANNER_DEVICE_ID` outside `[A-Za-z0-9]{24}` (exit 8, `DEVICE_ID_INVALID`); a
    /// variable that is not valid Unicode (exit 8, `CONFIG_UNREADABLE`).
    pub fn from_env() -> Result<Self, CliError> {
        Self::resolve(env_override(ENV_TOKEN)?, env_override(ENV_DEVICE_ID)?)
    }

    fn resolve(token: Option<String>, device_id: Option<String>) -> Result<Self, CliError> {
        let Some(token) = token else {
            return Ok(Self::None);
        };
        output::register_secret(&token);
        let raw = device_id.ok_or_else(|| {
            CliError::new(
                ErrorCode::DeviceIdMissing,
                format!(
                    "PLANNER_TOKEN is set but PLANNER_DEVICE_ID is not. {}",
                    output::DEVICE_ID_FIX_HINT
                ),
            )
        })?;
        let device_id = DeviceId::parse(&raw).ok_or_else(|| {
            CliError::new(
                ErrorCode::DeviceIdInvalid,
                format!(
                    "PLANNER_DEVICE_ID does not match [A-Za-z0-9]{{24}}. {}",
                    output::DEVICE_ID_FIX_HINT
                ),
            )
        })?;
        if !is_setup_token(&token) {
            return Ok(Self::NotSetupToken { device_id });
        }
        Ok(Self::Setup {
            token: Secret::new(token),
            device_id,
        })
    }
}

/// The environment credential as `auth status` reads it (cli.md, `auth status`; FR-AUTH-064,
/// OQ-118): a `PLANNER_DEVICE_ID` outside `[A-Za-z0-9]{24}` beside `PLANNER_TOKEN` is reported
/// in the output, not raised as a failure.
#[derive(Debug)]
pub enum StatusEnv {
    /// The credential, as every other command reads it.
    Credential(EnvCredential),
    /// `PLANNER_TOKEN` is set and `PLANNER_DEVICE_ID` does not match `[A-Za-z0-9]{24}`.
    DeviceIdInvalid {
        /// `PLANNER_DEVICE_ID`, as given.
        device_id: String,
    },
}

impl StatusEnv {
    /// Reads `PLANNER_TOKEN` and `PLANNER_DEVICE_ID` for `auth status`.
    ///
    /// Errors: those of [`EnvCredential::from_env`] except `DEVICE_ID_INVALID`.
    pub fn from_env() -> Result<Self, CliError> {
        Self::resolve(env_override(ENV_TOKEN)?, env_override(ENV_DEVICE_ID)?)
    }

    fn resolve(token: Option<String>, device_id: Option<String>) -> Result<Self, CliError> {
        if let (Some(token), Some(raw)) = (&token, &device_id)
            && DeviceId::parse(raw).is_none()
        {
            // Checked before PLANNER_TOKEN, as for every command (cli.md, Overrides).
            output::register_secret(token);
            return Ok(Self::DeviceIdInvalid {
                device_id: raw.clone(),
            });
        }
        EnvCredential::resolve(token, device_id).map(Self::Credential)
    }
}

/// Whether `token` has the shape of a setup token: `plnr_st_` and 43 base64url characters
/// (security.md, Credentials).
#[must_use]
pub fn is_setup_token(token: &str) -> bool {
    token.strip_prefix(SETUP_TOKEN_PREFIX).is_some_and(|rest| {
        rest.len() == CREDENTIAL_BODY_LEN
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// `PLANNER_SERVER_URL`, else the file's `server_url` (cli.md, Overrides). An empty variable
/// counts as unset.
///
/// Errors: a variable that is not valid Unicode (exit 8, `CONFIG_UNREADABLE`).
pub fn effective_server_url(store: &ConfigStore) -> Result<Option<String>, CliError> {
    Ok(env_override(ENV_SERVER_URL)?.or_else(|| store.file.server_url.clone()))
}

/// The configuration file path: `config.toml` in the platform's per-user configuration
/// directory (C9).
///
/// Errors: no home directory (exit 8, `CONFIG_UNREADABLE`).
pub fn config_path() -> Result<PathBuf, CliError> {
    ProjectDirs::from("", "", "planner")
        .map(|dirs| dirs.config_dir().join(FILE_NAME))
        .ok_or_else(|| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                "no home directory could be determined for the configuration file",
            )
        })
}

fn env_override(name: &str) -> Result<Option<String>, CliError> {
    match std::env::var(name) {
        Ok(value) if value.is_empty() => Ok(None),
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(CliError::new(
            ErrorCode::ConfigUnreadable,
            format!("{name} is not valid Unicode"),
        )),
    }
}

fn unreadable(path: &Path, e: &io::Error) -> CliError {
    CliError::new(
        ErrorCode::ConfigUnreadable,
        format!("cannot read {}: {e}", path.display()),
    )
}

fn write_error(path: &Path, e: &io::Error) -> CliError {
    CliError::new(
        ErrorCode::ConfigUnreadable,
        format!("cannot write {}: {e}", path.display()),
    )
}

/// The TOML error as one sentence with its line. The parser's own rendering quotes the
/// offending source line, which may hold the token, so only the message and the line number
/// are kept (the output scrubber is a second barrier).
fn invalid_toml(path: &Path, text: &str, e: &toml::de::Error) -> CliError {
    let line = e
        .span()
        .map(|span| text[..span.start.min(text.len())].matches('\n').count() + 1);
    let message = e.message().trim_end_matches('\n').replace('\n', "; ");
    let detail = match line {
        Some(line) => format!(
            "invalid configuration file {} line {line}: {message}",
            path.display()
        ),
        None => format!("invalid configuration file {}: {message}", path.display()),
    };
    CliError::new(ErrorCode::ConfigUnreadable, detail)
}

/// Refuses a configuration file accessible by anyone but its owner (cli.md, Protection).
#[cfg(unix)]
fn check_owner_only(handle: &File, path: &Path) -> Result<(), CliError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = handle
        .metadata()
        .map_err(|e| unreadable(path, &e))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        return Err(CliError::new(
            ErrorCode::ConfigPermissions,
            format!(
                "{} is accessible by group or others (mode {:04o}); run `chmod 600` on it",
                path.display(),
                mode & 0o7777
            ),
        ));
    }
    Ok(())
}

/// Refuses a configuration file whose DACL grants access to anyone else (cli.md, Protection).
#[cfg(windows)]
fn check_owner_only(_handle: &File, path: &Path) -> Result<(), CliError> {
    crate::acl_windows::verify_owner_only(path)
}

#[cfg(not(any(unix, windows)))]
fn check_owner_only(_handle: &File, _path: &Path) -> Result<(), CliError> {
    Ok(())
}

/// Creates `dir` (and missing parents) and makes it owner-only: mode 0700.
#[cfg(unix)]
fn create_owner_only_dir(dir: &Path) -> Result<(), CliError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| write_error(dir, &e))?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| {
        CliError::new(
            ErrorCode::ConfigPermissions,
            format!("cannot set mode 0700 on {}: {e}", dir.display()),
        )
    })
}

/// Creates `dir` (and missing parents) and sets its owner-only protected DACL.
#[cfg(windows)]
fn create_owner_only_dir(dir: &Path) -> Result<(), CliError> {
    fs::create_dir_all(dir).map_err(|e| write_error(dir, &e))?;
    crate::acl_windows::protect_dir(dir)
}

#[cfg(not(any(unix, windows)))]
fn create_owner_only_dir(dir: &Path) -> Result<(), CliError> {
    fs::create_dir_all(dir).map_err(|e| write_error(dir, &e))
}

/// Creates `path` (which must not exist) owner-only, writes `bytes` and flushes them to disk.
fn write_owner_only(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = options.open(path).map_err(|e| write_error(path, &e))?;
    // The file inherits the directory's owner-only entry; its own protected DACL is set
    // before any byte is written, and the rename keeps it.
    #[cfg(windows)]
    crate::acl_windows::protect_file(path)?;
    handle
        .write_all(bytes)
        .and_then(|()| handle.sync_all())
        .map_err(|e| write_error(path, &e))
}

/// Flushes the directory entry of the rename to disk (POSIX); best effort.
#[cfg(unix)]
fn sync_dir(dir: &Path) {
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::exit::Exit;

    /// A scratch directory under the system temporary directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            // Unique per process and per test: a relaxed counter is enough.
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("planner-cli-unit-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create the scratch directory");
            Self(path)
        }

        /// `config.toml` inside a `planner` directory that does not exist yet.
        fn config_path(&self) -> PathBuf {
            self.0.join("planner").join(FILE_NAME)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn is_device_id(text: &str) -> bool {
        text.len() == 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
    }

    /// FR-AUTH-013: 10,000 generations all match `^[A-Za-z0-9]{24}$`.
    #[test]
    fn ten_thousand_generated_device_ids_match_the_pattern() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..10_000 {
            let id = DeviceId::generate().expect("OS random source");
            assert!(is_device_id(id.as_str()), "{}", id.as_str());
            seen.insert(id.as_str().to_owned());
        }
        // 62^24 values: a collision among 10,000 draws would mean a broken generator.
        assert_eq!(seen.len(), 10_000);
    }

    /// The generator uses the whole alphabet, so no character class is lost.
    #[test]
    fn generated_device_ids_cover_the_alphabet() {
        let mut used = std::collections::HashSet::new();
        for _ in 0..2_000 {
            used.extend(
                DeviceId::generate()
                    .expect("OS random source")
                    .as_str()
                    .bytes(),
            );
        }
        assert_eq!(used.len(), 62);
    }

    #[test]
    fn device_id_parse_accepts_only_the_pattern() {
        assert!(DeviceId::parse("AbCdEfGhIjKlMnOpQrStUv12").is_some());
        for bad in [
            "",
            "GUI",
            "AbCdEfGhIjKlMnOpQrStUv1",
            "AbCdEfGhIjKlMnOpQrStUv123",
            "AbCdEfGhIjKlMnOpQrStUv1-",
            "AbCdEfGhIjKlMnOpQrStUv1é",
            " bCdEfGhIjKlMnOpQrStUv12",
        ] {
            assert!(DeviceId::parse(bad).is_none(), "{bad:?}");
        }
    }

    /// FR-AUTH-012, FR-AUTH-021: generated once and written; reused by the same store and by
    /// a later run that reopens the file.
    #[test]
    fn device_id_is_generated_once_then_reused() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("missing file is empty");
        assert!(!path.exists(), "nothing is written before a value exists");
        let first = store.ensure_device_id().expect("generated");
        assert!(path.exists());
        assert_eq!(store.ensure_device_id().expect("reused"), first);
        let mut reopened = ConfigStore::open_at(path.clone()).expect("readable");
        assert_eq!(reopened.ensure_device_id().expect("reused"), first);
        let text = fs::read_to_string(&path).expect("readable");
        assert_eq!(text, format!("device_id = \"{}\"\n", first.as_str()));
    }

    const ACCESS: &str = "plnr_at_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const REFRESH: &str = "plnr_rt_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

    fn store_tokens(store: &mut ConfigStore, access: &str, refresh: &str, access_expires: &str) {
        store.set_login_tokens(&NewLoginTokens {
            access: &Secret::new(access.to_owned()),
            access_expires: Some(access_expires),
            refresh: &Secret::new(refresh.to_owned()),
            refresh_expires: Some("2027-01-03T10:00:00Z"),
        });
    }

    /// Saving the server URL or the credentials keeps the `DEVICE-ID`.
    #[test]
    fn other_writes_keep_the_device_id() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        let id = store.ensure_device_id().expect("generated");
        store
            .set_server_url("https://planner.example.org/".to_owned())
            .expect("saved");
        store_tokens(&mut store, ACCESS, REFRESH, "2026-12-04T18:00:00Z");
        store.save().expect("saved");
        let mut reopened = ConfigStore::open_at(path).expect("readable");
        assert_eq!(reopened.ensure_device_id().expect("reused"), id);
        assert_eq!(reopened.server_url(), Some("https://planner.example.org/"));
        let tokens = reopened.login_tokens().expect("stored");
        assert_eq!(tokens.access.as_ref().map(Secret::expose), Some(ACCESS));
        assert_eq!(tokens.refresh.expose(), REFRESH);
        assert_eq!(
            tokens.access_expires,
            utc::parse("2026-12-04T18:00:00Z"),
            "parsed expiry"
        );
        assert_eq!(
            tokens.refresh_expires.as_deref(),
            Some("2027-01-03T10:00:00Z")
        );
    }

    /// cli.md, Contents: the full file format, `pending_login` as the last table.
    #[test]
    fn file_format_with_credentials_and_pending_login() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        store.file.server_url = Some("https://p.example.org/".to_owned());
        store.file.device_id = Some("AbCdEfGhIjKlMnOpQrStUv12".to_owned());
        store_tokens(&mut store, ACCESS, REFRESH, "2026-12-04T18:00:00Z");
        let verifier = Secret::new("v".repeat(43));
        store.set_pending_login(&"s".repeat(43), &verifier, 1_796_378_400);
        store.set_completed_state(&"c".repeat(43));
        store.save().expect("saved");
        let text = fs::read_to_string(&path).expect("readable");
        let expected = format!(
            "server_url = \"https://p.example.org/\"\n\
             device_id = \"AbCdEfGhIjKlMnOpQrStUv12\"\n\
             access_token = \"{ACCESS}\"\n\
             access_expires = \"2026-12-04T18:00:00Z\"\n\
             refresh_token = \"{REFRESH}\"\n\
             refresh_expires = \"2027-01-03T10:00:00Z\"\n\
             completed_state = \"{c}\"\n\
             \n\
             [pending_login]\n\
             state = \"{s}\"\n\
             code_verifier = \"{v}\"\n\
             created = \"2026-12-04T10:00:00Z\"\n",
            c = "c".repeat(43),
            s = "s".repeat(43),
            v = "v".repeat(43),
        );
        assert_eq!(text, expected);
        let reopened = ConfigStore::open_at(path).expect("readable");
        let pending = reopened.pending_login().expect("pending");
        assert_eq!(pending.state, "s".repeat(43));
        assert_eq!(pending.code_verifier.expose(), "v".repeat(43));
        assert_eq!(pending.created, Some(1_796_378_400));
        assert!(pending.is_live(1_796_378_400 + 599));
        assert!(!pending.is_live(1_796_378_400 + 600));
        assert_eq!(reopened.completed_state(), Some("c".repeat(43).as_str()));
    }

    /// cli.md, Contents: a legacy `token` key is accepted, ignored (no login token) and
    /// removed at the next write.
    #[test]
    fn legacy_token_key_is_ignored_and_dropped_at_the_next_write() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        store.ensure_device_id().expect("generated");
        let device = fs::read_to_string(&path).expect("readable");
        fs::write(
            &path,
            format!("{device}token = \"plnr_bGVnYWN5LXRva2VuLXZhbHVl\"\n"),
        )
        .expect("write");
        let mut store = ConfigStore::open_at(path.clone()).expect("legacy key accepted");
        assert!(
            store.login_tokens().is_none(),
            "the legacy token is not a login token"
        );
        store
            .set_server_url("https://p.example.org/".to_owned())
            .expect("saved");
        let text = fs::read_to_string(&path).expect("readable");
        assert!(!text.contains("token"), "{text}");
        assert!(text.starts_with("server_url = "), "{text}");
    }

    /// Clearing the credentials keeps every other key.
    #[test]
    fn clearing_credentials_keeps_the_rest() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        let id = store.ensure_device_id().expect("generated");
        store_tokens(&mut store, ACCESS, REFRESH, "2026-12-04T18:00:00Z");
        store.set_completed_state(&"c".repeat(43));
        store.save().expect("saved");
        store.clear_login_tokens();
        store.save().expect("saved");
        let text = fs::read_to_string(&path).expect("readable");
        assert_eq!(
            text,
            format!(
                "device_id = \"{}\"\ncompleted_state = \"{}\"\n",
                id.as_str(),
                "c".repeat(43)
            )
        );
    }

    /// cli.md, Proactive refresh: refresh when the expiry is unknown or at most 60 s away.
    #[test]
    fn refresh_timing_decision() {
        let now = 1_796_378_400;
        assert!(needs_refresh(None, now));
        assert!(needs_refresh(Some(now - 1), now));
        assert!(needs_refresh(Some(now), now));
        assert!(needs_refresh(Some(now + 60), now));
        assert!(!needs_refresh(Some(now + 61), now));
        assert!(!needs_refresh(Some(now + 8 * 3600), now));
        let tokens = LoginTokens {
            access: Some(Secret::new(ACCESS.to_owned())),
            access_expires: Some(now + 61),
            refresh: Secret::new(REFRESH.to_owned()),
            refresh_expires: None,
            access_expires_text: None,
        };
        assert!(tokens.usable_access(now).is_some());
        assert!(tokens.usable_access(now + 1).is_none());
        let no_access = LoginTokens {
            access: None,
            ..tokens
        };
        assert!(no_access.usable_access(now).is_none());
    }

    /// FR-AUTH-064 (OQ-118): `auth status` reads a malformed `PLANNER_DEVICE_ID` beside
    /// `PLANNER_TOKEN` as a case to report, whatever the token; everything else as every
    /// command does, `DEVICE_ID_MISSING` included.
    #[test]
    fn status_environment_reports_a_malformed_device_id() {
        let st = format!("plnr_st_{}", "S".repeat(43));
        let short = "A".repeat(23);
        for token in [st.clone(), "plnr_at_whatever".to_owned()] {
            match StatusEnv::resolve(Some(token), Some(short.clone())) {
                Ok(StatusEnv::DeviceIdInvalid { device_id }) => assert_eq!(device_id, short),
                other => panic!("{other:?}"),
            }
        }
        assert!(matches!(
            StatusEnv::resolve(None, Some(short)),
            Ok(StatusEnv::Credential(EnvCredential::None))
        ));
        assert!(matches!(
            StatusEnv::resolve(
                Some(st.clone()),
                Some("AbCdEfGhIjKlMnOpQrStUv12".to_owned())
            ),
            Ok(StatusEnv::Credential(EnvCredential::Setup { .. }))
        ));
        let err = StatusEnv::resolve(Some(st), None).expect_err("missing");
        assert_eq!(err.code(), ErrorCode::DeviceIdMissing);
    }

    /// cli.md, Overrides: `PLANNER_DEVICE_ID` applies only with `PLANNER_TOKEN`; a token that
    /// is not a setup token is reported, not used.
    #[test]
    fn environment_credential_resolution() {
        let st = format!("plnr_st_{}", "S".repeat(43));
        let dev = "AbCdEfGhIjKlMnOpQrStUv12";
        assert!(matches!(
            EnvCredential::resolve(None, Some(dev.to_owned())),
            Ok(EnvCredential::None)
        ));
        match EnvCredential::resolve(Some(st.clone()), Some(dev.to_owned())) {
            Ok(EnvCredential::Setup { token, device_id }) => {
                assert_eq!(token.expose(), st);
                assert_eq!(device_id.as_str(), dev);
            }
            other => panic!("{other:?}"),
        }
        let err = EnvCredential::resolve(Some(st.clone()), None).expect_err("missing");
        assert_eq!(err.code(), ErrorCode::DeviceIdMissing);
        assert_eq!(err.exit(), Exit::Local);
        // The remedy of FR-AUTH-064 too: the same fix sentence as auth status gives.
        assert_eq!(
            err.detail(),
            "PLANNER_TOKEN is set but PLANNER_DEVICE_ID is not. Set PLANNER_DEVICE_ID to the \
             device_id that planner auth setup-token printed with this token, or run planner \
             auth setup-token for a new token."
        );
        let err = EnvCredential::resolve(Some(st), Some("GUI".to_owned())).expect_err("bad");
        assert_eq!(err.code(), ErrorCode::DeviceIdInvalid);
        assert_eq!(err.exit(), Exit::Local);
        // The remedy of FR-AUTH-064, as auth status gives it.
        assert_eq!(
            err.detail(),
            "PLANNER_DEVICE_ID does not match [A-Za-z0-9]{24}. Set PLANNER_DEVICE_ID to the \
             device_id that planner auth setup-token printed with this token, or run planner \
             auth setup-token for a new token."
        );
        for not_setup in [
            ACCESS.to_owned(),
            REFRESH.to_owned(),
            "plnr_st_short".to_owned(),
            format!("plnr_st_{}!", "S".repeat(42)),
            "plnr_dW5pdC1sZWdhY3k".to_owned(),
        ] {
            assert!(
                matches!(
                    EnvCredential::resolve(Some(not_setup.clone()), Some(dev.to_owned())),
                    Ok(EnvCredential::NotSetupToken { .. })
                ),
                "{not_setup}"
            );
        }
    }

    /// C12: the lock is exclusive across handles (`File::lock` locks are per open file
    /// description, so a second handle in the same process blocks like another process).
    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let scratch = Scratch::new();
        let dir = scratch.config_path().parent().expect("dir").to_owned();
        let first = ConfigLock::acquire(&dir).expect("first lock");
        let probe = File::options()
            .read(true)
            .write(true)
            .open(dir.join(LOCK_NAME))
            .expect("open");
        assert!(
            matches!(probe.try_lock(), Err(std::fs::TryLockError::WouldBlock)),
            "held by the first handle"
        );
        drop(first);
        probe.try_lock().expect("free after drop");
        drop(probe);
        let (tx, rx) = std::sync::mpsc::channel();
        let held = ConfigLock::acquire(&dir).expect("lock again");
        let waiter_dir = dir.clone();
        let waiter = std::thread::spawn(move || {
            let lock = ConfigLock::acquire(&waiter_dir).expect("acquired after release");
            tx.send(()).expect("send");
            drop(lock);
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "the second acquire blocks while the lock is held"
        );
        drop(held);
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("acquired after release");
        waiter.join().expect("joined");
    }

    /// A stored value outside the pattern is refused and never overwritten.
    #[test]
    fn invalid_stored_device_id_is_refused_and_kept() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        store.file.device_id = Some("GUI".to_owned());
        store.save().expect("saved");
        let mut reopened = ConfigStore::open_at(path.clone()).expect("readable");
        let err = reopened
            .ensure_device_id()
            .expect_err("GUI is not a DEVICE-ID");
        assert_eq!(err.code(), ErrorCode::ConfigUnreadable);
        assert_eq!(err.exit(), Exit::Local);
        assert_eq!(
            fs::read_to_string(&path).expect("readable"),
            "device_id = \"GUI\"\n"
        );
    }

    #[test]
    fn unknown_keys_and_invalid_toml_are_unreadable_without_echoing_the_token() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        // Create the directory and a valid owner-only file first.
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        store.ensure_device_id().expect("generated");
        let token = "plnr_dW5pdC1pbnZhbGlkLXRvbWwtdG9rZW4";
        for text in [
            format!("tokn = \"{token}\"\n"),
            format!("token = {token}\n"),
            format!("token = \"{token}\n"),
            "server_url = 3\n".to_owned(),
        ] {
            fs::write(&path, &text).expect("write");
            let err = ConfigStore::open_at(path.clone()).err().expect("refused");
            assert_eq!(err.code(), ErrorCode::ConfigUnreadable, "{text}");
            assert_eq!(err.exit(), Exit::Local);
            let rendered = crate::output::scrub(err.detail().as_bytes()).into_owned();
            let rendered = String::from_utf8(rendered).expect("UTF-8");
            assert!(!rendered.contains(token), "{rendered}");
        }
    }

    #[test]
    fn secret_debug_is_redacted() {
        let secret = Secret::new("plnr_dW5pdC1kZWJ1Zy1yZWRhY3RlZA".to_owned());
        let tokens = LoginTokens {
            access: Some(secret.clone()),
            access_expires: None,
            refresh: secret.clone(),
            refresh_expires: None,
            access_expires_text: None,
        };
        for rendered in [format!("{secret:?}"), format!("{tokens:?}")] {
            assert!(
                !rendered.contains("dW5pdC1kZWJ1Zy1yZWRhY3RlZA"),
                "{rendered}"
            );
            assert!(rendered.contains("[REDACTED]"), "{rendered}");
        }
    }

    /// cli.md, Protection (Windows): a file whose DACL grants access to anyone else is
    /// refused, exit 8 `CONFIG_PERMISSIONS`. The extra entry is a read ACE for Everyone
    /// (`S-1-1-0`), added with `icacls`. Proven in Windows CI only.
    #[cfg(windows)]
    #[test]
    fn file_with_an_extra_ace_is_refused_with_exit_8() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        let mut store = ConfigStore::open_at(path.clone()).expect("empty");
        store.ensure_device_id().expect("generated");
        assert!(
            ConfigStore::open_at(path.clone()).is_ok(),
            "owner-only file"
        );
        let status = std::process::Command::new("icacls")
            .arg(&path)
            .args(["/grant", "*S-1-1-0:(R)"])
            .status()
            .expect("run icacls");
        assert!(status.success(), "icacls /grant");
        let err = ConfigStore::open_at(path).err().expect("refused");
        assert_eq!(err.code(), ErrorCode::ConfigPermissions);
        assert_eq!(err.exit(), Exit::Local);
    }

    #[cfg(unix)]
    mod unix {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        fn mode(path: &Path) -> u32 {
            fs::metadata(path).expect("metadata").permissions().mode() & 0o7777
        }

        /// cli.md, Protection: directory 0700 and file 0600 when created.
        #[test]
        fn created_directory_is_0700_and_file_is_0600() {
            let scratch = Scratch::new();
            let path = scratch.config_path();
            let mut store = ConfigStore::open_at(path.clone()).expect("empty");
            store.ensure_device_id().expect("generated");
            assert_eq!(mode(path.parent().expect("dir")), 0o700);
            assert_eq!(mode(&path), 0o600);
            // A rewrite (temporary file and rename) keeps the mode.
            store
                .set_server_url("https://p.example.org/".to_owned())
                .expect("saved");
            assert_eq!(mode(&path), 0o600);
            // No temporary file is left behind.
            let entries: Vec<_> = fs::read_dir(path.parent().expect("dir"))
                .expect("listable")
                .map(|e| e.expect("entry").file_name())
                .collect();
            assert_eq!(entries, [std::ffi::OsString::from(FILE_NAME)]);
        }

        /// cli.md, Protection: `config.lock` is created 0600 and refused when too open.
        #[test]
        fn lock_file_is_0600_and_refused_when_open() {
            let scratch = Scratch::new();
            let dir = scratch.config_path().parent().expect("dir").to_owned();
            drop(ConfigLock::acquire(&dir).expect("lock"));
            let lock = dir.join(LOCK_NAME);
            assert_eq!(mode(&lock), 0o600);
            assert_eq!(mode(&dir), 0o700);
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).expect("chmod");
            let err = ConfigLock::acquire(&dir).expect_err("too open");
            assert_eq!(err.code(), ErrorCode::ConfigPermissions);
            assert_eq!(err.exit(), Exit::Local);
        }

        /// An existing directory that is too open is made owner-only on save.
        #[test]
        fn existing_open_directory_is_made_0700() {
            let scratch = Scratch::new();
            let path = scratch.config_path();
            let dir = path.parent().expect("dir");
            fs::create_dir_all(dir).expect("create");
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).expect("chmod");
            let mut store = ConfigStore::open_at(path.clone()).expect("empty");
            store.ensure_device_id().expect("generated");
            assert_eq!(mode(dir), 0o700);
        }

        /// A file readable or writable by group or others is refused: exit 8,
        /// `CONFIG_PERMISSIONS`.
        #[test]
        fn file_accessible_by_group_or_others_is_refused_with_exit_8() {
            let scratch = Scratch::new();
            let path = scratch.config_path();
            let mut store = ConfigStore::open_at(path.clone()).expect("empty");
            store.ensure_device_id().expect("generated");
            for bad in [0o644, 0o640, 0o604, 0o620, 0o602, 0o660, 0o666, 0o777] {
                fs::set_permissions(&path, fs::Permissions::from_mode(bad)).expect("chmod");
                let err = ConfigStore::open_at(path.clone()).err().expect("refused");
                assert_eq!(err.code(), ErrorCode::ConfigPermissions, "{bad:o}");
                assert_eq!(err.exit(), Exit::Local, "{bad:o}");
            }
            for good in [0o600, 0o400] {
                fs::set_permissions(&path, fs::Permissions::from_mode(good)).expect("chmod");
                assert!(ConfigStore::open_at(path.clone()).is_ok(), "{good:o}");
            }
        }

        /// A file that cannot be read is `CONFIG_UNREADABLE`, exit 8 (skipped as root, who
        /// reads any file).
        #[test]
        fn unreadable_file_is_exit_8() {
            let scratch = Scratch::new();
            let path = scratch.config_path();
            let mut store = ConfigStore::open_at(path.clone()).expect("empty");
            store.ensure_device_id().expect("generated");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod");
            if File::open(&path).is_ok() {
                return;
            }
            let err = ConfigStore::open_at(path).err().expect("refused");
            assert_eq!(err.code(), ErrorCode::ConfigUnreadable);
            assert_eq!(err.exit(), Exit::Local);
        }
    }
}
