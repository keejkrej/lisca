//! Human/agent workspace control and the opt-in loopback MCP listener.
//!
//! One [`ControlHost`] wraps the window's existing `Arc<NativeRuntime>`; the GUI
//! and the MCP server therefore read and mutate exactly the same runtime and
//! `WorkspaceControl`. Rune edits use the native actor-aware methods in
//! `NativeInterface` (which register `Actor::Human`), while MCP tool calls enter
//! through `ControlHost::call_tool` as `Actor::Agent`.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rune::tok::{space, type_};
use rune::{col, row, text, text_input, El, TextEdit, Tx};

use lisca_control::{
    ControlHost, ControlMode, ControlTransition, McpConfig, McpServer, McpStatus, OperationKind,
    WorkspaceControlStatus,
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
    pub fn new(core: Arc<NativeRuntime>, mcp_config_path: Option<PathBuf>) -> Self {
        let host = Arc::new(ControlHost::new(core));
        let mcp = McpState::new(host.clone(), mcp_config_path);
        Self {
            host,
            current: None,
            sessions: Vec::new(),
            error: None,
            last_action: None,
            active_since: None,
            mcp,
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

    pub fn shutdown(&mut self) {
        self.mcp.shutdown();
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

/// One opt-in loopback MCP server over the shared `ControlHost`.
pub struct McpState {
    pub host: Arc<ControlHost>,
    pub server: Option<McpServer>,
    pub status: Option<McpStatus>,
    pub error: Option<String>,
    pub config_path: Option<PathBuf>,
    pub enabled: bool,
    pub port: TextEdit,
    pub token: TextEdit,
    pub reveal_token: bool,
    last_copy: Option<String>,
    token_regen: bool,
}

impl McpState {
    pub fn new(host: Arc<ControlHost>, config_path: Option<PathBuf>) -> Self {
        let persisted = config_path
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<McpConfig>(&bytes).ok())
            .unwrap_or_default();
        let server = McpServer::new(host.clone(), persisted.clone(), config_path.clone());
        server.restore();
        let status = server.status();
        if status.enabled {
            if let Some(path) = &config_path {
                let config = McpConfig {
                    enabled: true,
                    port: persisted.port,
                    token: status.token.clone(),
                };
                let _ = write_mcp_config(path, &config);
            }
        }
        let error = status.error.clone();
        Self {
            host,
            server: Some(server),
            enabled: status.enabled,
            port: TextEdit::new(persisted.port.to_string()),
            token: TextEdit::new(""),
            reveal_token: false,
            last_copy: None,
            token_regen: false,
            status: Some(status),
            error,
            config_path,
        }
    }

    pub fn refresh(&mut self) -> bool {
        let Some(server) = &self.server else {
            return false;
        };
        let status = server.status();
        let changed = self.status.as_ref() != Some(&status);
        self.enabled = status.enabled;
        self.error = status.error.clone();
        self.status = Some(status);
        changed
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.apply();
    }

    pub fn apply(&mut self) {
        let port = match self.port.text.trim().parse::<u16>() {
            Ok(port) => port,
            Err(_) => {
                self.error = Some("MCP port must be a number from 0 to 65535.".to_string());
                return;
            }
        };
        let current_token = self
            .status
            .as_ref()
            .map(|status| status.token.clone())
            .unwrap_or_default();
        let typed = self.token.text.trim().to_string();
        let token = if self.token_regen {
            String::new()
        } else if typed.is_empty() {
            current_token
        } else {
            typed
        };
        let config = McpConfig {
            enabled: self.enabled,
            port,
            token,
        };
        if let Some(path) = &self.config_path {
            if let Err(error) = write_mcp_config(path, &config) {
                self.error = Some(error);
                return;
            }
        }
        // Stop and join the previous listener before binding a new port.
        if let Some(server) = self.server.take() {
            // `stop` leaves the persisted opt-in/port/token untouched; the new
            // server is about to own the same config file.
            server.stop();
            drop(server);
        }
        let server = McpServer::new(self.host.clone(), config.clone(), self.config_path.clone());
        let started = server.set_enabled(config.enabled);
        self.status = Some(server.status());
        self.error = started.err();
        self.enabled = self
            .status
            .as_ref()
            .map(|status| status.enabled)
            .unwrap_or(false);
        self.token = TextEdit::new("");
        self.token_regen = false;
        self.last_copy = None;
        self.server = Some(server);
    }

    pub fn regenerate_token(&mut self) {
        self.token_regen = true;
        self.token = TextEdit::new("");
        self.apply();
    }

    pub fn copy_client_config(&mut self, tx: &mut Tx) {
        let Some(status) = &self.status else {
            self.error = Some("The MCP listener has no status yet.".to_string());
            return;
        };
        let config = serde_json::json!({
            "mcpServers": {
                "lisca": {
                    "type": "http",
                    "url": status.url,
                    "headers": { "Authorization": format!("Bearer {}", status.token) }
                }
            }
        });
        tx.copy(serde_json::to_string_pretty(&config).unwrap_or_default());
        self.last_copy = Some("Client config copied".to_string());
    }

    pub fn shutdown(&mut self) {
        if let Some(server) = self.server.take() {
            // Keep the persisted opt-in so a user's enabled listener comes back
            // on the next launch; only the current thread/port is released.
            server.stop();
            drop(server);
        }
        self.status = None;
    }
}

fn write_mcp_config(path: &Path, config: &McpConfig) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|error| format!("could not serialize MCP settings: {error}"))?;
    write_private_file(path, &bytes)
}

/// Persist MCP preferences so the bearer token is owner-only on Unix. Windows
/// has no POSIX mode bits; the file is still written there through the same
/// call so this never becomes a Unix-only feature.
#[cfg(unix)]
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("could not secure {}: {error}", parent.display()))?;
    }
    // Tighten a pre-existing file before truncating it so the token is never
    // exposed under the process umask.
    if path.exists() {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("could not secure {}: {error}", path.display()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("could not secure {}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))?;
    file.flush()
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    std::fs::write(path, bytes)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))
}

pub fn control_card(s: &ControlState, p: Paint, workspace: Option<&str>) -> El {
    let mut card = ui::card(p, "control-card")
        .child(ui::heading(p, "Workspace control"))
        .child(ui::dim(
            p,
            "Rune edits run as Actor::Human through the same control register MCP tools use. An agent session can be paused, taken over, handed back, or stopped here.",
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
    let status = s.status.as_ref();
    let mut card = ui::card(p, "mcp-card")
        .child(ui::heading(p, "MCP loopback"))
        .child(ui::dim(
            p,
            "Off by default. The listener binds only 127.0.0.1 and requires its bearer token; no workspace files are exposed by a generic route.",
        ));
    card = card
        .child(ui::field_row(
            p,
            "State",
            match status {
                Some(status) if status.running => format!("running · {} tools", status.tool_count),
                Some(_) => "stopped".to_string(),
                None => "not created".to_string(),
            },
        ))
        .child(ui::field_row(
            p,
            "URL",
            status
                .map(|status| status.url.clone())
                .unwrap_or_else(|| "—".to_string()),
        ))
        .child(ui::field_row(
            p,
            "Catalog",
            status
                .map(|status| format!("v{}", status.catalog_version))
                .unwrap_or_else(|| "—".to_string()),
        ))
        .child(ui::field_row(
            p,
            "Settings file",
            s.config_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "in-memory only (no app config folder)".to_string()),
        ));

    card = card.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                true,
                ui::button(p, "mcp-enable", "Enable MCP", true, true),
                |s, _| s.enable_mcp(),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "mcp-disable", "Disable MCP", true, false),
                |s, _| s.disable_mcp(),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "mcp-regenerate", "Regenerate token", true, false),
                |s, _| s.regenerate_mcp_token(),
            )),
    );

    card = card.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(
                text_input(&s.port, type_::BODY.mono())
                    .key("mcp-port")
                    .label("Loopback port (0 = ephemeral)")
                    .single_line()
                    .w(140.0)
                    .padding(space::S2)
                    .radius(6.0)
                    .fill(p.t.bg)
                    .border(1.0, p.t.card_border)
                    .on_edit(|s: &mut crate::Desktop| &mut s.control.mcp.port),
            )
            .child(ui::press_if(
                true,
                ui::button(p, "mcp-apply", "Apply port / token", true, false),
                |s, _| s.apply_mcp_settings(),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "mcp-copy", "Copy client config", true, false),
                |s, tx| s.copy_mcp_config(tx),
            )),
    );
    card = card.child(
        text_input(&s.token, type_::BODY.mono())
            .key("mcp-token")
            .label("Bearer token override")
            .secure()
            .single_line()
            .w_full()
            .padding(space::S2)
            .radius(6.0)
            .fill(p.t.bg)
            .border(1.0, p.t.card_border)
            .on_edit(|s: &mut crate::Desktop| &mut s.control.mcp.token),
    );
    if let Some(status) = status {
        let token = if s.reveal_token {
            status.token.clone()
        } else {
            "••••••••••••••••••••••••".to_string()
        };
        card = card
            .child(ui::field_row(p, "Bearer token", token))
            .child(
                row().w_full().gap(space::S2)
                    .child(ui::press_if(
                        true,
                        ui::button(
                            p,
                            "mcp-reveal",
                            if s.reveal_token { "Hide token" } else { "Reveal token" },
                            true,
                            false,
                        ),
                        |s, _| s.toggle_mcp_token(),
                    ))
                    .child(ui::dim(
                        p,
                        "The token is persisted only in the app config file, never in a workspace or ordinary log.",
                    )),
            )
            .child(ui::status(
                p,
                "mcp-auth",
                format!(
                    "Authorization: Bearer {}",
                    if s.reveal_token { status.token.as_str() } else { "<hidden>" }
                ),
            ));
    }
    if let Some(copy) = &s.last_copy {
        card = card.child(ui::status(p, "mcp-copied", copy.clone()));
    }
    if let Some(error) = &s.error {
        card = card.child(ui::error(p, "mcp-error", error.clone()));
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
    fn mcp_defaults_are_off_and_tokens_are_not_hydrated_into_the_editor() {
        let core = Arc::new(NativeRuntime::try_new().expect("runtime"));
        let state = McpState::new(Arc::new(ControlHost::new(core)), None);
        let status = state.status.as_ref().expect("status");
        assert!(!status.enabled);
        assert!(!status.running);
        assert!(status.token.len() >= 64);
        assert!(state.token.text.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn mcp_settings_file_and_parent_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp");
        let path = temp.path().join("app-config").join("mcp.json");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("config dir");
        std::fs::write(&path, b"{}").expect("seed config");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .expect("loosen seed");

        write_mcp_config(&path, &McpConfig::default()).expect("write config");

        let file = std::fs::metadata(&path).expect("file metadata");
        let file_mode = file.permissions().mode();
        assert!(file.file_type().is_file());
        assert_eq!(file_mode & 0o170000, 0o100000, "regular file type bits");
        assert_eq!(file_mode & 0o777, 0o600, "owner-only file mode");

        let dir = std::fs::metadata(path.parent().expect("parent")).expect("dir metadata");
        let dir_mode = dir.permissions().mode();
        assert!(dir.file_type().is_dir());
        assert_eq!(dir_mode & 0o170000, 0o040000, "directory type bits");
        assert_eq!(dir_mode & 0o777, 0o700, "owner-only directory mode");
    }
}
