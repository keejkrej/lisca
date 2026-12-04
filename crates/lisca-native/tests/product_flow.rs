//! A direct-Rust product flow, matching what the Rune shell calls in process.
//!
//! It proves the core saves the metadata, alignment, and annotation files the
//! Axum handlers assume, without any Node-API or Bun dependency.

use std::fs;

use image::{GrayImage, Luma};
use lisca_native::{
    AnnotationLabelV2, AnnotationMaskV2, FrameIndexV1, NativeInterface, NativeRuntime,
    RoiFrameIndexV2, SaveAssayInputV2, SaveBboxInputV2, SaveRoiAnnotationInputV2,
    SavedAlignStateV2, SourceDescriptorV1, INTERFACE_VERSION,
};

fn write_lattice(root: &std::path::Path) {
    let dir = root.join("source").join("Pos0");
    fs::create_dir_all(&dir).expect("source");
    let width = 512_u32;
    let height = 512_u32;
    let pitch = 64_i32;
    let half = 25_i32;
    let mut image = GrayImage::from_pixel(width, height, Luma([200]));
    for j in -6..=6 {
        for i in -6..=6 {
            let center_x = width as i32 / 2 + i * pitch;
            let center_y = height as i32 / 2 + j * pitch;
            if center_x - half < 0
                || center_y - half < 0
                || center_x + half >= width as i32
                || center_y + half >= height as i32
            {
                continue;
            }
            for dy in -half..=half {
                for dx in -half..=half {
                    image.put_pixel((center_x + dx) as u32, (center_y + dy) as u32, Luma([40]));
                }
            }
        }
    }
    image
        .save(dir.join("img_channel0_position0_time0_z0.png"))
        .expect("lattice");
}

fn mask_png() -> Vec<u8> {
    let image = GrayImage::from_fn(4, 3, |x, y| {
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

fn write_roi_index(root: &std::path::Path) {
    let dir = root.join("roi").join("Pos0");
    fs::create_dir_all(&dir).expect("roi");
    fs::write(
        dir.join("index.json"),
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
        .expect("json"),
    )
    .expect("index");
}

#[test]
fn rune_style_core_saves_metadata_alignment_and_annotation() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_string_lossy().into_owned();
    write_lattice(temp.path());
    let source = SourceDescriptorV1::Folder {
        path: temp.path().join("source").to_string_lossy().into_owned(),
        subfolder_template: "Pos{p}".to_string(),
        filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
    };

    let runtime = NativeRuntime::new();

    // Metadata: save a complete transfection assay and read it back.
    let assay = serde_json::json!({
        "name": "Rune flow",
        "type": "transfection",
        "positionIndexVersion": 1,
        "interval": { "value": 2, "unit": "minute" },
        "data": {
            "type": "folder",
            "path": source.path(),
            "template": {
                "subfolder": "Pos{p}",
                "filename": "img_channel{c}_position{p}_time{t}_z{z}.png"
            }
        },
        "samples": [{ "name": "Sample A", "positions": "0" }],
        "analysis": {
            "channels": { "segmentation": 0, "signal": [0] },
            "skipSegment": true
        },
        "workspace": { "path": workspace }
    })
    .to_string();
    runtime
        .save_assay(SaveAssayInputV2 {
            workspace_path: workspace.clone(),
            json: assay.clone(),
        })
        .expect("save assay");
    let read = runtime.read_assay(&workspace).expect("read assay");
    assert!(read.valid, "{:?}", read.errors);
    assert_eq!(read.json, assay);
    assert_eq!(
        read.summary.expect("summary").name.as_deref(),
        Some("Rune flow")
    );

    // Alignment: detect the lattice, persist the exact CSV/pattern identity,
    // and load the state back with its Position.
    let detection = runtime
        .detect_grid(lisca_native::DetectGridInputV1 {
            source: source.clone(),
            options: lisca_native::DetectGridOptionsV1 {
                frame: FrameIndexV1::default(),
                ..Default::default()
            },
        })
        .expect("detect");
    assert!(!detection.csv.is_empty());
    let grid = lisca_native::GridStateV2 {
        enabled: detection.enabled,
        shape: detection.shape,
        tx: detection.tx,
        ty: detection.ty,
        rotation: detection.rotation,
        spacing_a: detection.spacing_a,
        spacing_b: detection.spacing_b,
        pattern_width: detection.pattern_width,
        pattern_height: detection.pattern_height,
        opacity: detection.opacity,
    };
    let state = SavedAlignStateV2 {
        version: INTERFACE_VERSION,
        workspace_path: workspace.clone(),
        pos: 0,
        grid,
        excluded_patterns: vec![lisca_native::PatternCoordV2 { i: 0, j: 0 }],
        drift: None,
    };
    runtime
        .save_bbox(SaveBboxInputV2 {
            workspace_path: workspace.clone(),
            pos: 0,
            csv: detection.csv.clone(),
            align_state: state,
            overwrite: true,
        })
        .expect("save bbox");
    let saved_state = runtime
        .load_align_state(&workspace, 0)
        .expect("load align")
        .expect("state");
    assert_eq!(saved_state.pos, 0);
    assert_eq!(saved_state.excluded_patterns[0].i, 0);
    assert_eq!(
        fs::read_to_string(temp.path().join("bbox/Pos0.csv")).expect("bbox"),
        detection.csv
    );

    // Annotate: labels plus a mask with real bytes and metadata.
    write_roi_index(temp.path());
    runtime
        .save_annotation_labels(
            &workspace,
            vec![AnnotationLabelV2 {
                id: "cell".to_string(),
                name: "Cell".to_string(),
                color: "#22c55e".to_string(),
            }],
        )
        .expect("labels");
    let frame = RoiFrameIndexV2 {
        pos: 0,
        roi: 0,
        channel: 0,
        time: 0,
        z: 0,
    };
    runtime
        .save_roi_annotation(SaveRoiAnnotationInputV2 {
            workspace_path: workspace.clone(),
            frame,
            classification_label_id: Some("cell".to_string()),
            mask: Some(AnnotationMaskV2 {
                width: 4,
                height: 3,
                format: "png".to_string(),
                bytes: mask_png(),
            }),
        })
        .expect("annotation");
    let loaded = runtime
        .load_roi_annotation(&workspace, frame)
        .expect("load annotation");
    assert_eq!(
        loaded.annotation.classification_label_id.as_deref(),
        Some("cell")
    );
    assert_eq!(loaded.mask.expect("mask").bytes, mask_png());
    assert!(temp
        .path()
        .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png")
        .is_file());

    // Analysis manifest: reuse the shared scanner.
    fs::create_dir_all(temp.path().join("results")).expect("results");
    fs::write(temp.path().join("results/auc.png"), b"png").expect("png");
    let manifest = runtime.analysis_manifest(&workspace).expect("manifest");
    assert!(manifest
        .files
        .iter()
        .any(|file| file.file_name == "auc.png"));
}
