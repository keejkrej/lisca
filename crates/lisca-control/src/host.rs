//! The trusted native host gate behind every control and MCP operation.

use std::sync::Arc;

use lisca_native::{NativeInterface, NativeRuntime};
use lisca_runtime::{
    control::{Actor, HOST_WORKSPACE},
    OperationKind, RetryError,
};
use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    catalog::{
        detect, parse_tool, save_bbox_input, tool_descriptors, ControlOperation, ToolDescriptor,
        CATALOG_VERSION,
    },
    error::ControlFailure,
};

/// One shared native runtime plus its operation catalog.
#[derive(Clone)]
pub struct ControlHost {
    runtime: Arc<NativeRuntime>,
}

impl ControlHost {
    pub fn new(runtime: Arc<NativeRuntime>) -> Self {
        Self { runtime }
    }

    /// The process-wide native host, the same one NAPI and Rune attach to.
    pub fn shared() -> Arc<Self> {
        Arc::new(Self::new(NativeRuntime::shared()))
    }

    pub fn runtime(&self) -> &Arc<NativeRuntime> {
        &self.runtime
    }

    pub fn tools(&self) -> Vec<ToolDescriptor> {
        tool_descriptors()
    }

    pub fn tool_count(&self) -> usize {
        tool_descriptors().len()
    }

    /// Parse and execute a typed operation.
    ///
    /// Long-running starts use exactly one permit: this host takes it and hands
    /// it to the runtime, which releases it when the task is terminal. There is
    /// deliberately no precheck followed by a second acquisition; a concurrent
    /// loser therefore receives the same typed 409 control status as any other
    /// permit rejection.
    pub fn execute(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        operation: ControlOperation,
    ) -> Result<Value, ControlFailure> {
        let runtime = &self.runtime;
        if operation.gated_by_host() {
            return self.execute_host_gated(actor, agent_name, operation);
        }
        if operation.requires_permit() {
            let control = control(runtime)?;
            let workspace = operation.workspace().unwrap_or(HOST_WORKSPACE);
            let permit = control
                .begin(
                    workspace,
                    actor,
                    agent_name.map(str::to_string),
                    operation.label(),
                    operation.kind(),
                    operation.request_id(),
                )
                .map_err(ControlFailure::from_control)?;
            let result = self.execute_without_gate(actor, agent_name, operation);
            control.finish(&permit);
            return result;
        }
        self.execute_without_gate(actor, agent_name, operation)
    }

    /// The one authoritative gate for crop/analysis starts.
    ///
    /// The host acquires the permit, runs the runtime's ungated start, and hands
    /// the permit back to the runtime to hold until the task is terminal. A
    /// failed start releases it immediately.
    fn execute_host_gated(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        operation: ControlOperation,
    ) -> Result<Value, ControlFailure> {
        let runtime = &self.runtime;
        let runtime_host = runtime.runtime_host().ok_or_else(host_unavailable)?;
        let control = control(runtime)?;
        let workspace = operation.workspace().unwrap_or(HOST_WORKSPACE);
        let permit = control
            .begin_start(
                workspace,
                actor,
                agent_name.map(str::to_string),
                operation.label(),
                operation.kind(),
                operation.request_id(),
            )
            .map_err(ControlFailure::from_control)?;

        match operation {
            ControlOperation::CropStart(request) => {
                match runtime_host.start_crop_ungated_blocking(request) {
                    Ok(result) => {
                        runtime_host.hold_control_until_crop_terminal(permit, &result.request_id);
                        to_value(result)
                    }
                    Err(error) => {
                        control.finish(&permit);
                        Err(ControlFailure::from_runtime(error))
                    }
                }
            }
            ControlOperation::AnalysisStart(request) => {
                match runtime_host.start_analysis_ungated_blocking(request) {
                    Ok(progress) => {
                        runtime_host
                            .hold_control_until_analysis_terminal(permit, &progress.request_id);
                        to_value(progress)
                    }
                    Err(error) => {
                        control.finish(&permit);
                        Err(ControlFailure::from_runtime(error))
                    }
                }
            }
            _ => {
                control.finish(&permit);
                Err(ControlFailure::internal(
                    "gated operation is not a long-running start",
                ))
            }
        }
    }

    fn execute_without_gate(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        operation: ControlOperation,
    ) -> Result<Value, ControlFailure> {
        let runtime = &self.runtime;
        match operation {
            ControlOperation::WorkspaceStatus(request) => to_value(
                runtime
                    .open_workspace(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::ControlStatus => {
                let control = control(runtime)?;
                to_value(control.list())
            }
            ControlOperation::ControlPause(request) => {
                control_transition(runtime, &request.workspace, ControlTarget::Pause)
            }
            ControlOperation::ControlTakeover(request) => {
                control_transition(runtime, &request.workspace, ControlTarget::Takeover)
            }
            ControlOperation::ControlHandback(request) => {
                control_transition(runtime, &request.workspace, ControlTarget::Handback)
            }
            ControlOperation::ControlStop(request) => {
                control_transition(runtime, &request.workspace, ControlTarget::Stop)
            }
            ControlOperation::AssayRead(request) => to_value(
                runtime
                    .read_assay(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AssaySave(input) => to_value(
                runtime
                    .backend()
                    .save_assay(input)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AlignLoadState(request) => to_value(
                runtime
                    .load_align_state(&request.workspace, request.pos)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AlignDetect(request) => {
                let detection = detect(runtime, &request)?;
                let save = if request.apply {
                    let input = save_bbox_input(&request.workspace, request.pos, &detection);
                    Some(
                        runtime
                            .backend()
                            .save_bbox(input)
                            .map_err(ControlFailure::from_native)?,
                    )
                } else {
                    None
                };
                Ok(json!({
                    "pos": request.pos,
                    "grid": detection,
                    "saved": request.apply,
                    "save": save,
                }))
            }
            ControlOperation::AlignSaveBbox(input) => to_value(
                runtime
                    .backend()
                    .save_bbox(input)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::CropInspect(input) => to_value(
                runtime
                    .inspect_crop_position(input)
                    .map_err(ControlFailure::from_native)?,
            ),
            // Reached only from `execute`, which already took the one permit
            // for a gated start. Never acquire a second permit here.
            ControlOperation::CropStart(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .start_crop_ungated_blocking(request)
                    .map_err(ControlFailure::from_runtime)?,
            ),
            ControlOperation::CropProgress(request) => to_value(
                runtime
                    .crop_progress(&request.request_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::CropLatest(request) => to_value(
                runtime
                    .crop_latest(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::CropCancel(request) => to_value(
                runtime
                    .cancel_crop(&request.request_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::CropRetryPosition(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .retry_crop_position_as(
                        actor,
                        agent_name,
                        &request.request_id,
                        request.position,
                    )
                    .map_err(retry_failure)?,
            ),
            ControlOperation::AnalysisStart(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .start_analysis_ungated_blocking(request)
                    .map_err(ControlFailure::from_runtime)?,
            ),
            ControlOperation::AnalysisProgress(request) => to_value(
                runtime
                    .analysis_progress(&request.request_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnalysisLatest(request) => to_value(
                runtime
                    .analysis_latest(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnalysisResults(request) => to_value(
                runtime
                    .analysis_results(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnalysisManifest(request) => to_value(
                runtime
                    .analysis_run_manifest(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnalysisCancel(request) => to_value(
                runtime
                    .cancel_analysis(&request.request_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::LabelsList(request) => to_value(
                runtime
                    .list_annotation_labels(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::LabelsSave(request) => to_value(
                runtime
                    .backend()
                    .save_annotation_labels(&request.workspace, request.labels)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnnotationLoad(request) => to_value(
                runtime
                    .load_roi_annotation(&request.workspace, request.frame)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::AnnotationSave(input) => to_value(
                runtime
                    .backend()
                    .save_roi_annotation(input)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::RoiWorkspaceScan(request) => to_value(
                runtime
                    .scan_roi_workspace(&request.workspace)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::SmartSegment(input) => to_value(
                runtime
                    .smart_segment(input)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::TaskList => {
                to_value(runtime.list_tasks().map_err(ControlFailure::from_native)?)
            }
            ControlOperation::TaskGet(request) => to_value(
                runtime
                    .task(&request.task_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::TaskCancel(request) => to_value(
                runtime
                    .cancel_task(&request.task_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::TaskDismiss(request) => to_value(
                runtime
                    .dismiss_task(&request.task_id)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::TaskRetryStep(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .retry_step_as(actor, agent_name, &request.step_id)
                    .map_err(retry_failure)?,
            ),
            ControlOperation::InferenceHealth => to_value(
                runtime
                    .inference_health()
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::InferenceConfigure(config) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .configure_inference_blocking(config)
                    .map_err(ControlFailure::from_runtime)?,
            ),
            ControlOperation::InferenceReferencesList(query) => to_value(
                runtime
                    .list_reference_sets(query)
                    .map_err(ControlFailure::from_native)?,
            ),
            ControlOperation::InferenceReferencesBuild(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .build_references_blocking(request)
                    .map_err(ControlFailure::from_runtime)?,
            ),
            ControlOperation::InferenceClassify(request) => to_value(
                runtime
                    .runtime_host()
                    .ok_or_else(host_unavailable)?
                    .classify_blocking(request)
                    .map_err(ControlFailure::from_runtime)?,
            ),
        }
    }

    /// Parse an MCP tool call's arguments and execute it as an agent.
    pub fn call_tool(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ControlFailure> {
        let operation = parse_tool(name, arguments)?;
        self.execute(actor, agent_name, operation)
    }

    /// Secret-free health for the loopback listener.
    pub fn health(&self) -> Value {
        json!({
            "status": "ok",
            "product": "lisca",
            "version": env!("CARGO_PKG_VERSION"),
            "catalogVersion": CATALOG_VERSION,
            "toolCount": self.tool_count(),
        })
    }

    /// Secret-free status for the loopback listener.
    pub fn status(&self) -> Value {
        json!({
            "enabled": true,
            "running": true,
            "catalogVersion": CATALOG_VERSION,
            "toolCount": self.tool_count(),
            "sessions": control(&self.runtime).map(|control| control.list()).unwrap_or_default(),
        })
    }
}

fn control(
    runtime: &NativeRuntime,
) -> Result<&Arc<lisca_runtime::WorkspaceControl>, ControlFailure> {
    runtime
        .control()
        .ok_or_else(|| ControlFailure::unavailable("the lisca-runtime host is not attached"))
}

enum ControlTarget {
    Pause,
    Takeover,
    Handback,
    Stop,
}

fn control_transition(
    runtime: &NativeRuntime,
    workspace: &str,
    target: ControlTarget,
) -> Result<Value, ControlFailure> {
    let control = control(runtime)?;
    let transition = match target {
        ControlTarget::Pause => control.pause(workspace),
        ControlTarget::Takeover => control.takeover(workspace),
        ControlTarget::Handback => control.handback(workspace),
        ControlTarget::Stop => control.stop(workspace),
    };
    if let Some(active) = &transition.cancelled {
        match active.kind {
            OperationKind::Crop => {
                let _ = runtime.cancel_crop(&active.request_id);
            }
            OperationKind::Analysis => {
                let _ = runtime.cancel_analysis(&active.request_id);
            }
            OperationKind::Mutation => {}
        }
    }
    to_value(&transition.status)
}

fn to_value<T: Serialize>(value: T) -> Result<Value, ControlFailure> {
    serde_json::to_value(value)
        .map_err(|error| ControlFailure::internal(format!("failed to serialize result: {error}")))
}

fn host_unavailable() -> ControlFailure {
    ControlFailure::unavailable("the lisca-runtime host is not attached")
}

fn retry_failure(error: RetryError) -> ControlFailure {
    match error {
        RetryError::Control(error) => ControlFailure::from_control(error),
        RetryError::Runtime(error) => ControlFailure::from_runtime(error),
    }
}
