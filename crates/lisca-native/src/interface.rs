//! The module's coarse native interface and its stateful host.
//!
//! [`NativeInterface`] is transport-free: a NAPI adapter and a pure-Rust Rune
//! consumer both call it, and neither type here depends on napi-rs or on any
//! generated wire protocol.
//!
//! [`NativeRuntime`] is the host the transports share. It owns one backend (the
//! in-process kernels by default) and can be handed a future `lisca-runtime`
//! implementation with [`NativeRuntime::attach`]. Creating a new runtime per
//! request is not the intended lifecycle; transports should use
//! [`NativeRuntime::shared`] or attach one host at start-up.

use std::sync::{Arc, OnceLock};

use lisca_runtime::{
    control::{Actor, ControlError, HOST_WORKSPACE},
    dto as runtime_dto, OperationKind,
};

use crate::{
    acquisition::Acquisition,
    align, annotate,
    dto::{
        AlignOutputPathsV2, AnalysisManifestV2, AnnotationLabelV2, AssayDocumentV2,
        CropPositionInputV2, CropPositionV2, DetectGridInputV1, DetectGridResultV2, FrameIndexV1,
        FrameV1, LoadedRoiAnnotationV2, RoiFrameAnnotationV2, RoiFrameIndexV2, RoiWorkspaceScanV2,
        SaveAssayInputV2, SaveAssayResultV2, SaveBboxInputV2, SaveBboxResultV2,
        SaveRoiAnnotationInputV2, SavedAlignStateV2, SmartSegmentInputV2, SmartSegmentResultV2,
        SourceDescriptorV1, SourceSummaryV1, WorkspaceSummaryV1,
    },
    error::NativeError,
    workspace::Workspace,
};

/// The coarse product operations LiSCA exposes, independent of transport.
pub trait NativeInterface: Send + Sync {
    /// Open a workspace folder and summarize its assay and pipeline stage.
    fn open_workspace(&self, workspace_path: &str) -> Result<WorkspaceSummaryV1, NativeError>;

    /// Read and validate the workspace's complete `assay.json`.
    fn read_assay(&self, workspace_path: &str) -> Result<AssayDocumentV2, NativeError>;

    /// Validate and atomically save the workspace's complete `assay.json`.
    fn save_assay(&self, input: SaveAssayInputV2) -> Result<SaveAssayResultV2, NativeError>;

    /// Scan an acquisition's positions and axes.
    fn inspect_source(&self, source: SourceDescriptorV1) -> Result<SourceSummaryV1, NativeError>;

    /// Load one frame from an acquisition.
    fn load_frame(
        &self,
        source: SourceDescriptorV1,
        frame: FrameIndexV1,
    ) -> Result<FrameV1, NativeError>;

    /// Detect the micropattern lattice, including the CSV and pattern identity
    /// a subsequent `save_bbox` needs.
    fn detect_grid(&self, input: DetectGridInputV1) -> Result<DetectGridResultV2, NativeError>;

    /// Load one Position's saved alignment state, including its identity.
    fn load_align_state(
        &self,
        workspace_path: &str,
        pos: u32,
    ) -> Result<Option<SavedAlignStateV2>, NativeError>;

    /// Atomically publish one Position's bbox CSV and alignment state.
    fn save_bbox(&self, input: SaveBboxInputV2) -> Result<SaveBboxResultV2, NativeError>;

    /// List Positions with a canonical saved bbox CSV.
    fn list_saved_bbox_positions(&self, workspace_path: &str) -> Result<Vec<u32>, NativeError>;

    /// Workspace-relative output paths for one Position.
    fn output_paths(&self, pos: u32) -> AlignOutputPathsV2;

    /// Whether a published `roi/Pos{n}` folder exists.
    fn roi_pos_exists(&self, workspace_path: &str, pos: u32) -> bool;

    /// Inspect one Position before cropping it.
    fn inspect_crop_position(
        &self,
        input: CropPositionInputV2,
    ) -> Result<CropPositionV2, NativeError>;

    /// Scan the cropped ROI workspace.
    fn scan_roi_workspace(&self, workspace_path: &str) -> Result<RoiWorkspaceScanV2, NativeError>;

    /// Load annotation labels; a missing file is the empty list.
    fn list_annotation_labels(
        &self,
        workspace_path: &str,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError>;

    /// Atomically save annotation labels.
    fn save_annotation_labels(
        &self,
        workspace_path: &str,
        labels: Vec<AnnotationLabelV2>,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError>;

    /// Load one ROI frame.
    fn load_roi_frame(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<FrameV1, NativeError>;

    /// Load a per-frame annotation and mask bytes.
    fn load_roi_annotation(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<LoadedRoiAnnotationV2, NativeError>;

    /// Save a per-frame annotation and mask bytes atomically.
    fn save_roi_annotation(
        &self,
        input: SaveRoiAnnotationInputV2,
    ) -> Result<RoiFrameAnnotationV2, NativeError>;

    /// Run the real Smart segment (SlimSAM) kernel.
    fn smart_segment(
        &self,
        input: SmartSegmentInputV2,
    ) -> Result<SmartSegmentResultV2, NativeError>;

    /// Reuse the shared analysis output manifest.
    fn analysis_manifest(&self, workspace_path: &str) -> Result<AnalysisManifestV2, NativeError>;

    // -- Shared runtime host ------------------------------------------------
    //
    // Default implementations return `unavailable`; `NativeRuntime` overrides
    // them with the one long-lived `lisca-runtime` host. Splitting these out
    // keeps the in-process backend free of scheduler state.

    fn list_tasks(&self) -> Result<Vec<runtime_dto::TaskSummaryV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn task(&self, _task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn step(&self, _step_id: &str) -> Result<runtime_dto::StepDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn cancel_task(&self, _task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn dismiss_task(&self, _task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn cancel_step(&self, _step_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn retry_step(&self, _step_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn start_crop(
        &self,
        _request: runtime_dto::CropRequestV1,
    ) -> Result<runtime_dto::CropStartResultV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn crop_progress(
        &self,
        _request_id: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn crop_latest(
        &self,
        _workspace_path: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn cancel_crop(
        &self,
        _request_id: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn retry_crop_position(
        &self,
        _request_id: &str,
        _position: u32,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn start_analysis(
        &self,
        _request: runtime_dto::AnalysisStartRequestV1,
    ) -> Result<runtime_dto::AnalysisProgressV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn analysis_progress(
        &self,
        _request_id: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn analysis_latest(
        &self,
        _workspace_path: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn analysis_results(
        &self,
        _workspace_path: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    /// The runtime's result manifest, including CSV contents.
    fn analysis_run_manifest(
        &self,
        _workspace_path: &str,
    ) -> Result<Vec<runtime_dto::AnalysisFileV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn cancel_analysis(
        &self,
        _request_id: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn inference_health(&self) -> Result<runtime_dto::InferenceHealthV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn configure_inference(
        &self,
        _config: runtime_dto::InferenceConfigV1,
    ) -> Result<runtime_dto::InferenceHealthV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn list_reference_sets(
        &self,
        _query: runtime_dto::ReferenceSetsQueryV1,
    ) -> Result<Vec<runtime_dto::ReferenceSetV1>, NativeError> {
        Err(runtime_unavailable())
    }

    fn build_references(
        &self,
        _request: runtime_dto::BuildReferencesRequestV1,
    ) -> Result<runtime_dto::ReferenceSetV1, NativeError> {
        Err(runtime_unavailable())
    }

    fn classify(
        &self,
        _request: runtime_dto::ClassifyRequestV1,
    ) -> Result<Vec<runtime_dto::ClassificationV1>, NativeError> {
        Err(runtime_unavailable())
    }

    /// The one shared runtime host, when this interface owns one. Rune uses
    /// this to await `wait_for_task` or start work without NAPI.
    fn runtime_host(&self) -> Option<&Arc<lisca_runtime::NativeRuntime>> {
        None
    }
}

fn runtime_unavailable() -> NativeError {
    NativeError::unavailable("the lisca-runtime host is not attached")
}

/// Map a typed control rejection onto the native conflict code without leaking
/// the runtime's internal status type through the transport-free interface.
fn control_error(error: ControlError) -> NativeError {
    NativeError::conflict(format!("{}: {}", error.code(), error.message()))
}

/// Map the runtime's error surface onto the native error codes without leaking
/// generated wire types or credentials.
pub fn runtime_error(error: lisca_runtime::RuntimeError) -> NativeError {
    use lisca_runtime::RuntimeError as Runtime;
    match error {
        Runtime::Task(error) => match error.code {
            runtime_dto::TaskCommandErrorCodeV1::NotFound => NativeError::not_found(error.message),
            runtime_dto::TaskCommandErrorCodeV1::InvalidTransition => {
                NativeError::conflict(error.message)
            }
        },
        Runtime::InvalidInput(message) => NativeError::invalid_input(message),
        Runtime::NotFound { entity, id } => {
            NativeError::not_found(format!("{entity} {id} was not found"))
        }
        Runtime::Conflict(message) => NativeError::conflict(message),
        Runtime::Unavailable(message) => NativeError::unavailable(message),
        Runtime::Poisoned => NativeError::internal("runtime state is poisoned"),
        Runtime::Worker(message) | Runtime::Inference(message) | Runtime::Io(message) => {
            NativeError::io(message)
        }
    }
}

/// The default in-process backend. It owns no transport and no per-request
/// state beyond the kernels' own caches.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct InProcessBackend;

impl InProcessBackend {
    pub const fn new() -> Self {
        Self
    }
}

impl NativeInterface for InProcessBackend {
    fn open_workspace(&self, workspace_path: &str) -> Result<WorkspaceSummaryV1, NativeError> {
        Workspace::open(workspace_path)?.summary()
    }

    fn read_assay(&self, workspace_path: &str) -> Result<AssayDocumentV2, NativeError> {
        Workspace::open(workspace_path)?.read_assay_document()
    }

    fn save_assay(&self, input: SaveAssayInputV2) -> Result<SaveAssayResultV2, NativeError> {
        Workspace::create(&input.workspace_path)?.save_assay_document(&input.json)
    }

    fn inspect_source(&self, source: SourceDescriptorV1) -> Result<SourceSummaryV1, NativeError> {
        Acquisition::open(source).scan()
    }

    fn load_frame(
        &self,
        source: SourceDescriptorV1,
        frame: FrameIndexV1,
    ) -> Result<FrameV1, NativeError> {
        Acquisition::open(source).load_frame(frame)
    }

    fn detect_grid(&self, input: DetectGridInputV1) -> Result<DetectGridResultV2, NativeError> {
        Acquisition::open(input.source).detect_grid(input.options)
    }

    fn load_align_state(
        &self,
        workspace_path: &str,
        pos: u32,
    ) -> Result<Option<SavedAlignStateV2>, NativeError> {
        align::load_align_state(workspace_path, pos)
    }

    fn save_bbox(&self, input: SaveBboxInputV2) -> Result<SaveBboxResultV2, NativeError> {
        align::save_bbox(input)
    }

    fn list_saved_bbox_positions(&self, workspace_path: &str) -> Result<Vec<u32>, NativeError> {
        align::list_saved_bbox_positions(workspace_path)
    }

    fn output_paths(&self, pos: u32) -> AlignOutputPathsV2 {
        align::output_paths(pos)
    }

    fn roi_pos_exists(&self, workspace_path: &str, pos: u32) -> bool {
        align::roi_pos_exists(workspace_path, pos)
    }

    fn inspect_crop_position(
        &self,
        input: CropPositionInputV2,
    ) -> Result<CropPositionV2, NativeError> {
        align::inspect_crop_position(input)
    }

    fn scan_roi_workspace(&self, workspace_path: &str) -> Result<RoiWorkspaceScanV2, NativeError> {
        annotate::scan_roi_workspace(workspace_path)
    }

    fn list_annotation_labels(
        &self,
        workspace_path: &str,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
        annotate::load_annotation_labels(workspace_path)
    }

    fn save_annotation_labels(
        &self,
        workspace_path: &str,
        labels: Vec<AnnotationLabelV2>,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
        annotate::save_annotation_labels(workspace_path, labels)
    }

    fn load_roi_frame(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<FrameV1, NativeError> {
        annotate::load_roi_frame(workspace_path, frame)
    }

    fn load_roi_annotation(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<LoadedRoiAnnotationV2, NativeError> {
        annotate::load_roi_annotation(workspace_path, frame)
    }

    fn save_roi_annotation(
        &self,
        input: SaveRoiAnnotationInputV2,
    ) -> Result<RoiFrameAnnotationV2, NativeError> {
        annotate::save_roi_annotation(input)
    }

    fn smart_segment(
        &self,
        input: SmartSegmentInputV2,
    ) -> Result<SmartSegmentResultV2, NativeError> {
        annotate::smart_segment(input)
    }

    fn analysis_manifest(&self, workspace_path: &str) -> Result<AnalysisManifestV2, NativeError> {
        Workspace::open(workspace_path)?.analysis_manifest()
    }
}

static SHARED_RUNTIME: OnceLock<Arc<NativeRuntime>> = OnceLock::new();

/// The stateful host shared by the NAPI adapter and other transports.
///
/// The backend is one shared instance, not a copy per request. Phase 2 attaches
/// the `lisca-runtime` implementation with [`NativeRuntime::attach`] before the
/// first operation runs; later `shared()` calls return that host.
#[derive(Clone)]
pub struct NativeRuntime {
    backend: Arc<dyn NativeInterface>,
    runtime: Option<Arc<lisca_runtime::NativeRuntime>>,
}

impl NativeRuntime {
    /// A host over the default in-process kernels and the default runtime
    /// configuration. A failure to build the task executor is not fatal: the
    /// repo operations still work and runtime operations return `unavailable`.
    pub fn new() -> Self {
        Self::try_new().unwrap_or_else(|_| Self {
            backend: Arc::new(InProcessBackend),
            runtime: None,
        })
    }

    /// A host that owns one multithreaded Tokio executor for the task graph.
    pub fn try_new() -> Result<Self, NativeError> {
        Self::try_with_config(lisca_runtime::SchedulerConfig::default())
    }

    /// A host with an explicit scheduler configuration.
    pub fn try_with_config(config: lisca_runtime::SchedulerConfig) -> Result<Self, NativeError> {
        let runtime = lisca_runtime::NativeRuntime::host(config).map_err(runtime_error)?;
        Ok(Self {
            backend: Arc::new(InProcessBackend),
            runtime: Some(Arc::new(runtime)),
        })
    }

    /// A host over an explicit repo backend, with the default runtime host.
    pub fn with_backend(backend: Arc<dyn NativeInterface>) -> Self {
        let runtime = lisca_runtime::NativeRuntime::host(lisca_runtime::SchedulerConfig::default())
            .ok()
            .map(Arc::new);
        Self { backend, runtime }
    }

    /// A host over an explicit repo backend and an explicit runtime host.
    pub fn with_runtime(
        backend: Arc<dyn NativeInterface>,
        runtime: Arc<lisca_runtime::NativeRuntime>,
    ) -> Self {
        Self {
            backend,
            runtime: Some(runtime),
        }
    }

    /// Attach a runtime backend before/for a new host.
    pub fn attach(backend: Arc<dyn NativeInterface>) -> Self {
        Self::with_backend(backend)
    }

    /// The shared runtime host, when it was built successfully.
    pub fn runtime_host(&self) -> Option<&Arc<lisca_runtime::NativeRuntime>> {
        self.runtime.as_ref()
    }

    fn require_runtime(&self) -> Result<&Arc<lisca_runtime::NativeRuntime>, NativeError> {
        self.runtime.as_ref().ok_or_else(runtime_unavailable)
    }

    /// The process-wide host. The first caller wins; phase 2 installs its
    /// backend with [`Self::install_shared`] before the first operation.
    pub fn shared() -> Arc<Self> {
        SHARED_RUNTIME.get_or_init(|| Arc::new(Self::new())).clone()
    }

    /// Install the process-wide host. Returns the already-installed backend when
    /// another host won the race.
    pub fn install_shared(
        backend: Arc<dyn NativeInterface>,
    ) -> Result<Arc<Self>, Arc<dyn NativeInterface>> {
        let runtime = Arc::new(Self::with_backend(backend));
        Self::install_host(runtime)
    }

    /// Install the process-wide host with an existing `lisca-runtime` host, for
    /// a server that already owns a Tokio runtime (use
    /// `lisca_runtime::NativeRuntime::with_handle`).
    pub fn install_shared_with_runtime(
        backend: Arc<dyn NativeInterface>,
        runtime: Arc<lisca_runtime::NativeRuntime>,
    ) -> Result<Arc<Self>, Arc<dyn NativeInterface>> {
        Self::install_host(Arc::new(Self::with_runtime(backend, runtime)))
    }

    fn install_host(runtime: Arc<Self>) -> Result<Arc<Self>, Arc<dyn NativeInterface>> {
        match SHARED_RUNTIME.set(runtime.clone()) {
            Ok(()) => Ok(runtime),
            Err(_) => Err(SHARED_RUNTIME
                .get()
                .expect("OnceLock has a value after a failed set")
                .backend
                .clone()),
        }
    }

    pub fn backend(&self) -> &Arc<dyn NativeInterface> {
        &self.backend
    }

    /// The shared control register, when this host has a runtime.
    pub fn control(&self) -> Option<&Arc<lisca_runtime::WorkspaceControl>> {
        self.runtime.as_ref().map(|runtime| runtime.control())
    }

    /// Run one backend mutation under the shared workspace-control register.
    ///
    /// Hosts without a runtime (the build-failure fallback) run the operation
    /// directly. A registered host holds one permit from before the write until
    /// it finishes, so concurrent writes and human/agent conflicts are real
    /// rather than declared in metadata only.
    #[allow(clippy::too_many_arguments)]
    pub fn mutate<T>(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        workspace: &str,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
        operation: impl FnOnce(&dyn NativeInterface) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        let Some(runtime) = &self.runtime else {
            return operation(self.backend.as_ref());
        };
        let permit = runtime
            .begin_control(actor, agent_name, workspace, label, kind, request_id)
            .map_err(control_error)?;
        let result = operation(self.backend.as_ref());
        runtime.finish_control(permit);
        result
    }

    /// Run one runtime-backed mutation under the shared control register.
    #[allow(clippy::too_many_arguments)]
    pub fn mutate_runtime<T>(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        workspace: &str,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
        operation: impl FnOnce(&lisca_runtime::NativeRuntime) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        let Some(runtime) = &self.runtime else {
            return Err(runtime_unavailable());
        };
        let permit = runtime
            .begin_control(actor, agent_name, workspace, label, kind, request_id)
            .map_err(control_error)?;
        let result = operation(runtime);
        runtime.finish_control(permit);
        result
    }

    // -- Actor-aware mutations for the native control catalog ----------------

    pub fn save_assay_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        input: SaveAssayInputV2,
    ) -> Result<SaveAssayResultV2, NativeError> {
        let workspace = input.workspace_path.clone();
        self.mutate(
            actor,
            agent_name,
            &workspace,
            "Saving assay metadata",
            OperationKind::Mutation,
            None,
            move |backend| backend.save_assay(input),
        )
    }

    pub fn save_bbox_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        input: SaveBboxInputV2,
    ) -> Result<SaveBboxResultV2, NativeError> {
        let workspace = input.workspace_path.clone();
        let label = format!("Saving alignment Pos{}", input.pos);
        self.mutate(
            actor,
            agent_name,
            &workspace,
            label,
            OperationKind::Mutation,
            None,
            move |backend| backend.save_bbox(input),
        )
    }

    pub fn save_annotation_labels_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        workspace_path: &str,
        labels: Vec<AnnotationLabelV2>,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
        self.mutate(
            actor,
            agent_name,
            workspace_path,
            "Saving annotation labels",
            OperationKind::Mutation,
            None,
            move |backend| backend.save_annotation_labels(workspace_path, labels),
        )
    }

    pub fn save_roi_annotation_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        input: SaveRoiAnnotationInputV2,
    ) -> Result<RoiFrameAnnotationV2, NativeError> {
        let workspace = input.workspace_path.clone();
        let label = format!("Annotating Pos{} Roi{}", input.frame.pos, input.frame.roi);
        self.mutate(
            actor,
            agent_name,
            &workspace,
            label,
            OperationKind::Mutation,
            None,
            move |backend| backend.save_roi_annotation(input),
        )
    }

    pub fn configure_inference_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        config: runtime_dto::InferenceConfigV1,
    ) -> Result<runtime_dto::InferenceHealthV1, NativeError> {
        self.mutate_runtime(
            actor,
            agent_name,
            HOST_WORKSPACE,
            "Configuring inference",
            OperationKind::Mutation,
            None,
            move |runtime| {
                runtime
                    .configure_inference_blocking(config)
                    .map_err(runtime_error)
            },
        )
    }

    pub fn build_references_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: runtime_dto::BuildReferencesRequestV1,
    ) -> Result<runtime_dto::ReferenceSetV1, NativeError> {
        let workspace = request.workspace_path.clone();
        self.mutate_runtime(
            actor,
            agent_name,
            &workspace,
            format!("Building reference set {}", request.name),
            OperationKind::Mutation,
            None,
            move |runtime| {
                runtime
                    .build_references_blocking(request)
                    .map_err(runtime_error)
            },
        )
    }

    pub fn classify_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: runtime_dto::ClassifyRequestV1,
    ) -> Result<Vec<runtime_dto::ClassificationV1>, NativeError> {
        let workspace = request.workspace_path.clone();
        self.mutate_runtime(
            actor,
            agent_name,
            &workspace,
            "Classifying ROIs",
            OperationKind::Mutation,
            None,
            move |runtime| runtime.classify_blocking(request).map_err(runtime_error),
        )
    }

    pub fn start_crop_blocking_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: runtime_dto::CropRequestV1,
    ) -> Result<runtime_dto::CropStartResultV1, NativeError> {
        self.require_runtime()?
            .start_crop_blocking_as(actor, agent_name, request)
            .map_err(runtime_error)
    }

    pub fn start_analysis_blocking_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: runtime_dto::AnalysisStartRequestV1,
    ) -> Result<runtime_dto::AnalysisProgressV1, NativeError> {
        self.require_runtime()?
            .start_analysis_blocking_as(actor, agent_name, request)
            .map_err(runtime_error)
    }
}

impl Default for NativeRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeInterface for NativeRuntime {
    fn open_workspace(&self, workspace_path: &str) -> Result<WorkspaceSummaryV1, NativeError> {
        self.backend.open_workspace(workspace_path)
    }

    fn read_assay(&self, workspace_path: &str) -> Result<AssayDocumentV2, NativeError> {
        self.backend.read_assay(workspace_path)
    }

    fn save_assay(&self, input: SaveAssayInputV2) -> Result<SaveAssayResultV2, NativeError> {
        self.save_assay_as(Actor::Human, None, input)
    }

    fn inspect_source(&self, source: SourceDescriptorV1) -> Result<SourceSummaryV1, NativeError> {
        self.backend.inspect_source(source)
    }

    fn load_frame(
        &self,
        source: SourceDescriptorV1,
        frame: FrameIndexV1,
    ) -> Result<FrameV1, NativeError> {
        self.backend.load_frame(source, frame)
    }

    fn detect_grid(&self, input: DetectGridInputV1) -> Result<DetectGridResultV2, NativeError> {
        self.backend.detect_grid(input)
    }

    fn load_align_state(
        &self,
        workspace_path: &str,
        pos: u32,
    ) -> Result<Option<SavedAlignStateV2>, NativeError> {
        self.backend.load_align_state(workspace_path, pos)
    }

    fn save_bbox(&self, input: SaveBboxInputV2) -> Result<SaveBboxResultV2, NativeError> {
        self.save_bbox_as(Actor::Human, None, input)
    }

    fn list_saved_bbox_positions(&self, workspace_path: &str) -> Result<Vec<u32>, NativeError> {
        self.backend.list_saved_bbox_positions(workspace_path)
    }

    fn output_paths(&self, pos: u32) -> AlignOutputPathsV2 {
        self.backend.output_paths(pos)
    }

    fn roi_pos_exists(&self, workspace_path: &str, pos: u32) -> bool {
        self.backend.roi_pos_exists(workspace_path, pos)
    }

    fn inspect_crop_position(
        &self,
        input: CropPositionInputV2,
    ) -> Result<CropPositionV2, NativeError> {
        self.backend.inspect_crop_position(input)
    }

    fn scan_roi_workspace(&self, workspace_path: &str) -> Result<RoiWorkspaceScanV2, NativeError> {
        self.backend.scan_roi_workspace(workspace_path)
    }

    fn list_annotation_labels(
        &self,
        workspace_path: &str,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
        self.backend.list_annotation_labels(workspace_path)
    }

    fn save_annotation_labels(
        &self,
        workspace_path: &str,
        labels: Vec<AnnotationLabelV2>,
    ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
        self.save_annotation_labels_as(Actor::Human, None, workspace_path, labels)
    }

    fn load_roi_frame(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<FrameV1, NativeError> {
        self.backend.load_roi_frame(workspace_path, frame)
    }

    fn load_roi_annotation(
        &self,
        workspace_path: &str,
        frame: RoiFrameIndexV2,
    ) -> Result<LoadedRoiAnnotationV2, NativeError> {
        self.backend.load_roi_annotation(workspace_path, frame)
    }

    fn save_roi_annotation(
        &self,
        input: SaveRoiAnnotationInputV2,
    ) -> Result<RoiFrameAnnotationV2, NativeError> {
        self.save_roi_annotation_as(Actor::Human, None, input)
    }

    fn smart_segment(
        &self,
        input: SmartSegmentInputV2,
    ) -> Result<SmartSegmentResultV2, NativeError> {
        self.backend.smart_segment(input)
    }

    fn analysis_manifest(&self, workspace_path: &str) -> Result<AnalysisManifestV2, NativeError> {
        self.backend.analysis_manifest(workspace_path)
    }

    fn list_tasks(&self) -> Result<Vec<runtime_dto::TaskSummaryV1>, NativeError> {
        self.require_runtime()?.list_tasks().map_err(runtime_error)
    }

    fn task(&self, task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        self.require_runtime()?.task(task_id).map_err(runtime_error)
    }

    fn step(&self, step_id: &str) -> Result<runtime_dto::StepDetailV1, NativeError> {
        self.require_runtime()?.step(step_id).map_err(runtime_error)
    }

    fn cancel_task(&self, task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        self.require_runtime()?
            .cancel_task(task_id)
            .map_err(runtime_error)
    }

    fn dismiss_task(&self, task_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        self.require_runtime()?
            .dismiss_task(task_id)
            .map_err(runtime_error)
    }

    fn cancel_step(&self, step_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        self.require_runtime()?
            .cancel_step(step_id)
            .map_err(runtime_error)
    }

    fn retry_step(&self, step_id: &str) -> Result<runtime_dto::TaskDetailV1, NativeError> {
        self.require_runtime()?
            .retry_step(step_id)
            .map_err(runtime_error)
    }

    fn start_crop(
        &self,
        request: runtime_dto::CropRequestV1,
    ) -> Result<runtime_dto::CropStartResultV1, NativeError> {
        self.start_crop_blocking_as(Actor::Human, None, request)
    }

    fn crop_progress(
        &self,
        request_id: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        self.require_runtime()?
            .crop_progress(request_id)
            .map_err(runtime_error)
    }

    fn crop_latest(
        &self,
        workspace_path: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        self.require_runtime()?
            .crop_latest(workspace_path)
            .map_err(runtime_error)
    }

    fn cancel_crop(
        &self,
        request_id: &str,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        self.require_runtime()?
            .cancel_crop(request_id)
            .map_err(runtime_error)
    }

    fn retry_crop_position(
        &self,
        request_id: &str,
        position: u32,
    ) -> Result<Option<runtime_dto::CropProgressV1>, NativeError> {
        self.require_runtime()?
            .retry_crop_position(request_id, position)
            .map_err(runtime_error)
    }

    fn start_analysis(
        &self,
        request: runtime_dto::AnalysisStartRequestV1,
    ) -> Result<runtime_dto::AnalysisProgressV1, NativeError> {
        self.start_analysis_blocking_as(Actor::Human, None, request)
    }

    fn analysis_progress(
        &self,
        request_id: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        self.require_runtime()?
            .analysis_progress(request_id)
            .map_err(runtime_error)
    }

    fn analysis_latest(
        &self,
        workspace_path: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        self.require_runtime()?
            .analysis_latest(workspace_path)
            .map_err(runtime_error)
    }

    fn analysis_results(
        &self,
        workspace_path: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        self.require_runtime()?
            .analysis_results(workspace_path)
            .map_err(runtime_error)
    }

    fn analysis_run_manifest(
        &self,
        workspace_path: &str,
    ) -> Result<Vec<runtime_dto::AnalysisFileV1>, NativeError> {
        self.require_runtime()?
            .analysis_manifest(workspace_path)
            .map_err(runtime_error)
    }

    fn cancel_analysis(
        &self,
        request_id: &str,
    ) -> Result<Option<runtime_dto::AnalysisProgressV1>, NativeError> {
        self.require_runtime()?
            .cancel_analysis(request_id)
            .map_err(runtime_error)
    }

    fn inference_health(&self) -> Result<runtime_dto::InferenceHealthV1, NativeError> {
        self.require_runtime()?
            .inference_health_blocking()
            .map_err(runtime_error)
    }

    fn configure_inference(
        &self,
        config: runtime_dto::InferenceConfigV1,
    ) -> Result<runtime_dto::InferenceHealthV1, NativeError> {
        self.configure_inference_as(Actor::Human, None, config)
    }

    fn list_reference_sets(
        &self,
        query: runtime_dto::ReferenceSetsQueryV1,
    ) -> Result<Vec<runtime_dto::ReferenceSetV1>, NativeError> {
        self.require_runtime()?
            .list_reference_sets_blocking(query)
            .map_err(runtime_error)
    }

    fn build_references(
        &self,
        request: runtime_dto::BuildReferencesRequestV1,
    ) -> Result<runtime_dto::ReferenceSetV1, NativeError> {
        self.build_references_as(Actor::Human, None, request)
    }

    fn classify(
        &self,
        request: runtime_dto::ClassifyRequestV1,
    ) -> Result<Vec<runtime_dto::ClassificationV1>, NativeError> {
        self.classify_as(Actor::Human, None, request)
    }

    fn runtime_host(&self) -> Option<&Arc<lisca_runtime::NativeRuntime>> {
        self.runtime.as_ref()
    }
}

/// Compatibility name for the first slice's default core. Rune and other
/// in-process consumers can keep using `NativeCore::new()`; it is now the
/// stateful [`NativeRuntime`].
pub type NativeCore = NativeRuntime;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::WorkspaceStageV1;

    #[test]
    fn native_runtime_opens_a_workspace_through_the_interface() {
        let temp = tempfile::tempdir().expect("temp");
        std::fs::write(temp.path().join("assay.json"), r#"{"type":"lnp-binding"}"#).expect("assay");
        let summary = NativeRuntime::new()
            .open_workspace(&temp.path().to_string_lossy())
            .expect("summary");
        assert_eq!(summary.stage, WorkspaceStageV1::Assay);
        assert_eq!(summary.assay.expect("assay").assay_type, "lnp-binding");
    }

    #[test]
    fn native_runtime_reports_missing_workspaces() {
        let temp = tempfile::tempdir().expect("temp");
        let error = NativeRuntime::new()
            .open_workspace(&temp.path().join("missing").to_string_lossy())
            .expect_err("missing");
        assert_eq!(error.code(), crate::error::NativeErrorCode::NotFound);
    }

    #[test]
    fn attaching_a_backend_replaces_the_in_process_kernels() {
        #[derive(Debug)]
        struct Fixed;
        impl NativeInterface for Fixed {
            fn open_workspace(
                &self,
                _workspace_path: &str,
            ) -> Result<WorkspaceSummaryV1, NativeError> {
                Ok(WorkspaceSummaryV1 {
                    version: crate::dto::INTERFACE_VERSION,
                    path: "fixed".to_string(),
                    stage: WorkspaceStageV1::Source,
                    assay: None,
                    assay_error: None,
                    bbox_positions: Vec::new(),
                    roi_positions: Vec::new(),
                    roi_count: 0,
                    has_annotations: false,
                    has_analysis: false,
                })
            }
            fn read_assay(&self, _workspace_path: &str) -> Result<AssayDocumentV2, NativeError> {
                unreachable!("not used")
            }
            fn save_assay(
                &self,
                _input: SaveAssayInputV2,
            ) -> Result<SaveAssayResultV2, NativeError> {
                unreachable!("not used")
            }
            fn inspect_source(
                &self,
                _source: SourceDescriptorV1,
            ) -> Result<SourceSummaryV1, NativeError> {
                unreachable!("not used")
            }
            fn load_frame(
                &self,
                _source: SourceDescriptorV1,
                _frame: FrameIndexV1,
            ) -> Result<FrameV1, NativeError> {
                unreachable!("not used")
            }
            fn detect_grid(
                &self,
                _input: DetectGridInputV1,
            ) -> Result<DetectGridResultV2, NativeError> {
                unreachable!("not used")
            }
            fn load_align_state(
                &self,
                _workspace_path: &str,
                _pos: u32,
            ) -> Result<Option<SavedAlignStateV2>, NativeError> {
                unreachable!("not used")
            }
            fn save_bbox(&self, _input: SaveBboxInputV2) -> Result<SaveBboxResultV2, NativeError> {
                unreachable!("not used")
            }
            fn list_saved_bbox_positions(
                &self,
                _workspace_path: &str,
            ) -> Result<Vec<u32>, NativeError> {
                unreachable!("not used")
            }
            fn output_paths(&self, _pos: u32) -> AlignOutputPathsV2 {
                unreachable!("not used")
            }
            fn roi_pos_exists(&self, _workspace_path: &str, _pos: u32) -> bool {
                unreachable!("not used")
            }
            fn inspect_crop_position(
                &self,
                _input: CropPositionInputV2,
            ) -> Result<CropPositionV2, NativeError> {
                unreachable!("not used")
            }
            fn scan_roi_workspace(
                &self,
                _workspace_path: &str,
            ) -> Result<RoiWorkspaceScanV2, NativeError> {
                unreachable!("not used")
            }
            fn list_annotation_labels(
                &self,
                _workspace_path: &str,
            ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
                unreachable!("not used")
            }
            fn save_annotation_labels(
                &self,
                _workspace_path: &str,
                _labels: Vec<AnnotationLabelV2>,
            ) -> Result<Vec<AnnotationLabelV2>, NativeError> {
                unreachable!("not used")
            }
            fn load_roi_frame(
                &self,
                _workspace_path: &str,
                _frame: RoiFrameIndexV2,
            ) -> Result<FrameV1, NativeError> {
                unreachable!("not used")
            }
            fn load_roi_annotation(
                &self,
                _workspace_path: &str,
                _frame: RoiFrameIndexV2,
            ) -> Result<LoadedRoiAnnotationV2, NativeError> {
                unreachable!("not used")
            }
            fn save_roi_annotation(
                &self,
                _input: SaveRoiAnnotationInputV2,
            ) -> Result<RoiFrameAnnotationV2, NativeError> {
                unreachable!("not used")
            }
            fn smart_segment(
                &self,
                _input: SmartSegmentInputV2,
            ) -> Result<SmartSegmentResultV2, NativeError> {
                unreachable!("not used")
            }
            fn analysis_manifest(
                &self,
                _workspace_path: &str,
            ) -> Result<AnalysisManifestV2, NativeError> {
                unreachable!("not used")
            }
        }

        let runtime = NativeRuntime::attach(Arc::new(Fixed));
        let summary = runtime.open_workspace("/anything").expect("fixed backend");
        assert_eq!(summary.path, "fixed");
    }
}
