use crate::storage::layout::ObjectLayout;
use crate::storage::metadata::ObjectMetadata;
use std::fs;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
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
}

impl FilesystemStorage {
    pub fn new(data_dir: impl Into<PathBuf>) -> io::Result<Self> {
        let data_dir = data_dir.into();

        fs::create_dir_all(data_dir.join("objects"))?;
        fs::create_dir_all(data_dir.join("metadata"))?;
        fs::create_dir_all(data_dir.join("tmp"))?;

        let layout = ObjectLayout::new(&data_dir);

        Ok(Self { layout })
    }

    /// Stores an object's data and metadata.
    pub fn put_object(&self, metadata: &ObjectMetadata, data: &[u8]) -> io::Result<()> {
        if metadata.size != data.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Object size does not match metadata size",
            ));
        }

        let paths = self.layout.paths_for(&metadata.bucket, &metadata.key);

        // Convert the metadata structure into JSON bytes
        let metadata_json = serde_json::to_vec_pretty(metadata).map_err(io::Error::other)?;

        write_atomic(&paths.data, data)?;
        write_atomic(&paths.metadata, &metadata_json)?;

        Ok(())
    }

    /// Retrieves an object's data and metadata.
    pub fn get_object(&self, bucket: &str, key: &str) -> io::Result<(ObjectMetadata, Vec<u8>)> {
        let paths = self.layout.paths_for(bucket, key);

        let metadata_json = fs::read(&paths.metadata)?;

        let metadata: ObjectMetadata =
            serde_json::from_slice(&metadata_json).map_err(io::Error::other)?;

        if metadata.bucket != bucket || metadata.key != key {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Object metadata identity does not match requested object",
            ));
        }

        let data = fs::read(&paths.data)?;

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
        let paths = self.layout.paths_for(bucket, key);

        remove_if_exists(&paths.data)?;
        remove_if_exists(&paths.metadata)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::metadata::CURRENT_METADATA_VERSION;
    use chrono::Utc;

    fn create_test_metadata() -> ObjectMetadata {
        ObjectMetadata {
            format_version: CURRENT_METADATA_VERSION,
            bucket: "photos".to_string(),
            key: "beach.jpg".to_string(),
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

        assert_eq!(restored_metadata, metadata);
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
}
