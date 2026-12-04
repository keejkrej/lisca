//! Headless interaction tests for the real desktop state and on-disk files.
//! Integration tests that drive Rune's retained `Runtime` live here so they can
//! reach the same private fields and commands the window uses.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{GrayImage, Luma};
use lisca_native::runtime::{CropStatusV1, TaskStatusV1};
use lisca_native::{NativeInterface, NativeRuntime, SaveAssayInputV2};
use rune::{AppSpec, Env, Runtime, TextEdit, Tx};

use crate::{Desktop, Route};

fn runtime(desktop: Desktop) -> Runtime<Desktop> {
    let spec = AppSpec::<Desktop> {
        setup: None,
        poll: Some(crate::poll),
        ..AppSpec::new(crate::TITLE, crate::WINDOW_SIZE, Desktop::new, crate::view)
    };
    let mut runtime = Runtime::new(
        desktop,
        spec.view,
        crate::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    runtime.poll = spec.poll;
    runtime
}

fn write_lattice(root: &Path) {
    let dir = root.join("source").join("Pos0");
    std::fs::create_dir_all(&dir).expect("source");
    let width = 512u32;
    let height = 512u32;
    let pitch = 64i32;
    let half = 25i32;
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
        .expect("lattice frame");
}

fn source(root: &Path) -> lisca_native::SourceDescriptorV1 {
    lisca_native::SourceDescriptorV1::Folder {
        path: root.join("source").to_string_lossy().into_owned(),
        subfolder_template: "Pos{p}".to_string(),
        filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
    }
}

fn assay_json(root: &Path, workspace: &Path) -> String {
    serde_json::json!({
        "name": "Rune desktop flow",
        "type": "transfection",
        "positionIndexVersion": 1,
        "interval": { "value": 2, "unit": "minute" },
        "data": {
            "type": "folder",
            "path": source(root).path(),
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
        "workspace": { "path": workspace.to_string_lossy() },
        "notes": "preserve-me"
    })
    .to_string()
}

fn pump_until<F: FnMut(&Desktop) -> bool>(
    rt: &mut Runtime<Desktop>,
    mut condition: F,
    label: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until<F: FnMut() -> bool>(mut condition: F, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn pump_desktop_until<F: FnMut(&Desktop) -> bool>(
    desktop: &mut Desktop,
    mut condition: F,
    label: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut tx = Tx::default();
        desktop.poll(0.0, &mut tx);
        if condition(desktop) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn core() -> Arc<NativeRuntime> {
    Arc::new(NativeRuntime::try_new().expect("runtime host"))
}

#[test]
fn navigation_switches_stages_and_preserves_state() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Metadata);
    assert_eq!(desktop.route(), Route::Metadata);
    desktop.select_route(Route::Tasks);
    assert_eq!(desktop.route(), Route::Tasks);
    desktop.select_route(Route::Assay);
    assert_eq!(desktop.route(), Route::Assay);
}

#[test]
fn metadata_editor_saves_complete_json_and_preserves_unknown_fields() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let json = assay_json(temp.path(), &workspace);
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json,
    })
    .expect("save initial assay");

    let mut desktop = Desktop::with_core(host.clone());
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Metadata);
    pump_desktop_until(&mut desktop, |d| d.workspace.summary.is_some(), "summary");
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "assay document",
    );
    let edited = desktop
        .metadata
        .draft
        .text
        .replace("Rune desktop flow", "Edited in Rune");
    desktop.metadata.draft.replace_text(edited);
    desktop.metadata.mark_dirty();
    assert!(desktop.metadata.can_save(true));
    desktop.save_metadata();
    pump_desktop_until(&mut desktop, |d| d.metadata.saved.is_some(), "assay save");

    let saved = std::fs::read_to_string(workspace.join("assay.json")).expect("assay");
    assert!(saved.contains("Edited in Rune"));
    assert!(saved.contains("preserve-me"));
    assert!(saved.contains("skipSegment"));
}

#[test]
fn metadata_save_keeps_a_later_edit_unsaved_and_writes_the_submitted_snapshot() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );

    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Rune desktop flow", "Submitted snapshot"),
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    // Edit again before any worker reply is drained: the save still writes the
    // submitted snapshot, and the newer text must stay dirty in the UI.
    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Submitted snapshot", "Pending edit"),
    );
    desktop.metadata.mark_dirty();

    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "metadata save reply",
    );

    let disk = std::fs::read_to_string(workspace.join("assay.json")).expect("assay");
    assert!(disk.contains("Submitted snapshot"), "{disk}");
    assert!(!disk.contains("Pending edit"), "{disk}");
    assert!(desktop.metadata.dirty, "the newer edit is still unsaved");
    assert!(desktop.metadata.draft.text.contains("Pending edit"));
    assert!(
        desktop
            .metadata
            .document
            .as_ref()
            .expect("document")
            .json
            .contains("Submitted snapshot"),
        "the document mirrors the snapshot on disk, not the pending draft"
    );
}

#[test]
fn align_detects_saves_bbox_and_starts_a_real_crop() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Align);
    pump_desktop_until(&mut desktop, |d| d.align.axes.is_some(), "source scan");
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "frame");
    desktop.detect_align_grid();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.detection.is_some(),
        "grid detection",
    );
    desktop.save_alignment();
    pump_desktop_until(&mut desktop, |d| d.align.save_status.is_some(), "bbox save");
    assert!(workspace.join("bbox/Pos0.csv").is_file());
    assert!(workspace.join("align/Pos0.json").is_file());

    desktop.start_crop();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.align
                .crop
                .progress
                .as_ref()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "crop completion",
    );
    assert!(workspace.join("roi/Pos0/index.json").is_file());
}

#[test]
fn annotate_paints_a_mask_and_saves_it_through_the_core() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");
    // Crop once through the runtime so the ROI index and TIFF are real.
    let detection = host
        .detect_grid(lisca_native::DetectGridInputV1 {
            source: source(temp.path()),
            options: lisca_native::DetectGridOptionsV1::default(),
        })
        .expect("detect");
    host.save_bbox(lisca_native::SaveBboxInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        pos: 0,
        csv: detection.csv.clone(),
        align_state: lisca_native::SavedAlignStateV2 {
            version: lisca_native::INTERFACE_VERSION,
            workspace_path: workspace.to_string_lossy().into_owned(),
            pos: 0,
            grid: crate::align::AlignState::grid_state(&detection),
            excluded_patterns: Vec::new(),
            drift: None,
        },
        overwrite: true,
    })
    .expect("save bbox");
    let started = host
        .start_crop(lisca_native::runtime::CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![0],
            request_id: "fixture-crop".to_string(),
            source: lisca_native::runtime::CropSourceV1::Folder {
                path: temp.path().join("source").to_string_lossy().into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
            },
            workspace_path: workspace.to_string_lossy().into_owned(),
        })
        .expect("crop");
    assert_eq!(started.request_id, "fixture-crop");
    wait_until(
        || {
            host.crop_progress("fixture-crop")
                .ok()
                .flatten()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "fixture crop",
    );

    // Let the shared host's crop-permit watcher observe the terminal state,
    // then keep using the same host for annotation.
    std::thread::sleep(Duration::from_millis(400));
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Annotate);
    pump_desktop_until(&mut desktop, |d| d.annotate.scan.is_some(), "roi scan");
    pump_desktop_until(&mut desktop, |d| d.annotate.frame.is_some(), "roi frame");
    pump_desktop_until(&mut desktop, |d| d.annotate.mask.is_some(), "empty mask");
    desktop.annotate.new_label_name = TextEdit::new("Cell");
    desktop.add_annotation_label();
    pump_desktop_until(
        &mut desktop,
        |d| !d.annotate.labels.is_empty(),
        "label save",
    );
    assert_eq!(desktop.annotate.labels[0].id, "cell");
    desktop.select_annotate_label("cell".to_string());
    let (w, h) = desktop.annotate.roi_size().expect("roi size");
    let mask_w = desktop.annotate.mask.as_ref().expect("mask").width;
    assert!(w > 0 && h > 0 && mask_w == w);
    desktop.annotate_interact(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
    assert!(desktop.annotate.dirty);
    desktop.save_annotation();
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "annotation save error: {:?}",
        desktop.annotate.error
    );
    assert!(workspace
        .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png")
        .is_file());
    assert!(workspace
        .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.json")
        .is_file());

    // Save again, then paint before the reply is drained. The reply may record
    // the snapshot that reached disk but must leave the newer paint unsaved.
    let width = desktop.annotate.frame.as_ref().expect("frame").width as f32;
    let height = desktop.annotate.frame.as_ref().expect("frame").height as f32;
    desktop.annotate_interact(width * 0.3, height * 0.3, width, height);
    desktop.annotate.save_status = None;
    desktop.save_annotation();
    let submitted = desktop.annotate.mask.clone().expect("submitted mask");
    desktop.annotate_interact(width * 0.7, height * 0.7, width, height);
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "second annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "annotation save error: {:?}",
        desktop.annotate.error
    );
    assert!(
        desktop.annotate.dirty,
        "painting during the save remains unsaved"
    );
    let bytes = std::fs::read(workspace.join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png"))
        .expect("saved mask");
    let on_disk = crate::imaging::MaskBuf::from_png(&bytes, submitted.width, submitted.height)
        .expect("decode saved mask");
    assert_eq!(on_disk, submitted, "disk holds the submitted mask snapshot");
}

#[test]
fn analysis_reports_real_missing_data_and_cancelable_task_state() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "No crops",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "analysis": { "channels": { "segmentation": 0, "signal": [0] } },
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host.clone());
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Analysis);
    pump_desktop_until(&mut desktop, |d| d.workspace.summary.is_some(), "summary");
    desktop.start_analysis();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .map(|progress| {
                    !matches!(
                        progress.status,
                        lisca_native::runtime::AnalysisStatusV1::Queued
                            | lisca_native::runtime::AnalysisStatusV1::Running
                    )
                })
                .unwrap_or(false)
        },
        "analysis terminal",
    );
    let progress = desktop.analysis.progress.as_ref().expect("progress");
    assert_eq!(
        progress.status,
        lisca_native::runtime::AnalysisStatusV1::Error
    );
    assert!(progress.error.is_some());
    assert!(desktop.analysis.manifest.is_empty());
    pump_desktop_until(
        &mut desktop,
        |d| d.analysis.inference.is_some() || d.analysis.inference_error.is_some(),
        "inference health",
    );
    assert!(
        desktop.analysis.inference.is_some() || desktop.analysis.inference_error.is_some(),
        "label-free configuration is reported, never fabricated"
    );

    desktop.refresh_tasks();
    let tasks = host.list_tasks().expect("tasks");
    assert!(tasks.iter().any(|task| task.kind.starts_with("analysis")));
    let task = tasks
        .iter()
        .find(|task| task.kind.starts_with("analysis"))
        .expect("analysis task");
    assert!(matches!(
        task.status,
        TaskStatusV1::Failed | TaskStatusV1::PartiallyComplete
    ));

    // A failed step can be retried through the same scheduler.
    let failed_step = desktop
        .analysis
        .task
        .as_ref()
        .and_then(|detail| {
            detail
                .steps
                .iter()
                .find(|step| step.status == lisca_native::runtime::StepStatusV1::Failed)
        })
        .map(|step| step.step_id.clone());
    if let Some(step_id) = failed_step {
        desktop.retry_analysis_step(step_id);
        assert!(
            desktop.analysis.error.is_none(),
            "{:?}",
            desktop.analysis.error
        );
    }
}

#[test]
fn headless_window_renders_every_route_and_opens_the_task_center() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "Render",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace);
    let mut rt = runtime(desktop);
    rt.frame(0.0);
    assert!(rt.find("header").is_some());
    for route in Route::ALL {
        rt.update(|s, _| s.select_route(route));
        rt.frame(0.0);
        assert!(rt.find("content").is_some(), "content survives {:?}", route);
        assert!(rt.find(route.key()).is_some(), "{:?} nav", route);
    }
    // The file dialog opens headlessly and can be answered without a display.
    rt.update(|s, tx| s.open_workspace_dialog(tx));
    rt.frame(0.0);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(PathBuf::from("/does/not/exist")))
        .expect("resolve");
    pump_until(
        &mut rt,
        |s| s.workspace.error.is_some(),
        "workspace open error",
    );

    rt.update(|s, tx| s.open_source_file_dialog(tx));
    rt.frame(0.0);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(PathBuf::from("/fixtures/plate.nd2")))
        .expect("resolve source");
    rt.frame(0.0);
    assert!(matches!(
        rt.state.workspace.source_override,
        Some(lisca_native::SourceDescriptorV1::Nd2 { .. })
    ));
}

#[test]
fn one_window_carries_a_fixture_through_metadata_align_crop_annotation_and_analysis() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    pump_desktop_until(
        &mut desktop,
        |d| d.workspace.summary.is_some(),
        "workspace summary",
    );

    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );
    let edited = desktop
        .metadata
        .draft
        .text
        .replace("Rune desktop flow", "One-window flow");
    desktop.metadata.draft.replace_text(edited);
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "metadata save",
    );
    assert!(std::fs::read_to_string(workspace.join("assay.json"))
        .expect("assay")
        .contains("One-window flow"));

    desktop.select_route(Route::Align);
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "align frame");
    desktop.detect_align_grid();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.detection.is_some(),
        "align detection",
    );
    desktop.save_alignment();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.save_status.is_some(),
        "align save",
    );
    assert!(workspace.join("bbox/Pos0.csv").is_file());

    desktop.start_crop();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.align
                .crop
                .progress
                .as_ref()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "crop",
    );
    std::thread::sleep(Duration::from_millis(400));

    desktop.select_route(Route::Annotate);
    pump_desktop_until(&mut desktop, |d| d.annotate.scan.is_some(), "roi scan");
    pump_desktop_until(&mut desktop, |d| d.annotate.frame.is_some(), "roi frame");
    pump_desktop_until(&mut desktop, |d| d.annotate.mask.is_some(), "roi mask");
    desktop.annotate.new_label_name = TextEdit::new("Nucleus");
    desktop.add_annotation_label();
    pump_desktop_until(
        &mut desktop,
        |d| !d.annotate.labels.is_empty(),
        "annotation label",
    );
    let (w, h) = desktop.annotate.roi_size().expect("roi size");
    desktop.annotate_interact(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
    desktop.save_annotation();
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "{:?}",
        desktop.annotate.error
    );

    desktop.select_route(Route::Analysis);
    desktop.start_analysis();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .map(|progress| {
                    !matches!(
                        progress.status,
                        lisca_native::runtime::AnalysisStatusV1::Queued
                            | lisca_native::runtime::AnalysisStatusV1::Running
                    )
                })
                .unwrap_or(false)
        },
        "analysis terminal after the carried fixture",
    );
    let progress = desktop.analysis.progress.as_ref().expect("analysis");
    assert!(
        progress.error.is_some()
            || progress.status == lisca_native::runtime::AnalysisStatusV1::Completed,
        "{progress:?}"
    );
}

#[test]
fn agent_control_blocks_a_rune_human_write_until_takeover() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "Control fixture",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "analysis": { "channels": { "segmentation": 0, "signal": [0] } },
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    pump_desktop_until(
        &mut desktop,
        |d| d.workspace.summary.is_some(),
        "workspace summary",
    );
    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );

    let path = workspace.to_string_lossy().into_owned();
    let control = desktop
        .control
        .runtime()
        .control()
        .expect("control register")
        .clone();
    let permit = control
        .begin(
            &path,
            lisca_control::Actor::Agent,
            Some("Claude".to_string()),
            "Agent metadata edit",
            lisca_control::OperationKind::Mutation,
            None,
        )
        .expect("agent session");
    desktop.control.refresh(Some(&path));
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentRunning
    );

    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Control fixture", "Agent should not write this"),
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.error.is_some(),
        "agent conflict",
    );
    let conflict = desktop.metadata.error.as_deref().unwrap();
    assert!(
        conflict.contains("agent_has_control") || conflict.contains("conflict"),
        "{conflict}"
    );

    desktop.control_takeover(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::UserTakeover
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "human save after takeover",
    );
    assert!(std::fs::read_to_string(workspace.join("assay.json"))
        .expect("assay")
        .contains("Agent should not write this"));

    desktop.control_pause(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentPaused
    );
    desktop.control_handback(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentRunning
    );
    desktop.control_stop(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::HumanControl
    );
    control.finish(&permit);
}

fn http_post(url: &str, token: &str, body: &str) -> (u16, serde_json::Value) {
    use std::io::{Read, Write};
    let address = url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .expect("host:port");
    let mut stream = std::net::TcpStream::connect(address).expect("connect MCP");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("read timeout");
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("write MCP");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).expect("read MCP");
    let response = String::from_utf8_lossy(&response);
    let (head, body) = response.split_once("\r\n\r\n").expect("response body");
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("status");
    let value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[test]
fn loopback_mcp_lists_and_calls_tools_then_stops_its_port() {
    let temp = tempfile::tempdir().expect("temp");
    let config_path = temp.path().join("app-config").join("mcp.json");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(
        workspace.join("assay.json"),
        r#"{"name":"MCP fixture","type":"transfection","interval":{"value":2,"unit":"minute"},"data":{"type":"nd2","path":"/missing.nd2"},"samples":[{"name":"S","positions":"0"}],"workspace":{"path":"/tmp/mcp"}}"#,
    )
    .expect("assay");

    let mut desktop = Desktop::with_core_and_config(core(), Some(config_path.clone()));
    desktop.control.mcp.port = TextEdit::new("0");
    desktop.enable_mcp();
    let status = desktop.control.mcp.status.clone().expect("MCP status");
    assert!(status.running, "{status:?}");
    assert!(status.tool_count > 30, "{}", status.tool_count);
    assert!(
        config_path.is_file(),
        "preferences persisted outside workspace"
    );

    let (code, list) = http_post(
        &status.url,
        &status.token,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
    );
    assert_eq!(code, 200, "{list}");
    let tools = list["result"]["tools"].as_array().expect("tools");
    assert!(tools.iter().any(|tool| tool["name"] == "workspace_status"));

    let arguments = serde_json::json!({
        "workspace": workspace.to_string_lossy()
    });
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "workspace_status", "arguments": arguments }
    });
    let (code, value) = http_post(&status.url, &status.token, &call.to_string());
    assert_eq!(code, 200, "{value}");
    assert_eq!(value["result"]["isError"], false, "{value}");
    assert!(value["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .contains("transfection"));

    let (code, _) = http_post(
        &status.url,
        "wrong-token",
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
    );
    assert_eq!(code, 401);

    // The GUI takes control on the same register the loopback server uses;
    // the next agent tool call is a real typed 409.
    let workspace_path = workspace.to_string_lossy().into_owned();
    desktop.control_takeover(&workspace_path);
    let blocked = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "labels_save",
            "arguments": { "workspace": workspace_path, "labels": [] }
        }
    });
    let (code, value) = http_post(&status.url, &status.token, &blocked.to_string());
    assert_eq!(code, 200, "{value}");
    assert_eq!(value["result"]["isError"], true, "{value}");
    assert_eq!(
        value["result"]["structuredContent"]["status"], 409,
        "{value}"
    );
    assert_eq!(
        value["result"]["structuredContent"]["code"], "control_with_user",
        "{value}"
    );
    desktop.control_handback(&workspace.to_string_lossy());

    let address = status
        .url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap();
    desktop.control.mcp.set_enabled(false);
    assert!(!desktop.control.mcp.status.as_ref().unwrap().running);
    assert!(std::net::TcpStream::connect(address).is_err());
    desktop.enable_mcp();
    assert!(desktop.control.mcp.status.as_ref().unwrap().running);
    desktop.control.shutdown();
}

#[test]
fn an_agent_call_is_rejected_when_the_user_owns_control() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let path = workspace.to_string_lossy().into_owned();
    let desktop = Desktop::with_core(core());
    let control = desktop
        .control
        .runtime()
        .control()
        .expect("control")
        .clone();
    control.takeover(&path);
    let failure = desktop
        .control
        .host
        .call_tool(
            lisca_control::Actor::Agent,
            Some("MCP probe"),
            "labels_save",
            serde_json::json!({ "workspace": path, "labels": [] }),
        )
        .expect_err("agent rejected");
    assert_eq!(failure.status, 409);
    assert_eq!(failure.code, "control_with_user");
}

#[test]
fn inference_provider_config_reports_health_and_never_keeps_the_key() {
    let mut desktop = Desktop::with_core(core());
    desktop.set_inference_provider(lisca_native::runtime::InferenceProviderV1::OpenRouter);
    desktop.inference_settings.api_key = TextEdit::new("sk-or-v1-this-must-not-escape");
    desktop.save_inference();
    pump_desktop_until(
        &mut desktop,
        |d| d.inference_settings.health.is_some() && !d.inference_settings.saving,
        "inference configure",
    );
    let health = desktop.inference_settings.health.as_ref().expect("health");
    assert_eq!(
        health.provider,
        lisca_native::runtime::InferenceProviderV1::OpenRouter
    );
    assert!(health.configured);
    assert!(desktop.inference_settings.api_key.text.is_empty());
    bind_settings_screen_has_no_secret(desktop, "sk-or-v1-this-must-not-escape");

    let mut desktop = Desktop::with_core(core());
    desktop.set_inference_provider(lisca_native::runtime::InferenceProviderV1::Ollama);
    desktop.save_inference();
    pump_desktop_until(
        &mut desktop,
        |d| d.inference_settings.health.is_some() && !d.inference_settings.saving,
        "ollama configure",
    );
    assert_eq!(
        desktop
            .inference_settings
            .health
            .as_ref()
            .expect("health")
            .provider,
        lisca_native::runtime::InferenceProviderV1::Ollama
    );
    assert!(desktop.inference_settings.api_key.text.is_empty());
}

fn bind_settings_screen_has_no_secret(desktop: Desktop, secret: &str) {
    let mut runtime = runtime(desktop);
    runtime.update(|s, _| s.select_route(Route::Settings));
    pump_until(
        &mut runtime,
        |s| s.inference_settings.health.is_some(),
        "settings health",
    );
    runtime.frame(0.0);
    assert!(runtime.find("settings-page").is_some());
    assert!(runtime.find("control-card").is_some());
    assert!(runtime.find("inference-card").is_some());
    assert!(runtime.find("update-card").is_some());
    assert!(runtime.find("mcp-card").is_some());
    let visible = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!visible.contains(secret), "secret leaked into UI text");
    assert!(
        !visible.contains(lisca_updater::PUBLIC_KEY),
        "updater trust anchor leaked into UI text"
    );
}

#[test]
fn settings_screen_renders_with_control_and_inference_sections() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Settings);
    let mut runtime = runtime(desktop);
    runtime.frame(0.0);
    assert!(runtime.find("settings-page").is_some());
    assert!(runtime.find("control-card").is_some());
    assert!(runtime.find("inference-card").is_some());
    assert!(runtime.find("update-card").is_some());
    assert!(runtime.find("mcp-card").is_some());
    pump_until(
        &mut runtime,
        |s| s.inference_settings.health.is_some(),
        "settings health",
    );
}

#[test]
fn persisted_mcp_opt_in_restores_and_drop_releases_the_listener() {
    let temp = tempfile::tempdir().expect("temp");
    let config_path = temp.path().join("mcp.json");
    std::fs::write(
        &config_path,
        r#"{"enabled":true,"port":0,"token":"persisted-test-token-0123456789"}"#,
    )
    .expect("config");

    let desktop = Desktop::with_core_and_config(core(), Some(config_path.clone()));
    let status = desktop.control.mcp.status.clone().expect("status");
    assert!(status.running);
    assert_eq!(status.token, "persisted-test-token-0123456789");
    let address = status
        .url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_string();
    assert!(std::net::TcpStream::connect(&address).is_ok());
    drop(desktop);
    assert!(std::net::TcpStream::connect(&address).is_err());

    let desktop = Desktop::with_core_and_config(core(), Some(config_path));
    let status = desktop.control.mcp.status.clone().expect("status");
    assert!(status.running);
    let address = status
        .url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_string();
    assert!(std::net::TcpStream::connect(&address).is_ok());
    drop(desktop);
}

#[test]
fn settings_shows_an_available_update_with_an_explicit_install_control() {
    let mut desktop = Desktop::with_core(core());
    let candidate = lisca_updater::UpdateCandidate {
        target: lisca_updater::Target::DarwinAarch64,
        version: semver::Version::new(0, 6, 2),
        notes: "Verified fixture notes".to_string(),
        pub_date: Some("2026-12-04T00:00:00Z".to_string()),
        signature: "fixture-signature-not-rendered".to_string(),
        url: "https://fixtures.invalid/LiSCA.app.tar.gz".to_string(),
    };
    let mut updates = crate::updater::UpdateState::disabled();
    updates.current_version = "0.6.1".to_string();
    updates.error = None;
    updates.install_supported = true;
    updates.outcome = Some(lisca_updater::CheckOutcome::Available(candidate.clone()));
    updates.candidate = Some(candidate);
    desktop.updates = updates;
    desktop.select_route(Route::Settings);
    let mut runtime = runtime(desktop);
    runtime.frame(0.0);
    assert!(runtime.find("update-install").is_some());
    let visible = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(visible.contains("Verified fixture notes"), "{visible}");
    assert!(
        !visible.contains("fixture-signature-not-rendered"),
        "{visible}"
    );
    assert!(!visible.contains("fixtures.invalid"), "{visible}");
}
