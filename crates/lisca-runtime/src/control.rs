//! Shared human/agent workspace control register.
//!
//! This is the transport-free port of the desktop control center: reads stay
//! concurrent, mutations are serialized per workspace, and an agent session
//! keeps ownership until the user takes over, pauses, or stops it. Every
//! operation carries explicit workspace and mutation metadata from the native
//! operation catalog, so no layer has to sniff HTTP routes to classify work.
//!
//! A [`ControlPermit`] is acquired before a mutation and released when it
//! finishes. Long-running crop/analysis starts keep their permit through
//! planning (`PendingRegistration`), register the scheduler task when it
//! exists, and release only when the task publishes a terminal state. A retry
//! takes a fresh permit generation around reactivation; cancellation remains a
//! safe control-plane exception and does not take a permit.
//!
//! Takeover, stop, and handback keep a long-running operation as a *pending
//! stop* instead of dropping it immediately. The previous owner's cooperative
//! step can still be writing after cancellation is requested, so the workspace
//! stays exclusive until the scheduler publishes a genuine terminal state. A
//! short mutation permit is still released immediately: it is synchronous and
//! has no cooperative write window.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};

/// Workspace key used for host-scoped mutations that are not tied to a folder
/// (for example label-free provider configuration).
pub const HOST_WORKSPACE: &str = "__lisca_host__";

/// Default agent label when a transport has not sent a client name.
pub const DEFAULT_AGENT_NAME: &str = "MCP agent";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ControlMode {
    HumanControl,
    AgentRunning,
    AgentPaused,
    UserTakeover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Actor {
    Human,
    Agent,
}

/// How an operation changes a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationKind {
    /// A short synchronous content mutation.
    Mutation,
    /// A crop task that owns the workspace until it is terminal.
    Crop,
    /// An analysis task that owns the workspace until it is terminal.
    Analysis,
}

impl OperationKind {
    pub const fn is_long_running(self) -> bool {
        matches!(self, Self::Crop | Self::Analysis)
    }
}

/// Lifecycle of an admitted long-running operation.
///
/// `PendingRegistration` covers the planning window before the scheduler task
/// exists. The terminal state is represented by the operation being released,
/// not by a stored phase.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationPhase {
    PendingRegistration,
    /// A retry generation has been admitted but the scheduler has not
    /// reactivated the task yet. The old task may still look terminal, so this
    /// phase is never released by the terminal probe.
    RetryPending,
    #[default]
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveOperation {
    pub request_id: String,
    pub kind: OperationKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Where the start is in its lifecycle. A pending-registration operation is
    /// still planning and is never released merely because no task exists yet.
    #[serde(default)]
    pub phase: OperationPhase,
    /// The scheduler task, once registration succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceControlStatus {
    pub workspace_path: String,
    pub mode: ControlMode,
    pub agent_name: Option<String>,
    pub operation: Option<ActiveOperation>,
    /// True while a takeover/stop/handback cancellation is still waiting for
    /// the cooperative writer to publish a terminal state. Readers can show
    /// this without taking the workspace.
    #[serde(default)]
    pub cancelling: bool,
    pub revision: u64,
}

/// Typed rejection from the control register. Carries the status that produced
/// it so a native caller can return the same 409 body as the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlError {
    WorkspaceBusy(Box<WorkspaceControlStatus>),
    AgentHasControl(Box<WorkspaceControlStatus>),
    AgentPaused(Box<WorkspaceControlStatus>),
    ControlWithUser(Box<WorkspaceControlStatus>),
}

impl ControlError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::WorkspaceBusy(_) => "workspace_busy",
            Self::AgentHasControl(_) => "agent_has_control",
            Self::AgentPaused(_) => "agent_paused",
            Self::ControlWithUser(_) => "control_with_user",
        }
    }

    pub fn status(&self) -> &WorkspaceControlStatus {
        match self {
            Self::WorkspaceBusy(status)
            | Self::AgentHasControl(status)
            | Self::AgentPaused(status)
            | Self::ControlWithUser(status) => status.as_ref(),
        }
    }

    pub fn message(&self) -> String {
        let status = self.status();
        let active = status.operation.as_ref();
        match self {
            Self::WorkspaceBusy(_) => format!(
                "{} is already {}.",
                active
                    .map(|operation| operation.label.clone())
                    .unwrap_or_else(|| "Another operation".to_string()),
                if status.mode == ControlMode::AgentRunning {
                    "being run by the agent"
                } else {
                    "in progress"
                }
            ),
            Self::AgentHasControl(_) => {
                "The agent controls this workspace. Choose Take over first.".to_string()
            }
            Self::AgentPaused(_) => {
                "The agent is paused. Choose Take over to edit this workspace.".to_string()
            }
            Self::ControlWithUser(_) => {
                "The user has control. Resume only after an explicit handback.".to_string()
            }
        }
    }
}

/// Permission to perform one mutation. Released by [`WorkspaceControl::finish`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlPermit {
    workspace_path: String,
    request_id: String,
    kind: OperationKind,
    actor: Actor,
    /// Bumped on every acquisition and every release. A stale watcher from an
    /// earlier attempt cannot release a newer permit that reuses a request id.
    generation: u64,
}

impl ControlPermit {
    pub fn workspace_path(&self) -> &str {
        &self.workspace_path
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub const fn kind(&self) -> OperationKind {
        self.kind
    }

    pub const fn actor(&self) -> Actor {
        self.actor
    }
}

/// Result of an authority transition, including the long-running operation the
/// host must cancel before control fully changes hands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlTransition {
    pub status: WorkspaceControlStatus,
    pub cancelled: Option<ActiveOperation>,
}

/// Result of publishing a start's scheduler task to the control register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationOutcome {
    /// The permit still owns the operation; the task is registered.
    Registered,
    /// A takeover/stop/handback arrived during planning. The caller must cancel
    /// the just-registered task and keep the permit until it is terminal.
    Cancelled,
    /// This permit is stale (a newer generation owns the workspace). The caller
    /// must not touch the task or release the newer permit.
    Lost,
}

#[derive(Debug, Clone)]
struct Entry {
    mode: ControlMode,
    agent_name: Option<String>,
    active: Option<ActiveOperation>,
    /// A long-running operation was cancelled by a transition but is retained
    /// until the scheduler reports it terminal.
    pending_stop: bool,
    /// Monotonic permit generation for this workspace entry.
    generation: u64,
    revision: u64,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            mode: ControlMode::HumanControl,
            agent_name: None,
            active: None,
            pending_stop: false,
            generation: 0,
            revision: 0,
        }
    }
}

/// Returns whether an admitted long-running operation has already reached a
/// terminal state. Installed by the runtime so admission can reconcile a stale
/// permit synchronously instead of waiting for the control watcher to wake.
///
/// `Unknown` means no scheduler task owns the request. For a manual permit it
/// is safe to release, but a start still in `PendingRegistration` is never
/// released on `Unknown`: it may be about to register its task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalState {
    Unknown,
    Pending,
    Terminal,
}

pub type TerminalProbe = Arc<dyn Fn(&ActiveOperation) -> TerminalState + Send + Sync>;

/// The process-wide register shared by the native runtime, Rune, and MCP.
#[derive(Clone, Default)]
pub struct WorkspaceControl {
    entries: Arc<Mutex<BTreeMap<String, Entry>>>,
    terminal_probe: Arc<Mutex<Option<TerminalProbe>>>,
}

impl WorkspaceControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// Install the runtime's terminal probe.
    ///
    /// Standalone registers (standalone control tests) leave this unset and
    /// behave exactly as before.
    pub fn set_terminal_probe(&self, probe: TerminalProbe) {
        *self
            .terminal_probe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(probe);
    }

    fn active_is_terminal(&self, active: &ActiveOperation) -> bool {
        self.active_terminal_state(active) == TerminalState::Terminal
    }

    fn active_terminal_state(&self, active: &ActiveOperation) -> TerminalState {
        let probe = self
            .terminal_probe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        probe
            .map(|probe| probe(active))
            .unwrap_or(TerminalState::Unknown)
    }

    /// Release an active long-running operation whose task is already terminal.
    ///
    /// This runs under the entry lock at admission/status time. It only releases
    /// on an explicit terminal task state; a start that is still planning has no
    /// task yet and stays busy. A terminal state is published by the scheduler
    /// after the last step handler returns, so release never precedes real
    /// writes.
    fn release_terminal_entry(&self, entry: &mut Entry) {
        let Some(active) = entry.active.clone() else {
            return;
        };
        // PendingRegistration and RetryPending have no authoritative running
        // task yet, so a probe reading must not drop them.
        if active.phase == OperationPhase::Running && self.active_is_terminal(&active) {
            entry.active = None;
            entry.pending_stop = false;
            entry.generation = entry.generation.wrapping_add(1);
            entry.revision += 1;
        }
    }

    fn check_actor(
        &self,
        workspace: &str,
        entry: &Entry,
        actor: Actor,
    ) -> Result<(), ControlError> {
        match (entry.mode, actor) {
            (ControlMode::AgentRunning, Actor::Human) => Err(ControlError::AgentHasControl(
                Box::new(status(workspace, entry)),
            )),
            (ControlMode::AgentPaused, Actor::Human) => Err(ControlError::AgentPaused(Box::new(
                status(workspace, entry),
            ))),
            (ControlMode::AgentPaused, Actor::Agent)
            | (ControlMode::UserTakeover, Actor::Agent) => Err(ControlError::ControlWithUser(
                Box::new(status(workspace, entry)),
            )),
            _ => Ok(()),
        }
    }

    fn apply_actor(&self, entry: &mut Entry, actor: Actor, agent_name: Option<String>) {
        if actor == Actor::Agent {
            entry.mode = ControlMode::AgentRunning;
            entry.agent_name = Some(
                agent_name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_AGENT_NAME.to_string()),
            );
        }
    }

    /// Acquire the one mutation permit for `workspace`.
    pub fn begin(
        &self,
        workspace: &str,
        actor: Actor,
        agent_name: Option<String>,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
    ) -> Result<ControlPermit, ControlError> {
        self.begin_with_phase(
            workspace,
            actor,
            agent_name,
            label,
            kind,
            request_id,
            OperationPhase::Running,
        )
    }

    /// Acquire the permit for a long-running start that is about to plan.
    ///
    /// Unlike [`Self::begin`], a pending registration is retained through
    /// takeover/stop even when no scheduler task exists yet.
    pub fn begin_start(
        &self,
        workspace: &str,
        actor: Actor,
        agent_name: Option<String>,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
    ) -> Result<ControlPermit, ControlError> {
        self.begin_with_phase(
            workspace,
            actor,
            agent_name,
            label,
            kind,
            request_id,
            OperationPhase::PendingRegistration,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_with_phase(
        &self,
        workspace: &str,
        actor: Actor,
        agent_name: Option<String>,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
        phase: OperationPhase,
    ) -> Result<ControlPermit, ControlError> {
        let workspace = normalize_workspace(workspace);
        let mut entries = self.lock();
        let entry = entries.entry(workspace.clone()).or_default();
        self.release_terminal_entry(entry);

        if entry.active.is_some() {
            return Err(ControlError::WorkspaceBusy(Box::new(status(
                &workspace, entry,
            ))));
        }
        self.check_actor(&workspace, entry, actor)?;
        self.apply_actor(entry, actor, agent_name);
        let request_id = request_id
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(new_request_id);
        entry.active = Some(ActiveOperation {
            request_id: request_id.clone(),
            kind,
            label: label.into(),
            detail: None,
            phase,
            task_id: None,
        });
        entry.pending_stop = false;
        entry.generation = entry.generation.wrapping_add(1);
        entry.revision += 1;
        Ok(ControlPermit {
            workspace_path: workspace,
            request_id,
            kind,
            actor,
            generation: entry.generation,
        })
    }

    /// Acquire a fresh permit generation for a retry of the same long-running
    /// operation.
    ///
    /// This supersedes the current permit even when the task is still running,
    /// so the retry transition (`terminal -> queued`) is covered by a new
    /// generation. The old watcher can no longer release it. A non-long-running
    /// operation or a different active operation is still busy, and a pending
    /// stop is never resurrected.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_retry(
        &self,
        workspace: &str,
        actor: Actor,
        agent_name: Option<String>,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
        task_id: &str,
    ) -> Result<ControlPermit, ControlError> {
        let workspace = normalize_workspace(workspace);
        let mut entries = self.lock();
        let entry = entries.entry(workspace.clone()).or_default();
        self.release_terminal_entry(entry);

        if entry.pending_stop {
            return Err(ControlError::WorkspaceBusy(Box::new(status(
                &workspace, entry,
            ))));
        }

        if let Some(active) = entry.active.clone() {
            if !(kind.is_long_running() && active.kind == kind) {
                return Err(ControlError::WorkspaceBusy(Box::new(status(
                    &workspace, entry,
                ))));
            }
            if let Some(request_id) = request_id
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                if active.request_id != request_id {
                    return Err(ControlError::WorkspaceBusy(Box::new(status(
                        &workspace, entry,
                    ))));
                }
            }
            self.check_actor(&workspace, entry, actor)?;
            self.apply_actor(entry, actor, agent_name);
            let active = entry.active.as_mut().expect("active operation exists");
            active.label = label.into();
            active.detail = None;
            active.phase = OperationPhase::RetryPending;
            active.task_id = Some(task_id.to_string());
            entry.pending_stop = false;
            entry.generation = entry.generation.wrapping_add(1);
            entry.revision += 1;
            return Ok(ControlPermit {
                workspace_path: workspace,
                request_id: active.request_id.clone(),
                kind,
                actor,
                generation: entry.generation,
            });
        }

        self.check_actor(&workspace, entry, actor)?;
        self.apply_actor(entry, actor, agent_name);
        let request_id = request_id
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(new_request_id);
        entry.active = Some(ActiveOperation {
            request_id: request_id.clone(),
            kind,
            label: label.into(),
            detail: None,
            phase: OperationPhase::RetryPending,
            task_id: Some(task_id.to_string()),
        });
        entry.pending_stop = false;
        entry.generation = entry.generation.wrapping_add(1);
        entry.revision += 1;
        Ok(ControlPermit {
            workspace_path: workspace,
            request_id,
            kind,
            actor,
            generation: entry.generation,
        })
    }

    /// Publish the scheduler task for an admitted start or retry.
    ///
    /// Returns [`RegistrationOutcome::Cancelled`] when a takeover/stop arrived
    /// during planning; the caller must cancel the task and keep the permit
    /// until it is terminal.
    pub fn mark_running(&self, permit: &ControlPermit, task_id: &str) -> RegistrationOutcome {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(&permit.workspace_path) else {
            return RegistrationOutcome::Lost;
        };
        if entry.generation != permit.generation {
            return RegistrationOutcome::Lost;
        }
        let Some(active) = entry.active.as_mut() else {
            return RegistrationOutcome::Lost;
        };
        if active.request_id != permit.request_id {
            return RegistrationOutcome::Lost;
        }
        if entry.pending_stop {
            return RegistrationOutcome::Cancelled;
        }
        active.phase = OperationPhase::Running;
        active.task_id = Some(task_id.to_string());
        entry.revision += 1;
        RegistrationOutcome::Registered
    }

    /// Whether planning may continue under the admitted permit.
    ///
    /// A missing/mismatched active operation means ownership was lost; a
    /// pending stop means a takeover/stop/handback is waiting for cancellation.
    pub fn planning_allowed(&self, workspace: &str, request_id: &str) -> bool {
        let workspace = normalize_workspace(workspace);
        let entries = self.lock();
        entries.get(&workspace).is_some_and(|entry| {
            !entry.pending_stop
                && entry
                    .active
                    .as_ref()
                    .is_some_and(|active| active.request_id == request_id)
        })
    }

    /// Mark a matching long-running operation as cancellation pending.
    ///
    /// Used by direct cancel calls that arrive while the start is still
    /// planning, before a task record exists to cancel.
    pub fn request_cancellation_anywhere(&self, request_id: &str) -> bool {
        let mut entries = self.lock();
        for entry in entries.values_mut() {
            if entry.active.as_ref().is_some_and(|active| {
                active.request_id == request_id && active.kind.is_long_running()
            }) {
                if !entry.pending_stop {
                    entry.pending_stop = true;
                    entry.revision += 1;
                }
                return true;
            }
        }
        false
    }

    /// The active request id for a workspace, when one exists.
    pub fn active_request_id(&self, workspace: &str) -> Option<String> {
        let workspace = normalize_workspace(workspace);
        self.lock()
            .get(&workspace)
            .and_then(|entry| entry.active.as_ref())
            .map(|active| active.request_id.clone())
    }

    /// Release the permit if it still owns the workspace.
    pub fn finish(&self, permit: &ControlPermit) {
        let mut entries = self.lock();
        if let Some(entry) = entries.get_mut(&permit.workspace_path) {
            if entry.generation == permit.generation
                && entry
                    .active
                    .as_ref()
                    .map(|active| active.request_id == permit.request_id)
                    .unwrap_or(false)
            {
                entry.active = None;
                entry.pending_stop = false;
                entry.generation = entry.generation.wrapping_add(1);
                entry.revision += 1;
            }
        }
    }

    pub fn update_detail(&self, permit: &ControlPermit, detail: Option<String>) {
        let mut entries = self.lock();
        if let Some(entry) = entries.get_mut(&permit.workspace_path) {
            if entry.generation != permit.generation {
                return;
            }
            if let Some(active) = entry
                .active
                .as_mut()
                .filter(|active| active.request_id == permit.request_id)
            {
                active.detail = detail;
            }
        }
    }

    /// Reject a mutation that would conflict without taking the permit.
    ///
    /// Reconciles a terminal long-running operation first, so a caller that
    /// observed a terminal task is not told the workspace is busy.
    pub fn check(&self, workspace: &str, actor: Actor) -> Result<(), ControlError> {
        let workspace = normalize_workspace(workspace);
        let mut entries = self.lock();
        let mut fallback = Entry::default();
        let entry = entries.get_mut(&workspace).unwrap_or(&mut fallback);
        self.release_terminal_entry(entry);
        if entry.active.is_some() {
            return Err(ControlError::WorkspaceBusy(Box::new(status(
                &workspace, entry,
            ))));
        }
        match (entry.mode, actor) {
            (ControlMode::AgentRunning, Actor::Human) => Err(ControlError::AgentHasControl(
                Box::new(status(&workspace, entry)),
            )),
            (ControlMode::AgentPaused, Actor::Human) => Err(ControlError::AgentPaused(Box::new(
                status(&workspace, entry),
            ))),
            (ControlMode::AgentPaused, Actor::Agent)
            | (ControlMode::UserTakeover, Actor::Agent) => Err(ControlError::ControlWithUser(
                Box::new(status(&workspace, entry)),
            )),
            _ => Ok(()),
        }
    }

    pub fn status(&self, workspace: &str) -> WorkspaceControlStatus {
        let workspace = normalize_workspace(workspace);
        let mut entries = self.lock();
        let mut fallback = Entry::default();
        let entry = entries.get_mut(&workspace).unwrap_or(&mut fallback);
        self.release_terminal_entry(entry);
        status(&workspace, entry)
    }

    pub fn list(&self) -> Vec<WorkspaceControlStatus> {
        let mut entries = self.lock();
        for entry in entries.values_mut() {
            self.release_terminal_entry(entry);
        }
        let mut sessions = entries
            .iter()
            // Keep a pending-stop crop/analysis visible even after stop returns
            // the session to human control: it is still cancelling.
            .filter(|(_, entry)| entry.mode != ControlMode::HumanControl || entry.active.is_some())
            .map(|(workspace, entry)| status(workspace, entry))
            .collect::<Vec<_>>();
        sessions.sort_by(|left, right| left.workspace_path.cmp(&right.workspace_path));
        sessions
    }

    pub fn pause(&self, workspace: &str) -> ControlTransition {
        self.transition(workspace, ControlMode::AgentPaused)
    }

    pub fn takeover(&self, workspace: &str) -> ControlTransition {
        self.transition(workspace, ControlMode::UserTakeover)
    }

    pub fn stop(&self, workspace: &str) -> ControlTransition {
        self.transition(workspace, ControlMode::HumanControl)
    }

    pub fn handback(&self, workspace: &str) -> ControlTransition {
        self.transition(workspace, ControlMode::AgentRunning)
    }

    fn transition(&self, workspace: &str, target: ControlMode) -> ControlTransition {
        let workspace = normalize_workspace(workspace);
        let mut entries = self.lock();
        let entry = entries.entry(workspace.clone()).or_default();
        // A task that already finished cannot be a pending stop.
        self.release_terminal_entry(entry);
        entry.mode = target;
        entry.revision += 1;
        // Takeover and stop cancel the active operation; pause keeps it alive
        // but blocks new mutations. Handback starts a fresh agent session.
        //
        // A long-running crop/analysis keeps its retained exclusion until the
        // scheduler publishes terminal after the final cooperative write. A
        // short mutation is released now; it has no asynchronous write window.
        let cancelled = if matches!(
            target,
            ControlMode::UserTakeover | ControlMode::HumanControl | ControlMode::AgentRunning
        ) {
            match entry.active.clone() {
                Some(active) if active.kind.is_long_running() => {
                    let terminal_state = if active.phase != OperationPhase::Running {
                        // A start that has been admitted but has not registered
                        // its task, or a retry awaiting reactivation, is not
                        // terminal. Retain the exclusion until the owning
                        // future aborts, registers, or reactivates.
                        TerminalState::Pending
                    } else {
                        self.active_terminal_state(&active)
                    };
                    match terminal_state {
                        // A cooperative writer is still live: retain exclusion
                        // until the scheduler publishes terminal.
                        TerminalState::Pending => {
                            entry.pending_stop = true;
                            Some(active)
                        }
                        // Unknown has no task to become terminal for a manual
                        // permit; release now rather than locking forever.
                        TerminalState::Unknown | TerminalState::Terminal => {
                            entry.active = None;
                            entry.pending_stop = false;
                            entry.generation = entry.generation.wrapping_add(1);
                            Some(active)
                        }
                    }
                }
                Some(active) => {
                    entry.active = None;
                    entry.pending_stop = false;
                    entry.generation = entry.generation.wrapping_add(1);
                    Some(active)
                }
                None => None,
            }
        } else {
            None
        };
        if target == ControlMode::HumanControl {
            entry.agent_name = None;
        }
        ControlTransition {
            status: status(&workspace, entry),
            cancelled,
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn status(workspace: &str, entry: &Entry) -> WorkspaceControlStatus {
    WorkspaceControlStatus {
        workspace_path: workspace.to_string(),
        mode: entry.mode,
        agent_name: entry.agent_name.clone(),
        operation: entry.active.clone(),
        cancelling: entry.pending_stop && entry.active.is_some(),
        revision: entry.revision,
    }
}

fn normalize_workspace(workspace: &str) -> String {
    if workspace == HOST_WORKSPACE {
        return HOST_WORKSPACE.to_string();
    }
    let slashed = workspace.trim().replace('\\', "/");
    let normalized = crate::normalize_workspace_path(&slashed);
    if normalized.is_empty() {
        slashed
    } else {
        normalized
    }
}

fn new_request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begin(control: &WorkspaceControl, actor: Actor) -> Result<ControlPermit, ControlError> {
        control.begin(
            "C:/data/demo",
            actor,
            (actor == Actor::Agent).then(|| "Claude Code".to_string()),
            "Testing",
            OperationKind::Mutation,
            None,
        )
    }

    #[test]
    fn agent_session_blocks_human_until_takeover_and_handback() {
        let control = WorkspaceControl::new();
        let first = begin(&control, Actor::Agent).expect("agent starts");
        assert!(begin(&control, Actor::Human).is_err());
        control.finish(&first);
        // Finishing one operation does not release the agent session.
        assert!(begin(&control, Actor::Human).is_err());

        let taken = control.takeover("C:/data/demo");
        assert_eq!(taken.status.mode, ControlMode::UserTakeover);
        let human = begin(&control, Actor::Human).expect("human takes control");
        assert!(begin(&control, Actor::Agent).is_err());
        control.finish(&human);
        control.handback("C:/data/demo");
        assert!(begin(&control, Actor::Agent).is_ok());
    }

    #[test]
    fn pause_blocks_agent_writes_and_stop_releases_the_workspace() {
        let control = WorkspaceControl::new();
        let first = begin(&control, Actor::Agent).expect("agent starts");
        control.finish(&first);
        let paused = control.pause("C:/data/demo");
        assert_eq!(paused.status.mode, ControlMode::AgentPaused);
        assert!(begin(&control, Actor::Agent).is_err());
        assert!(begin(&control, Actor::Human).is_err());
        let stopped = control.stop("C:/data/demo");
        assert_eq!(stopped.status.mode, ControlMode::HumanControl);
        assert!(begin(&control, Actor::Human).is_ok());
    }

    #[test]
    fn concurrent_mutation_is_rejected_with_workspace_busy() {
        let control = WorkspaceControl::new();
        let first = begin(&control, Actor::Agent).expect("agent starts");
        let second = begin(&control, Actor::Agent).expect_err("one writer");
        assert_eq!(second.code(), "workspace_busy");
        assert_eq!(second.status().operation, first_operation(&control));
        control.finish(&first);
        assert!(begin(&control, Actor::Agent).is_ok());
    }

    fn first_operation(control: &WorkspaceControl) -> Option<ActiveOperation> {
        control.status("C:/data/demo").operation
    }

    #[test]
    fn reads_stay_concurrent_with_an_active_mutation() {
        let control = WorkspaceControl::new();
        let permit = control
            .begin(
                "C:/data/demo",
                Actor::Agent,
                None,
                "Cropping Pos0",
                OperationKind::Crop,
                Some("crop-1".to_string()),
            )
            .expect("agent crop");
        // Reads do not call `begin` and therefore never block.
        assert_eq!(
            control.status("C:/data/demo").mode,
            ControlMode::AgentRunning
        );
        assert_eq!(control.list().len(), 1);
        assert_eq!(
            control.status("C:/data/other").mode,
            ControlMode::HumanControl
        );
        control.finish(&permit);
        assert!(control.status("C:/data/demo").operation.is_none());
    }

    #[test]
    fn takeover_reports_the_operation_to_cancel_and_retains_it_until_terminal() {
        let control = WorkspaceControl::new();
        // Simulate a live scheduler task that has not reached terminal yet.
        control.set_terminal_probe(Arc::new(|_| TerminalState::Pending));
        let permit = control
            .begin(
                "C:/data/demo",
                Actor::Agent,
                Some("agent".to_string()),
                "Running analysis",
                OperationKind::Analysis,
                Some("analysis-1".to_string()),
            )
            .expect("agent analysis");
        let transition = control.takeover("C:/data/demo");
        let cancelled = transition.cancelled.expect("cancelled operation");
        assert_eq!(cancelled.request_id, "analysis-1");
        assert_eq!(cancelled.kind, OperationKind::Analysis);
        // The operation is still retained: the cooperative analysis step may be
        // writing even though cancellation was requested.
        let status = control.status("C:/data/demo");
        assert_eq!(
            status.operation.as_ref().map(|op| op.request_id.as_str()),
            Some("analysis-1")
        );
        assert!(status.cancelling);
        assert!(matches!(
            begin(&control, Actor::Human),
            Err(ControlError::WorkspaceBusy(_))
        ));
        control.finish(&permit);
        assert!(control.status("C:/data/demo").operation.is_none());
    }

    #[tokio::test]
    async fn takeover_retains_a_long_running_permit_until_the_slow_writer_stops() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        use tokio::sync::Notify;

        let scheduler = crate::scheduler::TaskScheduler::new(crate::scheduler::SchedulerConfig {
            capacity: 1,
            history_cap: 10,
        })
        .expect("scheduler");
        let writing = Arc::new(Notify::new());
        let allow_finish = Arc::new(Notify::new());
        let wrote_after_cancel = Arc::new(AtomicBool::new(false));
        let step = {
            let writing = writing.clone();
            let allow_finish = allow_finish.clone();
            let wrote_after_cancel = wrote_after_cancel.clone();
            crate::scheduler::StepSpec::new("crop-roi/Pos1", 1, move |context| {
                let writing = writing.clone();
                let allow_finish = allow_finish.clone();
                let wrote_after_cancel = wrote_after_cancel.clone();
                async move {
                    while !context.is_cancellation_requested() {
                        tokio::task::yield_now().await;
                    }
                    // Cancellation is requested, but the cooperative crop is
                    // still performing its final write.
                    writing.notify_one();
                    allow_finish.notified().await;
                    wrote_after_cancel.store(true, Ordering::SeqCst);
                    Ok(())
                }
            })
        };
        let task = scheduler
            .submit(crate::scheduler::TaskSpec::new(
                "crop-roi",
                "C:/data/slow",
                true,
                vec![step],
            ))
            .expect("slow crop task");
        let task_id = task.task.task_id.clone();
        for _ in 0..1_000 {
            if scheduler
                .task(&task_id)
                .map(|detail| detail.task.status == crate::dto::TaskStatusV1::Running)
                .unwrap_or(false)
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            scheduler.task(&task_id).expect("task").task.status,
            crate::dto::TaskStatusV1::Running,
            "slow writer must be dispatched before cancellation"
        );

        let control = WorkspaceControl::new();
        let probe_scheduler = scheduler.clone();
        let probe_task = task_id.clone();
        control.set_terminal_probe(Arc::new(move |_| {
            match probe_scheduler
                .task(&probe_task)
                .map(|detail| detail.task.status.is_terminal())
            {
                Ok(true) => TerminalState::Terminal,
                Ok(false) => TerminalState::Pending,
                Err(_) => TerminalState::Unknown,
            }
        }));

        let _permit = control
            .begin(
                "C:/data/slow",
                Actor::Agent,
                Some("agent".to_string()),
                "Cropping Pos1",
                OperationKind::Crop,
                Some("crop-slow".to_string()),
            )
            .expect("agent crop permit");

        let takeover = control.takeover("C:/data/slow");
        assert_eq!(takeover.status.mode, ControlMode::UserTakeover);
        assert_eq!(
            takeover
                .cancelled
                .as_ref()
                .map(|operation| operation.request_id.as_str()),
            Some("crop-slow")
        );
        // The transition itself must not admit a competing writer.
        assert!(matches!(
            control.begin(
                "C:/data/slow",
                Actor::Human,
                None,
                "Competing metadata",
                OperationKind::Mutation,
                None
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        scheduler.cancel_task(&task_id).expect("cancel task");
        tokio::time::timeout(std::time::Duration::from_secs(2), writing.notified())
            .await
            .expect("slow writer reached its final write");
        // Cancellation is requested, not terminal; the final write has not run.
        assert!(!scheduler
            .task(&task_id)
            .expect("task")
            .task
            .status
            .is_terminal());
        assert!(matches!(
            control.begin(
                "C:/data/slow",
                Actor::Human,
                None,
                "Competing metadata",
                OperationKind::Mutation,
                None
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        // A handback during the pending stop also retains the exclusion.
        let handback = control.handback("C:/data/slow");
        assert!(handback.cancelled.is_some());
        assert!(matches!(
            control.begin(
                "C:/data/slow",
                Actor::Agent,
                Some("agent".to_string()),
                "Competing agent metadata",
                OperationKind::Mutation,
                None
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        allow_finish.notify_one();
        scheduler
            .wait_for_task_terminal(&task_id)
            .await
            .expect("terminal");
        assert!(wrote_after_cancel.load(Ordering::SeqCst));
        assert!(control.status("C:/data/slow").operation.is_none());
        // Only a genuine terminal release admits the next writer. Handback
        // left the session in agent mode, so stop it before a human write.
        control.stop("C:/data/slow");
        let next = control
            .begin(
                "C:/data/slow",
                Actor::Human,
                None,
                "Post-stop metadata",
                OperationKind::Mutation,
                None,
            )
            .expect("terminal crop releases the workspace");
        control.finish(&next);
        assert!(control.status("C:/data/slow").operation.is_none());
    }

    #[test]
    fn a_stale_permit_finish_cannot_clear_a_newer_attempt_with_the_same_request_id() {
        let control = WorkspaceControl::new();
        control.set_terminal_probe(Arc::new(|_| TerminalState::Pending));
        let first = control
            .begin(
                "C:/data/demo",
                Actor::Agent,
                Some("agent".to_string()),
                "Cropping",
                OperationKind::Crop,
                Some("crop-shared".to_string()),
            )
            .expect("first crop");
        control.finish(&first);

        // A retry reuses the crop request id so the terminal probe can resolve
        // the task. A stale watcher from the first attempt must not clear it.
        let second = control
            .begin(
                "C:/data/demo",
                Actor::Agent,
                Some("agent".to_string()),
                "Retrying crop Pos1",
                OperationKind::Crop,
                Some("crop-shared".to_string()),
            )
            .expect("retry crop");
        control.finish(&first);
        assert_eq!(
            control
                .status("C:/data/demo")
                .operation
                .as_ref()
                .map(|operation| operation.request_id.as_str()),
            Some("crop-shared")
        );
        control.finish(&second);
        assert!(control.status("C:/data/demo").operation.is_none());
    }

    #[test]
    fn workspace_paths_are_normalized() {
        let control = WorkspaceControl::new();
        let first = control
            .begin(
                "C:\\data\\demo\\",
                Actor::Agent,
                None,
                "Testing",
                OperationKind::Mutation,
                None,
            )
            .expect("first");
        assert!(begin(&control, Actor::Agent).is_err());
        control.finish(&first);
    }

    #[test]
    fn pending_registration_survives_takeover_stop_and_handback_until_aborted() {
        for transition in 0..3 {
            let control = WorkspaceControl::new();
            // Immediately after admission there is no scheduler task yet. This
            // is the planning window; Unknown must not release it.
            control.set_terminal_probe(Arc::new(|_| TerminalState::Unknown));
            let permit = control
                .begin_start(
                    "C:/data/planning",
                    Actor::Agent,
                    Some("agent".to_string()),
                    "Loading analysis",
                    OperationKind::Analysis,
                    Some("planning-1".to_string()),
                )
                .expect("admitted start");
            assert_eq!(
                control
                    .status("C:/data/planning")
                    .operation
                    .expect("active")
                    .phase,
                OperationPhase::PendingRegistration
            );

            let result = match transition {
                0 => control.takeover("C:/data/planning"),
                1 => control.stop("C:/data/planning"),
                _ => control.handback("C:/data/planning"),
            };
            assert_eq!(
                result
                    .cancelled
                    .as_ref()
                    .map(|operation| operation.request_id.as_str()),
                Some("planning-1")
            );
            let status = control.status("C:/data/planning");
            assert_eq!(
                status
                    .operation
                    .as_ref()
                    .map(|operation| operation.request_id.as_str()),
                Some("planning-1")
            );
            assert!(status.cancelling);
            assert!(!control.planning_allowed("C:/data/planning", "planning-1"));
            assert!(matches!(
                control.begin(
                    "C:/data/planning",
                    Actor::Agent,
                    Some("agent".to_string()),
                    "competing",
                    OperationKind::Mutation,
                    None
                ),
                Err(ControlError::WorkspaceBusy(_))
            ));

            // The start future registers its task only to discover the
            // cancellation; it must cancel the task rather than release first.
            assert_eq!(
                control.mark_running(&permit, "task-1"),
                RegistrationOutcome::Cancelled
            );
            control.finish(&permit);
            assert!(control.status("C:/data/planning").operation.is_none());
            assert!(!control.planning_allowed("C:/data/planning", "planning-1"));
        }
    }

    #[test]
    fn failed_planning_releases_a_pending_registration_without_leaking() {
        let control = WorkspaceControl::new();
        control.set_terminal_probe(Arc::new(|_| TerminalState::Unknown));
        let permit = control
            .begin_start(
                "C:/data/planning",
                Actor::Agent,
                Some("agent".to_string()),
                "Loading analysis",
                OperationKind::Analysis,
                Some("planning-1".to_string()),
            )
            .expect("admitted start");
        // The start future failed before registering a task.
        control.finish(&permit);
        assert!(control.status("C:/data/planning").operation.is_none());
        let next = control
            .begin(
                "C:/data/planning",
                Actor::Agent,
                Some("agent".to_string()),
                "retry start",
                OperationKind::Mutation,
                None,
            )
            .expect("failed planning released the workspace");
        control.finish(&next);
    }

    #[test]
    fn begin_retry_supersedes_one_generation_across_the_terminal_crossing() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };

        let control = WorkspaceControl::new();
        let terminal = Arc::new(AtomicBool::new(false));
        let probe_terminal = terminal.clone();
        control.set_terminal_probe(Arc::new(move |_| {
            if probe_terminal.load(Ordering::SeqCst) {
                TerminalState::Terminal
            } else {
                TerminalState::Pending
            }
        }));

        let first = control
            .begin(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "Cropping",
                OperationKind::Crop,
                Some("crop-1".to_string()),
            )
            .expect("first crop");
        // The task is not terminal when retry decides to acquire.
        let retry = control
            .begin_retry(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "Retrying crop Pos1",
                OperationKind::Crop,
                Some("crop-1".to_string()),
                "task-1",
            )
            .expect("retry generation");
        assert_eq!(
            control
                .status("C:/data/retry")
                .operation
                .expect("retry active")
                .task_id
                .as_deref(),
            Some("task-1")
        );

        // The task crosses to terminal after acquisition.
        terminal.store(true, Ordering::SeqCst);
        // The stale first watcher must not release the retry generation.
        control.finish(&first);
        assert!(control.status("C:/data/retry").operation.is_some());
        assert!(matches!(
            control.begin(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "competing",
                OperationKind::Mutation,
                None
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        control.finish(&retry);
        assert!(control.status("C:/data/retry").operation.is_none());
        assert!(control
            .begin(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "post retry",
                OperationKind::Mutation,
                None
            )
            .is_ok());
    }

    #[test]
    fn begin_retry_rejects_a_pending_stop_or_a_different_operation() {
        let control = WorkspaceControl::new();
        control.set_terminal_probe(Arc::new(|_| TerminalState::Pending));

        // A competing Mutation owns the workspace: retry must not steal it.
        let mutation = control
            .begin(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "Metadata",
                OperationKind::Mutation,
                None,
            )
            .expect("mutation");
        assert!(matches!(
            control.begin_retry(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "Retrying crop Pos1",
                OperationKind::Crop,
                Some("crop-1".to_string()),
                "task-1",
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));
        control.finish(&mutation);

        // A pending stop is never resurrected by a retry.
        let pending = control
            .begin(
                "C:/data/retry",
                Actor::Agent,
                Some("agent".to_string()),
                "Cropping",
                OperationKind::Crop,
                Some("crop-1".to_string()),
            )
            .expect("crop");
        control.takeover("C:/data/retry");
        assert!(matches!(
            control.begin_retry(
                "C:/data/retry",
                Actor::Human,
                None,
                "Retrying crop Pos1",
                OperationKind::Crop,
                Some("crop-1".to_string()),
                "task-1",
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));
        assert!(control.status("C:/data/retry").cancelling);
        control.finish(&pending);
    }

    #[test]
    fn terminal_probe_releases_a_stale_long_running_permit_at_admission() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };

        let control = WorkspaceControl::new();
        let terminal = Arc::new(AtomicBool::new(false));
        let probe_terminal = terminal.clone();
        control.set_terminal_probe(Arc::new(move |active| {
            // Only long-running work is reconciled; a short mutation probe would
            // treat an in-flight write as busy.
            assert!(active.kind.is_long_running());
            if probe_terminal.load(Ordering::SeqCst) {
                TerminalState::Terminal
            } else {
                TerminalState::Pending
            }
        }));

        let stale = control
            .begin(
                "C:/data/demo",
                Actor::Agent,
                Some("agent".to_string()),
                "Cropping",
                OperationKind::Crop,
                Some("crop-1".to_string()),
            )
            .expect("crop permit");
        assert!(matches!(
            begin(&control, Actor::Agent),
            Err(ControlError::WorkspaceBusy(_))
        ));

        // The scheduler has published terminal, but the control watcher has not
        // necessarily run yet. Status and admission reconcile synchronously.
        terminal.store(true, Ordering::SeqCst);
        assert!(control.status("C:/data/demo").operation.is_none());
        assert!(control.check("C:/data/demo", Actor::Agent).is_ok());
        let next = begin(&control, Actor::Agent).expect("admission after terminal");
        control.finish(&next);

        // A stale permit finishing late cannot clear the newer operation.
        control.finish(&stale);
        assert!(control.status("C:/data/demo").operation.is_none());
    }
}
