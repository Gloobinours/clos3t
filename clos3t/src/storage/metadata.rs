use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const CURRENT_METADATA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectMetadata {
    /// Version of the metadeta format
    pub format_version: u32,

    /// Name of the bucket containing the object
    pub bucket: String,

    /// Object key
    pub key: String,

    /// Unique id for the stored data generation
    pub version_id: Uuid,

    /// Size of the object in bytes.
    pub size: u64,

    /// Entity tag associated with the object
    pub etag: String,

    /// MIME content type, optional
    pub content_type: Option<String>,

    /// Time when the object was last modified
    pub last_modified: DateTime<Utc>,

    /// User-defined metadeta key/value pairs.
    #[serde(default)]
    pub user_metadata: HashMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_survives_json_round_trip() {
        let metadata = ObjectMetadata {
            format_version: CURRENT_METADATA_VERSION,
            bucket: "photos".to_string(),
            key: "vacation/beach.jpg".to_string(),
            version_id: Uuid::new_v4(),
            size: 1024,
            etag: "example-etag".to_string(),
            content_type: Some("image/jpeg".to_string()),
            last_modified: DateTime::parse_from_rfc3339("2026-12-22T12:22:00Z")
                .unwrap()
                .with_timezone(&Utc),
            user_metadata: HashMap::from([
                ("author".to_string(), "Gloobinours".to_string()),
                ("project".to_string(), "clos3t".to_string()),
            ]),
        };

        let json = serde_json::to_string(&metadata).unwrap();

        let restored: ObjectMetadata = serde_json::from_str(&json).unwrap();

        assert_eq!(metadata, restored);
    }

    #[test]
    fn missing_user_metadata_default_to_empty_map() {
        let json = r#"
        {
            "format_version": 1,
            "bucket": "photos",
            "key": "beach.jpg",
            "version_id": "56193f33-5986-4a90-a2fb-e6429de066fe",
            "size": 1024,
            "etag": "example-etag",
            "content_type": "image/jpeg",
            "last_modified": "2026-12-22T12:29:00Z"
        }
        "#;

        let metadata: ObjectMetadata = serde_json::from_str(json).unwrap();

        assert!(metadata.user_metadata.is_empty());
    }
}
