//! Thin Node-API adapter over [`lisca_native`].
//!
//! This crate only translates between NAPI objects and the core DTOs. It must
//! not grow domain logic: every operation delegates to
//! `lisca_native::NativeInterface` or the core handles. The NAPI types below
//! are deliberately separate from the core types so the core stays usable from
//! pure Rust (the Rune shell) without napi-rs.

use lisca_native::{
    Acquisition, DetectGridInputV1, DetectGridOptionsV1, FrameIndexV1, FrameV1, GridPreviewV1,
    GridShapeV1, NativeCore, NativeError, NativeErrorCode, NativeInterface, SourceDescriptorV1,
    SourceSummaryV1, WorkspaceSummaryV1, INTERFACE_VERSION,
};
use napi::bindgen_prelude::{AsyncTask, Task, Uint16Array};
use napi::{Env, Result, Status};
use napi_derive::napi;

/// Version of the exposed native operation surface.
#[napi]
pub fn interface_version() -> u32 {
    INTERFACE_VERSION
}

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
/// coerce them into an arbitrary `u32`. They are converted to the core's
/// strongly typed [`FrameIndexV1`] only after validation.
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

/// Validate one frame-axis value as a finite integer in the `u32` range.
fn frame_index_component(field: &str, value: f64) -> std::result::Result<u32, NativeError> {
    if !value.is_finite() || value.fract() != 0.0 || value < 0.0 || value > f64::from(u32::MAX) {
        return Err(NativeError::invalid_input(format!(
            "frame.{field} must be a finite integer between 0 and {}",
            u32::MAX
        )));
    }
    Ok(value as u32)
}

/// Intensity range of a frame's pixels.
#[napi(object)]
pub struct ContrastRange {
    pub min: u32,
    pub max: u32,
}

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

impl From<lisca_native::AssaySummaryV1> for AssaySummary {
    fn from(assay: lisca_native::AssaySummaryV1) -> Self {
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

/// Axes of an acquisition.
#[napi(object)]
pub struct SourceSummary {
    pub version: u32,
    pub source: SourceDescriptor,
    pub positions: Vec<u32>,
    pub channels: Vec<u32>,
    pub times: Vec<u32>,
    pub z_slices: Vec<u32>,
}

impl From<SourceSummaryV1> for SourceSummary {
    fn from(summary: SourceSummaryV1) -> Self {
        Self {
            version: summary.version,
            source: summary.source.into(),
            positions: summary.positions,
            channels: summary.channels,
            times: summary.times,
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
                pattern_width: input.pattern_width,
                pattern_height: input.pattern_height,
                min_spacing: input.min_spacing,
                max_spacing: input.max_spacing,
            },
        })
    }
}

/// Detected micropattern lattice.
#[napi(object)]
pub struct GridPreview {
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
}

impl From<GridPreviewV1> for GridPreview {
    fn from(preview: GridPreviewV1) -> Self {
        Self {
            version: preview.version,
            enabled: preview.enabled,
            shape: preview.shape.as_str().to_string(),
            tx: preview.tx,
            ty: preview.ty,
            rotation: preview.rotation,
            spacing_a: preview.spacing_a,
            spacing_b: preview.spacing_b,
            pattern_width: preview.pattern_width,
            pattern_height: preview.pattern_height,
            opacity: preview.opacity,
            count: preview.count,
            islands: preview.islands,
            confidence: preview.confidence,
            residual_px: preview.residual_px,
        }
    }
}

/// Open a workspace folder and summarize its assay and pipeline stage on the
/// libuv thread pool. It enumerates and parses canonical bbox CSVs, so it must
/// not block the JS thread.
#[napi(ts_return_type = "Promise<WorkspaceSummary>")]
pub fn open_workspace(workspace_path: String) -> Result<AsyncTask<OpenWorkspaceTask>> {
    Ok(AsyncTask::new(OpenWorkspaceTask { workspace_path }))
}

/// Scan an acquisition's positions and axes on the libuv thread pool.
/// ND2/CZI opens the file, so the scan must not block the JS thread.
#[napi(ts_return_type = "Promise<SourceSummary>")]
pub fn inspect_source(source: SourceDescriptor) -> Result<AsyncTask<InspectSourceTask>> {
    Ok(AsyncTask::new(InspectSourceTask {
        source: source.try_into().map_err(to_napi_error)?,
    }))
}

/// Load one frame on the libuv thread pool.
#[napi(ts_return_type = "Promise<FrameData>")]
pub fn load_frame(source: SourceDescriptor, frame: FrameIndex) -> Result<AsyncTask<LoadFrameTask>> {
    Ok(AsyncTask::new(LoadFrameTask {
        source: source.try_into().map_err(to_napi_error)?,
        frame: frame.try_into().map_err(to_napi_error)?,
    }))
}

/// Detect the micropattern lattice on the libuv thread pool.
#[napi(ts_return_type = "Promise<GridPreview>")]
pub fn detect_grid(input: DetectGridInput) -> Result<AsyncTask<DetectGridTask>> {
    Ok(AsyncTask::new(DetectGridTask {
        input: input.try_into().map_err(to_napi_error)?,
    }))
}

pub struct OpenWorkspaceTask {
    workspace_path: String,
}

impl Task for OpenWorkspaceTask {
    type Output = WorkspaceSummaryV1;
    type JsValue = WorkspaceSummary;

    fn compute(&mut self) -> Result<Self::Output> {
        NativeCore::new()
            .open_workspace(&self.workspace_path)
            .map_err(to_napi_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

pub struct InspectSourceTask {
    source: SourceDescriptorV1,
}

impl Task for InspectSourceTask {
    type Output = SourceSummaryV1;
    type JsValue = SourceSummary;

    fn compute(&mut self) -> Result<Self::Output> {
        NativeCore::new()
            .inspect_source(self.source.clone())
            .map_err(to_napi_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

pub struct LoadFrameTask {
    source: SourceDescriptorV1,
    frame: FrameIndexV1,
}
impl Task for LoadFrameTask {
    type Output = FrameV1;
    type JsValue = FrameData;

    fn compute(&mut self) -> Result<Self::Output> {
        Acquisition::open(self.source.clone())
            .load_frame(self.frame)
            .map_err(to_napi_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

pub struct DetectGridTask {
    input: DetectGridInputV1,
}

impl Task for DetectGridTask {
    type Output = GridPreviewV1;
    type JsValue = GridPreview;

    fn compute(&mut self) -> Result<Self::Output> {
        NativeCore::new()
            .detect_grid(self.input.clone())
            .map_err(to_napi_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

/// Map a core failure to a JS error whose message starts with the stable code.
fn to_napi_error(error: NativeError) -> napi::Error {
    let status = match error.code() {
        NativeErrorCode::InvalidInput => Status::InvalidArg,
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
        let invalid = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1.5,
            -1.0,
            -0.5,
            f64::from(u32::MAX) + 1.0,
        ];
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
}
