//! `IPhotoStore`: persistence of user photo files (LA11).

use planner_domain::time::UtcDateTime;
use planner_domain::values::PhotoKey;

use crate::error::DataError;

/// The name of a file in the photo directory that the store handles: `<key>` or `<key>.tmp`,
/// where `<key>` is the 32 lowercase hex characters of a [`PhotoKey`]. Any other file name is
/// skipped by [`IPhotoStore::list`] and never touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhotoFileName {
    /// `<key>`: a photo file.
    Photo(PhotoKey),
    /// `<key>.tmp`: the temporary file of an atomic write.
    Temporary(PhotoKey),
}

/// One file of [`IPhotoStore::list`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhotoFile {
    /// The file name.
    pub name: PhotoFileName,
    /// The modification time, truncated to whole seconds.
    pub modified: UtcDateTime,
}

/// The photo files in the photo directory (architecture.md User photo storage). Implemented by
/// the file-system crate of the data layer, `planner-data-fs`.
///
/// No call is made while a transaction holds locks (L6).
pub trait IPhotoStore: Send + Sync {
    /// Writes `content` atomically under `key`: the temporary file `<key>.tmp` in the photo
    /// directory, flushed to disk, then renamed to `<key>`. Refuses empty content (LA19).
    fn write(
        &self,
        key: &PhotoKey,
        content: &[u8],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// The content of the file `<key>`; `None` when the file is absent.
    fn read(
        &self,
        key: &PhotoKey,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, DataError>> + Send;

    /// Sets the modification time of the file `<key>` to `at`. Returns false when the file is
    /// absent.
    fn touch(
        &self,
        key: &PhotoKey,
        at: UtcDateTime,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// Every file named `<key>` or `<key>.tmp`, with its modification time. Other file names are
    /// skipped.
    fn list(&self) -> impl Future<Output = Result<Vec<PhotoFile>, DataError>> + Send;

    /// Deletes the file `name`. Returns false when the file is absent.
    fn delete(&self, name: &PhotoFileName) -> impl Future<Output = Result<bool, DataError>> + Send;
}
