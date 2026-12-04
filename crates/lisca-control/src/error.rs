//! Typed failure surface for native control/MCP callers.
//!
//! A failure always carries a stable machine code, an HTTP-equivalent status for
//! the loopback MCP transport, and the control status that caused a 409. Messages
//! are redacted: no API key or credential is ever formatted into one.

use lisca_native::{NativeError, NativeErrorCode};
use lisca_runtime::control::{ControlError, WorkspaceControlStatus};
use lisca_runtime::RuntimeError;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlFailure {
    pub status: u16,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<Box<WorkspaceControlStatus>>,
}

impl ControlFailure {
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            workspace_path: None,
            control: None,
        }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_input", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(409, "conflict", message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(503, "unavailable", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(500, "internal", message)
    }

    pub fn from_control(error: ControlError) -> Self {
        let status = error.status().clone();
        Self {
            status: 409,
            code: error.code().to_string(),
            message: error.message(),
            workspace_path: Some(status.workspace_path.clone()),
            control: Some(Box::new(status)),
        }
    }

    pub fn from_native(error: NativeError) -> Self {
        let status = match error.code() {
            NativeErrorCode::InvalidInput => 400,
            NativeErrorCode::NotFound => 404,
            NativeErrorCode::Conflict => 409,
            NativeErrorCode::Unavailable => 503,
            NativeErrorCode::Io
            | NativeErrorCode::Decode
            | NativeErrorCode::Source
            | NativeErrorCode::Detection
            | NativeErrorCode::Internal => 500,
        };
        Self::new(status, error.code().as_str(), error.message())
    }

    pub fn from_runtime(error: RuntimeError) -> Self {
        use lisca_runtime::dto::TaskCommandErrorCodeV1;
        match &error {
            RuntimeError::Task(task) => match task.code {
                TaskCommandErrorCodeV1::NotFound => Self::not_found(task.message.clone()),
                TaskCommandErrorCodeV1::InvalidTransition => Self::conflict(task.message.clone()),
            },
            RuntimeError::InvalidInput(message) => Self::invalid_input(message.clone()),
            RuntimeError::NotFound { entity, id } => {
                Self::not_found(format!("{entity} {id} was not found"))
            }
            RuntimeError::Conflict(message) => Self::conflict(message.clone()),
            RuntimeError::Unavailable(message) => Self::unavailable(message.clone()),
            RuntimeError::Poisoned => Self::internal("runtime state is poisoned"),
            // Match the native error bridge: I/O, worker, and inference
            // failures are a 500 with the stable `io` code.
            RuntimeError::Worker(message)
            | RuntimeError::Inference(message)
            | RuntimeError::Io(message) => Self::new(500, "io", message.clone()),
        }
    }
}

impl From<ControlError> for ControlFailure {
    fn from(error: ControlError) -> Self {
        Self::from_control(error)
    }
}

impl From<NativeError> for ControlFailure {
    fn from(error: NativeError) -> Self {
        Self::from_native(error)
    }
}

impl From<RuntimeError> for ControlFailure {
    fn from(error: RuntimeError) -> Self {
        Self::from_runtime(error)
    }
}

impl std::fmt::Display for ControlFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ControlFailure {}
