use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    Validation(String),
    Unsupported(String),
    Internal(String),
    Cancelled,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Validation(message) => write!(f, "validation error: {message}"),
            CoreError::Unsupported(message) => write!(f, "unsupported: {message}"),
            CoreError::Internal(message) => write!(f, "internal error: {message}"),
            CoreError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for CoreError {}

pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_prefixes_each_variant() {
        assert_eq!(
            CoreError::Validation("bad weight".into()).to_string(),
            "validation error: bad weight"
        );
        assert_eq!(
            CoreError::Unsupported("pity".into()).to_string(),
            "unsupported: pity"
        );
        assert_eq!(
            CoreError::Internal("boom".into()).to_string(),
            "internal error: boom"
        );
    }

    #[test]
    fn implements_std_error() {
        let err: &dyn std::error::Error = &CoreError::Internal("x".into());
        assert_eq!(err.to_string(), "internal error: x");
    }
}
