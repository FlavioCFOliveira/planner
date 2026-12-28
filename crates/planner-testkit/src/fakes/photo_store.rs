//! Fake of `IPhotoStore`: the photo directory in memory.

use crate::clock::now;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use planner_data::error::DataError;
use planner_data::photo_store::{IPhotoStore, PhotoFile, PhotoFileName};
use planner_domain::time::UtcDateTime;
use planner_domain::values::PhotoKey;

use super::Faults;

/// A file name as a sortable key: 0 for `<key>`, 1 for `<key>.tmp`.
type FileKey = (u8, [u8; 16]);

fn file_key(name: &PhotoFileName) -> FileKey {
    match name {
        PhotoFileName::Photo(key) => (0, *key.as_bytes()),
        PhotoFileName::Temporary(key) => (1, *key.as_bytes()),
    }
}

fn file_name(key: FileKey) -> PhotoFileName {
    let photo = PhotoKey::new(key.1);
    if key.0 == 0 {
        PhotoFileName::Photo(photo)
    } else {
        PhotoFileName::Temporary(photo)
    }
}

/// One file: content and modification time.
#[derive(Debug, Clone)]
struct File {
    content: Vec<u8>,
    modified: UtcDateTime,
}

/// The fake [`IPhotoStore`]: files `<key>` and `<key>.tmp` in memory, with their modification
/// times (whole seconds, from [`UtcDateTime::now`] on `write` and `touch`). `list` returns
/// photo files before temporary files, each in ascending key bytes. Cloning gives another handle
/// to the same files. Independent of [`super::FakeData`]: photo files are not transactional.
#[derive(Debug, Clone, Default)]
pub struct FakePhotoStore {
    files: Arc<Mutex<BTreeMap<FileKey, File>>>,
    faults: Faults,
}

impl FakePhotoStore {
    /// An empty photo directory.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues `error`: the next call of this fake (any method) returns it instead of running.
    /// Several queued errors are returned by successive calls.
    pub fn fail_next(&self, error: DataError) {
        self.faults.push(error);
    }

    /// Puts the file `name` with `content` and modification time `modified`, as a test fixture
    /// (for example a leftover temporary file or an old photo for the sweep).
    pub fn insert(&self, name: &PhotoFileName, content: &[u8], modified: UtcDateTime) {
        self.lock().insert(
            file_key(name),
            File {
                content: content.to_vec(),
                modified,
            },
        );
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<FileKey, File>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl IPhotoStore for FakePhotoStore {
    async fn write(&self, key: &PhotoKey, content: &[u8]) -> Result<(), DataError> {
        self.faults.check()?;
        if content.is_empty() {
            // The names of planner-data-fs (LA19).
            return Err(DataError::InvalidInput {
                table: "photo files",
                column: "content",
                rule: "content not empty",
            });
        }
        self.insert(&PhotoFileName::Photo(*key), content, now());
        Ok(())
    }

    async fn read(&self, key: &PhotoKey) -> Result<Option<Vec<u8>>, DataError> {
        self.faults.check()?;
        Ok(self
            .lock()
            .get(&file_key(&PhotoFileName::Photo(*key)))
            .map(|f| f.content.clone()))
    }

    async fn touch(&self, key: &PhotoKey, at: UtcDateTime) -> Result<bool, DataError> {
        self.faults.check()?;
        match self.lock().get_mut(&file_key(&PhotoFileName::Photo(*key))) {
            Some(file) => {
                file.modified = at;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn list(&self) -> Result<Vec<PhotoFile>, DataError> {
        self.faults.check()?;
        Ok(self
            .lock()
            .iter()
            .map(|(key, file)| PhotoFile {
                name: file_name(*key),
                modified: file.modified,
            })
            .collect())
    }

    async fn delete(&self, name: &PhotoFileName) -> Result<bool, DataError> {
        self.faults.check()?;
        Ok(self.lock().remove(&file_key(name)).is_some())
    }
}
