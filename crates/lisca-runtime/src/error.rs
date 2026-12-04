//! Runtime error surface.
//!
//! Errors never carry an API key or any credential. Task-command rejections are
//! projected into [`TaskCommandErrorV1`] so every native caller gets the same
//! structured value.

use std::fmt;

use crate::control::ControlError;
use crate::dto::{TaskCommandErrorCodeV1, TaskCommandErrorEntityV1, TaskCommandErrorV1};
use crate::scheduler::SchedulerError;

/// Why a runtime operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    /// A task-command rejection (missing entity or an illegal transition).
    Task(TaskCommandErrorV1),
    /// Caller-supplied input was empty or malformed.
    InvalidInput(String),
    /// A named entity was not found.
    NotFound { entity: String, id: String },
    /// The request conflicts with existing runtime state.
    Conflict(String),
    /// A required Tokio runtime was not available.
    Unavailable(String),
    /// Internal state was poisoned by a panic.
    Poisoned,
    /// A blocking worker (planning, analysis stage, inference) failed.
    Worker(String),
    /// Label-free inference failed.
    Inference(String),
    /// Workspace or result I/O failed.
    Io(String),
}

impl RuntimeError {
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::Io(message.into())
    }

    pub fn worker(message: impl Into<String>) -> Self {
        Self::Worker(message.into())
    }

    /// The task-command envelope when this is a task rejection.
    pub fn task_command(&self) -> Option<&TaskCommandErrorV1> {
        match self {
            Self::Task(error) => Some(error),
            _ => None,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Task(error) => error.message.clone(),
            Self::InvalidInput(message)
            | Self::Conflict(message)
            | Self::Unavailable(message)
            | Self::Worker(message)
            | Self::Inference(message)
            | Self::Io(message) => message.clone(),
            Self::NotFound { entity, id } => format!("{entity} {id} was not found"),
            Self::Poisoned => "runtime state is poisoned".to_string(),
        }
    }

    pub fn from_scheduler(error: SchedulerError) -> Self {
        match error {
            SchedulerError::NotFound { entity, id } => Self::Task(TaskCommandErrorV1::new(
                TaskCommandErrorCodeV1::NotFound,
                entity_for(entity),
                id.clone(),
                None,
                format!("{entity} {id} was not found"),
            )),
            SchedulerError::InvalidTransition {
                entity,
                id,
                status,
                command,
                reason,
            } => {
                let mut message = format!("cannot {command} {entity} {id} while it is {status}");
                if let Some(reason) = reason {
                    message.push_str(": ");
                    message.push_str(&reason);
                }
                Self::Task(TaskCommandErrorV1::new(
                    TaskCommandErrorCodeV1::InvalidTransition,
                    entity_for(entity),
                    id,
                    Some(status),
                    message,
                ))
            }
            SchedulerError::Poisoned => Self::Poisoned,
            SchedulerError::RuntimeUnavailable => {
                Self::Unavailable("a Tokio runtime is required".to_string())
            }
            other => Self::InvalidInput(other.to_string()),
        }
    }
}

fn entity_for(entity: &str) -> TaskCommandErrorEntityV1 {
    if entity == "task" {
        TaskCommandErrorEntityV1::Task
    } else {
        TaskCommandErrorEntityV1::Step
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for RuntimeError {}

impl From<SchedulerError> for RuntimeError {
    fn from(error: SchedulerError) -> Self {
        Self::from_scheduler(error)
    }
}

impl From<crate::control::ControlError> for RuntimeError {
    fn from(error: crate::control::ControlError) -> Self {
        Self::Conflict(format!("{}: {}", error.code(), error.message()))
    }
}

/// A retry can fail either because the workspace is held by another actor or
/// because the scheduler rejects the transition. The control host needs the
/// original [`ControlError`] to return a typed 409 body, so retries use this
/// two-way error instead of flattening the control status into a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetryError {
    Control(ControlError),
    Runtime(RuntimeError),
}

impl RetryError {
    pub fn message(&self) -> String {
        match self {
            Self::Control(error) => error.message(),
            Self::Runtime(error) => error.message(),
        }
    }
}

impl From<ControlError> for RetryError {
    fn from(error: ControlError) -> Self {
        Self::Control(error)
    }
}

impl From<RuntimeError> for RetryError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl fmt::Display for RetryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for RetryError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_transitions_project_to_a_task_command_error() {
        let error = RuntimeError::from(SchedulerError::InvalidTransition {
            entity: "step",
            id: "step-1".to_string(),
            status: "running".to_string(),
            command: "retry",
            reason: None,
        });
        let command = error.task_command().expect("task command");
        assert_eq!(command.code, TaskCommandErrorCodeV1::InvalidTransition);
        assert_eq!(command.entity, TaskCommandErrorEntityV1::Step);
        assert_eq!(command.current_status.as_deref(), Some("running"));
    }

    #[test]
    fn scheduler_not_found_projects_to_a_task_command_error() {
        let error = RuntimeError::from(SchedulerError::NotFound {
            entity: "task",
            id: "missing".to_string(),
        });
        let command = error.task_command().expect("task command");
        assert_eq!(command.code, TaskCommandErrorCodeV1::NotFound);
        assert_eq!(command.entity, TaskCommandErrorEntityV1::Task);
    }
}
