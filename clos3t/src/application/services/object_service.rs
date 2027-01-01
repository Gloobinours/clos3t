use crate::{
    application::{
        ports::{BucketStore, error::StorageError, object_store::ObjectStore},
        validation::validate_bucket_name,
    },
    storage::metadata::{CURRENT_METADATA_VERSION, ObjectMetadata},
};
use chrono::Utc;
use core::result::Result::{self, Err};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;

pub struct ObjectService {
    bucket_store: Arc<dyn BucketStore>,
    object_store: Arc<dyn ObjectStore>,
}

impl ObjectService {
    pub fn new(bucket_store: Arc<dyn BucketStore>, object_store: Arc<dyn ObjectStore>) -> Self {
        Self {
            bucket_store,
            object_store,
        }
    }

    pub fn put_object(
        &self,
        bucket: &str,
        key: &str,
        data: &[u8],
        content_type: Option<String>,
        user_metadata: HashMap<String, String>,
    ) -> Result<ObjectMetadata, StorageError> {
        let exists = self.bucket_store.bucket_exists(bucket)?;

        if !exists {
            return Err(StorageError::NotFound);
        }

        if !validate_bucket_name(bucket) {
            return Err(StorageError::InvalidData("Invalid bucket name".to_string()));
        }

        if key.is_empty() {
            return Err(StorageError::InvalidData(
                "Object key cannot be empty".to_string(),
            ));
        }

        if !self.bucket_store.bucket_exists(bucket)? {
            return Err(StorageError::NotFound);
        }

        let mut hasher = Sha256::new();
        hasher.update(data);

        let digest = hasher.finalize();

        let etag = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();

        let metadata = ObjectMetadata {
            format_version: CURRENT_METADATA_VERSION,
            bucket: bucket.to_string(),
            key: key.to_string(),
            version_id: Uuid::new_v4(),
            size: data.len() as u64,
            etag,
            content_type,
            last_modified: Utc::now(),
            user_metadata,
        };

        self.object_store.put(&metadata, data)?;

        Ok(metadata)
    }

    pub fn get_object(
        &self,
        bucket: &str,
        key: &str,
    ) -> Result<(ObjectMetadata, Vec<u8>), StorageError> {
        if !self.bucket_store.bucket_exists(bucket)? {
            return Err(StorageError::NotFound);
        }

        self.object_store.get(bucket, key)
    }

    pub fn delete_object(&self, bucket: &str, key: &str) -> Result<(), StorageError> {
        if !self.bucket_store.bucket_exists(bucket)? {
            return Err(StorageError::NotFound);
        }

        self.object_store.delete(bucket, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::filesystem::FilesystemStorage;

    fn create_service() -> (ObjectService, tempfile::TempDir) {
        let temp_dir = tempfile::tempdir().unwrap();

        let storage = Arc::new(FilesystemStorage::new(temp_dir.path()).unwrap());

        let bucket_store: Arc<dyn BucketStore> = storage.clone();
        let object_store: Arc<dyn ObjectStore> = storage;

        let service = ObjectService::new(bucket_store, object_store);

        (service, temp_dir)
    }

    #[test]
    fn puts_and_gets_object() {
        let (service, _temp_dir) = create_service();

        service.bucket_store.create_bucket("photos").unwrap();

        let data = b"hello world";

        let metadata = service
            .put_object(
                "photos",
                "beach.jpg",
                data,
                Some("image/jpeg".to_string()),
                HashMap::new(),
            )
            .unwrap();

        let (retrieved_metadata, retrieved_data) =
            service.get_object("photos", "beach.jpg").unwrap();

        assert_eq!(retrieved_data, data);
        assert_eq!(retrieved_metadata.version_id, metadata.version_id);
        assert_eq!(retrieved_metadata.etag, metadata.etag);
    }

    #[test]
    fn cannot_put_object_in_missing_bucket() {
        let (service, _temp_dir) = create_service();

        let result =
            service.put_object("photos", "beach.jpg", b"hello world", None, HashMap::new());

        assert!(matches!(result, Err(StorageError::NotFound)));
    }

    #[test]
    fn rejects_empty_object_key() {
        let (service, _temp_dir) = create_service();

        service.bucket_store.create_bucket("photos").unwrap();

        let result = service.put_object("photos", "", b"hello world", None, HashMap::new());

        assert!(matches!(result, Err(StorageError::InvalidData(_))));
    }

    #[test]
    fn deletes_object() {
        let (service, _temp_dir) = create_service();

        service.bucket_store.create_bucket("photos").unwrap();

        service
            .put_object("photos", "beach.jpg", b"hello world", None, HashMap::new())
            .unwrap();

        service.delete_object("photos", "beach.jpg").unwrap();

        assert!(matches!(
            service.get_object("photos", "beach.jpg"),
            Err(StorageError::NotFound)
        ));
    }
}
