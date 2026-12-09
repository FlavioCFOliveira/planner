//! `PhotoStore`: file-system `IPhotoStore` over the photo directory (`PLANNER_PHOTO_DIR`).
//!
//! The directory is given at construction; `planner-server` reads `PLANNER_PHOTO_DIR`
//! (architecture.md User photo storage). No image is decoded here: processing is business (LA11).
//! Every operation runs its blocking `std::fs` calls in one `spawn_blocking` task, so the async
//! runtime is never blocked.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use planner_data::error::DataError;
use planner_data::photo_store::{IPhotoStore, PhotoFile, PhotoFileName};
use planner_domain::time::UtcDateTime;
use planner_domain::values::PhotoKey;
use time::{OffsetDateTime, PrimitiveDateTime};

/// Storage name used in [`DataError::InvalidInput`] for photo files (layered-architecture.md
/// Data validation, row "Photo files").
const STORAGE: &str = "photo files";
/// Length of a key's file name: the lowercase hex of the 16 key bytes.
const KEY_HEX_LEN: usize = 32;
/// Suffix of the temporary file of an atomic write (U, 2026-11-30).
const TMP_SUFFIX: &str = ".tmp";

/// The file-system implementation of [`IPhotoStore`]: one file per key in a single directory.
#[derive(Debug, Clone)]
pub struct PhotoStore {
    dir: Arc<Path>,
}

impl PhotoStore {
    /// A store over the existing directory `dir`. The directory is not checked here: a missing or
    /// unreadable directory surfaces as [`DataError::Other`] on the first operation.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: Arc::from(dir.into()),
        }
    }

    /// The photo directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Runs `op` on the photo directory in a blocking task.
    async fn blocking<T, F>(&self, op: F) -> Result<T, DataError>
    where
        T: Send + 'static,
        F: FnOnce(&Path) -> Result<T, DataError> + Send + 'static,
    {
        let dir = Arc::clone(&self.dir);
        tokio::task::spawn_blocking(move || op(&dir))
            .await
            .map_err(|join| DataError::Other(Box::new(join)))?
    }
}

impl IPhotoStore for PhotoStore {
    async fn write(&self, key: &PhotoKey, content: &[u8]) -> Result<(), DataError> {
        // LA19: validated before any file is created.
        if content.is_empty() {
            return Err(DataError::InvalidInput {
                table: STORAGE,
                column: "content",
                rule: "content not empty",
            });
        }
        let name = file_name(&PhotoFileName::Photo(*key));
        let tmp_name = file_name(&PhotoFileName::Temporary(*key));
        let content = content.to_vec();
        self.blocking(move |dir| {
            let tmp = dir.join(tmp_name);
            let mut file = File::create(&tmp).map_err(other)?;
            file.write_all(&content).map_err(other)?;
            file.sync_all().map_err(other)?;
            drop(file);
            fs::rename(&tmp, dir.join(name)).map_err(other)?;
            sync_dir(dir).map_err(other)
        })
        .await
    }

    async fn read(&self, key: &PhotoKey) -> Result<Option<Vec<u8>>, DataError> {
        let name = file_name(&PhotoFileName::Photo(*key));
        self.blocking(move |dir| absent_as_none(fs::read(dir.join(name))))
            .await
    }

    async fn touch(&self, key: &PhotoKey) -> Result<bool, DataError> {
        let name = file_name(&PhotoFileName::Photo(*key));
        self.blocking(move |dir| {
            // Write access: setting file times requires it on some platforms (std `set_times`).
            let opened = OpenOptions::new().write(true).open(dir.join(name));
            let Some(file) = absent_as_none(opened)? else {
                return Ok(false);
            };
            file.set_modified(SystemTime::now()).map_err(other)?;
            Ok(true)
        })
        .await
    }

    async fn list(&self) -> Result<Vec<PhotoFile>, DataError> {
        self.blocking(|dir| {
            let mut files = Vec::new();
            for entry in fs::read_dir(dir).map_err(other)? {
                let entry = entry.map_err(other)?;
                let Some(name) = entry.file_name().to_str().and_then(parse_file_name) else {
                    continue;
                };
                // Not followed: only a regular file is listed. An entry deleted since
                // `read_dir` (a concurrent delete) is skipped.
                let Some(metadata) = absent_as_none(entry.metadata())? else {
                    continue;
                };
                if !metadata.is_file() {
                    continue;
                }
                let modified = to_utc(metadata.modified().map_err(other)?);
                files.push(PhotoFile { name, modified });
            }
            Ok(files)
        })
        .await
    }

    async fn delete(&self, name: &PhotoFileName) -> Result<bool, DataError> {
        let name = file_name(name);
        self.blocking(move |dir| Ok(absent_as_none(fs::remove_file(dir.join(name)))?.is_some()))
            .await
    }
}

/// `<key>` or `<key>.tmp`, `<key>` being the 32 lowercase hex characters of the key.
fn file_name(name: &PhotoFileName) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let (key, suffix) = match name {
        PhotoFileName::Photo(key) => (key, ""),
        PhotoFileName::Temporary(key) => (key, TMP_SUFFIX),
    };
    let mut out = String::with_capacity(KEY_HEX_LEN + suffix.len());
    for byte in key.as_bytes() {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out.push_str(suffix);
    out
}

/// Parses a directory entry name: a key (32 lowercase hex characters), optionally followed by
/// `.tmp`. Any other name is `None` and is skipped (U, 2026-11-30).
fn parse_file_name(name: &str) -> Option<PhotoFileName> {
    let (hex, temporary) = match name.strip_suffix(TMP_SUFFIX) {
        Some(hex) => (hex, true),
        None => (name, false),
    };
    let key = parse_key(hex)?;
    Some(if temporary {
        PhotoFileName::Temporary(key)
    } else {
        PhotoFileName::Photo(key)
    })
}

/// 32 lowercase hex characters into a key; uppercase hex is refused.
fn parse_key(hex: &str) -> Option<PhotoKey> {
    fn nibble(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    let hex = hex.as_bytes();
    if hex.len() != KEY_HEX_LEN {
        return None;
    }
    let mut bytes = [0u8; KEY_HEX_LEN / 2];
    let (pairs, _) = hex.as_chunks::<2>();
    for (byte, &[high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = (nibble(high)? << 4) | nibble(low)?;
    }
    Some(PhotoKey::new(bytes))
}

/// A file modification time as a UTC date-time truncated to whole seconds.
fn to_utc(at: SystemTime) -> UtcDateTime {
    let at = OffsetDateTime::from(at);
    let whole = PrimitiveDateTime::new(at.date(), at.time().truncate_to_second());
    UtcDateTime::from_whole_seconds(whole)
        .expect("a time truncated to whole seconds has no fractional second")
}

/// `Ok(None)` for "not found", the value for success, `DataError::Other` for any other error.
fn absent_as_none<T>(result: io::Result<T>) -> Result<Option<T>, DataError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(other(error)),
    }
}

fn other(error: io::Error) -> DataError {
    DataError::Other(Box::new(error))
}

/// Flushes the directory entry of the rename to disk, so that a committed `photo_key` never
/// names a file lost by a crash (architecture.md User photo storage, Replacement order).
/// Not done on non-Unix targets, where a directory cannot be opened with `File::open`.
#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}
