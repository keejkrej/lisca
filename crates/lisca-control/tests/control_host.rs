use std::sync::Arc;

use lisca_control::{
    catalog::{ControlOperation, JobRequest, LabelsSaveRequest, WorkspaceRequest},
    Actor, ControlHost, OperationKind,
};
use lisca_native::{NativeErrorCode, NativeRuntime};

fn host() -> ControlHost {
    ControlHost::new(Arc::new(NativeRuntime::try_new().expect("runtime host")))
}

fn labels(workspace: &str) -> ControlOperation {
    ControlOperation::LabelsSave(LabelsSaveRequest {
        workspace: workspace.to_string(),
        labels: Vec::new(),
    })
}

#[test]
fn failed_long_running_start_releases_the_workspace() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    let failure = host
        .execute(
            Actor::Agent,
            Some("agent"),
            ControlOperation::AnalysisStart(lisca_native::runtime::AnalysisStartRequestV1 {
                request_id: "analysis-1".to_string(),
                workspace_path: workspace.clone(),
            }),
        )
        .expect_err("missing assay fails the start");
    assert!(
        failure.message.contains("assay.json"),
        "{}",
        failure.message
    );
    let control = host
        .runtime()
        .control()
        .expect("control")
        .status(&workspace);
    assert!(control.operation.is_none(), "{:?}", control.operation);
    // The permit is released, so a second start is not workspace_busy.
    let failure = host
        .execute(
            Actor::Agent,
            Some("agent"),
            ControlOperation::AnalysisStart(lisca_native::runtime::AnalysisStartRequestV1 {
                request_id: "analysis-2".to_string(),
                workspace_path: workspace,
            }),
        )
        .expect_err("still missing assay");
    assert_eq!(failure.code, "io");
}

#[test]
fn direct_native_mutation_methods_share_the_same_register() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    let permit = host
        .runtime()
        .control()
        .expect("control")
        .begin(
            &workspace,
            Actor::Agent,
            Some("agent".to_string()),
            "Working",
            OperationKind::Mutation,
            Some("agent-1".to_string()),
        )
        .expect("permit");

    let error = host
        .runtime()
        .save_annotation_labels_as(Actor::Human, None, &workspace, Vec::new())
        .expect_err("direct native mutation is blocked");
    assert_eq!(error.code(), NativeErrorCode::Conflict);
    host.runtime().control().expect("control").finish(&permit);
    host.runtime()
        .save_annotation_labels_as(Actor::Agent, Some("agent"), &workspace, Vec::new())
        .expect("released");
}

#[test]
fn agent_permit_rejects_a_direct_human_mutation_with_409() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    let _permit = host
        .runtime()
        .control()
        .expect("control")
        .begin(
            &workspace,
            Actor::Agent,
            Some("agent".to_string()),
            "Working",
            OperationKind::Mutation,
            Some("agent-1".to_string()),
        )
        .expect("agent permit");

    let failure = host
        .execute(Actor::Human, None, labels(&workspace))
        .expect_err("human is blocked");
    assert_eq!(failure.status, 409);
    assert_eq!(failure.code, "workspace_busy");
    let control = failure.control.expect("typed control status");
    assert_eq!(control.workspace_path, workspace);
    assert_eq!(control.operation.expect("active").request_id, "agent-1");

    // The reverse direction: a human mutation blocks the agent.
    host.execute(
        Actor::Human,
        None,
        ControlOperation::ControlTakeover(WorkspaceRequest {
            workspace: workspace.clone(),
        }),
    )
    .expect("takeover");
    let _permit = host
        .runtime()
        .control()
        .expect("control")
        .begin(
            &workspace,
            Actor::Human,
            None,
            "Human edit",
            OperationKind::Mutation,
            Some("human-1".to_string()),
        )
        .expect("human permit");
    let failure = host
        .execute(Actor::Agent, Some("agent"), labels(&workspace))
        .expect_err("agent is blocked");
    assert_eq!(failure.status, 409);
    assert_eq!(failure.code, "workspace_busy");
}

#[test]
fn releases_and_safe_cancellation_do_not_deadlock_the_workspace() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    let permit = host
        .runtime()
        .control()
        .expect("control")
        .begin(
            &workspace,
            Actor::Agent,
            Some("agent".to_string()),
            "Cropping",
            OperationKind::Crop,
            Some("crop-1".to_string()),
        )
        .expect("permit");

    // Cancelling a crop that does not exist must be allowed while the agent
    // owns the workspace and must not take a mutation permit.
    let cancelled = host
        .execute(
            Actor::Human,
            None,
            ControlOperation::CropCancel(JobRequest {
                request_id: "not-a-real-crop".to_string(),
            }),
        )
        .expect("cancel is safe");
    assert!(cancelled.is_null());

    // Stop releases the active operation and returns control to the human.
    let stopped = host
        .execute(
            Actor::Human,
            None,
            ControlOperation::ControlStop(WorkspaceRequest {
                workspace: workspace.clone(),
            }),
        )
        .expect("stop");
    assert_eq!(stopped["mode"], "human-control");
    assert!(host
        .runtime()
        .control()
        .expect("control")
        .status(&workspace)
        .operation
        .is_none());

    // The stale permit cannot re-acquire or leak ownership.
    host.runtime().control().expect("control").finish(&permit);
    assert!(host
        .runtime()
        .control()
        .expect("control")
        .status(&workspace)
        .operation
        .is_none());
    host.execute(Actor::Agent, Some("agent"), labels(&workspace))
        .expect("agent can start a fresh session");
}

#[test]
fn reads_stay_concurrent_with_an_active_mutation() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    let _permit = host
        .runtime()
        .control()
        .expect("control")
        .begin(
            &workspace,
            Actor::Agent,
            Some("agent".to_string()),
            "Working",
            OperationKind::Mutation,
            Some("agent-1".to_string()),
        )
        .expect("permit");

    let summary = host
        .execute(
            Actor::Human,
            None,
            ControlOperation::WorkspaceStatus(WorkspaceRequest {
                workspace: workspace.clone(),
            }),
        )
        .expect("workspace read");
    assert!(summary.get("path").is_some());
    let status = host
        .execute(Actor::Human, None, ControlOperation::ControlStatus)
        .expect("control read");
    assert!(!status.as_array().expect("sessions").is_empty());
    let tasks = host
        .execute(Actor::Human, None, ControlOperation::TaskList)
        .expect("task read");
    assert!(tasks.as_array().expect("tasks").is_empty());
}

#[test]
fn agent_session_pauses_until_takeover() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = std::fs::canonicalize(temp.path())
        .expect("canonical")
        .to_string_lossy()
        .to_string();
    let host = host();
    host.execute(Actor::Agent, Some("agent"), labels(&workspace))
        .expect("agent write");
    host.execute(
        Actor::Human,
        None,
        ControlOperation::ControlPause(WorkspaceRequest {
            workspace: workspace.clone(),
        }),
    )
    .expect("pause");

    let failure = host
        .execute(Actor::Human, None, labels(&workspace))
        .expect_err("paused human is blocked");
    assert_eq!(failure.code, "agent_paused");
    let failure = host
        .execute(Actor::Agent, Some("agent"), labels(&workspace))
        .expect_err("paused agent is blocked");
    assert_eq!(failure.code, "control_with_user");

    host.execute(
        Actor::Human,
        None,
        ControlOperation::ControlTakeover(WorkspaceRequest {
            workspace: workspace.clone(),
        }),
    )
    .expect("takeover");
    host.execute(Actor::Human, None, labels(&workspace))
        .expect("human write");
}

// ---------------------------------------------------------------------------
// Terminal release and one authoritative long-running gate
// ---------------------------------------------------------------------------

mod terminal_release {
    use std::{
        fs,
        sync::{Arc, Barrier},
        time::{Duration, Instant},
    };

    use image::{GrayImage, Luma};
    use lisca_control::{
        catalog::{ControlOperation, JobRequest, LabelsSaveRequest, WorkspaceRequest},
        Actor, ControlHost, OperationKind,
    };
    use lisca_native::{
        runtime::{AnalysisStartRequestV1, CropRequestV1, CropSourceV1},
        InProcessBackend, NativeRuntime,
    };
    use lisca_runtime::{SchedulerConfig, StepSpec, TaskSpec, TaskStatusV1};

    const WAIT: Duration = Duration::from_secs(20);

    fn crop_fixture(valid: bool) -> (tempfile::TempDir, String, CropSourceV1) {
        let root = tempfile::tempdir().expect("temp");
        let workspace = root.path().join("workspace");
        let source = root.path().join("source");
        fs::create_dir_all(workspace.join("bbox")).expect("bbox dir");
        fs::create_dir_all(source.join("Pos1")).expect("source position");
        GrayImage::from_pixel(4, 4, Luma([9]))
            .save(source.join("Pos1/img_0_0_0.png"))
            .expect("frame");
        let bbox = if valid {
            "roi,x,y,w,h\n1,0,0,2,2\n"
        } else {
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

    fn labels(workspace: &str) -> ControlOperation {
        ControlOperation::LabelsSave(LabelsSaveRequest {
            workspace: workspace.to_string(),
            labels: Vec::new(),
        })
    }

    fn wait_crop_status(host: &ControlHost, request_id: &str) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let value = host
                .execute(
                    Actor::Human,
                    None,
                    ControlOperation::CropProgress(JobRequest {
                        request_id: request_id.to_string(),
                    }),
                )
                .expect("crop progress");
            let status = value["status"].as_str().expect("status").to_string();
            if matches!(status.as_str(), "completed" | "error" | "cancelled") {
                return status;
            }
            assert!(Instant::now() < deadline, "crop did not finish");
            std::thread::yield_now();
        }
    }

    fn wait_analysis_status(host: &ControlHost, request_id: &str) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let value = host
                .execute(
                    Actor::Human,
                    None,
                    ControlOperation::AnalysisProgress(JobRequest {
                        request_id: request_id.to_string(),
                    }),
                )
                .expect("analysis progress");
            let status = value["status"].as_str().expect("status").to_string();
            if matches!(status.as_str(), "completed" | "error") {
                return status;
            }
            assert!(Instant::now() < deadline, "analysis did not finish");
            std::thread::yield_now();
        }
    }

    fn analysis_workspace(interval: u32) -> (tempfile::TempDir, String) {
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
        (root, workspace.to_string_lossy().into_owned())
    }

    #[test]
    fn terminal_crop_allows_an_immediate_mutation_without_a_sleep() {
        let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("host")));
        for round in 0..6 {
            let (_root, workspace, source) = crop_fixture(true);
            let request_id = format!("crop-{round}");
            host.execute(
                Actor::Human,
                None,
                ControlOperation::CropStart(crop_request(&workspace, &source, &request_id)),
            )
            .expect("crop start");
            // Reading progress while the crop owns the workspace is allowed.
            assert_eq!(wait_crop_status(&host, &request_id), "completed");
            // No sleep: the very next mutation must be admitted.
            host.execute(Actor::Human, None, labels(&workspace))
                .expect("terminal crop must not hold the workspace");
            assert!(host
                .runtime()
                .control()
                .expect("control")
                .status(&workspace)
                .operation
                .is_none());
        }
    }

    fn two_position_fixture() -> (tempfile::TempDir, String, CropSourceV1) {
        let root = tempfile::tempdir().expect("temp");
        let workspace = root.path().join("workspace");
        let source = root.path().join("source");
        fs::create_dir_all(workspace.join("bbox")).expect("bbox dir");
        for pos in [1_u32, 2] {
            let position = source.join(format!("Pos{pos}"));
            fs::create_dir_all(&position).expect("source position");
            GrayImage::from_pixel(4, 4, Luma([pos as u8]))
                .save(position.join("img_0_0_0.png"))
                .expect("frame");
        }
        fs::write(workspace.join("bbox/Pos1.csv"), "roi,x,y,w,h\n1,0,0,2,2\n").expect("valid bbox");
        fs::write(workspace.join("bbox/Pos2.csv"), "roi,x,y,w,h\n1,3,3,4,4\n")
            .expect("invalid bbox");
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

    #[test]
    fn failed_crop_retry_keeps_siblings_and_releases_the_workspace_again() {
        let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("host")));
        let (_root, workspace, source) = two_position_fixture();
        let request_id = "retry-crop";
        host.execute(
            Actor::Human,
            None,
            ControlOperation::CropStart(CropRequestV1 {
                output_format: None,
                overwrite: true,
                positions: vec![1, 2],
                request_id: request_id.to_string(),
                source,
                workspace_path: workspace.clone(),
            }),
        )
        .expect("crop start");
        assert_eq!(wait_crop_status(&host, request_id), "error");
        assert!(std::path::Path::new(&workspace)
            .join("roi/Pos1/index.json")
            .is_file());
        assert!(!std::path::Path::new(&workspace).join("roi/Pos2").exists());

        fs::write(
            std::path::Path::new(&workspace).join("bbox/Pos2.csv"),
            "roi,x,y,w,h\n1,0,0,2,2\n",
        )
        .expect("fixed bbox");
        host.execute(
            Actor::Human,
            None,
            ControlOperation::CropRetryPosition(
                lisca_native::runtime::RetryCropPositionRequestV1 {
                    request_id: request_id.to_string(),
                    position: 2,
                },
            ),
        )
        .expect("retry is a safe exception");
        assert_eq!(wait_crop_status(&host, request_id), "completed");
        host.execute(Actor::Human, None, labels(&workspace))
            .expect("retry terminal releases the workspace again");
        let progress = host
            .execute(
                Actor::Human,
                None,
                ControlOperation::CropProgress(JobRequest {
                    request_id: request_id.to_string(),
                }),
            )
            .expect("progress");
        assert_eq!(progress["completedPositions"], 2);
    }

    #[test]
    fn terminal_analysis_failure_allows_an_immediate_mutation_without_a_sleep() {
        let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("host")));
        for round in 0..4 {
            let (_root, workspace) = analysis_workspace(0);
            let request_id = format!("analysis-{round}");
            host.execute(
                Actor::Human,
                None,
                ControlOperation::AnalysisStart(AnalysisStartRequestV1 {
                    request_id: request_id.clone(),
                    workspace_path: workspace.clone(),
                }),
            )
            .expect("analysis start");
            assert_eq!(wait_analysis_status(&host, &request_id), "error");
            host.execute(Actor::Human, None, labels(&workspace))
                .expect("terminal analysis must not hold the workspace");
        }
    }

    #[test]
    fn terminal_crop_retry_reacquires_the_permit_and_releases_it_again() {
        let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("host")));
        let (_root, workspace, source) = two_position_fixture();
        let request_id = "retry-compete";
        host.execute(
            Actor::Human,
            None,
            ControlOperation::CropStart(CropRequestV1 {
                output_format: None,
                overwrite: true,
                positions: vec![1, 2],
                request_id: request_id.to_string(),
                source,
                workspace_path: workspace.clone(),
            }),
        )
        .expect("crop start");
        assert_eq!(wait_crop_status(&host, request_id), "error");
        let sibling = fs::read(std::path::Path::new(&workspace).join("roi/Pos1/index.json"))
            .expect("sibling index");
        assert!(!std::path::Path::new(&workspace).join("roi/Pos2").exists());

        // A competing metadata edit owns the workspace while the failed crop is
        // terminal. The retry must lose the race with a typed 409, not write.
        let control = host.runtime().control().expect("control").clone();
        let competing = control
            .begin(
                &workspace,
                Actor::Human,
                None,
                "Competing metadata",
                OperationKind::Mutation,
                Some("compete".to_string()),
            )
            .expect("competing permit");
        let failure = host
            .execute(
                Actor::Human,
                None,
                ControlOperation::CropRetryPosition(
                    lisca_native::runtime::RetryCropPositionRequestV1 {
                        request_id: request_id.to_string(),
                        position: 2,
                    },
                ),
            )
            .expect_err("competing mutation wins");
        assert_eq!(failure.status, 409);
        assert_eq!(failure.code, "workspace_busy");
        assert_eq!(
            failure
                .control
                .as_ref()
                .and_then(|status| status.operation.as_ref())
                .map(|operation| operation.request_id.as_str()),
            Some("compete")
        );
        control.finish(&competing);

        // The retry now reacquires the permit, reactivates only the failed
        // position, and holds the workspace until terminal.
        fs::write(
            std::path::Path::new(&workspace).join("bbox/Pos2.csv"),
            "roi,x,y,w,h\n1,0,0,2,2\n",
        )
        .expect("fixed bbox");
        host.execute(
            Actor::Human,
            None,
            ControlOperation::CropRetryPosition(
                lisca_native::runtime::RetryCropPositionRequestV1 {
                    request_id: request_id.to_string(),
                    position: 2,
                },
            ),
        )
        .expect("retry after the competitor releases");
        assert_eq!(wait_crop_status(&host, request_id), "completed");
        host.execute(Actor::Human, None, labels(&workspace))
            .expect("terminal retry releases the workspace again");
        assert_eq!(
            fs::read(std::path::Path::new(&workspace).join("roi/Pos1/index.json"))
                .expect("sibling remains"),
            sibling
        );
        assert!(std::path::Path::new(&workspace)
            .join("roi/Pos2/index.json")
            .is_file());

        // A rejected retry releases the permit it took: retrying the now
        // completed position is an invalid transition, not a leaked lock.
        let rejected = host
            .execute(
                Actor::Human,
                None,
                ControlOperation::CropRetryPosition(
                    lisca_native::runtime::RetryCropPositionRequestV1 {
                        request_id: request_id.to_string(),
                        position: 1,
                    },
                ),
            )
            .expect_err("completed position cannot retry");
        assert_eq!(rejected.status, 409);
        host.execute(Actor::Human, None, labels(&workspace))
            .expect("rejected retry did not leak the permit");
    }

    #[test]
    fn terminal_analysis_step_retry_reacquires_the_permit_and_releases_it_again() {
        let host = ControlHost::new(Arc::new(NativeRuntime::try_new().expect("host")));
        let (_root, workspace) = analysis_workspace(0);
        let request_id = "analysis-retry";
        host.execute(
            Actor::Human,
            None,
            ControlOperation::AnalysisStart(AnalysisStartRequestV1 {
                request_id: request_id.to_string(),
                workspace_path: workspace.clone(),
            }),
        )
        .expect("analysis start");
        assert_eq!(wait_analysis_status(&host, request_id), "error");

        let runtime = host.runtime().runtime_host().expect("runtime");
        let task = runtime
            .list_tasks()
            .expect("tasks")
            .into_iter()
            .find(|task| task.kind.starts_with("analysis"))
            .expect("analysis task");
        let detail = runtime.task(&task.task_id).expect("task detail");
        let failed = detail
            .steps
            .iter()
            .find(|step| step.status == lisca_runtime::StepStatusV1::Failed)
            .map(|step| step.step_id.clone())
            .expect("failed step");

        let control = host.runtime().control().expect("control").clone();
        let competing = control
            .begin(
                &workspace,
                Actor::Human,
                None,
                "Competing metadata",
                OperationKind::Mutation,
                Some("compete".to_string()),
            )
            .expect("competing permit");
        let failure = host
            .execute(
                Actor::Human,
                None,
                ControlOperation::TaskRetryStep(lisca_control::catalog::StepRequest {
                    step_id: failed.clone(),
                }),
            )
            .expect_err("competing mutation wins");
        assert_eq!(failure.status, 409);
        assert_eq!(failure.code, "workspace_busy");
        control.finish(&competing);

        host.execute(
            Actor::Human,
            None,
            ControlOperation::TaskRetryStep(lisca_control::catalog::StepRequest {
                step_id: failed,
            }),
        )
        .expect("retry after the competitor releases");
        assert_eq!(wait_analysis_status(&host, request_id), "error");
        host.execute(Actor::Human, None, labels(&workspace))
            .expect("terminal step retry releases the workspace again");
    }

    fn blocking_host() -> Arc<ControlHost> {
        let runtime = lisca_runtime::NativeRuntime::host(SchedulerConfig {
            capacity: 1,
            history_cap: 32,
        })
        .expect("runtime");
        let native = NativeRuntime::with_runtime(Arc::new(InProcessBackend), Arc::new(runtime));
        Arc::new(ControlHost::new(Arc::new(native)))
    }

    fn hold_capacity(host: &ControlHost) -> String {
        let runtime = host.runtime().runtime_host().expect("runtime host");
        let detail = runtime
            .scheduler()
            .submit(TaskSpec::new(
                "test-blocker",
                "/tmp/lisca-control-host-blocker",
                false,
                vec![StepSpec::new("hold", 1, |mut context| async move {
                    context.cancelled().await;
                    context.checkpoint()
                })],
            ))
            .expect("blocker");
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

    fn release_task(host: &ControlHost, task_id: &str) {
        let runtime = host.runtime().runtime_host().expect("runtime host");
        let _ = runtime.cancel_task(task_id);
        let deadline = Instant::now() + WAIT;
        loop {
            let status = runtime.task(task_id).expect("task").task.status;
            if status.is_terminal() {
                return;
            }
            assert!(Instant::now() < deadline, "blocker did not cancel");
            std::thread::yield_now();
        }
    }

    #[test]
    fn concurrent_gated_starts_return_one_typed_workspace_busy() {
        let (_root, workspace, source) = crop_fixture(true);
        let host = blocking_host();
        let blocker = hold_capacity(&host);
        // Keep the winner's crop queued so its permit is still held when the
        // losing thread reaches the gate.
        let barrier = Arc::new(Barrier::new(2));
        let mut workers = Vec::new();
        for index in 0..2 {
            let host = host.clone();
            let barrier = barrier.clone();
            let workspace = workspace.clone();
            let source = source.clone();
            workers.push(std::thread::spawn(move || {
                barrier.wait();
                host.execute(
                    Actor::Human,
                    None,
                    ControlOperation::CropStart(crop_request(
                        &workspace,
                        &source,
                        &format!("race-{index}"),
                    )),
                )
            }));
        }
        let results = workers
            .into_iter()
            .map(|worker| worker.join().expect("worker"))
            .collect::<Vec<_>>();
        let ok = results.iter().filter(|result| result.is_ok()).count();
        let errors = results
            .iter()
            .filter_map(|result| result.as_ref().err())
            .collect::<Vec<_>>();
        assert_eq!(ok, 1);
        assert_eq!(errors.len(), 1);
        let failure = errors[0];
        assert_eq!(failure.status, 409);
        assert_eq!(failure.code, "workspace_busy");
        let control = failure.control.as_ref().expect("typed control status");
        assert!(matches!(
            control.operation.as_ref().map(|operation| operation.kind),
            Some(OperationKind::Crop)
        ));

        let winner = results
            .iter()
            .find_map(|result| result.as_ref().ok())
            .and_then(|value| value["requestId"].as_str())
            .expect("winner request id")
            .to_string();
        host.execute(
            Actor::Human,
            None,
            ControlOperation::CropCancel(JobRequest {
                request_id: winner.clone(),
            }),
        )
        .expect("cancel winner");
        assert_eq!(wait_crop_status(&host, &winner), "cancelled");
        // The loser's permit rejection and the winner's cancellation both leave
        // the workspace immediately mutable.
        host.execute(Actor::Human, None, labels(&workspace))
            .expect("immediate mutation after cancel");
        release_task(&host, &blocker);
        // Reads for the other workspace path still work.
        host.execute(
            Actor::Human,
            None,
            ControlOperation::WorkspaceStatus(WorkspaceRequest {
                workspace: workspace.clone(),
            }),
        )
        .expect("workspace read");
    }
}
