//! Versioned native operation catalog.
//!
//! Every operation is a typed request enum built from the existing native DTOs.
//! The catalog carries explicit workspace and mutation metadata; no layer sniffs
//! HTTP routes or the generated OpenAPI document. Tool descriptors are manual,
//! hand-written JSON Schema for the loopback MCP transport.
//!
//! Retired product tools are listed in [`RETIRED_TOOLS`] with the reason they
//! are gone. They are not silently dropped from the MCP surface.

use lisca_native::{
    AnnotationLabelV2, CropPositionInputV2, DetectGridOptionsV1, DetectGridResultV2, GridShapeV1,
    GridStateV2, NativeInterface, NativeRuntime, PatternCoordV2, RoiFrameIndexV2, SaveAssayInputV2,
    SaveBboxInputV2, SaveRoiAnnotationInputV2, SavedAlignStateV2, SmartSegmentInputV2,
    SourceDescriptorV1, INTERFACE_VERSION,
};
use lisca_runtime::{control::HOST_WORKSPACE, dto as rt, OperationKind};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ControlFailure;

/// Version of the native operation catalog and its MCP tool schema.
pub const CATALOG_VERSION: u32 = 1;

/// MCP protocol version this listener speaks.
pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// Product tools that are deliberately retired in the native host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetiredTool {
    pub name: &'static str,
    pub reason: &'static str,
}

/// The explicit retirement list. A caller gets a named error instead of a
/// generic "unknown tool" so the removal is visible in the catalog change.
pub const RETIRED_TOOLS: &[RetiredTool] = &[
    RetiredTool {
        name: "product",
        reason: "Generic product metadata was never a workspace operation; use server_status or workspace_status.",
    },
    RetiredTool {
        name: "memory_save",
        reason: "Agent memory is not a LiSCA workspace operation and is not exposed by the native host.",
    },
    RetiredTool {
        name: "memory_search",
        reason: "Agent memory is not a LiSCA workspace operation and is not exposed by the native host.",
    },
];

// ---------------------------------------------------------------------------
// Typed requests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRequest {
    pub workspace: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePosRequest {
    pub workspace: String,
    pub pos: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRequest {
    pub task_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepRequest {
    pub step_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelsSaveRequest {
    pub workspace: String,
    pub labels: Vec<AnnotationLabelV2>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationLoadRequest {
    pub workspace: String,
    pub frame: RoiFrameIndexV2,
}

/// `cli_align`-compatible auto-detect request.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignDetectRequest {
    pub workspace: String,
    pub pos: u32,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub channel: Option<u32>,
    #[serde(default)]
    pub time: Option<u32>,
    #[serde(default)]
    pub z: Option<u32>,
    #[serde(default)]
    pub shape: Option<GridShapeV1>,
    #[serde(default)]
    pub pattern_size: Option<f64>,
    #[serde(default)]
    pub min_spacing: Option<f64>,
    #[serde(default)]
    pub max_spacing: Option<f64>,
    #[serde(default)]
    pub apply: bool,
}

// ---------------------------------------------------------------------------
// Operation enum
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum ControlOperation {
    WorkspaceStatus(WorkspaceRequest),
    ControlStatus,
    ControlPause(WorkspaceRequest),
    ControlTakeover(WorkspaceRequest),
    ControlHandback(WorkspaceRequest),
    ControlStop(WorkspaceRequest),
    AssayRead(WorkspaceRequest),
    AssaySave(SaveAssayInputV2),
    AlignLoadState(WorkspacePosRequest),
    AlignDetect(AlignDetectRequest),
    AlignSaveBbox(SaveBboxInputV2),
    CropInspect(CropPositionInputV2),
    CropStart(rt::CropRequestV1),
    CropProgress(JobRequest),
    CropLatest(WorkspaceRequest),
    CropCancel(JobRequest),
    CropRetryPosition(rt::RetryCropPositionRequestV1),
    AnalysisStart(rt::AnalysisStartRequestV1),
    AnalysisProgress(JobRequest),
    AnalysisLatest(WorkspaceRequest),
    AnalysisResults(WorkspaceRequest),
    AnalysisManifest(WorkspaceRequest),
    AnalysisCancel(JobRequest),
    LabelsList(WorkspaceRequest),
    LabelsSave(LabelsSaveRequest),
    AnnotationLoad(AnnotationLoadRequest),
    AnnotationSave(SaveRoiAnnotationInputV2),
    RoiWorkspaceScan(WorkspaceRequest),
    SmartSegment(SmartSegmentInputV2),
    TaskList,
    TaskGet(TaskRequest),
    TaskCancel(TaskRequest),
    TaskDismiss(TaskRequest),
    TaskRetryStep(StepRequest),
    InferenceHealth,
    InferenceConfigure(rt::InferenceConfigV1),
    InferenceReferencesList(rt::ReferenceSetsQueryV1),
    InferenceReferencesBuild(rt::BuildReferencesRequestV1),
    InferenceClassify(rt::ClassifyRequestV1),
}

impl ControlOperation {
    pub const fn name(&self) -> &'static str {
        match self {
            Self::WorkspaceStatus(_) => "workspace_status",
            Self::ControlStatus => "control_status",
            Self::ControlPause(_) => "control_pause",
            Self::ControlTakeover(_) => "control_takeover",
            Self::ControlHandback(_) => "control_handback",
            Self::ControlStop(_) => "control_stop",
            Self::AssayRead(_) => "assay_read",
            Self::AssaySave(_) => "assay_save",
            Self::AlignLoadState(_) => "align_load_state",
            Self::AlignDetect(_) => "align_detect",
            Self::AlignSaveBbox(_) => "align_save_bbox",
            Self::CropInspect(_) => "crop_inspect",
            Self::CropStart(_) => "crop_start",
            Self::CropProgress(_) => "crop_progress",
            Self::CropLatest(_) => "crop_latest",
            Self::CropCancel(_) => "crop_cancel",
            Self::CropRetryPosition(_) => "crop_retry_position",
            Self::AnalysisStart(_) => "analysis_start",
            Self::AnalysisProgress(_) => "analysis_progress",
            Self::AnalysisLatest(_) => "analysis_latest",
            Self::AnalysisResults(_) => "analysis_results",
            Self::AnalysisManifest(_) => "analysis_manifest",
            Self::AnalysisCancel(_) => "analysis_cancel",
            Self::LabelsList(_) => "labels_list",
            Self::LabelsSave(_) => "labels_save",
            Self::AnnotationLoad(_) => "annotation_load",
            Self::AnnotationSave(_) => "annotation_save",
            Self::RoiWorkspaceScan(_) => "roi_workspace_scan",
            Self::SmartSegment(_) => "smart_segment",
            Self::TaskList => "task_list",
            Self::TaskGet(_) => "task_get",
            Self::TaskCancel(_) => "task_cancel",
            Self::TaskDismiss(_) => "task_dismiss",
            Self::TaskRetryStep(_) => "task_retry_step",
            Self::InferenceHealth => "inference_health",
            Self::InferenceConfigure(_) => "inference_configure",
            Self::InferenceReferencesList(_) => "inference_references_list",
            Self::InferenceReferencesBuild(_) => "inference_references_build",
            Self::InferenceClassify(_) => "inference_classify",
        }
    }

    /// Explicit operation class. Crop and analysis own a workspace until their
    /// task is terminal; everything else is either a short mutation or a read.
    pub const fn kind(&self) -> OperationKind {
        match self {
            Self::CropStart(_)
            | Self::CropProgress(_)
            | Self::CropLatest(_)
            | Self::CropCancel(_)
            | Self::CropRetryPosition(_)
            | Self::CropInspect(_) => OperationKind::Crop,
            Self::AnalysisStart(_)
            | Self::AnalysisProgress(_)
            | Self::AnalysisLatest(_)
            | Self::AnalysisResults(_)
            | Self::AnalysisManifest(_)
            | Self::AnalysisCancel(_) => OperationKind::Analysis,
            _ => OperationKind::Mutation,
        }
    }

    /// Explicit workspace identity, or `None` for host/global reads and control
    /// sessions. Inference configuration is a host-scoped mutation.
    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::WorkspaceStatus(request)
            | Self::ControlPause(request)
            | Self::ControlTakeover(request)
            | Self::ControlHandback(request)
            | Self::ControlStop(request)
            | Self::AssayRead(request)
            | Self::CropLatest(request)
            | Self::AnalysisLatest(request)
            | Self::AnalysisResults(request)
            | Self::AnalysisManifest(request)
            | Self::LabelsList(request)
            | Self::RoiWorkspaceScan(request) => Some(&request.workspace),
            Self::AssaySave(request) => Some(&request.workspace_path),
            Self::AlignLoadState(request) => Some(&request.workspace),
            Self::AlignDetect(request) => Some(&request.workspace),
            Self::AlignSaveBbox(request) => Some(&request.workspace_path),
            Self::CropInspect(request) => Some(&request.workspace_path),
            Self::CropStart(request) => Some(&request.workspace_path),
            Self::AnalysisStart(request) => Some(&request.workspace_path),
            Self::LabelsSave(request) => Some(&request.workspace),
            Self::AnnotationLoad(request) => Some(&request.workspace),
            Self::AnnotationSave(request) => Some(&request.workspace_path),
            Self::SmartSegment(request) => Some(&request.workspace_path),
            Self::InferenceConfigure(_) => Some(HOST_WORKSPACE),
            Self::InferenceReferencesList(request) => Some(&request.workspace_path),
            Self::InferenceReferencesBuild(request) => Some(&request.workspace_path),
            Self::InferenceClassify(request) => Some(&request.workspace_path),
            Self::ControlStatus
            | Self::CropProgress(_)
            | Self::CropCancel(_)
            | Self::CropRetryPosition(_)
            | Self::AnalysisProgress(_)
            | Self::AnalysisCancel(_)
            | Self::TaskList
            | Self::TaskGet(_)
            | Self::TaskCancel(_)
            | Self::TaskDismiss(_)
            | Self::TaskRetryStep(_)
            | Self::InferenceHealth => None,
        }
    }

    /// Whether this operation changes workspace/host state. Reads, previews,
    /// cancellation, retry, task commands, and control transitions return false.
    pub const fn mutates_workspace(&self) -> bool {
        match self {
            Self::AlignDetect(request) => request.apply,
            Self::AssaySave(_)
            | Self::AlignSaveBbox(_)
            | Self::LabelsSave(_)
            | Self::AnnotationSave(_)
            | Self::CropStart(_)
            | Self::AnalysisStart(_)
            | Self::InferenceConfigure(_)
            | Self::InferenceReferencesBuild(_)
            | Self::InferenceClassify(_) => true,
            _ => false,
        }
    }

    /// Whether the catalog (or the host for crop/analysis starts) must acquire a
    /// workspace permit for this operation. Cancellation, retry, task commands,
    /// control transitions, and reads stay available while another mutation owns
    /// the workspace.
    pub const fn requires_permit(&self) -> bool {
        match self {
            Self::AssaySave(_)
            | Self::AlignSaveBbox(_)
            | Self::LabelsSave(_)
            | Self::AnnotationSave(_)
            | Self::InferenceConfigure(_)
            | Self::InferenceReferencesBuild(_)
            | Self::InferenceClassify(_) => true,
            // Auto-align previews are reads; applying the result is a write.
            Self::AlignDetect(request) => request.apply,
            _ => false,
        }
    }

    /// Crop and analysis starts gate inside the runtime host so their permit
    /// lives until the task is terminal instead of only until submission.
    pub const fn gated_by_host(&self) -> bool {
        matches!(self, Self::CropStart(_) | Self::AnalysisStart(_))
    }

    pub fn request_id(&self) -> Option<String> {
        match self {
            Self::CropStart(request) => Some(request.request_id.clone()),
            Self::AnalysisStart(request) => Some(request.request_id.clone()),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::AssaySave(_) => "Saving assay metadata".to_string(),
            Self::AlignSaveBbox(request) => format!("Saving alignment Pos{}", request.pos),
            Self::AlignDetect(request) => format!("Auto-aligning Pos{}", request.pos),
            Self::LabelsSave(_) => "Saving annotation labels".to_string(),
            Self::AnnotationSave(request) => format!(
                "Annotating Pos{} Roi{}",
                request.frame.pos, request.frame.roi
            ),
            Self::CropStart(request) if request.positions.is_empty() => {
                "Cropping selected positions".to_string()
            }
            Self::CropStart(request) => format!(
                "Cropping Pos{}",
                request
                    .positions
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Self::AnalysisStart(_) => "Running analysis".to_string(),
            Self::InferenceConfigure(_) => "Configuring inference".to_string(),
            Self::InferenceReferencesBuild(request) => {
                format!("Building reference set {}", request.name)
            }
            Self::InferenceClassify(_) => "Classifying ROIs".to_string(),
            _ => "Updating workspace".to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Tool descriptors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ToolDescriptor {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    pub kind: OperationKind,
    pub workspace_scoped: bool,
    pub requires_permit: bool,
    pub gated_by_host: bool,
}

impl ToolDescriptor {
    pub fn wire(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input_schema,
        })
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

fn string(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn integer(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn number(description: &str) -> Value {
    json!({ "type": "number", "description": description })
}

fn boolean(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

fn workspace_properties() -> serde_json::Map<String, Value> {
    let mut properties = serde_json::Map::new();
    properties.insert("workspace".to_string(), string("Workspace folder path"));
    properties
}

fn workspace_schema() -> Value {
    object(Value::Object(workspace_properties()), &["workspace"])
}

fn request_schema() -> Value {
    object(
        json!({ "requestId": string("Stable request id returned by the start call") }),
        &["requestId"],
    )
}

fn task_schema() -> Value {
    object(json!({ "taskId": string("Task id") }), &["taskId"])
}

fn step_schema() -> Value {
    object(json!({ "stepId": string("Step id") }), &["stepId"])
}

fn frame_schema() -> Value {
    object(
        json!({
            "pos": integer("Position index"),
            "roi": integer("ROI index"),
            "channel": integer("Channel index"),
            "time": integer("Time index"),
            "z": integer("Z index")
        }),
        &["pos", "roi", "channel", "time", "z"],
    )
}

pub fn tool_descriptors() -> Vec<ToolDescriptor> {
    let mut tools = Vec::new();

    tools.push(ToolDescriptor {
        name: "workspace_status",
        title: "Workspace status",
        description: "Summarize a workspace's assay, alignment, ROI, annotation, and analysis stage. Read-only.",
        input_schema: workspace_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "control_status",
        title: "Control status",
        description:
            "List human/agent ownership, active operations, and revisions. Never changes control.",
        input_schema: object(json!({}), &[]),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    for (name, title, description) in [
        (
            "control_pause",
            "Pause agent",
            "Pause the agent session; existing work continues but new agent mutations are blocked.",
        ),
        (
            "control_takeover",
            "Take over",
            "Give the human control and cancel the active long-running operation.",
        ),
        (
            "control_handback",
            "Hand back to agent",
            "Return control to an agent session after a human takeover.",
        ),
        (
            "control_stop",
            "Stop agent",
            "Stop the agent session, cancel active work, and return to human control.",
        ),
    ] {
        tools.push(ToolDescriptor {
            name,
            title,
            description,
            input_schema: workspace_schema(),
            kind: OperationKind::Mutation,
            workspace_scoped: true,
            requires_permit: false,
            gated_by_host: false,
        });
    }

    tools.push(ToolDescriptor {
        name: "assay_read",
        title: "Read assay metadata",
        description: "Read and validate the complete assay.json document. Read-only.",
        input_schema: workspace_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "assay_save",
        title: "Save assay metadata",
        description: "Validate and atomically save the complete assay.json document.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "json": string("Complete assay.json text")
            }),
            &["workspacePath", "json"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "align_load_state",
        title: "Load alignment state",
        description: "Load one Position's saved bbox/alignment state.",
        input_schema: object(
            json!({ "workspace": string("Workspace folder path"), "pos": integer("Position index") }),
            &["workspace", "pos"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "align_detect",
        title: "Auto-detect grid",
        description: "Detect a micropattern grid from one frame. apply=true writes bbox/Pos{n}.csv and align/Pos{n}.json like the Align Save action.",
        input_schema: object(
            json!({
                "workspace": string("Workspace folder path"),
                "pos": integer("Position index"),
                "source": string("Optional ND2, CZI, or frame folder path"),
                "channel": integer("Channel index"),
                "time": integer("Time index"),
                "z": integer("Z index"),
                "shape": json!({ "type": "string", "enum": ["rect", "square", "hex"] }),
                "patternSize": number("Pattern width and height in pixels"),
                "minSpacing": number("Minimum lattice spacing"),
                "maxSpacing": number("Maximum lattice spacing"),
                "apply": boolean("Persist the detection as alignment output")
            }),
            &["workspace", "pos"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "align_save_bbox",
        title: "Save alignment output",
        description: "Atomically publish one Position's bbox CSV and alignment state.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "pos": integer("Position index"),
                "csv": string("roi,x,y,w,h CSV"),
                "alignState": json!({ "type": "object", "description": "SavedAlignStateV2 including workspacePath, pos, grid, excludedPatterns, drift" }),
                "overwrite": boolean("Replace existing alignment output")
            }),
            &["workspacePath", "pos", "csv", "alignState"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "crop_inspect",
        title: "Inspect crop position",
        description: "Inspect pages and ROI conflicts for one Position before cropping.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "source": json!({ "type": "object", "description": "SourceDescriptorV1" }),
                "pos": integer("Position index")
            }),
            &["workspacePath", "source", "pos"],
        ),
        kind: OperationKind::Crop,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "crop_start",
        title: "Start crop",
        description: "Start or attach to a crop for the request id. The workspace stays owned until the crop is terminal.",
        input_schema: object(
            json!({
                "requestId": string("Stable request id"),
                "workspacePath": string("Workspace folder path"),
                "source": json!({ "type": "object", "description": "CropSourceV1" }),
                "positions": json!({ "type": "array", "items": { "type": "integer", "minimum": 0 } }),
                "overwrite": boolean("Replace an existing ROI position folder")
            }),
            &["requestId", "workspacePath", "source"],
        ),
        kind: OperationKind::Crop,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: true,
    });
    tools.push(ToolDescriptor {
        name: "crop_progress",
        title: "Crop progress",
        description: "Read crop progress by request id.",
        input_schema: request_schema(),
        kind: OperationKind::Crop,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "crop_latest",
        title: "Latest crop",
        description: "Read the latest crop progress for a workspace.",
        input_schema: workspace_schema(),
        kind: OperationKind::Crop,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "crop_cancel",
        title: "Cancel crop",
        description: "Cancel a crop without taking a workspace mutation permit.",
        input_schema: request_schema(),
        kind: OperationKind::Crop,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "crop_retry_position",
        title: "Retry crop position",
        description: "Retry the failed step for one crop position, preserving successful siblings.",
        input_schema: object(
            json!({ "requestId": string("Crop request id"), "position": integer("Position index") }),
            &["requestId", "position"],
        ),
        kind: OperationKind::Crop,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "analysis_start",
        title: "Start analysis",
        description: "Build and start the workspace assay's analysis DAG. The workspace stays owned until the analysis is terminal.",
        input_schema: object(
            json!({
                "requestId": string("Stable request id"),
                "workspacePath": string("Workspace folder path")
            }),
            &["requestId", "workspacePath"],
        ),
        kind: OperationKind::Analysis,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: true,
    });
    tools.push(ToolDescriptor {
        name: "analysis_progress",
        title: "Analysis progress",
        description: "Read analysis progress by request id.",
        input_schema: request_schema(),
        kind: OperationKind::Analysis,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "analysis_latest",
        title: "Latest analysis",
        description: "Read the latest analysis progress for a workspace.",
        input_schema: workspace_schema(),
        kind: OperationKind::Analysis,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "analysis_results",
        title: "Analysis results",
        description: "Read result files already on disk for a workspace.",
        input_schema: workspace_schema(),
        kind: OperationKind::Analysis,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "analysis_manifest",
        title: "Analysis manifest",
        description: "Read the workspace analysis manifest, including CSV contents.",
        input_schema: workspace_schema(),
        kind: OperationKind::Analysis,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "analysis_cancel",
        title: "Cancel analysis",
        description: "Cancel an analysis run without taking a workspace mutation permit.",
        input_schema: request_schema(),
        kind: OperationKind::Analysis,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "labels_list",
        title: "List annotation labels",
        description: "List annotation labels; a missing file is the empty list.",
        input_schema: workspace_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "labels_save",
        title: "Save annotation labels",
        description: "Atomically save annotation labels.",
        input_schema: object(
            json!({
                "workspace": string("Workspace folder path"),
                "labels": json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": string("Label id"),
                            "name": string("Display name"),
                            "color": string("CSS color")
                        },
                        "required": ["id", "name", "color"]
                    }
                })
            }),
            &["workspace", "labels"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "annotation_load",
        title: "Load ROI annotation",
        description: "Load a per-frame annotation and its mask.",
        input_schema: object(
            json!({ "workspace": string("Workspace folder path"), "frame": frame_schema() }),
            &["workspace", "frame"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "annotation_save",
        title: "Save ROI annotation",
        description: "Save a per-frame annotation and mask atomically. A null mask removes the mask file.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "frame": frame_schema(),
                "classificationLabelId": json!({ "type": ["string", "null"] }),
                "mask": json!({ "type": ["object", "null"], "description": "AnnotationMaskV2 with width, height, format, bytes" })
            }),
            &["workspacePath", "frame"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "roi_workspace_scan",
        title: "Scan ROI workspace",
        description: "Scan the cropped ROI workspace positions, channels, times, and ROIs.",
        input_schema: workspace_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "smart_segment",
        title: "Smart segment",
        description: "Run the real Smart segment (SlimSAM) kernel on one ROI frame. Read-only compute.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "frame": frame_schema(),
                "points": json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "x": number("Prompt x"),
                            "y": number("Prompt y"),
                            "label": integer("1 foreground, 0 background")
                        },
                        "required": ["x", "y", "label"]
                    }
                }),
                "contrast": json!({ "type": ["object", "null"], "description": "Optional ContrastRangeV1" })
            }),
            &["workspacePath", "frame", "points"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "task_list",
        title: "List tasks",
        description: "List task-center tasks.",
        input_schema: object(json!({}), &[]),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "task_get",
        title: "Get task",
        description: "Read one task's detail.",
        input_schema: task_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "task_cancel",
        title: "Cancel task",
        description: "Request cancellation of a task.",
        input_schema: task_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "task_dismiss",
        title: "Dismiss task",
        description: "Dismiss a terminal task from the task center.",
        input_schema: task_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "task_retry_step",
        title: "Retry step",
        description: "Retry one failed step.",
        input_schema: step_schema(),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });

    tools.push(ToolDescriptor {
        name: "inference_health",
        title: "Inference health",
        description: "Report the host's redacted label-free provider health.",
        input_schema: object(json!({}), &[]),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "inference_configure",
        title: "Configure inference",
        description:
            "Update the host's inference provider and/or API key. The key is never returned.",
        input_schema: object(
            json!({
                "provider": json!({ "type": "string", "enum": ["openrouter", "ollama"] }),
                "apiKey": string("OpenRouter key; send an empty string to clear")
            }),
            &[],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: false,
        requires_permit: true,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "inference_references_list",
        title: "List reference sets",
        description: "List reference sets for the workspace's active encoder.",
        input_schema: object(
            json!({ "workspacePath": string("Workspace folder path") }),
            &["workspacePath"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: false,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "inference_references_build",
        title: "Build reference set",
        description: "Build an immutable reference set from current annotations.",
        input_schema: object(
            json!({ "workspacePath": string("Workspace folder path"), "name": string("Reference set name") }),
            &["workspacePath", "name"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });
    tools.push(ToolDescriptor {
        name: "inference_classify",
        title: "Classify ROIs",
        description: "Classify ROI frames against a reference set and write label_free_classifications.csv.",
        input_schema: object(
            json!({
                "workspacePath": string("Workspace folder path"),
                "name": string("Reference set name"),
                "limit": integer("Maximum ROIs to classify"),
                "positions": json!({ "type": "array", "items": { "type": "integer", "minimum": 0 } })
            }),
            &["workspacePath", "name", "limit"],
        ),
        kind: OperationKind::Mutation,
        workspace_scoped: true,
        requires_permit: true,
        gated_by_host: false,
    });

    tools
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

pub fn parse_tool(name: &str, arguments: Value) -> Result<ControlOperation, ControlFailure> {
    if let Some(retired) = RETIRED_TOOLS.iter().find(|tool| tool.name == name) {
        return Err(ControlFailure::new(
            404,
            "retired_tool",
            format!("tool {name} is retired: {}", retired.reason),
        ));
    }
    let arguments = if arguments.is_null() {
        json!({})
    } else {
        arguments
    };
    let operation = match name {
        "workspace_status" => ControlOperation::WorkspaceStatus(parse(arguments)?),
        "control_status" => ControlOperation::ControlStatus,
        "control_pause" => ControlOperation::ControlPause(parse(arguments)?),
        "control_takeover" => ControlOperation::ControlTakeover(parse(arguments)?),
        "control_handback" => ControlOperation::ControlHandback(parse(arguments)?),
        "control_stop" => ControlOperation::ControlStop(parse(arguments)?),
        "assay_read" => ControlOperation::AssayRead(parse(arguments)?),
        "assay_save" => ControlOperation::AssaySave(parse(arguments)?),
        "align_load_state" => ControlOperation::AlignLoadState(parse(arguments)?),
        "align_detect" => ControlOperation::AlignDetect(parse(arguments)?),
        "align_save_bbox" => ControlOperation::AlignSaveBbox(parse(arguments)?),
        "crop_inspect" => ControlOperation::CropInspect(parse(arguments)?),
        "crop_start" => ControlOperation::CropStart(parse(arguments)?),
        "crop_progress" => ControlOperation::CropProgress(parse(arguments)?),
        "crop_latest" => ControlOperation::CropLatest(parse(arguments)?),
        "crop_cancel" => ControlOperation::CropCancel(parse(arguments)?),
        "crop_retry_position" => ControlOperation::CropRetryPosition(parse(arguments)?),
        "analysis_start" => ControlOperation::AnalysisStart(parse(arguments)?),
        "analysis_progress" => ControlOperation::AnalysisProgress(parse(arguments)?),
        "analysis_latest" => ControlOperation::AnalysisLatest(parse(arguments)?),
        "analysis_results" => ControlOperation::AnalysisResults(parse(arguments)?),
        "analysis_manifest" => ControlOperation::AnalysisManifest(parse(arguments)?),
        "analysis_cancel" => ControlOperation::AnalysisCancel(parse(arguments)?),
        "labels_list" => ControlOperation::LabelsList(parse(arguments)?),
        "labels_save" => ControlOperation::LabelsSave(parse(arguments)?),
        "annotation_load" => ControlOperation::AnnotationLoad(parse(arguments)?),
        "annotation_save" => ControlOperation::AnnotationSave(parse(arguments)?),
        "roi_workspace_scan" => ControlOperation::RoiWorkspaceScan(parse(arguments)?),
        "smart_segment" => ControlOperation::SmartSegment(parse(arguments)?),
        "task_list" => ControlOperation::TaskList,
        "task_get" => ControlOperation::TaskGet(parse(arguments)?),
        "task_cancel" => ControlOperation::TaskCancel(parse(arguments)?),
        "task_dismiss" => ControlOperation::TaskDismiss(parse(arguments)?),
        "task_retry_step" => ControlOperation::TaskRetryStep(parse(arguments)?),
        "inference_health" => ControlOperation::InferenceHealth,
        "inference_configure" => ControlOperation::InferenceConfigure(parse(arguments)?),
        "inference_references_list" => ControlOperation::InferenceReferencesList(parse(arguments)?),
        "inference_references_build" => {
            ControlOperation::InferenceReferencesBuild(parse(arguments)?)
        }
        "inference_classify" => ControlOperation::InferenceClassify(parse(arguments)?),
        _ => {
            return Err(ControlFailure::new(
                404,
                "unknown_tool",
                format!("unknown tool {name}; call tools/list"),
            ))
        }
    };
    Ok(operation)
}

fn parse<T>(arguments: Value) -> Result<T, ControlFailure>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_value(arguments)
        .map_err(|error| ControlFailure::invalid_input(format!("invalid tool arguments: {error}")))
}

// ---------------------------------------------------------------------------
// Alignment detection helper
// ---------------------------------------------------------------------------

/// Detect a grid through native operations without writing.
pub fn detect(
    runtime: &NativeRuntime,
    request: &AlignDetectRequest,
) -> Result<DetectGridResultV2, ControlFailure> {
    let source = resolve_source(runtime, request)?;
    runtime
        .detect_grid(lisca_native::DetectGridInputV1 {
            source,
            options: DetectGridOptionsV1 {
                frame: lisca_native::FrameIndexV1 {
                    pos: request.pos,
                    channel: request.channel.unwrap_or(0),
                    time: request.time.unwrap_or(0),
                    z: request.z.unwrap_or(0),
                },
                shape: request.shape,
                pattern_width: request.pattern_size,
                pattern_height: request.pattern_size,
                min_spacing: request.min_spacing,
                max_spacing: request.max_spacing,
            },
        })
        .map_err(ControlFailure::from_native)
}

pub(crate) fn save_bbox_input(
    workspace: &str,
    pos: u32,
    detection: &DetectGridResultV2,
) -> SaveBboxInputV2 {
    SaveBboxInputV2 {
        workspace_path: workspace.to_string(),
        pos,
        csv: detection.csv.clone(),
        align_state: SavedAlignStateV2 {
            version: INTERFACE_VERSION,
            workspace_path: workspace.to_string(),
            pos,
            grid: GridStateV2 {
                enabled: detection.enabled,
                shape: detection.shape,
                tx: detection.tx,
                ty: detection.ty,
                rotation: detection.rotation,
                spacing_a: detection.spacing_a,
                spacing_b: detection.spacing_b,
                pattern_width: detection.pattern_width,
                pattern_height: detection.pattern_height,
                opacity: detection.opacity,
            },
            excluded_patterns: Vec::<PatternCoordV2>::new(),
            drift: None,
        },
        overwrite: true,
    }
}

fn resolve_source(
    runtime: &NativeRuntime,
    request: &AlignDetectRequest,
) -> Result<SourceDescriptorV1, ControlFailure> {
    if let Some(source) = request.source.as_deref() {
        return source_from_path(source);
    }
    // Prefer the assay's own source when it is readable and still exists.
    let document = runtime
        .read_assay(&request.workspace)
        .map_err(ControlFailure::from_native)?;
    if let Some(source) = document.summary.and_then(|summary| summary.source) {
        if std::path::Path::new(source.path()).exists() {
            return Ok(source);
        }
    }
    folder_source(
        &request.workspace,
        "Pos{p}".to_string(),
        "img_channel{c}_position{p}_time{t}_z{z}.tif".to_string(),
    )
}

fn source_from_path(source: &str) -> Result<SourceDescriptorV1, ControlFailure> {
    if std::path::Path::new(source).is_dir() {
        return folder_source(
            source,
            "Pos{p}".to_string(),
            "img_channel{c}_position{p}_time{t}_z{z}.tif".to_string(),
        );
    }
    let lower = source.to_ascii_lowercase();
    if lower.ends_with(".nd2") {
        Ok(SourceDescriptorV1::Nd2 {
            path: source.to_string(),
        })
    } else if lower.ends_with(".czi") {
        Ok(SourceDescriptorV1::Czi {
            path: source.to_string(),
        })
    } else {
        Err(ControlFailure::invalid_input(format!(
            "source must be an ND2, CZI, or frame folder: {source}"
        )))
    }
}

fn folder_source(
    path: &str,
    subfolder_template: String,
    filename_template: String,
) -> Result<SourceDescriptorV1, ControlFailure> {
    if !std::path::Path::new(path).is_dir() {
        return Err(ControlFailure::invalid_input(format!(
            "folder source is not a directory: {path}"
        )));
    }
    Ok(SourceDescriptorV1::Folder {
        path: path.to_string(),
        subfolder_template,
        filename_template,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_names_are_unique_and_do_not_reference_openapi() {
        let tools = tool_descriptors();
        let mut names = std::collections::BTreeSet::new();
        for tool in &tools {
            assert!(names.insert(tool.name), "duplicate tool {}", tool.name);
            assert!(!tool.name.contains("openapi"), "{}", tool.name);
            let schema = serde_json::to_string(&tool.input_schema).expect("schema");
            assert!(!schema.contains("$ref"), "{}: {schema}", tool.name);
            assert!(!schema.contains("openapi"), "{}: {schema}", tool.name);
        }
        assert!(names.contains("analysis_start"));
        assert!(names.contains("align_detect"));
        assert!(names.contains("inference_classify"));
        assert!(!names.contains("product"));
        assert!(!names.contains("memory_save"));
    }

    #[test]
    fn retired_tools_are_explicit() {
        assert!(RETIRED_TOOLS.iter().any(|tool| tool.name == "product"));
        let failure = parse_tool("product", json!({})).expect_err("retired");
        assert_eq!(failure.code, "retired_tool");
        assert!(failure.message.contains("retired"));
    }

    #[test]
    fn metadata_classifies_workspace_and_mutation() {
        let labels = parse_tool(
            "labels_save",
            json!({ "workspace": "/tmp/ws", "labels": [] }),
        )
        .expect("labels");
        assert_eq!(labels.workspace(), Some("/tmp/ws"));
        assert!(labels.mutates_workspace());
        assert!(labels.requires_permit());
        assert!(!labels.gated_by_host());

        let crop = parse_tool(
            "crop_start",
            json!({
                "requestId": "crop-1",
                "workspacePath": "/tmp/ws",
                "source": { "kind": "nd2", "path": "/tmp/a.nd2" },
                "positions": [0],
                "overwrite": false
            }),
        )
        .expect("crop");
        assert_eq!(crop.kind(), OperationKind::Crop);
        assert!(crop.gated_by_host());
        assert!(!crop.requires_permit());

        let preview = parse_tool("align_detect", json!({ "workspace": "/tmp/ws", "pos": 0 }))
            .expect("preview");
        assert!(!preview.mutates_workspace());
        assert!(!preview.requires_permit());
        let apply = parse_tool(
            "align_detect",
            json!({ "workspace": "/tmp/ws", "pos": 0, "apply": true }),
        )
        .expect("apply");
        assert!(apply.requires_permit());

        let host =
            parse_tool("inference_configure", json!({ "provider": "ollama" })).expect("host");
        assert_eq!(host.workspace(), Some(HOST_WORKSPACE));
    }

    #[test]
    fn invalid_arguments_are_invalid_input() {
        let failure = parse_tool("labels_save", json!({ "workspace": 5 })).expect_err("invalid");
        assert_eq!(failure.status, 400);
        assert_eq!(failure.code, "invalid_input");
    }
}
