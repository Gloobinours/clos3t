/// Validates that the bucket is S3 compatible.
pub fn validate_bucket_name(bucket: &str) -> bool {
    // Check that the bucket name is between 3 and 64 bytes.
    if !(3..=63).contains(&bucket.len()) {
        return false;
    }

    // Check that every character is:
    // - lower case
    // - a digit
    // - period
    // - hyphen
    let valid_characters = bucket.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-'
    });

    if !valid_characters {
        return false;
    }

    let first = bucket.as_bytes()[0];
    let last = bucket.as_bytes()[bucket.len() - 1];

    // Check that the bucket name starts with and end with a letter or digit
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return false;
    }

    // Check that consecutive periods and period-hyphen combinations are absent.
    if bucket.contains("..") || bucket.contains(".-") || bucket.contains("-.") {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_bucket_names() {
        assert!(validate_bucket_name("photos"));
        assert!(validate_bucket_name("my-bucket"));
        assert!(validate_bucket_name("photos.archive"));
        assert!(validate_bucket_name("bucket123"));
    }

    #[test]
    fn rejects_invalid_bucket_names() {
        assert!(!validate_bucket_name("ab"));
        assert!(!validate_bucket_name(&"a".repeat(64)));
        assert!(!validate_bucket_name("MyBucket"));
        assert!(!validate_bucket_name("-photos"));
        assert!(!validate_bucket_name("photos-"));
        assert!(!validate_bucket_name("photos..archive"));
        assert!(!validate_bucket_name("../photos"));
        assert!(!validate_bucket_name("photos/."));
    }
}
