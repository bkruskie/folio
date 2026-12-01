//! Stable error codes and the error envelope (G4.1 doc 36 taxonomy).
//!
//! Codes are stable so the UI can react to them; summaries are human-readable and may change.
//! Envelopes never carry secrets, raw prompts, file paths or untrusted tool output.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(export)]
pub enum ErrorCode {
    // VALIDATION_*
    ValidationContractVersion,
    ValidationUnknownCommand,
    ValidationPayload,
    // AUTH_*
    AuthDenied,
    AuthScopeMismatch,
    AuthApprovalRequired,
    AuthApprovalInvalid,
    // NOT_FOUND_*
    NotFoundProject,
    NotFoundRecord,
    // CONFLICT_*
    ConflictStaleRevision,
    ConflictIdempotency,
    // STORAGE_* / MIGRATION_*
    StorageIo,
    StorageCorrupt,
    MigrationFailed,
    // INTERNAL_*
    InternalInvariant,
}

impl ErrorCode {
    /// Whether retrying the same request unchanged could succeed.
    pub fn retryable(self) -> bool {
        matches!(self, ErrorCode::StorageIo)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ErrorEnvelope {
    pub code: ErrorCode,
    /// Safe, plain-language summary of what failed and what did not change.
    pub summary: String,
    pub retryable: bool,
    pub correlation_id: String,
    pub field_errors: Vec<FieldError>,
}

impl ErrorEnvelope {
    pub fn new(code: ErrorCode, summary: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self {
            code,
            summary: summary.into(),
            retryable: code.retryable(),
            correlation_id: correlation_id.into(),
            field_errors: vec![],
        }
    }
}

impl std::fmt::Display for ErrorEnvelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.summary)
    }
}
impl std::error::Error for ErrorEnvelope {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_in_screaming_snake_case() {
        assert_eq!(
            serde_json::to_string(&ErrorCode::AuthScopeMismatch).expect("ser"),
            "\"AUTH_SCOPE_MISMATCH\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::ConflictIdempotency).expect("ser"),
            "\"CONFLICT_IDEMPOTENCY\""
        );
    }

    #[test]
    fn retryable_follows_code() {
        assert!(ErrorEnvelope::new(ErrorCode::StorageIo, "disk busy", "c").retryable);
        assert!(!ErrorEnvelope::new(ErrorCode::AuthDenied, "no", "c").retryable);
    }
}
