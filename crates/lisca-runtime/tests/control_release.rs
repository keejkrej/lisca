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

fn analysis_host() -> NativeRuntime {
    NativeRuntime::host(SchedulerConfig {
        capacity: 1,
        history_cap: 10,
    })
    .unwrap()
}

fn assert_incomplete(runtime: &NativeRuntime, workspace: &str) {
    let latest = runtime.analysis_latest(workspace).unwrap().unwrap();
    assert_eq!(latest.status, AnalysisStatusV1::Error);
    assert!(latest.result_files.is_empty());
    assert!(runtime.analysis_results(workspace).unwrap().is_none());
    assert!(runtime.analysis_manifest(workspace).unwrap().is_empty());
}

#[test]
fn failed_analysis_never_republishes_prior_files_after_dismiss_or_restart() {
    let runtime = analysis_host();
    let (_root, workspace, request) = analysis_workspace(0);
    let results = std::path::Path::new(&workspace).join("results");
    assert!(runtime.analysis_latest(&workspace).unwrap().is_none());
    fs::create_dir(&results).unwrap();
    fs::write(results.join("old.png"), b"legacy").unwrap();
    assert_eq!(
        runtime.analysis_latest(&workspace).unwrap().unwrap().status,
        AnalysisStatusV1::Completed
    );
    runtime.start_analysis_blocking(request.clone()).unwrap();
    assert_eq!(
        wait_analysis(&runtime, &request.request_id),
        AnalysisStatusV1::Error
    );
    assert_incomplete(&analysis_host(), &workspace);
    runtime
        .dismiss_task(&runtime.list_tasks().unwrap()[0].task_id)
        .unwrap();
    assert_incomplete(&runtime, &workspace);
    assert_eq!(fs::read(results.join("old.png")).unwrap(), b"legacy");
}

#[test]
fn concurrent_analysis_and_cancel_leave_files_unpublished() {
    let runtime = analysis_host();
    let observer = analysis_host();
    let (_root, workspace, request) = analysis_workspace(1);
    let results = std::path::Path::new(&workspace).join("results");
    fs::create_dir(&results).unwrap();
    fs::write(results.join("old.png"), b"original").unwrap();
    let blocker = hold_capacity(&runtime);
    runtime.start_analysis_blocking(request.clone()).unwrap();
    let mut other = request.clone();
    other.request_id = "another-host".to_string();
    assert!(observer.start_analysis_blocking(other).is_err());
    assert_incomplete(&observer, &workspace);
    runtime.cancel_analysis(&request.request_id).unwrap();
    assert_eq!(
        wait_analysis(&runtime, &request.request_id),
        AnalysisStatusV1::Error
    );
    release_task(&runtime, &blocker);
    assert_incomplete(&analysis_host(), &workspace);
    assert_eq!(fs::read(results.join("old.png")).unwrap(), b"original");
}

#[test]
fn dismiss_success_and_retry_an_older_failure_use_the_latest_attempt() {
    let runtime = analysis_host();
    let (_root, workspace, request) = analysis_workspace(0);
    runtime.start_analysis_blocking(request.clone()).unwrap();
    assert_eq!(
        wait_analysis(&runtime, &request.request_id),
        AnalysisStatusV1::Error
    );
    let failed = runtime
        .task(&runtime.list_tasks().unwrap()[0].task_id)
        .unwrap();

    // Generate a genuine second, successful analysis in this same workspace.
    let (source_root, _, source) = crop_fixture(true);
    let root = std::path::Path::new(&workspace);
    fs::create_dir(root.join("bbox")).unwrap();
    fs::write(root.join("bbox/Pos1.csv"), "roi,x,y,w,h\n0,0,0,4,4\n").unwrap();
    for time in 0..6 {
        for channel in 0..2 {
            GrayImage::from_fn(4, 4, |x, _| {
                Luma([if x < 2 { 2 } else { 20 + time * 30 + channel }])
            })
            .save(
                source_root
                    .path()
                    .join(format!("source/Pos1/img_{time}_{channel}_0.png")),
            )
            .unwrap();
        }
    }
    runtime
        .start_crop_blocking(crop_request(&workspace, &source, "crop-B"))
        .unwrap();
    assert_eq!(wait_crop(&runtime, "crop-B"), CropStatusV1::Completed);
    let assay_path = root.join("assay.json");
    let mut assay: serde_json::Value =
        serde_json::from_slice(&fs::read(&assay_path).unwrap()).unwrap();
    assay["type"] = "transfection".into();
    assay["interval"]["value"] = 10.into();
    assay["positionIndexVersion"] = 1.into();
    assay["data"]["template"] =
        serde_json::json!({"subfolder":"Pos{p}","filename":"img_{t}_{c}_{z}"});
    assay["data"]["path"] = source_root
        .path()
        .join("source")
        .to_string_lossy()
        .to_string()
        .into();
    assay["samples"][0]["positions"] = "0".into();
    assay["analysis"]["skipSegment"] = true.into();
    fs::write(assay_path, assay.to_string()).unwrap();
    let retired = root.join("results/Retired/traces.png");
    fs::create_dir_all(retired.parent().unwrap()).unwrap();
    GrayImage::from_pixel(1, 1, Luma([20]))
        .save(&retired)
        .unwrap();
    let legacy_bytes = fs::read(&retired).unwrap();
    fs::write(root.join("results/notes.csv"), "roi,decision\n0,retain\n").unwrap();
    runtime
        .start_analysis_blocking(AnalysisStartRequestV1 {
            request_id: "B".into(),
            workspace_path: workspace.clone(),
        })
        .unwrap();
    assert_eq!(
        wait_analysis(&runtime, "B"),
        AnalysisStatusV1::Completed,
        "{:?}",
        runtime.analysis_progress("B")
    );
    let completed = runtime
        .list_tasks()
        .unwrap()
        .into_iter()
        .find(|task| task.kind.starts_with("analysis") && task.status == TaskStatusV1::Completed)
        .unwrap();
    let published = runtime.analysis_latest(&workspace).unwrap().unwrap();
    assert_eq!(published.request_id, "B");
    assert!(!published
        .result_files
        .iter()
        .any(|file| file.path == retired.to_string_lossy() || file.file_name == "notes.csv"));
    assert_eq!(fs::read(&retired).unwrap(), legacy_bytes);
    assert_eq!(
        runtime.analysis_manifest(&workspace).unwrap(),
        published.result_files
    );
    assert!(published
        .result_files
        .iter()
        .any(|file| file.file_name == "traces.png"));
    let first_id = lisca::analysis::published_generation(root)
        .unwrap()
        .unwrap();
    assert!(!lisca::analysis::published_file(root, &retired).unwrap());
    // A noncanonical alias is read as another channel 1 by the assay.
    // Reject it before replacing any existing tables, plots or run record.
    let unchanged = published
        .result_files
        .iter()
        .map(|file| (&file.path, fs::read(&file.path).unwrap()))
        .collect::<Vec<_>>();
    let alias = root.join("analysis/Pos1/ch01.csv");
    fs::write(&alias, "roi,t,corrected\n0,0,9\n").unwrap();
    let invalid = analysis_host();
    invalid
        .start_analysis_blocking(AnalysisStartRequestV1 {
            request_id: "aliased".into(),
            workspace_path: workspace.clone(),
        })
        .unwrap();
    assert_eq!(wait_analysis(&invalid, "aliased"), AnalysisStatusV1::Error);
    let failed_alias = invalid.analysis_progress("aliased").unwrap().unwrap();
    assert!(failed_alias.error.unwrap().contains("ch01.csv"));
    assert_incomplete(&analysis_host(), &workspace);
    assert_eq!(
        lisca::analysis::published_generation(root)
            .unwrap()
            .as_ref(),
        Some(&first_id)
    );
    for (path, bytes) in unchanged {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert_eq!(
        fs::read_to_string(&alias).unwrap(),
        "roi,t,corrected\n0,0,9\n"
    );
    fs::remove_file(alias).unwrap();
    // Another process may even reuse B's process-local request id. Its
    // same-path images must not be attributed to the old request.
    let next = analysis_host();
    next.start_analysis_blocking(AnalysisStartRequestV1 {
        request_id: "B".into(),
        workspace_path: workspace.clone(),
    })
    .unwrap();
    assert_eq!(wait_analysis(&next, "B"), AnalysisStatusV1::Completed);
    let second_id = lisca::analysis::published_generation(root)
        .unwrap()
        .unwrap();
    assert_ne!(first_id, second_id);
    assert!(runtime
        .analysis_progress("B")
        .unwrap()
        .unwrap()
        .result_files
        .is_empty());
    assert_eq!(
        runtime
            .analysis_latest(&workspace)
            .unwrap()
            .unwrap()
            .request_id,
        second_id
    );
    runtime.dismiss_task(&completed.task_id).unwrap();
    for host in [&runtime, &analysis_host()] {
        let restored = host.analysis_latest(&workspace).unwrap().unwrap();
        assert_eq!(restored.request_id, second_id);
        assert_eq!(restored.status, AnalysisStatusV1::Completed);
        assert_eq!(restored.result_files, published.result_files);
    }

    runtime.retry_step(&failed.steps[0].step_id).unwrap();
    assert_eq!(
        wait_analysis(&runtime, &request.request_id),
        AnalysisStatusV1::Error
    );
    assert_eq!(
        runtime
            .analysis_latest(&workspace)
            .unwrap()
            .unwrap()
            .request_id,
        request.request_id
    );
    assert_incomplete(&runtime, &workspace);
    assert_incomplete(&analysis_host(), &workspace);
}

#[test]
fn downstream_retry_requires_the_same_unfinished_attempt_across_hosts() {
    let a = analysis_host();
    let b = analysis_host();
    let (_root, workspace, mut request) = analysis_workspace(1);
    // Missing crops make the measurement step fail after prepare succeeds.
    a.start_analysis_blocking(request.clone()).unwrap();
    assert_eq!(
        wait_analysis(&a, &request.request_id),
        AnalysisStatusV1::Error
    );
    let task = a.task(&a.list_tasks().unwrap()[0].task_id).unwrap();
    let failed = task
        .steps
        .iter()
        .find(|step| {
            !step.dependencies.is_empty() && step.status == lisca_runtime::StepStatusV1::Failed
        })
        .unwrap();
    a.retry_step(&failed.step_id)
        .expect("own attempt can resume");
    assert_eq!(
        wait_analysis(&a, &request.request_id),
        AnalysisStatusV1::Error
    );

    request.request_id = "other-host".into();
    b.start_analysis_blocking(request.clone()).unwrap();
    assert_eq!(
        wait_analysis(&b, &request.request_id),
        AnalysisStatusV1::Error
    );
    let path = std::path::Path::new(&workspace).join(lisca::analysis::ANALYSIS_INCOMPLETE);
    let current = fs::read(&path).unwrap();
    assert!(a.retry_step(&failed.step_id).is_err());
    assert_eq!(fs::read(path).unwrap(), current);
    assert_incomplete(&analysis_host(), &workspace);
}
