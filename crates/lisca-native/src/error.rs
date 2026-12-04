//! Stable, transport-free error type for every native operation.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Machine-readable failure class, independent of the consumer (NAPI, Rune).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeErrorCode {
    /// A caller supplied a path, frame index, or option the core cannot accept.
    InvalidInput,
    /// The workspace or source path does not exist.
    NotFound,
    /// Reading or writing a local file failed.
    Io,
    /// A JSON or image file could not be decoded.
    Decode,
    /// The acquisition (ND2/CZI/folder) could not scan or load the frame.
    Source,
    /// Grid detection ran but could not recover a lattice.
    Detection,
    /// A saved file already exists and the caller did not ask to replace it.
    Conflict,
    /// The shared runtime host is not attached or could not start.
    Unavailable,
    /// A native operation failed for a reason the core cannot classify.
    Internal,
}

impl NativeErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::NotFound => "not_found",
            Self::Io => "io",
            Self::Decode => "decode",
            Self::Source => "source",
            Self::Detection => "detection",
            Self::Conflict => "conflict",
            Self::Unavailable => "unavailable",
            Self::Internal => "internal",
        }
    }
}

impl fmt::Display for NativeErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One native failure: a stable code plus a human-readable, secret-free message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeError {
    code: NativeErrorCode,
    message: String,
}

impl NativeError {
    pub fn new(code: NativeErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub const fn code(&self) -> NativeErrorCode {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::InvalidInput, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::NotFound, message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Io, message)
    }

    pub fn decode(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Decode, message)
    }

    pub fn source(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Source, message)
    }

    pub fn detection(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Detection, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Conflict, message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Unavailable, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(NativeErrorCode::Internal, message)
    }
}

impl fmt::Display for NativeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for NativeError {}
