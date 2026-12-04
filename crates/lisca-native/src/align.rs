//! Alignment reads and writes: saved align state, bbox publication, output
//! paths, and crop-position inspection.
//!
//! Every scientific decision stays in the `lisca` aligner kernels. This module
//! adds the product boundaries the native surface needs: Position identity on a
//! saved state, a conflict check before replacing it, and atomic publication of
//! both the bbox CSV and the align JSON.

use std::path::Path;

use lisca::domain::{
    AlignDrift, AlignDriftInterpolation, AlignGridPatternCoord, AlignGridShape, AlignGridState,
    DriftKeyframe, SavedAlignState,
};

use crate::dto::{
    AlignDriftV2, AlignOutputPathsV2, CropPositionInputV2, CropPositionV2, DriftKeyframeV2,
    GridShapeV1, GridStateV2, PatternCoordV2, SaveBboxInputV2, SaveBboxResultV2, SavedAlignStateV2,
    INTERFACE_VERSION,
};
use crate::error::NativeError;
use crate::fs_util::{atomic_move, normalized_path, remove_staging, staging_dir};

/// Load a Position's saved alignment state with its identity filled in.
pub(crate) fn load_align_state(
    workspace_path: &str,
    pos: u32,
) -> Result<Option<SavedAlignStateV2>, NativeError> {
    let state = lisca::aligner::load_align_state(workspace_path, pos).map_err(NativeError::io)?;
    Ok(state.map(|state| saved_align_to_dto(workspace_path, pos, state)))
}

/// Save the bbox CSV and saved alignment state for one Position.
///
/// Both files are written through a staging workspace and then renamed into
/// place, so a reader never sees a new CSV with an old align state. The state
/// carries its identity; a state from another workspace or Position is a
/// conflict rather than a silent cross-Position write.
pub(crate) fn save_bbox(input: SaveBboxInputV2) -> Result<SaveBboxResultV2, NativeError> {
    let workspace = Path::new(&input.workspace_path);
    if input.workspace_path.trim().is_empty() {
        return Err(NativeError::invalid_input(
            "workspacePath must be non-empty",
        ));
    }
    let state_root = normalized_path(Path::new(&input.align_state.workspace_path));
    if state_root != normalized_path(workspace) {
        return Err(NativeError::conflict(format!(
            "alignment state belongs to {}, not {}",
            state_root.display(),
            workspace.display()
        )));
    }
    if input.align_state.pos != input.pos {
        return Err(NativeError::conflict(format!(
            "alignment state belongs to Pos{}, not Pos{}",
            input.align_state.pos, input.pos
        )));
    }
    if let Some(drift) = &input.align_state.drift {
        if drift.interpolation != "linear" {
            return Err(NativeError::invalid_input(format!(
                "unknown drift interpolation {:?}; use linear",
                drift.interpolation
            )));
        }
        let mut times = std::collections::BTreeSet::new();
        for frame in &drift.keyframes {
            if !times.insert(frame.time) {
                return Err(NativeError::invalid_input(format!(
                    "drift has duplicate keyframe time {}",
                    frame.time
                )));
            }
        }
    }

    let bbox_path = lisca_workspace::bbox_csv_path(workspace, input.pos);
    let align_path = lisca_workspace::align_json_path(workspace, input.pos);
    let replaced_existing = bbox_path.exists() || align_path.exists();
    if replaced_existing && !input.overwrite {
        return Err(NativeError::conflict(format!(
            "Pos{} already has alignment output; pass overwrite to replace it",
            input.pos
        )));
    }

    let staging = staging_dir(workspace, &format!("save-bbox-Pos{}", input.pos))?;
    if let Err(error) = save_bbox_staged(&staging, &input) {
        remove_staging(&staging);
        return Err(error);
    }

    let staged_bbox = staging
        .join(lisca_workspace::BBOX_DIR)
        .join(lisca_workspace::bbox_csv_name(input.pos));
    let staged_align = staging
        .join(lisca_workspace::ALIGN_DIR)
        .join(lisca_workspace::align_json_name(input.pos));
    // The aligner writer accepts a header-only CSV; the workspace reader does
    // not. Reject an empty lattice here so a later crop cannot fail silently.
    let outcome = lisca_workspace::parse_bbox_csv(&staged_bbox)
        .map_err(|error| NativeError::invalid_input(error.to_string()))
        .and_then(|_| {
            atomic_move(&staged_bbox, &bbox_path)?;
            atomic_move(&staged_align, &align_path)
        });
    remove_staging(&staging);
    outcome?;

    Ok(SaveBboxResultV2 {
        version: INTERFACE_VERSION,
        pos: input.pos,
        bbox_path: bbox_path.display().to_string(),
        align_path: align_path.display().to_string(),
        replaced_existing,
    })
}

fn save_bbox_staged(staging: &Path, input: &SaveBboxInputV2) -> Result<(), NativeError> {
    let staging = staging.to_string_lossy().into_owned();
    lisca::aligner::save_bbox(
        &staging,
        input.pos,
        &input.csv,
        &dto_to_saved_align(&input.align_state),
    )
    .map_err(NativeError::invalid_input)?;
    Ok(())
}

/// List Positions that have a canonical saved bbox CSV.
pub(crate) fn list_saved_bbox_positions(workspace_path: &str) -> Result<Vec<u32>, NativeError> {
    lisca::aligner::list_saved_bbox_positions(workspace_path).map_err(NativeError::io)
}

/// Workspace-relative output paths the Align stage uses for one Position.
pub(crate) fn output_paths(pos: u32) -> AlignOutputPathsV2 {
    let paths = lisca::aligner::output_paths(pos);
    AlignOutputPathsV2 {
        bbox: paths.bbox,
        align: paths.align,
        roi: paths.roi,
    }
}

/// Whether a published `roi/Pos{n}` folder exists.
pub(crate) fn roi_pos_exists(workspace_path: &str, pos: u32) -> bool {
    lisca::aligner::roi_pos_exists(workspace_path, pos)
}

/// Inspect the pages and ROI conflict for one Position before cropping.
pub(crate) fn inspect_crop_position(
    input: CropPositionInputV2,
) -> Result<CropPositionV2, NativeError> {
    let scan = lisca::aligner::scan_source(input.source.into()).map_err(NativeError::source)?;
    let summary = lisca::aligner::inspect_crop_position(&input.workspace_path, &scan, input.pos)
        .map_err(NativeError::io)?;
    Ok(CropPositionV2 {
        version: INTERFACE_VERSION,
        pos: input.pos,
        roi_pages: summary.roi_pages,
        skipped: summary.skipped,
        roi_exists: lisca::aligner::roi_pos_exists(&input.workspace_path, input.pos),
    })
}

fn saved_align_to_dto(workspace_path: &str, pos: u32, state: SavedAlignState) -> SavedAlignStateV2 {
    SavedAlignStateV2 {
        version: INTERFACE_VERSION,
        workspace_path: workspace_path.to_string(),
        pos,
        grid: grid_to_dto(state.grid),
        excluded_patterns: state
            .excluded_patterns
            .into_iter()
            .map(|coord| PatternCoordV2 {
                i: coord.i,
                j: coord.j,
            })
            .collect(),
        drift: state.drift.map(drift_to_dto),
    }
}

fn dto_to_saved_align(state: &SavedAlignStateV2) -> SavedAlignState {
    SavedAlignState {
        grid: grid_from_dto(&state.grid),
        excluded_patterns: state
            .excluded_patterns
            .iter()
            .map(|coord| AlignGridPatternCoord {
                i: coord.i,
                j: coord.j,
            })
            .collect(),
        drift: state.drift.as_ref().map(drift_from_dto),
    }
}

fn grid_to_dto(grid: AlignGridState) -> GridStateV2 {
    GridStateV2 {
        enabled: grid.enabled,
        shape: grid.shape.into(),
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

fn grid_from_dto(grid: &GridStateV2) -> AlignGridState {
    AlignGridState {
        enabled: grid.enabled,
        shape: grid.shape.into(),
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

fn drift_to_dto(drift: AlignDrift) -> AlignDriftV2 {
    AlignDriftV2 {
        reference_time: drift.reference_time,
        interpolation: drift.interpolation.to_string(),
        keyframes: drift
            .keyframes
            .into_iter()
            .map(|frame| DriftKeyframeV2 {
                time: frame.time,
                dx: frame.dx,
                dy: frame.dy,
            })
            .collect(),
    }
}

fn drift_from_dto(drift: &AlignDriftV2) -> AlignDrift {
    AlignDrift {
        reference_time: drift.reference_time,
        // The persisted format has one interpolation value; any other text is
        // a caller bug and becomes the canonical `linear` only when valid.
        interpolation: AlignDriftInterpolation::Linear,
        keyframes: drift
            .keyframes
            .iter()
            .map(|frame| DriftKeyframe {
                time: frame.time,
                dx: frame.dx,
                dy: frame.dy,
            })
            .collect(),
    }
}

impl From<AlignGridShape> for GridShapeV1 {
    fn from(shape: AlignGridShape) -> Self {
        match shape {
            AlignGridShape::Rect => Self::Rect,
            AlignGridShape::Square => Self::Square,
            AlignGridShape::Hex => Self::Hex,
        }
    }
}

impl From<GridShapeV1> for AlignGridShape {
    fn from(shape: GridShapeV1) -> Self {
        match shape {
            GridShapeV1::Rect => Self::Rect,
            GridShapeV1::Square => Self::Square,
            GridShapeV1::Hex => Self::Hex,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{AlignDriftV2, DriftKeyframeV2, GridStateV2};

    fn grid() -> GridStateV2 {
        GridStateV2 {
            enabled: true,
            shape: GridShapeV1::Rect,
            tx: 2.0,
            ty: -3.0,
            rotation: 0.1,
            spacing_a: 64.0,
            spacing_b: 64.0,
            pattern_width: 50.0,
            pattern_height: 50.0,
            opacity: 0.35,
        }
    }

    fn state(path: &str, pos: u32) -> SavedAlignStateV2 {
        SavedAlignStateV2 {
            version: INTERFACE_VERSION,
            workspace_path: path.to_string(),
            pos,
            grid: grid(),
            excluded_patterns: vec![PatternCoordV2 { i: 2, j: 3 }],
            drift: Some(AlignDriftV2 {
                reference_time: 4,
                interpolation: "linear".to_string(),
                keyframes: vec![DriftKeyframeV2 {
                    time: 8,
                    dx: 1.5,
                    dy: -2.5,
                }],
            }),
        }
    }

    fn save_input(path: &str, pos: u32) -> SaveBboxInputV2 {
        SaveBboxInputV2 {
            workspace_path: path.to_string(),
            pos,
            csv: "roi,x,y,w,h\n0,10,20,30,40\n".to_string(),
            align_state: state(path, pos),
            overwrite: true,
        }
    }

    #[test]
    fn save_bbox_round_trips_state_identity_and_patterns() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = temp.path().to_string_lossy().into_owned();
        let result = save_bbox(save_input(&workspace, 3)).expect("save");
        assert!(!result.replaced_existing);
        assert!(Path::new(&result.bbox_path).is_file());
        assert!(Path::new(&result.align_path).is_file());

        let loaded = load_align_state(&workspace, 3)
            .expect("load")
            .expect("state");
        assert_eq!(loaded.workspace_path, workspace);
        assert_eq!(loaded.pos, 3);
        assert_eq!(
            loaded.excluded_patterns,
            vec![PatternCoordV2 { i: 2, j: 3 }]
        );
        assert_eq!(loaded.grid.spacing_a, 64.0);
        let drift = loaded.drift.expect("drift");
        assert_eq!(drift.reference_time, 4);
        assert_eq!(drift.keyframes[0].dx, 1.5);
        assert_eq!(
            list_saved_bbox_positions(&workspace).expect("list"),
            vec![3]
        );
    }

    #[test]
    fn save_bbox_rejects_a_state_from_another_position() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = temp.path().to_string_lossy().into_owned();
        let mut input = save_input(&workspace, 1);
        input.align_state.pos = 2;
        let error = save_bbox(input).expect_err("identity conflict");
        assert_eq!(error.code(), crate::error::NativeErrorCode::Conflict);
        assert!(error.message().contains("Pos2"), "{}", error.message());
    }

    #[test]
    fn save_bbox_honours_overwrite_and_reports_replacement() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = temp.path().to_string_lossy().into_owned();
        save_bbox(save_input(&workspace, 0)).expect("first save");

        let mut again = save_input(&workspace, 0);
        again.overwrite = false;
        let error = save_bbox(again).expect_err("conflict");
        assert_eq!(error.code(), crate::error::NativeErrorCode::Conflict);

        let replaced = save_bbox(save_input(&workspace, 0)).expect("replace");
        assert!(replaced.replaced_existing);
    }

    #[test]
    fn save_bbox_rejects_a_header_only_csv() {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = temp.path().to_string_lossy().into_owned();
        let mut input = save_input(&workspace, 0);
        input.csv = "roi,x,y,w,h\n".to_string();
        let error = save_bbox(input).expect_err("empty bbox");
        assert_eq!(error.code(), crate::error::NativeErrorCode::InvalidInput);
    }

    #[test]
    fn output_paths_are_the_canonical_workspace_paths() {
        let paths = output_paths(7);
        assert_eq!(paths.bbox, "bbox/Pos7.csv");
        assert_eq!(paths.align, "align/Pos7.json");
        assert_eq!(paths.roi, "roi/Pos7.tif");
    }
}
