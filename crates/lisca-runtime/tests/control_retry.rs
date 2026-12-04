//! Retry authority is one atomic generation across the terminal boundary.
//!
//! A retry takes a fresh permit generation before the scheduler reactivates the
//! task, even when the task is still running at inspection time. The stale
//! start watcher therefore cannot release the retry generation.
#![cfg(unix)]

use std::{
    fs,
    time::{Duration, Instant},
};

use image::{GrayImage, Luma};
use lisca_runtime::{
    control::{Actor, ControlError, OperationKind},
    CropRequestV1, CropSourceV1, CropStatusV1, NativeRuntime, SchedulerConfig, StepStatusV1,
    TaskStatusV1,
};

const WAIT: Duration = Duration::from_secs(30);

fn fixture(positions: u32, invalid: &[u32]) -> (tempfile::TempDir, String, CropSourceV1) {
    let root = tempfile::tempdir().expect("temp");
    let workspace = root.path().join("workspace");
    let source = root.path().join("source");
    fs::create_dir_all(workspace.join("bbox")).expect("bbox dir");
    for pos in 1..=positions {
        let dir = source.join(format!("Pos{pos}"));
        fs::create_dir_all(&dir).expect("source position");
        GrayImage::from_pixel(32, 32, Luma([pos as u8]))
            .save(dir.join("img_0_0_0.png"))
            .expect("frame");
        let row = if invalid.contains(&pos) {
            // Outside the 32x32 frame: this position fails.
            "roi,x,y,w,h\n1,30,30,8,8\n"
        } else {
            "roi,x,y,w,h\n1,0,0,4,4\n"
        };
        fs::write(workspace.join(format!("bbox/Pos{pos}.csv")), row).expect("bbox");
    }
    (
        root,
        workspace.to_string_lossy().into_owned(),
        CropSourceV1::Folder {
            path: source.to_string_lossy().into_owned(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_{t}_{c}_{z}".to_string(),
        },
    )
}

fn crop_request(
    workspace: &str,
    source: &CropSourceV1,
    request_id: &str,
    positions: u32,
) -> CropRequestV1 {
    CropRequestV1 {
        output_format: None,
        overwrite: true,
        positions: (1..=positions).collect(),
        request_id: request_id.to_string(),
        source: source.clone(),
        workspace_path: workspace.to_string(),
    }
}

fn runtime() -> NativeRuntime {
    NativeRuntime::host(SchedulerConfig {
        capacity: 1,
        history_cap: 64,
    })
    .expect("runtime host")
}

fn wait_crop(runtime: &NativeRuntime, request_id: &str) -> CropStatusV1 {
    let deadline = Instant::now() + WAIT;
    loop {
        let progress = runtime
            .crop_progress(request_id)
            .expect("progress")
            .expect("crop record");
        if progress.status.is_terminal() {
            return progress.status;
        }
        assert!(Instant::now() < deadline, "crop did not finish");
        std::thread::yield_now();
    }
}

/// Wait until the crop has at least one failed step but still has live work.
fn wait_failed_and_live(runtime: &NativeRuntime, request_id: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let task = runtime
            .list_tasks()
            .expect("tasks")
            .into_iter()
            .find(|task| task.kind == "crop-roi")
            .expect("crop task");
        if !task.status.is_terminal() {
            let detail = runtime.task(&task.task_id).expect("detail");
            if let Some(step) = detail
                .steps
                .iter()
                .find(|step| step.status == StepStatusV1::Failed)
            {
                assert!(runtime
                    .crop_progress(request_id)
                    .expect("progress")
                    .is_some());
                return step.step_id.clone();
            }
        }
        assert!(Instant::now() < deadline, "no failed/live crop window");
        std::thread::yield_now();
    }
}

fn fix_pos1_bbox(workspace: &str) {
    let path = std::path::Path::new(workspace).join("bbox/Pos1.csv");
    let tmp = path.with_extension("csv.tmp");
    fs::write(&tmp, "roi,x,y,w,h\n1,0,0,4,4\n").expect("write fixed bbox");
    fs::rename(&tmp, &path).expect("replace bbox atomically");
}
fn assert_competing_writer_blocked(runtime: &NativeRuntime, workspace: &str) {
    assert!(matches!(
        runtime.control().begin(
            workspace,
            Actor::Human,
            None,
            "competing metadata",
            OperationKind::Mutation,
            None,
        ),
        Err(ControlError::WorkspaceBusy(_))
    ));
}

fn assert_writer_admitted(runtime: &NativeRuntime, workspace: &str) {
    let permit = runtime
        .control()
        .begin(
            workspace,
            Actor::Human,
            None,
            "post-retry metadata",
            OperationKind::Mutation,
            None,
        )
        .expect("retry terminal releases the workspace");
    runtime.control().finish(&permit);
}

#[test]
fn crop_retry_position_as_holds_a_new_generation_until_terminal() {
    let (_root, workspace, source) = fixture(24, &[1]);
    let runtime = runtime();
    let request_id = "crop-retry-live";
    runtime
        .start_crop_blocking(crop_request(&workspace, &source, request_id, 24))
        .expect("crop start");
    let _failed_step = wait_failed_and_live(&runtime, request_id);
    fix_pos1_bbox(&workspace);

    // The task is still running; retry has to supersede the start generation
    // atomically instead of assuming the existing permit covers an unknown
    // terminal crossing.
    runtime
        .retry_crop_position_as(Actor::Human, None, request_id, 1)
        .expect("retry accepted")
        .expect("crop progress");
    assert_competing_writer_blocked(&runtime, &workspace);

    assert_eq!(wait_crop(&runtime, request_id), CropStatusV1::Completed);
    assert_writer_admitted(&runtime, &workspace);
    let progress = runtime
        .crop_progress(request_id)
        .expect("progress")
        .expect("record");
    assert_eq!(progress.completed_positions, 24);
}

#[test]
fn generic_retry_step_as_holds_a_new_generation_until_terminal() {
    let (_root, workspace, source) = fixture(16, &[1]);
    let runtime = runtime();
    let request_id = "step-retry-live";
    runtime
        .start_crop_blocking(crop_request(&workspace, &source, request_id, 16))
        .expect("crop start");
    let failed_step = wait_failed_and_live(&runtime, request_id);
    fix_pos1_bbox(&workspace);

    runtime
        .retry_step_as(Actor::Human, None, &failed_step)
        .expect("generic retry accepted");
    assert_competing_writer_blocked(&runtime, &workspace);

    let final_status = wait_crop(&runtime, request_id);
    if final_status != CropStatusV1::Completed {
        let task = runtime
            .list_tasks()
            .expect("tasks")
            .into_iter()
            .find(|task| task.kind == "crop-roi")
            .expect("crop task");
        let detail = runtime.task(&task.task_id).expect("detail");
        panic!(
            "final {final_status:?}: {:?}",
            detail
                .steps
                .iter()
                .map(|step| (
                    step.step_kind.clone(),
                    step.status,
                    step.attempts.last().and_then(|a| a.error.clone())
                ))
                .collect::<Vec<_>>()
        );
    }
    assert_writer_admitted(&runtime, &workspace);
    // The sibling positions kept their outputs and attempt history is not
    // rewritten for the untouched positions.
    assert!(std::path::Path::new(&workspace)
        .join("roi/Pos2/index.json")
        .is_file());
    let detail = runtime
        .task(&runtime.list_tasks().expect("tasks")[0].task_id)
        .unwrap();
    let failed = detail
        .steps
        .iter()
        .find(|step| step.step_id == failed_step)
        .expect("retried step");
    assert_eq!(failed.attempts.len(), 2);
    assert_eq!(failed.status, StepStatusV1::Completed);
    assert!(detail.task.status == TaskStatusV1::Completed);
}
