//! Annotate reads and writes: ROI workspace scan, labels, ROI frames, per-frame
//! annotation masks, and Smart segment.
//!
//! The `lisca` ROI and Smart segment kernels stay authoritative. This module
//! translates their DTOs, adds identity/containment validation, accepts mask
//! bytes instead of base64, and publishes annotation files atomically.

use std::{
    fs,
    path::{Path, PathBuf},
};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use image::GenericImageView;
use lisca::domain::{
    AnnotationLabel, ContrastWindow, RoiFrameAnnotationPayload, RoiFrameRequest, SmartSegmentPoint,
    SmartSegmentPointLabel, SmartSegmentRequest,
};

use crate::dto::{
    AnnotationLabelV2, AnnotationMaskV2, ContrastRangeV1, FrameV1, LoadedRoiAnnotationV2, RoiBoxV2,
    RoiFrameAnnotationV2, RoiFrameIndexV2, RoiPositionV2, RoiWorkspaceScanV2,
    SaveRoiAnnotationInputV2, SmartSegmentInputV2, SmartSegmentResultV2, INTERFACE_VERSION,
};
use crate::error::NativeError;
use crate::fs_util::{
    atomic_move, atomic_write, ensure_within, remove_if_exists, remove_staging, staging_dir,
};

/// Scan the cropped ROI workspace the Annotate stage reads.
pub(crate) fn scan_roi_workspace(workspace_path: &str) -> Result<RoiWorkspaceScanV2, NativeError> {
    let scan = lisca::roi::scan_roi_workspace(workspace_path).map_err(NativeError::io)?;
    Ok(RoiWorkspaceScanV2 {
        version: INTERFACE_VERSION,
        positions: scan
            .positions
            .into_iter()
            .map(|position| RoiPositionV2 {
                pos: position.pos,
                channels: position.channels,
                times: position.times,
                z_slices: position.z_slices,
                rois: position
                    .rois
                    .into_iter()
                    .map(|roi| RoiBoxV2 {
                        roi: roi.roi,
                        file_name: roi.file_name,
                        x: roi.bbox.x,
                        y: roi.bbox.y,
                        w: roi.bbox.w,
                        h: roi.bbox.h,
                    })
                    .collect(),
            })
            .collect(),
    })
}

/// Load annotation labels. A missing labels file is the empty list.
pub(crate) fn load_annotation_labels(
    workspace_path: &str,
) -> Result<Vec<AnnotationLabelV2>, NativeError> {
    lisca::roi::load_annotation_labels(workspace_path)
        .map_err(NativeError::io)
        .map(labels_to_dto)
}

/// Save labels atomically. An empty list is preserved as an empty list.
pub(crate) fn save_annotation_labels(
    workspace_path: &str,
    labels: Vec<AnnotationLabelV2>,
) -> Result<Vec<AnnotationLabelV2>, NativeError> {
    let workspace = Path::new(workspace_path);
    let staging = staging_dir(workspace, "save-labels")?;
    let saved = match save_labels_staged(&staging, &labels) {
        Ok(saved) => saved,
        Err(error) => {
            remove_staging(&staging);
            return Err(error);
        }
    };
    let staged = staging.join("annotations").join("labels.json");
    let target = workspace.join("annotations").join("labels.json");
    let moved = atomic_move(&staged, &target);
    remove_staging(&staging);
    moved?;
    Ok(saved)
}

fn save_labels_staged(
    staging: &Path,
    labels: &[AnnotationLabelV2],
) -> Result<Vec<AnnotationLabelV2>, NativeError> {
    let staged = lisca::roi::save_annotation_labels(
        &staging.to_string_lossy(),
        labels.iter().map(dto_label).collect(),
    )
    .map_err(NativeError::invalid_input)?;
    Ok(labels_to_dto(staged))
}

/// Load one ROI frame as u16 pixels plus its contrast domain.
pub(crate) fn load_roi_frame(
    workspace_path: &str,
    frame: RoiFrameIndexV2,
) -> Result<FrameV1, NativeError> {
    let raw =
        lisca::roi::load_roi_frame(workspace_path, roi_request(frame)).map_err(NativeError::io)?;
    Ok(FrameV1::new(
        raw.width,
        raw.height,
        raw.data,
        ContrastRangeV1 {
            min: raw.contrast_domain.min,
            max: raw.contrast_domain.max,
        },
    ))
}

/// Load a per-frame annotation and its mask bytes.
pub(crate) fn load_roi_annotation(
    workspace_path: &str,
    frame: RoiFrameIndexV2,
) -> Result<LoadedRoiAnnotationV2, NativeError> {
    let loaded = lisca::roi::load_roi_frame_annotation(workspace_path, roi_request(frame))
        .map_err(NativeError::io)?;
    let mask = match loaded.annotation.mask_path.as_deref() {
        Some(relative) => {
            let path = Path::new(workspace_path).join(relative);
            ensure_within(Path::new(workspace_path), &path)?;
            let bytes = fs::read(&path)
                .map_err(|error| NativeError::io(format!("failed to read {relative}: {error}")))?;
            let (width, height) = mask_dimensions(&bytes)?;
            Some(AnnotationMaskV2 {
                width,
                height,
                format: "png".to_string(),
                bytes,
            })
        }
        None => None,
    };
    Ok(LoadedRoiAnnotationV2 {
        version: INTERFACE_VERSION,
        frame,
        annotation: RoiFrameAnnotationV2 {
            classification_label_id: loaded.annotation.classification_label_id,
            mask_path: loaded.annotation.mask_path,
            updated_at: loaded.annotation.updated_at,
        },
        mask,
    })
}

/// Save a per-frame annotation with its mask bytes, publishing both files with
/// renames so a reader never sees a half-written mask.
pub(crate) fn save_roi_annotation(
    input: SaveRoiAnnotationInputV2,
) -> Result<RoiFrameAnnotationV2, NativeError> {
    let workspace = Path::new(&input.workspace_path);
    validate_annotation_target(workspace, input.frame)?;
    if let Some(mask) = &input.mask {
        if !mask.format.eq_ignore_ascii_case("png") {
            return Err(NativeError::invalid_input(format!(
                "annotation masks are PNG, got {:?}",
                mask.format
            )));
        }
        let (width, height) = mask_dimensions(&mask.bytes)?;
        if width != mask.width || height != mask.height {
            return Err(NativeError::invalid_input(format!(
                "mask metadata says {}x{} but the PNG is {width}x{height}",
                mask.width, mask.height
            )));
        }
        let scan =
            lisca::roi::scan_roi_workspace(&input.workspace_path).map_err(NativeError::io)?;
        let position = scan
            .positions
            .iter()
            .find(|position| position.pos == input.frame.pos)
            .ok_or_else(|| {
                NativeError::not_found(format!("Pos{} is not cropped", input.frame.pos))
            })?;
        let roi = position
            .rois
            .iter()
            .find(|roi| roi.roi == input.frame.roi)
            .ok_or_else(|| {
                NativeError::not_found(format!(
                    "Roi{} is not in Pos{}",
                    input.frame.roi, input.frame.pos
                ))
            })?;
        if width != roi.bbox.w || height != roi.bbox.h {
            return Err(NativeError::invalid_input(format!(
                "mask is {width}x{height}, but Roi{} is {}x{}",
                input.frame.roi, roi.bbox.w, roi.bbox.h
            )));
        }
    }

    let staging = staging_dir(
        workspace,
        &format!("save-annotation-Pos{}", input.frame.pos),
    )?;
    let saved = match save_annotation_staged(&staging, &input) {
        Ok(saved) => saved,
        Err(error) => {
            remove_staging(&staging);
            return Err(error);
        }
    };
    let stem = frame_stem(input.frame);
    let staged_dir = annotation_roi_dir(&staging, input.frame);
    let real_dir = annotation_roi_dir(workspace, input.frame);

    let staged_mask = staged_dir.join(format!("{stem}.png"));
    let real_mask = real_dir.join(format!("{stem}.png"));
    if staged_mask.is_file() {
        atomic_move(&staged_mask, &real_mask)?;
    } else {
        remove_if_exists(&real_mask)?;
    }
    let staged_json = staged_dir.join(format!("{stem}.json"));
    let real_json = real_dir.join(format!("{stem}.json"));
    if staged_json.is_file() {
        atomic_move(&staged_json, &real_json)?;
    } else {
        remove_if_exists(&real_json)?;
    }
    remove_staging(&staging);
    Ok(saved)
}

fn save_annotation_staged(
    staging: &Path,
    input: &SaveRoiAnnotationInputV2,
) -> Result<RoiFrameAnnotationV2, NativeError> {
    let real_workspace = Path::new(&input.workspace_path);
    let real_index = lisca_workspace::roi_index_path(real_workspace, input.frame.pos);
    if !real_index.is_file() {
        return Err(NativeError::not_found(format!(
            "{} does not exist",
            real_index.display()
        )));
    }
    let staged_index = lisca_workspace::roi_index_path(staging, input.frame.pos);
    copy_file(&real_index, &staged_index)?;
    let real_labels = real_workspace.join("annotations").join("labels.json");
    if real_labels.is_file() {
        copy_file(
            &real_labels,
            &staging.join("annotations").join("labels.json"),
        )?;
    }

    let payload = RoiFrameAnnotationPayload {
        classification_label_id: input.classification_label_id.clone(),
        mask_base64_png: input
            .mask
            .as_ref()
            .map(|mask| BASE64_STANDARD.encode(&mask.bytes)),
    };
    let saved = lisca::roi::save_roi_frame_annotation(
        &staging.to_string_lossy(),
        roi_request(input.frame),
        payload,
    )
    .map_err(NativeError::invalid_input)?;
    Ok(RoiFrameAnnotationV2 {
        classification_label_id: saved.classification_label_id,
        mask_path: saved.mask_path,
        updated_at: saved.updated_at,
    })
}

/// Run the real Smart segment kernel on one ROI frame.
pub(crate) fn smart_segment(
    input: SmartSegmentInputV2,
) -> Result<SmartSegmentResultV2, NativeError> {
    let points = input
        .points
        .iter()
        .map(|point| {
            let label = SmartSegmentPointLabel::try_from(f64::from(point.label))
                .map_err(|_| NativeError::invalid_input("smart segment label must be 0 or 1"))?;
            Ok(SmartSegmentPoint {
                x: point.x,
                y: point.y,
                label,
            })
        })
        .collect::<Result<Vec<_>, NativeError>>()?;
    let contrast = input.contrast.map(|contrast| ContrastWindow {
        min: contrast.min,
        max: contrast.max,
    });
    let frame = lisca::roi::load_roi_frame(&input.workspace_path, roi_request(input.frame))
        .map_err(NativeError::io)?;
    let response = lisca::smart::segment::segment_mask(SmartSegmentRequest {
        workspace_path: input.workspace_path,
        request: roi_request(input.frame),
        points,
        contrast,
    })
    .map_err(NativeError::internal)?;

    let expected = usize::try_from(frame.width)
        .ok()
        .and_then(|width| {
            usize::try_from(frame.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| NativeError::internal("ROI frame dimensions overflow"))?;
    if response.mask.len() != expected {
        return Err(NativeError::internal(format!(
            "smart segment returned {} pixels for a {expected}-pixel ROI",
            response.mask.len()
        )));
    }
    let mask = response
        .mask
        .into_iter()
        .map(|value| u8::try_from(value).unwrap_or(0))
        .collect();
    Ok(SmartSegmentResultV2 {
        version: INTERFACE_VERSION,
        width: frame.width,
        height: frame.height,
        mask,
    })
}

fn validate_annotation_target(workspace: &Path, frame: RoiFrameIndexV2) -> Result<(), NativeError> {
    if !workspace.is_dir() {
        return Err(NativeError::not_found(format!(
            "workspace {} does not exist",
            workspace.display()
        )));
    }
    let scan =
        lisca::roi::scan_roi_workspace(&workspace.to_string_lossy()).map_err(NativeError::io)?;
    let position = scan
        .positions
        .iter()
        .find(|position| position.pos == frame.pos)
        .ok_or_else(|| NativeError::not_found(format!("Pos{} is not cropped", frame.pos)))?;
    if !position.channels.contains(&frame.channel) {
        return Err(NativeError::invalid_input(format!(
            "channel {} is out of range for Pos{}",
            frame.channel, frame.pos
        )));
    }
    if !position.times.contains(&frame.time) {
        return Err(NativeError::invalid_input(format!(
            "time {} is not in Pos{}'s time indices",
            frame.time, frame.pos
        )));
    }
    if !position.z_slices.contains(&frame.z) {
        return Err(NativeError::invalid_input(format!(
            "z {} is out of range for Pos{}",
            frame.z, frame.pos
        )));
    }
    if !position.rois.iter().any(|roi| roi.roi == frame.roi) {
        return Err(NativeError::not_found(format!(
            "Roi{} is not in Pos{}",
            frame.roi, frame.pos
        )));
    }
    Ok(())
}

fn annotation_roi_dir(root: &Path, frame: RoiFrameIndexV2) -> PathBuf {
    root.join("annotations")
        .join("roi")
        .join(lisca_workspace::pos_name(frame.pos))
        .join(format!("Roi{}", frame.roi))
}

fn frame_stem(frame: RoiFrameIndexV2) -> String {
    format!("C{}_T{}_Z{}", frame.channel, frame.time, frame.z)
}

fn copy_file(source: &Path, target: &Path) -> Result<(), NativeError> {
    let bytes = fs::read(source).map_err(|error| {
        NativeError::io(format!("failed to read {}: {error}", source.display()))
    })?;
    atomic_write(target, &bytes)
}

fn mask_dimensions(bytes: &[u8]) -> Result<(u32, u32), NativeError> {
    let image = image::load_from_memory(bytes)
        .map_err(|error| NativeError::decode(format!("invalid PNG mask: {error}")))?;
    Ok(image.dimensions())
}

fn labels_to_dto(labels: Vec<AnnotationLabel>) -> Vec<AnnotationLabelV2> {
    labels
        .into_iter()
        .map(|label| AnnotationLabelV2 {
            id: label.id,
            name: label.name,
            color: label.color,
        })
        .collect()
}

fn dto_label(label: &AnnotationLabelV2) -> AnnotationLabel {
    AnnotationLabel {
        id: label.id.clone(),
        name: label.name.clone(),
        color: label.color.clone(),
    }
}

fn roi_request(frame: RoiFrameIndexV2) -> RoiFrameRequest {
    RoiFrameRequest {
        pos: frame.pos,
        roi: frame.roi,
        channel: frame.channel,
        time: frame.time,
        z: frame.z,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use image::{GrayImage, Luma};

    use super::*;
    use crate::dto::{
        AnnotationLabelV2, AnnotationMaskV2, RoiFrameIndexV2, SaveRoiAnnotationInputV2,
        SmartSegmentInputV2, SmartSegmentPointV2,
    };

    fn workspace(root: &Path) {
        let position = root.join("roi").join("Pos0");
        fs::create_dir_all(&position).expect("roi dir");
        fs::write(
            position.join("index.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "position": 0,
                "axisOrder": "TCZYX",
                "channelCount": 1,
                "timeCount": 1,
                "zCount": 1,
                "rois": [{
                    "roi": 0,
                    "fileName": "Roi0.tif",
                    "bbox": { "roi": 0, "x": 0, "y": 0, "w": 4, "h": 3 }
                }]
            }))
            .expect("index json"),
        )
        .expect("index");
    }

    fn mask(width: u32, height: u32) -> Vec<u8> {
        let image = GrayImage::from_fn(width, height, |x, y| {
            if x == 1 && y == 1 {
                Luma([1])
            } else {
                Luma([0])
            }
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageLuma8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("png");
        bytes
    }

    fn label() -> AnnotationLabelV2 {
        AnnotationLabelV2 {
            id: "cell".to_string(),
            name: "Cell".to_string(),
            color: "#22c55e".to_string(),
        }
    }

    #[test]
    fn scans_the_roi_workspace_and_preserves_roi_boxes() {
        let temp = tempfile::tempdir().expect("temp");
        workspace(temp.path());
        let scan = scan_roi_workspace(&temp.path().to_string_lossy()).expect("scan");
        assert_eq!(scan.positions.len(), 1);
        assert_eq!(scan.positions[0].pos, 0);
        assert_eq!(scan.positions[0].rois[0].w, 4);
        assert_eq!(scan.positions[0].rois[0].h, 3);
    }

    #[test]
    fn labels_round_trip_and_an_empty_list_is_preserved() {
        let temp = tempfile::tempdir().expect("temp");
        workspace(temp.path());
        let path = temp.path().to_string_lossy().into_owned();
        assert!(load_annotation_labels(&path).expect("load").is_empty());
        let saved = save_annotation_labels(&path, vec![label()]).expect("save");
        assert_eq!(saved, vec![label()]);
        assert_eq!(load_annotation_labels(&path).expect("load"), vec![label()]);
        save_annotation_labels(&path, Vec::new()).expect("save empty");
        assert!(load_annotation_labels(&path).expect("load").is_empty());
    }

    #[test]
    fn annotation_mask_round_trips_as_bytes_and_metadata() {
        let temp = tempfile::tempdir().expect("temp");
        workspace(temp.path());
        let path = temp.path().to_string_lossy().into_owned();
        save_annotation_labels(&path, vec![label()]).expect("labels");
        let frame = RoiFrameIndexV2 {
            pos: 0,
            roi: 0,
            channel: 0,
            time: 0,
            z: 0,
        };
        let saved = save_roi_annotation(SaveRoiAnnotationInputV2 {
            workspace_path: path.clone(),
            frame,
            classification_label_id: Some("cell".to_string()),
            mask: Some(AnnotationMaskV2 {
                width: 4,
                height: 3,
                format: "png".to_string(),
                bytes: mask(4, 3),
            }),
        })
        .expect("save annotation");
        assert_eq!(saved.classification_label_id.as_deref(), Some("cell"));
        assert!(saved
            .mask_path
            .as_deref()
            .unwrap_or_default()
            .ends_with("C0_T0_Z0.png"));

        let loaded = load_roi_annotation(&path, frame).expect("load annotation");
        assert_eq!(
            loaded.annotation.classification_label_id.as_deref(),
            Some("cell")
        );
        let loaded_mask = loaded.mask.expect("mask");
        assert_eq!((loaded_mask.width, loaded_mask.height), (4, 3));
        assert_eq!(loaded_mask.format, "png");
        assert_eq!(loaded_mask.bytes, mask(4, 3));
    }

    #[test]
    fn annotation_mask_dimensions_must_match_the_roi() {
        let temp = tempfile::tempdir().expect("temp");
        workspace(temp.path());
        let path = temp.path().to_string_lossy().into_owned();
        save_annotation_labels(&path, vec![label()]).expect("labels");
        let error = save_roi_annotation(SaveRoiAnnotationInputV2 {
            workspace_path: path,
            frame: RoiFrameIndexV2 {
                pos: 0,
                roi: 0,
                channel: 0,
                time: 0,
                z: 0,
            },
            classification_label_id: Some("cell".to_string()),
            mask: Some(AnnotationMaskV2 {
                width: 99,
                height: 99,
                format: "png".to_string(),
                bytes: mask(4, 3),
            }),
        })
        .expect_err("metadata mismatch");
        assert_eq!(error.code(), crate::error::NativeErrorCode::InvalidInput);
    }

    #[test]
    fn clearing_an_annotation_removes_the_mask_and_json() {
        let temp = tempfile::tempdir().expect("temp");
        workspace(temp.path());
        let path = temp.path().to_string_lossy().into_owned();
        save_annotation_labels(&path, vec![label()]).expect("labels");
        let frame = RoiFrameIndexV2 {
            pos: 0,
            roi: 0,
            channel: 0,
            time: 0,
            z: 0,
        };
        save_roi_annotation(SaveRoiAnnotationInputV2 {
            workspace_path: path.clone(),
            frame,
            classification_label_id: Some("cell".to_string()),
            mask: Some(AnnotationMaskV2 {
                width: 4,
                height: 3,
                format: "png".to_string(),
                bytes: mask(4, 3),
            }),
        })
        .expect("save");
        let cleared = save_roi_annotation(SaveRoiAnnotationInputV2 {
            workspace_path: path.clone(),
            frame,
            classification_label_id: None,
            mask: None,
        })
        .expect("clear");
        assert!(cleared.classification_label_id.is_none());
        assert!(!temp
            .path()
            .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png")
            .exists());
        assert!(!temp
            .path()
            .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.json")
            .exists());
    }

    #[test]
    fn smart_segment_reports_a_missing_roi_frame_without_panicking() {
        let temp = tempfile::tempdir().expect("temp");
        let error = smart_segment(SmartSegmentInputV2 {
            workspace_path: temp.path().to_string_lossy().into_owned(),
            frame: RoiFrameIndexV2 {
                pos: 0,
                roi: 0,
                channel: 0,
                time: 0,
                z: 0,
            },
            points: vec![SmartSegmentPointV2 {
                x: 1.0,
                y: 1.0,
                label: 1,
            }],
            contrast: None,
        })
        .expect_err("missing frame");
        assert_eq!(error.code(), crate::error::NativeErrorCode::Io);
    }
}
