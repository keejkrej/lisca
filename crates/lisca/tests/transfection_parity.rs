//! Transfection analysis parity tests against reference formulas.
//!
//! Stage functions dispatch into the `lisca-transfection` git crate.
//! Tolerance constants: see `docs/analysis/parity.md` and
//! `tests/support/transfection_reference.rs`.

mod support;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use csv::ReaderBuilder;
use lisca::analysis::array::{masked_roi_stats, trapezoidal_integral};
use lisca::analysis::assays::transfection::{run_auc, run_fit, run_traces, run_traces_with_mode};
use lisca::analysis::sample::build_sample_mapping;
use lisca::domain::AssayJsonFile;
use tempfile::tempdir;

use support::transfection_fixture::{
    foreground_pixel, SyntheticWorkspace, AMPLITUDE, BASELINE, INTERVAL_MINUTES, ONSET_MINUTES,
};
use support::transfection_reference::{
    approx_eq, integrate_trace, masked_roi_metrics, AUC_REL_TOL, FIT_CLI_REL_TOL, FIT_REL_TOL,
};

fn read_assay_json(workspace: &Path) -> AssayJsonFile {
    let contents = fs::read_to_string(workspace.join("assay.json")).expect("assay.json");
    serde_json::from_str(&contents).expect("parse assay.json")
}

fn read_results_csv(path: &Path) -> (Vec<String>, Vec<HashMap<String, String>>) {
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .from_path(path)
        .expect("open csv");
    let headers: Vec<String> = reader
        .headers()
        .expect("headers")
        .iter()
        .map(str::to_string)
        .collect();
    let rows = reader
        .records()
        .map(|record| {
            let record = record.expect("record");
            headers
                .iter()
                .zip(record.iter())
                .map(|(header, value)| (header.clone(), value.to_string()))
                .collect()
        })
        .collect();
    (headers, rows)
}

fn parse_f64(raw: &str) -> f64 {
    raw.trim().parse().expect("float column")
}

#[test]
fn masked_roi_stats_match_transfection_reference() {
    let frame = synthetic_frame(1);
    let mask = center_mask();
    let rust = masked_roi_stats(&frame, &mask).expect("stats");
    let (area, intensity, background, corrected) = masked_roi_metrics(&frame, &mask);
    assert_eq!(rust.area, area);
    assert!(approx_eq(rust.intensity, intensity, AUC_REL_TOL));
    assert!(approx_eq(rust.background, background, AUC_REL_TOL));
    assert!(approx_eq(rust.corrected, corrected, AUC_REL_TOL));
}

#[test]
fn trapezoidal_integral_matches_transfection_reference() {
    let times = [0.0, 1.0, 2.0, 3.0];
    let values = [10.0, 46.114, 23.534, 14.979];
    let rust = trapezoidal_integral(&times, &values);
    let reference = integrate_trace(&times, &values, 1.0);
    assert!(approx_eq(rust, reference, AUC_REL_TOL));
}

#[test]
fn traces_stage_matches_reference_metrics() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    let assay = read_assay_json(&fixture.root);
    let mapping = build_sample_mapping(&assay).expect("mapping");

    run_traces(&fixture.root, &mapping, 1).expect("traces");

    let csv_path = fixture.root.join("analysis").join("Pos1").join("ch1.csv");
    assert!(csv_path.is_file(), "expected {}", csv_path.display());

    let (_, rows) = read_results_csv(&csv_path);
    let expected = fixture.expected_trace_rows();
    assert_eq!(rows.len(), expected.len());

    for (row, (roi, t, area, background, sum, corrected)) in rows.iter().zip(expected) {
        assert_eq!(row["roi"], roi.to_string());
        assert_eq!(row["t"], t.to_string());
        assert_eq!(row["area"], area.to_string());
        assert!(approx_eq(
            parse_f64(&row["background"]),
            background,
            AUC_REL_TOL
        ));
        assert!(approx_eq(parse_f64(&row["sum"]), sum, AUC_REL_TOL));
        assert!(approx_eq(
            parse_f64(&row["corrected"]),
            corrected,
            AUC_REL_TOL
        ));
    }
}

#[test]
fn full_frame_traces_measure_every_crop_pixel_without_masks() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    // Full-frame mode must not consult mask stacks.
    fs::remove_dir_all(fixture.root.join("mask")).expect("drop mask stacks");
    let assay = read_assay_json(&fixture.root);
    let mapping = build_sample_mapping(&assay).expect("mapping");

    run_traces_with_mode(&fixture.root, &mapping, 1, true).expect("full-frame traces");

    let csv_path = fixture.root.join("analysis").join("Pos1").join("ch1.csv");
    assert!(csv_path.is_file(), "expected {}", csv_path.display());
    let (_, rows) = read_results_csv(&csv_path);
    assert_eq!(rows.len(), fixture.expected_trace_rows().len());
    // The fixture crops are 4x4, so a mask-free measurement covers 16 pixels.
    // The masked path would report 4 (the center 2x2 mask area).
    for row in rows {
        assert_eq!(row["area"], "16");
    }
}

#[test]
fn auc_stage_matches_reference_trapz() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    let assay = read_assay_json(&fixture.root);
    let mapping = build_sample_mapping(&assay).expect("mapping");
    run_traces(&fixture.root, &mapping, 1).expect("traces");

    run_auc(&fixture.root, INTERVAL_MINUTES).expect("auc");
    let csv_path = fixture.root.join("analysis").join("Pos1").join("auc.csv");
    let (_, rows) = read_results_csv(&csv_path);
    assert_eq!(rows.len(), 1);

    let trace_path = fixture.root.join("analysis").join("Pos1").join("ch1.csv");
    let (_, ts_rows) = read_results_csv(&trace_path);
    let mut trace_times = Vec::new();
    let mut trace_values = Vec::new();
    for row in ts_rows {
        trace_times.push(parse_f64(&row["t"]));
        trace_values.push(parse_f64(&row["corrected"]));
    }
    let expected_auc = integrate_trace(&trace_times, &trace_values, INTERVAL_MINUTES);

    let actual_auc = parse_f64(&rows[0]["auc"]);
    assert!(approx_eq(actual_auc, expected_auc, AUC_REL_TOL));
    assert_eq!(rows[0]["roi"], "1");
    assert!(!rows[0].contains_key("slide_channel"));
    assert!(!rows[0].contains_key("pos"));
}

#[test]
fn pipeline_resolves_folder_index_to_the_cropped_position() {
    let temp = tempdir().unwrap();
    let fixture = SyntheticWorkspace::build(temp.path());
    let root = &fixture.root;
    let assay_path = root.join("assay.json");
    let mut assay = read_assay_json(root);
    // The catalog contains only Pos1, selected by its zero-based index 0.
    assay.data = serde_json::from_value(serde_json::json!({
        "type": "folder", "path": root.join("roi"),
        "template": { "subfolder": "Pos{p}", "filename": "roi_{t}" }
    }))
    .unwrap();
    assay.position_index_version = Some(1);
    assay.samples.0[0].positions = "0".into();
    let original = serde_json::to_string(&assay).unwrap();
    fs::write(&assay_path, &original).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_lisca-analyze"))
        .arg("pipeline")
        .arg(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (_, rows) = read_results_csv(&root.join("analysis/Pos1/ch1.csv"));
    assert_eq!(rows.len(), fixture.expected_trace_rows().len());
    assert!(!root.join("analysis/Pos0").exists());
    assert_eq!(fs::read_to_string(assay_path).unwrap(), original);
}

#[test]
fn pipeline_rejects_stale_traces_for_a_missing_selected_crop() {
    let temp = tempdir().unwrap();
    let fixture = SyntheticWorkspace::build(temp.path());
    let root = &fixture.root;
    let mut assay = read_assay_json(root);
    let mapping = build_sample_mapping(&assay).unwrap();
    run_traces(root, &mapping, 1).unwrap();
    // Pos1 can still be measured. Only an old trace remains for Pos2.
    fs::rename(root.join("analysis/Pos1"), root.join("analysis/Pos2")).unwrap();
    let stale = root.join("analysis/Pos2/ch1.csv");
    let original = fs::read(&stale).unwrap();
    assay.samples.0[0].positions = "1,2".into();
    fs::write(root.join("assay.json"), serde_json::to_vec(&assay).unwrap()).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_lisca-analyze"))
        .arg("pipeline")
        .arg(root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("Pos2"), "{stderr}");
    assert_eq!(fs::read(stale).unwrap(), original);
    assert!(!root.join("analysis/Pos1/ch1.csv").exists());
    assert!(!root.join("analysis/Pos2/auc.csv").exists());
    assert!(lisca::analysis::published_generation(root)
        .unwrap()
        .is_none());
    assert!(!lisca::analysis::analysis_incomplete(root).unwrap());
}

#[test]
fn pipeline_ignores_retired_onset_setting() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    let assay_path = fixture.root.join("assay.json");
    let mut payload: serde_json::Value =
        serde_json::from_slice(&fs::read(&assay_path).expect("read assay")).expect("parse assay");
    payload["analysis"]["maxOnsetMinutes"] = serde_json::json!("obsolete");
    payload["analysis"]["skipSegment"] = serde_json::json!(true);
    fs::write(&assay_path, payload.to_string()).expect("write assay with legacy field");

    let output = Command::new(env!("CARGO_BIN_EXE_lisca-analyze"))
        .arg("pipeline")
        .arg(&fixture.root)
        .output()
        .expect("run pipeline");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(fixture.root.join("analysis/Pos1/fit.csv").is_file());
}

#[test]
fn fit_recovers_off_frame_onset_after_the_retired_cap() {
    let temp = tempdir().expect("tempdir");
    let pos = temp.path().join("analysis/Pos1");
    fs::create_dir_all(&pos).expect("position directory");
    let onset = 164.0;
    let mrna_rate = 0.034;
    let mut csv = csv::Writer::from_path(pos.join("ch1.csv")).expect("trace CSV");
    csv.write_record(["roi", "t", "corrected"]).expect("header");
    for frame in [15, 16, 18, 20, 23, 26, 28, 31, 35, 38] {
        let elapsed = (f64::from(frame) * INTERVAL_MINUTES - onset).max(0.0);
        let value = BASELINE + AMPLITUDE * (1.0 - (-mrna_rate * elapsed).exp());
        csv.serialize((1, frame, value)).expect("trace row");
    }
    csv.flush().expect("flush trace");

    run_fit(temp.path(), INTERVAL_MINUTES, 1).expect("fit");
    let (_, rows) = read_results_csv(&pos.join("fit.csv"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["success"], "true");
    assert!(approx_eq(
        parse_f64(&rows[0]["onset_time"]),
        onset,
        FIT_REL_TOL
    ));
}

#[test]
fn fit_cli_no_longer_exposes_onset_override() {
    let cli = env!("CARGO_BIN_EXE_lisca-analyze");
    let help = Command::new(cli).arg("--help").output().expect("run help");
    assert!(help.status.success());
    assert!(!String::from_utf8_lossy(&help.stderr).contains("--max-onset-minutes"));

    for args in [
        ["fit", "--max-onset-minutes", "0"],
        ["fit", "--max-onset-minutes=0", "."],
    ] {
        let output = Command::new(cli).args(args).output().expect("run fit");
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--max-onset-minutes was removed"));
    }
}

#[test]
fn fit_stage_recovers_known_saturating_trace() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    let assay = read_assay_json(&fixture.root);
    let mapping = build_sample_mapping(&assay).expect("mapping");
    run_traces(&fixture.root, &mapping, 1).expect("traces");

    run_fit(&fixture.root, INTERVAL_MINUTES, 1).expect("fit");
    let csv_path = fixture.root.join("analysis").join("Pos1").join("fit.csv");
    let (_, rows) = read_results_csv(&csv_path);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row["success"], "true");

    assert_eq!(parse_f64(&row["protein_lifetime"]), 0.0);
    for (column, expected) in [
        ("baseline_intensity", BASELINE),
        ("onset_time", ONSET_MINUTES),
        ("mrna_lifetime", INTERVAL_MINUTES),
        (
            "expression_rate",
            AMPLITUDE * std::f64::consts::LN_2 / INTERVAL_MINUTES,
        ),
    ] {
        let actual = parse_f64(&row[column]);
        assert!(
            approx_eq(actual, expected, FIT_REL_TOL),
            "{column}: {actual} vs {expected}"
        );
    }
}

/// Optional end-to-end check against the sibling transfection Python CLI.
#[test]
#[ignore = "requires ../lisca-transfection-assay (or ../transfection) and uv; run with `cargo test -p lisca -- --ignored`"]
fn transfection_csvs_match_transfection_cli() {
    let temp = tempdir().expect("tempdir");
    let fixture = SyntheticWorkspace::build(temp.path());
    let assay = read_assay_json(&fixture.root);
    let mapping = build_sample_mapping(&assay).expect("mapping");
    run_traces(&fixture.root, &mapping, 1).expect("lisca traces");

    let transfection_root = transfection_repo_root();
    assert!(
        transfection_root.join("pyproject.toml").is_file(),
        "missing transfection repo at {}",
        transfection_root.display()
    );

    let workspace = fixture.root.display().to_string();
    let interval = INTERVAL_MINUTES.to_string();

    run_transfection(
        &transfection_root,
        "auc",
        &workspace,
        &[("--interval", &interval)],
    );
    let transfection_auc = fixture.root.join("analysis").join("Pos1").join("auc.csv");
    let transfection_auc_golden = fs::read_to_string(&transfection_auc).expect("transfection auc");

    fs::remove_file(&transfection_auc).ok();
    run_auc(&fixture.root, INTERVAL_MINUTES).expect("lisca auc");
    let lisca_auc = fs::read_to_string(&transfection_auc).expect("lisca auc");
    assert!(!lisca_auc.is_empty());
    let lisca_rows = normalize_auc_csv(&lisca_auc);
    let tf_rows = normalize_auc_csv(&transfection_auc_golden);
    assert_eq!(lisca_rows.len(), tf_rows.len());
    for (lisca_row, tf_row) in lisca_rows.iter().zip(tf_rows.iter()) {
        assert_eq!(lisca_row.0, tf_row.0);
        assert!(approx_eq(lisca_row.1, tf_row.1, AUC_REL_TOL));
    }

    run_transfection(
        &transfection_root,
        "fit",
        &workspace,
        &[("--interval", &interval)],
    );
    let transfection_fit = fixture.root.join("analysis").join("Pos1").join("fit.csv");
    let transfection_fit_golden = fs::read_to_string(&transfection_fit).expect("transfection fit");

    fs::remove_file(&transfection_fit).ok();
    run_fit(&fixture.root, INTERVAL_MINUTES, 1).expect("lisca fit");
    let lisca_fit = fs::read_to_string(&transfection_fit).expect("lisca fit");
    compare_fit_csvs(&lisca_fit, &transfection_fit_golden);
}

fn transfection_repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/lisca → repo root → sibling assay package
    let primary = manifest.join("../../../lisca-transfection-assay");
    let fallback = manifest.join("../../../transfection");
    if primary.join("pyproject.toml").is_file() {
        primary
    } else if fallback.join("pyproject.toml").is_file() {
        fallback
    } else {
        primary
    }
}

fn run_transfection(repo: &Path, command: &str, workspace: &str, extra_args: &[(&str, &str)]) {
    let mut cmd = Command::new("uv");
    cmd.current_dir(repo)
        .arg("run")
        .arg("transfection")
        .arg(command)
        .arg(workspace);
    for (flag, value) in extra_args {
        cmd.arg(*flag).arg(*value);
    }
    let output = cmd.output().expect("spawn transfection");
    assert!(
        output.status.success(),
        "transfection {command} failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn compare_fit_csvs(lisca_csv: &str, transfection_csv: &str) {
    let lisca_path = std::env::temp_dir().join("lisca_fit_compare.csv");
    let tf_path = std::env::temp_dir().join("transfection_fit_compare.csv");
    fs::write(&lisca_path, lisca_csv).expect("write temp lisca fit");
    fs::write(&tf_path, transfection_csv).expect("write temp transfection fit");
    compare_csv_numeric(
        &lisca_path,
        &tf_path,
        &[
            "baseline_intensity",
            "onset_time",
            "expression_rate",
            "mrna_lifetime",
            "protein_lifetime",
        ],
        FIT_CLI_REL_TOL,
    );
}

fn normalize_auc_csv(csv: &str) -> Vec<(String, f64)> {
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .from_reader(csv.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .expect("headers")
        .iter()
        .map(str::to_string)
        .collect();
    let roi_index = headers
        .iter()
        .position(|header| header == "roi")
        .expect("roi");
    let auc_index = headers
        .iter()
        .position(|header| header == "auc")
        .expect("auc");
    reader
        .records()
        .map(|record| {
            let record = record.expect("record");
            (
                record[roi_index].to_string(),
                record[auc_index].parse().expect("auc"),
            )
        })
        .collect()
}

fn compare_csv_numeric(path: &Path, reference_path: &Path, columns: &[&str], rel_tol: f64) {
    let (_, actual_rows) = read_results_csv(path);
    let (_, reference_rows) = read_results_csv(reference_path);
    assert_eq!(actual_rows.len(), reference_rows.len());
    for (actual, reference) in actual_rows.iter().zip(reference_rows) {
        assert_eq!(actual["roi"], reference["roi"]);
        assert!(actual["success"].eq_ignore_ascii_case("true"));
        assert!(reference["success"].eq_ignore_ascii_case("true"));
        for column in columns {
            let actual_value = parse_f64(actual.get(*column).expect("column"));
            let reference_value = parse_f64(reference.get(*column).expect("column"));
            assert!(
                approx_eq(actual_value, reference_value, rel_tol),
                "{column}: {actual_value} vs {reference_value}"
            );
        }
    }
}

fn center_mask() -> Vec<bool> {
    let mut mask = vec![false; 16];
    for y in 1..3 {
        for x in 1..3 {
            mask[y * 4 + x] = true;
        }
    }
    mask
}

fn synthetic_frame(frame_index: u32) -> Vec<f64> {
    let foreground = foreground_pixel(frame_index);
    let mut frame = vec![10.0; 16];
    for y in 1..3 {
        for x in 1..3 {
            frame[y * 4 + x] = f64::from(foreground);
        }
    }
    frame
}
