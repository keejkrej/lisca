//! Planning-phase authority: a takeover/stop/handback during the assay read
//! keeps the workspace exclusive until the admitted start future aborts.
#![cfg(unix)]

use std::{
    fs,
    io::Write,
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use lisca_runtime::{
    control::{Actor, ControlError, ControlMode, OperationKind, OperationPhase},
    AnalysisStartRequestV1, NativeRuntime, SchedulerConfig,
};

const WAIT: Duration = Duration::from_secs(10);

fn assay_json() -> &'static str {
    r#"{
        "type": "lnp-binding",
        "name": "Planning fixture",
        "workspace": { "path": "" },
        "data": { "type": "folder", "path": "", "template": { "subfolder": "", "filename": "" } },
        "interval": { "value": 1.0, "unit": "minute" },
        "samples": [{ "name": "sample", "positions": "0,1" }],
        "analysis": { "channels": { "segmentation": 0, "signal": [1] } }
    }"#
}

fn runtime() -> NativeRuntime {
    NativeRuntime::host(SchedulerConfig {
        capacity: 1,
        history_cap: 16,
    })
    .expect("runtime host")
}

#[test]
fn takeover_stop_and_handback_during_planning_keep_exclusive_until_abort() {
    for transition in 0..3 {
        let temp = tempfile::tempdir().expect("temp");
        let workspace = temp.path().join("workspace");
        fs::create_dir_all(&workspace).expect("workspace");
        let fifo = workspace.join("assay.json");
        let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
        assert!(status.success(), "mkfifo failed: {status}");

        let workspace = workspace.to_string_lossy().into_owned();
        let runtime = runtime();
        let worker_runtime = runtime.clone();
        let worker_workspace = workspace.clone();
        let request_id = format!("planning-{transition}");
        let worker_request = request_id.clone();
        let (result_tx, result_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = worker_runtime.start_analysis_blocking(AnalysisStartRequestV1 {
                request_id: worker_request,
                workspace_path: worker_workspace,
            });
            result_tx.send(result.is_err()).expect("result");
        });

        // `load_assay_json` blocks reading the FIFO. The admitted start is
        // visible as PendingRegistration before any scheduler task exists.
        let deadline = Instant::now() + WAIT;
        loop {
            let control = runtime.control().status(&workspace);
            if let Some(active) = control.operation {
                assert_eq!(active.request_id, request_id);
                assert_eq!(active.phase, OperationPhase::PendingRegistration);
                break;
            }
            assert!(Instant::now() < deadline, "start never became visible");
            thread::yield_now();
        }

        // Open the write side before transitioning. A blocking write-open
        // only returns once the worker has reached `load_assay_json` and is
        // waiting on the FIFO, so the transition cannot race an early planning
        // abort before the blocked read.
        let (reader_ready_tx, reader_ready_rx) = mpsc::channel();
        let (write_now_tx, write_now_rx) = mpsc::channel();
        let writer = thread::spawn({
            let fifo = fifo.clone();
            move || {
                let mut first = fs::OpenOptions::new()
                    .write(true)
                    .open(&fifo)
                    .unwrap_or_else(|error| panic!("first read open: {error}"));
                reader_ready_tx.send(()).expect("reader ready");
                write_now_rx.recv_timeout(WAIT).expect("write signal");
                first
                    .write_all(assay_json().as_bytes())
                    .expect("first read write");
                drop(first);

                // A FIFO has no message boundaries. Give the migration read
                // time to see EOF and close before the strict parse opens it
                // again; otherwise both payloads can coalesce into one read.
                thread::sleep(Duration::from_millis(100));
                loop {
                    // Opening for write waits for the second reader. A write
                    // that still loses the close race retries against the next
                    // read instead of failing the test.
                    let mut second = fs::OpenOptions::new()
                        .write(true)
                        .open(&fifo)
                        .unwrap_or_else(|error| panic!("second read open: {error}"));
                    match second.write_all(assay_json().as_bytes()) {
                        Ok(()) => break,
                        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
                            thread::yield_now();
                        }
                        Err(error) => panic!("second read write: {error}"),
                    }
                }
            }
        });
        reader_ready_rx
            .recv_timeout(WAIT)
            .expect("worker never reached the blocked assay read");

        // A competing metadata write stays blocked during planning.
        let competing = match transition {
            1 => Actor::Human,
            _ => Actor::Agent,
        };
        assert!(matches!(
            runtime.control().begin(
                &workspace,
                competing,
                (competing == Actor::Agent).then(|| "agent".to_string()),
                "competing metadata",
                OperationKind::Mutation,
                None,
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        let transition_result = match transition {
            0 => runtime.control().takeover(&workspace),
            1 => runtime.control().stop(&workspace),
            _ => runtime.control().handback(&workspace),
        };
        assert_eq!(
            transition_result
                .cancelled
                .as_ref()
                .map(|operation| operation.request_id.as_str()),
            Some(request_id.as_str())
        );
        assert!(transition_result.status.cancelling);
        assert_eq!(
            transition_result
                .status
                .operation
                .as_ref()
                .map(|operation| operation.request_id.as_str()),
            Some(request_id.as_str())
        );
        assert!(matches!(
            runtime.control().begin(
                &workspace,
                competing,
                (competing == Actor::Agent).then(|| "agent".to_string()),
                "still competing",
                OperationKind::Mutation,
                None,
            ),
            Err(ControlError::WorkspaceBusy(_))
        ));

        // Release the two reads inside `load_assay_json` (migration + strict
        // parse). The planning loop must see the pending stop after the await
        // and abort before submitting a task.
        write_now_tx.send(()).expect("release writer");
        let errored = result_rx.recv_timeout(WAIT).expect("start result");
        assert!(errored, "planning must abort after the transition");
        worker.join().expect("worker join");
        writer.join().expect("writer join");

        // No task was submitted and no permit leaked.
        assert!(runtime.list_tasks().expect("tasks").is_empty());
        let after = runtime.control().status(&workspace);
        assert!(after.operation.is_none(), "{after:?}");
        assert!(!after.cancelling);

        // The new owner can write only after the start future has aborted.
        let actor = if after.mode == ControlMode::AgentRunning {
            Actor::Agent
        } else {
            Actor::Human
        };
        let permit = runtime
            .control()
            .begin(
                &workspace,
                actor,
                (actor == Actor::Agent).then(|| "agent".to_string()),
                "post-planning metadata",
                OperationKind::Mutation,
                None,
            )
            .expect("released after abort");
        runtime.control().finish(&permit);
    }
}
