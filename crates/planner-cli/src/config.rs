//! Configuration file, device id and file permissions (C6, C9).
//!
//! docs/technical-spec/cli.md#configuration-and-credentials: `config.toml` in
//! `ProjectDirs::from("", "", "planner")?.config_dir()`, with the keys `server_url`,
//! `device_id` and `token`. Linux and macOS: directory 0700, file 0600, and a file readable by
//! group or others is refused. Windows: an owner-only protected DACL (`acl_windows`), and a
//! file whose DACL grants anyone else access is refused. `PLANNER_TOKEN` and `PLANNER_SERVER_URL` override the file; the
//! `DEVICE-ID` has no override. Every refusal is exit 8.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use rand::TryRngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};

use crate::output::{self, CliError, ErrorCode};

/// The environment variable that replaces `token`.
pub const ENV_TOKEN: &str = "PLANNER_TOKEN";
/// The environment variable that replaces `server_url`.
pub const ENV_SERVER_URL: &str = "PLANNER_SERVER_URL";

/// The configuration file name inside the configuration directory.
const FILE_NAME: &str = "config.toml";

/// A secret value (the token): never printed, never in `Debug` output.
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
    pub const LEN: usize = 24;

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
            OsRng.try_fill_bytes(&mut buf).map_err(|e| {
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
/// No `Debug`: it holds the token in clear.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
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
        if let Some(token) = &file.token {
            output::register_secret(token);
        }
        Ok(Self { path, file })
    }

    /// The configuration file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The stored `server_url`, without the environment override.
    #[must_use]
    pub fn server_url(&self) -> Option<&str> {
        self.file.server_url.as_deref()
    }

    /// Whether a `token` is stored, without the environment override.
    #[must_use]
    pub fn has_token(&self) -> bool {
        self.file.token.is_some()
    }

    /// Stores `url` as `server_url` and saves the file.
    pub fn set_server_url(&mut self, url: String) -> Result<(), CliError> {
        self.file.server_url = Some(url);
        self.save()
    }

    /// Stores `token` and saves the file.
    pub fn set_token(&mut self, token: &Secret) -> Result<(), CliError> {
        self.file.token = Some(token.expose().to_owned());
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
    fn save(&self) -> Result<(), CliError> {
        let dir = self.path.parent().ok_or_else(|| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                format!("{} has no parent directory", self.path.display()),
            )
        })?;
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

/// The effective settings of one run: the file values with the environment overrides applied
/// (cli.md, Overrides).
#[derive(Debug)]
pub struct Settings {
    /// `PLANNER_SERVER_URL`, else the file's `server_url`.
    pub server_url: Option<String>,
    /// `PLANNER_TOKEN`, else the file's `token`.
    pub token: Option<Secret>,
}

impl Settings {
    /// Applies the environment overrides to `store`. An empty variable counts as unset.
    ///
    /// Errors: a variable that is not valid Unicode (exit 8, `CONFIG_UNREADABLE`).
    pub fn resolve(store: &ConfigStore) -> Result<Self, CliError> {
        let server_url = env_override(ENV_SERVER_URL)?.or_else(|| store.file.server_url.clone());
        let token = env_override(ENV_TOKEN)?
            .or_else(|| store.file.token.clone())
            .map(Secret::new);
        Ok(Self { server_url, token })
    }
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
