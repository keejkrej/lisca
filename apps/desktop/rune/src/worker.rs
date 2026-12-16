//! The desktop's one background bridge to the native core.
//!
//! Frame loading, image decoding, lattice detection, Smart segment, and the
//! planning half of crop/analysis starts can take long enough to stall a 120 Hz
//! window. This thread performs them against the *same* [`NativeRuntime`] the
//! window reads, so there is one task scheduler and one executor per process,
//! not one host per pane or per request.
//!
//! Every command carries a fencing token issued by the window. A late reply is
//! still delivered, and the owning feature ignores it when its token moved on.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
        Arc, Mutex,
    },
    thread,
};

use lisca_native::{
    runtime as rt, AnnotationLabelV2, AnnotationMaskV2, DetectGridInputV1, DetectGridResultV2,
    FrameV1, LoadedRoiAnnotationV2, NativeError, NativeInterface, NativeRuntime,
    RoiFrameAnnotationV2, RoiFrameIndexV2, RoiWorkspaceScanV2, SaveAssayResultV2, SaveBboxInputV2,
    SaveBboxResultV2, SaveRoiAnnotationInputV2, SmartSegmentInputV2, SmartSegmentResultV2,
    SourceDescriptorV1, SourceSummaryV1, WorkspaceSummaryV1,
};
use rune::Waker;

use crate::analysis::PlotPreview;

/// One unit of work that may leave the UI thread.
pub enum Op {
    Summary {
        path: String,
    },
    ReadAssay {
        path: String,
    },
    SaveAssay {
        path: String,
        creating: bool,
        json: String,
    },
    InspectSource {
        source: SourceDescriptorV1,
        workspace: Option<String>,
    },
    InspectMetadataSource {
        source: SourceDescriptorV1,
    },
    LoadFrame {
        source: SourceDescriptorV1,
        frame: lisca_native::FrameIndexV1,
    },
    DetectGrid {
        input: DetectGridInputV1,
    },
    Variation {
        frame: FrameV1,
        patterns: Vec<lisca::domain::AlignGridPatternBox>,
    },
    SaveBbox {
        input: SaveBboxInputV2,
        reuse_bbox: bool,
        frame_size: Option<(u32, u32)>,
        shift: [f64; 2],
    },
    ScanRoiWorkspace {
        path: String,
    },
    LoadRoiFrame {
        path: String,
        frame: RoiFrameIndexV2,
    },
    LoadAnnotation {
        path: String,
        frame: RoiFrameIndexV2,
    },
    SaveAnnotation {
        input: SaveRoiAnnotationInputV2,
    },
    LoadLabels {
        path: String,
    },
    SaveLabels {
        path: String,
        labels: Vec<AnnotationLabelV2>,
    },
    SmartSegment {
        input: SmartSegmentInputV2,
    },
    StartCrop {
        request: rt::CropRequestV1,
        /// Workspace generation observed when this start was submitted.
        generation: u64,
    },
    CancelCrop {
        request_id: String,
    },
    StartAnalysis {
        request: rt::AnalysisStartRequestV1,
        /// Workspace generation observed when this start was submitted.
        generation: u64,
    },
    CancelAnalysis {
        request_id: String,
    },
    AnalysisLatest {
        path: String,
    },
    AnalysisResults {
        path: String,
    },
    AnalysisRunManifest {
        path: String,
    },
    AnalysisPlotPreview {
        workspace: String,
        path: String,
    },
    SaveResultPdf {
        workspace: String,
        path: std::path::PathBuf,
        pages: Vec<crate::analysis::pdf::Page>,
    },
    InferenceHealth,
    InferenceConfigure {
        config: rt::InferenceConfigV1,
    },
    InferenceReferencesList {
        query: rt::ReferenceSetsQueryV1,
    },
    InferenceReferencesBuild {
        request: rt::BuildReferencesRequestV1,
    },
}

/// A fenced reply. `token` is the command's token; `kind` is its answer.
pub struct Reply {
    pub token: u64,
    pub kind: ReplyKind,
}

pub struct InspectedSource {
    pub axes: SourceSummaryV1,
    pub crop_scope_error: Option<String>,
}

pub enum ReplyKind {
    Summary(Result<WorkspaceSummaryV1, NativeError>),
    Assay(Result<lisca_native::AssayDocumentV2, NativeError>),
    SaveAssay(Result<SaveAssayResultV2, NativeError>),
    Source(Result<InspectedSource, NativeError>),
    MetadataSource(Result<SourceSummaryV1, NativeError>),
    Frame(Result<FrameV1, NativeError>),
    Detection(Result<DetectGridResultV2, NativeError>),
    Variation(Vec<lisca::aligner::PatternScore>),
    SaveBbox(Result<SaveBboxResultV2, NativeError>),
    RoiScan(Result<RoiWorkspaceScanV2, NativeError>),
    RoiFrame(Result<FrameV1, NativeError>),
    Annotation(Result<LoadedRoiAnnotationV2, NativeError>),
    SaveAnnotation(Result<RoiFrameAnnotationV2, NativeError>),
    Labels(Result<Vec<AnnotationLabelV2>, NativeError>),
    SaveLabels(Result<Vec<AnnotationLabelV2>, NativeError>),
    SmartSegment(Result<SmartSegmentResultV2, NativeError>),
    CropStarted(Result<rt::CropStartResultV1, NativeError>),
    CropCancelled(Result<Option<rt::CropProgressV1>, NativeError>),
    AnalysisStarted(Result<rt::AnalysisProgressV1, NativeError>),
    AnalysisCancelled(Result<Option<rt::AnalysisProgressV1>, NativeError>),
    AnalysisLatest(Result<Option<rt::AnalysisProgressV1>, NativeError>),
    AnalysisResults(Result<Option<rt::AnalysisProgressV1>, NativeError>),
    AnalysisRunManifest(Result<Vec<rt::AnalysisFileV1>, NativeError>),
    AnalysisPlotPreview(Result<PlotPreview, NativeError>),
    ResultPdf(Result<std::path::PathBuf, String>),
    InferenceHealth(Result<rt::InferenceHealthV1, NativeError>),
    InferenceConfigured(Result<rt::InferenceHealthV1, NativeError>),
    InferenceReferences(Result<Vec<rt::ReferenceSetV1>, NativeError>),
    InferenceReferencesBuilt(Result<rt::ReferenceSetV1, NativeError>),
    /// A crop or analysis start belonged to a workspace that was switched away
    /// from before the worker reached it. Nothing was started.
    Superseded,
}

/// A long-lived worker thread with its own inbox and reply queue.
pub struct Worker {
    commands: Sender<(u64, Op)>,
    replies: Receiver<Reply>,
    waker: Arc<Mutex<Option<Waker>>>,
    /// Advances on each workspace switch. Start operations capture the value
    /// they were submitted under; the worker checks it before and after the
    /// planning call so a switched-away start is dropped or cancelled.
    generation: Arc<AtomicU64>,
}

impl Worker {
    pub fn spawn(core: Arc<NativeRuntime>) -> Self {
        let (commands, command_rx) = mpsc::channel::<(u64, Op)>();
        let (reply_tx, replies) = mpsc::channel::<Reply>();
        let waker = Arc::new(Mutex::new(None::<Waker>));
        let worker_waker = waker.clone();
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = generation.clone();
        thread::Builder::new()
            .name("lisca-rune-worker".to_string())
            .spawn(move || {
                while let Ok((token, op)) = command_rx.recv() {
                    let kind = execute(&core, &worker_generation, op);
                    if reply_tx.send(Reply { token, kind }).is_err() {
                        return;
                    }
                    if let Ok(guard) = worker_waker.lock() {
                        if let Some(waker) = guard.as_ref() {
                            waker();
                        }
                    }
                }
            })
            .expect("spawn the LiSCA worker thread");
        Self {
            commands,
            replies,
            waker,
            generation,
        }
    }

    /// The generation a new start operation must capture.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Invalidate queued and in-flight start operations for the old workspace.
    pub fn advance_generation(&self) -> u64 {
        self.generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    pub fn submit(&self, token: u64, op: Op) -> Result<(), String> {
        self.commands
            .send((token, op))
            .map_err(|_| "the LiSCA worker thread has stopped".to_string())
    }

    /// Take every reply that has arrived, without waiting.
    pub fn drain(&self) -> Vec<Reply> {
        let mut replies = Vec::new();
        loop {
            match self.replies.try_recv() {
                Ok(reply) => replies.push(reply),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return replies,
            }
        }
    }

    pub fn set_waker(&self, waker: &Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker.clone());
        }
    }
}

/// Run one start operation under the workspace generation fence.
///
/// `None` means the workspace changed before planning began, so the core was
/// never called. Even when planning already ran, a change observed afterwards
/// synchronously cancels the just-started request id; the single worker thread
/// cannot rely on a queued `Cancel*` op to arrive first.
fn start_fenced<T, E>(
    generation: &AtomicU64,
    submitted: u64,
    start: impl FnOnce() -> Result<T, E>,
    request_id: impl Fn(&T) -> &str,
    cancel: impl FnOnce(&str),
) -> Option<Result<T, E>> {
    if generation.load(Ordering::SeqCst) != submitted {
        return None;
    }
    let result = start();
    if generation.load(Ordering::SeqCst) != submitted {
        if let Ok(started) = &result {
            cancel(request_id(started));
        }
    }
    Some(result)
}

fn shifted_saved_bbox(
    path: &std::path::Path,
    shift: [f64; 2],
    size: (u32, u32),
) -> Result<String, NativeError> {
    use std::fmt::Write as _;

    let boxes = lisca_workspace::parse_bbox_csv(path)
        .map_err(|error| NativeError::invalid_input(error.to_string()))?;
    let mut csv = String::from("roi,x,y,w,h\n");
    for bbox in boxes {
        let [x, y, w, h] =
            crate::align::translate_box([bbox.x, bbox.y, bbox.w, bbox.h], shift, size).ok_or_else(
                || {
                    NativeError::invalid_input(format!(
                        "The reference correction places ROI {} outside the frame.",
                        bbox.roi
                    ))
                },
            )?;
        writeln!(csv, "{},{x},{y},{w},{h}", bbox.roi).expect("write to string");
    }
    Ok(csv)
}

fn execute(core: &NativeRuntime, generation: &AtomicU64, op: Op) -> ReplyKind {
    match op {
        Op::Summary { path } => ReplyKind::Summary(core.open_workspace(&path)),
        Op::ReadAssay { path } => ReplyKind::Assay(core.read_assay(&path)),
        Op::SaveAssay {
            path,
            json,
            creating,
        } => {
            if creating {
                match std::path::Path::new(&path).join("assay.json").try_exists() {
                    Ok(false) => {}
                    Ok(true) => return ReplyKind::SaveAssay(Err(NativeError::invalid_input(
                        "This folder already contains an assay. Open it from Assay or choose a different output folder.",
                    ))),
                    Err(error) => return ReplyKind::SaveAssay(Err(NativeError::io(error.to_string()))),
                }
            }
            ReplyKind::SaveAssay(core.save_assay(lisca_native::SaveAssayInputV2 {
                workspace_path: path,
                json,
            }))
        }
        Op::InspectSource { source, workspace } => {
            ReplyKind::Source(core.inspect_source(source.clone()).and_then(|mut axes| {
                let crop_scope_error = match workspace {
                    Some(path) => lisca_native::Workspace::open(path)?
                        .scope_source_preview(&source, &mut axes)?,
                    None => None,
                };
                Ok(InspectedSource {
                    axes,
                    crop_scope_error,
                })
            }))
        }
        Op::InspectMetadataSource { source } => {
            ReplyKind::MetadataSource(core.inspect_source(source))
        }
        Op::LoadFrame { source, frame } => ReplyKind::Frame(core.load_frame(source, frame)),
        Op::DetectGrid { input } => ReplyKind::Detection(core.detect_grid(input)),
        Op::Variation { frame, patterns } => ReplyKind::Variation(
            lisca::aligner::variation_scores(&frame.pixels, frame.width, frame.height, &patterns),
        ),
        Op::SaveBbox {
            mut input,
            reuse_bbox,
            frame_size,
            shift,
        } => ReplyKind::SaveBbox((|| {
            if reuse_bbox {
                let path = lisca_workspace::bbox_csv_path(&input.workspace_path, input.pos);
                input.csv = match frame_size.filter(|_| shift != [0.0; 2]) {
                    Some(size) => shifted_saved_bbox(&path, shift, size)?,
                    None => std::fs::read_to_string(path)
                        .map_err(|error| NativeError::io(error.to_string()))?,
                };
            }
            core.save_bbox(input)
        })()),
        Op::ScanRoiWorkspace { path } => ReplyKind::RoiScan(core.scan_roi_workspace(&path)),
        Op::LoadRoiFrame { path, frame } => ReplyKind::RoiFrame(core.load_roi_frame(&path, frame)),
        Op::LoadAnnotation { path, frame } => {
            ReplyKind::Annotation(core.load_roi_annotation(&path, frame))
        }
        Op::SaveAnnotation { input } => ReplyKind::SaveAnnotation(core.save_roi_annotation(input)),
        Op::LoadLabels { path } => ReplyKind::Labels(core.list_annotation_labels(&path)),
        Op::SaveLabels { path, labels } => {
            ReplyKind::SaveLabels(core.save_annotation_labels(&path, labels))
        }
        Op::SmartSegment { input } => ReplyKind::SmartSegment(core.smart_segment(input)),
        Op::StartCrop {
            request,
            generation: submitted,
        } => {
            match start_fenced(
                generation,
                submitted,
                || core.start_crop(request),
                |started| started.request_id.as_str(),
                |request_id| {
                    let _ = core.cancel_crop(request_id);
                },
            ) {
                Some(result) => ReplyKind::CropStarted(result),
                None => ReplyKind::Superseded,
            }
        }
        Op::CancelCrop { request_id } => ReplyKind::CropCancelled(core.cancel_crop(&request_id)),
        Op::StartAnalysis {
            request,
            generation: submitted,
        } => {
            match start_fenced(
                generation,
                submitted,
                || core.start_analysis(request),
                |progress| progress.request_id.as_str(),
                |request_id| {
                    let _ = core.cancel_analysis(request_id);
                },
            ) {
                Some(result) => ReplyKind::AnalysisStarted(result),
                None => ReplyKind::Superseded,
            }
        }
        Op::CancelAnalysis { request_id } => {
            ReplyKind::AnalysisCancelled(core.cancel_analysis(&request_id))
        }
        Op::AnalysisLatest { path } => ReplyKind::AnalysisLatest(core.analysis_latest(&path)),
        Op::AnalysisResults { path } => ReplyKind::AnalysisResults(core.analysis_results(&path)),
        Op::AnalysisRunManifest { path } => {
            ReplyKind::AnalysisRunManifest(core.analysis_run_manifest(&path))
        }
        Op::AnalysisPlotPreview { workspace, path } => {
            ReplyKind::AnalysisPlotPreview(crate::analysis::decode_plot(&workspace, &path))
        }
        Op::SaveResultPdf {
            workspace,
            path,
            pages,
        } => ReplyKind::ResultPdf(crate::analysis::pdf::save(&workspace, path, &pages)),
        Op::InferenceHealth => ReplyKind::InferenceHealth(core.inference_health()),
        Op::InferenceConfigure { config } => {
            ReplyKind::InferenceConfigured(core.configure_inference(config))
        }
        Op::InferenceReferencesList { query } => {
            ReplyKind::InferenceReferences(core.list_reference_sets(query))
        }
        Op::InferenceReferencesBuild { request } => {
            ReplyKind::InferenceReferencesBuilt(core.build_references(request))
        }
    }
}

/// A mask as bytes for the worker: kept here so the app does not duplicate the
/// core's PNG contract in its UI modules.
pub fn mask_input(width: u32, height: u32, bytes: Vec<u8>) -> AnnotationMaskV2 {
    AnnotationMaskV2 {
        width,
        height,
        format: "png".to_string(),
        bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queued_start_for_an_older_generation_never_calls_the_core() {
        let generation = AtomicU64::new(2);
        let mut planned = false;
        let outcome: Option<Result<String, ()>> = start_fenced(
            &generation,
            1,
            || {
                planned = true;
                Ok("crop-1".to_string())
            },
            |started| started.as_str(),
            |_| panic!("a start that never ran cannot be cancelled"),
        );
        assert!(outcome.is_none());
        assert!(!planned);
    }

    #[test]
    fn a_workspace_switch_during_planning_cancels_the_just_started_request() {
        let generation = AtomicU64::new(4);
        let mut cancelled = Vec::new();
        let outcome: Option<Result<String, ()>> = start_fenced(
            &generation,
            4,
            || {
                // The switch lands while the core is still planning.
                generation.fetch_add(1, Ordering::SeqCst);
                Ok("crop-4".to_string())
            },
            |started| started.as_str(),
            |request_id| cancelled.push(request_id.to_string()),
        );
        assert_eq!(outcome, Some(Ok("crop-4".to_string())));
        assert_eq!(cancelled, vec!["crop-4".to_string()]);
    }

    #[test]
    fn an_unchanged_generation_starts_and_does_not_cancel() {
        let generation = AtomicU64::new(7);
        let mut cancelled = false;
        let outcome: Option<Result<String, ()>> = start_fenced(
            &generation,
            7,
            || Ok("analysis-7".to_string()),
            |started| started.as_str(),
            |_| cancelled = true,
        );
        assert_eq!(outcome, Some(Ok("analysis-7".to_string())));
        assert!(!cancelled);
    }

    #[test]
    fn a_stale_crop_op_returns_superseded_without_reaching_the_runtime() {
        let core = NativeRuntime::try_new().expect("runtime");
        let generation = AtomicU64::new(1);
        let kind = execute(
            &core,
            &generation,
            Op::StartCrop {
                request: rt::CropRequestV1 {
                    output_format: None,
                    overwrite: true,
                    positions: vec![0],
                    request_id: "stale-crop".to_string(),
                    source: rt::CropSourceV1::Folder {
                        path: "/missing".to_string(),
                        subfolder_template: "Pos{p}".to_string(),
                        filename_template: "{t}.png".to_string(),
                    },
                    workspace_path: "/missing".to_string(),
                },
                generation: 0,
            },
        );
        assert!(matches!(kind, ReplyKind::Superseded));
        assert!(core.list_tasks().expect("tasks").is_empty());
    }
}
