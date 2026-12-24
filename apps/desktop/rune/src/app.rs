//! The desktop runtime host, application state, and the window shell.
//!
//! One `Arc<NativeRuntime>` (one task scheduler and one Tokio executor) is
//! shared by every stage and by the single background worker. Stage state lives
//! in its own module and is changed by named methods; direct core operations
//! remain the source of truth for workspace files and task state.

use std::{
    io,
    path::PathBuf,
    sync::{mpsc, Arc},
};

use lisca_native::runtime::{CropRequestV1, CropSourceV1, CropStatusV1};
use lisca_native::{NativeInterface, NativeRuntime, SourceDescriptorV1};
use rune::{
    col, el, row, text, AppSpec, Color, Cx, El, FileDialogOptions, FileDialogResult, TextStyle, Tx,
    Waker,
};

use crate::align::AlignState;
use crate::analysis::AnalysisState;
use crate::annotate::{AnnotateState, NavigationAxis};
use crate::control::ControlState;
use crate::inference_settings::InferenceSettingsState;
use crate::metadata::MetadataState;
use crate::route::{Navigation, Route};
use crate::tasks::TaskCenterState;
use crate::ui::{self, Paint};
use crate::updater::{launch_installed, UpdateState};
use crate::worker::{Op, Reply, ReplyKind, Worker};
use crate::workspace::{DialogTarget, WorkspaceState};

mod quick_guide;
pub(crate) mod shortcuts;

pub const TITLE: &str = "LiSCA";
pub const WINDOW_SIZE: (f32, f32) = (1180.0, 820.0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rail {
    Workflow,
    Instrument,
}

#[derive(Clone, Copy)]
enum Destination {
    Stage(Route),
    AlignPosition(u32),
    AnnotationAxis(NavigationAxis, usize),
    AnnotationSite(u32, u32),
    Crop,
    Analyze,
    OpenWorkspace,
    NewWorkspace,
}

struct LeavePrompt {
    destination: Destination,
    save_token: Option<u64>,
    ready: bool,
}

#[derive(Clone, Copy)]
enum ShellDialog {
    Guide,
    Settings(crate::settings::Tab),
    Tasks,
}

struct CropPrompt {
    positions: Vec<u32>,
    existing: Vec<u32>,
}

#[derive(Default)]
struct ShellState {
    compact: bool,
    viewport_height: f32,
    rail_height: f32,
    rail: Option<Rail>,
    dialog: Option<ShellDialog>,
    leave: Option<LeavePrompt>,
    crop_prompt: Option<CropPrompt>,
    dark: Option<bool>,
    expert: bool,
    shortcut_modifier_held: bool,
}

pub struct Desktop {
    pub nav: Navigation,
    pub workspace: WorkspaceState,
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

    shell: ShellState,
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
        Self::with_native_core(core)
    }

    fn with_native_core(core: Arc<NativeRuntime>) -> Self {
        // Unit tests must never make a real feed request.
        if cfg!(test) {
            return Self::with_core(core);
        }
        let mut desktop = Self::with_core_and_updates(core, UpdateState::native());
        // A cargo run has no packaged bundle; do not poll the public feed from
        // development or headless snapshots. The explicit Check button remains.
        if desktop.updates.install_supported && !development_build() {
            desktop.updates.auto_check();
        }
        desktop
    }

    /// A window over an explicit host, without reading the update feed.
    pub fn with_core(core: Arc<NativeRuntime>) -> Self {
        Self::with_core_and_updates(core, UpdateState::disabled())
    }

    fn with_core_and_updates(core: Arc<NativeRuntime>, updates: UpdateState) -> Self {
        let control = ControlState::new(core.clone());
        let worker = Worker::spawn(core.clone());
        let notice = core.runtime_host().is_none().then(|| {
            "The task executor could not start; crop and analysis are unavailable.".to_string()
        });
        Self {
            nav: Navigation::default(),
            workspace: WorkspaceState::default(),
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
            shell: ShellState::default(),
            core,
            worker,
            next_token: 1,
        }
    }

    pub fn from_env() -> Self {
        Self::new().open_env_workspace()
    }

    fn open_env_workspace(mut self) -> Self {
        if let Some(path) = std::env::var_os("LISCA_WORKSPACE").map(PathBuf::from) {
            self.open_workspace(path);
        }
        self
    }

    pub fn install_waker(&mut self, waker: Waker) {
        self.worker.set_waker(&waker);
    }

    pub fn route(&self) -> Route {
        self.nav.current()
    }

    pub fn select_route(&mut self, route: Route) {
        let previous = self.route();
        if self.nav.select(route) {
            if previous == Route::Align && route != Route::Align {
                self.align.detection_token = 0;
                self.align.variation.dismiss();
            }
            self.ensure_route();
        }
    }

    pub(crate) fn select_workflow_step(&mut self, route: Route) {
        self.shell.rail = None;
        if route != self.route() && !self.confirm_leave(Destination::Stage(route)) {
            self.select_route(route);
        }
    }

    fn confirm_leave(&mut self, destination: Destination) -> bool {
        let dirty = match self.route() {
            Route::Metadata => self.metadata.dirty,
            Route::Align => self.align.dirty,
            Route::Annotate => self.annotate.dirty,
            _ => false,
        };
        if dirty {
            self.shell.leave = Some(LeavePrompt {
                destination,
                save_token: None,
                ready: false,
            });
        }
        dirty
    }

    fn save_before_leaving(&mut self) {
        let token = match self.route() {
            Route::Metadata => {
                let before = self.metadata.save_token;
                self.save_metadata();
                (self.metadata.save_token != before).then_some(self.metadata.save_token)
            }
            Route::Align => {
                let before = self.align.save_token;
                self.save_alignment();
                (self.align.save_token != before).then_some(self.align.save_token)
            }
            Route::Annotate => {
                let before = self.annotate.save_token;
                self.save_annotation();
                (self.annotate.save_token != before).then_some(self.annotate.save_token)
            }
            _ => None,
        };
        if let Some(leave) = &mut self.shell.leave {
            leave.save_token = token;
        }
    }

    fn complete_leave_save(&mut self, token: u64, clean: bool) {
        if let Some(leave) = &mut self.shell.leave {
            if leave.save_token == Some(token) {
                leave.save_token = None;
                leave.ready = clean;
            }
        }
    }

    fn discard_before_leaving(&mut self, tx: &mut Tx) {
        match self.route() {
            Route::Metadata => {
                if let Some(document) = self.metadata.document.clone() {
                    self.metadata
                        .accept_document(self.metadata.load_token, document);
                    self.inspect_metadata_source();
                } else {
                    self.metadata.reset();
                }
            }
            Route::Annotate
                if self.shell.leave.as_ref().is_some_and(|leave| {
                    matches!(
                        leave.destination,
                        Destination::AnnotationAxis(..) | Destination::AnnotationSite(..)
                    )
                }) =>
            {
                self.annotate.begin_frame_change();
            }
            Route::Annotate => self.reload_annotate_frame(),
            Route::Align => self.align.discard_grid_draft(),
            _ => {}
        }
        self.finish_leaving(tx);
    }

    fn finish_leaving(&mut self, tx: &mut Tx) {
        if let Some(leave) = self.shell.leave.take() {
            match leave.destination {
                Destination::Stage(route) => self.select_route(route),
                Destination::AlignPosition(pos) => self.move_align_position(pos),
                Destination::AnnotationAxis(axis, index) => self.move_annotate_axis(axis, index),
                Destination::AnnotationSite(pos, roi) => self.move_annotate_site(pos, roi),
                Destination::Crop => self.plan_crop(),
                Destination::Analyze => self.begin_analysis(),
                Destination::OpenWorkspace => {
                    self.choose_workspace_folder(DialogTarget::Workspace, tx)
                }
                Destination::NewWorkspace => self.begin_new_assay(),
            }
        }
    }

    fn open_tasks(&mut self) {
        self.refresh_tasks();
        self.shell.dialog = Some(ShellDialog::Tasks);
    }

    fn open_settings(&mut self) {
        self.ensure_settings();
        self.shell.dialog = Some(ShellDialog::Settings(crate::settings::Tab::Updates));
    }

    pub(crate) fn select_settings_tab(&mut self, tab: crate::settings::Tab) {
        self.shell.dialog = Some(ShellDialog::Settings(tab));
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

    fn reset_workspace_views(&mut self) {
        self.metadata.reset();
        self.align.reset();
        self.annotate.reset();
        self.analysis.reset();
        self.tasks.reset();
    }

    // -- Workspace ---------------------------------------------------------

    fn leave_workspace(&mut self) {
        // A workspace switch stops work that belonged to the old one; the old
        // request ids are not reused. Advance the generation first so a crop or
        // analysis start still queued (or planning) is dropped or cancelled
        // instead of starting against the previous workspace.
        self.worker.advance_generation();
        self.shell.crop_prompt = None;
        self.shell.leave = None;
        if let Some(request_id) = self.align.crop.request_id.clone() {
            let _ = self.core.cancel_crop(&request_id);
        }
        if self.analysis.active() {
            if let Some(request_id) = self.analysis.request_id.as_deref() {
                let _ = self.core.cancel_analysis(request_id);
            }
        }
        self.reset_workspace_views();
        self.workspace.reset();
        self.notice = None;
    }

    pub fn open_workspace(&mut self, path: PathBuf) {
        self.leave_workspace();
        let path = path.canonicalize().unwrap_or(path);
        self.workspace.path = Some(path.clone());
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
        if !self.confirm_leave(Destination::OpenWorkspace) {
            self.choose_workspace_folder(DialogTarget::Workspace, tx);
        }
    }

    pub(crate) fn new_assay(&mut self) {
        if !self.confirm_leave(Destination::NewWorkspace) {
            self.begin_new_assay();
        }
    }

    fn begin_new_assay(&mut self) {
        let assay = self.workspace.assay_choice;
        self.leave_workspace();
        self.workspace.assay_choice = assay;
        self.select_route(Route::Metadata);
    }

    pub(crate) fn choose_output_folder(&mut self, tx: &mut Tx) {
        self.choose_workspace_folder(DialogTarget::NewWorkspace, tx);
    }

    fn choose_workspace_folder(&mut self, target: DialogTarget, tx: &mut Tx) {
        let token = self.token();
        self.workspace.dialog = Some(crate::workspace::DialogRequest { token, target });
        tx.open_folder(
            FileDialogOptions {
                title: if target == DialogTarget::NewWorkspace {
                    "Choose an output folder".to_string()
                } else {
                    "Open LiSCA workspace".to_string()
                },
                ..Default::default()
            },
            move |s: &mut Desktop, result, _| {
                s.accept_dialog(token, target, result);
            },
        );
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
                DialogTarget::Workspace => {
                    self.open_workspace(path);
                    self.select_route(Route::Metadata);
                }
                DialogTarget::NewWorkspace => {
                    if self.route() == Route::Metadata && self.workspace.path.is_none() {
                        self.metadata.choose_output(path);
                    }
                }
                DialogTarget::SourceFile => self.apply_source_path(path, false),
                DialogTarget::SourceFolder => self.apply_source_path(path, true),
            },
            Ok(None) => {}
            Err(error) => self.workspace.error = Some(format!("File dialog failed: {error}")),
        }
    }

    fn apply_source_path(&mut self, path: PathBuf, folder: bool) {
        // A picker can return after navigation. Only the Metadata draft owns a source.
        if self.route() != Route::Metadata {
            return;
        }
        let name = path.display().to_string();
        let source = if folder {
            self.metadata.folder_source(name)
        } else {
            match path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("nd2") => SourceDescriptorV1::Nd2 { path: name },
                Some("czi") => SourceDescriptorV1::Czi { path: name },
                _ => {
                    self.metadata.error = Some("Choose an ND2 or CZI file.".to_string());
                    return;
                }
            }
        };
        if self.metadata.apply_source(&source) {
            self.inspect_metadata_source();
        }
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
        let Some(path) = self.workspace_path().or_else(|| {
            self.metadata
                .output_folder
                .as_ref()
                .map(|path| path.display().to_string())
        }) else {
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
                creating: self.metadata.output_folder.is_some(),
                json: self.metadata.draft.text.clone(),
            },
        );
    }

    pub fn inspect_metadata_source(&mut self) {
        let Some(source) = self.metadata.source_to_inspect() else {
            return;
        };
        let token = self.token();
        self.metadata.begin_inspection(token, source.clone());
        self.submit(token, Op::InspectMetadataSource { source });
    }

    // -- Align -------------------------------------------------------------

    fn ensure_align(&mut self) -> bool {
        let mut changed = false;
        if self.align.source.is_none() {
            if let Some(source) = self.workspace.source().cloned() {
                self.align.set_source(source);
                changed = true;
            } else if self.workspace.summary.is_some() {
                if self.align.source_error.is_some() {
                    return false;
                }
                self.align.source_error = Some("No image source is recorded in Metadata.".into());
                return true;
            }
        }
        if self.align.source.is_some()
            && self.align.axes.is_none()
            && !self.workspace.loading
            && !self.align.source_loading
            && self.align.source_error.is_none()
        {
            self.scan_align_source();
            changed = true;
        }
        if self
            .align
            .axes
            .as_ref()
            .is_some_and(|axes| !axes.positions.is_empty())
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
        self.submit(
            token,
            Op::InspectSource {
                source,
                workspace: self.workspace_path(),
            },
        );
    }

    fn load_align_frame(&mut self) {
        self.align.detection_token = 0;
        self.align.variation.dismiss();
        self.align.sync_drift_fields();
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

    pub(crate) fn preview_variation(&mut self) {
        let Some((frame, patterns)) = self.align.variation_input() else {
            return;
        };
        let token = self.token();
        self.align.variation.token = Some(token);
        if let Err(message) = self.worker.submit(token, Op::Variation { frame, patterns }) {
            self.align.variation.dismiss();
            self.align.save_error = Some(message);
        }
    }

    pub fn detect_align_grid(&mut self) {
        if !self.align.can_detect_grid() {
            return;
        }
        let Some(source) = self.align.source.clone() else {
            return;
        };
        let token = self.token();
        self.align.detection_token = token;
        self.align.detection_time = self.align.time;
        self.align.detection_error = None;
        let input = lisca_native::DetectGridInputV1 {
            source,
            options: lisca_native::DetectGridOptionsV1 {
                frame: self.align.frame_index(),
                shape: self.align.detect_shape,
                ..Default::default()
            },
        };
        self.submit(token, Op::DetectGrid { input });
    }

    pub fn save_alignment(&mut self) {
        if !self.align.can_save_grid() {
            return;
        }
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(input) = self.align.save_input(&workspace) else {
            self.align.save_error =
                Some("No visible ROIs to save. Check the grid spacing and selection.".to_string());
            return;
        };
        let frame_size = self
            .align
            .frame
            .as_ref()
            .map(|frame| (frame.width, frame.height));
        let shift = self.align.bbox_shift();
        let reuse_bbox = self.align.reuse_bbox();
        let token = self.token();
        self.align.save_token = token;
        self.align.save_error = None;
        self.align.saving = true;
        self.align.submitted_revision = self.align.revision;
        self.submit(
            token,
            Op::SaveBbox {
                input,
                reuse_bbox,
                frame_size,
                shift,
            },
        );
    }

    pub fn load_saved_align(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        match self.core.load_align_state(&workspace, self.align.pos) {
            Ok(saved) => {
                self.align.load_snapshot(saved);
                self.align.save_error = None;
            }
            Err(error) => self.align.save_error = Some(error.to_string()),
        }
    }

    pub fn adjust_contrast(&mut self, low: bool, delta: u32) {
        self.align.adjust_contrast(low, delta);
    }

    pub(crate) fn align_step_position(&mut self, forward: bool) {
        let tags = self.align.axis_tags(crate::align::Axis::Position);
        if let Some(pos) = shortcuts::adjacent_tag(tags, self.align.pos, forward) {
            self.choose_align_axis(crate::align::Axis::Position, pos);
        }
    }

    fn move_align_position(&mut self, pos: u32) {
        self.align.begin_position(pos);
        self.load_align_frame();
    }

    pub(crate) fn align_step_time(&mut self, forward: bool) {
        let tags = self.align.axis_tags(crate::align::Axis::Frame);
        if let Some(time) = shortcuts::adjacent_tag(tags, self.align.time, forward) {
            self.choose_align_axis(crate::align::Axis::Frame, time);
        }
    }

    pub(crate) fn choose_align_axis(&mut self, axis: crate::align::Axis, tag: u32) {
        use crate::align::Axis;
        self.align.close_picker();
        if self.align.saving
            || self.align.crop.active()
            || !self.align.axis_tags(axis).contains(&tag)
        {
            return;
        }
        match axis {
            Axis::Position => {
                if self.align.pos != tag && !self.confirm_leave(Destination::AlignPosition(tag)) {
                    self.move_align_position(tag);
                }
                return;
            }
            Axis::Channel if self.align.channel != tag => self.align.channel = tag,
            Axis::Frame if self.align.time != tag => self.align.time = tag,
            Axis::Plane if self.align.z != tag => self.align.z = tag,
            _ => return,
        }
        self.load_align_frame();
    }

    pub fn start_crop(&mut self) {
        if !self.confirm_leave(Destination::Crop) {
            self.plan_crop();
        }
    }

    fn plan_crop(&mut self) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(axes) = self
            .align
            .axes
            .as_ref()
            .filter(|_| !self.align.source_loading)
        else {
            self.align.crop.error = Some("Load the acquisition before cropping.".to_string());
            return;
        };
        if self.align.crop_scope_error.is_some() {
            return;
        }
        let mut positions = self
            .core
            .list_saved_bbox_positions(&workspace)
            .unwrap_or_else(|_| {
                self.workspace
                    .summary
                    .as_ref()
                    .map(|summary| summary.bbox_positions.clone())
                    .unwrap_or_default()
            });
        if positions.is_empty() {
            self.align.crop.error = Some("Save alignment before cropping.".to_string());
            return;
        }
        positions.retain(|position| axes.positions.contains(position));
        if positions.is_empty() {
            self.align.crop.error = Some("No assay positions have saved alignment.".to_string());
            return;
        }
        let existing: Vec<_> = positions
            .iter()
            .copied()
            .filter(|pos| self.core.roi_pos_exists(&workspace, *pos))
            .collect();
        if !existing.is_empty() {
            self.shell.crop_prompt = Some(CropPrompt {
                positions,
                existing,
            });
            return;
        }
        self.run_crop(positions, false);
    }

    fn confirm_crop(&mut self, overwrite: bool) {
        if let Some(prompt) = self.shell.crop_prompt.take() {
            self.run_crop(prompt.positions, overwrite);
        }
    }

    fn run_crop(&mut self, positions: Vec<u32>, overwrite: bool) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(source) = self.align.source.clone() else {
            self.align.crop.error = Some("No acquisition source is selected.".to_string());
            return;
        };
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
            overwrite,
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

    pub(crate) fn reload_annotate_frame(&mut self) {
        self.annotate.begin_frame_change();
        self.load_annotate_frame();
        self.load_annotate_annotation();
    }

    pub fn select_annotate_position(&mut self, pos: u32) {
        self.annotate.set_position(pos);
        self.reload_annotate_frame();
    }

    pub(crate) fn choose_annotate_axis(&mut self, axis: NavigationAxis, index: usize) {
        if self.annotate.smart_token == 0
            && !self.confirm_leave(Destination::AnnotationAxis(axis, index))
        {
            self.move_annotate_axis(axis, index);
        }
    }

    fn move_annotate_axis(&mut self, axis: NavigationAxis, index: usize) {
        if self.annotate.choose_axis_index(axis, index) {
            self.reload_annotate_frame();
        }
    }

    pub(crate) fn step_annotate_roi(&mut self, forward: bool) {
        let Some((pos, roi)) = self.annotate.adjacent_roi(forward) else {
            return;
        };
        if !self.confirm_leave(Destination::AnnotationSite(pos, roi)) {
            self.move_annotate_site(pos, roi);
        }
    }

    fn move_annotate_site(&mut self, pos: u32, roi: u32) {
        if self.annotate.pos != pos {
            self.annotate.set_position(pos);
        }
        self.annotate.roi = roi;
        self.reload_annotate_frame();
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

    pub fn select_annotate_label(&mut self, id: String) {
        self.annotate.selected_label =
            (self.annotate.selected_label.as_ref() != Some(&id)).then_some(id);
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
        if self.workspace_path().is_some()
            && !self.analysis.active()
            && self.analysis.latest_token == 0
            && !self.analysis.latest_loaded
            && self.analysis.error.is_none()
        {
            self.load_analysis_latest();
            return true;
        }
        false
    }

    pub fn load_analysis_latest(&mut self) {
        if self.analysis.active() {
            return;
        }
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.reset();
        self.analysis.latest_token = token;
        if let Err(message) = self.worker.submit(token, Op::AnalysisLatest { path }) {
            self.analysis
                .accept_latest(token, Err(lisca_native::NativeError::unavailable(message)));
        }
    }

    pub fn refresh_analysis_results(&mut self) {
        self.load_analysis_latest();
    }

    fn analysis_changed(&mut self) {
        if !self.analysis.manifest().is_empty() {
            self.load_analysis_preview(true);
        }
    }

    pub(crate) fn can_analyze(&self) -> bool {
        self.analysis.can_start(self.workspace_path().is_some())
            && !self.align.crop.active()
            && self.annotate.ready()
    }

    pub(crate) fn analyze_from_annotate(&mut self) {
        if self.can_analyze() && !self.confirm_leave(Destination::Analyze) {
            self.begin_analysis();
        }
    }

    fn begin_analysis(&mut self) {
        self.start_analysis();
        self.select_route(Route::Analysis);
        self.open_tasks();
    }

    pub(crate) fn save_result_pdf(&mut self, tx: &mut Tx) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let Some(publication) = self.analysis.displayed_publication.clone() else {
            return;
        };
        if self.analysis.export_token.is_some() || self.analysis.active() {
            return;
        }
        let pages = crate::analysis::pdf::pages(&self.analysis);
        if pages.is_empty() {
            return;
        }
        let token = self.token();
        self.analysis.export_token = Some(token);
        self.analysis.export_error = None;
        self.analysis.export_path = None;
        let options = FileDialogOptions {
            title: "Save PDF".into(),
            file_name: Some("results.pdf".into()),
            directory: Some(PathBuf::from(&workspace).join("results")),
            ..Default::default()
        }
        .filter("PDF", &["pdf"]);
        tx.save_file(options, move |s: &mut Desktop, result, _| {
            if s.analysis.export_token != Some(token) {
                return;
            }
            match result {
                Ok(Some(path)) => {
                    let op = Op::SaveResultPdf {
                        workspace,
                        publication,
                        path,
                        pages,
                    };
                    if let Err(message) = s.worker.submit(token, op) {
                        s.analysis.export_token = None;
                        s.analysis.export_error = Some(message);
                    }
                }
                Ok(None) => s.analysis.export_token = None,
                Err(error) => {
                    s.analysis.export_token = None;
                    s.analysis.export_error = Some(error.to_string());
                }
            }
        });
    }

    pub fn start_analysis(&mut self) {
        if self.analysis.active() {
            return;
        }
        let Some(path) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        self.analysis.reset();
        self.analysis.start_token = token;
        self.analysis.starting = true;
        if let Err(message) = self.worker.submit(
            token,
            Op::StartAnalysis {
                request: lisca_native::runtime::AnalysisStartRequestV1 {
                    request_id: format!("analysis-{token}"),
                    workspace_path: path,
                },
                generation: self.worker.generation(),
            },
        ) {
            self.analysis.accept_start_error(token, message);
        }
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
        self.inference_settings.health_token = token;
        self.submit(token, Op::InferenceHealth);
    }

    pub(crate) fn load_analysis_preview(&mut self, force: bool) {
        let Some(workspace) = self.workspace_path() else {
            return;
        };
        let token = self.token();
        if let Some(path) = self.analysis.preview_request(token, force) {
            self.submit(token, Op::AnalysisPlotPreview { workspace, path });
        }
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
        self.control.refresh(self.workspace_path().as_deref())
    }

    fn refresh_analysis_task(&mut self) -> bool {
        if let Some(detail) = &self.analysis.task {
            return self
                .analysis
                .accept_task(self.core.task(&detail.task.task_id).ok());
        }
        let Some(workspace) = self.workspace_path() else {
            return false;
        };
        // A running retry can be older than another, already finished task.
        let best = self
            .core
            .list_tasks()
            .unwrap_or_default()
            .into_iter()
            .filter(|task| task.kind.starts_with("analysis/") && task.workspace_path == workspace)
            .max_by_key(|task| (!task.status.is_terminal(), task.updated_at_ms));
        let detail = best.and_then(|task| self.core.task(&task.task_id).ok());
        self.analysis.accept_task(detail)
    }

    pub fn retry_analysis_step(&mut self, step_id: String) {
        match self.core.retry_step(&step_id) {
            Ok(detail) => self.follow_analysis_retry(&detail),
            Err(error) => self.analysis.error = Some(error.to_string()),
        }
    }

    // A terminal request is no longer polled. Retrying reactivates the task
    // in the scheduler, so reattach both the stage and Task Center paths.
    fn follow_analysis_retry(&mut self, detail: &lisca_native::runtime::TaskDetailV1) {
        let task = &detail.task;
        if !task.kind.starts_with("analysis/")
            || self.workspace_path().as_deref() != Some(&task.workspace_path)
        {
            return;
        }
        // A retry can target an older run. The control register identifies
        // that exact request while it owns the workspace.
        if let Some(op) = self
            .core
            .control()
            .and_then(|control| control.status(&task.workspace_path).operation)
            .filter(|op| op.task_id.as_deref() == Some(&task.task_id))
        {
            self.analysis.reset();
            self.analysis.request_id = Some(op.request_id);
            self.analysis.latest_loaded = true;
        } else {
            self.load_analysis_latest();
        }
        self.analysis.accept_task(Some(detail.clone()));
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
                self.follow_analysis_retry(&detail);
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
                        let desired = self.workspace.source().cloned();
                        if self.align.source != desired && self.align.can_change_source() {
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
                Err(error) => {
                    let accepted = self.workspace.accept_error(token, error.to_string());
                    if accepted {
                        self.notice = None;
                    }
                    accepted
                }
            },
            ReplyKind::Assay(result) => match result {
                Ok(document) => {
                    let accepted = self.metadata.accept_document(token, document);
                    if accepted {
                        self.inspect_metadata_source();
                    }
                    accepted
                }
                Err(error) => self.metadata.accept_load_error(token, error.to_string()),
            },
            ReplyKind::MetadataSource(result) => self.metadata.accept_inspection(token, result),
            ReplyKind::SaveAssay(result) => match result {
                Ok(saved) => {
                    let output = self.metadata.output_folder.clone();
                    let accepted = self.metadata.accept_saved(token, saved);
                    if accepted {
                        if let Some(path) = output {
                            self.workspace.path = Some(path);
                        }
                        self.align.invalidate_source_scope();
                        self.shell.crop_prompt = None;
                        self.refresh_workspace();
                        self.complete_leave_save(token, !self.metadata.dirty);
                    }
                    accepted
                }
                Err(error) => {
                    self.complete_leave_save(token, false);
                    self.metadata.accept_save_error(token, error.to_string())
                }
            },
            ReplyKind::Source(result) => match result {
                Ok(source) => {
                    let axes = source.axes;
                    let first_scan = self.align.axes.is_none();
                    let assay = self
                        .workspace
                        .summary
                        .as_ref()
                        .and_then(|summary| summary.assay.as_ref());
                    let starts_first = matches!(
                        assay.map(|assay| assay.assay_type.as_str()),
                        Some("killing-death-reporter" | "killing-engagement" | "lnp-binding")
                    );
                    let start_time = if first_scan && !starts_first {
                        axes.times.last().copied()
                    } else {
                        None
                    };
                    let accepted = self.align.accept_source(token, axes);
                    if accepted {
                        self.align.crop_scope_error = source.crop_scope_error;
                        if let Some(time) = start_time {
                            self.align.time = time;
                        }
                        self.align.sync_drift_fields();
                    }
                    accepted
                }
                Err(error) => self.align.accept_source_error(token, error.to_string()),
            },
            ReplyKind::Frame(result) => match result {
                Ok(frame) => {
                    let initial_frame = self.align.frame.is_none();
                    let accepted = self.align.accept_frame(token, frame);
                    if accepted && initial_frame && self.align.saved_state.is_none() {
                        self.load_saved_align();
                    }
                    accepted
                }
                Err(error) => self.align.accept_frame_error(token, error.to_string()),
            },
            ReplyKind::Variation(scores) => self.align.variation.accept(token, scores),
            ReplyKind::Detection(result) => match result {
                Ok(detection) => self.align.accept_detection(token, detection),
                Err(error) => self.align.accept_detection_error(token, error.to_string()),
            },
            ReplyKind::SaveBbox(result) => match result {
                Ok(_) => {
                    let accepted = self.align.accept_saved(token);
                    if accepted {
                        self.load_saved_align();
                        self.refresh_workspace();
                        self.complete_leave_save(token, !self.align.dirty);
                    }
                    accepted
                }
                Err(error) => {
                    self.complete_leave_save(token, false);
                    self.align.accept_save_error(token, error.to_string())
                }
            },
            ReplyKind::RoiScan(result) => match result {
                Ok(scan) => {
                    let accepted = self.annotate.accept_scan(token, scan);
                    if accepted && self.annotate.roi_size().is_some() {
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
            ReplyKind::Annotation(_) if token != self.annotate.load_token => false,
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
                    self.annotate.load_token = 0;
                    self.annotate.error = Some(error.to_string());
                    true
                }
            },
            ReplyKind::SaveAnnotation(result) => match result {
                Ok(_) => {
                    let accepted = self.annotate.accept_save(token);
                    if accepted {
                        self.refresh_workspace();
                        self.complete_leave_save(token, !self.annotate.dirty);
                    }
                    accepted
                }
                Err(error) => {
                    self.complete_leave_save(token, false);
                    self.annotate.accept_save_error(token, error.to_string())
                }
            },
            ReplyKind::Labels(_) if token != self.annotate.labels_token => false,
            ReplyKind::Labels(result) => match result {
                Ok(labels) => self.annotate.accept_labels(token, labels),
                Err(error) => {
                    self.annotate.error = Some(error.to_string());
                    false
                }
            },
            ReplyKind::SaveLabels(_) if token != self.annotate.labels_save_token => false,
            ReplyKind::SaveLabels(result) => match result {
                Ok(labels) => {
                    let accepted = self.annotate.accept_saved_labels(token, labels);
                    if accepted {
                        if let Some(last) = self.annotate.labels.last() {
                            self.annotate.select_new_label(last.id.clone());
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
                    if accepted {
                        self.refresh_tasks();
                        self.refresh_analysis_task();
                        self.analysis_changed();
                    } else {
                        // Late after a workspace switch: do not leave the
                        // native analysis running with no UI owner.
                        let _ = self.core.cancel_analysis(&request_id);
                    }
                    accepted
                }
                Err(error) => self.analysis.accept_start_error(token, error.to_string()),
            },
            ReplyKind::AnalysisCancelled(result) => match result {
                Ok(progress) => {
                    let accepted = self.analysis.accept_cancelled(token, progress);
                    if accepted {
                        self.analysis_changed();
                    }
                    accepted
                }
                Err(error) => self.analysis.accept_cancel_error(token, error.to_string()),
            },
            ReplyKind::AnalysisLatest(result) => {
                let accepted = self.analysis.accept_latest(token, result);
                if accepted {
                    self.analysis_changed();
                }
                accepted
            }
            ReplyKind::AnalysisPlotPreview(result) => self.analysis.accept_preview(token, result),
            ReplyKind::ResultPdf(result) => {
                if self.analysis.export_token != Some(token) {
                    return false;
                }
                self.analysis.export_token = None;
                match result {
                    Ok(path) => self.analysis.export_path = Some(path),
                    Err(error) if error.code() == lisca_native::NativeErrorCode::Conflict => {
                        self.analysis.invalidate_results(error);
                    }
                    Err(error) => self.analysis.export_error = Some(error.message().to_owned()),
                }
                true
            }
            ReplyKind::InferenceHealth(result) => match result {
                Ok(health) => self.inference_settings.accept_health(token, health),
                Err(error) => self
                    .inference_settings
                    .accept_health_error(token, error.to_string()),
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
                    // A previous visit to Annotate may have cached an empty ROI scan.
                    if !self.annotate.dirty {
                        self.annotate.reset();
                    }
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
        if !self.analysis.active() {
            return false;
        }
        let Some(request_id) = self.analysis.request_id.clone() else {
            return false;
        };
        match self.core.analysis_progress(&request_id) {
            Ok(Some(progress)) => {
                let changed = self.analysis.accept_progress(progress);
                if changed {
                    self.refresh_analysis_task();
                    self.analysis_changed();
                }
                changed
            }
            Ok(None) => {
                self.analysis.reset();
                self.analysis.error = Some("The analysis task is no longer available.".into());
                true
            }
            Err(error) => {
                if error.code() == lisca_native::NativeErrorCode::Io {
                    // The native progress projection reads the result manifest
                    // after the scheduler finishes. A failed directory listing
                    // must not keep that completed task running in the window.
                    self.refresh_analysis_task();
                }
                self.analysis.accept_poll_error(error)
            }
        }
    }

    fn ensure_route(&mut self) -> bool {
        if self.workspace.opening()
            || (self.workspace.summary.is_none() && self.workspace.error.is_some())
        {
            return false;
        }
        if matches!(
            self.route(),
            Route::Align | Route::Annotate | Route::Analysis
        ) && self
            .workspace
            .summary
            .as_ref()
            .is_some_and(|s| s.assay.is_none())
        {
            return false;
        }
        match self.route() {
            Route::Metadata => {
                if self.workspace.path.is_none() {
                    self.metadata.prepare_draft(self.workspace.assay_choice);
                    return false;
                }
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
        if self.shell.leave.as_ref().is_some_and(|leave| leave.ready) {
            self.finish_leaving(tx);
            changed = true;
        }
        changed |= self.poll_crop(now);
        changed |= self.poll_analysis();
        changed |= self.control.refresh(self.workspace_path().as_deref());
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
        if self.route() == Route::Settings
            || matches!(self.shell.dialog, Some(ShellDialog::Settings(_)))
            || self.control.mcp.attached
            || self.control.needs_wake()
            || self.updates.busy()
        {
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
    let p = Paint::for_theme(s.shell.dark.unwrap_or_else(|| cx.system_dark()));
    cx.foreground(p.t.text);
    cx.focus_ring(1.0, 0.0, p.focus);

    let stage = stage_view(s, p);
    let compact = s.shell.compact;
    let mut body = row().key("shell-body").w_full().h_full().min_h(0.0);
    if !compact {
        body = body.child(rail_padding(Some(ui::navigation(
            p,
            s.route(),
            s.shell.shortcut_modifier_held,
        ))));
    }

    // Give each stage a definite viewport. A percentage-height scroll child
    // cannot resolve against an auto-sized paper column in the Rune engine.
    let viewport_height = if s.shell.viewport_height > 0.0 {
        s.shell.viewport_height
    } else {
        WINDOW_SIZE.1
    };
    let paper_height =
        (viewport_height - 2.0 * ui::SHELL_GUTTER - ui::TOP_BAR_HEIGHT - 12.0).max(0.0);
    let mut sheet = col()
        .key("content")
        .w_full()
        .h(paper_height)
        .min_h(0.0)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(stage.main);
    if let Some(notice) = &s.notice {
        sheet = sheet.child(
            row()
                .w_full()
                .padding(8.0)
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .fill(p.t.card)
                .border_sides([1.0, 0.0, 0.0, 0.0], p.t.separator)
                .child(ui::status(p, "notice", notice.clone())),
        );
    }

    let has_right = stage.right.is_some();
    let rail_top =
        ((viewport_height - 2.0 * ui::SHELL_GUTTER - s.shell.rail_height) / 2.0).max(10.0);
    let right_panel = stage.right.map(|rail| ui::instrument_rail(rail, rail_top));
    body = body.child(
        col()
            .key("main-column")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .py(ui::SHELL_GUTTER)
            .gap(12.0)
            .child(top_bar(s, p, has_right))
            .child(sheet),
    );
    if !compact {
        body = body.child(rail_padding(right_panel));
    } else if let Some(rail) = s.shell.rail {
        let panel = match rail {
            Rail::Workflow => Some(ui::navigation(p, s.route(), s.shell.shortcut_modifier_held)),
            Rail::Instrument => right_panel,
        };
        if let Some(panel) = panel {
            body = body.child(rail_overlay(p, rail, panel));
        }
    }

    if let Some(dialog) = s.shell.dialog {
        body = body.child(shell_dialog(s, p, dialog));
    }
    if let Some(leave) = &s.shell.leave {
        body = body.child(leave_dialog(s, p, leave));
    }
    if let Some(prompt) = &s.shell.crop_prompt {
        body = body.child(crop_dialog(p, prompt));
    }
    if let Some(dialog) = s.align.variation.dialog(p) {
        body = body.child(modal_scrim("align-variation-scrim", dialog));
    }
    col()
        .key("shell")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        // Match the web's immediate page, dialog, and layout updates. Hover and
        // direct interactions keep their own feedback.
        .instant_changes()
        .motion(rune::Spring::NONE)
        .on_key_preview(Desktop::handle_command_key)
        .on_layout_tx(|s: &mut Desktop, [_, _, width, height], tx| {
            let compact = width < 1024.0 || width < height;
            if compact == s.shell.compact && height == s.shell.viewport_height {
                tx.live_only();
            } else {
                if compact != s.shell.compact {
                    s.shell.rail = None;
                }
                s.shell.compact = compact;
                s.shell.viewport_height = height;
                tx.instant();
            }
        })
        .child(body)
}

impl Desktop {
    pub(crate) fn set_instrument_rail_height(&mut self, height: f32, tx: &mut Tx) {
        if self.shell.rail_height == height {
            tx.live_only();
        } else {
            self.shell.rail_height = height;
            tx.instant();
        }
    }
}

fn stage_view(s: &Desktop, p: Paint) -> ui::Stage {
    let mut stage = match s.route() {
        Route::Assay => crate::workspace::stage(&s.workspace, p),
        Route::Metadata => crate::metadata::stage(&s.metadata, p, s.workspace_path().is_some()),
        Route::Align => crate::align::stage(&s.align, p, s.shell.expert),
        Route::Annotate => crate::annotate::stage(
            &s.annotate,
            p,
            s.workspace_path().as_deref(),
            s.shell.expert,
            s.can_analyze(),
        ),
        Route::Analysis => crate::analysis::stage(
            &s.analysis,
            p,
            s.workspace
                .summary
                .as_ref()
                .and_then(|summary| summary.assay.as_ref())
                .map(|assay| assay.assay_type.as_str()),
            s.shell.expert,
        ),
        Route::Tasks => ui::Stage::document(crate::tasks::page(&s.tasks, p)),
        Route::Settings => ui::Stage::document(crate::settings::page(
            &s.control,
            &s.updates,
            p,
            s.workspace_path().as_deref(),
        )),
    };
    if let Some(message) = s.workspace.stage_placeholder(p, s.route()) {
        stage.main = message;
    }
    stage
}

fn top_bar(s: &Desktop, p: Paint, has_right: bool) -> El {
    let mut left = row().grow(1.0).min_w(0.0).items_center().gap(8.0);
    if s.shell.compact {
        left = left.child(
            ui::top_icon(p, "open-workflow-rail", "☰", "Workflow navigation")
                .expanded(s.shell.rail == Some(Rail::Workflow))
                .on_press(|s: &mut Desktop| s.shell.rail = Some(Rail::Workflow)),
        );
    }
    if matches!(s.route(), Route::Annotate | Route::Analysis) {
        left = left.child(
            ui::button(p, Route::Tasks.key(), "Tasks", true, false)
                .shortcut_hint(ui::command_hint("T"))
                .on_press(Desktop::open_tasks),
        );
    }
    if matches!(s.route(), Route::Align | Route::Annotate | Route::Analysis) {
        left = left.child(
            ui::checkbox(p, "header-expert", "Expert", s.shell.expert)
                .shortcut_hint(ui::command_hint("E"))
                .on_press(|s: &mut Desktop| s.shell.expert = !s.shell.expert),
        );
    }
    let mut right = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .justify_end()
        .gap(8.0)
        .child(
            ui::top_icon(p, "header-help", "ⓘ", "Quick guide")
                .focusable(true)
                .press_on_return()
                .on_press(|s: &mut Desktop| s.shell.dialog = Some(ShellDialog::Guide)),
        )
        .child(
            ui::top_icon(p, Route::Settings.key(), "⚙", Route::Settings.title())
                .on_press(Desktop::open_settings),
        )
        .child(
            ui::top_icon(
                p,
                "header-theme",
                if p.dark { "☀" } else { "☾" },
                if p.dark {
                    "Switch to light mode"
                } else {
                    "Switch to dark mode"
                },
            )
            .on_press(move |s: &mut Desktop| s.shell.dark = Some(!p.dark)),
        );
    if s.shell.compact && has_right {
        right = right.child(
            ui::top_icon(p, "open-instrument-rail", "≡", "Instrument controls")
                .expanded(s.shell.rail == Some(Rail::Instrument))
                .on_press(|s: &mut Desktop| s.shell.rail = Some(Rail::Instrument)),
        );
    }
    row()
        .key("header")
        .role("region")
        .label("LiSCA status bar")
        .w_full()
        .h(ui::TOP_BAR_HEIGHT)
        .items_center()
        .px(20.0)
        .gap(12.0)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(left)
        .child(
            text(TITLE)
                .font(TextStyle::new(12.0, 600.0).tracking(2.4))
                .color(p.t.text),
        )
        .child(right)
}

fn rail_padding(content: Option<El>) -> El {
    let mut column = col()
        .w(ui::RAIL_WIDTH)
        .h_full()
        .min_h(0.0)
        .py(ui::SHELL_GUTTER);
    if let Some(content) = content {
        column = column.child(content);
    }
    column
}

fn rail_overlay(p: Paint, rail: Rail, panel: El) -> El {
    let panel = rail_padding(Some(panel))
        .fill(p.t.bg)
        .border(1.0, p.t.card_border)
        .modal(true, |s: &mut Desktop| s.shell.rail = None);
    el().key("rail-overlay")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.35))
        .child(match rail {
            Rail::Workflow => panel.pin(Some(0.0), Some(0.0), None, Some(0.0)),
            Rail::Instrument => panel.pin(None, Some(0.0), Some(0.0), Some(0.0)),
        })
}

fn shell_dialog(s: &Desktop, p: Paint, dialog: ShellDialog) -> El {
    let (title, description, height, content) = match dialog {
        ShellDialog::Guide => return modal_scrim("shell-dialog-scrim", quick_guide::panel(s, p)),
        ShellDialog::Settings(tab) => (
            "Settings",
            "Startup updates and local agent access.",
            374.0,
            crate::settings::tabs(
                tab,
                &s.control,
                &s.updates,
                p,
                s.workspace_path().as_deref(),
            ),
        ),
        ShellDialog::Tasks => {
            let (scope, description) = if s.route() == Route::Annotate {
                (
                    crate::tasks::TaskScope::Crop,
                    "Background crop computations",
                )
            } else {
                (
                    crate::tasks::TaskScope::Analysis,
                    "Background analysis computations",
                )
            };
            let has_tasks = s.tasks.tasks.iter().any(|task| scope.includes(&task.kind));
            let content = col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(crate::tasks::scoped_page(&s.tasks, p, scope));
            (
                "Tasks",
                description,
                if has_tasks { 580.0 } else { 294.0 },
                content,
            )
        }
    };
    let panel = col()
        .w_frac(0.94)
        .max_w(520.0)
        .h_frac(0.92)
        .max_h(height)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut Desktop| s.shell.dialog = None)
        .child(
            col()
                .w_full()
                .padding(20.0)
                .gap(8.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], p.t.separator)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(ui::heading(p, title))
                        .child(
                            ui::top_icon(p, "close-shell-dialog", "×", "Close")
                                .on_press(|s: &mut Desktop| s.shell.dialog = None),
                        ),
                )
                .child(ui::dim(p, description)),
        )
        .child(content);
    modal_scrim("shell-dialog-scrim", panel)
}

fn modal_scrim(key: &'static str, panel: El) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.35))
        .center()
        .child(panel)
}

fn leave_dialog(s: &Desktop, p: Paint, leave: &LeavePrompt) -> El {
    let workspace = s.workspace.path.is_some();
    let (can_save, saving, error) = match s.route() {
        Route::Metadata => (
            s.metadata.can_save(workspace),
            s.metadata.saving,
            s.metadata.error.as_deref(),
        ),
        Route::Align => (
            workspace && s.align.can_save_grid(),
            s.align.saving,
            s.align.save_error.as_deref(),
        ),
        _ => (
            s.annotate.can_save(workspace),
            false,
            s.annotate.error.as_deref(),
        ),
    };
    let busy = leave.save_token.is_some() || saving;
    let mut dialog = ui::card(p, "leave-dialog")
        .w_frac(0.94)
        .max_w(520.0)
        .padding(20.0)
        .gap(12.0)
        .border(1.0, p.t.card_border)
        .role("dialog")
        .label("Unsaved changes")
        .modal(false, |s: &mut Desktop| s.shell.leave = None)
        .child(ui::heading(p, "Unsaved changes"))
        .child(ui::body(p, "Save your changes before leaving this step?"));
    if let Some(error) = error {
        dialog = dialog.child(ui::error(p, "leave-save-error", error));
    }
    dialog = dialog.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                ui::button(p, "leave-cancel", "Cancel", true, false)
                    .on_press(|s: &mut Desktop| s.shell.leave = None),
            )
            .child(ui::press_if(
                !busy,
                ui::button(p, "leave-discard", "Skip Save", true, false),
                |s, tx| s.discard_before_leaving(tx),
            ))
            .child(ui::press_if(
                !busy && can_save,
                ui::button(
                    p,
                    "leave-save",
                    if busy { "Saving…" } else { "Save" },
                    true,
                    true,
                ),
                |s, _| s.save_before_leaving(),
            )),
    );
    modal_scrim("leave-dialog-scrim", dialog)
}

fn crop_dialog(p: Paint, prompt: &CropPrompt) -> El {
    let conflicts = prompt
        .existing
        .iter()
        .map(|pos| format!("Pos{pos}"))
        .collect::<Vec<_>>()
        .join(", ");
    modal_scrim(
        "crop-dialog-scrim",
        ui::card(p, "crop-confirmation")
            .w_frac(0.94)
            .max_w(520.0)
            .padding(20.0)
            .gap(12.0)
            .border(1.0, p.t.card_border)
            .role("dialog")
            .label("Existing crops")
            .modal(false, |s: &mut Desktop| s.shell.crop_prompt = None)
            .child(ui::heading(p, "Existing crops"))
            .child(ui::body(
                p,
                format!("These positions already have crops: {conflicts}."),
            ))
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        ui::button(p, "crop-confirm-cancel", "Cancel", true, false)
                            .on_press(|s: &mut Desktop| s.shell.crop_prompt = None),
                    )
                    .child(
                        ui::button(p, "crop-confirm-skip", "Skip Existing", true, false)
                            .on_press(|s: &mut Desktop| s.confirm_crop(false)),
                    )
                    .child(
                        ui::button(p, "crop-confirm-overwrite", "Overwrite", true, true)
                            .on_press(|s: &mut Desktop| s.confirm_crop(true)),
                    ),
            ),
    )
}

const DEFAULT_THEME_ARGS: [&str; 2] = ["--theme", "light"];

pub fn run() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    if !args.iter().any(|arg| arg == "--theme") {
        args.extend(DEFAULT_THEME_ARGS.map(String::from));
    }
    rune::App::new(window_spec())
        .modifier_keys()
        .args(args)
        .run();
}

pub fn run_mcp(with_window: bool) -> Result<(), String> {
    use lisca_control::ControlHost;

    let core = Arc::new(NativeRuntime::try_new().map_err(|error| error.to_string())?);
    if !with_window {
        return serve_mcp(&ControlHost::new(core));
    }

    let mut desktop = Desktop::with_native_core(core).open_env_workspace();
    desktop.control.mcp.attached = true;
    let host = desktop.control.host.clone();
    let app = rune::App::new(window_spec())
        .modifier_keys()
        .init(move || desktop)
        .args(DEFAULT_THEME_ARGS.map(String::from));
    let app_handle = app.handle();
    let (finished, result) = mpsc::channel();
    std::thread::Builder::new()
        .name("lisca-mcp-stdio".to_string())
        .spawn(move || {
            let _ = finished.send(serve_mcp(&host));
            app_handle.quit();
        })
        .map_err(|error| error.to_string())?;
    app.try_run()?;
    // Closing the window also ends the client session. A thread blocked on
    // stdin must not delay process exit in that case.
    result.try_recv().unwrap_or(Ok(()))
}

fn serve_mcp(host: &lisca_control::ControlHost) -> Result<(), String> {
    lisca_control::serve_stdio(host, io::stdin().lock(), io::BufWriter::new(io::stdout()))
        .map_err(|error| error.to_string())
}

fn window_spec() -> AppSpec<Desktop> {
    #[cfg(not(target_os = "macos"))]
    if let Err(error) =
        rune::set_app_icon(include_bytes!("../../../../assets/brand/icon.png").as_slice())
    {
        eprintln!("LiSCA app icon: {error}");
    }
    AppSpec::<Desktop> {
        // The same Outfit variable font shipped by the web theme, decompressed
        // from the Latin rendition in @fontsource-variable/outfit.
        fonts: &[include_bytes!("../assets/Outfit-Variable.ttf")],
        families: ("Outfit Thin, sans-serif", "ui-monospace"),
        setup: Some(setup),
        poll: Some(Desktop::poll),
        on_key: Some(Desktop::handle_key),
        ..AppSpec::new(TITLE, WINDOW_SIZE, Desktop::from_env, view)
    }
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
    fn late_source_picker_cannot_override_the_assay_after_navigation() {
        let mut desktop = Desktop::new();
        desktop.select_route(Route::Align);
        desktop.apply_source_path(PathBuf::from("late.nd2"), false);
        assert!(desktop.workspace.source().is_none());
        assert!(desktop.align.source.is_none());
        assert!(!desktop.metadata.dirty);
    }

    #[test]
    fn late_analysis_load_error_cannot_override_a_newer_request() {
        let mut desktop = Desktop::new();
        desktop.analysis.latest_token = 9;
        assert!(!desktop.accept_reply(Reply {
            token: 8,
            kind: ReplyKind::AnalysisLatest(Err(lisca_native::NativeError::io("old workspace"))),
        }));
        assert!(!desktop.analysis.latest_loaded);
        assert!(desktop.analysis.error.is_none());
        assert!(desktop.accept_reply(Reply {
            token: 9,
            kind: ReplyKind::AnalysisLatest(Err(lisca_native::NativeError::io(
                "current workspace"
            ))),
        }));
        assert!(desktop.analysis.latest_loaded);
        assert!(desktop
            .analysis
            .error
            .as_deref()
            .unwrap()
            .contains("current workspace"));
    }

    #[test]
    fn a_missing_analysis_request_stops_polling_and_allows_restart() {
        let mut desktop = Desktop::new();
        desktop.analysis.request_id = Some("missing".into());
        assert!(desktop.analysis.active());
        assert!(desktop.poll_analysis());
        assert!(desktop.analysis.error.is_some());
        assert!(!desktop.poll_analysis());
        assert!(desktop.analysis.can_start(true));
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
