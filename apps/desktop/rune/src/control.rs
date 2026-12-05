//! Human/agent workspace control and desktop MCP client configuration.
//!
//! One [`ControlHost`] wraps the window's existing `Arc<NativeRuntime>`; the GUI
//! and the MCP server therefore read and mutate exactly the same runtime and
//! `WorkspaceControl`. Rune edits use the native actor-aware methods in
//! `NativeInterface` (which register `Actor::Human`), while MCP tool calls enter
//! through `ControlHost::call_tool` as `Actor::Agent`.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rune::tok::{space, type_};
use rune::{col, row, text, El, Tx};

use lisca_control::{
    ControlHost, ControlMode, ControlTransition, OperationKind, WorkspaceControlStatus,
};
use lisca_native::{NativeInterface, NativeRuntime};

use crate::ui::{self, Paint};

pub struct ActionLog {
    pub label: String,
    pub elapsed: Duration,
    pub outcome: String,
}

pub struct ControlState {
    pub host: Arc<ControlHost>,
    pub current: Option<WorkspaceControlStatus>,
    pub sessions: Vec<WorkspaceControlStatus>,
    pub error: Option<String>,
    pub last_action: Option<ActionLog>,
    pub active_since: Option<(String, Instant)>,
    pub mcp: McpState,
}

impl ControlState {
    pub fn new(core: Arc<NativeRuntime>) -> Self {
        let host = Arc::new(ControlHost::new(core));
        Self {
            host,
            current: None,
            sessions: Vec::new(),
            error: None,
            last_action: None,
            active_since: None,
            mcp: McpState::default(),
        }
    }

    pub fn runtime(&self) -> &Arc<NativeRuntime> {
        self.host.runtime()
    }

    pub fn refresh(&mut self, workspace: Option<&str>) -> bool {
        let Some(control) = self.host.runtime().control() else {
            self.error = Some("The runtime control register is unavailable.".to_string());
            return false;
        };
        let sessions = control.list();
        let current = workspace.map(|workspace| control.status(workspace));
        let changed = self.sessions != sessions || self.current != current;
        self.sessions = sessions;
        self.current = current;
        self.error = None;

        let active = self
            .current
            .as_ref()
            .and_then(|status| status.operation.as_ref());
        match (active, &self.active_since) {
            (Some(operation), Some((id, _))) if *id == operation.request_id => {}
            (Some(operation), _) => {
                self.active_since = Some((operation.request_id.clone(), Instant::now()));
            }
            (None, _) => self.active_since = None,
        }
        // While an operation is active, the elapsed duration is part of the
        // visible state; a poll is already scheduled at a bounded rate.
        changed || active.is_some()
    }

    pub fn active_elapsed(&self) -> Option<Duration> {
        self.active_since
            .as_ref()
            .map(|(_, started)| started.elapsed())
    }

    pub fn summary(&self) -> String {
        let Some(status) = &self.current else {
            return if let Some(session) = self.sessions.first() {
                format!(
                    "Agent session · {} · {} workspace(s)",
                    control_mode(session.mode),
                    self.sessions.len()
                )
            } else {
                "No workspace control".to_string()
            };
        };
        let mode = control_mode(status.mode);
        match (&status.agent_name, &status.operation) {
            (Some(agent), Some(operation)) => {
                format!("Agent {agent} · {} · {mode}", operation.label)
            }
            (Some(agent), None) => format!("Agent {agent} · {mode}"),
            (None, Some(operation)) => format!("Human · {} · {mode}", operation.label),
            (None, None) => mode.to_string(),
        }
    }

    pub fn needs_wake(&self) -> bool {
        self.current
            .as_ref()
            .map(|status| status.operation.is_some() || status.mode != ControlMode::HumanControl)
            .unwrap_or(false)
    }

    pub fn pause(&mut self, workspace: &str) {
        self.transition("Pause", workspace, |control, workspace| {
            control.pause(workspace)
        });
    }

    pub fn takeover(&mut self, workspace: &str) {
        self.transition("Take over", workspace, |control, workspace| {
            control.takeover(workspace)
        });
    }

    pub fn handback(&mut self, workspace: &str) {
        self.transition("Hand back", workspace, |control, workspace| {
            control.handback(workspace)
        });
    }

    pub fn stop(&mut self, workspace: &str) {
        self.transition("Stop", workspace, |control, workspace| {
            control.stop(workspace)
        });
    }

    fn transition(
        &mut self,
        label: &str,
        workspace: &str,
        transition: impl FnOnce(&lisca_control::WorkspaceControl, &str) -> ControlTransition,
    ) {
        let started = Instant::now();
        let Some(control) = self.host.runtime().control() else {
            self.error = Some("The runtime control register is unavailable.".to_string());
            return;
        };
        let result = transition(control, workspace);
        self.cancel_transition(&result);
        let outcome = format!(
            "{} · revision {}",
            control_mode(result.status.mode),
            result.status.revision
        );
        self.last_action = Some(ActionLog {
            label: label.to_string(),
            elapsed: started.elapsed(),
            outcome,
        });
        self.error = None;
        self.refresh(Some(workspace));
    }

    fn cancel_transition(&self, transition: &ControlTransition) {
        let Some(active) = &transition.cancelled else {
            return;
        };
        match active.kind {
            OperationKind::Crop => {
                let _ = self.host.runtime().cancel_crop(&active.request_id);
            }
            OperationKind::Analysis => {
                let _ = self.host.runtime().cancel_analysis(&active.request_id);
            }
            OperationKind::Mutation => {}
        }
    }
}

pub fn control_mode(mode: ControlMode) -> &'static str {
    match mode {
        ControlMode::HumanControl => "Human control",
        ControlMode::AgentRunning => "Agent running",
        ControlMode::AgentPaused => "Agent paused",
        ControlMode::UserTakeover => "User takeover",
    }
}

fn operation_kind(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::Mutation => "mutation",
        OperationKind::Crop => "crop",
        OperationKind::Analysis => "analysis",
    }
}

#[derive(Default)]
pub struct McpState {
    pub attached: bool,
    copy_result: Option<Result<(), String>>,
}

impl McpState {
    pub fn copy_client_config(&mut self, tx: &mut Tx) {
        self.copy_result = Some(
            client_executable()
                .map_err(|error| format!("Could not locate LiSCA: {error}"))
                .and_then(|path| client_config(&path))
                .map(|config| tx.copy(config)),
        );
    }
}

fn client_executable() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    if let (Some(image), Some(mount)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        // The executable inside an AppImage's mount disappears when it exits.
        if exe.starts_with(mount) {
            return Ok(image.into());
        }
    }
    Ok(exe)
}

fn client_config(command: &Path) -> Result<String, String> {
    let command = command
        .to_str()
        .ok_or_else(|| "The LiSCA executable path is not valid UTF-8.".to_string())?;
    let config = serde_json::json!({
        "mcpServers": {
            "lisca": {
                "type": "stdio",
                "command": command,
                "args": ["--mcp", "--window"]
            }
        }
    });
    serde_json::to_string_pretty(&config).map_err(|error| error.to_string())
}

pub fn control_card(s: &ControlState, p: Paint, workspace: Option<&str>) -> El {
    let mut card = ui::card(p, "control-card")
        .child(ui::heading(p, "Workspace control"))
        .child(ui::dim(
            p,
            "In a window opened by an MCP client, you can pause agent work, take over, hand back, or stop.",
        ));
    let Some(workspace) = workspace else {
        return card.child(ui::dim(
            p,
            "Open a workspace to inspect its control session.",
        ));
    };
    let workspace_key = workspace.to_string();
    let Some(status) = &s.current else {
        return card
            .child(ui::field_row(p, "Workspace", workspace.to_string()))
            .child(ui::dim(p, "Reading the shared control register…"));
    };
    let mut facts = col().w_full().gap(4.0);
    facts = facts
        .child(ui::field_row(p, "Mode", control_mode(status.mode)))
        .child(ui::field_row(
            p,
            "Agent",
            status.agent_name.clone().unwrap_or_else(|| "—".to_string()),
        ))
        .child(ui::field_row(
            p,
            "Active",
            status
                .operation
                .as_ref()
                .map(|operation| {
                    format!(
                        "{}{} · {} · {}",
                        if status.cancelling {
                            "cancelling · "
                        } else {
                            ""
                        },
                        operation.label,
                        operation_kind(operation.kind),
                        operation.request_id
                    )
                })
                .unwrap_or_else(|| "none".to_string()),
        ))
        .child(ui::field_row(p, "Revision", status.revision.to_string()));
    if let Some(elapsed) = s.active_elapsed() {
        facts = facts.child(ui::field_row(
            p,
            "Duration",
            format!("{:.1}s", elapsed.as_secs_f64()),
        ));
    }
    card = card.child(facts);
    let mut actions = row().w_full().gap(space::S2);
    match status.mode {
        ControlMode::AgentRunning => {
            let pause = workspace_key.clone();
            let takeover = workspace_key.clone();
            let stop = workspace_key.clone();
            actions = actions
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-pause", "Pause agent", true, false),
                    move |s, _| s.control_pause(&pause),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-takeover", "Take over", true, true),
                    move |s, _| s.control_takeover(&takeover),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-stop", "Stop agent", true, false),
                    move |s, _| s.control_stop(&stop),
                ));
        }
        ControlMode::AgentPaused => {
            let takeover = workspace_key.clone();
            let handback = workspace_key.clone();
            let stop = workspace_key.clone();
            actions = actions
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-takeover", "Take over", true, true),
                    move |s, _| s.control_takeover(&takeover),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-handback", "Hand back", true, false),
                    move |s, _| s.control_handback(&handback),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-stop", "Stop agent", true, false),
                    move |s, _| s.control_stop(&stop),
                ));
        }
        ControlMode::UserTakeover => {
            let handback = workspace_key.clone();
            let stop = workspace_key.clone();
            actions = actions
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-handback", "Hand back to agent", true, true),
                    move |s, _| s.control_handback(&handback),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "control-stop", "Stop session", true, false),
                    move |s, _| s.control_stop(&stop),
                ))
                .child(ui::dim(
                    p,
                    "Agent MCP writes are rejected with control_with_user until you hand back.",
                ));
        }
        ControlMode::HumanControl => {
            actions = actions.child(ui::dim(p, "Human owns this workspace."));
        }
    }
    card = card.child(actions);
    if let Some(action) = &s.last_action {
        card = card.child(ui::status(
            p,
            "control-last",
            format!(
                "{} · {} · {:.2} ms",
                action.label,
                action.outcome,
                action.elapsed.as_secs_f64() * 1000.0
            ),
        ));
    }
    if let Some(error) = &s.error {
        card = card.child(ui::error(p, "control-error", error.clone()));
    }
    if !s.sessions.is_empty() {
        let mut list = col().w_full().gap(3.0);
        for session in &s.sessions {
            list = list.child(
                row()
                    .w_full()
                    .gap(space::S2)
                    .child(
                        text(session.workspace_path.clone())
                            .font(type_::LABEL)
                            .color(p.t.text_secondary)
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(
                        text(control_mode(session.mode))
                            .font(type_::LABEL)
                            .color(p.t.text),
                    )
                    .child(
                        text(
                            session
                                .operation
                                .as_ref()
                                .map(|operation| operation.label.clone())
                                .unwrap_or_else(|| "idle".to_string()),
                        )
                        .font(type_::LABEL)
                        .color(p.t.text_secondary),
                    ),
            );
        }
        card = card
            .child(ui::section_title(p, "Agent sessions"))
            .child(list);
    }
    card
}

pub fn mcp_card(s: &McpState, p: Paint) -> El {
    let mut card = ui::card(p, "mcp-card")
        .child(ui::heading(p, "MCP"))
        .child(ui::dim(
            p,
            if s.attached {
                "Connected over standard input and output."
            } else {
                "Add the configuration to your MCP client. The client opens a LiSCA window that shares its session."
            },
        ))
        .child(ui::press_if(
            true,
            ui::button(p, "mcp-copy", "Copy client config", true, false),
            |s, tx| s.copy_mcp_config(tx),
        ));
    match &s.copy_result {
        Some(Ok(())) => card = card.child(ui::status(p, "mcp-copied", "Client config copied")),
        Some(Err(error)) => card = card.child(ui::error(p, "mcp-error", error.clone())),
        None => {}
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_mode_labels_are_stable() {
        assert_eq!(control_mode(ControlMode::HumanControl), "Human control");
        assert_eq!(control_mode(ControlMode::UserTakeover), "User takeover");
    }

    #[test]
    fn copied_config_launches_the_window_in_the_stdio_session() {
        let exe = Path::new(r"C:\Program Files\LiSCA\lisca-rune.exe");
        let config = client_config(exe).expect("serialize client config");
        let value: serde_json::Value = serde_json::from_str(&config).expect("read client config");
        assert_eq!(
            value["mcpServers"]["lisca"],
            serde_json::json!({
                "type": "stdio", "command": exe, "args": ["--mcp", "--window"]
            })
        );
    }
}
