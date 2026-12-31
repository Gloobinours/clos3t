use crate::application::ports::BucketStore;
use crate::application::ports::error::StorageError;
use crate::application::ports::object_store::ObjectStore;
use crate::application::validation::validate_bucket_name;
use crate::storage::layout::ObjectLayout;
use crate::storage::metadata::ObjectMetadata;
use ::uuid::Uuid;
use std::fs;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes a file using a temporary file and rename.
fn write_atomic(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    // extract the parent directory
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "File path has no parent directory",
        )
    })?;

    fs::create_dir_all(parent)?;

    // get the file name
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "File path has no filename"))?
        .to_string_lossy();
    let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);

    let temp_path = parent.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        counter
    ));

    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;

        file.write_all(data)?;
        file.sync_all()?;

        drop(file);

        fs::rename(&temp_path, path)?;

        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    result
}

/// Removes a file if it exists.
fn remove_if_exists(path: &std::path::Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// File system object storage
pub struct FilesystemStorage {
    layout: ObjectLayout,
    // the root directory containing bucket directories
    buckets_dir: PathBuf,
    write_lock: Mutex<()>,
}

impl FilesystemStorage {
    pub fn new(data_dir: impl Into<PathBuf>) -> io::Result<Self> {
        let data_dir = data_dir.into();

        fs::create_dir_all(data_dir.join("objects"))?;
        fs::create_dir_all(data_dir.join("metadata"))?;
        fs::create_dir_all(data_dir.join("tmp"))?;

        let layout = ObjectLayout::new(&data_dir);

        let buckets_dir = data_dir.join("buckets");
        fs::create_dir_all(&buckets_dir)?;

        Ok(Self {
            layout,
            buckets_dir,
            write_lock: Mutex::new(()),
        })
    }

    /// Stores an object's data and metadata.
    pub fn put_object(&self, metadata: &ObjectMetadata, data: &[u8]) -> io::Result<()> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| io::Error::other("Storage write lock is poisoned"))?;

        if metadata.size != data.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Object size does not match metadata size",
            ));
        }

        // Generate a new uuid for that specific upload
        let version_id = Uuid::new_v4();

        let mut new_metadata = metadata.clone();
        new_metadata.version_id = version_id;

        let paths = self.layout.paths_for(&metadata.bucket, &metadata.key);

        // Calculate the physical path for this generation
        let data_paths = self.layout.version_path(&paths, &version_id.to_string());

        // Convert the metadata structure into JSON bytes
        let metadata_json = serde_json::to_vec_pretty(&new_metadata).map_err(io::Error::other)?;

        // Publish the data before publishing the metadata
        write_atomic(&data_paths, data)?;
        write_atomic(&paths.metadata, &metadata_json)?;

        Ok(())
    }

    /// Retrieves an object's data and metadata.
    pub fn get_object(&self, bucket: &str, key: &str) -> io::Result<(ObjectMetadata, Vec<u8>)> {
        let paths = self.layout.paths_for(bucket, key);

        // First read the currently active metadata
        let metadata_json = fs::read(&paths.metadata)?;

        let metadata: ObjectMetadata =
            serde_json::from_slice(&metadata_json).map_err(io::Error::other)?;

        // Make sure that the metadata is the correct one
        if metadata.bucket != bucket || metadata.key != key {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Object metadata identity does not match requested object",
            ));
        }

        // Find the data file referenced by the metadata
        let data_path = self
            .layout
            .version_path(&paths, &metadata.version_id.to_string());

        let data = fs::read(&data_path)?;

        // Verify the size
        if metadata.size != data.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Stored object size does not match metadata",
            ));
        }

        Ok((metadata, data))
    }

    /// Deletes and object and its metadata.
    pub fn delete_object(&self, bucket: &str, key: &str) -> io::Result<()> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| io::Error::other("Storage write lock is poisoned"))?;

        let paths = self.layout.paths_for(bucket, key);

        // When a reader has already loaded the metadata and is about to open its generation file.
        // If we delete that file right away, we could interfere with the reader.
        // By removing the metadata first and keeping old generations,
        // we avoid that particular race.

        // TODO: introduce safe garbage collection.

        // Removing the metadata makes the object logically absent
        remove_if_exists(&paths.metadata)?;

        Ok(())
    }
}

impl ObjectStore for FilesystemStorage {
    /// Invalid input becomes InvalidData; other errors become Backend
    fn put(&self, metadata: &ObjectMetadata, data: &[u8]) -> Result<(), StorageError> {
        self.put_object(metadata, data)
            .map_err(|error| match error.kind() {
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => {
                    StorageError::InvalidData(error.to_string())
                }

                _ => StorageError::Backend(Box::new(error)),
            })
    }

    /// Missing object becomes NotFound; corrupt data becomes InvalidData
    fn get(&self, bucket: &str, key: &str) -> Result<(ObjectMetadata, Vec<u8>), StorageError> {
        self.get_object(bucket, key)
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => StorageError::NotFound,
                io::ErrorKind::InvalidData => StorageError::InvalidData(error.to_string()),

                _ => StorageError::Backend(Box::new(error)),
            })
    }

    fn delete(&self, bucket: &str, key: &str) -> Result<(), StorageError> {
        self.delete_object(bucket, key)
            .map_err(|error| StorageError::Backend(Box::new(error)))
    }
}

impl BucketStore for FilesystemStorage {
    fn create_bucket(&self, bucket: &str) -> Result<(), StorageError> {
        if !validate_bucket_name(bucket) {
            return Err(StorageError::InvalidData("Invalid bucket name".to_string()));
        }

        let _guard = self.write_lock.lock().map_err(|_| {
            StorageError::Backend(Box::new(io::Error::other("Storage write lock is poisoned")))
        })?;

        let bucket_path = self.buckets_dir.join(bucket);

        fs::create_dir(&bucket_path).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                StorageError::AlreadyExists
            } else {
                StorageError::Backend(Box::new(error))
            }
        })?;

        Ok(())
    }

    fn bucket_exists(&self, bucket: &str) -> Result<bool, StorageError> {
        if !validate_bucket_name(bucket) {
            return Err(StorageError::InvalidData("Invalid bucket name".to_string()));
        }

        Ok(self.buckets_dir.join(bucket).is_dir())
    }

    fn delete_bucket(&self, bucket: &str) -> Result<(), StorageError> {
        if !validate_bucket_name(bucket) {
            return Err(StorageError::InvalidData("Invalid bucket name".to_string()));
        }

        let _guard = self.write_lock.lock().map_err(|_| {
            StorageError::Backend(Box::new(io::Error::other("Storage write lock is poisoned")))
        })?;

        let bucket_path = self.buckets_dir.join(bucket);

        if !bucket_path.is_dir() {
            return Err(StorageError::NotFound);
        }

        // This checks metadata records instead of the bucket directory.
        for prefix_entry in fs::read_dir(self.layout.metadata_root())
            .map_err(|error| StorageError::Backend(Box::new(error)))?
        {
            let prefix_entry =
                prefix_entry.map_err(|error| StorageError::Backend(Box::new(error)))?;

            if !prefix_entry.path().is_dir() {
                continue;
            }

            for metadata_entry in fs::read_dir(prefix_entry.path())
                .map_err(|error| StorageError::Backend(Box::new(error)))?
            {
                let metadata_entry =
                    metadata_entry.map_err(|error| StorageError::Backend(Box::new(error)))?;

                if metadata_entry
                    .path()
                    .extension()
                    .is_none_or(|ext| ext != "json")
                {
                    continue;
                }

                let contents = fs::read(metadata_entry.path())
                    .map_err(|error| StorageError::Backend(Box::new(error)))?;

                let metadata: ObjectMetadata =
                    serde_json::from_slice(&contents).map_err(|error| {
                        StorageError::InvalidData(format!(
                            "Could not read stored object metadata: {error}"
                        ))
                    })?;

                if metadata.bucket == bucket {
                    return Err(StorageError::NotEmpty);
                }
            }
        }

        fs::remove_dir(&bucket_path).map_err(|error| StorageError::Backend(Box::new(error)))?;

        Ok(())
    }

    fn list_buckets(&self) -> Result<Vec<String>, StorageError> {
        let mut buckets = Vec::new();

        for entry in fs::read_dir(&self.buckets_dir)
            .map_err(|error| StorageError::Backend(Box::new(error)))?
        {
            let entry = entry.map_err(|error| StorageError::Backend(Box::new(error)))?;

            if entry
                .file_type()
                .map_err(|error| StorageError::Backend(Box::new(error)))?
                .is_dir()
                && let Some(name) = entry.file_name().to_str()
            {
                buckets.push(name.to_string());
            }
        }

        buckets.sort();

        Ok(buckets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::metadata::CURRENT_METADATA_VERSION;
    use chrono::Utc;
    use std::sync::{Arc, Barrier};
    use std::thread;

    const TEST_VERSION_ID: uuid::Uuid = uuid::uuid!("56193f33-5986-4a90-a2fb-e6429de066fe");

    fn create_test_metadata() -> ObjectMetadata {
        ObjectMetadata {
            format_version: CURRENT_METADATA_VERSION,
            bucket: "photos".to_string(),
            key: "beach.jpg".to_string(),
            version_id: TEST_VERSION_ID,
            size: 11,
            etag: "test-etag".to_string(),
            content_type: Some("image/jpeg".to_string()),
            last_modified: Utc::now(),
            user_metadata: Default::default(),
        }
    }

    #[test]
    fn stores_and_retrieves_object() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let data = b"hello world";
        let metadata = create_test_metadata();

        storage.put_object(&metadata, data).unwrap();

        let (restored_metadata, restored_data) = storage.get_object("photos", "beach.jpg").unwrap();

        // Check the original object info.
        assert_eq!(restored_metadata.bucket, metadata.bucket);
        assert_eq!(restored_metadata.key, metadata.key);
        assert_eq!(restored_metadata.size, metadata.size);
        assert_eq!(restored_metadata.etag, metadata.etag);
        assert_eq!(restored_metadata.content_type, metadata.content_type);
        assert_eq!(restored_metadata.user_metadata, metadata.user_metadata);

        // Check that a new version ID was generated.
        assert_ne!(restored_metadata.version_id, metadata.version_id);

        assert_eq!(restored_data, data);
    }

    #[test]
    fn rejects_incorrect_object_size() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let metadata = create_test_metadata();
        let data = b"wrong size";

        let result = storage.put_object(&metadata, data);

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn deleting_object_removes_data_and_metadata() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let metadata = create_test_metadata();

        storage.put_object(&metadata, b"hello world").unwrap();

        storage.delete_object("photos", "beach.jpg").unwrap();

        let result = storage.get_object("photos", "beach.jpg");

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn deleting_nonexistent_object_succeeds() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        assert!(
            storage
                .delete_object("photos", "does-not-exist.jpg")
                .is_ok()
        );
    }

    #[test]
    fn concurrent_writes_preserve_a_consistent_object() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(FilesystemStorage::new(temp_dir.path()).unwrap());

        let barrier = Arc::new(Barrier::new(3));

        let data_a = b"payload from writer A".to_vec();
        let mut metadata_a = create_test_metadata();
        metadata_a.size = data_a.len() as u64;
        metadata_a.etag = "writer-a".to_string();

        let data_b = b"payload from writer B".to_vec();
        let mut metadata_b = create_test_metadata();
        metadata_b.size = data_b.len() as u64;
        metadata_b.etag = "writer-b".to_string();

        let storage_a = Arc::clone(&storage);
        let barrier_a = Arc::clone(&barrier);
        let thread_data_a = data_a.clone();

        let writer_a = thread::spawn(move || {
            barrier_a.wait();
            storage_a.put_object(&metadata_a, &thread_data_a).unwrap();
        });

        let storage_b = Arc::clone(&storage);
        let barrier_b = Arc::clone(&barrier);
        let thread_data_b = data_b.clone();

        let writer_b = thread::spawn(move || {
            barrier_b.wait();
            storage_b.put_object(&metadata_b, &thread_data_b).unwrap();
        });

        // Release both writers at approximately the same time.
        barrier.wait();

        writer_a.join().unwrap();
        writer_b.join().unwrap();

        let (restored_metadata, restored_data) = storage.get_object("photos", "beach.jpg").unwrap();

        // The final object must belong entirely to one writer.
        let writer_a_won = restored_metadata.etag == "writer-a" && restored_data == data_a;

        let writer_b_won = restored_metadata.etag == "writer-b" && restored_data == data_b;

        assert!(
            writer_a_won || writer_b_won,
            "Final object contains inconsistent metadata or data"
        );
    }

    #[test]
    fn concurrent_write_and_delete_leave_a_valid_object_state() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(FilesystemStorage::new(temp_dir.path()).unwrap());

        // Create an initial object.
        let initial_data = b"initial object";
        let mut initial_metadata = create_test_metadata();
        initial_metadata.size = initial_data.len() as u64;

        storage.put_object(&initial_metadata, initial_data).unwrap();

        let barrier = Arc::new(Barrier::new(3));

        let new_data = b"new object from writer".to_vec();
        let mut new_metadata = create_test_metadata();
        new_metadata.size = new_data.len() as u64;
        new_metadata.etag = "new-version".to_string();

        let storage_writer = Arc::clone(&storage);
        let barrier_writer = Arc::clone(&barrier);
        let thread_new_data = new_data.clone();

        let writer = thread::spawn(move || {
            barrier_writer.wait();

            storage_writer
                .put_object(&new_metadata, &thread_new_data)
                .unwrap();
        });

        let storage_deleter = Arc::clone(&storage);
        let barrier_deleter = Arc::clone(&barrier);

        let deleter = thread::spawn(move || {
            barrier_deleter.wait();

            storage_deleter
                .delete_object("photos", "beach.jpg")
                .unwrap();
        });

        barrier.wait();

        writer.join().unwrap();
        deleter.join().unwrap();

        // Either the write or the delete must have happened last.
        match storage.get_object("photos", "beach.jpg") {
            Ok((metadata, data)) => {
                assert_eq!(metadata.etag, "new-version");
                assert_eq!(data, new_data);
            }
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::NotFound);
            }
        }
    }

    #[test]
    fn concurrent_reads_remain_consistent_during_overwrites() {
        const READER_COUNT: usize = 4;
        const WRITE_COUNT: usize = 50;
        const READ_COUNT: usize = 100;

        let temp_dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(FilesystemStorage::new(temp_dir.path()).unwrap());

        // Create the initial object.
        let initial_data = b"payload-0".to_vec();
        let mut initial_metadata = create_test_metadata();
        initial_metadata.size = initial_data.len() as u64;
        initial_metadata.etag = "version-0".to_string();

        storage
            .put_object(&initial_metadata, &initial_data)
            .unwrap();

        // Four readers, one writer, and the main thread.
        let barrier = Arc::new(Barrier::new(READER_COUNT + 2));

        let mut readers = Vec::new();

        for _ in 0..READER_COUNT {
            let storage_reader = Arc::clone(&storage);
            let barrier_reader = Arc::clone(&barrier);

            let reader = thread::spawn(move || {
                barrier_reader.wait();

                for _ in 0..READ_COUNT {
                    let (metadata, data) =
                        storage_reader.get_object("photos", "beach.jpg").unwrap();

                    // Recover the version number from the ETag.
                    let version = metadata
                        .etag
                        .strip_prefix("version-")
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();

                    // Reconstruct the expected payload.
                    let expected_data = format!("payload-{version}").into_bytes();

                    assert_eq!(data, expected_data);
                    assert_eq!(metadata.size, data.len() as u64);
                }
            });

            readers.push(reader);
        }

        // Spawn the writer.
        let storage_writer = Arc::clone(&storage);
        let barrier_writer = Arc::clone(&barrier);

        let writer = thread::spawn(move || {
            barrier_writer.wait();

            for version in 1..=WRITE_COUNT {
                let data = format!("payload-{version}").into_bytes();

                let mut metadata = create_test_metadata();
                metadata.size = data.len() as u64;
                metadata.etag = format!("version-{version}");

                storage_writer.put_object(&metadata, &data).unwrap();
            }
        });

        // Start all readers and the writer.
        barrier.wait();

        writer.join().unwrap();

        for reader in readers {
            reader.join().unwrap();
        }
    }

    #[test]
    fn creates_and_checks_bucket() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();

        assert!(storage.bucket_exists("photos").unwrap());
        assert!(!storage.bucket_exists("documents").unwrap());
    }

    #[test]
    fn rejects_duplicate_bucket_creation() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();

        assert!(matches!(
            storage.create_bucket("photos"),
            Err(StorageError::AlreadyExists)
        ));
    }

    #[test]
    fn lists_buckets_in_sorted_order() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("videos").unwrap();
        storage.create_bucket("documents").unwrap();
        storage.create_bucket("photos").unwrap();

        let buckets = storage.list_buckets().unwrap();

        assert_eq!(buckets, vec!["documents", "photos", "videos"]);
    }

    #[test]
    fn deletes_empty_bucket() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();
        storage.delete_bucket("photos").unwrap();

        assert!(!storage.bucket_exists("photos").unwrap());
    }

    #[test]
    fn cannot_delete_bucket_containing_objects() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();

        let metadata = create_test_metadata();
        storage.put_object(&metadata, b"hello world").unwrap();

        let result = storage.delete_bucket("photos");

        assert!(
            matches!(result, Err(StorageError::NotEmpty)),
            "Expected NotEmpty, got: {result:?}"
        );
    }

    #[test]
    fn deleting_missing_bucket_returns_not_found() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let result = storage.delete_bucket("missing");

        assert!(matches!(result, Err(StorageError::NotFound)));
    }

    #[test]
    fn creates_and_lists_buckets() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();
        storage.create_bucket("documents").unwrap();

        assert!(storage.bucket_exists("photos").unwrap());
        assert!(storage.bucket_exists("documents").unwrap());

        assert_eq!(
            storage.list_buckets().unwrap(),
            vec!["documents".to_string(), "photos".to_string()]
        );
    }

    #[test]
    fn rejects_invalid_bucket_names() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let result = storage.create_bucket("../photos");

        assert!(matches!(result, Err(StorageError::InvalidData(_))));
    }

    #[test]
    fn refuses_to_delete_nonempty_bucket() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        storage.create_bucket("photos").unwrap();

        let metadata = create_test_metadata();
        storage.put_object(&metadata, b"hello world").unwrap();

        assert!(matches!(
            storage.delete_bucket("photos"),
            Err(StorageError::NotEmpty)
        ));
    }

    #[test]
    fn deleting_nonexistent_bucket_returns_not_found() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        assert!(matches!(
            storage.delete_bucket("photos"),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn object_store_trait_put_and_get_round_trip() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let metadata = create_test_metadata();
        let data = b"hello world";

        ObjectStore::put(&storage, &metadata, data).unwrap();

        let (retrieved_metadata, retrieved_data) =
            ObjectStore::get(&storage, "photos", "beach.jpg").unwrap();

        assert_eq!(retrieved_metadata.bucket, metadata.bucket);
        assert_eq!(retrieved_metadata.key, metadata.key);
        assert_eq!(retrieved_metadata.size, metadata.size);
        assert_eq!(retrieved_metadata.etag, metadata.etag);
        assert_eq!(retrieved_metadata.content_type, metadata.content_type);
        assert_eq!(retrieved_metadata.last_modified, metadata.last_modified);
        assert_eq!(retrieved_metadata.user_metadata, metadata.user_metadata);
        assert_ne!(retrieved_metadata.version_id, metadata.version_id);

        assert_eq!(retrieved_data, data);
    }

    #[test]
    fn object_store_trait_get_missing_object_returns_not_found() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let result = ObjectStore::get(&storage, "photos", "missing.jpg");

        assert!(matches!(result, Err(StorageError::NotFound)));
    }

    #[test]
    fn object_store_trait_delete_missing_object_succeeds() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let result = ObjectStore::delete(&storage, "photos", "missing.jpg");

        assert!(result.is_ok());
    }

    #[test]
    fn object_store_trait_put_invalid_size_returns_invalid_data() {
        let temp_dir = tempfile::tempdir().unwrap();
        let storage = FilesystemStorage::new(temp_dir.path()).unwrap();

        let mut metadata = create_test_metadata();
        metadata.size = 999;

        let result = ObjectStore::put(&storage, &metadata, b"hello world");

        assert!(matches!(result, Err(StorageError::InvalidData(_))));
    }
}
