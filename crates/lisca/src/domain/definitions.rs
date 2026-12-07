#![allow(clippy::redundant_closure_call)]
#![allow(clippy::needless_lifetimes)]
#![allow(clippy::match_single_binding)]
#![allow(clippy::clone_on_copy)]
#![allow(clippy::derivable_impls)]
//! Persisted kernel and CLI types for LiSCA workspaces.
//!
//! These are the Rust-owned on-disk and command-line types the align, crop,
//! annotate, and analysis kernels read and write. They are hand-maintained
//! here: this file is the current explicit Rust source for their JSON shape.
//! It is not generated from `@lisca/contracts`, OpenAPI, or typify, and no
//! generator owns it.
//!
//! Field names and serde attributes below define the persisted workspace
//! format. Changing one is an on-disk migration, not a wire-contract edit.

pub mod error {
    #[doc = r" Error from a `TryFrom` or `FromStr` implementation."]
    pub struct ConversionError(::std::borrow::Cow<'static, str>);
    impl ::std::error::Error for ConversionError {}
    impl ::std::fmt::Display for ConversionError {
        fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Display::fmt(&self.0, f)
        }
    }
    impl ::std::fmt::Debug for ConversionError {
        fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Debug::fmt(&self.0, f)
        }
    }
    impl From<&'static str> for ConversionError {
        fn from(value: &'static str) -> Self {
            Self(value.into())
        }
    }
    impl From<String> for ConversionError {
        fn from(value: String) -> Self {
            Self(value.into())
        }
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AlignDrift {
    pub interpolation: AlignDriftInterpolation,
    pub keyframes: ::std::vec::Vec<DriftKeyframe>,
    #[serde(rename = "referenceTime")]
    pub reference_time: u32,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum AlignDriftInterpolation {
    #[serde(rename = "linear")]
    Linear,
}
impl ::std::fmt::Display for AlignDriftInterpolation {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Linear => f.write_str("linear"),
        }
    }
}
impl ::std::str::FromStr for AlignDriftInterpolation {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "linear" => Ok(Self::Linear),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for AlignDriftInterpolation {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for AlignDriftInterpolation {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for AlignDriftInterpolation {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AlignGridPatternBox {
    pub h: u32,
    pub i: i32,
    pub j: i32,
    pub w: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AlignGridPatternCoord {
    pub i: i32,
    pub j: i32,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum AlignGridShape {
    #[serde(rename = "rect")]
    Rect,
    #[serde(rename = "square")]
    Square,
    #[serde(rename = "hex")]
    Hex,
}
impl ::std::fmt::Display for AlignGridShape {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Rect => f.write_str("rect"),
            Self::Square => f.write_str("square"),
            Self::Hex => f.write_str("hex"),
        }
    }
}
impl ::std::str::FromStr for AlignGridShape {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "rect" => Ok(Self::Rect),
            "square" => Ok(Self::Square),
            "hex" => Ok(Self::Hex),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for AlignGridShape {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for AlignGridShape {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for AlignGridShape {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AlignGridState {
    pub enabled: bool,
    pub opacity: f64,
    #[serde(rename = "patternHeight")]
    pub pattern_height: f64,
    #[serde(rename = "patternWidth")]
    pub pattern_width: f64,
    pub rotation: f64,
    pub shape: AlignGridShape,
    #[serde(rename = "spacingA")]
    pub spacing_a: f64,
    #[serde(rename = "spacingB")]
    pub spacing_b: f64,
    pub tx: f64,
    pub ty: f64,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AlignOutputPaths {
    pub align: ::std::string::String,
    pub bbox: ::std::string::String,
    pub roi: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
#[serde(tag = "kind")]
pub enum AlignerSource {
    #[serde(rename = "folder")]
    Folder {
        #[serde(rename = "filenameTemplate")]
        filename_template: ::std::string::String,
        path: ::std::string::String,
        #[serde(rename = "subfolderTemplate")]
        subfolder_template: ::std::string::String,
    },
    #[serde(rename = "nd2")]
    Nd2 { path: ::std::string::String },
    #[serde(rename = "czi")]
    Czi { path: ::std::string::String },
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AnalysisCsvFile {
    pub csv: ::std::string::String,
    #[serde(rename = "fileName")]
    pub file_name: ::std::string::String,
    pub kind: ::std::string::String,
    pub path: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AnnotationLabel {
    pub color: ::std::string::String,
    pub id: ::std::string::String,
    pub name: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayAnalysisConfig {
    #[serde(default, skip_serializing_if = "::std::option::Option::is_none")]
    pub channels: ::std::option::Option<AssayChannels>,
    #[serde(
        rename = "sampleChannels",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub sample_channels: ::std::vec::Vec<AssaySampleChannels>,
    #[serde(
        rename = "skipSegment",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub skip_segment: ::std::option::Option<bool>,
    #[serde(
        rename = "maxMaskArea",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub max_mask_area: ::std::option::Option<f64>,
    #[serde(
        rename = "minGradient",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub min_gradient: ::std::option::Option<f64>,
    #[serde(
        rename = "boxSize",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub box_size: ::std::option::Option<u32>,
    #[serde(
        rename = "piIntensityThreshold",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub pi_intensity_threshold: ::std::option::Option<f64>,
}
impl ::std::default::Default for AssayAnalysisConfig {
    fn default() -> Self {
        Self {
            channels: Default::default(),
            sample_channels: Default::default(),
            skip_segment: Default::default(),
            max_mask_area: Default::default(),
            min_gradient: Default::default(),
            box_size: Default::default(),
            pi_intensity_threshold: Default::default(),
        }
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayChannels {
    pub segmentation: u32,
    pub signal: AssaySignalChannels,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
#[serde(tag = "type")]
pub enum AssayData {
    #[serde(rename = "folder")]
    Folder {
        path: ::std::string::String,
        template: AssayFolderTemplate,
    },
    #[serde(rename = "nd2")]
    Nd2 { path: ::std::string::String },
    #[serde(rename = "czi")]
    Czi { path: ::std::string::String },
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayFolderTemplate {
    pub filename: ::std::string::String,
    pub subfolder: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayInterval {
    pub unit: AssayIntervalUnit,
    pub value: ::std::option::Option<f64>,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum AssayIntervalUnit {
    #[serde(rename = "second")]
    Second,
    #[serde(rename = "minute")]
    Minute,
    #[serde(rename = "hour")]
    Hour,
}
impl ::std::fmt::Display for AssayIntervalUnit {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Second => f.write_str("second"),
            Self::Minute => f.write_str("minute"),
            Self::Hour => f.write_str("hour"),
        }
    }
}
impl ::std::str::FromStr for AssayIntervalUnit {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "second" => Ok(Self::Second),
            "minute" => Ok(Self::Minute),
            "hour" => Ok(Self::Hour),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for AssayIntervalUnit {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for AssayIntervalUnit {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for AssayIntervalUnit {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayJsonFile {
    #[serde(default, skip_serializing_if = "::std::option::Option::is_none")]
    pub analysis: ::std::option::Option<AssayAnalysisConfig>,
    pub data: AssayData,
    pub interval: AssayInterval,
    pub name: ::std::string::String,
    #[serde(
        rename = "positionIndexVersion",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub position_index_version: ::std::option::Option<u32>,
    pub samples: AssaySamples,
    #[serde(rename = "type")]
    pub type_: AssayType,
    pub workspace: AssayWorkspace,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssaySampleChannels {
    pub sample: ::std::string::String,
    pub segmentation: u32,
    pub signal: AssaySignalChannels,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssaySampleRow {
    pub name: ::std::string::String,
    pub positions: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
#[serde(transparent)]
pub struct AssaySamples(pub ::std::vec::Vec<AssaySampleRow>);
impl ::std::ops::Deref for AssaySamples {
    type Target = ::std::vec::Vec<AssaySampleRow>;
    fn deref(&self) -> &::std::vec::Vec<AssaySampleRow> {
        &self.0
    }
}
impl ::std::convert::From<AssaySamples> for ::std::vec::Vec<AssaySampleRow> {
    fn from(value: AssaySamples) -> Self {
        value.0
    }
}
impl ::std::convert::From<::std::vec::Vec<AssaySampleRow>> for AssaySamples {
    fn from(value: ::std::vec::Vec<AssaySampleRow>) -> Self {
        Self(value)
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
#[serde(transparent)]
pub struct AssaySignalChannels(pub ::std::vec::Vec<u32>);
impl ::std::ops::Deref for AssaySignalChannels {
    type Target = ::std::vec::Vec<u32>;
    fn deref(&self) -> &::std::vec::Vec<u32> {
        &self.0
    }
}
impl ::std::convert::From<AssaySignalChannels> for ::std::vec::Vec<u32> {
    fn from(value: AssaySignalChannels) -> Self {
        value.0
    }
}
impl ::std::convert::From<::std::vec::Vec<u32>> for AssaySignalChannels {
    fn from(value: ::std::vec::Vec<u32>) -> Self {
        Self(value)
    }
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum AssayType {
    #[serde(rename = "transfection")]
    Transfection,
    #[serde(rename = "killing-death-reporter")]
    KillingDeathReporter,
    #[serde(rename = "killing-engagement")]
    KillingEngagement,
    #[serde(rename = "lnp-binding")]
    LnpBinding,
}
impl ::std::fmt::Display for AssayType {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Transfection => f.write_str("transfection"),
            Self::KillingDeathReporter => f.write_str("killing-death-reporter"),
            Self::KillingEngagement => f.write_str("killing-engagement"),
            Self::LnpBinding => f.write_str("lnp-binding"),
        }
    }
}
impl ::std::str::FromStr for AssayType {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "transfection" => Ok(Self::Transfection),
            "killing-death-reporter" => Ok(Self::KillingDeathReporter),
            "killing-engagement" => Ok(Self::KillingEngagement),
            "lnp-binding" => Ok(Self::LnpBinding),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for AssayType {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for AssayType {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for AssayType {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct AssayWorkspace {
    pub path: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct ContrastWindow {
    pub max: u32,
    pub min: u32,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum CropOutputFormat {
    #[serde(rename = "tiff")]
    Tiff,
}
impl ::std::fmt::Display for CropOutputFormat {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Tiff => f.write_str("tiff"),
        }
    }
}
impl ::std::str::FromStr for CropOutputFormat {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "tiff" => Ok(Self::Tiff),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for CropOutputFormat {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for CropOutputFormat {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for CropOutputFormat {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct CropRoiProgress {
    #[serde(rename = "completedPositions")]
    pub completed_positions: u32,
    #[serde(rename = "completedRois")]
    pub completed_rois: u32,
    #[serde(default, skip_serializing_if = "::std::option::Option::is_none")]
    pub error: ::std::option::Option<::std::string::String>,
    pub message: ::std::option::Option<::std::string::String>,
    pub position: ::std::option::Option<u32>,
    #[serde(rename = "requestId")]
    pub request_id: ::std::string::String,
    #[serde(
        rename = "skippedPositions",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub skipped_positions: ::std::vec::Vec<u32>,
    pub status: CropRoiStatus,
    #[serde(rename = "totalPositions")]
    pub total_positions: u32,
    #[serde(rename = "totalRois")]
    pub total_rois: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct CropRoiRequest {
    #[serde(
        rename = "outputFormat",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub output_format: ::std::option::Option<CropOutputFormat>,
    pub overwrite: bool,
    pub positions: ::std::vec::Vec<u32>,
    #[serde(rename = "requestId")]
    pub request_id: ::std::string::String,
    pub source: AlignerSource,
    #[serde(rename = "workspacePath")]
    pub workspace_path: ::std::string::String,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum CropRoiStatus {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "error")]
    Error,
}
impl ::std::fmt::Display for CropRoiStatus {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Queued => f.write_str("queued"),
            Self::Running => f.write_str("running"),
            Self::Completed => f.write_str("completed"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Error => f.write_str("error"),
        }
    }
}
impl ::std::str::FromStr for CropRoiStatus {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for CropRoiStatus {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for CropRoiStatus {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for CropRoiStatus {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct DetectGridRequest {
    #[serde(
        rename = "maxSpacing",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub max_spacing: ::std::option::Option<f64>,
    #[serde(
        rename = "minSpacing",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub min_spacing: ::std::option::Option<f64>,
    #[serde(
        rename = "patternHeight",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub pattern_height: ::std::option::Option<f64>,
    #[serde(
        rename = "patternWidth",
        default,
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub pattern_width: ::std::option::Option<f64>,
    pub request: FrameRequest,
    #[serde(default, skip_serializing_if = "::std::option::Option::is_none")]
    pub shape: ::std::option::Option<AlignGridShape>,
    pub source: AlignerSource,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct DetectGridResponse {
    pub confidence: f64,
    pub count: u32,
    pub grid: AlignGridState,
    pub islands: u32,
    #[serde(rename = "residualPx")]
    pub residual_px: f64,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct DriftKeyframe {
    pub dx: f64,
    pub dy: f64,
    pub time: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct FramePayload {
    #[serde(rename = "appliedContrast")]
    pub applied_contrast: ContrastWindow,
    #[serde(rename = "contrastDomain")]
    pub contrast_domain: ContrastWindow,
    #[serde(rename = "dataBase64")]
    pub data_base64: ::std::string::String,
    pub height: u32,
    #[serde(rename = "pixelType")]
    pub pixel_type: PixelType,
    #[serde(rename = "suggestedContrast")]
    pub suggested_contrast: ContrastWindow,
    pub width: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct FrameRequest {
    pub channel: u32,
    pub pos: u32,
    pub time: u32,
    pub z: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct LoadedRoiFrameAnnotation {
    pub annotation: RoiFrameAnnotation,
    #[serde(rename = "maskBase64Png")]
    pub mask_base64_png: ::std::option::Option<::std::string::String>,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum PixelType {
    #[serde(rename = "uint8")]
    Uint8,
    #[serde(rename = "uint8clamped")]
    Uint8clamped,
    #[serde(rename = "int8")]
    Int8,
    #[serde(rename = "uint16")]
    Uint16,
    #[serde(rename = "int16")]
    Int16,
    #[serde(rename = "uint32")]
    Uint32,
    #[serde(rename = "int32")]
    Int32,
}
impl ::std::fmt::Display for PixelType {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Uint8 => f.write_str("uint8"),
            Self::Uint8clamped => f.write_str("uint8clamped"),
            Self::Int8 => f.write_str("int8"),
            Self::Uint16 => f.write_str("uint16"),
            Self::Int16 => f.write_str("int16"),
            Self::Uint32 => f.write_str("uint32"),
            Self::Int32 => f.write_str("int32"),
        }
    }
}
impl ::std::str::FromStr for PixelType {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "uint8" => Ok(Self::Uint8),
            "uint8clamped" => Ok(Self::Uint8clamped),
            "int8" => Ok(Self::Int8),
            "uint16" => Ok(Self::Uint16),
            "int16" => Ok(Self::Int16),
            "uint32" => Ok(Self::Uint32),
            "int32" => Ok(Self::Int32),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for PixelType {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for PixelType {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for PixelType {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiBbox {
    pub h: u32,
    pub roi: u32,
    pub w: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiFrameAnnotation {
    #[serde(rename = "classificationLabelId")]
    pub classification_label_id: ::std::option::Option<::std::string::String>,
    #[serde(rename = "maskPath")]
    pub mask_path: ::std::option::Option<::std::string::String>,
    #[serde(rename = "updatedAt")]
    pub updated_at: ::std::option::Option<::std::string::String>,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiFrameAnnotationPayload {
    #[serde(rename = "classificationLabelId")]
    pub classification_label_id: ::std::option::Option<::std::string::String>,
    #[serde(rename = "maskBase64Png")]
    pub mask_base64_png: ::std::option::Option<::std::string::String>,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiFrameRequest {
    pub channel: u32,
    pub pos: u32,
    pub roi: u32,
    pub time: u32,
    pub z: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiIndexEntry {
    pub bbox: RoiBbox,
    #[serde(rename = "fileName")]
    pub file_name: ::std::string::String,
    pub roi: u32,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiIndexFile {
    #[serde(rename = "axisOrder")]
    pub axis_order: RoiIndexFileAxisOrder,
    #[serde(rename = "channelCount")]
    pub channel_count: u32,
    pub position: u32,
    pub rois: ::std::vec::Vec<RoiIndexEntry>,
    #[serde(rename = "timeCount")]
    pub time_count: u32,
    #[serde(
        rename = "timeIndices",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub time_indices: ::std::vec::Vec<u32>,
    #[serde(rename = "zCount")]
    pub z_count: u32,
}

#[derive(
    :: serde :: Deserialize,
    :: serde :: Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum RoiIndexFileAxisOrder {
    #[serde(rename = "TCZYX")]
    Tczyx,
}
impl ::std::fmt::Display for RoiIndexFileAxisOrder {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Tczyx => f.write_str("TCZYX"),
        }
    }
}
impl ::std::str::FromStr for RoiIndexFileAxisOrder {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "TCZYX" => Ok(Self::Tczyx),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for RoiIndexFileAxisOrder {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for RoiIndexFileAxisOrder {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for RoiIndexFileAxisOrder {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiPositionScan {
    pub channels: ::std::vec::Vec<u32>,
    pub pos: u32,
    pub rois: ::std::vec::Vec<RoiIndexEntry>,
    pub times: ::std::vec::Vec<u32>,
    #[serde(rename = "zSlices")]
    pub z_slices: ::std::vec::Vec<u32>,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct RoiWorkspaceScan {
    pub positions: ::std::vec::Vec<RoiPositionScan>,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct SaveBboxResponse {
    pub error: ::std::option::Option<::std::string::String>,
    pub ok: bool,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct SavedAlignState {
    #[serde(default, skip_serializing_if = "::std::option::Option::is_none")]
    pub drift: ::std::option::Option<AlignDrift>,
    #[serde(rename = "excludedPatterns")]
    pub excluded_patterns: ::std::vec::Vec<AlignGridPatternCoord>,
    pub grid: AlignGridState,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct SmartSegmentPoint {
    pub label: SmartSegmentPointLabel,
    pub x: f64,
    pub y: f64,
}

#[derive(:: serde :: Serialize, Clone, Debug)]
#[serde(transparent)]
pub struct SmartSegmentPointLabel(f64);
impl ::std::ops::Deref for SmartSegmentPointLabel {
    type Target = f64;
    fn deref(&self) -> &f64 {
        &self.0
    }
}
impl ::std::convert::From<SmartSegmentPointLabel> for f64 {
    fn from(value: SmartSegmentPointLabel) -> Self {
        value.0
    }
}
impl ::std::convert::TryFrom<f64> for SmartSegmentPointLabel {
    type Error = self::error::ConversionError;
    fn try_from(value: f64) -> ::std::result::Result<Self, self::error::ConversionError> {
        if ![0_f64, 1_f64].contains(&value) {
            Err("invalid value".into())
        } else {
            Ok(Self(value))
        }
    }
}
impl<'de> ::serde::Deserialize<'de> for SmartSegmentPointLabel {
    fn deserialize<D>(deserializer: D) -> ::std::result::Result<Self, D::Error>
    where
        D: ::serde::Deserializer<'de>,
    {
        Self::try_from(<f64>::deserialize(deserializer)?)
            .map_err(|e| <D::Error as ::serde::de::Error>::custom(e.to_string()))
    }
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct SmartSegmentRequest {
    pub contrast: ::std::option::Option<ContrastWindow>,
    pub points: ::std::vec::Vec<SmartSegmentPoint>,
    pub request: RoiFrameRequest,
    #[serde(rename = "workspacePath")]
    pub workspace_path: ::std::string::String,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct SmartSegmentResponse {
    pub mask: ::std::vec::Vec<u32>,
}

#[derive(:: serde :: Deserialize, :: serde :: Serialize, Clone, Debug)]
pub struct WorkspaceScan {
    #[serde(
        rename = "channelLabels",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub channel_labels: ::std::vec::Vec<::std::string::String>,
    pub channels: ::std::vec::Vec<u32>,
    #[serde(
        rename = "positionLabels",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub position_labels: ::std::vec::Vec<::std::string::String>,
    pub positions: ::std::vec::Vec<u32>,
    #[serde(
        rename = "timeLabels",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub time_labels: ::std::vec::Vec<::std::string::String>,
    pub times: ::std::vec::Vec<u32>,
    #[serde(
        rename = "zSliceLabels",
        default,
        skip_serializing_if = "::std::vec::Vec::is_empty"
    )]
    pub z_slice_labels: ::std::vec::Vec<::std::string::String>,
    #[serde(rename = "zSlices")]
    pub z_slices: ::std::vec::Vec<u32>,
}
