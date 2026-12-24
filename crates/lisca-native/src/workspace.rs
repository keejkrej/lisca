//! Opening a LiSCA workspace and summarizing what its folders already contain.
//!
//! This is the read-only "Workspace" handle of the native module. It never runs
//! migrations or writes files: a summary is safe to call on any folder.

use std::{collections::BTreeSet, fs, path::Path};

use lisca::analysis::position_index::{resolve_stored_file_ids, PositionCatalog, SourceKind};
use lisca::domain::{
    AssayAnalysisConfig, AssayData, AssayInterval, AssayJsonFile, AssaySampleChannels,
};
use lisca_workspace::{
    align_dir, analysis_dir, assay_json_path, bbox_csv_path, bbox_dir, mask_dir, pos_name,
    results_dir, roi_dir, ASSAY_JSON, POS_PREFIX,
};

use crate::dto::{
    AnalysisFileV2, AnalysisManifestV2, AssayDocumentV2, AssaySampleV1, AssaySummaryV1,
    SaveAssayResultV2, SourceDescriptorV1, SourceSummaryV1, WorkspaceStageV1, WorkspaceSummaryV1,
    INTERFACE_VERSION,
};
use crate::error::NativeError;
use crate::fs_util::{atomic_write, normalized_path};

/// An open workspace folder. Holds only the path; every method re-reads disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    root: std::path::PathBuf,
}

impl Workspace {
    /// Open a workspace folder. Fails when the path is missing or not a folder.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, NativeError> {
        let root = path.as_ref();
        if !root.exists() {
            return Err(NativeError::not_found(format!(
                "workspace {} does not exist",
                root.display()
            )));
        }
        if !root.is_dir() {
            return Err(NativeError::invalid_input(format!(
                "workspace {} is not a folder",
                root.display()
            )));
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    /// Open a workspace for a write, creating the folder when it is new.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, NativeError> {
        let root = path.as_ref();
        if root.exists() && !root.is_dir() {
            return Err(NativeError::invalid_input(format!(
                "workspace {} is not a folder",
                root.display()
            )));
        }
        fs::create_dir_all(root).map_err(|error| {
            NativeError::io(format!(
                "failed to create workspace {}: {error}",
                root.display()
            ))
        })?;
        Ok(Self {
            root: normalized_path(root),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Limit a source catalog to the Position groups configured for this
    /// acquisition. Missing or empty samples keep the full catalog. Invalid
    /// selections leave it intact and return an error so callers can allow
    /// previews while withholding writes that depend on the selection.
    pub fn scope_source_positions(
        &self,
        source: &SourceDescriptorV1,
        summary: &mut SourceSummaryV1,
    ) -> Result<(), NativeError> {
        let mut scoped = summary.clone();
        if let Some(reason) = self.scope_source_preview(source, &mut scoped)? {
            return Err(NativeError::invalid_input(reason));
        }
        *summary = scoped;
        Ok(())
    }

    /// Keep only positions from fully resolved samples for an Align preview.
    /// A returned warning blocks Crop even when other samples can be displayed.
    pub fn scope_source_preview(
        &self,
        source: &SourceDescriptorV1,
        summary: &mut SourceSummaryV1,
    ) -> Result<Option<String>, NativeError> {
        let json = match fs::read_to_string(assay_json_path(&self.root)) {
            Ok(json) => json,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(NativeError::io(format!("Read assay.json: {error}"))),
        };
        let assay = serde_json::from_str::<AssayJsonFile>(&json)
            .map_err(|error| NativeError::decode(format!("Read assay.json: {error}")))?;
        let samples = assay
            .samples
            .0
            .iter()
            .filter(|sample| !sample.positions.trim().is_empty());
        let matches_source = source_from_data(&assay.data) == *source;
        let catalog = PositionCatalog {
            kind: SourceKind::from_assay_data(&assay.data),
            ids: summary.positions.clone(),
            labels: summary.position_labels.clone(),
        };
        let mut selected = BTreeSet::new();
        let mut warning = None;
        for sample in samples {
            if !matches_source {
                return Err(NativeError::invalid_input(
                    "The selected acquisition differs from the assay acquisition.",
                ));
            }
            // A valid range cannot name more positions than the acquisition
            // contains. Reject an oversized expansion before parsing it.
            let oversized = sample
                .positions
                .split(',')
                .filter_map(|token| token.split_once(':'))
                .any(|(start, stop)| {
                    match (start.trim().parse::<u32>(), stop.trim().parse::<u32>()) {
                        (Ok(start), Ok(stop)) => {
                            u64::from(stop.saturating_sub(start)) >= catalog.ids.len() as u64
                        }
                        _ => false,
                    }
                });
            let resolved = if oversized || !valid_stored_positions(&sample.positions) {
                None
            } else {
                resolve_stored_file_ids(&sample.positions, assay.position_index_version, &catalog)
                    .ok()
                    .filter(|ids| !ids.is_empty())
            };
            if let Some(positions) = resolved {
                selected.extend(positions);
            } else {
                warning.get_or_insert_with(|| {
                    format!(
                        "Sample {:?} does not select valid positions in this acquisition.",
                        sample.name,
                    )
                });
            }
        }
        if selected.is_empty() && warning.is_none() {
            return Ok(None);
        }
        if summary.position_labels.len() == summary.positions.len() {
            let mut ids = summary.positions.iter();
            summary
                .position_labels
                .retain(|_| ids.next().is_some_and(|id| selected.contains(id)));
        } else {
            summary.position_labels.clear();
        }
        summary.positions.retain(|id| selected.contains(id));
        Ok(warning)
    }

    /// Read `assay.json`, run workspace migrations, and validate every invariant
    /// the Metadata stage relies on. The returned `json` is the exact text the
    /// caller saved, so assay-specific fields survive unchanged.
    pub fn read_assay_document(&self) -> Result<AssayDocumentV2, NativeError> {
        lisca::migrations::migrate_workspace(&self.root)
            .map_err(|error| NativeError::io(format!("workspace migration failed: {error}")))?;
        let path = assay_json_path(&self.root);
        let json = match fs::read_to_string(&path) {
            Ok(json) => json,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(AssayDocumentV2 {
                    version: INTERFACE_VERSION,
                    path: path.display().to_string(),
                    valid: false,
                    summary: None,
                    errors: vec![format!("{} does not exist", path.display())],
                    json: String::new(),
                })
            }
            Err(error) => {
                return Err(NativeError::io(format!(
                    "failed to read {}: {error}",
                    path.display()
                )))
            }
        };
        Ok(validate_assay_text(&path, json))
    }

    /// Validate a complete `assay.json` and publish it atomically.
    ///
    /// The text is parsed as the canonical `lisca` assay document (never a
    /// second scientific schema) and only written when the Metadata invariants
    /// hold. Every field of every assay variant stays in the file because the
    /// caller's own text is written rather than a reduced summary.
    pub fn save_assay_document(&self, json: &str) -> Result<SaveAssayResultV2, NativeError> {
        let path = assay_json_path(&self.root);
        let document = validate_assay_text(&path, json.to_string());
        if !document.valid {
            return Err(NativeError::invalid_input(document.errors.join("; ")));
        }
        let summary = document
            .summary
            .ok_or_else(|| NativeError::invalid_input("assay.json did not parse"))?;
        lisca::migrations::migrate_workspace(&self.root)
            .map_err(|error| NativeError::io(format!("workspace migration failed: {error}")))?;
        atomic_write(&path, json.as_bytes())?;
        Ok(SaveAssayResultV2 {
            version: INTERFACE_VERSION,
            path: path.display().to_string(),
            summary,
        })
    }

    /// Reuse the `lisca` analysis output scanner rather than duplicating the
    /// manifest layout in the native core.
    pub fn analysis_manifest(&self) -> Result<AnalysisManifestV2, NativeError> {
        let files = if lisca::analysis::analysis_incomplete(&self.root).map_err(NativeError::io)? {
            Vec::new()
        } else {
            lisca::analysis::workspace_analysis_manifest(&self.root).map_err(NativeError::io)?
        }
        .into_iter()
        .map(|file| AnalysisFileV2 {
            kind: file.kind,
            file_name: file.file_name,
            path: file.path,
        })
        .collect();
        Ok(AnalysisManifestV2 {
            version: INTERFACE_VERSION,
            workspace_path: self.root.display().to_string(),
            files,
        })
    }

    /// Read the workspace layout and `assay.json` without mutating anything.
    pub fn summary(&self) -> Result<WorkspaceSummaryV1, NativeError> {
        let assay_present = self.root.join(ASSAY_JSON).is_file();
        let (assay, assay_error) = if assay_present {
            read_assay(&self.root)
        } else {
            (None, None)
        };

        let bbox_positions = canonical_positions(&bbox_dir(&self.root), true)?;
        let roi_positions = canonical_positions(&roi_dir(&self.root), false)?;
        let roi_count = count_roi_boxes(&self.root, &bbox_positions);

        let has_annotations = has_entries(&self.root.join("annotations"));
        let has_analysis = !lisca::analysis::analysis_incomplete(&self.root)
            .map_err(NativeError::io)?
            && (has_entries(&analysis_dir(&self.root))
                || has_entries(&results_dir(&self.root))
                || has_entries(&mask_dir(&self.root)));

        let stage = detect_stage(
            assay_present,
            &bbox_positions,
            &roi_positions,
            has_annotations,
            has_analysis,
            has_entries(&align_dir(&self.root)),
        );

        Ok(WorkspaceSummaryV1 {
            version: INTERFACE_VERSION,
            path: self.root.display().to_string(),
            stage,
            assay,
            assay_error,
            bbox_positions,
            roi_positions,
            roi_count,
            has_annotations,
            has_analysis,
        })
    }
}

fn detect_stage(
    assay_present: bool,
    bbox_positions: &[u32],
    roi_positions: &[u32],
    has_annotations: bool,
    has_analysis: bool,
    has_align: bool,
) -> WorkspaceStageV1 {
    if has_analysis {
        WorkspaceStageV1::Analyzed
    } else if has_annotations {
        WorkspaceStageV1::Annotated
    } else if !roi_positions.is_empty() {
        WorkspaceStageV1::Cropped
    } else if !bbox_positions.is_empty() || has_align {
        WorkspaceStageV1::Aligned
    } else if assay_present {
        WorkspaceStageV1::Assay
    } else {
        WorkspaceStageV1::Source
    }
}

/// Read `assay.json`, degrading to its `type` field when the file is partial.
fn read_assay(root: &Path) -> (Option<AssaySummaryV1>, Option<String>) {
    let path = root.join(ASSAY_JSON);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            return (
                None,
                Some(format!("failed to read {}: {error}", path.display())),
            )
        }
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            return (
                None,
                Some(format!("invalid assay.json {}: {error}", path.display())),
            )
        }
    };

    match serde_json::from_value::<AssayJsonFile>(value.clone()) {
        Ok(assay) => (Some(assay_summary(&assay)), None),
        Err(error) => {
            let partial = partial_assay_summary(&value);
            let message = format!("partial assay.json {}: {error}", path.display());
            (partial, Some(message))
        }
    }
}

/// Parse and validate an `assay.json` text, keeping the caller's exact text.
fn validate_assay_text(path: &Path, json: String) -> AssayDocumentV2 {
    let value: serde_json::Value = match serde_json::from_str(&json) {
        Ok(value) => value,
        Err(error) => {
            return AssayDocumentV2 {
                version: INTERFACE_VERSION,
                path: path.display().to_string(),
                valid: false,
                summary: None,
                errors: vec![format!("invalid assay.json {}: {error}", path.display())],
                json,
            }
        }
    };
    let assay: AssayJsonFile = match serde_json::from_value(value.clone()) {
        Ok(assay) => assay,
        Err(error) => {
            return AssayDocumentV2 {
                version: INTERFACE_VERSION,
                path: path.display().to_string(),
                valid: false,
                summary: partial_assay_summary(&value),
                errors: vec![format!("invalid assay.json {}: {error}", path.display())],
                json,
            }
        }
    };
    let errors = validate_assay_invariants(&assay);
    AssayDocumentV2 {
        version: INTERFACE_VERSION,
        path: path.display().to_string(),
        valid: errors.is_empty(),
        summary: Some(assay_summary(&assay)),
        errors,
        json,
    }
}

/// Metadata-stage invariants, ported from the client's canonical validation so
/// the desktop and web paths cannot drift.
fn validate_assay_invariants(assay: &AssayJsonFile) -> Vec<String> {
    let mut errors = Vec::new();
    if assay.name.trim().is_empty() {
        errors.push("Assay name must be non-empty.".to_string());
    }
    match &assay.data {
        AssayData::Folder { path, template } => {
            if path.trim().is_empty() {
                errors.push("Source folder path must be non-empty.".to_string());
            }
            if template.filename.trim().is_empty() {
                errors.push("Folder sources need a filename template.".to_string());
            }
        }
        AssayData::Nd2 { path } | AssayData::Czi { path } => {
            if path.trim().is_empty() {
                errors.push("Source file path must be non-empty.".to_string());
            }
        }
    }
    match assay.interval.value {
        Some(value) if value.is_finite() && value > 0.0 => {}
        Some(_) => errors.push("Timelapse interval must be positive.".to_string()),
        None => errors.push("Timelapse interval is required.".to_string()),
    }
    if assay.samples.is_empty() {
        errors.push("Add at least one sample mapping.".to_string());
    }
    let mut seen = BTreeSet::new();
    for (index, row) in assay.samples.iter().enumerate() {
        let label = format!("Sample row {}", index + 1);
        let name = row.name.trim();
        if name.is_empty() {
            errors.push(format!("{label}: sample name must be non-empty."));
        } else if !seen.insert(name.to_string()) {
            errors.push(format!(
                "{label}: sample name \"{name}\" is used by more than one sample."
            ));
        }
        if !valid_stored_positions(&row.positions) {
            errors.push(format!(
                "{label}: positions must be 0-based indexes or `start:end` ranges."
            ));
        }
    }
    if let Some(analysis) = &assay.analysis {
        if let Some(channels) = &analysis.channels {
            if channels.signal.is_empty() {
                errors.push("Signal channels must not be empty.".to_string());
            }
        }
        let mut overrides = BTreeSet::new();
        for channels in &analysis.sample_channels {
            let sample = channels.sample.trim();
            if sample.is_empty() {
                errors.push("Per-sample channel overrides need a sample name.".to_string());
            } else if !overrides.insert(sample.to_string()) {
                errors.push(format!(
                    "Sample name \"{sample}\" has more than one channel override."
                ));
            }
            if channels.signal.is_empty() {
                errors.push(format!(
                    "Sample \"{sample}\" signal channels must not be empty."
                ));
            }
        }
    }
    errors
}

/// `assay.json` positions grammar: `3` or `0:4,20:24` (0-based, inclusive).
fn valid_stored_positions(positions: &str) -> bool {
    let mut any = false;
    for token in positions
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        any = true;
        if let Some((start, end)) = token.split_once(':') {
            let (Some(start), Some(end)) = (
                start.trim().parse::<u32>().ok(),
                end.trim().parse::<u32>().ok(),
            ) else {
                return false;
            };
            if end < start {
                return false;
            }
        } else if token.parse::<u32>().is_err() {
            return false;
        }
    }
    any
}

fn partial_assay_summary(value: &serde_json::Value) -> Option<AssaySummaryV1> {
    let assay_type = value.get("type")?.as_str()?.to_string();
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    Some(AssaySummaryV1 {
        name,
        assay_type,
        interval_seconds: None,
        samples: Vec::new(),
        default_segmentation_channel: None,
        default_signal_channels: Vec::new(),
        source: None,
    })
}

fn assay_summary(assay: &AssayJsonFile) -> AssaySummaryV1 {
    let analysis = assay.analysis.as_ref();
    let defaults = analysis.and_then(|config| config.channels.as_ref());
    let overrides = channel_overrides(analysis);
    let samples = assay
        .samples
        .iter()
        .map(|row| {
            let name = row.name.trim().to_string();
            let override_channels = overrides
                .iter()
                .find(|channels| channels.sample.trim() == name.as_str());
            AssaySampleV1 {
                name,
                positions: row.positions.clone(),
                segmentation_channel: override_channels
                    .map(|channels| channels.segmentation)
                    .or_else(|| defaults.map(|channels| channels.segmentation)),
                signal_channels: override_channels
                    .map(|channels| channels.signal.0.clone())
                    .or_else(|| defaults.map(|channels| channels.signal.0.clone()))
                    .unwrap_or_default(),
            }
        })
        .collect();

    AssaySummaryV1 {
        name: Some(assay.name.clone()),
        assay_type: assay.type_.to_string(),
        interval_seconds: interval_seconds(&assay.interval),
        samples,
        default_segmentation_channel: defaults.map(|channels| channels.segmentation),
        default_signal_channels: defaults
            .map(|channels| channels.signal.0.clone())
            .unwrap_or_default(),
        source: Some(source_from_data(&assay.data)),
    }
}

fn channel_overrides(analysis: Option<&AssayAnalysisConfig>) -> &[AssaySampleChannels] {
    analysis
        .map(|config| config.sample_channels.as_slice())
        .unwrap_or_default()
}

fn interval_seconds(interval: &AssayInterval) -> Option<f64> {
    let value = interval.value?;
    let scale = match interval.unit {
        lisca::domain::AssayIntervalUnit::Second => 1.0,
        lisca::domain::AssayIntervalUnit::Minute => 60.0,
        lisca::domain::AssayIntervalUnit::Hour => 3600.0,
    };
    Some(value * scale)
}

fn source_from_data(data: &AssayData) -> SourceDescriptorV1 {
    match data {
        AssayData::Folder { path, template } => SourceDescriptorV1::Folder {
            path: path.clone(),
            subfolder_template: template.subfolder.clone(),
            filename_template: template.filename.clone(),
        },
        AssayData::Nd2 { path } => SourceDescriptorV1::Nd2 { path: path.clone() },
        AssayData::Czi { path } => SourceDescriptorV1::Czi { path: path.clone() },
    }
}

/// Canonical `Pos{n}` entries in `dir`; `files` selects `.csv` files over folders.
fn canonical_positions(dir: &Path, files: bool) -> Result<Vec<u32>, NativeError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(NativeError::io(format!(
                "failed to list {}: {error}",
                dir.display()
            )))
        }
    };
    let mut positions = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            NativeError::io(format!(
                "failed to read an entry in {}: {error}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        if files != path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let suffix = if files { ".csv" } else { "" };
        if let Some(pos) = canonical_position(name, suffix) {
            positions.insert(pos);
        }
    }
    Ok(positions.into_iter().collect())
}

fn canonical_position(name: &str, suffix: &str) -> Option<u32> {
    let rest = name.strip_prefix(POS_PREFIX)?.strip_suffix(suffix)?;
    let pos: u32 = rest.parse().ok()?;
    if name != format!("{}{suffix}", pos_name(pos)) {
        return None;
    }
    Some(pos)
}

fn count_roi_boxes(root: &Path, positions: &[u32]) -> u32 {
    positions
        .iter()
        .map(|&pos| {
            let path = bbox_csv_path(root, pos);
            lisca_workspace::parse_bbox_csv(&path)
                .map(|boxes| u32::try_from(boxes.len()).unwrap_or(u32::MAX))
                .unwrap_or_default()
        })
        .sum()
}

/// Whether a directory has at least one entry; missing or unreadable reads as empty.
fn has_entries(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write(root: &Path, rel: &str, contents: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(path, contents).expect("write");
    }

    fn assay_json(name: &str) -> String {
        serde_json::json!({
            "name": name,
            "type": "transfection",
            "positionIndexVersion": 1,
            "interval": { "value": 15, "unit": "minute" },
            "data": {
                "type": "folder",
                "path": "/data/frames",
                "template": {
                    "subfolder": "Pos{p}",
                    "filename": "img_channel{c}_position{p}_time{t}_z{z}.png"
                }
            },
            "samples": [{ "name": "Sample A", "positions": "0:2" }],
            "analysis": {
                "channels": { "segmentation": 0, "signal": [1, 2] },
                "skipSegment": true,
                "minGradient": 0.25
            },
            "workspace": { "path": "/workspace" }
        })
        .to_string()
    }

    #[test]
    fn missing_workspace_is_not_found() {
        let temp = tempfile::tempdir().expect("temp");
        let error = Workspace::open(temp.path().join("missing")).expect_err("missing");
        assert_eq!(error.code(), crate::error::NativeErrorCode::NotFound);
    }

    #[test]
    fn summarises_an_empty_folder_as_the_source_stage() {
        let temp = tempfile::tempdir().expect("temp");
        let summary = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(summary.stage, WorkspaceStageV1::Source);
        assert!(summary.assay.is_none());
        assert!(summary.bbox_positions.is_empty());
        assert_eq!(summary.version, INTERFACE_VERSION);
    }

    #[test]
    fn reads_a_full_assay_json() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "assay.json", &assay_json("Kinetics"));
        let summary = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(summary.stage, WorkspaceStageV1::Assay);
        assert!(summary.assay_error.is_none());
        let assay = summary.assay.expect("assay");
        assert_eq!(assay.name.as_deref(), Some("Kinetics"));
        assert_eq!(assay.assay_type, "transfection");
        assert_eq!(assay.interval_seconds, Some(900.0));
        assert_eq!(assay.samples.len(), 1);
        assert_eq!(assay.samples[0].segmentation_channel, Some(0));
        assert_eq!(assay.samples[0].signal_channels, vec![1, 2]);
        assert!(matches!(
            assay.source,
            Some(SourceDescriptorV1::Folder { .. })
        ));
    }

    #[test]
    fn reads_a_validated_assay_document_with_the_caller_text() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "assay.json", &assay_json("Kinetics"));
        let document = Workspace::open(temp.path())
            .expect("open")
            .read_assay_document()
            .expect("read");
        assert!(document.valid, "{:?}", document.errors);
        assert_eq!(
            document.summary.expect("summary").name.as_deref(),
            Some("Kinetics")
        );
        assert_eq!(document.json, assay_json("Kinetics"));
    }

    #[test]
    fn save_assay_rejects_empty_names_and_bad_positions() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = Workspace::create(temp.path()).expect("create");
        let mut value: serde_json::Value =
            serde_json::from_str(&assay_json("Kinetics")).expect("json");
        value["name"] = serde_json::json!("   ");
        value["samples"][0]["positions"] = serde_json::json!("3-9");
        let error = workspace
            .save_assay_document(&value.to_string())
            .expect_err("invalid assay");
        assert_eq!(error.code(), crate::error::NativeErrorCode::InvalidInput);
        assert!(
            error.message().contains("Assay name"),
            "{}",
            error.message()
        );
        assert!(error.message().contains("positions"), "{}", error.message());
        assert!(!temp.path().join("assay.json").exists());
    }

    #[test]
    fn save_assay_preserves_every_variant_field_and_writes_atomically() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = Workspace::create(temp.path()).expect("create");
        let text = assay_json("Kinetics");
        let result = workspace.save_assay_document(&text).expect("save");
        assert_eq!(result.summary.name.as_deref(), Some("Kinetics"));
        let saved = fs::read_to_string(temp.path().join("assay.json")).expect("read");
        assert_eq!(saved, text);
        // The caller's fields survive: assay-specific analysis options and the
        // position index version are still present.
        assert!(saved.contains("positionIndexVersion"));
        assert!(saved.contains("skipSegment"));
        assert!(saved.contains("minGradient"));
        // No sibling temp file is left behind.
        let leftovers: Vec<_> = fs::read_dir(temp.path())
            .expect("dir")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn save_assay_creates_a_new_workspace_folder() {
        let temp = tempfile::tempdir().expect("temp");
        let target = temp.path().join("nested/workspace");
        let workspace = Workspace::create(&target).expect("create");
        workspace
            .save_assay_document(&assay_json("Kinetics"))
            .expect("save");
        assert!(target.join("assay.json").is_file());
    }

    #[test]
    fn source_position_scope_resolves_legacy_tags_and_versioned_indices() {
        let temp = tempfile::tempdir().expect("workspace");
        let workspace = Workspace::open(temp.path()).expect("open");
        let source = SourceDescriptorV1::Folder {
            path: "/data/frames".to_string(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
        };
        let summary = SourceSummaryV1 {
            version: INTERFACE_VERSION,
            source: source.clone(),
            position_labels: vec!["067".to_string(), "078".to_string(), "090".to_string()],
            positions: vec![67, 78, 90],
            channel_labels: Vec::new(),
            channels: vec![0, 1],
            time_labels: Vec::new(),
            times: vec![0, 6, 12],
            z_slice_labels: Vec::new(),
            z_slices: vec![0],
        };
        let mut assay: serde_json::Value = serde_json::from_str(&assay_json("Kinetics")).unwrap();
        for (version, expression, expected, valid) in [
            (None, "78", vec![78], true),
            (Some(1), "0, 2", vec![67, 90], true),
            (Some(1), "", vec![67, 78, 90], true),
            (Some(1), "3", vec![67, 78, 90], false),
            (Some(1), "invalid", vec![67, 78, 90], false),
            (Some(1), "0:4294967295", vec![67, 78, 90], false),
        ] {
            if let Some(version) = version {
                assay["positionIndexVersion"] = version.into();
            } else {
                assay
                    .as_object_mut()
                    .unwrap()
                    .remove("positionIndexVersion");
            }
            assay["samples"][0]["positions"] = expression.into();
            let json = assay.to_string();
            write(temp.path(), "assay.json", &json);
            let mut scoped = summary.clone();
            assert_eq!(
                workspace
                    .scope_source_positions(&source, &mut scoped)
                    .is_ok(),
                valid
            );
            assert_eq!(scoped.positions, expected);
            assert_eq!(
                scoped.position_labels,
                expected
                    .iter()
                    .map(|pos| format!("{pos:03}"))
                    .collect::<Vec<_>>()
            );
            assert_eq!(scoped.times, summary.times);
            assert_eq!(
                fs::read_to_string(temp.path().join("assay.json")).unwrap(),
                json
            );
        }

        assay["samples"] = serde_json::json!([
            { "name": "Bad range", "positions": "0:4294967295" },
            { "name": "Middle", "positions": "1" },
        ]);
        write(temp.path(), "assay.json", &assay.to_string());
        let mut scoped = summary.clone();
        let warning = workspace
            .scope_source_preview(&source, &mut scoped)
            .unwrap();
        assert!(warning.unwrap().contains("Bad range"));
        assert_eq!(scoped.positions, [78]);
        assert_eq!(scoped.position_labels, ["078"]);
        let mut strict = summary.clone();
        assert!(workspace
            .scope_source_positions(&source, &mut strict)
            .is_err());
        assert_eq!(strict.positions, summary.positions);
        assert_eq!(strict.position_labels, summary.position_labels);
    }

    #[test]
    fn analysis_manifest_reuses_the_shared_scanner_without_csv_contents() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "traces/Pos1/ch1.csv", "roi,t\n1,0\n");
        write(temp.path(), "analysis/Pos1/auc.csv", "roi,auc\n1,1.0\n");
        write(temp.path(), "results/sample/traces.png", "png");
        write(temp.path(), "results/auc.png", "png");
        let manifest = Workspace::open(temp.path())
            .expect("open")
            .analysis_manifest()
            .expect("manifest");
        let names: Vec<_> = manifest
            .files
            .iter()
            .map(|file| file.file_name.as_str())
            .collect();
        assert!(names.contains(&"Pos1/ch1.csv"));
        assert!(names.contains(&"Pos1/auc.csv"));
        assert!(names.contains(&"traces.png"));
        assert!(names.contains(&"auc.png"));
        assert_eq!(manifest.workspace_path, temp.path().display().to_string());

        write(
            temp.path(),
            lisca::analysis::ANALYSIS_INCOMPLETE,
            "interrupted",
        );
        let workspace = Workspace::open(temp.path()).unwrap();
        assert!(workspace.analysis_manifest().unwrap().files.is_empty());
        assert!(!workspace.summary().unwrap().has_analysis);
    }

    #[test]
    fn a_partial_assay_json_still_reports_its_type() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "assay.json", r#"{"type":"transfection"}"#);
        let summary = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(summary.stage, WorkspaceStageV1::Assay);
        assert_eq!(summary.assay.expect("type").assay_type, "transfection");
        assert!(summary.assay_error.is_some());
    }

    #[test]
    fn an_unparseable_assay_json_keeps_the_summary_readable() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "assay.json", "{ not json");
        let summary = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert!(summary.assay.is_none());
        assert!(summary.assay_error.is_some());
    }

    #[test]
    fn stage_advances_with_workspace_artifacts() {
        let temp = tempfile::tempdir().expect("temp");
        write(temp.path(), "assay.json", &assay_json("Kinetics"));
        write(
            temp.path(),
            "bbox/Pos0.csv",
            "roi,x,y,w,h\n0,1,2,3,4\n1,5,6,7,8\n",
        );
        write(temp.path(), "bbox/Pos04.csv", "roi,x,y,w,h\n0,1,2,3,4\n");
        let aligned = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(aligned.stage, WorkspaceStageV1::Aligned);
        assert_eq!(aligned.bbox_positions, vec![0]);
        assert_eq!(aligned.roi_count, 2);

        fs::create_dir_all(temp.path().join("roi/Pos0")).expect("roi");
        let cropped = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(cropped.stage, WorkspaceStageV1::Cropped);
        assert_eq!(cropped.roi_positions, vec![0]);

        write(temp.path(), "annotations/labels.json", "{}");
        let annotated = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(annotated.stage, WorkspaceStageV1::Annotated);
        assert!(annotated.has_annotations);

        write(temp.path(), "analysis/run.json", "{}");
        let analyzed = Workspace::open(temp.path())
            .expect("open")
            .summary()
            .expect("summary");
        assert_eq!(analyzed.stage, WorkspaceStageV1::Analyzed);
        assert!(analyzed.has_analysis);
    }

    #[test]
    fn canonical_bbox_names_are_accepted_only() {
        assert_eq!(canonical_position("Pos0.csv", ".csv"), Some(0));
        assert_eq!(canonical_position("Pos12.csv", ".csv"), Some(12));
        assert_eq!(canonical_position("Pos04.csv", ".csv"), None);
        assert_eq!(canonical_position("Pos0.txt", ".csv"), None);
        assert_eq!(canonical_position("Pos0", ""), Some(0));
        assert_eq!(canonical_position("Pos0.csv", ""), None);
    }
}
