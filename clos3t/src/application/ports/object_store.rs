use super::error::StorageError;
use crate::storage::metadata::ObjectMetadata;

/// Defines the operations needed to persist objects.
pub trait ObjectStore: Send + Sync {
    /// Stores/overwrites the object
    fn put(&self, metadata: &ObjectMetadata, data: &[u8]) -> Result<(), StorageError>;

    /// Gets the object
    fn get(&self, bucket: &str, key: &str) -> Result<(ObjectMetadata, Vec<u8>), StorageError>;

    /// Deletes and object
    ///
    /// Deleting a file that does not exist must succeed.
    fn delete(&self, bucket: &str, key: &str) -> Result<(), StorageError>;
}
