//! Thin caller into [`lisca_transfection`].

use std::path::{Path, PathBuf};

use crate::analysis::sample::{parse_interval_minutes, SampleMapping};
use crate::domain::AssayJsonFile;

pub const DEFAULT_PLOT_COLUMNS: usize = 3;
pub const DEFAULT_INTERVAL_MINUTES: f64 = lisca_transfection::DEFAULT_INTERVAL_MINUTES;

fn to_sidecar_mapping(mapping: &SampleMapping) -> lisca_transfection::SampleMapping {
    mapping
        .iter()
        .map(|sample| lisca_transfection::SampleAnalysis {
            name: sample.name.clone(),
            positions: sample.positions.clone(),
            signal: sample.signal.clone(),
            segmentation: sample.segmentation,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SegmentBackend {
    #[default]
    Otsu,
}

impl SegmentBackend {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "otsu" | "classical" | "default" | "logstd" => Ok(Self::Otsu),
            other => Err(format!(
                "unknown segment backend {other:?} (expected otsu|logstd)"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SegmentOptions {
    pub variation_radius: u32,
    pub gaussian_sigma: f64,
    pub force: bool,
    pub jobs: usize,
    pub backend: SegmentBackend,
}

impl Default for SegmentOptions {
    fn default() -> Self {
        Self {
            variation_radius: 2,
            gaussian_sigma: 1.0,
            force: false,
            jobs: default_jobs(),
            backend: SegmentBackend::Otsu,
        }
    }
}

pub fn default_jobs() -> usize {
    lisca_transfection::default_jobs()
}

pub fn default_traces_jobs() -> usize {
    lisca_transfection::default_traces_jobs()
}

pub fn default_fit_jobs() -> usize {
    lisca_transfection::default_fit_jobs()
}

pub fn skip_segment(assay_json: &AssayJsonFile) -> bool {
    assay_json
        .analysis
        .as_ref()
        .and_then(|analysis| analysis.skip_segment)
        .unwrap_or(false)
}

pub fn interval_minutes(assay_json: &AssayJsonFile) -> Result<f64, String> {
    if let Some(interval) = parse_interval_minutes(
        assay_json.interval.value,
        Some(assay_json.interval.unit.as_str()),
    ) {
        return Ok(interval);
    }
    match assay_json.type_ {
        crate::domain::AssayType::Transfection => Ok(DEFAULT_INTERVAL_MINUTES),
        other => Err(format!(
            "missing interval.value/unit for assay {other:?} (no default interval)"
        )),
    }
}

// The pinned transfection sidecar uses a uniform filter of width 2r + 1
// and a Gaussian truncated at 4 sigma. ndarray-ndimage panics if either
// half-width exceeds an image axis. Its compact index also accepts bboxes
// without x/y, so read only the fields the filters and mask lookup use.
fn validate_segment_filters(
    workspace: &Path,
    positions: Vec<u32>,
    options: &SegmentOptions,
) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct Index {
        position: u32,
        rois: Vec<Roi>,
    }
    #[derive(serde::Deserialize)]
    struct Roi {
        roi: u32,
        #[serde(rename = "fileName")]
        file_name: String,
        bbox: Dimensions,
    }
    #[derive(serde::Deserialize)]
    struct Dimensions {
        w: u32,
        h: u32,
    }

    if !options.gaussian_sigma.is_finite() || options.gaussian_sigma < 0.0 {
        return Err("Segmentation Gaussian sigma must be finite and nonnegative.".into());
    }
    if options.variation_radius > u32::MAX / 2 {
        return Err("Segmentation variation radius is too large for the filter width.".into());
    }
    let gaussian_radius = (4.0 * options.gaussian_sigma + 0.5).floor() as u64;
    let minimum = gaussian_radius.max(u64::from(options.variation_radius));
    for pos in positions {
        let path = lisca_workspace::roi_index_path(workspace, pos);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            // The sidecar skips positions with no crop and reports missing indexes.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
        };
        let index: Index = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid {}: {error}", path.display()))?;
        for roi in index.rois {
            let Dimensions { w, h } = roi.bbox;
            if u64::from(w.min(h)) >= minimum {
                continue;
            }
            if !options.force
                && lisca_workspace::mask_pos_dir(workspace, index.position)
                    .join(roi.file_name)
                    .exists()
            {
                continue;
            }
            return Err(format!(
                "Cannot segment Pos{pos}/Roi{} ({w} × {h} pixels). The selected filters require at least {minimum} pixels in both dimensions. Enlarge the ROI in Align and crop again in a new workspace.",
                roi.roi
            ));
        }
    }
    Ok(())
}

pub fn run_segment(
    workspace: &Path,
    mapping: &SampleMapping,
    options: &SegmentOptions,
) -> Result<(), String> {
    let SegmentBackend::Otsu = options.backend;
    validate_segment_filters(workspace, mapping.positions(), options)?;
    let sidecar_options = lisca_transfection::SegmentOptions {
        variation_radius: options.variation_radius,
        gaussian_sigma: options.gaussian_sigma,
        force: options.force,
        jobs: options.jobs,
        backend: lisca_transfection::SegmentBackend::Otsu,
        model_dir: None,
        image_size: 128,
        threshold: 0.5,
        batch_size: 32,
    };
    lisca_transfection::run_segment(workspace, &to_sidecar_mapping(mapping), &sidecar_options)
}

pub fn run_traces(workspace: &Path, mapping: &SampleMapping, jobs: usize) -> Result<(), String> {
    run_traces_with_mode(workspace, mapping, jobs, false)
}

pub fn run_traces_with_mode(
    workspace: &Path,
    mapping: &SampleMapping,
    jobs: usize,
    full_frame: bool,
) -> Result<(), String> {
    lisca_transfection::run_traces_with_mode(
        workspace,
        &to_sidecar_mapping(mapping),
        jobs,
        full_frame,
    )
}

pub fn run_position_traces(
    workspace: &Path,
    mapping: &SampleMapping,
    position: u32,
    full_frame: bool,
) -> Result<(), String> {
    lisca_transfection::run_position_traces(
        workspace,
        &to_sidecar_mapping(mapping),
        position,
        full_frame,
    )
}

pub fn run_auc(workspace: &Path, interval: f64) -> Result<Vec<PathBuf>, String> {
    lisca_transfection::run_auc(workspace, interval)
}

pub fn run_fit(workspace: &Path, interval: f64, jobs: usize) -> Result<Vec<PathBuf>, String> {
    lisca_transfection::run_fit(workspace, interval, jobs)
}

pub fn run_plot_traces(
    workspace: &Path,
    mapping: &SampleMapping,
    interval: f64,
    columns: Option<usize>,
) -> Result<(), String> {
    lisca_transfection::run_plot_traces(workspace, &to_sidecar_mapping(mapping), interval, columns)
}

pub fn run_plot_auc(workspace: &Path, mapping: &SampleMapping) -> Result<(), String> {
    lisca_transfection::run_plot_auc(workspace, &to_sidecar_mapping(mapping))
}

pub fn run_plot_fit(
    workspace: &Path,
    mapping: &SampleMapping,
    interval: f64,
    columns: Option<usize>,
) -> Result<(), String> {
    lisca_transfection::run_plot_fit(workspace, &to_sidecar_mapping(mapping), interval, columns)
}

pub fn publish_sample_traces_xlsx(
    workspace: &Path,
    mapping: &SampleMapping,
) -> Result<Vec<PathBuf>, String> {
    lisca_transfection::publish_sample_traces_xlsx(workspace, &to_sidecar_mapping(mapping))
}

pub fn publish_sample_tables_xlsx(
    workspace: &Path,
    mapping: &SampleMapping,
    kind: &str,
) -> Result<Vec<PathBuf>, String> {
    lisca_transfection::publish_sample_tables_xlsx(workspace, &to_sidecar_mapping(mapping), kind)
}

pub fn run_sync(workspace: &Path, assay_json: &AssayJsonFile) -> Result<(), String> {
    run_sync_with_mode(workspace, assay_json, skip_segment(assay_json))
}

pub fn run_sync_with_mode(
    workspace: &Path,
    assay_json: &AssayJsonFile,
    full_frame: bool,
) -> Result<(), String> {
    let sidecar_assay = serde_json::to_value(assay_json)
        .and_then(serde_json::from_value)
        .map_err(|error| format!("invalid transfection assay: {error}"))?;
    if !full_frame {
        let mapping = lisca_transfection::build_sample_mapping(&sidecar_assay)?;
        validate_segment_filters(workspace, mapping.positions(), &SegmentOptions::default())?;
    }
    lisca_transfection::run_pipeline_with_mode(workspace, &sidecar_assay, full_frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::sample::{SampleAnalysis, SampleMapping};
    use std::fs;

    fn small_roi(workspace: &Path, w: u32, h: u32) -> SampleMapping {
        let pos = workspace.join("roi/Pos1");
        fs::create_dir_all(&pos).unwrap();
        let file = fs::File::create(pos.join("Roi1.tif")).unwrap();
        tiff::encoder::TiffEncoder::new(file)
            .unwrap()
            .write_image::<tiff::encoder::colortype::Gray8>(w, h, &vec![20; (w * h) as usize])
            .unwrap();
        let index = serde_json::json!({
            "position": 1, "axisOrder": "TCZYX", "timeCount": 1, "channelCount": 1, "zCount": 1,
            "rois": [{"roi": 1, "fileName": "Roi1.tif", "bbox": {"w": w, "h": h}}]
        });
        fs::write(pos.join("index.json"), index.to_string()).unwrap();
        SampleMapping(vec![SampleAnalysis {
            name: "test".into(),
            positions: vec![1],
            signal: vec![0],
            segmentation: 0,
        }])
    }

    #[test]
    fn segmentation_rejects_small_inputs_before_filtering_and_accepts_the_exact_limit() {
        let options = SegmentOptions {
            jobs: 1,
            ..SegmentOptions::default()
        };
        for (w, h) in [(1, 10), (2, 2), (3, 4), (4, 3), (4, 4)] {
            let root = tempfile::tempdir().unwrap();
            let mapping = small_roi(root.path(), w, h);
            let result = run_segment(root.path(), &mapping, &options);
            let mask = root.path().join("mask/Pos1/Roi1.tif");
            if w.min(h) == 4 {
                result.expect("four pixels is supported");
                assert!(mask.is_file());
            } else {
                let error = result.unwrap_err();
                assert!(
                    error.contains("Pos1/Roi1") && error.contains("at least 4"),
                    "{error}"
                );
                assert!(!mask.exists());
            }
        }
    }

    #[test]
    fn segmentation_respects_custom_radii_and_preserves_a_reusable_small_mask() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path();
        let mapping = small_roi(workspace, 2, 2);
        let options = SegmentOptions {
            jobs: 1,
            ..SegmentOptions::default()
        };
        let mut custom = SegmentOptions {
            gaussian_sigma: 0.5,
            ..options.clone()
        };
        run_segment(workspace, &mapping, &custom).expect("both radii equal two");
        let mask = workspace.join("mask/Pos1/Roi1.tif");
        let original = fs::read(&mask).unwrap();
        run_segment(workspace, &mapping, &options).expect("existing mask skips filtering");
        custom.force = true;
        custom.variation_radius = 3;
        let error = run_segment(workspace, &mapping, &custom).unwrap_err();
        assert!(error.contains("at least 3"), "{error}");
        assert_eq!(fs::read(mask).unwrap(), original);
    }

    #[test]
    fn segment_errors_on_empty_mapping() {
        let workspace = tempfile::tempdir().unwrap();
        let mapping = SampleMapping::new();
        let err = run_segment(workspace.path(), &mapping, &SegmentOptions::default()).unwrap_err();
        assert!(err.contains("no valid positions"));
    }

    #[test]
    fn segment_errors_when_all_positions_missing() {
        let workspace = tempfile::tempdir().unwrap();
        let mapping = SampleMapping(vec![SampleAnalysis {
            name: "test".to_string(),
            positions: vec![1, 2],
            signal: vec![1],
            segmentation: 0,
        }]);
        let err = run_segment(workspace.path(), &mapping, &SegmentOptions::default()).unwrap_err();
        assert!(err.contains("No ROI masks written"), "{err}");
    }
}
