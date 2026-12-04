//! Opening a LiSCA workspace and summarizing what its folders already contain.
//!
//! This is the read-only "Workspace" handle of the native module. It never runs
//! migrations or writes files: a summary is safe to call on any folder.

use std::{collections::BTreeSet, fs, path::Path};

use lisca::protocol::{
    AssayAnalysisConfig, AssayData, AssayInterval, AssayJsonFile, AssaySampleChannels,
};
use lisca_workspace::{
    align_dir, analysis_dir, bbox_csv_path, bbox_dir, mask_dir, pos_name, results_dir, roi_dir,
    ASSAY_JSON, POS_PREFIX,
};

use crate::dto::{
    AssaySampleV1, AssaySummaryV1, SourceDescriptorV1, WorkspaceStageV1, WorkspaceSummaryV1,
    INTERFACE_VERSION,
};
use crate::error::NativeError;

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

    pub fn root(&self) -> &Path {
        &self.root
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
        let has_analysis = has_entries(&analysis_dir(&self.root))
            || has_entries(&results_dir(&self.root))
            || has_entries(&mask_dir(&self.root));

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
        lisca::protocol::AssayIntervalUnit::Second => 1.0,
        lisca::protocol::AssayIntervalUnit::Minute => 60.0,
        lisca::protocol::AssayIntervalUnit::Hour => 3600.0,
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
            "interval": { "value": 15, "unit": "minute" },
            "data": {
                "type": "folder",
                "path": "/data/frames",
                "template": {
                    "subfolder": "Pos{p}",
                    "filename": "img_channel{c}_position{p}_time{t}_z{z}.png"
                }
            },
            "samples": [{ "name": "Sample A", "positions": "0-2" }],
            "analysis": {
                "channels": { "segmentation": 0, "signal": [1, 2] }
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
