//! Terminal task release must be visible to the next admission immediately.
//!
//! A crop/analysis permit is held until the scheduler publishes the task's
//! terminal state. These tests poll a terminal state and then attempt a
//! mutation with no sleep, proving admission reconciles the permit itself
//! instead of waiting for a later control-watch tick.

use std::{
    fs,
    time::{Duration, Instant},
};

use image::{GrayImage, Luma};
use lisca_runtime::{
    control::{Actor, ControlError, OperationKind},
    AnalysisStartRequestV1, AnalysisStatusV1, CropRequestV1, CropSourceV1, CropStatusV1,
    NativeRuntime, SchedulerConfig, StepSpec, TaskSpec, TaskStatusV1,
};

const WAIT: Duration = Duration::from_secs(20);

fn crop_fixture(valid: bool) -> (tempfile::TempDir, String, CropSourceV1) {
    let root = tempfile::tempdir().expect("temp");
    let workspace = root.path().join("workspace");
    let source = root.path().join("source");
    fs::create_dir_all(workspace.join("bbox")).expect("bbox dir");
    fs::create_dir_all(source.join("Pos1")).expect("source position");
    GrayImage::from_pixel(4, 4, Luma([7]))
        .save(source.join("Pos1/img_0_0_0.png"))
        .expect("frame");
    let bbox = if valid {
        "roi,x,y,w,h\n1,0,0,2,2\n"
    } else {
        // Outside the 4x4 frame: the position step fails.
        "roi,x,y,w,h\n1,3,3,4,4\n"
    };
    fs::write(workspace.join("bbox/Pos1.csv"), bbox).expect("bbox");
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

fn crop_request(workspace: &str, source: &CropSourceV1, request_id: &str) -> CropRequestV1 {
    CropRequestV1 {
        output_format: None,
        overwrite: true,
        positions: vec![1],
        request_id: request_id.to_string(),
        source: source.clone(),
        workspace_path: workspace.to_string(),
    }
}

fn wait_crop(runtime: &NativeRuntime, request_id: &str) -> CropStatusV1 {
    let deadline = Instant::now() + WAIT;
    loop {
        let progress = runtime
            .crop_progress(request_id)
            .expect("crop progress")
            .expect("crop record");
        if progress.status.is_terminal() {
            return progress.status;
        }
        assert!(Instant::now() < deadline, "crop did not finish");
        std::thread::yield_now();
    }
}

fn wait_analysis(runtime: &NativeRuntime, request_id: &str) -> AnalysisStatusV1 {
    let deadline = Instant::now() + WAIT;
    loop {
        let progress = runtime
            .analysis_progress(request_id)
            .expect("analysis progress")
            .expect("analysis record");
        if progress.status.is_terminal() {
            return progress.status;
        }
        assert!(Instant::now() < deadline, "analysis did not finish");
        std::thread::yield_now();
    }
}

fn assert_mutation_admitted(runtime: &NativeRuntime, workspace: &str) {
    let permit = runtime
        .control()
        .begin(
            workspace,
            Actor::Human,
            None,
            "post-terminal mutation",
            OperationKind::Mutation,
            None,
        )
        .expect("a terminal task must not hold the workspace");
    runtime.control().finish(&permit);
}

fn hold_capacity(runtime: &NativeRuntime) -> String {
    let detail = runtime
        .scheduler()
        .submit(TaskSpec::new(
            "test-blocker",
            "/tmp/lisca-control-blocker",
            false,
            vec![StepSpec::new("hold", 1, |context| async move {
                loop {
                    context.checkpoint()?;
                    tokio::task::yield_now().await;
                }
            })],
        ))
        .expect("blocker task");
    let task_id = detail.task.task_id;
    let deadline = Instant::now() + WAIT;
    loop {
        let status = runtime.task(&task_id).expect("blocker").task.status;
        if status == TaskStatusV1::Running {
            return task_id;
        }
        assert!(Instant::now() < deadline, "blocker did not start");
        std::thread::yield_now();
    }
}

fn release_task(runtime: &NativeRuntime, task_id: &str) {
    let _ = runtime.cancel_task(task_id);
    let deadline = Instant::now() + WAIT;
    loop {
        let status = runtime.task(task_id).expect("task").task.status;
        if status.is_terminal() {
            return;
        }
        assert!(Instant::now() < deadline, "task did not cancel");
        std::thread::yield_now();
    }
}

fn analysis_workspace(interval: u32) -> (tempfile::TempDir, String, AnalysisStartRequestV1) {
    let root = tempfile::tempdir().expect("temp");
    let workspace = root.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let assay = format!(
        r#"{{
            "type": "lnp-binding",
            "name": "Graph fixture",
            "workspace": {{ "path": "" }},
            "data": {{ "type": "folder", "path": "", "template": {{ "subfolder": "", "filename": "" }} }},
            "interval": {{ "value": {interval}, "unit": "minute" }},
            "samples": [{{ "name": "sample", "positions": "0,1" }}],
            "analysis": {{ "channels": {{ "segmentation": 0, "signal": [1] }} }}
        }}"#
    );
    fs::write(workspace.join("assay.json"), assay).expect("assay");
    let workspace = workspace.to_string_lossy().into_owned();
    let request = AnalysisStartRequestV1 {
        request_id: "analysis-fixture".to_string(),
        workspace_path: workspace.clone(),
    };
    (root, workspace, request)
}

#[test]
fn terminal_crop_and_analysis_release_the_workspace_without_a_sleep() {
    let runtime = NativeRuntime::host(SchedulerConfig {
        capacity: 1,
        history_cap: 100,
    })
    .expect("runtime host");
    let other = tempfile::tempdir().expect("other workspace");
    let other_workspace = other.path().to_string_lossy().into_owned();

    for round in 0..3 {
        // 1. Successful crop.
        let (_root, workspace, source) = crop_fixture(true);
        let request_id = format!("success-{round}");
        runtime
            .start_crop_blocking(crop_request(&workspace, &source, &request_id))
            .expect("crop start");
        assert_eq!(wait_crop(&runtime, &request_id), CropStatusV1::Completed);
        assert_mutation_admitted(&runtime, &workspace);
        assert!(runtime.control().status(&workspace).operation.is_none());

        // 2. Failed crop.
        let (_root, workspace, source) = crop_fixture(false);
        let request_id = format!("failure-{round}");
        runtime
            .start_crop_blocking(crop_request(&workspace, &source, &request_id))
            .expect("crop start");
        assert_eq!(wait_crop(&runtime, &request_id), CropStatusV1::Error);
        assert_mutation_admitted(&runtime, &workspace);

        // 3. Cancelled crop. A blocker keeps its steps queued so cancellation
        //    is deterministic and terminal immediately.
        let blocker = hold_capacity(&runtime);
        let (_root, workspace, source) = crop_fixture(true);
        let request_id = format!("cancel-{round}");
        runtime
            .start_crop_blocking(crop_request(&workspace, &source, &request_id))
            .expect("crop start");
        // While the crop is live the same workspace is busy, a different one
        // is independent, and readers still work.
        assert!(matches!(
            runtime.control().begin(
                &workspace,
                Actor::Human,
                None,
                "probe",
                OperationKind::Mutation,
                None,
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));
        assert!(runtime.crop_progress(&request_id).unwrap().is_some());
        let independent = runtime
            .control()
            .begin(
                &other_workspace,
                Actor::Human,
                None,
                "independent",
                OperationKind::Mutation,
                None,
            )
            .expect("separate workspace is independent");
        runtime.control().finish(&independent);
        runtime.cancel_crop(&request_id).expect("cancel crop");
        assert_eq!(wait_crop(&runtime, &request_id), CropStatusV1::Cancelled);
        assert_mutation_admitted(&runtime, &workspace);
        release_task(&runtime, &blocker);

        // 4. Analysis whose task fails after submission.
        let (_root, workspace, _request) = analysis_workspace(0);
        let request_id = format!("analysis-failure-{round}");
        runtime
            .start_analysis_blocking(AnalysisStartRequestV1 {
                request_id: request_id.clone(),
                workspace_path: workspace.clone(),
            })
            .expect("analysis start");
        assert_eq!(
            wait_analysis(&runtime, &request_id),
            AnalysisStatusV1::Error
        );
        assert_mutation_admitted(&runtime, &workspace);
        assert!(runtime.control().status(&workspace).operation.is_none());

        // 5. Cancelled analysis, again with a blocker keeping its steps queued.
        let blocker = hold_capacity(&runtime);
        let (_root, workspace, _request) = analysis_workspace(1);
        let request_id = format!("analysis-cancel-{round}");
        runtime
            .start_analysis_blocking(AnalysisStartRequestV1 {
                request_id: request_id.clone(),
                workspace_path: workspace.clone(),
            })
            .expect("analysis start");
        runtime
            .cancel_analysis(&request_id)
            .expect("cancel analysis");
        assert_eq!(
            wait_analysis(&runtime, &request_id),
            AnalysisStatusV1::Error
        );
        assert_mutation_admitted(&runtime, &workspace);
        release_task(&runtime, &blocker);
    }
}
