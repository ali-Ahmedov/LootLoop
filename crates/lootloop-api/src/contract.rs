use crate::error::ApiError;
use crate::version::{
    CURRENT_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION,
    is_supported,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractPing {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiEnvelope<T> {
    pub schema_version: u32,
    pub data: T,
}

impl<T> ApiEnvelope<T> {
    pub fn new(data: T) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data,
        }
    }

    pub fn validate(&self) -> Result<(), ApiError> {
        if is_supported(self.schema_version) {
            Ok(())
        } else {
            Err(ApiError::unsupported(format!(
                "unsupported schema version: {} (supported {}..={})",
                self.schema_version, MIN_SUPPORTED_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiErrorCode;

    #[test]
    fn envelope_round_trips_through_json() {
        let envelope = ApiEnvelope::new(ContractPing {
            message: "hello".to_string(),
        });
        let json = serde_json::to_string(&envelope).unwrap();
        let back: ApiEnvelope<ContractPing> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, envelope);
        assert_eq!(back.validate(), Ok(()));
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let envelope = ApiEnvelope {
            schema_version: 999,
            data: ContractPing {
                message: "hello".to_string(),
            },
        };
        let err = envelope.validate().unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Unsupported);
        assert!(err.message.contains("999"));
    }

    #[test]
    fn zero_version_is_rejected() {
        let envelope = ApiEnvelope {
            schema_version: 0,
            data: ContractPing {
                message: "hello".to_string(),
            },
        };
        assert_eq!(
            envelope.validate().unwrap_err().code,
            ApiErrorCode::Unsupported
        );
    }
}
