use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Calculates physical storage paths for objects.
#[derive(Debug, Clone)]
pub struct ObjectLayout {
    data_dir: PathBuf,
}

/// Physical paths associated with an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectPaths {
    /// SHA-256 id for the object
    pub id: String,

    /// Directory containing this object's data generations
    pub object_dir: PathBuf,

    /// Path to the object's JSON metadata
    pub metadata: PathBuf,
}

impl ObjectLayout {
    /// Creates a new object layout using the supplied data directory.
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            data_dir: data_dir.as_ref().to_path_buf(),
        }
    }

    /// Calculates the physical paths for a bucket and object key.
    pub fn paths_for(&self, bucket: &str, key: &str) -> ObjectPaths {
        let id = Self::object_id(bucket, key);
        let prefix = &id[..2];

        let object_dir = self.data_dir.join("objects").join(prefix).join(&id);

        let metadata = self
            .data_dir
            .join("metadata")
            .join(prefix)
            .join(format!("{id}.json"));

        ObjectPaths {
            id,
            object_dir,
            metadata,
        }
    }

    /// Calculates the data path for a specific version id.
    pub fn version_path(&self, paths: &ObjectPaths, version_id: &str) -> PathBuf {
        paths.object_dir.join(format!("{version_id}.bin"))
    }

    /// Generates a SHA-256 id for the object.
    pub fn object_id(bucket: &str, key: &str) -> String {
        let mut hasher = Sha256::new();

        // version prefix
        hasher.update(b"clos3t-object-v1");

        hasher.update((bucket.len() as u64).to_be_bytes());
        hasher.update(bucket.as_bytes());

        hasher.update((key.len() as u64).to_be_bytes());
        hasher.update(key.as_bytes());

        let hash = hasher.finalize();

        hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Get the root directory containing the hashed metadata sub-directories.
    pub fn metadata_root(&self) -> PathBuf {
        self.data_dir.join("metadata")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn generate_deterministic_object_paths() {
        let layout = ObjectLayout::new("./clos3t-data");

        let first = layout.paths_for("photos", "vacation/beach.jpg");
        let second = layout.paths_for("photos", "vacation/beach.jpg");

        assert_eq!(first, second);
    }

    #[test]
    fn different_object_have_different_identifier() {
        let layout = ObjectLayout::new("./clos3t-data");

        let first = layout.paths_for("photos", "beach.jpg");
        let second = layout.paths_for("photos", "mountain.jpg");
        let third = layout.paths_for("photos", "documents.jpg");

        assert_ne!(first.id, second.id);
        assert_ne!(second.id, third.id);
    }

    #[test]
    fn generates_expected_directory_structure() {
        let layout = ObjectLayout::new("./clos3t-data");

        let paths = layout.paths_for("photos", "beach.jpg");

        let prefix = &paths.id[..2];

        assert_eq!(
            paths.object_dir,
            PathBuf::from(format!("./clos3t-data/objects/{prefix}/{}", paths.id))
        );

        assert_eq!(
            paths.metadata,
            PathBuf::from(format!("./clos3t-data/metadata/{prefix}/{}.json", paths.id))
        );
    }

    #[test]
    fn object_key_does_not_appear_in_physical_path() {
        let layout = ObjectLayout::new("./clos3t-data");

        let paths = layout.paths_for("photos", "../../somewhere/secret.txt");

        assert!(!paths.object_dir.to_string_lossy().contains("secret.txt"));
        assert!(!paths.object_dir.to_string_lossy().contains("somewhere"));
    }

    #[test]
    fn generation_paths_are_unique() {
        let layout = ObjectLayout::new("./clos3t-data");

        let paths = layout.paths_for("photos", "vacation.jpg");

        let generation_a = layout.version_path(&paths, "generation-a");

        let generation_b = layout.version_path(&paths, "generation-b");

        assert_ne!(generation_a, generation_b);
        assert_eq!(generation_a.file_name().unwrap(), "generation-a.bin");
        assert_eq!(generation_b.file_name().unwrap(), "generation-b.bin");
    }
}
