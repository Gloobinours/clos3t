use super::error::StorageError;

pub trait BucketStore: Send + Sync {
    /// Creates a bucket
    fn create_bucket(&self, bucket: &str) -> Result<(), StorageError>;

    /// Checks whether a bucket exists
    fn bucket_exists(&self, bucket: &str) -> Result<bool, StorageError>;

    /// Deletes an empty bucket
    fn delete_bucket(&self, bucket: &str) -> Result<(), StorageError>;

    /// Returns all bucket names
    fn list_buckets(&self) -> Result<Vec<String>, StorageError>;
}
