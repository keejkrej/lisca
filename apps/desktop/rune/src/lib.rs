//! LiSCA's pure-Rust desktop shell on Rune.
//!
//! The window owns one `lisca_native::NativeRuntime` in process: one workspace
//! reader, one task scheduler, and one long-lived Tokio executor. Every stage
//! (Assay, Metadata, Align, Annotate, Analysis) and the Task Center call that
//! host directly. No FFI, HTTP server, Tauri IPC, or per-pane runtime sits
//! between the view and the core.
//!
//! State is feature-local: `workspace`, `metadata`, `align`, `annotate`,
//! `analysis`, `tasks`, and `route` each own their state and their tested
//! transitions. `app::Desktop` composes them and is the only place that knows
//! which stage is visible.

#![forbid(unsafe_code)]

mod align;
mod analysis;
mod annotate;
mod app;
mod control;
mod imaging;
mod inference_settings;
mod metadata;
mod route;
mod settings;
mod tasks;
mod ui;
mod updater;
mod worker;
mod workspace;

pub use app::{run, run_mcp, Desktop, TITLE, WINDOW_SIZE};
pub use route::Route;

/// The window's view function, exported for headless integration tests.
pub fn view(s: &Desktop, cx: &mut rune::Cx<Desktop>) -> rune::El {
    app::view(s, cx)
}

/// The runtime's poll hook, exported for tests that build a bare `Runtime`.
pub fn poll(s: &mut Desktop, now: f64, tx: &mut rune::Tx) -> bool {
    s.poll(now, tx)
}

#[cfg(test)]
mod tests;
