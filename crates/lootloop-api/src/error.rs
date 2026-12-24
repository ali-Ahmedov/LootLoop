use lootloop_core::CoreError;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    Validation,
    Unsupported,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Validation, message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Unsupported, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Internal, message)
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Validation(message) => Self::validation(message),
            CoreError::Unsupported(message) => Self::unsupported(message),
            CoreError::Internal(message) => Self::internal(message),
            CoreError::Cancelled => Self::validation("cancelled".to_string()),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = match self.code {
            ApiErrorCode::Validation => "validation",
            ApiErrorCode::Unsupported => "unsupported",
            ApiErrorCode::Internal => "internal",
        };
        write!(f, "{code}: {}", self.message)
    }
}

impl std::error::Error for ApiError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_each_core_error_variant() {
        assert_eq!(
            ApiError::from(CoreError::Validation("bad".into())),
            ApiError::validation("bad")
        );
        assert_eq!(
            ApiError::from(CoreError::Unsupported("nope".into())),
            ApiError::unsupported("nope")
        );
        assert_eq!(
            ApiError::from(CoreError::Internal("boom".into())),
            ApiError::internal("boom")
        );
    }

    #[test]
    fn serializes_code_and_message() {
        let err = ApiError::validation("bad weight");
        let json = serde_json::to_string(&err).unwrap();
        let back: ApiError = serde_json::from_str(&json).unwrap();
        assert_eq!(back, err);
        assert!(json.contains("\"code\":\"validation\""));
        assert!(json.contains("\"message\":\"bad weight\""));
    }
}
