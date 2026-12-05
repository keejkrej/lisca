//! Native MCP and workspace-control support for LiSCA.
//!
//! The typed operation catalog and shared human/agent workspace gate use
//! [`lisca_native`] and [`lisca_runtime`] directly. The stdio adapter exposes
//! the same operations to MCP clients.
//!
//! ```
//! use std::sync::Arc;
//! use lisca_control::ControlHost;
//! use lisca_native::NativeRuntime;
//!
//! let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("runtime")));
//! assert!(host.tool_count() > 30);
//! ```
//!
//! Retired tools are declared in [`catalog::RETIRED_TOOLS`] so removing the
//! generic profile/memory surface is visible and testable rather than silent.

#![forbid(unsafe_code)]

pub mod catalog;
mod error;
mod host;
pub mod mcp;

pub use catalog::{
    parse_tool, tool_descriptors, ControlOperation, RetiredTool, ToolDescriptor, CATALOG_VERSION,
    MCP_PROTOCOL_VERSION, RETIRED_TOOLS,
};
pub use error::ControlFailure;
pub use host::ControlHost;
pub use mcp::serve_stdio;

/// Re-exported control types so a Rune/NAPI/MCP consumer shares one register
/// definition instead of copying the port.
pub use lisca_runtime::control::{
    ActiveOperation, Actor, ControlError, ControlMode, ControlPermit, ControlTransition,
    OperationKind, WorkspaceControl, WorkspaceControlStatus, DEFAULT_AGENT_NAME, HOST_WORKSPACE,
};
