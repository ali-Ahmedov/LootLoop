use crate::error::ApiError;
use crate::version::{
    CURRENT_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION,
    is_supported,
};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, DeserializeOwned},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractPing {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiEnvelope<T> {
    pub schema_version: u32,
    pub data: T,
}

impl<'de, T> Deserialize<'de> for ApiEnvelope<T>
where
    T: DeserializeOwned,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw<T> {
            schema_version: u32,
            data: T,
        }

        let raw = Raw::<T>::deserialize(deserializer)?;
        if !is_supported(raw.schema_version) {
            return Err(de::Error::custom(format!(
                "unsupported schema version: {} (supported {}..={})",
                raw.schema_version, MIN_SUPPORTED_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION
            )));
        }
        Ok(Self {
            schema_version: raw.schema_version,
            data: raw.data,
        })
    }
}

impl<T> ApiEnvelope<T> {
    pub fn new(data: T) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data,
        }
    }

    pub fn from_json_str(json: &str) -> Result<Self, ApiError>
    where
        T: DeserializeOwned,
    {
        let envelope: Self = serde_json::from_str(json).map_err(|e| {
            let text = e.to_string();
            if text.contains("unsupported schema version") {
                ApiError::unsupported(text)
            } else {
                ApiError::validation(format!("invalid JSON: {text}"))
            }
        })?;
        envelope.validate()?;
        Ok(envelope)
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
        assert_eq!(
            json,
            "{\"schema_version\":1,\"data\":{\"message\":\"hello\"}}"
        );
        let back: ApiEnvelope<ContractPing> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, envelope);
        assert_eq!(back.validate(), Ok(()));
    }

    #[test]
    fn unsupported_versions_are_rejected() {
        for version in [0, 999] {
            let envelope = ApiEnvelope {
                schema_version: version,
                data: ContractPing {
                    message: "hello".to_string(),
                },
            };
            let err = envelope.validate().unwrap_err();
            assert_eq!(err.code, ApiErrorCode::Unsupported);
            assert!(err.message.contains(&version.to_string()));
        }
    }

    #[test]
    fn checked_parse_accepts_current_version() {
        let parsed = ApiEnvelope::<ContractPing>::from_json_str(
            "{\"schema_version\":1,\"data\":{\"message\":\"hi\"}}",
        )
        .unwrap();
        assert_eq!(parsed.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(parsed.data.message, "hi");
    }

    #[test]
    fn checked_parse_rejects_unsupported_version() {
        let err = ApiEnvelope::<ContractPing>::from_json_str(
            "{\"schema_version\":999,\"data\":{\"message\":\"hi\"}}",
        )
        .unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Unsupported);
    }

    #[test]
    fn checked_parse_rejects_malformed_json() {
        let err = ApiEnvelope::<ContractPing>::from_json_str("not json").unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }
}
