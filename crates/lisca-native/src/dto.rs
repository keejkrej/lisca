//! Small, hand-written, versioned DTOs for the native module.
//!
//! These types are the module's public contract. They are deliberately not
//! generated from any wire protocol and not NAPI classes: a NAPI adapter
//! and a pure-Rust Rune consumer both translate to and from these structs.
//! Bump [`INTERFACE_VERSION`] and add a `V2` type instead of changing a field.

use serde::{Deserialize, Serialize};

/// Version of the DTO surface below.
///
/// `2` adds the product reads/writes (assay document, alignment state, ROI
/// annotation, analysis manifest, smart segment). The four original operation
/// shapes stay compatible; only additive `V2` DTOs and the interface version
/// changed.
pub const INTERFACE_VERSION: u32 = 2;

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
///
/// The numeric axis values are the indices every later request uses. The
/// `*_labels` fields are the reader's own axis labels (folder name segments,
/// ND2/CZI series labels, zero padding preserved); they are not derived from
/// the numeric values. A reader with no labels leaves a list empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSummaryV1 {
    pub version: u32,
    pub source: SourceDescriptorV1,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub position_labels: Vec<String>,
    pub positions: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_labels: Vec<String>,
    pub channels: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_labels: Vec<String>,
    pub times: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub z_slice_labels: Vec<String>,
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

// ---------------------------------------------------------------------------
// Interface v2: product reads and writes.
// ---------------------------------------------------------------------------

/// The editable grid half of a saved alignment state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridStateV2 {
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
}

/// One detected pattern box, with its lattice identity `(i, j)` and ROI index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternBoxV2 {
    pub roi: u32,
    pub i: i32,
    pub j: i32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A lattice coordinate excluded from an alignment state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternCoordV2 {
    pub i: i32,
    pub j: i32,
}

/// One drift keyframe saved with an alignment state.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriftKeyframeV2 {
    pub time: u32,
    pub dx: f64,
    pub dy: f64,
}

/// Time-lapse drift correction saved with an alignment state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignDriftV2 {
    pub reference_time: u32,
    pub interpolation: String,
    pub keyframes: Vec<DriftKeyframeV2>,
}

/// A full saved alignment state plus the Position identity it belongs to.
///
/// The identity fields are filled by the core on load and checked on save: a
/// state cannot be written under a different Position or workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAlignStateV2 {
    pub version: u32,
    pub workspace_path: String,
    pub pos: u32,
    pub grid: GridStateV2,
    pub excluded_patterns: Vec<PatternCoordV2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<AlignDriftV2>,
}

/// Result of detecting a lattice, including the CSV and pattern identity that
/// `save_bbox` consumes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectGridResultV2 {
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
    /// `roi,x,y,w,h` CSV ready for [`NativeInterface::save_bbox`].
    pub csv: String,
    pub patterns: Vec<PatternBoxV2>,
}

/// Save one Position's bbox CSV and alignment state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBboxInputV2 {
    pub workspace_path: String,
    pub pos: u32,
    pub csv: String,
    pub align_state: SavedAlignStateV2,
    /// When `false`, an existing bbox/alignment state is a `conflict`.
    #[serde(default)]
    pub overwrite: bool,
}

/// Paths written by [`NativeInterface::save_bbox`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBboxResultV2 {
    pub version: u32,
    pub pos: u32,
    pub bbox_path: String,
    pub align_path: String,
    pub replaced_existing: bool,
}

/// Workspace-relative paths the Align stage writes for one Position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignOutputPathsV2 {
    pub bbox: String,
    pub align: String,
    pub roi: String,
}

/// Inspect one Position before cropping it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropPositionInputV2 {
    pub workspace_path: String,
    pub source: SourceDescriptorV1,
    pub pos: u32,
}

/// Crop planning facts for one Position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropPositionV2 {
    pub version: u32,
    pub pos: u32,
    /// TIFF pages the Position would write.
    pub roi_pages: u32,
    /// The saved bbox CSV has no rows.
    pub skipped: bool,
    /// A published `roi/Pos{n}` folder already exists.
    pub roi_exists: bool,
}

/// One ROI entry from `roi/Pos{n}/index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiBoxV2 {
    pub roi: u32,
    pub file_name: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One Position in a cropped ROI workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiPositionV2 {
    pub pos: u32,
    pub channels: Vec<u32>,
    pub times: Vec<u32>,
    pub z_slices: Vec<u32>,
    pub rois: Vec<RoiBoxV2>,
}

/// The ROI workspace the Annotate stage reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiWorkspaceScanV2 {
    pub version: u32,
    pub positions: Vec<RoiPositionV2>,
}

/// One annotation classification label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationLabelV2 {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// One ROI frame (includes the ROI index, unlike [`FrameIndexV1`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiFrameIndexV2 {
    pub pos: u32,
    pub roi: u32,
    pub channel: u32,
    pub time: u32,
    pub z: u32,
}

/// A per-frame annotation record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiFrameAnnotationV2 {
    pub classification_label_id: Option<String>,
    pub mask_path: Option<String>,
    pub updated_at: Option<String>,
}

/// Annnotation mask bytes plus the dimensions they must match.
///
/// PNG is the on-disk format; the core keeps the bytes typed so NAPI can pass
/// a `Uint8Array` rather than a base64 string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationMaskV2 {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub bytes: Vec<u8>,
}

/// A loaded per-frame annotation and its mask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedRoiAnnotationV2 {
    pub version: u32,
    pub frame: RoiFrameIndexV2,
    pub annotation: RoiFrameAnnotationV2,
    pub mask: Option<AnnotationMaskV2>,
}

/// Save one per-frame annotation. `None` mask removes the mask file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRoiAnnotationInputV2 {
    pub workspace_path: String,
    pub frame: RoiFrameIndexV2,
    pub classification_label_id: Option<String>,
    pub mask: Option<AnnotationMaskV2>,
}

/// One SAM prompt point (label `1` foreground, `0` background).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartSegmentPointV2 {
    pub x: f64,
    pub y: f64,
    pub label: u32,
}

/// Run Smart segment (SlimSAM) on one ROI frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartSegmentInputV2 {
    pub workspace_path: String,
    pub frame: RoiFrameIndexV2,
    pub points: Vec<SmartSegmentPointV2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast: Option<ContrastRangeV1>,
}

/// Smart segment output; `mask` is one `u8` class index per ROI pixel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartSegmentResultV2 {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub mask: Vec<u8>,
}

/// One output file in the analysis manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisFileV2 {
    pub kind: String,
    pub file_name: String,
    pub path: String,
}

/// The workspace's analysis outputs. Sorting stays in the core; filtering is
/// the UI's job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisManifestV2 {
    pub version: u32,
    pub workspace_path: String,
    pub files: Vec<AnalysisFileV2>,
}

/// Read the workspace's `assay.json` as canonical, validated text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssayDocumentV2 {
    pub version: u32,
    pub path: String,
    pub valid: bool,
    /// A preview summary, including partial fields when the file is invalid.
    pub summary: Option<AssaySummaryV1>,
    pub errors: Vec<String>,
    /// The canonical text after workspace migrations. Empty when unreadable.
    pub json: String,
}

/// Save a complete assay document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAssayInputV2 {
    pub workspace_path: String,
    /// Complete `assay.json` text. Every assay variant field is preserved.
    pub json: String,
}

/// The saved assay's path and parsed summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAssayResultV2 {
    pub version: u32,
    pub path: String,
    pub summary: AssaySummaryV1,
}
