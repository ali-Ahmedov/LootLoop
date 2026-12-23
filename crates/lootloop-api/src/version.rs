pub const CURRENT_SCHEMA_VERSION: u32 = 1;
pub const MIN_SUPPORTED_SCHEMA_VERSION: u32 = 1;
pub const MAX_SUPPORTED_SCHEMA_VERSION: u32 = 1;

pub fn is_supported(version: u32) -> bool {
    (MIN_SUPPORTED_SCHEMA_VERSION..=MAX_SUPPORTED_SCHEMA_VERSION).contains(&version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_version_is_supported() {
        assert!(is_supported(CURRENT_SCHEMA_VERSION));
        assert!(is_supported(MIN_SUPPORTED_SCHEMA_VERSION));
        assert!(is_supported(MAX_SUPPORTED_SCHEMA_VERSION));
    }

    #[test]
    fn out_of_range_versions_are_unsupported() {
        assert!(!is_supported(0));
        assert!(!is_supported(MAX_SUPPORTED_SCHEMA_VERSION + 1));
        assert!(!is_supported(u32::MAX));
    }
}
