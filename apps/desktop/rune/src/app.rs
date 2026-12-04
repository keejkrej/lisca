//! The desktop runtime host, application state, and the window shell.
//!
//! One `Arc<NativeRuntime>` (one task scheduler and one Tokio executor) is
//! shared by every stage and by the single background worker. Stage state lives
//! in its own module and is changed by named methods; direct core operations
//! remain the source of truth for workspace files and task state.

use std::{path::PathBuf, sync::Arc};

use lisca_native::runtime::{CropRequestV1, CropSourceV1, CropStatusV1};
use lisca_native::{NativeInterface, NativeRuntime, SourceDescriptorV1};
use rune::tok::{space, type_};
use rune::{
    col, row, text, AppSpec, Cx, El, FileDialogOptions, FileDialogResult, TextEdit, Tx, Waker,
};

use crate::align::AlignState;
use crate::analysis::AnalysisState;
use crate::annotate::AnnotateState;
use crate::control::ControlState;
use crate::inference_settings::InferenceSettingsState;
use crate::metadata::MetadataState;
use crate::route::{Navigation, Route};
use crate::tasks::TaskCenterState;
use crate::ui::{self, Paint};
use crate::updater::{launch_installed, UpdateState};
use crate::worker::{Op, Reply, ReplyKind, Worker};
use crate::workspace::{DialogTarget, WorkspaceState};

pub const TITLE: &str = "LiSCA";
pub const WINDOW_SIZE: (f32, f32) = (1180.0, 820.0);

pub struct Desktop {
    pub nav: Navigation,
    pub workspace: WorkspaceState,
    pub workspace_source_path: TextEdit,
    pub workspace_source_subfolder: TextEdit,
    pub workspace_source_filename: TextEdit,
    pub metadata: MetadataState,
    pub align: AlignState,
    pub annotate: AnnotateState,
    pub analysis: AnalysisState,
    pub tasks: TaskCenterState,
    pub control: ControlState,
    pub inference_settings: InferenceSettingsState,
    pub updates: UpdateState,
    pub notice: Option<String>,
    pub clock: f64,

    core: Arc<NativeRuntime>,
    worker: Worker,
    next_token: u64,
}

impl Default for Desktop {
    fn default() -> Self {
        Self::new()
    }
}

impl Desktop {
    pub fn new() -> Self {
        let core = Arc::new(NativeRuntime::try_new().unwrap_or_else(|_| NativeRuntime::new()));
        // Unit tests must never adopt a developer's persisted listener config or
        // make a real feed request.
        if cfg!(test) {
            return Self::with_core_and_config_and_updates(core, None, UpdateState::disabled());
        }
        let mut desktop = Self::with_core_and_config_and_updates(
            core,
            app_mcp_config_path(),
            UpdateState::native(),
        );
        // A cargo run has no packaged bundle; do not poll the public feed from
        // development or headless snapshots. The explicit Check button remains.
        if desktop.updates.install_supported && !development_build() {
            desktop.updates.auto_check();
        }
        desktop
    }

    /// A window over an explicit host with no persisted MCP opt-in. Tests and
    /// isolated runs use this so they never bind the user's configured port.
    pub fn with_core(core: Arc<NativeRuntime>) -> Self {
        Self::with_core_and_config(core, None)
    }

    pub fn with_core_and_config(
        core: Arc<NativeRuntime>,
        mcp_config_path: Option<PathBuf>,
    ) -> Self {
        Self::with_core_and_config_and_updates(core, mcp_config_path, UpdateState::disabled())
    }

    fn with_core_and_config_and_updates(
        core: Arc<NativeRuntime>,
        mcp_config_path: Option<PathBuf>,
        updates: UpdateState,
    ) -> Self {
        let control = ControlState::new(core.clone(), mcp_config_path);
        let worker = Worker::spawn(core.clone());
        let notice = core.runtime_host().is_none().then(|| {
            "The task executor could not start; crop and analysis are unavailable.".to_string()
        });
        Self {
            nav: Navigation::default(),
            workspace: WorkspaceState::default(),
            workspace_source_path: TextEdit::new(""),
            workspace_source_subfolder: TextEdit::new("Pos{p}"),
            workspace_source_filename: TextEdit::new("img_channel{c}_position{p}_time{t}_z{z}.png"),
            metadata: MetadataState::default(),
            align: AlignState::default(),
            annotate: AnnotateState::default(),
            analysis: AnalysisState::default(),
            tasks: TaskCenterState::default(),
            control,
            inference_settings: InferenceSettingsState::default(),
            updates,
            notice,
            clock: 0.0,
            core,
            worker,
            next_token: 1,
        }
    }

    pub fn from_env() -> Self {
        let mut desktop = Self::new();
        if let Some(path) = std::env::var_os("LISCA_WORKSPACE").map(PathBuf::from) {
            desktop.open_workspace(path);
        }
        desktop
    }

    pub fn install_waker(&mut self, waker: Waker) {
        self.worker.set_waker(&waker);
    }

    pub fn route(&self) -> Route {
        self.nav.current()
    }

    pub fn select_route(&mut self, route: Route) {
        if self.nav.select(route) {
            self.ensure_route();
        }
    }

    fn token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);
        token
    }

    fn submit(&mut self, token: u64, op: Op) {
        if let Err(error) = self.worker.submit(token, op) {
            self.notice = Some(error);
        }
    }

    fn workspace_path(&self) -> Option<String> {
        self.workspace
            .summary
            .as_ref()
            .map(|summary| summary.path.clone())
            .or_else(|| {
                self.workspace
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
            })
    }

    fn workspace_stage(&self) -> Option<String> {
        self.workspace.stage().map(str::to_string)
    }

    fn reset_workspace_views(&mut self) {
        self.metadata.reset();
        self.align.reset();
        self.annotate.reset();
        self.analysis.reset();
        self.tasks.reset();
    }

    // -- Workspace ---------------------------------------------------------

    pub fn open_workspace(&mut self, path: PathBuf) {
        // A workspace switch stops work that belonged to the old one; the old
        // request ids are not reused. Advance the generation first so a crop or
        // analysis start still queued (or planning) is dropped or cancelled
        // instead of starting against the previous workspace.
        self.worker.advance_generation();
        if let Some(request_id) = self.align.crop.request_id.clone() {
            let _ = self.core.cancel_crop(&request_id);
        }
        if let Some(request_id) = self.analysis.request_id.clone() {
            let _ = self.core.cancel_analysis(&request_id);
        }
        let path = path.canonicalize().unwrap_or(path);
        self.reset_workspace_views();
        self.workspace.reset();
        self.workspace.path = Some(path.clone());
        self.workspace.source_override = None;
        self.workspace_source_path = TextEdit::new("");
        self.workspace_source_subfolder = TextEdit::new("Pos{p}");
        self.workspace_source_filename =
            TextEdit::new("img_channel{c}_position{p}_time{t}_z{z}.png");
        self.refresh_workspace();
        self.notice = Some(format!("Opening {}", path.display()));
    }

    pub fn refresh_workspace(&mut self) {
        let Some(path) = self.workspace.path.clone() else {
            self.workspace.error = Some("No workspace folder selected.".to_string());
            return;
        };
        let token = self.token();
        self.workspace.summary_token = token;
        self.workspace.loading = true;
        self.workspace.error = None;
        self.submit(
            token,
            Op::Summary {
                path: path.display().to_string(),
            },
        );
    }

    pub fn open_workspace_dialog(&mut self, tx: &mut Tx) {
        let token = self.token();
        self.workspace.dialog = Some(crate::workspace::DialogRequest {
            token,
            target: DialogTarget::Workspace,
        });
        let options = FileDialogOptions {
            title: "Open LiSCA workspace".to_string(),
            ..Default::default()
        };
        tx.open_folder(options, move |s: &mut Desktop, result, _| {
            s.accept_dialog(token, DialogTarget::Workspace, result);
        });
    }

    pub fn open_source_file_dialog(&mut self, tx: &mut Tx) {
        let token = self.token();
        self.workspace.dialog = Some(crate::workspace::DialogRequest {
            token,
            target: DialogTarget::SourceFile,
        });
        let options = FileDialogOptions {
            title: "Choose acquisition".to_string(),
            ..Default::default()
        }
        .filter("Acquisition", &["nd2", "czi"]);
        tx.open_file(options, move |s: &mut Desktop, result, _| {
            s.accept_dialog(token, DialogTarget::SourceFile, result);
        });
    }

    pub fn open_source_folder_dialog(&mut self, tx: &mut Tx) {
        let token = self.token();
        self.workspace.dialog = Some(crate::workspace::DialogRequest {
            token,
            target: DialogTarget::SourceFolder,
        });
        let options = FileDialogOptions {
            title: "Choose image folder".to_string(),
            ..Default::default()
        };
        tx.open_folder(options, move |s: &mut Desktop, result, _| {
            s.accept_dialog(token, DialogTarget::SourceFolder, result);
        });
    }

    fn accept_dialog(&mut self, token: u64, target: DialogTarget, result: FileDialogResult) {
        if !self.workspace.accept_dialog(token, target) {
            return;
        }
        match result {
            Ok(Some(path)) => match target {
                DialogTarget::Workspace => self.open_workspace(path),
                DialogTarget::SourceFile => self.apply_source_path(path, false),
                DialogTarget::SourceFolder => self.apply_source_path(path, true),
            },
            Ok(None) => {}
            Err(error) => self.workspace.error = Some(format!("File dialog failed: {error}")),
        }
    }

    pub fn apply_source_text(&mut self) {
        let text = self.workspace_source_path.text.trim().to_string();
        if text.is_empty() {
            self.workspace.error = Some("Enter a source path first.".to_string());
            return;
        }
        let path = PathBuf::from(text);
        let folder = path.is_dir();
        self.apply_source_path(path, folder);
    }

    fn apply_source_path(&mut self, path: PathBuf, folder: bool) {
        let path_text = path.display().to_string();
        self.workspace_source_path = TextEdit::new(path_text.clone());
        let subfolder = self.workspace_source_subfolder.text.trim().to_string();
        let filename = self.workspace_source_filename.text.trim().to_string();
        let source = if folder || path.is_dir() {
            SourceDescriptorV1::Folder {
                path: path_text,
                subfolder_template: subfolder,
                filename_template: filename,
            }
        } else {
            match path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("nd2") => SourceDescriptorV1::Nd2 { path: path_text },
                Some("czi") => SourceDescriptorV1::Czi { path: path_text },
                Some("tif" | "tiff" | "png" | "jpg" | "jpeg") => SourceDescriptorV1::Folder {
                    path: path
                        .parent()
                        .map(|parent| parent.display().to_string())
                        .unwrap_or(path_text),
                    subfolder_template: subfolder,
                    filename_template: filename,
                },
                _ => {
                    self.workspace.error =
                        Some("Choose an .nd2 file, a .czi file, or an image folder.".to_string());
                    return;
                }
            }
        };
        self.workspace.choose_source(source);
        self.align.reset();
        self.annotate.reset();
    }

    // -- Metadata ----------------------------------------------------------

    pub fn load_metadata(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.metadata.load_token = token;
        self.metadata.loading = true;
        self.metadata.error = None;
        self.submit(token, Op::ReadAssay { path });
    }

    pub fn save_metadata(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        if !self.metadata.can_save(true) {
            return;
        }
        let token = self.token();
        self.metadata.save_token = token;
        self.metadata.submitted_revision = self.metadata.revision;
        self.metadata.submitted_text = self.metadata.draft.text.clone();
        self.metadata.saving = true;
        self.metadata.error = None;
        self.submit(
            token,
            Op::SaveAssay {
                path,
                json: self.metadata.draft.text.clone(),
            },
        );
    }

    // -- Align -------------------------------------------------------------

    fn ensure_align(&mut self) -> bool {
        let mut changed = false;
        if self.align.source.is_none() {
            if let Some(source) = self.workspace.source().cloned() {
                self.align.set_source(source);
                changed = true;
            } else if self.workspace.summary.is_some() {
                self.align.source_error = Some(
                    "No acquisition source is recorded. Choose a source file or folder on this stage or in Assay."
                        .to_string(),
                );
                return true;
            }
        }
        if self.align.source.is_some()
            && self.align.axes.is_none()
            && !self.align.source_loading
            && self.align.source_error.is_none()
        {
            self.scan_align_source();
            changed = true;
        }
        if self.align.axes.is_some()
            && self.align.frame.is_none()
            && !self.align.frame_loading
            && self.align.frame_error.is_none()
        {
            self.load_align_frame();
            changed = true;
        }
        changed
    }

    pub fn scan_align_source(&mut self) {
        let Some(source) = self.align.source.clone() else {
            return;
        };
        let token = self.token();
        self.align.source_token = token;
        self.align.source_loading = true;
        self.align.source_error = None;
        self.submit(token, Op::InspectSource { source });
    }

    fn load_align_frame(&mut self) {
        let Some(source) = self.align.source.clone() else {
            return;
        };
        let token = self.token();
        self.align.frame_token = token;
        self.align.frame_loading = true;
        self.align.frame_error = None;
        self.submit(
            token,
            Op::LoadFrame {
                source,
                frame: self.align.frame_index(),
            },
        );
    }

    pub fn set_align_shape(&mut self, shape: lisca_native::GridShapeV1) {
        self.align.shape = shape;
    }

    pub fn detect_align_grid(&mut self) {
        let Some(source) = self.align.source.clone() else {
            self.align.detection_error = Some("No acquisition source is selected.".to_string());
            return;
        };
        let token = self.token();
        self.align.detection_token = token;
        self.align.detection_error = None;
        let input = lisca_native::DetectGridInputV1 {
            source,
            options: lisca_native::DetectGridOptionsV1 {
                frame: self.align.frame_index(),
                shape: Some(self.align.shape),
                ..Default::default()
            },
        };
        self.submit(token, Op::DetectGrid { input });
    }

    pub fn save_alignment(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(input) = self.align.save_input(&workspace) else {
            self.align.save_error = Some("Detect a lattice before saving alignment.".to_string());
            return;
        };
        let token = self.token();
        self.align.save_token = token;
        self.align.save_error = None;
        self.submit(token, Op::SaveBbox { input });
    }

    pub fn load_saved_align(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        match self.core.load_align_state(&workspace, self.align.pos) {
            Ok(saved) => {
                self.align.saved_state = saved;
                self.align.save_error = None;
            }
            Err(error) => self.align.save_error = Some(error.to_string()),
        }
    }

    pub fn align_clear_exclusions(&mut self) {
        self.align.excluded.clear();
    }

    pub fn align_toggle_pattern(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.align.toggle_pattern_at(x, y, w, h);
    }

    pub fn adjust_contrast(&mut self, low: bool, delta: u32) {
        self.align.adjust_contrast(low, delta);
    }

    pub(crate) fn align_step_position(&mut self, forward: bool) {
        let positions = self
            .align
            .axes
            .as_ref()
            .map(|axes| axes.positions.clone())
            .unwrap_or_default();
        if positions.is_empty() {
            return;
        }
        let index = positions
            .iter()
            .position(|pos| *pos == self.align.pos)
            .unwrap_or(0);
        let index = if forward {
            (index + 1) % positions.len()
        } else {
            index.checked_sub(1).unwrap_or(positions.len() - 1)
        };
        self.align.pos = positions[index];
        self.align.detection = None;
        self.align.saved_state = None;
        self.align.excluded.clear();
        self.align.frame = None;
        self.align.frame_error = None;
        self.load_saved_align();
        self.load_align_frame();
    }

    pub(crate) fn align_step_time(&mut self, forward: bool) {
        let times = self
            .align
            .axes
            .as_ref()
            .map(|axes| axes.times.clone())
            .unwrap_or_default();
        if times.is_empty() {
            return;
        }
        let index = times
            .iter()
            .position(|time| *time == self.align.time)
            .unwrap_or(0);
        let index = if forward {
            (index + 1) % times.len()
        } else {
            index.checked_sub(1).unwrap_or(times.len() - 1)
        };
        self.align.time = times[index];
        self.load_align_frame();
    }

    pub(crate) fn align_step_channel(&mut self) {
        let channels = self
            .align
            .axes
            .as_ref()
            .map(|axes| axes.channels.clone())
            .unwrap_or_default();
        if channels.is_empty() {
            return;
        }
        let index = channels
            .iter()
            .position(|channel| *channel == self.align.channel)
            .unwrap_or(0);
        self.align.channel = channels[(index + 1) % channels.len()];
        self.load_align_frame();
    }

    pub fn start_crop(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(source) = self.align.source.clone() else {
            self.align.crop.error = Some("No acquisition source is selected.".to_string());
            return;
        };
        let mut positions = self
            .workspace
            .summary
            .as_ref()
            .map(|summary| summary.bbox_positions.clone())
            .unwrap_or_default();
        if positions.is_empty() {
            positions = self
                .core
                .list_saved_bbox_positions(&workspace)
                .unwrap_or_default();
        }
        if positions.is_empty() {
            positions = vec![self.align.pos];
        }
        if positions.is_empty() {
            self.align.crop.error = Some("No saved bbox positions to crop.".to_string());
            return;
        }
        let token = self.token();
        self.align.crop.token = token;
        self.align.crop.starting = true;
        self.align.crop.error = None;
        self.align.crop.progress = None;
        self.align.crop.request_id = None;
        let request = CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions,
            request_id: format!(
                "crop-{}-{}-{token}",
                workspace_tag(&workspace),
                self.align.pos
            ),
            source: crop_source(source),
            workspace_path: workspace,
        };
        self.submit(
            token,
            Op::StartCrop {
                request,
                generation: self.worker.generation(),
            },
        );
    }

    pub fn cancel_crop(&mut self) {
        let Some(request_id) = self.align.crop.request_id.clone() else {
            return;
        };
        let token = self.token();
        self.align.crop.cancel_token = token;
        self.submit(token, Op::CancelCrop { request_id });
    }

    // -- Annotate ----------------------------------------------------------

    fn ensure_annotate(&mut self) -> bool {
        if self.annotate.scan.is_none()
            && !self.annotate.scan_loading
            && self.annotate.scan_error.is_none()
            && self.workspace_path().is_some()
        {
            self.load_roi_workspace();
            true
        } else {
            false
        }
    }

    pub fn load_roi_workspace(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.annotate.scan_token = token;
        self.annotate.scan_loading = true;
        self.annotate.scan_error = None;
        self.submit(token, Op::ScanRoiWorkspace { path });
    }

    fn load_annotate_frame(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.annotate.frame_token = token;
        self.annotate.frame_loading = true;
        self.annotate.frame_error = None;
        self.submit(
            token,
            Op::LoadRoiFrame {
                path,
                frame: self.annotate.frame_index(),
            },
        );
    }

    fn load_annotate_annotation(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.annotate.load_token = token;
        self.submit(
            token,
            Op::LoadAnnotation {
                path,
                frame: self.annotate.frame_index(),
            },
        );
    }

    fn load_annotate_labels(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.annotate.labels_token = token;
        self.submit(token, Op::LoadLabels { path });
    }

    fn reload_annotate_frame(&mut self) {
        self.annotate.points.clear();
        self.annotate.dirty = false;
        // A Smart segment request for the previous frame must not land after
        // navigation; the reply token is the fence.
        self.annotate.smart_token = 0;
        self.load_annotate_frame();
        self.load_annotate_annotation();
    }

    pub fn select_annotate_position(&mut self, pos: u32) {
        self.annotate.set_position(pos);
        self.reload_annotate_frame();
    }

    pub(crate) fn step_annotate_time(&mut self, forward: bool) {
        let times = self
            .annotate
            .scan
            .as_ref()
            .and_then(|scan| scan.positions.iter().find(|p| p.pos == self.annotate.pos))
            .map(|position| position.times.clone())
            .unwrap_or_default();
        if times.is_empty() {
            return;
        }
        let index = times
            .iter()
            .position(|time| *time == self.annotate.time)
            .unwrap_or(0);
        let index = if forward {
            (index + 1) % times.len()
        } else {
            index.checked_sub(1).unwrap_or(times.len() - 1)
        };
        self.annotate.time = times[index];
        self.reload_annotate_frame();
    }

    pub(crate) fn step_annotate_channel(&mut self) {
        let channels = self
            .annotate
            .scan
            .as_ref()
            .and_then(|scan| scan.positions.iter().find(|p| p.pos == self.annotate.pos))
            .map(|position| position.channels.clone())
            .unwrap_or_default();
        if channels.is_empty() {
            return;
        }
        let index = channels
            .iter()
            .position(|channel| *channel == self.annotate.channel)
            .unwrap_or(0);
        self.annotate.channel = channels[(index + 1) % channels.len()];
        self.reload_annotate_frame();
    }

    pub(crate) fn step_annotate_roi(&mut self, forward: bool) {
        let rois = self
            .annotate
            .scan
            .as_ref()
            .and_then(|scan| scan.positions.iter().find(|p| p.pos == self.annotate.pos))
            .map(|position| position.rois.iter().map(|roi| roi.roi).collect::<Vec<_>>())
            .unwrap_or_default();
        if rois.is_empty() {
            return;
        }
        let index = rois
            .iter()
            .position(|roi| *roi == self.annotate.roi)
            .unwrap_or(0);
        let index = if forward {
            (index + 1) % rois.len()
        } else {
            index.checked_sub(1).unwrap_or(rois.len() - 1)
        };
        self.annotate.roi = rois[index];
        self.reload_annotate_frame();
    }

    pub fn set_annotate_tool(&mut self, tool: crate::annotate::Tool) {
        self.annotate.tool = tool;
    }

    pub fn adjust_brush(&mut self, delta: f32) {
        self.annotate.brush_size = (self.annotate.brush_size + delta * 2.0).clamp(2.0, 48.0);
    }

    pub fn annotate_interact(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.annotate.interact(x, y, w, h);
    }

    pub fn clear_annotation_mask(&mut self) {
        self.annotate.clear_mask();
    }

    pub fn remove_annotation_mask(&mut self) {
        self.annotate.remove_mask();
    }

    pub fn save_annotation(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        if !self.annotate.can_save(true) {
            return;
        }
        let input = match self.annotate.save_input(&workspace) {
            Ok(input) => input,
            Err(error) => {
                self.annotate.error = Some(error);
                return;
            }
        };
        let token = self.token();
        self.annotate.save_token = token;
        self.annotate.submitted_revision = self.annotate.revision;
        self.annotate.error = None;
        self.submit(token, Op::SaveAnnotation { input });
    }

    pub fn run_smart_segment(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(input) = self.annotate.smart_input(&workspace) else {
            self.annotate.smart_error =
                Some("Add at least one foreground point first.".to_string());
            return;
        };
        let token = self.token();
        self.annotate.smart_token = token;
        self.annotate.smart_error = None;
        self.submit(token, Op::SmartSegment { input });
    }

    pub fn clear_smart_points(&mut self) {
        self.annotate.points.clear();
    }

    pub fn select_annotate_label(&mut self, id: String) {
        self.annotate.selected_label = Some(id);
        self.annotate.mark_dirty();
    }

    pub fn add_annotation_label(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let Some(labels) = self.annotate.add_label_input() else {
            self.annotate.error = Some("Enter a unique label name.".to_string());
            return;
        };
        let token = self.token();
        self.annotate.labels_save_token = token;
        self.annotate.error = None;
        self.submit(token, Op::SaveLabels { path, labels });
    }

    // -- Analysis ----------------------------------------------------------

    fn ensure_analysis(&mut self) -> bool {
        if self.workspace_path().is_none() {
            return false;
        }
        let mut changed = false;
        if !self.analysis.latest_loaded && self.analysis.error.is_none() {
            self.load_analysis_latest();
            changed = true;
        }
        if !self.analysis.manifest_loaded && self.analysis.manifest_error.is_none() {
            self.refresh_analysis_results();
            changed = true;
        }
        if self.analysis.inference.is_none() && self.analysis.inference_error.is_none() {
            self.check_inference_health();
            changed = true;
        }
        changed
    }

    pub fn load_analysis_latest(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.latest_token = token;
        self.submit(token, Op::AnalysisLatest { path });
    }

    pub fn refresh_analysis_results(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.results_token = token;
        self.submit(token, Op::AnalysisResults { path: path.clone() });
        self.refresh_analysis_manifest();
    }

    fn refresh_analysis_manifest(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.manifest_token = token;
        self.submit(token, Op::AnalysisRunManifest { path });
    }

    pub fn start_analysis(&mut self) {
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.start_token = token;
        self.analysis.starting = true;
        self.analysis.error = None;
        self.analysis.request_id = None;
        self.submit(
            token,
            Op::StartAnalysis {
                request: lisca_native::runtime::AnalysisStartRequestV1 {
                    request_id: format!("analysis-{token}"),
                    workspace_path: path,
                },
                generation: self.worker.generation(),
            },
        );
    }

    pub fn cancel_analysis(&mut self) {
        let Some(request_id) = self.analysis.request_id.clone() else {
            return;
        };
        let token = self.token();
        self.analysis.cancel_token = token;
        self.submit(token, Op::CancelAnalysis { request_id });
    }

    pub fn check_for_updates(&mut self) {
        self.updates.check();
    }

    pub fn install_update(&mut self) {
        self.updates.install();
    }

    pub fn check_inference_health(&mut self) {
        let token = self.token();
        self.analysis.health_token = token;
        self.inference_settings.health_token = token;
        self.submit(token, Op::InferenceHealth);
    }

    // -- Settings: control, MCP, inference --------------------------------

    pub fn control_pause(&mut self, workspace: &str) {
        self.control.pause(workspace);
    }

    pub fn control_takeover(&mut self, workspace: &str) {
        self.control.takeover(workspace);
    }

    pub fn control_handback(&mut self, workspace: &str) {
        self.control.handback(workspace);
    }

    pub fn control_stop(&mut self, workspace: &str) {
        self.control.stop(workspace);
    }

    pub fn enable_mcp(&mut self) {
        self.control.mcp.set_enabled(true);
    }

    pub fn disable_mcp(&mut self) {
        self.control.mcp.set_enabled(false);
    }

    pub fn apply_mcp_settings(&mut self) {
        self.control.mcp.apply();
    }

    pub fn regenerate_mcp_token(&mut self) {
        self.control.mcp.regenerate_token();
    }

    pub fn toggle_mcp_token(&mut self) {
        self.control.mcp.reveal_token = !self.control.mcp.reveal_token;
    }

    pub fn copy_mcp_config(&mut self, tx: &mut Tx) {
        self.control.mcp.copy_client_config(tx);
    }

    pub fn set_inference_provider(&mut self, provider: lisca_native::runtime::InferenceProviderV1) {
        self.inference_settings.provider = provider;
        self.inference_settings.error = None;
        self.inference_settings.status = None;
    }

    pub fn save_inference(&mut self) {
        let token = self.token();
        self.inference_settings.configure_token = token;
        self.inference_settings.saving = true;
        self.inference_settings.error = None;
        self.submit(
            token,
            Op::InferenceConfigure {
                config: self.inference_settings.config_input(),
            },
        );
    }

    pub fn load_reference_sets(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            self.inference_settings.references_error =
                Some("Open a workspace to inspect its reference sets.".to_string());
            return;
        };
        let token = self.token();
        self.inference_settings.references_token = token;
        self.inference_settings.references_error = None;
        self.submit(
            token,
            Op::InferenceReferencesList {
                query: InferenceSettingsState::references_query(&workspace),
            },
        );
    }

    pub fn build_references(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            self.inference_settings.error =
                Some("Open a workspace before building a reference set.".to_string());
            return;
        };
        let Some(request) = self.inference_settings.build_request(&workspace) else {
            self.inference_settings.error =
                Some("Enter a reference set name and open a workspace.".to_string());
            return;
        };
        let token = self.token();
        self.inference_settings.build_token = token;
        self.inference_settings.error = None;
        self.submit(token, Op::InferenceReferencesBuild { request });
    }

    fn ensure_settings(&mut self) -> bool {
        let workspace = self.workspace_path();
        let mut changed = self.control.refresh(workspace.as_deref());
        changed |= self.control.mcp.refresh();
        if !self.inference_settings.loaded
            && self.inference_settings.health_error.is_none()
            && !self.inference_settings.saving
        {
            self.check_inference_health();
            changed = true;
        } else if workspace.is_some()
            && self.inference_settings.references_token == 0
            && self.inference_settings.references_error.is_none()
        {
            self.load_reference_sets();
            changed = true;
        }
        changed
    }

    fn refresh_analysis_task(&mut self) -> bool {
        let Some(workspace) = self.workspace_path() else {
            return false;
        };
        let mut best = None;
        for task in self.core.list_tasks().unwrap_or_default() {
            if task.kind.starts_with("analysis")
                && task.workspace_path == workspace
                && best
                    .as_ref()
                    .map(|best: &lisca_native::runtime::TaskSummaryV1| {
                        task.created_at_ms > best.created_at_ms
                    })
                    .unwrap_or(true)
            {
                best = Some(task);
            }
        }
        let detail = best.and_then(|task| self.core.task(&task.task_id).ok());
        self.analysis.accept_task(detail)
    }

    pub fn retry_analysis_step(&mut self, step_id: String) {
        match self.core.retry_step(&step_id) {
            Ok(detail) => {
                self.analysis.accept_task(Some(detail));
                self.analysis.error = None;
            }
            Err(error) => self.analysis.error = Some(error.to_string()),
        }
    }

    // -- Task Center -------------------------------------------------------

    pub fn refresh_tasks(&mut self) {
        self.tasks.refresh(&self.core, self.clock);
    }

    pub fn toggle_task_auto_refresh(&mut self) {
        self.tasks.auto_refresh = !self.tasks.auto_refresh;
        if self.tasks.auto_refresh {
            self.refresh_tasks();
        }
    }

    pub fn select_task(&mut self, task_id: String) {
        self.tasks.select(&self.core, task_id);
    }

    pub fn cancel_selected_task(&mut self) {
        let Some(id) = self.tasks.selected_id.clone() else {
            return;
        };
        match self.core.cancel_task(&id) {
            Ok(detail) => {
                self.tasks.accept_task(detail);
                self.refresh_tasks();
            }
            Err(error) => self.tasks.command_error(error),
        }
    }

    pub fn dismiss_selected_task(&mut self) {
        let Some(id) = self.tasks.selected_id.clone() else {
            return;
        };
        match self.core.dismiss_task(&id) {
            Ok(detail) => {
                self.tasks.accept_task(detail);
                self.refresh_tasks();
            }
            Err(error) => self.tasks.command_error(error),
        }
    }

    pub fn retry_task_step(&mut self, step_id: String) {
        match self.core.retry_step(&step_id) {
            Ok(detail) => {
                self.tasks.accept_task(detail);
                self.refresh_tasks();
            }
            Err(error) => self.tasks.command_error(error),
        }
    }

    pub fn cancel_task_step(&mut self, step_id: String) {
        match self.core.cancel_step(&step_id) {
            Ok(detail) => {
                self.tasks.accept_task(detail);
                self.refresh_tasks();
            }
            Err(error) => self.tasks.command_error(error),
        }
    }

    // -- Replies and polling ----------------------------------------------

    fn accept_reply(&mut self, reply: Reply) -> bool {
        let token = reply.token;
        match reply.kind {
            ReplyKind::Summary(result) => match result {
                Ok(summary) => {
                    let accepted = self.workspace.accept_summary(token, summary);
                    if accepted {
                        self.notice = None;
                        if self.workspace_source_path.text.trim().is_empty() {
                            if let Some(source) = self.workspace.source() {
                                self.workspace_source_path =
                                    TextEdit::new(source.path().to_string());
                            }
                        }
                        let desired = self.workspace.source().cloned();
                        if self.align.source != desired {
                            match desired {
                                Some(source) => {
                                    self.align.set_source(source);
                                }
                                None => self.align.reset(),
                            }
                        }
                    }
                    accepted
                }
                Err(error) => self.workspace.accept_error(token, error.to_string()),
            },
            ReplyKind::Assay(result) => match result {
                Ok(document) => self.metadata.accept_document(token, document),
                Err(error) => self.metadata.accept_load_error(token, error.to_string()),
            },
            ReplyKind::SaveAssay(result) => match result {
                Ok(saved) => {
                    let accepted = self.metadata.accept_saved(token, saved);
                    if accepted {
                        self.refresh_workspace();
                    }
                    accepted
                }
                Err(error) => self.metadata.accept_save_error(token, error.to_string()),
            },
            ReplyKind::Source(result) => match result {
                Ok(axes) => self.align.accept_source(token, axes),
                Err(error) => self.align.accept_source_error(token, error.to_string()),
            },
            ReplyKind::Frame(result) => match result {
                Ok(frame) => {
                    let accepted = self.align.accept_frame(token, frame);
                    if accepted {
                        self.load_saved_align();
                    }
                    accepted
                }
                Err(error) => self.align.accept_frame_error(token, error.to_string()),
            },
            ReplyKind::Detection(result) => match result {
                Ok(detection) => self.align.accept_detection(token, detection),
                Err(error) => self.align.accept_detection_error(token, error.to_string()),
            },
            ReplyKind::SaveBbox(result) => match result {
                Ok(_) => {
                    let count = self
                        .align
                        .detection
                        .as_ref()
                        .map(|detection| detection.count as usize)
                        .unwrap_or(0);
                    let accepted = self.align.accept_saved(token, count);
                    if accepted {
                        self.load_saved_align();
                        self.refresh_workspace();
                    }
                    accepted
                }
                Err(error) => self.align.accept_save_error(token, error.to_string()),
            },
            ReplyKind::RoiScan(result) => match result {
                Ok(scan) => {
                    let accepted = self.annotate.accept_scan(token, scan);
                    if accepted {
                        self.annotate.dirty = false;
                        self.load_annotate_frame();
                        self.load_annotate_annotation();
                        self.load_annotate_labels();
                    }
                    accepted
                }
                Err(error) => self.annotate.accept_scan_error(token, error.to_string()),
            },
            ReplyKind::RoiFrame(result) => match result {
                Ok(frame) => self.annotate.accept_frame(token, frame),
                Err(error) => self.annotate.accept_frame_error(token, error.to_string()),
            },
            ReplyKind::Annotation(result) => match result {
                Ok(loaded) => {
                    let mask = match loaded.mask {
                        Some(mask) => match crate::imaging::MaskBuf::from_png(
                            &mask.bytes,
                            mask.width,
                            mask.height,
                        ) {
                            Ok(mask) => Some(mask),
                            Err(error) => {
                                self.annotate.error = Some(error);
                                None
                            }
                        },
                        None => None,
                    };
                    self.annotate.accept_annotation(
                        token,
                        loaded.annotation.classification_label_id,
                        mask,
                    )
                }
                Err(error) => {
                    self.annotate.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::SaveAnnotation(result) => match result {
                Ok(_) => {
                    let accepted = self.annotate.accept_save(token);
                    if accepted {
                        self.refresh_workspace();
                    }
                    accepted
                }
                Err(error) => self.annotate.accept_save_error(token, error.to_string()),
            },
            ReplyKind::Labels(result) => match result {
                Ok(labels) => self.annotate.accept_labels(token, labels),
                Err(error) => {
                    self.annotate.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::SaveLabels(result) => match result {
                Ok(labels) => {
                    let accepted = self.annotate.accept_saved_labels(token, labels);
                    if accepted {
                        if let Some(last) = self.annotate.labels.last() {
                            self.annotate.selected_label = Some(last.id.clone());
                        }
                    }
                    accepted
                }
                Err(error) => {
                    self.annotate.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::SmartSegment(result) => match result {
                Ok(mask) => self.annotate.accept_smart(token, mask),
                Err(error) => self.annotate.accept_smart_error(token, error.to_string()),
            },
            ReplyKind::CropStarted(result) => match result {
                Ok(started) => {
                    let request_id = started.request_id.clone();
                    let accepted = self.align.accept_crop_started(token, request_id.clone());
                    if !accepted {
                        // The reply arrived after a workspace switch (or another
                        // start superseded it); the native task is still running
                        // and the UI can no longer own it.
                        let _ = self.core.cancel_crop(&request_id);
                    }
                    accepted
                }
                Err(error) => self.align.accept_crop_error(token, error.to_string()),
            },
            ReplyKind::CropCancelled(result) => match result {
                Ok(progress) => self.align.accept_crop_cancelled(token, progress),
                Err(error) => self.align.accept_crop_error(token, error.to_string()),
            },
            ReplyKind::AnalysisStarted(result) => match result {
                Ok(progress) => {
                    let request_id = progress.request_id.clone();
                    let accepted = self.analysis.accept_start(token, progress);
                    if !accepted {
                        // Late after a workspace switch: do not leave the
                        // native analysis running with no UI owner.
                        let _ = self.core.cancel_analysis(&request_id);
                    }
                    accepted
                }
                Err(error) => self.analysis.accept_start_error(token, error.to_string()),
            },
            ReplyKind::AnalysisCancelled(result) => match result {
                Ok(progress) => self.analysis.accept_cancelled(token, progress),
                Err(error) => self.analysis.accept_cancel_error(token, error.to_string()),
            },
            ReplyKind::AnalysisLatest(result) => match result {
                Ok(progress) => self.analysis.accept_latest(token, progress),
                Err(error) => {
                    self.analysis.latest_loaded = true;
                    self.analysis.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::AnalysisResults(result) => match result {
                Ok(results) => self.analysis.accept_results(token, results),
                Err(error) => {
                    self.analysis.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::AnalysisRunManifest(result) => match result {
                Ok(files) => self.analysis.accept_manifest(token, files),
                Err(error) => self
                    .analysis
                    .accept_manifest_error(token, error.to_string()),
            },
            ReplyKind::InferenceHealth(result) => match result {
                Ok(health) => {
                    let analysis = self.analysis.accept_health(token, Ok(health.clone()));
                    let settings = self.inference_settings.accept_health(token, health);
                    if (analysis || settings)
                        && self
                            .inference_settings
                            .health
                            .as_ref()
                            .map(|health| health.configured)
                            == Some(false)
                    {
                        self.notice = Some(
                            "Label-free inference has no provider configured; no labels will be invented."
                                .to_string(),
                        );
                    }
                    analysis || settings
                }
                Err(error) => {
                    let message = error.to_string();
                    let analysis = self.analysis.accept_health(token, Err(message.clone()));
                    let settings = self.inference_settings.accept_health_error(token, message);
                    analysis || settings
                }
            },
            ReplyKind::InferenceConfigured(result) => match result {
                Ok(health) => {
                    let accepted = self.inference_settings.accept_configured(token, health);
                    if accepted {
                        self.notice = None;
                    }
                    accepted
                }
                Err(error) => self
                    .inference_settings
                    .accept_configure_error(token, error.to_string()),
            },
            ReplyKind::InferenceReferences(result) => match result {
                Ok(references) => self.inference_settings.accept_references(token, references),
                Err(error) => self
                    .inference_settings
                    .accept_references_error(token, error.to_string()),
            },
            ReplyKind::InferenceReferencesBuilt(result) => match result {
                Ok(reference) => self.inference_settings.accept_built(token, reference),
                Err(error) => self
                    .inference_settings
                    .accept_build_error(token, error.to_string()),
            },
            ReplyKind::Superseded => false,
        }
    }

    fn poll_crop(&mut self, now: f64) -> bool {
        let _ = now;
        let Some(request_id) = self.align.crop.request_id.clone() else {
            return false;
        };
        match self.core.crop_progress(&request_id) {
            Ok(Some(progress)) => {
                let terminal = matches!(
                    progress.status,
                    CropStatusV1::Completed | CropStatusV1::Cancelled | CropStatusV1::Error
                );
                let changed = self.align.accept_crop_progress(progress);
                if changed && terminal {
                    self.refresh_workspace();
                }
                changed
            }
            Ok(None) => false,
            Err(error) => {
                self.align.crop.error = Some(error.to_string());
                false
            }
        }
    }

    fn poll_analysis(&mut self) -> bool {
        let Some(request_id) = self.analysis.request_id.clone() else {
            return false;
        };
        match self.core.analysis_progress(&request_id) {
            Ok(Some(progress)) => {
                let terminal = !matches!(
                    progress.status,
                    lisca_native::runtime::AnalysisStatusV1::Queued
                        | lisca_native::runtime::AnalysisStatusV1::Running
                );
                let changed = self.analysis.accept_progress(progress);
                if changed {
                    self.refresh_analysis_task();
                    if terminal {
                        self.refresh_analysis_results();
                    }
                }
                changed
            }
            Ok(None) => false,
            Err(error) => {
                self.analysis.error = Some(error.to_string());
                false
            }
        }
    }

    fn ensure_route(&mut self) -> bool {
        match self.route() {
            Route::Metadata => {
                if self.metadata.document.is_none()
                    && !self.metadata.loading
                    && self.metadata.error.is_none()
                    && self.workspace_path().is_some()
                {
                    self.load_metadata();
                    return true;
                }
                false
            }
            Route::Align => self.ensure_align(),
            Route::Annotate => self.ensure_annotate(),
            Route::Analysis => self.ensure_analysis(),
            Route::Tasks => {
                if self.tasks.tasks.is_empty() && self.tasks.last_refresh == 0.0 {
                    self.refresh_tasks();
                    return true;
                }
                false
            }
            Route::Settings => self.ensure_settings(),
            Route::Assay => false,
        }
    }

    /// The runtime's poll hook: land worker replies, progress, and periodic
    /// task refreshes without blocking the window.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.clock = now;
        let mut changed = false;
        for reply in self.worker.drain() {
            changed |= self.accept_reply(reply);
        }
        changed |= self.poll_crop(now);
        changed |= self.poll_analysis();
        changed |= self.control.refresh(self.workspace_path().as_deref());
        changed |= self.control.mcp.refresh();
        changed |= self.updates.poll();
        if let Some(installed) = self.updates.take_relaunch() {
            match launch_installed(&installed) {
                Ok(()) => tx.quit(),
                Err(error) => self.updates.error = Some(error),
            }
        }
        if changed {
            changed |= self.ensure_route();
        }
        if self.route() == Route::Settings || self.control.needs_wake() || self.updates.busy() {
            tx.wake_at(now + 0.5);
        }
        if self.tasks.auto_refresh
            && self.tasks.has_active()
            && now - self.tasks.last_refresh >= 0.5
        {
            changed |= self.tasks.refresh(&self.core, now);
        }
        if self.align.crop.active() || self.analysis.active() {
            tx.wake_at(now + 0.2);
        }
        if self.tasks.auto_refresh && self.tasks.has_active() {
            tx.wake_at(now + 0.5);
        }
        changed
    }
}

fn development_build() -> bool {
    std::env::current_exe()
        .map(|path| {
            let text = path.to_string_lossy();
            text.contains("/target/debug/") || text.contains("/target/release/")
        })
        .unwrap_or(false)
}

fn app_mcp_config_path() -> Option<PathBuf> {
    rune::dirs::AppDirs::new("com.lisca.app").map(|dirs| dirs.config().join("mcp.json"))
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // Stops and joins the loopback listener; the persisted opt-in stays so
        // the next launch can restore it.
        self.control.shutdown();
    }
}

fn crop_source(source: SourceDescriptorV1) -> CropSourceV1 {
    match source {
        SourceDescriptorV1::Folder {
            path,
            subfolder_template,
            filename_template,
        } => CropSourceV1::Folder {
            path,
            subfolder_template,
            filename_template,
        },
        SourceDescriptorV1::Nd2 { path } => CropSourceV1::Nd2 { path },
        SourceDescriptorV1::Czi { path } => CropSourceV1::Czi { path },
    }
}

/// Secret-free workspace tag so crop request ids cannot collide across
/// workspaces while still identifying the attempt.
fn workspace_tag(workspace_path: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in workspace_path.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

fn setup(s: &mut Desktop, waker: Waker) {
    s.install_waker(waker);
}

pub fn view(s: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let p = Paint::for_cx(cx);
    let stage = s.workspace_stage();
    let body = match s.route() {
        Route::Assay => crate::workspace::page(
            &s.workspace,
            p,
            &s.workspace_source_path,
            &s.workspace_source_subfolder,
            &s.workspace_source_filename,
        ),
        Route::Metadata => crate::metadata::page(&s.metadata, p, s.workspace_path().is_some()),
        Route::Align => {
            crate::align::page(&s.align, p, s.workspace_path().as_deref(), stage.as_deref())
        }
        Route::Annotate => crate::annotate::page(&s.annotate, p, s.workspace_path().as_deref()),
        Route::Analysis => crate::analysis::page(
            &s.analysis,
            p,
            s.workspace_path().as_deref(),
            s.workspace
                .summary
                .as_ref()
                .and_then(|summary| summary.assay.as_ref())
                .map(|assay| assay.assay_type.as_str()),
        ),
        Route::Tasks => crate::tasks::page(&s.tasks, p),
        Route::Settings => crate::settings::page(
            &s.control,
            &s.inference_settings,
            &s.updates,
            p,
            s.workspace_path().as_deref(),
        ),
    };

    let header = row()
        .key("header")
        .w_full()
        .gap(space::S3)
        .padding(space::S3)
        .child(
            col()
                .gap(1.0)
                .child(text(TITLE).font(type_::TITLE).color(p.t.text))
                .child(
                    text("Live-cell single-cell analysis")
                        .font(type_::LABEL)
                        .color(p.t.text_secondary),
                ),
        )
        .child(
            text(
                s.workspace
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "No workspace".to_string()),
            )
            .key("header-workspace")
            .font(type_::LABEL)
            .color(p.t.text_secondary)
            .grow(1.0)
            .truncate(),
        )
        .child(ui::press_if(
            true,
            text(format!("Control · {}", s.control.summary()))
                .key("header-control")
                .font(type_::LABEL)
                .color(if s.control.needs_wake() {
                    p.accent
                } else {
                    p.t.text_secondary
                })
                .role("button")
                .label("Open control settings"),
            |s, _| s.select_route(Route::Settings),
        ))
        .child(ui::press_if(
            true,
            ui::button(p, "header-open", "Open workspace…", true, false),
            |s, tx| s.open_workspace_dialog(tx),
        ))
        .child(ui::press_if(
            s.workspace.path.is_some(),
            ui::button(p, "header-refresh", "Refresh", !s.workspace.loading, false),
            |s, _| s.refresh_workspace(),
        ));

    let mut notice = None;
    if let Some(text_value) = &s.notice {
        notice = Some(ui::status(p, "notice", text_value.clone()));
    }

    let workspace_open = s.workspace_path().is_some();
    let mut root = col().w_full().h_full().fill(p.t.bg).child(header).child(
        row()
            .w_full()
            .min_h(0.0)
            .grow(1.0)
            .gap(space::S2)
            .padding(space::S2)
            .child(ui::navigation(
                p,
                s.route(),
                stage.as_deref(),
                workspace_open,
            ))
            .child(
                col()
                    .key("content")
                    .grow(1.0)
                    .min_h(0.0)
                    .min_w(0.0)
                    .padding(space::S2)
                    .child(body),
            ),
    );
    if let Some(notice) = notice {
        root = root.child(
            row()
                .w_full()
                .padding(space::S2)
                .border_sides([1.0, 0.0, 0.0, 0.0], p.t.separator)
                .child(notice),
        );
    }
    root
}

pub fn run() {
    rune::run(AppSpec::<Desktop> {
        setup: Some(setup),
        poll: Some(Desktop::poll),
        ..AppSpec::new(TITLE, WINDOW_SIZE, Desktop::from_env, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_request_workspace_tags_do_not_collide_across_workspaces() {
        let first = workspace_tag("/data/workspace-a");
        let second = workspace_tag("/data/workspace-b");
        assert_ne!(first, second);
        assert!(!first.contains("/data"));
    }

    #[test]
    fn one_window_owns_one_core_and_one_worker() {
        let desktop = Desktop::new();
        assert_eq!(desktop.route(), Route::Assay);
        assert!(desktop.core.runtime_host().is_some());
        assert_eq!(desktop.next_token, 1);
    }

    #[test]
    fn opening_a_workspace_resets_stage_state() {
        let mut desktop = Desktop::new();
        desktop.metadata.dirty = true;
        desktop.align.pos = 9;
        let temp = tempfile::tempdir().expect("temp");
        desktop.open_workspace(temp.path().to_path_buf());
        assert!(!desktop.metadata.dirty);
        assert_eq!(desktop.align.pos, 0);
        assert!(desktop.workspace.path.is_some());
    }

    #[test]
    fn folder_templates_come_from_the_visible_fields() {
        let mut desktop = Desktop::new();
        desktop.workspace_source_subfolder = TextEdit::new("Well{w}");
        desktop.workspace_source_filename = TextEdit::new("frame_{t}.png");
        desktop.apply_source_path(PathBuf::from("/fixtures/source"), true);
        match &desktop.workspace.source_override {
            Some(SourceDescriptorV1::Folder {
                subfolder_template,
                filename_template,
                ..
            }) => {
                assert_eq!(subfolder_template, "Well{w}");
                assert_eq!(filename_template, "frame_{t}.png");
            }
            other => panic!("expected a folder source, got {other:?}"),
        }
    }

    #[test]
    fn source_text_requires_an_acquisition_path() {
        let mut desktop = Desktop::new();
        desktop.workspace_source_path = TextEdit::new("");
        desktop.apply_source_text();
        assert!(desktop.workspace.error.is_some());
    }

    #[test]
    fn opening_a_workspace_advances_the_start_generation() {
        let mut desktop = Desktop::new();
        let before = desktop.worker.generation();
        let temp = tempfile::tempdir().expect("temp");
        desktop.open_workspace(temp.path().to_path_buf());
        assert!(desktop.worker.generation() > before);
    }
}
