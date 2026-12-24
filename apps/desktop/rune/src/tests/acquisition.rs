//! Private acquisitions are opt-in. Run through scripts/qa/desktop.sh.
use super::*;
use std::fs;

fn enter(rt: &mut Runtime<Desktop>, field: &str, value: &str) {
    tap(rt, field);
    command_key(rt, rune::Key::Command('a'));
    rt.paste(value);
    rt.frame(0.05);
}

fn choose(rt: &mut Runtime<Desktop>, key: &str, path: &Path) {
    tap(rt, key);
    assert!(rt.file_dialog().is_some(), "missing dialog for {key}");
    rt.resolve_file_dialog(Some(path.into())).unwrap();
    rt.frame(0.05);
}

fn fresh_window() -> Runtime<Desktop> {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((2100.0, 1950.0), 1.0);
    rt.frame(0.1);
    rt
}

fn new_transfection(source: &Path, output: &Path, position: usize) -> Runtime<Desktop> {
    assert!(fs::read_dir(output).unwrap().next().is_none());
    let mut rt = fresh_window();
    tap(&mut rt, "workspace-assay-transfection");
    tap(&mut rt, "workspace-new");
    enter(&mut rt, "metadata-name", "Fresh acquisition");
    choose(&mut rt, "metadata-output-browse", output);
    tap(&mut rt, "metadata-source-browse");
    if source.is_dir() {
        enter(
            &mut rt,
            "metadata-source-filename",
            "img_channel{c}_position{p}_time{t}_z{z}.tif",
        );
        choose(&mut rt, "metadata-source-folder-picker", source);
    } else {
        choose(&mut rt, "metadata-source-file-picker", source);
    }
    enter(&mut rt, "metadata-interval", "10");
    tap(&mut rt, "metadata-interval-unit");
    tap(&mut rt, "metadata-interval-minute");
    enter(&mut rt, "metadata-segmentation-channel", "0");
    enter(&mut rt, "metadata-signal-channels", "1");
    tap(&mut rt, "metadata-add-sample");
    enter(&mut rt, "metadata-sample-0-name", "Sample A");
    let deadline = Instant::now() + Duration::from_secs(60);
    while rt.find("metadata-sample-0-pick").is_none() {
        assert!(
            Instant::now() < deadline && rt.find("metadata-inspect-error").is_none(),
            "source scan failed: {}",
            rt.state.metadata.draft.text
        );
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    tap(&mut rt, "metadata-sample-0-pick");
    tap(&mut rt, &format!("metadata-sample-0-position-{position}"));
    tap(&mut rt, "metadata-save");
    pump_until(
        &mut rt,
        |s| !s.metadata.saving && !s.workspace.loading,
        "save",
    );
    assert_eq!(rt.state.metadata.error, None);
    assert_eq!(rt.state.workspace.error, None);
    let assay: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("assay.json")).unwrap()).unwrap();
    assert_eq!(assay["data"]["path"], source.to_str().unwrap());
    assert_eq!(assay["samples"][0]["positions"], position.to_string());
    assert_eq!(
        assay["analysis"]["channels"],
        serde_json::json!({"segmentation":0, "signal":[1]})
    );
    assert_eq!(
        assay["interval"],
        serde_json::json!({"unit":"minute","value":10.0})
    );
    tap(&mut rt, "nav-align");
    pump_until(
        &mut rt,
        |s| {
            assert_eq!(s.align.source_error, None);
            assert_eq!(s.align.frame_error, None);
            s.align.frame.is_some()
        },
        "source frame",
    );
    let frame = rt.state.align.frame.as_ref().unwrap();
    assert_eq!((frame.width, frame.height), (2048, 2044));
    rt
}

#[test]
#[ignore = "requires private transfection TIFFs"]
fn new_tiff_folder_through_pdf() {
    let root = PathBuf::from(std::env::var_os("LISCA_FIXTURE_ROOT").unwrap());
    let baseline: serde_json::Value = serde_json::from_slice(
        &fs::read(root.join("tiff.json"))
            .expect("install the private tiff.json under LISCA_FIXTURE_ROOT"),
    )
    .expect("invalid private tiff.json");
    let first_corrected = baseline["desktop_first_corrected"]
        .as_f64()
        .expect("missing numeric desktop_first_corrected in tiff.json");
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("Raw images");
    let output = tmp.path().join("New workspace");
    fs::create_dir_all(source.join("Pos67")).unwrap();
    fs::create_dir(&output).unwrap();
    let frames = [0, 36, 72, 108, 144, 180];
    for time in frames {
        for channel in [0, 1] {
            let file = format!("Pos67/img_channel{channel:03}_position067_time{time:09}_z000.tif");
            fs::copy(root.join("raw/transfection").join(&file), source.join(file)).unwrap();
        }
    }
    let mut rt = new_transfection(&source, &output, 0);
    let axes = rt.state.align.axes.as_ref().unwrap();
    assert_eq!(axes.positions, [67]);
    assert_eq!(axes.times, frames);
    assert_eq!(axes.channels, [0, 1]);
    tap(&mut rt, "align-detect");
    pump_until(
        &mut rt,
        |s| {
            assert_eq!(s.align.detection_error, None);
            s.align.detection.is_some()
        },
        "grid detection",
    );
    // Select a bounded subset with the same canvas stroke an operator uses.
    tap(&mut rt, "align-exclude-all");
    tap(&mut rt, "align-edit");
    draw_path(
        &mut rt,
        "align-canvas",
        &[(0.15, 0.15), (0.85, 0.85), (0.15, 0.85), (0.85, 0.15)],
    );
    tap(&mut rt, "align-save");
    pump_until(
        &mut rt,
        |s| {
            assert_eq!(s.align.save_error, None);
            s.align.save_status.is_some()
        },
        "grid save",
    );
    let boxes = fs::read_to_string(output.join("bbox/Pos67.csv")).unwrap();
    let n = boxes.lines().skip(1).count();
    assert_eq!(n, 40, "unexpected grid selection");
    tap(&mut rt, "align-crop-start");
    pump_until(
        &mut rt,
        |s| {
            assert_eq!(s.align.crop.error, None);
            s.align.crop.progress.as_ref().is_some_and(|p| {
                assert_eq!(p.error, None);
                p.status == CropStatusV1::Completed
            })
        },
        "crop",
    );
    tap(&mut rt, "nav-annotate");
    pump_until(&mut rt, |s| s.annotate.frame.is_some(), "cropped frame");
    tap(&mut rt, "annotate-analysis");
    assert_eq!(rt.state.route(), Route::Analysis);
    pump_until(
        &mut rt,
        |s| {
            assert_eq!(s.analysis.error, None);
            s.analysis.progress.as_ref().is_some_and(|p| {
                assert_eq!(p.error, None);
                p.status == lisca_native::runtime::AnalysisStatusV1::Completed
            }) && s.analysis.displayed_publication.is_some()
        },
        "analysis",
    );
    let table = fs::read_to_string(output.join("analysis/Pos67/ch1.csv")).unwrap();
    let mut rows = table.lines();
    assert_eq!(rows.next(), Some("roi,t,area,background,sum,corrected"));
    let mut expected = (0..n)
        .flat_map(|roi| frames.map(|t| (roi, t)))
        .collect::<std::collections::BTreeSet<_>>();
    let mut positive = false;
    for row in rows {
        let mut fields = row.split(',');
        let roi = fields.next().unwrap().parse().unwrap();
        let t = fields.next().unwrap().parse().unwrap();
        assert!(expected.remove(&(roi, t)), "unexpected measurement {row}");
        let mut numbers = fields.map(|v| v.parse::<f64>().unwrap());
        let [area, background, total, corrected] = std::array::from_fn(|_| numbers.next().unwrap());
        assert!(corrected.is_finite() && corrected == total - background * area);
        positive |= area > 0. && corrected > 0.;
        if (roi, t) == (0, 0) {
            assert_eq!(
                corrected, first_corrected,
                "unexpected first corrected signal"
            );
        }
    }
    assert!(positive && expected.is_empty());
    assert!(lisca::analysis::published_generation(&output)
        .unwrap()
        .is_some());
    let publication = rt.state.analysis.displayed_publication.clone().unwrap();
    let file = tmp.path().join("Report.pdf");
    tap(&mut rt, "close-shell-dialog");
    assert!(!crate::analysis::pdf::pages(&rt.state.analysis).is_empty());
    choose(&mut rt, "analysis-save-pdf", &file);
    pump_until(&mut rt, |s| s.analysis.export_token.is_none(), "PDF export");
    assert_eq!(rt.state.analysis.export_error, None);
    let pdf = fs::read(file).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&pdf).contains("/Subtype /Image"));
    drop(rt);
    let mut rt = fresh_window();
    choose(&mut rt, "workspace-open", &output);
    pump_until(
        &mut rt,
        |s| s.metadata.document.is_some(),
        "reopened workspace",
    );
    tap(&mut rt, "nav-analysis");
    pump_until(
        &mut rt,
        |s| s.analysis.displayed_publication.is_some(),
        "reopened plot",
    );
    assert!(rt.state.analysis.displayed_publication == Some(publication));
    println!("QA-DESKTOP-03 PASS  New TIFF folder through analysis of {n} ROIs, PDF and reopen");
}

#[test]
#[ignore = "requires private ND2"]
fn new_nd2_file_through_align() {
    let root = PathBuf::from(std::env::var_os("LISCA_FIXTURE_ROOT").unwrap());
    let manifest = root.join("nd2.json");
    let config: serde_json::Value = if manifest.is_file() {
        serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap()
    } else {
        serde_json::Value::Null
    };
    let input = |key: &str, name: &str| {
        std::env::var(key)
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                config[name]
                    .as_str()
                    .unwrap_or_else(|| panic!("missing {key} or nd2.json {name}"))
                    .into()
            })
    };
    let source = PathBuf::from(input("LISCA_QA_ND2", "source"));
    let output = tempfile::tempdir().unwrap();
    let rt = new_transfection(&source, output.path(), 1);
    let axes = rt.state.align.axes.as_ref().unwrap();
    assert_eq!(axes.positions, [1]);
    assert_eq!(axes.times, (0..181).collect::<Vec<_>>());
    assert_eq!(axes.channels, [0, 1, 2]);
    assert_eq!(rt.state.align.pos, 1);
    let reference = lisca_native::Acquisition::open(lisca_native::SourceDescriptorV1::Folder {
        path: input("LISCA_QA_ND2_REFERENCE", "reference"),
        subfolder_template: String::new(),
        filename_template: "img_channel{c}_position{p}_time{t}_z{z}.tif".into(),
    });
    assert_eq!(rt.state.align.time, 180);
    let expected = reference
        .load_frame(lisca_native::FrameIndexV1 {
            pos: 1,
            time: 180,
            ..Default::default()
        })
        .unwrap();
    assert!(
        rt.state.align.frame.as_ref().unwrap().pixels == expected.pixels,
        "ND2 Align preview differs from the original Pos1 phase TIFF"
    );
    println!("QA-ND2-02 PASS  New ND2 acquisition through Align preview");
}
