//! Small, hand-written, versioned DTOs for the native module.
//!
//! These types are the module's public contract. They are deliberately not
//! generated from the app wire protocol and not NAPI classes: a NAPI adapter
//! and a pure-Rust Rune consumer both translate to and from these structs.
//! Bump [`INTERFACE_VERSION`] and add a `V2` type instead of changing a field.

use serde::{Deserialize, Serialize};

/// Version of the DTO surface below.
pub const INTERFACE_VERSION: u32 = 1;

/// How far a workspace has progressed through the LiSCA workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceStageV1 {
    /// Frames only; no `assay.json`.
    Source,
    /// `assay.json` exists.
    Assay,
    /// Alignment wrote bbox or align state.
    Aligned,
    /// ROI crops exist.
    Cropped,
    /// Annotation masks or labels exist.
    Annotated,
    /// Analysis or mask results exist.
    Analyzed,
}

impl WorkspaceStageV1 {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Assay => "assay",
            Self::Aligned => "aligned",
            Self::Cropped => "cropped",
            Self::Annotated => "annotated",
            Self::Analyzed => "analyzed",
        }
    }
}

/// Where an acquisition's frames come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SourceDescriptorV1 {
    /// A folder of images matched by templates (`Pos{p}` etc.).
    Folder {
        path: String,
        subfolder_template: String,
        filename_template: String,
    },
    /// A Nikon ND2 file.
    Nd2 { path: String },
    /// A Zeiss CZI file.
    Czi { path: String },
}

impl SourceDescriptorV1 {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Folder { .. } => "folder",
            Self::Nd2 { .. } => "nd2",
            Self::Czi { .. } => "czi",
        }
    }

    pub fn path(&self) -> &str {
        match self {
            Self::Folder { path, .. } | Self::Nd2 { path } | Self::Czi { path } => path,
        }
    }
}

/// One frame in an acquisition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameIndexV1 {
    pub pos: u32,
    pub channel: u32,
    pub time: u32,
    pub z: u32,
}

/// Intensity range of a frame's pixels (the file's own contrast domain).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastRangeV1 {
    pub min: u32,
    pub max: u32,
}

/// A loaded frame. Pixels stay `u16`; `contrast` explains their domain.
///
/// Not `Serialize`: a full frame is megabytes of samples and the module passes
/// it by value to a Rust consumer rather than through JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameV1 {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u16>,
    pub contrast: ContrastRangeV1,
}

impl FrameV1 {
    pub fn new(width: u32, height: u32, pixels: Vec<u16>, contrast: ContrastRangeV1) -> Self {
        Self {
            version: INTERFACE_VERSION,
            width,
            height,
            pixels,
            contrast,
        }
    }
}

/// Axes of an acquisition, as scanned from its reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSummaryV1 {
    pub version: u32,
    pub source: SourceDescriptorV1,
    pub positions: Vec<u32>,
    pub channels: Vec<u32>,
    pub times: Vec<u32>,
    pub z_slices: Vec<u32>,
}

/// One sample row from `assay.json`, with its channel plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssaySampleV1 {
    pub name: String,
    /// The raw positions expression stored in `assay.json` (for example `0-3,6`).
    pub positions: String,
    pub segmentation_channel: Option<u32>,
    pub signal_channels: Vec<u32>,
}

/// What the workspace's `assay.json` says, when it can be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssaySummaryV1 {
    pub name: Option<String>,
    /// Assay type (`transfection`, `killing-death-reporter`, ...).
    pub assay_type: String,
    pub interval_seconds: Option<f64>,
    pub samples: Vec<AssaySampleV1>,
    pub default_segmentation_channel: Option<u32>,
    pub default_signal_channels: Vec<u32>,
    pub source: Option<SourceDescriptorV1>,
}

/// Result of opening a workspace folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSummaryV1 {
    pub version: u32,
    pub path: String,
    pub stage: WorkspaceStageV1,
    /// `None` when the workspace has no `assay.json`.
    pub assay: Option<AssaySummaryV1>,
    /// Set when `assay.json` exists but could not be read as a full assay file.
    pub assay_error: Option<String>,
    pub bbox_positions: Vec<u32>,
    pub roi_positions: Vec<u32>,
    /// ROI boxes across every canonical `bbox/Pos{n}.csv`.
    pub roi_count: u32,
    pub has_annotations: bool,
    pub has_analysis: bool,
}

/// Lattice geometry accepted by grid detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridShapeV1 {
    Rect,
    Square,
    Hex,
}

impl GridShapeV1 {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Square => "square",
            Self::Hex => "hex",
        }
    }
}

/// Options for detecting the micropattern lattice on one frame.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectGridOptionsV1 {
    pub frame: FrameIndexV1,
    pub shape: Option<GridShapeV1>,
    pub pattern_width: Option<f64>,
    pub pattern_height: Option<f64>,
    pub min_spacing: Option<f64>,
    pub max_spacing: Option<f64>,
}

/// A detect-grid request against an acquisition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectGridInputV1 {
    pub source: SourceDescriptorV1,
    #[serde(flatten)]
    pub options: DetectGridOptionsV1,
}

/// Detected lattice geometry, ready for an editable Align session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridPreviewV1 {
    pub version: u32,
    pub enabled: bool,
    pub shape: GridShapeV1,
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
