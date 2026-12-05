//! Thin Node-API adapter over [`lisca_native`].
//!
//! The `CallTask<...>` return types are intentionally explicit and long; they
//! are the Node-API shape, not domain logic.
#![allow(clippy::type_complexity)]
//!
//! This crate only translates between NAPI objects and the core DTOs. It must
//! not grow domain logic: every operation delegates to
//! `lisca_native::NativeInterface` on the shared [`NativeRuntime`]. The NAPI
//! types below are deliberately separate from the core types so the core stays
//! usable from pure Rust (the Rune shell) without napi-rs.
//!
//! Blocking disk and compute operations return `AsyncTask`, which runs on
//! libuv's thread pool. In-memory helpers run directly on the JS thread.

use lisca_control::{tool_descriptors, ToolDescriptor};
use lisca_native::{
    AnnotationLabelV2, AnnotationMaskV2, AssayDocumentV2, AssaySummaryV1, ContrastRangeV1,
    CropPositionInputV2, CropPositionV2, DetectGridInputV1, DetectGridOptionsV1,
    DetectGridResultV2, FrameIndexV1, FrameV1, GridShapeV1, GridStateV2, LoadedRoiAnnotationV2,
    NativeError, NativeErrorCode, NativeInterface, NativeRuntime, PatternBoxV2, PatternCoordV2,
    RoiFrameAnnotationV2, RoiFrameIndexV2, RoiWorkspaceScanV2, SaveAssayInputV2, SaveBboxInputV2,
    SaveRoiAnnotationInputV2, SavedAlignStateV2, SmartSegmentInputV2, SmartSegmentPointV2,
    SourceDescriptorV1, SourceSummaryV1, WorkspaceSummaryV1, INTERFACE_VERSION,
};
use napi::bindgen_prelude::{AsyncTask, Task, ToNapiValue, TypeName, Uint16Array, Uint8Array};
use napi::{Env, Result, Status};
use napi_derive::napi;

pub mod runtime_api;

/// Version of the exposed native operation surface.
#[napi]
pub fn interface_version() -> u32 {
    INTERFACE_VERSION
}

/// Native MCP tool descriptors as JSON for browser WebMCP discovery.
#[napi]
pub fn web_mcp_tool_descriptors() -> String {
    let descriptors = tool_descriptors()
        .iter()
        .map(ToolDescriptor::wire)
        .collect();
    serde_json::Value::Array(descriptors).to_string()
}

// ---------------------------------------------------------------------------
// Shared async task
// ---------------------------------------------------------------------------

/// Runs one core call on libuv's thread pool. The shared runtime is resolved
/// inside the task so no host is copied per request.
pub struct CallTask<I, O, J> {
    input: Option<I>,
    run: fn(I) -> std::result::Result<O, NativeError>,
    resolve: fn(O) -> J,
}

impl<I, O, J> CallTask<I, O, J> {
    fn new(
        input: I,
        run: fn(I) -> std::result::Result<O, NativeError>,
        resolve: fn(O) -> J,
    ) -> Self {
        Self {
            input: Some(input),
            run,
            resolve,
        }
    }
}

impl<I, O, J> Task for CallTask<I, O, J>
where
    I: Send + 'static,
    O: Send + 'static,
    J: Send + 'static + ToNapiValue + TypeName,
{
    type Output = O;
    type JsValue = J;

    fn compute(&mut self) -> Result<Self::Output> {
        let input = self
            .input
            .take()
            .expect("a native task computes at most once");
        (self.run)(input).map_err(to_napi_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok((self.resolve)(output))
    }
}

fn task<I, O, J>(
    input: I,
    run: fn(I) -> std::result::Result<O, NativeError>,
    resolve: fn(O) -> J,
) -> AsyncTask<CallTask<I, O, J>>
where
    I: Send + 'static,
    O: Send + 'static,
    J: Send + 'static + ToNapiValue + TypeName,
{
    AsyncTask::new(CallTask::new(input, run, resolve))
}

// ---------------------------------------------------------------------------
// Shared value types
// ---------------------------------------------------------------------------

/// Where an acquisition's frames come from.
#[napi(object)]
pub struct SourceDescriptor {
    /// `"folder"`, `"nd2"`, or `"czi"`.
    pub kind: String,
    pub path: String,
    /// Folder sources only: for example `"Pos{p}"`.
    pub subfolder_template: Option<String>,
    /// Folder sources only: for example `"img_channel{c}_position{p}_time{t}_z{z}.png"`.
    pub filename_template: Option<String>,
}

impl TryFrom<SourceDescriptor> for SourceDescriptorV1 {
    type Error = NativeError;

    fn try_from(source: SourceDescriptor) -> std::result::Result<Self, Self::Error> {
        if source.path.trim().is_empty() {
            return Err(NativeError::invalid_input("source.path must be non-empty"));
        }
        match source.kind.trim() {
            "folder" => {
                let filename_template = source.filename_template.unwrap_or_default();
                if filename_template.trim().is_empty() {
                    return Err(NativeError::invalid_input(
                        "folder sources need filenameTemplate",
                    ));
                }
                Ok(SourceDescriptorV1::Folder {
                    path: source.path,
                    subfolder_template: source.subfolder_template.unwrap_or_default(),
                    filename_template,
                })
            }
            "nd2" => Ok(SourceDescriptorV1::Nd2 { path: source.path }),
            "czi" => Ok(SourceDescriptorV1::Czi { path: source.path }),
            other => Err(NativeError::invalid_input(format!(
                "unknown source kind {other:?}; use folder, nd2, or czi"
            ))),
        }
    }
}

impl From<SourceDescriptorV1> for SourceDescriptor {
    fn from(source: SourceDescriptorV1) -> Self {
        match source {
            SourceDescriptorV1::Folder {
                path,
                subfolder_template,
                filename_template,
            } => Self {
                kind: "folder".to_string(),
                path,
                subfolder_template: Some(subfolder_template),
                filename_template: Some(filename_template),
            },
            SourceDescriptorV1::Nd2 { path } => Self {
                kind: "nd2".to_string(),
                path,
                subfolder_template: None,
                filename_template: None,
            },
            SourceDescriptorV1::Czi { path } => Self {
                kind: "czi".to_string(),
                path,
                subfolder_template: None,
                filename_template: None,
            },
        }
    }
}

/// One frame in an acquisition.
///
/// The fields stay JS `number`s (`f64` here) so the adapter can reject NaN,
/// infinities, fractions, and out-of-range values instead of letting napi-rs
/// coerce them into an arbitrary `u32`.
#[napi(object)]
pub struct FrameIndex {
    pub pos: f64,
    pub channel: f64,
    pub time: f64,
    pub z: f64,
}

impl TryFrom<FrameIndex> for FrameIndexV1 {
    type Error = NativeError;

    fn try_from(frame: FrameIndex) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            pos: frame_index_component("pos", frame.pos)?,
            channel: frame_index_component("channel", frame.channel)?,
            time: frame_index_component("time", frame.time)?,
            z: frame_index_component("z", frame.z)?,
        })
    }
}

/// One ROI frame; includes the ROI index.
#[napi(object)]
pub struct RoiFrameIndex {
    pub pos: f64,
    pub roi: f64,
    pub channel: f64,
    pub time: f64,
    pub z: f64,
}

impl TryFrom<RoiFrameIndex> for RoiFrameIndexV2 {
    type Error = NativeError;

    fn try_from(frame: RoiFrameIndex) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            pos: frame_index_component("pos", frame.pos)?,
            roi: frame_index_component("roi", frame.roi)?,
            channel: frame_index_component("channel", frame.channel)?,
            time: frame_index_component("time", frame.time)?,
            z: frame_index_component("z", frame.z)?,
        })
    }
}

impl From<RoiFrameIndexV2> for RoiFrameIndex {
    fn from(frame: RoiFrameIndexV2) -> Self {
        Self {
            pos: f64::from(frame.pos),
            roi: f64::from(frame.roi),
            channel: f64::from(frame.channel),
            time: f64::from(frame.time),
            z: f64::from(frame.z),
        }
    }
}

/// Validate one frame-axis value as a finite integer in the `u32` range.
fn frame_index_component(field: &str, value: f64) -> std::result::Result<u32, NativeError> {
    integral_u32(&format!("frame.{field}"), value)
}

/// Validate a JS `number` for a core `u32` field.
///
/// napi-rs would coerce the JS conceptual number into a `u32` before this
/// adapter ran, so every integral input is carried as `f64` and checked here:
/// NaN, infinities, fractions, negatives, and values beyond `u32::MAX` must all
/// fail with the stable `invalid_input` code instead of silently wrapping.
fn integral_u32(field: &str, value: f64) -> std::result::Result<u32, NativeError> {
    if !value.is_finite() || value.fract() != 0.0 || value < 0.0 || value > f64::from(u32::MAX) {
        return Err(NativeError::invalid_input(format!(
            "{field} must be a finite integer between 0 and {}",
            u32::MAX
        )));
    }
    Ok(value as u32)
}

/// Validate a JS `number` for a core `i32` field (pattern lattice coordinates
/// may be negative).
fn integral_i32(field: &str, value: f64) -> std::result::Result<i32, NativeError> {
    if !value.is_finite()
        || value.fract() != 0.0
        || value < f64::from(i32::MIN)
        || value > f64::from(i32::MAX)
    {
        return Err(NativeError::invalid_input(format!(
            "{field} must be a finite integer between {} and {}",
            i32::MIN,
            i32::MAX
        )));
    }
    Ok(value as i32)
}

/// Validate a JS list of `number`s for a core `Vec<u32>` field.
fn integral_u32_list(field: &str, values: Vec<f64>) -> std::result::Result<Vec<u32>, NativeError> {
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| integral_u32(&format!("{field}[{index}]"), value))
        .collect()
}

/// Validate a JS `number` for a core `f64` field that may be fractional but
/// must not be NaN or infinite. Negative coordinates retain their meaning.
fn finite_number(field: &str, value: f64) -> std::result::Result<f64, NativeError> {
    if !value.is_finite() {
        return Err(NativeError::invalid_input(format!(
            "{field} must be finite"
        )));
    }
    Ok(value)
}

/// Intensity range of a frame's pixels.
#[napi(object)]
pub struct ContrastRange {
    pub min: u32,
    pub max: u32,
}

impl From<ContrastRangeV1> for ContrastRange {
    fn from(range: ContrastRangeV1) -> Self {
        Self {
            min: range.min,
            max: range.max,
        }
    }
}

// ---------------------------------------------------------------------------
// Workspace and assay
// ---------------------------------------------------------------------------

/// One sample row from `assay.json`.
#[napi(object)]
pub struct AssaySample {
    pub name: String,
    pub positions: String,
    pub segmentation_channel: Option<u32>,
    pub signal_channels: Vec<u32>,
}

/// What the workspace's `assay.json` says.
#[napi(object)]
pub struct AssaySummary {
    pub name: Option<String>,
    pub assay_type: String,
    pub interval_seconds: Option<f64>,
    pub samples: Vec<AssaySample>,
    pub default_segmentation_channel: Option<u32>,
    pub default_signal_channels: Vec<u32>,
    pub source: Option<SourceDescriptor>,
}

impl From<AssaySummaryV1> for AssaySummary {
    fn from(assay: AssaySummaryV1) -> Self {
        Self {
            name: assay.name,
            assay_type: assay.assay_type,
            interval_seconds: assay.interval_seconds,
            samples: assay
                .samples
                .into_iter()
                .map(|sample| AssaySample {
                    name: sample.name,
                    positions: sample.positions,
                    segmentation_channel: sample.segmentation_channel,
                    signal_channels: sample.signal_channels,
                })
                .collect(),
            default_segmentation_channel: assay.default_segmentation_channel,
            default_signal_channels: assay.default_signal_channels,
            source: assay.source.map(Into::into),
        }
    }
}

/// Result of opening a workspace folder.
#[napi(object)]
pub struct WorkspaceSummary {
    pub version: u32,
    pub path: String,
    /// `"source"`, `"assay"`, `"aligned"`, `"cropped"`, `"annotated"`, or `"analyzed"`.
    pub stage: String,
    pub assay: Option<AssaySummary>,
    pub assay_error: Option<String>,
    pub bbox_positions: Vec<u32>,
    pub roi_positions: Vec<u32>,
    pub roi_count: u32,
    pub has_annotations: bool,
    pub has_analysis: bool,
}

impl From<WorkspaceSummaryV1> for WorkspaceSummary {
    fn from(summary: WorkspaceSummaryV1) -> Self {
        Self {
            version: summary.version,
            path: summary.path,
            stage: summary.stage.as_str().to_string(),
            assay: summary.assay.map(Into::into),
            assay_error: summary.assay_error,
            bbox_positions: summary.bbox_positions,
            roi_positions: summary.roi_positions,
            roi_count: summary.roi_count,
            has_annotations: summary.has_annotations,
            has_analysis: summary.has_analysis,
        }
    }
}

/// A validated `assay.json` read.
#[napi(object)]
pub struct AssayDocument {
    pub version: u32,
    pub path: String,
    pub valid: bool,
    pub summary: Option<AssaySummary>,
    pub errors: Vec<String>,
    /// Canonical text after workspace migrations. Every assay field is here.
    pub json: String,
}

impl From<AssayDocumentV2> for AssayDocument {
    fn from(document: AssayDocumentV2) -> Self {
        Self {
            version: document.version,
            path: document.path,
            valid: document.valid,
            summary: document.summary.map(Into::into),
            errors: document.errors,
            json: document.json,
        }
    }
}

/// Save one complete assay document.
#[napi(object)]
pub struct SaveAssayInput {
    pub workspace_path: String,
    pub json: String,
}

impl From<SaveAssayInput> for SaveAssayInputV2 {
    fn from(input: SaveAssayInput) -> Self {
        Self {
            workspace_path: input.workspace_path,
            json: input.json,
        }
    }
}

/// The saved assay's path and parsed summary.
#[napi(object)]
pub struct SaveAssayResult {
    pub version: u32,
    pub path: String,
    pub summary: AssaySummary,
}

impl From<lisca_native::SaveAssayResultV2> for SaveAssayResult {
    fn from(result: lisca_native::SaveAssayResultV2) -> Self {
        Self {
            version: result.version,
            path: result.path,
            summary: result.summary.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Source and frame
// ---------------------------------------------------------------------------

/// Axes of an acquisition. `*Labels` are the reader's own labels (folder name
/// segments and series labels, zero padding preserved); empty when the reader
/// emits none.
#[napi(object)]
pub struct SourceSummary {
    pub version: u32,
    pub source: SourceDescriptor,
    pub position_labels: Vec<String>,
    pub positions: Vec<u32>,
    pub channel_labels: Vec<String>,
    pub channels: Vec<u32>,
    pub time_labels: Vec<String>,
    pub times: Vec<u32>,
    pub z_slice_labels: Vec<String>,
    pub z_slices: Vec<u32>,
}

impl From<SourceSummaryV1> for SourceSummary {
    fn from(summary: SourceSummaryV1) -> Self {
        Self {
            version: summary.version,
            source: summary.source.into(),
            position_labels: summary.position_labels,
            positions: summary.positions,
            channel_labels: summary.channel_labels,
            channels: summary.channels,
            time_labels: summary.time_labels,
            times: summary.times,
            z_slice_labels: summary.z_slice_labels,
            z_slices: summary.z_slices,
        }
    }
}

/// A loaded frame. `pixels` is row-major `u16` samples.
#[napi(object)]
pub struct FrameData {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Uint16Array,
    pub contrast: ContrastRange,
}

impl From<FrameV1> for FrameData {
    fn from(frame: FrameV1) -> Self {
        Self {
            version: frame.version,
            width: frame.width,
            height: frame.height,
            pixels: Uint16Array::new(frame.pixels),
            contrast: ContrastRange {
                min: frame.contrast.min,
                max: frame.contrast.max,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Alignment
// ---------------------------------------------------------------------------

/// One detected pattern box.
#[napi(object)]
pub struct PatternBox {
    pub roi: u32,
    pub i: i32,
    pub j: i32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl From<PatternBoxV2> for PatternBox {
    fn from(pattern: PatternBoxV2) -> Self {
        Self {
            roi: pattern.roi,
            i: pattern.i,
            j: pattern.j,
            x: pattern.x,
            y: pattern.y,
            w: pattern.w,
            h: pattern.h,
        }
    }
}

/// Lattice coordinate.
#[napi(object)]
pub struct AlignPatternCoord {
    pub i: f64,
    pub j: f64,
}

impl From<PatternCoordV2> for AlignPatternCoord {
    fn from(coord: PatternCoordV2) -> Self {
        Self {
            i: f64::from(coord.i),
            j: f64::from(coord.j),
        }
    }
}

/// The editable grid half of a saved alignment state.
#[napi(object)]
pub struct AlignGridState {
    pub enabled: bool,
    /// `"rect"`, `"square"`, or `"hex"`.
    pub shape: String,
    pub tx: f64,
    pub ty: f64,
    pub rotation: f64,
    pub spacing_a: f64,
    pub spacing_b: f64,
    pub pattern_width: f64,
    pub pattern_height: f64,
    pub opacity: f64,
}

impl From<GridStateV2> for AlignGridState {
    fn from(grid: GridStateV2) -> Self {
        Self {
            enabled: grid.enabled,
            shape: grid.shape.as_str().to_string(),
            tx: grid.tx,
            ty: grid.ty,
            rotation: grid.rotation,
            spacing_a: grid.spacing_a,
            spacing_b: grid.spacing_b,
            pattern_width: grid.pattern_width,
            pattern_height: grid.pattern_height,
            opacity: grid.opacity,
        }
    }
}

impl TryFrom<AlignGridState> for GridStateV2 {
    type Error = NativeError;

    fn try_from(grid: AlignGridState) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            enabled: grid.enabled,
            shape: grid_shape(&grid.shape)?,
            tx: finite_number("alignState.grid.tx", grid.tx)?,
            ty: finite_number("alignState.grid.ty", grid.ty)?,
            rotation: finite_number("alignState.grid.rotation", grid.rotation)?,
            spacing_a: finite_number("alignState.grid.spacingA", grid.spacing_a)?,
            spacing_b: finite_number("alignState.grid.spacingB", grid.spacing_b)?,
            pattern_width: finite_number("alignState.grid.patternWidth", grid.pattern_width)?,
            pattern_height: finite_number("alignState.grid.patternHeight", grid.pattern_height)?,
            opacity: finite_number("alignState.grid.opacity", grid.opacity)?,
        })
    }
}

fn grid_shape(value: &str) -> std::result::Result<GridShapeV1, NativeError> {
    match value.trim() {
        "rect" => Ok(GridShapeV1::Rect),
        "square" => Ok(GridShapeV1::Square),
        "hex" => Ok(GridShapeV1::Hex),
        other => Err(NativeError::invalid_input(format!(
            "unknown grid shape {other:?}; use rect, square, or hex"
        ))),
    }
}

/// One drift keyframe. `time` is a JS number carried as `f64` and validated.
#[napi(object)]
pub struct DriftKeyframe {
    pub time: f64,
    pub dx: f64,
    pub dy: f64,
}

/// Time-lapse drift correction.
#[napi(object)]
pub struct AlignDrift {
    pub reference_time: f64,
    pub interpolation: String,
    pub keyframes: Vec<DriftKeyframe>,
}

impl From<lisca_native::AlignDriftV2> for AlignDrift {
    fn from(drift: lisca_native::AlignDriftV2) -> Self {
        Self {
            reference_time: f64::from(drift.reference_time),
            interpolation: drift.interpolation,
            keyframes: drift
                .keyframes
                .into_iter()
                .map(|frame| DriftKeyframe {
                    time: f64::from(frame.time),
                    dx: frame.dx,
                    dy: frame.dy,
                })
                .collect(),
        }
    }
}

impl TryFrom<AlignDrift> for lisca_native::AlignDriftV2 {
    type Error = NativeError;

    fn try_from(drift: AlignDrift) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            reference_time: integral_u32("alignState.drift.referenceTime", drift.reference_time)?,
            interpolation: drift.interpolation,
            keyframes: drift
                .keyframes
                .into_iter()
                .enumerate()
                .map(|(index, frame)| {
                    Ok(lisca_native::DriftKeyframeV2 {
                        time: integral_u32(
                            &format!("alignState.drift.keyframes[{index}].time"),
                            frame.time,
                        )?,
                        dx: finite_number(
                            &format!("alignState.drift.keyframes[{index}].dx"),
                            frame.dx,
                        )?,
                        dy: finite_number(
                            &format!("alignState.drift.keyframes[{index}].dy"),
                            frame.dy,
                        )?,
                    })
                })
                .collect::<std::result::Result<Vec<_>, NativeError>>()?,
        })
    }
}

/// A loaded alignment state with its Position identity.
#[napi(object)]
pub struct SavedAlignState {
    pub version: u32,
    pub workspace_path: String,
    pub pos: u32,
    pub grid: AlignGridState,
    pub excluded_patterns: Vec<AlignPatternCoord>,
    pub drift: Option<AlignDrift>,
}

impl From<SavedAlignStateV2> for SavedAlignState {
    fn from(state: SavedAlignStateV2) -> Self {
        Self {
            version: state.version,
            workspace_path: state.workspace_path,
            pos: state.pos,
            grid: state.grid.into(),
            excluded_patterns: state
                .excluded_patterns
                .into_iter()
                .map(Into::into)
                .collect(),
            drift: state.drift.map(Into::into),
        }
    }
}

/// Alignment state supplied to `saveBbox`. Identity fields are optional here;
/// the adapter fills them from the save arguments so the core can still reject
/// a cross-Position state. Integral fields are JS numbers carried as `f64`.
#[napi(object)]
pub struct SavedAlignStateInput {
    pub version: Option<f64>,
    pub workspace_path: Option<String>,
    pub pos: Option<f64>,
    pub grid: AlignGridState,
    pub excluded_patterns: Vec<AlignPatternCoord>,
    pub drift: Option<AlignDrift>,
}

/// Save one Position's bbox CSV and alignment state.
#[napi(object)]
pub struct SaveBboxInput {
    pub workspace_path: String,
    pub pos: f64,
    pub csv: String,
    pub align_state: SavedAlignStateInput,
    /// Defaults to `true`; `false` makes an existing state a `conflict:` error.
    pub overwrite: Option<bool>,
}

impl TryFrom<SaveBboxInput> for SaveBboxInputV2 {
    type Error = NativeError;

    fn try_from(input: SaveBboxInput) -> std::result::Result<Self, Self::Error> {
        let pos = integral_u32("pos", input.pos)?;
        let align_pos = match input.align_state.pos {
            Some(value) => integral_u32("alignState.pos", value)?,
            None => pos,
        };
        let version = match input.align_state.version {
            Some(value) => integral_u32("alignState.version", value)?,
            None => INTERFACE_VERSION,
        };
        let align_state = SavedAlignStateV2 {
            version,
            workspace_path: input
                .align_state
                .workspace_path
                .unwrap_or_else(|| input.workspace_path.clone()),
            pos: align_pos,
            grid: input.align_state.grid.try_into()?,
            excluded_patterns: input
                .align_state
                .excluded_patterns
                .into_iter()
                .enumerate()
                .map(|(index, coord)| {
                    Ok(PatternCoordV2 {
                        i: integral_i32(
                            &format!("alignState.excludedPatterns[{index}].i"),
                            coord.i,
                        )?,
                        j: integral_i32(
                            &format!("alignState.excludedPatterns[{index}].j"),
                            coord.j,
                        )?,
                    })
                })
                .collect::<std::result::Result<Vec<_>, NativeError>>()?,
            drift: input.align_state.drift.map(TryInto::try_into).transpose()?,
        };
        Ok(Self {
            workspace_path: input.workspace_path,
            pos,
            csv: input.csv,
            align_state,
            overwrite: input.overwrite.unwrap_or(true),
        })
    }
}

/// Paths written by `saveBbox`.
#[napi(object)]
pub struct SaveBboxResult {
    pub version: u32,
    pub pos: u32,
    pub bbox_path: String,
    pub align_path: String,
    pub replaced_existing: bool,
}

impl From<lisca_native::SaveBboxResultV2> for SaveBboxResult {
    fn from(result: lisca_native::SaveBboxResultV2) -> Self {
        Self {
            version: result.version,
            pos: result.pos,
            bbox_path: result.bbox_path,
            align_path: result.align_path,
            replaced_existing: result.replaced_existing,
        }
    }
}

/// Workspace-relative output paths for one Position.
#[derive(Debug)]
#[napi(object)]
pub struct AlignOutputPaths {
    pub bbox: String,
    pub align: String,
    pub roi: String,
}

impl From<lisca_native::AlignOutputPathsV2> for AlignOutputPaths {
    fn from(paths: lisca_native::AlignOutputPathsV2) -> Self {
        Self {
            bbox: paths.bbox,
            align: paths.align,
            roi: paths.roi,
        }
    }
}

/// A detect-grid request against an acquisition.
#[napi(object)]
pub struct DetectGridInput {
    pub source: SourceDescriptor,
    pub frame: FrameIndex,
    /// `"rect"`, `"square"`, or `"hex"`; inferred when omitted.
    pub shape: Option<String>,
    pub pattern_width: Option<f64>,
    pub pattern_height: Option<f64>,
    pub min_spacing: Option<f64>,
    pub max_spacing: Option<f64>,
}

impl TryFrom<DetectGridInput> for DetectGridInputV1 {
    type Error = NativeError;

    fn try_from(input: DetectGridInput) -> std::result::Result<Self, Self::Error> {
        let shape = match input.shape.as_deref().map(str::trim) {
            None | Some("") => None,
            Some("rect") => Some(GridShapeV1::Rect),
            Some("square") => Some(GridShapeV1::Square),
            Some("hex") => Some(GridShapeV1::Hex),
            Some(other) => {
                return Err(NativeError::invalid_input(format!(
                    "unknown grid shape {other:?}; use rect, square, or hex"
                )))
            }
        };
        Ok(Self {
            source: input.source.try_into()?,
            options: DetectGridOptionsV1 {
                frame: input.frame.try_into()?,
                shape,
                pattern_width: input
                    .pattern_width
                    .map(|value| finite_number("patternWidth", value))
                    .transpose()?,
                pattern_height: input
                    .pattern_height
                    .map(|value| finite_number("patternHeight", value))
                    .transpose()?,
                min_spacing: input
                    .min_spacing
                    .map(|value| finite_number("minSpacing", value))
                    .transpose()?,
                max_spacing: input
                    .max_spacing
                    .map(|value| finite_number("maxSpacing", value))
                    .transpose()?,
            },
        })
    }
}

/// Detected micropattern lattice plus the CSV and pattern identity needed by
/// `saveBbox`.
#[napi(object)]
pub struct GridDetection {
    pub version: u32,
    pub enabled: bool,
    pub shape: String,
    pub tx: f64,
    pub ty: f64,
    pub rotation: f64,
    pub spacing_a: f64,
    pub spacing_b: f64,
    pub pattern_width: f64,
    pub pattern_height: f64,
    pub opacity: f64,
    pub count: u32,
    pub islands: u32,
    pub confidence: f64,
    pub residual_px: f64,
    pub csv: String,
    pub patterns: Vec<PatternBox>,
}

impl From<DetectGridResultV2> for GridDetection {
    fn from(result: DetectGridResultV2) -> Self {
        Self {
            version: result.version,
            enabled: result.enabled,
            shape: result.shape.as_str().to_string(),
            tx: result.tx,
            ty: result.ty,
            rotation: result.rotation,
            spacing_a: result.spacing_a,
            spacing_b: result.spacing_b,
            pattern_width: result.pattern_width,
            pattern_height: result.pattern_height,
            opacity: result.opacity,
            count: result.count,
            islands: result.islands,
            confidence: result.confidence,
            residual_px: result.residual_px,
            csv: result.csv,
            patterns: result.patterns.into_iter().map(Into::into).collect(),
        }
    }
}

/// Inspect one Position before cropping.
#[napi(object)]
pub struct CropPositionInput {
    pub workspace_path: String,
    pub source: SourceDescriptor,
    pub pos: f64,
}

impl TryFrom<CropPositionInput> for CropPositionInputV2 {
    type Error = NativeError;

    fn try_from(input: CropPositionInput) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            workspace_path: input.workspace_path,
            source: input.source.try_into()?,
            pos: integral_u32("pos", input.pos)?,
        })
    }
}

/// Crop planning facts for one Position.
#[napi(object)]
pub struct CropPosition {
    pub version: u32,
    pub pos: u32,
    pub roi_pages: u32,
    pub skipped: bool,
    pub roi_exists: bool,
}

impl From<CropPositionV2> for CropPosition {
    fn from(position: CropPositionV2) -> Self {
        Self {
            version: position.version,
            pos: position.pos,
            roi_pages: position.roi_pages,
            skipped: position.skipped,
            roi_exists: position.roi_exists,
        }
    }
}

// ---------------------------------------------------------------------------
// Annotate
// ---------------------------------------------------------------------------

/// One ROI entry from `roi/Pos{n}/index.json`.
#[napi(object)]
pub struct RoiBox {
    pub roi: u32,
    pub file_name: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl From<lisca_native::RoiBoxV2> for RoiBox {
    fn from(roi: lisca_native::RoiBoxV2) -> Self {
        Self {
            roi: roi.roi,
            file_name: roi.file_name,
            x: roi.x,
            y: roi.y,
            w: roi.w,
            h: roi.h,
        }
    }
}

/// One Position in a cropped ROI workspace.
#[napi(object)]
pub struct RoiPosition {
    pub pos: u32,
    pub channels: Vec<u32>,
    pub times: Vec<u32>,
    pub z_slices: Vec<u32>,
    pub rois: Vec<RoiBox>,
}

impl From<lisca_native::RoiPositionV2> for RoiPosition {
    fn from(position: lisca_native::RoiPositionV2) -> Self {
        Self {
            pos: position.pos,
            channels: position.channels,
            times: position.times,
            z_slices: position.z_slices,
            rois: position.rois.into_iter().map(Into::into).collect(),
        }
    }
}

/// The ROI workspace the Annotate stage reads.
#[napi(object)]
pub struct RoiWorkspaceScan {
    pub version: u32,
    pub positions: Vec<RoiPosition>,
}

impl From<RoiWorkspaceScanV2> for RoiWorkspaceScan {
    fn from(scan: RoiWorkspaceScanV2) -> Self {
        Self {
            version: scan.version,
            positions: scan.positions.into_iter().map(Into::into).collect(),
        }
    }
}

/// One annotation classification label.
#[napi(object)]
pub struct AnnotationLabel {
    pub id: String,
    pub name: String,
    pub color: String,
}

impl From<AnnotationLabelV2> for AnnotationLabel {
    fn from(label: AnnotationLabelV2) -> Self {
        Self {
            id: label.id,
            name: label.name,
            color: label.color,
        }
    }
}

impl From<AnnotationLabel> for AnnotationLabelV2 {
    fn from(label: AnnotationLabel) -> Self {
        Self {
            id: label.id,
            name: label.name,
            color: label.color,
        }
    }
}

/// A per-frame annotation record.
#[napi(object)]
pub struct RoiFrameAnnotation {
    pub classification_label_id: Option<String>,
    pub mask_path: Option<String>,
    pub updated_at: Option<String>,
}

impl From<RoiFrameAnnotationV2> for RoiFrameAnnotation {
    fn from(annotation: RoiFrameAnnotationV2) -> Self {
        Self {
            classification_label_id: annotation.classification_label_id,
            mask_path: annotation.mask_path,
            updated_at: annotation.updated_at,
        }
    }
}

/// Annotation mask bytes plus the dimensions they must match.
#[napi(object)]
pub struct AnnotationMask {
    pub width: f64,
    pub height: f64,
    pub format: String,
    pub bytes: Uint8Array,
}

impl From<AnnotationMaskV2> for AnnotationMask {
    fn from(mask: AnnotationMaskV2) -> Self {
        Self {
            width: f64::from(mask.width),
            height: f64::from(mask.height),
            format: mask.format,
            bytes: Uint8Array::new(mask.bytes),
        }
    }
}

impl TryFrom<AnnotationMask> for AnnotationMaskV2 {
    type Error = NativeError;

    fn try_from(mask: AnnotationMask) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            width: integral_u32("mask.width", mask.width)?,
            height: integral_u32("mask.height", mask.height)?,
            format: mask.format,
            bytes: mask.bytes.to_vec(),
        })
    }
}

/// A loaded per-frame annotation and its mask.
#[napi(object)]
pub struct LoadedRoiAnnotation {
    pub version: u32,
    pub frame: RoiFrameIndex,
    pub annotation: RoiFrameAnnotation,
    pub mask: Option<AnnotationMask>,
}

impl From<LoadedRoiAnnotationV2> for LoadedRoiAnnotation {
    fn from(loaded: LoadedRoiAnnotationV2) -> Self {
        Self {
            version: loaded.version,
            frame: loaded.frame.into(),
            annotation: loaded.annotation.into(),
            mask: loaded.mask.map(Into::into),
        }
    }
}

/// Save one per-frame annotation. A missing mask removes the mask file.
#[napi(object)]
pub struct SaveRoiAnnotationInput {
    pub workspace_path: String,
    pub frame: RoiFrameIndex,
    pub classification_label_id: Option<String>,
    pub mask: Option<AnnotationMask>,
}

impl TryFrom<SaveRoiAnnotationInput> for SaveRoiAnnotationInputV2 {
    type Error = NativeError;

    fn try_from(input: SaveRoiAnnotationInput) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            workspace_path: input.workspace_path,
            frame: input.frame.try_into()?,
            classification_label_id: input.classification_label_id,
            mask: input.mask.map(TryInto::try_into).transpose()?,
        })
    }
}

/// One SAM prompt point (label `1` foreground, `0` background).
#[napi(object)]
pub struct SmartSegmentPoint {
    pub x: f64,
    pub y: f64,
    /// JS number carried as `f64`; validated as an integer before the core's
    /// own 0/1 check.
    pub label: f64,
}

/// Pixel intensity range supplied to Smart segment. Carried as `f64` so a
/// fractional `min`/`max` cannot be truncated at the ABI boundary.
#[napi(object)]
pub struct ContrastRangeInput {
    pub min: f64,
    pub max: f64,
}

impl TryFrom<ContrastRangeInput> for ContrastRangeV1 {
    type Error = NativeError;

    fn try_from(range: ContrastRangeInput) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            min: integral_u32("contrast.min", range.min)?,
            max: integral_u32("contrast.max", range.max)?,
        })
    }
}

/// Run Smart segment on one ROI frame.
#[napi(object)]
pub struct SmartSegmentInput {
    pub workspace_path: String,
    pub frame: RoiFrameIndex,
    pub points: Vec<SmartSegmentPoint>,
    pub contrast: Option<ContrastRangeInput>,
}

impl TryFrom<SmartSegmentInput> for SmartSegmentInputV2 {
    type Error = NativeError;

    fn try_from(input: SmartSegmentInput) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            workspace_path: input.workspace_path,
            frame: input.frame.try_into()?,
            points: input
                .points
                .into_iter()
                .enumerate()
                .map(|(index, point)| {
                    let field = format!("points[{index}]");
                    Ok(SmartSegmentPointV2 {
                        x: finite_number(&format!("{field}.x"), point.x)?,
                        y: finite_number(&format!("{field}.y"), point.y)?,
                        label: integral_u32(&format!("{field}.label"), point.label)?,
                    })
                })
                .collect::<std::result::Result<Vec<_>, NativeError>>()?,
            contrast: input.contrast.map(TryInto::try_into).transpose()?,
        })
    }
}

/// Smart segment output; `mask` has one class index per ROI pixel.
#[napi(object)]
pub struct SmartSegmentResult {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub mask: Uint8Array,
}

impl From<lisca_native::SmartSegmentResultV2> for SmartSegmentResult {
    fn from(result: lisca_native::SmartSegmentResultV2) -> Self {
        Self {
            version: result.version,
            width: result.width,
            height: result.height,
            mask: Uint8Array::new(result.mask),
        }
    }
}

// ---------------------------------------------------------------------------
// Analysis
// ---------------------------------------------------------------------------

/// One output file in the analysis manifest.
#[napi(object)]
pub struct AnalysisFile {
    pub kind: String,
    pub file_name: String,
    pub path: String,
}

/// The workspace's analysis outputs.
#[napi(object)]
pub struct AnalysisManifest {
    pub version: u32,
    pub workspace_path: String,
    pub files: Vec<AnalysisFile>,
}

impl From<lisca_native::AnalysisManifestV2> for AnalysisManifest {
    fn from(manifest: lisca_native::AnalysisManifestV2) -> Self {
        Self {
            version: manifest.version,
            workspace_path: manifest.workspace_path,
            files: manifest
                .files
                .into_iter()
                .map(|file| AnalysisFile {
                    kind: file.kind,
                    file_name: file.file_name,
                    path: file.path,
                })
                .collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// Functions and task runners
// ---------------------------------------------------------------------------

fn run_open_workspace(path: String) -> std::result::Result<WorkspaceSummaryV1, NativeError> {
    NativeRuntime::shared().open_workspace(&path)
}

fn run_read_assay(path: String) -> std::result::Result<AssayDocumentV2, NativeError> {
    NativeRuntime::shared().read_assay(&path)
}

fn run_save_assay(
    input: SaveAssayInput,
) -> std::result::Result<lisca_native::SaveAssayResultV2, NativeError> {
    NativeRuntime::shared().save_assay(input.into())
}

fn run_inspect_source(
    source: SourceDescriptorV1,
) -> std::result::Result<SourceSummaryV1, NativeError> {
    NativeRuntime::shared().inspect_source(source)
}

pub struct LoadFrameInput {
    source: SourceDescriptorV1,
    frame: FrameIndexV1,
}

fn run_load_frame(input: LoadFrameInput) -> std::result::Result<FrameV1, NativeError> {
    NativeRuntime::shared().load_frame(input.source, input.frame)
}

fn run_detect_grid(
    input: DetectGridInputV1,
) -> std::result::Result<DetectGridResultV2, NativeError> {
    NativeRuntime::shared().detect_grid(input)
}

pub struct LoadAlignStateInput {
    workspace_path: String,
    pos: u32,
}

fn run_load_align_state(
    input: LoadAlignStateInput,
) -> std::result::Result<Option<SavedAlignStateV2>, NativeError> {
    NativeRuntime::shared().load_align_state(&input.workspace_path, input.pos)
}

fn run_save_bbox(
    input: SaveBboxInput,
) -> std::result::Result<lisca_native::SaveBboxResultV2, NativeError> {
    NativeRuntime::shared().save_bbox(input.try_into()?)
}

fn run_list_saved_bbox_positions(path: String) -> std::result::Result<Vec<u32>, NativeError> {
    NativeRuntime::shared().list_saved_bbox_positions(&path)
}

fn run_roi_pos_exists(input: LoadAlignStateInput) -> std::result::Result<bool, NativeError> {
    Ok(NativeRuntime::shared().roi_pos_exists(&input.workspace_path, input.pos))
}

fn run_inspect_crop_position(
    input: CropPositionInput,
) -> std::result::Result<CropPositionV2, NativeError> {
    NativeRuntime::shared().inspect_crop_position(input.try_into()?)
}

fn run_scan_roi_workspace(path: String) -> std::result::Result<RoiWorkspaceScanV2, NativeError> {
    NativeRuntime::shared().scan_roi_workspace(&path)
}

fn run_list_annotation_labels(
    path: String,
) -> std::result::Result<Vec<AnnotationLabelV2>, NativeError> {
    NativeRuntime::shared().list_annotation_labels(&path)
}

#[napi(object)]
pub struct SaveLabelsInput {
    pub workspace_path: String,
    pub labels: Vec<AnnotationLabel>,
}

fn run_save_annotation_labels(
    input: SaveLabelsInput,
) -> std::result::Result<Vec<AnnotationLabelV2>, NativeError> {
    NativeRuntime::shared().save_annotation_labels(
        &input.workspace_path,
        input.labels.into_iter().map(Into::into).collect(),
    )
}

pub struct LoadRoiFrameInput {
    workspace_path: String,
    frame: RoiFrameIndexV2,
}

fn run_load_roi_frame(input: LoadRoiFrameInput) -> std::result::Result<FrameV1, NativeError> {
    NativeRuntime::shared().load_roi_frame(&input.workspace_path, input.frame)
}

fn run_load_roi_annotation(
    input: LoadRoiFrameInput,
) -> std::result::Result<LoadedRoiAnnotationV2, NativeError> {
    NativeRuntime::shared().load_roi_annotation(&input.workspace_path, input.frame)
}

fn run_save_roi_annotation(
    input: SaveRoiAnnotationInput,
) -> std::result::Result<RoiFrameAnnotationV2, NativeError> {
    NativeRuntime::shared().save_roi_annotation(input.try_into()?)
}

fn run_smart_segment(
    input: SmartSegmentInput,
) -> std::result::Result<lisca_native::SmartSegmentResultV2, NativeError> {
    NativeRuntime::shared().smart_segment(input.try_into()?)
}

fn run_analysis_manifest(
    path: String,
) -> std::result::Result<lisca_native::AnalysisManifestV2, NativeError> {
    NativeRuntime::shared().analysis_manifest(&path)
}

fn into_js<O, J: From<O>>(value: O) -> J {
    J::from(value)
}

fn labels_js(labels: Vec<AnnotationLabelV2>) -> Vec<AnnotationLabel> {
    labels.into_iter().map(Into::into).collect()
}

fn align_state_js(state: Option<SavedAlignStateV2>) -> Option<SavedAlignState> {
    state.map(Into::into)
}

/// Open a workspace folder and summarize its assay and pipeline stage.
#[napi(ts_return_type = "Promise<WorkspaceSummary>")]
pub fn open_workspace(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, WorkspaceSummaryV1, WorkspaceSummary>>> {
    Ok(task(workspace_path, run_open_workspace, into_js))
}

/// Read and validate `assay.json`.
#[napi(ts_return_type = "Promise<AssayDocument>")]
pub fn read_assay(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, AssayDocumentV2, AssayDocument>>> {
    Ok(task(workspace_path, run_read_assay, into_js))
}

/// Validate and atomically save `assay.json`.
#[napi(ts_return_type = "Promise<SaveAssayResult>")]
pub fn save_assay(
    input: SaveAssayInput,
) -> Result<AsyncTask<CallTask<SaveAssayInput, lisca_native::SaveAssayResultV2, SaveAssayResult>>> {
    Ok(task(input, run_save_assay, into_js))
}

/// Scan an acquisition's positions and axes.
#[napi(ts_return_type = "Promise<SourceSummary>")]
pub fn inspect_source(
    source: SourceDescriptor,
) -> Result<AsyncTask<CallTask<SourceDescriptorV1, SourceSummaryV1, SourceSummary>>> {
    Ok(task(
        source.try_into().map_err(to_napi_error)?,
        run_inspect_source,
        into_js,
    ))
}

/// Load one frame.
#[napi(ts_return_type = "Promise<FrameData>")]
pub fn load_frame(
    source: SourceDescriptor,
    frame: FrameIndex,
) -> Result<AsyncTask<CallTask<LoadFrameInput, FrameV1, FrameData>>> {
    Ok(task(
        LoadFrameInput {
            source: source.try_into().map_err(to_napi_error)?,
            frame: frame.try_into().map_err(to_napi_error)?,
        },
        run_load_frame,
        into_js,
    ))
}

/// Detect the micropattern lattice, including the CSV and pattern identity.
#[napi(ts_return_type = "Promise<GridDetection>")]
pub fn detect_grid(
    input: DetectGridInput,
) -> Result<AsyncTask<CallTask<DetectGridInputV1, DetectGridResultV2, GridDetection>>> {
    Ok(task(
        input.try_into().map_err(to_napi_error)?,
        run_detect_grid,
        into_js,
    ))
}

/// Load a Position's saved alignment state.
#[napi(ts_return_type = "Promise<SavedAlignState | null>")]
pub fn load_align_state(
    workspace_path: String,
    pos: f64,
) -> Result<
    AsyncTask<CallTask<LoadAlignStateInput, Option<SavedAlignStateV2>, Option<SavedAlignState>>>,
> {
    Ok(task(
        LoadAlignStateInput {
            workspace_path,
            pos: integral_u32("pos", pos).map_err(to_napi_error)?,
        },
        run_load_align_state,
        align_state_js,
    ))
}

/// Save a Position's bbox CSV and alignment state.
#[napi(ts_return_type = "Promise<SaveBboxResult>")]
pub fn save_bbox(
    input: SaveBboxInput,
) -> Result<AsyncTask<CallTask<SaveBboxInput, lisca_native::SaveBboxResultV2, SaveBboxResult>>> {
    Ok(task(input, run_save_bbox, into_js))
}

/// List Positions with a canonical saved bbox CSV.
#[napi(ts_return_type = "Promise<Array<number>>")]
pub fn list_saved_bbox_positions(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Vec<u32>, Vec<u32>>>> {
    Ok(task(workspace_path, run_list_saved_bbox_positions, into_js))
}

/// Workspace-relative output paths for one Position.
#[napi]
pub fn output_paths(pos: f64) -> Result<AlignOutputPaths> {
    let pos = integral_u32("pos", pos).map_err(to_napi_error)?;
    Ok(NativeRuntime::shared().output_paths(pos).into())
}

/// Whether a published `roi/Pos{n}` folder exists.
#[napi(ts_return_type = "Promise<boolean>")]
pub fn roi_pos_exists(
    workspace_path: String,
    pos: f64,
) -> Result<AsyncTask<CallTask<LoadAlignStateInput, bool, bool>>> {
    Ok(task(
        LoadAlignStateInput {
            workspace_path,
            pos: integral_u32("pos", pos).map_err(to_napi_error)?,
        },
        run_roi_pos_exists,
        into_js,
    ))
}

/// Inspect one Position before cropping.
#[napi(ts_return_type = "Promise<CropPosition>")]
pub fn inspect_crop_position(
    input: CropPositionInput,
) -> Result<AsyncTask<CallTask<CropPositionInput, CropPositionV2, CropPosition>>> {
    Ok(task(input, run_inspect_crop_position, into_js))
}

/// Scan the cropped ROI workspace.
#[napi(ts_return_type = "Promise<RoiWorkspaceScan>")]
pub fn scan_roi_workspace(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, RoiWorkspaceScanV2, RoiWorkspaceScan>>> {
    Ok(task(workspace_path, run_scan_roi_workspace, into_js))
}

/// Load annotation labels; a missing file is the empty list.
#[napi(ts_return_type = "Promise<Array<AnnotationLabel>>")]
pub fn list_annotation_labels(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Vec<AnnotationLabelV2>, Vec<AnnotationLabel>>>> {
    Ok(task(workspace_path, run_list_annotation_labels, labels_js))
}

/// Save annotation labels.
#[napi(ts_return_type = "Promise<Array<AnnotationLabel>>")]
pub fn save_annotation_labels(
    input: SaveLabelsInput,
) -> Result<AsyncTask<CallTask<SaveLabelsInput, Vec<AnnotationLabelV2>, Vec<AnnotationLabel>>>> {
    Ok(task(input, run_save_annotation_labels, labels_js))
}

/// Load one ROI frame.
#[napi(ts_return_type = "Promise<FrameData>")]
pub fn load_roi_frame(
    workspace_path: String,
    frame: RoiFrameIndex,
) -> Result<AsyncTask<CallTask<LoadRoiFrameInput, FrameV1, FrameData>>> {
    Ok(task(
        LoadRoiFrameInput {
            workspace_path,
            frame: frame.try_into().map_err(to_napi_error)?,
        },
        run_load_roi_frame,
        into_js,
    ))
}

/// Load a per-frame annotation and mask bytes.
#[napi(ts_return_type = "Promise<LoadedRoiAnnotation>")]
pub fn load_roi_annotation(
    workspace_path: String,
    frame: RoiFrameIndex,
) -> Result<AsyncTask<CallTask<LoadRoiFrameInput, LoadedRoiAnnotationV2, LoadedRoiAnnotation>>> {
    Ok(task(
        LoadRoiFrameInput {
            workspace_path,
            frame: frame.try_into().map_err(to_napi_error)?,
        },
        run_load_roi_annotation,
        into_js,
    ))
}

/// Save a per-frame annotation and mask bytes.
#[napi(ts_return_type = "Promise<RoiFrameAnnotation>")]
pub fn save_roi_annotation(
    input: SaveRoiAnnotationInput,
) -> Result<AsyncTask<CallTask<SaveRoiAnnotationInput, RoiFrameAnnotationV2, RoiFrameAnnotation>>> {
    Ok(task(input, run_save_roi_annotation, into_js))
}

/// Run the real Smart segment kernel.
#[napi(ts_return_type = "Promise<SmartSegmentResult>")]
pub fn smart_segment(
    input: SmartSegmentInput,
) -> Result<
    AsyncTask<CallTask<SmartSegmentInput, lisca_native::SmartSegmentResultV2, SmartSegmentResult>>,
> {
    Ok(task(input, run_smart_segment, into_js))
}

/// The workspace's analysis output manifest (files only, no CSV contents).
///
/// `analysisManifest` is the runtime's result manifest; this is the product
/// read that lists the same outputs without loading CSV text.
#[napi(ts_return_type = "Promise<AnalysisManifest>")]
pub fn workspace_analysis_manifest(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, lisca_native::AnalysisManifestV2, AnalysisManifest>>> {
    Ok(task(workspace_path, run_analysis_manifest, into_js))
}

/// Map a core failure to a JS error whose message starts with the stable code.
fn to_napi_error(error: NativeError) -> napi::Error {
    let status = match error.code() {
        NativeErrorCode::InvalidInput => Status::InvalidArg,
        NativeErrorCode::Conflict => Status::GenericFailure,
        _ => Status::GenericFailure,
    };
    napi::Error::new(
        status,
        format!("{}: {}", error.code().as_str(), error.message()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_with(axis: usize, value: f64) -> FrameIndex {
        let mut frame = FrameIndex {
            pos: 0.0,
            channel: 0.0,
            time: 0.0,
            z: 0.0,
        };
        match axis {
            0 => frame.pos = value,
            1 => frame.channel = value,
            2 => frame.time = value,
            _ => frame.z = value,
        }
        frame
    }

    fn grid_state() -> AlignGridState {
        AlignGridState {
            enabled: true,
            shape: "hex".to_string(),
            tx: 0.0,
            ty: 0.0,
            rotation: 0.0,
            spacing_a: 10.0,
            spacing_b: 10.0,
            pattern_width: 8.0,
            pattern_height: 8.0,
            opacity: 0.4,
        }
    }

    fn save_bbox_input(pos: f64, align_pos: Option<f64>) -> SaveBboxInput {
        SaveBboxInput {
            workspace_path: "/w".to_string(),
            pos,
            csv: "roi,x,y,w,h\n0,1,2,3,4\n".to_string(),
            align_state: SavedAlignStateInput {
                version: None,
                workspace_path: None,
                pos: align_pos,
                grid: grid_state(),
                excluded_patterns: Vec::new(),
                drift: None,
            },
            overwrite: None,
        }
    }

    fn invalid_integers() -> [f64; 6] {
        [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.75,
            -1.0,
            f64::from(u32::MAX) + 1.0,
        ]
    }

    #[test]
    fn frame_index_accepts_the_full_u32_range() {
        let index = FrameIndexV1::try_from(FrameIndex {
            pos: 0.0,
            channel: 1.0,
            time: f64::from(u32::MAX),
            z: 42.0,
        })
        .expect("valid frame index");
        assert_eq!(
            index,
            FrameIndexV1 {
                pos: 0,
                channel: 1,
                time: u32::MAX,
                z: 42,
            }
        );
    }

    #[test]
    fn frame_index_rejects_non_integer_numbers_on_every_axis() {
        let invalid = invalid_integers();
        for axis in 0..4 {
            for &value in &invalid {
                let error = FrameIndexV1::try_from(frame_with(axis, value)).expect_err("invalid");
                assert_eq!(
                    error.code(),
                    NativeErrorCode::InvalidInput,
                    "axis {axis} value {value}"
                );
            }
        }
    }

    #[test]
    fn roi_frame_index_rejects_non_integer_numbers_on_every_axis() {
        for axis in 0..5 {
            for &value in &invalid_integers() {
                let mut frame = RoiFrameIndex {
                    pos: 0.0,
                    roi: 0.0,
                    channel: 0.0,
                    time: 0.0,
                    z: 0.0,
                };
                match axis {
                    0 => frame.pos = value,
                    1 => frame.roi = value,
                    2 => frame.channel = value,
                    3 => frame.time = value,
                    _ => frame.z = value,
                }
                let error = RoiFrameIndexV2::try_from(frame).expect_err("invalid");
                assert_eq!(
                    error.code(),
                    NativeErrorCode::InvalidInput,
                    "axis {axis} value {value}"
                );
            }
        }
    }

    #[test]
    fn save_bbox_input_fills_missing_state_identity_from_the_request() {
        let dto = SaveBboxInputV2::try_from(save_bbox_input(4.0, None)).expect("dto");
        assert_eq!(dto.align_state.workspace_path, "/w");
        assert_eq!(dto.pos, 4);
        assert_eq!(dto.align_state.pos, 4);
        assert_eq!(dto.align_state.version, INTERFACE_VERSION);
        assert!(dto.overwrite);
        assert_eq!(dto.align_state.grid.shape, GridShapeV1::Hex);
    }

    #[test]
    fn save_bbox_accepts_an_integer_position_and_matching_state_identity() {
        let dto = SaveBboxInputV2::try_from(save_bbox_input(7.0, Some(7.0))).expect("dto");
        assert_eq!(dto.pos, 7);
        assert_eq!(dto.align_state.pos, 7);
    }

    #[test]
    fn save_bbox_rejects_non_integer_position_and_state_position() {
        for &value in &invalid_integers() {
            let error =
                SaveBboxInputV2::try_from(save_bbox_input(value, None)).expect_err("invalid pos");
            assert_eq!(
                error.code(),
                NativeErrorCode::InvalidInput,
                "pos {value}: {}",
                error.message()
            );

            let error = SaveBboxInputV2::try_from(save_bbox_input(0.0, Some(value)))
                .expect_err("invalid align pos");
            assert_eq!(
                error.code(),
                NativeErrorCode::InvalidInput,
                "align pos {value}: {}",
                error.message()
            );
        }
    }

    #[test]
    fn save_bbox_rejects_non_integer_excluded_patterns_and_drift_times() {
        let mut input = save_bbox_input(0.0, None);
        input.align_state.excluded_patterns = vec![AlignPatternCoord { i: 1.5, j: 0.0 }];
        let error = SaveBboxInputV2::try_from(input).expect_err("fractional i");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = save_bbox_input(0.0, None);
        input.align_state.excluded_patterns = vec![AlignPatternCoord {
            i: 0.0,
            j: f64::from(i32::MAX) + 1.0,
        }];
        let error = SaveBboxInputV2::try_from(input).expect_err("overflowing j");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = save_bbox_input(0.0, None);
        input.align_state.drift = Some(AlignDrift {
            reference_time: 1.5,
            interpolation: "linear".to_string(),
            keyframes: vec![DriftKeyframe {
                time: 0.0,
                dx: 0.0,
                dy: 0.0,
            }],
        });
        let error = SaveBboxInputV2::try_from(input).expect_err("fractional reference time");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = save_bbox_input(0.0, None);
        input.align_state.drift = Some(AlignDrift {
            reference_time: 0.0,
            interpolation: "linear".to_string(),
            keyframes: vec![DriftKeyframe {
                time: 0.5,
                dx: 0.0,
                dy: 0.0,
            }],
        });
        let error = SaveBboxInputV2::try_from(input).expect_err("fractional keyframe time");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);
    }

    #[test]
    fn save_bbox_rejects_non_finite_grid_geometry_and_drift_offsets() {
        let mut input = save_bbox_input(0.0, None);
        input.align_state.grid.tx = f64::NAN;
        let error = SaveBboxInputV2::try_from(input).expect_err("NaN tx");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = save_bbox_input(0.0, None);
        input.align_state.grid.spacing_a = f64::INFINITY;
        let error = SaveBboxInputV2::try_from(input).expect_err("infinite spacing");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = save_bbox_input(0.0, None);
        input.align_state.drift = Some(AlignDrift {
            reference_time: 0.0,
            interpolation: "linear".to_string(),
            keyframes: vec![DriftKeyframe {
                time: 0.0,
                dx: f64::NAN,
                dy: 0.0,
            }],
        });
        let error = SaveBboxInputV2::try_from(input).expect_err("NaN drift offset");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);
    }

    #[test]
    fn detect_grid_rejects_non_finite_overrides() {
        for field in [
            "pattern_width",
            "pattern_height",
            "min_spacing",
            "max_spacing",
        ] {
            let mut input = DetectGridInput {
                source: SourceDescriptor {
                    kind: "folder".to_string(),
                    path: "/source".to_string(),
                    subfolder_template: Some("Pos{p}".to_string()),
                    filename_template: Some("img_{c}.png".to_string()),
                },
                frame: FrameIndex {
                    pos: 0.0,
                    channel: 0.0,
                    time: 0.0,
                    z: 0.0,
                },
                shape: None,
                pattern_width: None,
                pattern_height: None,
                min_spacing: None,
                max_spacing: None,
            };
            match field {
                "pattern_width" => input.pattern_width = Some(f64::NAN),
                "pattern_height" => input.pattern_height = Some(f64::NAN),
                "min_spacing" => input.min_spacing = Some(f64::NEG_INFINITY),
                _ => input.max_spacing = Some(f64::INFINITY),
            }
            let error = DetectGridInputV1::try_from(input).expect_err("non-finite override");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "{field}");
        }
    }

    #[test]
    fn crop_position_input_rejects_non_integer_positions() {
        for &value in &invalid_integers() {
            let error = CropPositionInputV2::try_from(CropPositionInput {
                workspace_path: "/w".to_string(),
                source: SourceDescriptor {
                    kind: "folder".to_string(),
                    path: "/source".to_string(),
                    subfolder_template: Some("Pos{p}".to_string()),
                    filename_template: Some("img_{c}.png".to_string()),
                },
                pos: value,
            })
            .expect_err("invalid crop position");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "pos {value}");
        }
    }

    #[test]
    fn annotation_mask_rejects_non_integer_dimensions() {
        for &value in &invalid_integers() {
            let error = AnnotationMaskV2::try_from(AnnotationMask {
                width: value,
                height: 3.0,
                format: "png".to_string(),
                bytes: Uint8Array::new(vec![0]),
            })
            .expect_err("invalid width");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "width {value}");

            let error = AnnotationMaskV2::try_from(AnnotationMask {
                width: 4.0,
                height: value,
                format: "png".to_string(),
                bytes: Uint8Array::new(vec![0]),
            })
            .expect_err("invalid height");
            assert_eq!(
                error.code(),
                NativeErrorCode::InvalidInput,
                "height {value}"
            );
        }
    }

    #[test]
    fn smart_segment_rejects_non_integer_labels_and_contrast() {
        let base = || SmartSegmentInput {
            workspace_path: "/w".to_string(),
            frame: RoiFrameIndex {
                pos: 0.0,
                roi: 0.0,
                channel: 0.0,
                time: 0.0,
                z: 0.0,
            },
            points: vec![SmartSegmentPoint {
                x: 1.5,
                y: -2.25,
                label: 1.0,
            }],
            contrast: None,
        };

        let mut input = base();
        input.points[0].label = 0.5;
        let error = SmartSegmentInputV2::try_from(input).expect_err("fractional label");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = base();
        input.points[0].x = f64::NAN;
        let error = SmartSegmentInputV2::try_from(input).expect_err("NaN point");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        let mut input = base();
        input.contrast = Some(ContrastRangeInput { min: 1.5, max: 2.0 });
        let error = SmartSegmentInputV2::try_from(input).expect_err("fractional contrast");
        assert_eq!(error.code(), NativeErrorCode::InvalidInput);

        // Fractional coordinates are valid; only integral fields are strict.
        let dto = SmartSegmentInputV2::try_from(base()).expect("fractional points");
        assert_eq!(dto.points[0].x, 1.5);
        assert_eq!(dto.points[0].y, -2.25);
        assert_eq!(dto.points[0].label, 1);
    }

    #[test]
    fn output_paths_rejects_non_integer_positions() {
        for &value in &invalid_integers() {
            let error = output_paths(value).expect_err("invalid pos");
            assert!(
                error.to_string().contains("invalid_input:"),
                "pos {value}: {error}"
            );
        }
        assert_eq!(output_paths(7.0).expect("valid").bbox, "bbox/Pos7.csv");
    }
}
