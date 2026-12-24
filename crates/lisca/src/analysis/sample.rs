//! In-memory Sample mapping used by analysis stages.
//!
//! Built from LiSCA `assay.json` (`samples[]` + `analysis.channels` /
//! `analysis.sampleChannels`). A Sample is identified by its name, which is
//! non-empty and unique within the assay. The mapping keeps assay order.
//! Mirrors `lisca_transfection::sample` (separate type; converted at the seam).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::domain::{AssayAnalysisConfig, AssayData, AssayJsonFile, AssaySamples, ImageSource};

use super::position_index::{
    resolve_stored_file_ids, PositionCatalog, SourceKind, POSITION_INDEX_VERSION,
};

/// Analysis settings for one Sample: its Positions and channel roles.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SampleAnalysis {
    /// Sample name (trimmed, non-empty, unique within the assay).
    pub name: String,
    pub positions: Vec<u32>,
    /// Signal channel indices (one trace CSV per channel).
    pub signal: Vec<u32>,
    /// Segmentation channel (Otsu / mask generation).
    pub segmentation: u32,
}

/// Samples in assay order. Stages address a Sample by its index here.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct SampleMapping(pub Vec<SampleAnalysis>);

impl SampleMapping {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn push(&mut self, sample: SampleAnalysis) {
        self.0.push(sample);
    }

    pub fn iter(&self) -> std::slice::Iter<'_, SampleAnalysis> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Sample at `index` (assay order).
    pub fn get(&self, index: usize) -> Option<&SampleAnalysis> {
        self.0.get(index)
    }

    /// Sample with this name.
    pub fn by_name(&self, name: &str) -> Option<&SampleAnalysis> {
        self.0.iter().find(|sample| sample.name == name)
    }

    /// Distinct Positions across all Samples, in assay order.
    pub fn positions(&self) -> Vec<u32> {
        let mut seen = HashSet::new();
        self.0
            .iter()
            .flat_map(|sample| sample.positions.iter().copied())
            .filter(|position| seen.insert(*position))
            .collect()
    }

    /// The Samples that include `position`, each narrowed to that Position.
    pub fn for_position(&self, position: u32) -> SampleMapping {
        SampleMapping(
            self.0
                .iter()
                .filter(|sample| sample.positions.contains(&position))
                .map(|sample| SampleAnalysis {
                    positions: vec![position],
                    ..sample.clone()
                })
                .collect(),
        )
    }
}

impl<'a> IntoIterator for &'a SampleMapping {
    type Item = &'a SampleAnalysis;
    type IntoIter = std::slice::Iter<'a, SampleAnalysis>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl FromIterator<SampleAnalysis> for SampleMapping {
    fn from_iter<T: IntoIterator<Item = SampleAnalysis>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

pub fn build_sample_mapping(assay: &AssayJsonFile) -> Result<SampleMapping, String> {
    match catalog_from_assay(assay) {
        Ok(catalog) => {
            build_sample_mapping_from_parts_resolved(
                &assay.samples,
                assay.analysis.as_ref(),
                assay.position_index_version,
                Some(&catalog),
            )
        }
        Err(error) if assay.position_index_version == Some(POSITION_INDEX_VERSION) => Err(format!(
            "assay.json positionIndexVersion {POSITION_INDEX_VERSION} stores 0-based source indices. \
             Open the original image source to resolve them; refusing to guess neighbouring positions ({error})."
        )),
        Err(_) => build_sample_mapping_from_parts(&assay.samples, assay.analysis.as_ref()),
    }
}

fn catalog_from_assay(assay: &AssayJsonFile) -> Result<PositionCatalog, String> {
    let source = source_from_assay_data(&assay.data)?;
    let scan = crate::image_source::scan_source(source)?;
    Ok(PositionCatalog::from_scan(
        SourceKind::from_assay_data(&assay.data),
        &scan,
    ))
}

fn source_from_assay_data(data: &AssayData) -> Result<ImageSource, String> {
    match data {
        AssayData::Folder { path, template } => {
            if path.trim().is_empty() {
                return Err("assay.json data.path is empty".into());
            }
            Ok(ImageSource::Folder {
                path: path.clone(),
                subfolder_template: template.subfolder.clone(),
                filename_template: template.filename.clone(),
            })
        }
        AssayData::Nd2 { path } => {
            if path.trim().is_empty() {
                return Err("assay.json data.path is empty".into());
            }
            Ok(ImageSource::Nd2 { path: path.clone() })
        }
        AssayData::Czi { path } => {
            if path.trim().is_empty() {
                return Err("assay.json data.path is empty".into());
            }
            Ok(ImageSource::Czi { path: path.clone() })
        }
    }
}

pub fn build_sample_mapping_from_parts(
    samples: &AssaySamples,
    analysis: Option<&AssayAnalysisConfig>,
) -> Result<SampleMapping, String> {
    build_sample_mapping_from_parts_resolved(samples, analysis, None, None)
}

fn build_sample_mapping_from_parts_resolved(
    samples: &AssaySamples,
    analysis: Option<&AssayAnalysisConfig>,
    position_index_version: Option<u32>,
    catalog: Option<&PositionCatalog>,
) -> Result<SampleMapping, String> {
    let mut names = HashSet::new();
    for (index, row) in samples.iter().enumerate() {
        let name = row.name.trim();
        if name.is_empty() {
            return Err(format!("samples[{index}]: sample name must be non-empty"));
        }
        if !names.insert(name.to_string()) {
            return Err(format!("duplicate sample name {name:?} in samples[]"));
        }
    }

    let defaults = analysis.and_then(|config| config.channels.as_ref());
    let mut overrides = HashMap::new();
    if let Some(config) = analysis {
        for row in &config.sample_channels {
            let name = row.sample.trim().to_string();
            if !names.contains(&name) {
                return Err(format!("analysis.sampleChannels: unknown sample {name:?}"));
            }
            if overrides
                .insert(name.clone(), (row.segmentation, row.signal.0.clone()))
                .is_some()
            {
                return Err(format!(
                    "analysis.sampleChannels: duplicate sample {name:?}"
                ));
            }
        }
    }

    let mut mapping = SampleMapping::new();
    for row in samples.iter() {
        let name = row.name.trim().to_string();
        let (segmentation, signal) = if let Some((segmentation, signal)) = overrides.get(&name) {
            (*segmentation, signal.clone())
        } else if let Some(channels) = defaults {
            (channels.segmentation, channels.signal.0.clone())
        } else {
            return Err(format!(
                "missing analysis.channels (and no sampleChannels override) for sample {name:?}"
            ));
        };
        if signal.is_empty() {
            return Err(format!(
                "sample {name:?}: signal channel list must be non-empty"
            ));
        }
        let positions = if let Some(catalog) = catalog {
            resolve_stored_file_ids(&row.positions, position_index_version, catalog)?
        } else {
            parse_positions(&row.positions)?
        };
        if positions.is_empty() {
            return Err(format!("sample {name:?}: no valid positions in sample row"));
        }
        mapping.push(SampleAnalysis {
            name,
            positions,
            signal,
            segmentation,
        });
    }

    if mapping.is_empty() {
        return Err("assay.json defines no samples".to_string());
    }
    checked_sample_folders(&mapping)?;
    Ok(mapping)
}

/// Resolve `--assay` path or default `<workspace>/assay.json`.
pub fn resolve_assay_path(workspace: &Path, assay: Option<&Path>) -> PathBuf {
    assay
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace.join("assay.json"))
}

/// Load sample mapping from LiSCA-format `assay.json`.
pub fn load_mapping_for_workspace(
    workspace: &Path,
    assay: Option<&Path>,
) -> Result<SampleMapping, String> {
    let path = resolve_assay_path(workspace, assay);
    let contents = fs::read_to_string(&path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let assay_json: AssayJsonFile = serde_json::from_str(&contents)
        .map_err(|error| format!("invalid assay.json {}: {error}", path.display()))?;
    build_sample_mapping(&assay_json)
}

/// Folder name under `results/` for a Sample. Matches the transfection pack
/// sanitizer: forbidden path characters and whitespace become `_`.
pub fn filesystem_safe_sample_name(name: &str) -> String {
    let mut text = String::new();
    let mut last_underscore = false;
    for ch in name.trim().chars() {
        let replacement = match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => Some('_'),
            c if c.is_control() => Some('_'),
            c if c.is_whitespace() => Some('_'),
            _ => None,
        };
        if let Some(repl) = replacement {
            if !last_underscore && !text.is_empty() {
                text.push(repl);
                last_underscore = true;
            }
        } else {
            text.push(ch);
            last_underscore = false;
        }
    }
    let trimmed = text.trim_matches(|c: char| c == '_' || c == '.' || c == ' ');
    let trimmed = trimmed.trim_start_matches('.');
    if trimmed.is_empty() {
        "sample".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `results/<dirname>/` per Sample index. Names that sanitize to the same
/// dirname are prefixed with their 0-based assay index.
pub fn sample_pack_dirnames(mapping: &SampleMapping) -> BTreeMap<usize, String> {
    let sanitized: BTreeMap<usize, String> = mapping
        .iter()
        .enumerate()
        .map(|(index, sample)| (index, filesystem_safe_sample_name(&sample.name)))
        .collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for name in sanitized.values() {
        *counts.entry(name.clone()).or_default() += 1;
    }
    sanitized
        .into_iter()
        .map(|(index, name)| {
            let dirname = if counts.get(&name).copied().unwrap_or(0) > 1 {
                format!("{index}_{name}")
            } else {
                name
            };
            (index, dirname)
        })
        .collect()
}

/// The pinned assay writers disambiguate one level of collisions. A literal
/// name like "0_A_B" can still clash with the generated prefix for "A B".
pub(crate) fn checked_sample_folders(
    mapping: &SampleMapping,
) -> Result<BTreeMap<usize, String>, String> {
    let folders = sample_pack_dirnames(mapping);
    let mut seen = HashSet::new();
    for folder in folders.values() {
        let key = if cfg!(any(windows, target_os = "macos")) {
            folder.to_lowercase()
        } else {
            folder.clone()
        };
        if !seen.insert(key) {
            return Err(format!("Multiple samples would write to results/{folder}. Rename a sample before analyzing."));
        }
    }
    Ok(folders)
}

pub fn parse_interval_minutes(amount: Option<f64>, unit: Option<&str>) -> Option<f64> {
    let amount = amount?;
    if amount <= 0.0 {
        return None;
    }
    let factor = match unit {
        Some("second") => 1.0 / 60.0,
        Some("minute") | None => 1.0,
        Some("hour") => 60.0,
        Some(_) => return None,
    };
    Some(amount * factor)
}

fn parse_positions(raw: &str) -> Result<Vec<u32>, String> {
    let mut collected = Vec::new();
    let mut seen = HashSet::new();

    for token in raw.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }

        let range_parts = token.split(':').collect::<Vec<_>>();
        if range_parts.is_empty() {
            continue;
        }
        if range_parts.len() == 1 {
            let position = parse_position(range_parts[0])?;
            if seen.insert(position) {
                collected.push(position);
            }
            continue;
        }

        if !(2..=3).contains(&range_parts.len()) {
            return Err(format!("invalid position range: {token}"));
        }
        let start = parse_position(range_parts[0])?;
        let stop = parse_position(range_parts[1])?;
        let step = if range_parts.len() == 3 {
            parse_position(range_parts[2])?
        } else {
            1
        };
        if step == 0 {
            return Err(format!("step cannot be 0: {token}"));
        }
        if stop < start {
            return Err(format!("invalid empty position range: {token}"));
        }

        let mut current = start;
        while current <= stop {
            if seen.insert(current) {
                collected.push(current);
            }
            current = current
                .checked_add(step)
                .ok_or_else(|| "position range overflow".to_string())?;
        }
    }

    if collected.is_empty() {
        return Err("no valid positions in sample row".to_string());
    }

    Ok(collected)
}

fn parse_position(raw: &str) -> Result<u32, String> {
    raw.trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid position token: {raw}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse `{ samples, analysis }` into a full protocol `AssayJsonFile`.
    fn mapping_from(json: &str) -> Result<SampleMapping, String> {
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
        let object = value.as_object_mut().unwrap();
        for (key, default) in [
            ("type", serde_json::json!("transfection")),
            ("name", serde_json::json!("x")),
            ("data", serde_json::json!({ "type": "nd2", "path": "" })),
            ("workspace", serde_json::json!({ "path": "" })),
            (
                "interval",
                serde_json::json!({ "value": 10, "unit": "minute" }),
            ),
            ("samples", serde_json::json!([])),
        ] {
            object.entry(key).or_insert(default);
        }
        let json = value.to_string();
        let json = json.as_str();
        let assay: AssayJsonFile = serde_json::from_str(json).unwrap();
        build_sample_mapping(&assay)
    }

    #[test]
    fn sample_mapping_serializes_snake_case() {
        let mapping = SampleMapping(vec![SampleAnalysis {
            name: "condA".to_string(),
            positions: vec![1, 2, 3],
            signal: vec![2],
            segmentation: 0,
        }]);
        let json = serde_json::to_string(&mapping).expect("serialize");
        assert!(json.contains("\"signal\""));
        assert!(json.contains("\"segmentation\""));
        assert!(json.contains("\"name\""));
        assert!(!json.contains("signalChannel"));
    }

    #[test]
    fn expands_inclusive_position_ranges() {
        assert_eq!(parse_positions("1:4").unwrap(), vec![1, 2, 3, 4]);
        assert_eq!(parse_positions("3").unwrap(), vec![3]);
    }

    #[test]
    fn mapping_keeps_assay_order_and_applies_overrides_by_name() {
        let mapping = mapping_from(
            r#"{
                "samples": [
                    { "name": " zeta ", "positions": "1" },
                    { "name": "alpha", "positions": "2:3" }
                ],
                "analysis": {
                    "channels": { "segmentation": 0, "signal": [1] },
                    "sampleChannels": [{ "sample": "alpha", "segmentation": 2, "signal": [3, 4] }]
                }
            }"#,
        )
        .unwrap();
        let names: Vec<_> = mapping.iter().map(|sample| sample.name.as_str()).collect();
        assert_eq!(names, vec!["zeta", "alpha"]);
        assert_eq!(mapping.get(0).unwrap().segmentation, 0);
        let alpha = mapping.by_name("alpha").unwrap();
        assert_eq!(alpha.segmentation, 2);
        assert_eq!(alpha.signal, vec![3, 4]);
        assert_eq!(alpha.positions, vec![2, 3]);
        assert_eq!(mapping.positions(), vec![1, 2, 3]);
        assert_eq!(mapping.for_position(3).get(0).unwrap().positions, vec![3]);
        assert!(mapping.for_position(9).is_empty());
    }

    #[test]
    fn blank_sample_names_are_rejected() {
        let err = mapping_from(
            r#"{
                "samples": [{ "name": "  ", "positions": "1" }],
                "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
            }"#,
        )
        .unwrap_err();
        assert_eq!(err, "samples[0]: sample name must be non-empty");
    }

    #[test]
    fn duplicate_sample_names_are_rejected() {
        let err = mapping_from(
            r#"{
                "samples": [
                    { "name": "WT", "positions": "1" },
                    { "name": " WT", "positions": "2" }
                ],
                "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
            }"#,
        )
        .unwrap_err();
        assert!(err.contains("duplicate sample name \"WT\""), "{err}");
    }

    #[test]
    fn unknown_sample_channel_override_is_rejected() {
        let err = mapping_from(
            r#"{
                "samples": [{ "name": "WT", "positions": "1" }],
                "analysis": {
                    "channels": { "segmentation": 0, "signal": [1] },
                    "sampleChannels": [{ "sample": "KO", "segmentation": 0, "signal": [1] }]
                }
            }"#,
        )
        .unwrap_err();
        assert!(err.contains("unknown sample \"KO\""), "{err}");
    }

    #[test]
    fn sample_pack_dirnames_match_the_transfection_sanitizer() {
        let mapping = SampleMapping(vec![
            SampleAnalysis {
                name: "Control (fixture)".into(),
                positions: vec![1],
                signal: vec![1],
                segmentation: 0,
            },
            SampleAnalysis {
                name: "CAR-T 1:4 (fixture)".into(),
                positions: vec![2],
                signal: vec![1],
                segmentation: 0,
            },
            SampleAnalysis {
                name: "A:B".into(),
                positions: vec![3],
                signal: vec![1],
                segmentation: 0,
            },
            SampleAnalysis {
                name: "A_B".into(),
                positions: vec![4],
                signal: vec![1],
                segmentation: 0,
            },
        ]);
        let names = sample_pack_dirnames(&mapping);
        assert_eq!(names.get(&0).map(String::as_str), Some("Control_(fixture)"));
        assert_eq!(
            names.get(&1).map(String::as_str),
            Some("CAR-T_1_4_(fixture)")
        );
        assert_eq!(names.get(&2).map(String::as_str), Some("2_A_B"));
        assert_eq!(names.get(&3).map(String::as_str), Some("3_A_B"));
    }

    #[test]
    fn errors_when_samples_array_is_empty() {
        let err = mapping_from(
            r#"{
                "type": "transfection",
                "name": "x",
                "data": { "type": "nd2", "path": "" },
                "workspace": { "path": "" },
                "interval": { "value": 10, "unit": "minute" },
                "samples": [],
                "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
            }"#,
        )
        .unwrap_err();
        assert_eq!(err, "assay.json defines no samples");
    }

    #[test]
    fn versioned_positions_without_a_source_are_refused() {
        let err = mapping_from(
            r#"{
                "positionIndexVersion": 1,
                "samples": [{ "name": "WT", "positions": "0" }],
                "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
            }"#,
        )
        .unwrap_err();
        assert!(
            err.contains("positionIndexVersion 1")
                && err.contains("refusing to guess neighbouring positions"),
            "{err}"
        );
    }

    #[test]
    fn legacy_positions_without_a_source_keep_file_ids() {
        let mapping = mapping_from(
            r#"{
                "samples": [{ "name": "WT", "positions": "138" }],
                "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
            }"#,
        )
        .unwrap();
        assert_eq!(mapping.get(0).unwrap().positions, vec![138]);
    }
}
