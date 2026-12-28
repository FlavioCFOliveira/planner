//! `PhotoStore` against a real, temporary photo directory (LA16; FR-IDN-006; testing.md Layer
//! tests; layered-architecture.md Data validation, row "Photo files").
//!
//! Absence is `Ok(None)` / `Ok(false)` as the `IPhotoStore` trait states (decision on #152);
//! key validation is by type (`PhotoKey`, `PhotoFileName`), so names that are not a key are
//! exercised through the listing, which skips them and leaves them on disk.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use planner_data::error::DataError;
use planner_data::photo_store::{IPhotoStore, PhotoFile, PhotoFileName};
use planner_data_fs::photo_store::PhotoStore;
use planner_domain::time::UtcDateTime;
use planner_domain::values::PhotoKey;
use time::OffsetDateTime;

/// Key whose file name is [`KEY_HEX`].
const KEY: PhotoKey = PhotoKey::new([
    0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10,
]);
const KEY_HEX: &str = "0123456789abcdeffedcba9876543210";
/// A second key, `ffff…ff`.
const OTHER_KEY: PhotoKey = PhotoKey::new([0xff; 16]);
const OTHER_HEX: &str = "ffffffffffffffffffffffffffffffff";

/// A fresh, empty directory under the system temporary directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("system clock after the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "planner-data-fs-test-{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        // `create_dir` (not `create_dir_all`) fails if the path exists: the directory is ours.
        fs::create_dir(&path).expect("create temporary photo directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// Names of every entry in the directory, sorted.
    fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .expect("read temporary directory")
            .map(|entry| {
                entry
                    .expect("directory entry")
                    .file_name()
                    .into_string()
                    .expect("UTF-8 file name")
            })
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Best effort: a leftover directory in the system temp dir is harmless.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn store(dir: &TempDir) -> PhotoStore {
    PhotoStore::new(dir.path())
}

/// Sets the modification time of `path` to `at`.
fn set_mtime(path: &Path, at: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .expect("open file to set its modification time")
        .set_modified(at)
        .expect("set modification time");
}

/// `at` as the store reports it: UTC, truncated to whole seconds.
fn utc(at: SystemTime) -> UtcDateTime {
    let at = OffsetDateTime::from(at);
    UtcDateTime::from_whole_seconds(time::PrimitiveDateTime::new(
        at.date(),
        at.time().truncate_to_second(),
    ))
    .expect("whole seconds")
}

/// The listing sorted by file name, for order-independent comparison (no order is promised).
async fn sorted_list(store: &PhotoStore) -> Vec<PhotoFile> {
    let mut files = store.list().await.expect("list");
    files.sort_by_key(|f| match f.name {
        PhotoFileName::Photo(key) => (*key.as_bytes(), false),
        PhotoFileName::Temporary(key) => (*key.as_bytes(), true),
    });
    files
}

// --- write and read ---------------------------------------------------------------------------

#[tokio::test]
async fn write_stores_content_under_the_lowercase_hex_key_and_leaves_no_temporary_file() {
    let dir = TempDir::new();
    let store = store(&dir);

    store.write(&KEY, b"photo bytes").await.expect("write");

    assert_eq!(dir.entries(), vec![KEY_HEX.to_owned()]);
    assert_eq!(
        fs::read(dir.path().join(KEY_HEX)).expect("read file"),
        b"photo bytes"
    );
    assert_eq!(
        store.read(&KEY).await.expect("read"),
        Some(b"photo bytes".to_vec())
    );
}

#[tokio::test]
async fn write_replaces_existing_content_and_overwrites_a_stale_temporary_file() {
    let dir = TempDir::new();
    let store = store(&dir);
    store
        .write(&KEY, b"old content, longer")
        .await
        .expect("write old");
    // A crash leftover from an earlier write of the same key.
    fs::write(
        dir.path().join(format!("{KEY_HEX}.tmp")),
        b"stale partial data",
    )
    .expect("create stale temporary file");

    store.write(&KEY, b"new").await.expect("write new");

    assert_eq!(dir.entries(), vec![KEY_HEX.to_owned()]);
    assert_eq!(store.read(&KEY).await.expect("read"), Some(b"new".to_vec()));
}

/// The key file is replaced by a rename, not rewritten in place: a handle opened on the old file
/// still reads the old content in full after the write.
#[cfg(unix)]
#[tokio::test]
async fn write_replaces_the_key_file_by_rename_not_in_place() {
    use std::io::Read;

    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"old content").await.expect("write old");
    let mut old = File::open(dir.path().join(KEY_HEX)).expect("open old file");

    store.write(&KEY, b"new content!").await.expect("write new");

    let mut seen = Vec::new();
    old.read_to_end(&mut seen).expect("read old handle");
    assert_eq!(seen, b"old content");
    assert_eq!(
        store.read(&KEY).await.expect("read"),
        Some(b"new content!".to_vec())
    );
}

/// No partial file is ever visible under the key name: a concurrent reader of `<key>` sees
/// either no file or one complete version, never a prefix or a mix.
#[tokio::test]
async fn concurrent_reader_never_sees_a_partial_file_under_the_key_name() {
    const ROUNDS: usize = 40;
    let dir = TempDir::new();
    let store = store(&dir);
    let a = vec![0xaa_u8; 1 << 20];
    let b = vec![0xbb_u8; 2 << 20];

    let done = Arc::new(AtomicBool::new(false));
    let reader = {
        let (path, done, a, b) = (
            dir.path().join(KEY_HEX),
            Arc::clone(&done),
            a.clone(),
            b.clone(),
        );
        std::thread::spawn(move || {
            let mut observed = 0_usize;
            // Relaxed: the flag only stops the loop; no data is published through it.
            while !done.load(Ordering::Relaxed) {
                match fs::read(&path) {
                    Ok(content) => {
                        assert!(
                            content == a || content == b,
                            "partial or mixed content of {} bytes",
                            content.len()
                        );
                        observed += 1;
                    }
                    Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::NotFound),
                }
            }
            observed
        })
    };

    for round in 0..ROUNDS {
        let content = if round % 2 == 0 { &a } else { &b };
        store.write(&KEY, content).await.expect("write");
    }
    done.store(true, Ordering::Relaxed);
    let observed = reader.join().expect("reader thread panicked");

    assert!(observed > 0, "the reader never saw the file");
    assert_eq!(dir.entries(), vec![KEY_HEX.to_owned()]);
}

#[tokio::test]
async fn read_of_an_absent_key_is_none() {
    let dir = TempDir::new();
    let store = store(&dir);
    store
        .write(&OTHER_KEY, b"x")
        .await
        .expect("write other key");

    assert_eq!(store.read(&KEY).await.expect("read"), None);
}

// --- key and content validation ---------------------------------------------------------------

#[tokio::test]
async fn empty_content_is_refused_with_invalid_input_before_any_file_is_created() {
    let dir = TempDir::new();
    let store = store(&dir);

    let error = store.write(&KEY, b"").await.expect_err("empty content");

    assert!(
        matches!(
            error,
            DataError::InvalidInput {
                table: "photo files",
                column: "content",
                rule: "content not empty",
            }
        ),
        "unexpected error {error:?}"
    );
    assert_eq!(dir.entries(), Vec::<String>::new());
}

/// A key file name is exactly 32 lowercase hex characters: upper case, 31 and 33 characters are
/// not keys, so the listing skips them and they stay on disk untouched.
#[tokio::test]
async fn names_that_are_not_32_lowercase_hex_are_not_keys() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"photo").await.expect("write");
    let not_keys = [
        KEY_HEX.to_uppercase(),
        "0123456789ABCDEFfedcba9876543210".to_owned(),
        KEY_HEX[..31].to_owned(),
        format!("{KEY_HEX}0"),
        format!("{}.tmp", KEY_HEX.to_uppercase()),
        format!("{}.tmp", &KEY_HEX[..31]),
        format!("{KEY_HEX}0.tmp"),
        "0123456789abcdeffedcba987654321g".to_owned(),
    ];
    for name in &not_keys {
        fs::write(dir.path().join(name), b"foreign").expect("create foreign file");
    }

    let files = store.list().await.expect("list");

    assert_eq!(files.len(), 1, "listed {files:?}");
    assert_eq!(files[0].name, PhotoFileName::Photo(KEY));
    for name in &not_keys {
        assert_eq!(
            fs::read(dir.path().join(name)).expect("foreign file still on disk"),
            b"foreign"
        );
    }
}

// --- the `<key>.tmp` temporary file ------------------------------------------------------------

/// Write and read address only `<key>`: a lone `<key>.tmp` is not readable or touchable as the
/// key's photo, and a write leaves no `.tmp` name behind.
#[tokio::test]
async fn temporary_file_is_not_served_by_read_or_touch() {
    let dir = TempDir::new();
    let store = store(&dir);
    let tmp = dir.path().join(format!("{KEY_HEX}.tmp"));
    fs::write(&tmp, b"leftover").expect("create temporary file");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    set_mtime(&tmp, old);

    assert_eq!(store.read(&KEY).await.expect("read"), None);
    assert!(
        !store
            .touch(&KEY, utc(SystemTime::now()))
            .await
            .expect("touch")
    );
    assert_eq!(
        fs::metadata(&tmp)
            .and_then(|m| m.modified())
            .expect("mtime"),
        old
    );
}

#[tokio::test]
async fn temporary_file_is_listed_and_deletable() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"photo").await.expect("write");
    let tmp = dir.path().join(format!("{KEY_HEX}.tmp"));
    fs::write(&tmp, b"leftover").expect("create temporary file");

    let names: Vec<_> = sorted_list(&store)
        .await
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(
        names,
        vec![PhotoFileName::Photo(KEY), PhotoFileName::Temporary(KEY)]
    );

    assert!(
        store
            .delete(&PhotoFileName::Temporary(KEY))
            .await
            .expect("delete temporary")
    );
    assert_eq!(dir.entries(), vec![KEY_HEX.to_owned()]);
    assert_eq!(
        store.read(&KEY).await.expect("read"),
        Some(b"photo".to_vec())
    );
}

// --- listing ----------------------------------------------------------------------------------

#[tokio::test]
async fn list_reports_names_and_modification_times_truncated_to_whole_seconds() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"one").await.expect("write key");
    store.write(&OTHER_KEY, b"two").await.expect("write other");
    let tmp = dir.path().join(format!("{OTHER_HEX}.tmp"));
    fs::write(&tmp, b"leftover").expect("create temporary file");

    let key_at = SystemTime::UNIX_EPOCH + Duration::new(1_000_000, 750_000_000);
    let other_at = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000);
    let tmp_at = SystemTime::UNIX_EPOCH + Duration::new(3_000_001, 1);
    set_mtime(&dir.path().join(KEY_HEX), key_at);
    set_mtime(&dir.path().join(OTHER_HEX), other_at);
    set_mtime(&tmp, tmp_at);

    assert_eq!(
        sorted_list(&store).await,
        vec![
            PhotoFile {
                name: PhotoFileName::Photo(KEY),
                modified: utc(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)),
            },
            PhotoFile {
                name: PhotoFileName::Photo(OTHER_KEY),
                modified: utc(other_at),
            },
            PhotoFile {
                name: PhotoFileName::Temporary(OTHER_KEY),
                modified: utc(SystemTime::UNIX_EPOCH + Duration::from_secs(3_000_001)),
            },
        ]
    );
}

#[tokio::test]
async fn list_of_an_empty_directory_is_empty() {
    let dir = TempDir::new();

    assert_eq!(store(&dir).list().await.expect("list"), Vec::new());
}

/// Any other file name is absent from the listing and left on disk; a directory named as a key
/// is not a photo file either.
#[tokio::test]
async fn list_skips_foreign_names_and_non_files_and_leaves_them_on_disk() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"photo").await.expect("write");
    let foreign = [
        "readme".to_owned(),
        ".hidden".to_owned(),
        format!("{KEY_HEX}.tmp.tmp"),
        format!("{KEY_HEX}.webp"),
        format!("{KEY_HEX}.TMP"),
        format!("x{KEY_HEX}"),
    ];
    for name in &foreign {
        fs::write(dir.path().join(name), b"foreign").expect("create foreign file");
    }
    fs::create_dir(dir.path().join(OTHER_HEX)).expect("create directory named as a key");

    let names: Vec<_> = store
        .list()
        .await
        .expect("list")
        .into_iter()
        .map(|f| f.name)
        .collect();

    assert_eq!(names, vec![PhotoFileName::Photo(KEY)]);
    for name in &foreign {
        assert_eq!(
            fs::read(dir.path().join(name)).expect("foreign file still on disk"),
            b"foreign"
        );
    }
    assert!(dir.path().join(OTHER_HEX).is_dir());
}

#[tokio::test]
async fn list_of_a_missing_directory_is_an_error() {
    let dir = TempDir::new();
    let store = PhotoStore::new(dir.path().join("missing"));

    let error = store.list().await.expect_err("missing directory");

    assert!(
        matches!(error, DataError::Other(_)),
        "unexpected error {error:?}"
    );
}

// --- touch ------------------------------------------------------------------------------------

#[tokio::test]
async fn touch_sets_the_modification_time_it_is_given() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"photo").await.expect("write");
    set_mtime(
        &dir.path().join(KEY_HEX),
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000),
    );
    // Neither the time of the file nor that of the host: the caller's instant.
    let at = utc(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000));

    assert!(store.touch(&KEY, at).await.expect("touch"));

    let files = store.list().await.expect("list");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].modified, at);
    assert_eq!(
        store.read(&KEY).await.expect("read"),
        Some(b"photo".to_vec())
    );
}

#[tokio::test]
async fn touch_of_an_absent_key_is_false_and_creates_nothing() {
    let dir = TempDir::new();

    assert!(
        !store(&dir)
            .touch(&KEY, utc(SystemTime::now()))
            .await
            .expect("touch")
    );
    assert_eq!(dir.entries(), Vec::<String>::new());
}

// --- delete -----------------------------------------------------------------------------------

#[tokio::test]
async fn delete_removes_only_the_named_file() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"one").await.expect("write key");
    store.write(&OTHER_KEY, b"two").await.expect("write other");
    fs::write(dir.path().join(format!("{KEY_HEX}.tmp")), b"leftover").expect("create tmp");

    assert!(
        store
            .delete(&PhotoFileName::Photo(KEY))
            .await
            .expect("delete")
    );

    assert_eq!(store.read(&KEY).await.expect("read"), None);
    assert_eq!(
        dir.entries(),
        vec![format!("{KEY_HEX}.tmp"), OTHER_HEX.to_owned()]
    );
}

#[tokio::test]
async fn delete_of_an_absent_file_is_false() {
    let dir = TempDir::new();
    let store = store(&dir);
    store.write(&KEY, b"photo").await.expect("write");

    assert!(
        !store
            .delete(&PhotoFileName::Photo(OTHER_KEY))
            .await
            .expect("delete photo")
    );
    assert!(
        !store
            .delete(&PhotoFileName::Temporary(KEY))
            .await
            .expect("delete temporary")
    );
    assert_eq!(dir.entries(), vec![KEY_HEX.to_owned()]);
}
