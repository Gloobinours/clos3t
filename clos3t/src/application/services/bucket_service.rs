use core::result::Result;

use crate::application::ports::{BucketStore, error::StorageError};
use std::sync::Arc;

pub struct BucketService {
    bucket_store: Arc<dyn BucketStore>,
}

impl BucketService {
    pub fn new(bucket_store: Arc<dyn BucketStore>) -> Self {
        Self { bucket_store }
    }

    pub fn create_bucket(&self, bucket: &str) -> Result<(), StorageError> {
        self.bucket_store.create_bucket(bucket)
    }

    pub fn bucket_exists(&self, bucket: &str) -> Result<bool, StorageError> {
        self.bucket_store.bucket_exists(bucket)
    }

    pub fn delete_bucket(&self, bucket: &str) -> Result<(), StorageError> {
        self.bucket_store.delete_bucket(bucket)
    }

    pub fn list_buckets(&self) -> Result<Vec<String>, StorageError> {
        self.bucket_store.list_buckets()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBucketStore {
        buckets: Mutex<Vec<String>>,
    }

    impl BucketStore for FakeBucketStore {
        fn create_bucket(&self, bucket: &str) -> Result<(), StorageError> {
            let mut buckets = self.buckets.lock().unwrap();

            if buckets.contains(&bucket.to_string()) {
                return Err(StorageError::AlreadyExists);
            }

            buckets.push(bucket.to_string());
            Ok(())
        }

        fn bucket_exists(&self, bucket: &str) -> Result<bool, StorageError> {
            let buckets = self.buckets.lock().unwrap();
            Ok(buckets.iter().any(|existing| existing == bucket))
        }

        fn delete_bucket(&self, bucket: &str) -> Result<(), StorageError> {
            let mut buckets = self.buckets.lock().unwrap();

            let Some(index) = buckets.iter().position(|existing| existing == bucket) else {
                return Err(StorageError::NotFound);
            };

            buckets.remove(index);
            Ok(())
        }

        fn list_buckets(&self) -> Result<Vec<String>, StorageError> {
            let buckets = self.buckets.lock().unwrap();
            Ok(buckets.clone())
        }
    }

    fn create_service() -> BucketService {
        BucketService::new(Arc::new(FakeBucketStore::default()))
    }

    #[test]
    fn creates_bucket() {
        let service = create_service();

        service.create_bucket("photos").unwrap();

        assert!(service.bucket_exists("photos").unwrap());
    }

    #[test]
    fn rejects_duplicate_bucket() {
        let service = create_service();

        service.create_bucket("photos").unwrap();

        let result = service.create_bucket("photos");

        assert!(matches!(result, Err(StorageError::AlreadyExists)));
    }

    #[test]
    fn lists_buckets() {
        let service = create_service();

        service.create_bucket("photos").unwrap();
        service.create_bucket("documents").unwrap();

        let buckets = service.list_buckets().unwrap();

        assert_eq!(buckets.len(), 2);
        assert!(buckets.contains(&"photos".to_string()));
        assert!(buckets.contains(&"documents".to_string()));
    }

    #[test]
    fn deletes_bucket() {
        let service = create_service();

        service.create_bucket("photos").unwrap();
        service.delete_bucket("photos").unwrap();

        assert!(!service.bucket_exists("photos").unwrap());
    }

    #[test]
    fn deleting_missing_bucket_returns_not_found() {
        let service = create_service();

        let result = service.delete_bucket("missing");

        assert!(matches!(result, Err(StorageError::NotFound)));
    }
}
