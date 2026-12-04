//! Direct-Rust checks for the shared runtime host: one owned executor, real
//! crop work, task listing/progress, and shared `Arc` identity. No NAPI.

use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use image::{GrayImage, Luma};
use lisca_native::runtime::{
    CropRequestV1, CropSourceV1, CropStatusV1, SchedulerConfig, TaskStatusV1,
};
use lisca_native::{NativeInterface, NativeRuntime};

fn write_source(root: &std::path::Path) {
    let dir = root.join("source").join("Pos0");
    fs::create_dir_all(&dir).expect("source");
    GrayImage::from_pixel(4, 4, Luma([180]))
        .save(dir.join("img_0_0_0.png"))
        .expect("frame");
}

#[test]
fn shared_host_lists_and_runs_a_real_crop_task() {
    let shared = NativeRuntime::shared();
    let again = NativeRuntime::shared();
    assert!(Arc::ptr_eq(&shared, &again), "one shared host per process");
    let host = shared
        .runtime_host()
        .expect("runtime host attached")
        .clone();
    let cloned = shared
        .runtime_host()
        .expect("runtime host attached")
        .clone();
    assert!(
        Arc::ptr_eq(&host, &cloned),
        "clone shares the executor/host"
    );

    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    write_source(temp.path());
    fs::write(workspace.join("bbox/Pos0.csv"), "roi,x,y,w,h\n0,0,0,2,2\n").expect("bbox");

    let request = CropRequestV1 {
        output_format: None,
        overwrite: true,
        positions: vec![0],
        request_id: "runtime-crop-1".to_string(),
        source: CropSourceV1::Folder {
            path: temp.path().join("source").to_string_lossy().into_owned(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_{t}_{c}_{z}.png".to_string(),
        },
        workspace_path: workspace.to_string_lossy().into_owned(),
    };

    let started = shared.start_crop(request).expect("start crop");
    assert_eq!(started.request_id, "runtime-crop-1");

    let tasks = shared.list_tasks().expect("task list");
    assert!(tasks.iter().any(|task| task.kind == "crop-roi"));
    let task = tasks
        .iter()
        .find(|task| task.kind == "crop-roi")
        .expect("crop task");
    let detail = shared.task(&task.task_id).expect("task detail");
    assert!(detail
        .steps
        .iter()
        .any(|step| step.step_kind == "crop-roi/Pos0"));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let progress = shared
            .crop_progress("runtime-crop-1")
            .expect("progress")
            .expect("crop record");
        if matches!(
            progress.status,
            CropStatusV1::Completed | CropStatusV1::Error | CropStatusV1::Cancelled
        ) {
            assert_eq!(progress.status, CropStatusV1::Completed, "{progress:?}");
            assert_eq!(progress.completed_positions, 1);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "crop did not finish: {progress:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(workspace.join("roi/Pos0/index.json").is_file());

    let tasks = shared.list_tasks().expect("task list after");
    let crop = tasks
        .iter()
        .find(|task| task.kind == "crop-roi")
        .expect("crop task after");
    assert_eq!(crop.status, TaskStatusV1::Completed);

    // Cancelling a completed task is a typed task-command conflict, not a panic.
    let error = shared
        .cancel_task(&crop.task_id)
        .expect_err("terminal cancel");
    assert_eq!(error.code(), lisca_native::NativeErrorCode::Conflict);
}

#[test]
fn runtime_host_config_is_explicit_and_independent_from_napi() {
    let host = NativeRuntime::try_with_config(SchedulerConfig {
        capacity: 1,
        history_cap: 4,
    })
    .expect("host");
    assert!(host.list_tasks().expect("tasks").is_empty());
    let runtime = host.runtime_host().expect("host attached");
    assert!(runtime
        .list_tasks()
        .expect("direct runtime list")
        .is_empty());
}
