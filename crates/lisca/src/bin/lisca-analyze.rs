//! Assay analysis CLI. Transfection stages dispatch into `lisca-transfection`.
//! `killing-death-reporter` and `killing-engagement` dispatch into
//! `lisca-killing` and take a workspace path only. `lnp-binding` dispatches
//! into `lisca-binding` and takes a workspace path only. `killing-death-reporter`
//! requires `assay.json` type `killing-death-reporter`.
//!
//! ```text
//! cargo run -p lisca --bin lisca-analyze -- --help
//! cargo run -p lisca --release --bin lisca-analyze -- auc ~/data/TF84
//! cargo run -p lisca --release --bin lisca-analyze -- pipeline ~/data/TF84
//! cargo run -p lisca --bin lisca-analyze -- killing-death-reporter ~/data/killing_pi
//! cargo run -p lisca --bin lisca-analyze -- killing-engagement ~/data/killing_tcell
//! cargo run -p lisca --bin lisca-analyze -- lnp-binding ~/data/lnp_binding
//! ```
//!
//! Requires the `app` feature (default). Config is `assay.json` only.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{Instant, SystemTime};

use lisca::analysis::assays::binding;
use lisca::analysis::assays::killing::{
    death_reporter as killing, engagement as killing_engagement,
};
use lisca::analysis::assays::transfection::{
    default_fit_jobs, default_jobs, default_traces_jobs, interval_minutes,
    publish_sample_tables_xlsx, publish_sample_traces_xlsx, run_auc, run_fit, run_plot_auc,
    run_plot_fit, run_plot_traces, run_segment, run_sync_with_mode, run_traces_with_mode,
    skip_segment, SegmentBackend, SegmentOptions,
};
use lisca::analysis::excluded_rois::apply_to_workspace;
use lisca::analysis::sample::{
    build_sample_mapping, load_mapping_for_workspace, resolve_assay_path, SampleMapping,
};
use lisca::analysis::{self, OutputSnapshot};
use lisca::domain::{AssayJsonFile, AssayType};

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help();
        return Ok(());
    }

    let command = args[0].as_str();
    let rest = &args[1..];
    match command {
        "segment" => cmd_segment(rest),
        "traces" => cmd_traces(rest),
        "auc" => cmd_auc(rest),
        "fit" => cmd_fit(rest),
        "plot-traces" => cmd_plot_traces(rest),
        "plot-auc" => cmd_plot_auc(rest),
        "plot-fit" => cmd_plot_fit(rest),
        "pipeline" | "analyze" | "all" => cmd_pipeline(rest),
        "killing-death-reporter" => cmd_killing_death_reporter(rest),
        "killing-engagement" => cmd_killing_engagement(rest),
        "lnp-binding" => cmd_lnp_binding(rest),
        other => Err(format!(
            "unknown command {other:?}\n\nRun `lisca-analyze --help` for usage."
        )),
    }
}

fn print_help() {
    eprintln!(
        "\
lisca-analyze — assay CLI
  segment | traces | auc | fit | plot-traces | plot-auc | plot-fit | pipeline
  killing-death-reporter <workspace>
  killing-engagement <workspace>
  lnp-binding <workspace>

Transfection stages call `lisca-transfection`. `killing-death-reporter` and
`killing-engagement` call `lisca-killing` and take a workspace path only.
`lnp-binding` calls `lisca-binding` and takes a workspace path only.
`killing-death-reporter` requires assay.json type `killing-death-reporter`. This binary does not
run the classifier and has no `fluorescence`, `clean`, or `predict` command.

Usage:
  lisca-analyze <command> [options] <workspace>
  lisca-analyze killing-death-reporter <workspace>
  lisca-analyze killing-engagement <workspace>
  lisca-analyze lnp-binding <workspace>

Commands (transfection stage names):
  segment           Masks → mask/PosN/ (Otsu local-variation segmentation)
  traces            Intensity traces → analysis/Pos{{n}}/ch{{n}}.csv
  auc               Trapezoidal AUC → analysis/Pos{{n}}/auc.csv
  fit               Two-exponential kinetic fit → analysis/Pos{{n}}/fit.csv
  plot-traces       Per-sample traces/area PNGs + xlsx under results/<sample>/
  plot-auc          Cross-sample AUC boxplot at results/auc.png
  plot-fit          Parameter boxplots at results/ + per-sample fit/scatter packs
  pipeline          Full LiSCA order from assay.json
                    (aliases: analyze, all)

  killing-death-reporter
                    Killing (death reporter): fluorescence CSVs, traces.xlsx,
                    traces.png, traces_shared_y.png, traces_summary.png,
                    traces_summary_shared_y.png, and automatic viability results.
                    Set analysis.piIntensityThreshold in assay.json to add
                    pi_threshold_curve.csv and pi_threshold_curve.png.
  killing-engagement
                    Killing (engagement): engagement.csv, engagement_summary.csv,
                    the engagement workbooks, engagement_traces.png,
                    engagement_traces_shared_y.png, engagement_traces_summary.png,
                    engagement_traces_summary_shared_y.png
  lnp-binding
                    LNP binding: spots.csv, binding.csv, binding_summary.csv,
                    the binding workbooks, binding_traces.png,
                    binding_traces_shared_y.png, binding_traces_summary.png,
                    binding_traces_summary_shared_y.png. assay.json type `lnp-binding`.

Transfection stage options (not accepted by killing-death-reporter, killing-engagement, or lnp-binding):
  --assay PATH            assay.json (default: <workspace>/assay.json)
  --interval MINUTES      frame interval (default: assay.json interval.value/unit)
  (traces/pipeline whole-ROI mode is controlled by assay.json
   analysis.skipSegment, not a CLI flag)
  --variation-radius N    segment local-variation radius (default: 2)
  --gaussian-sigma F      segment Gaussian sigma (default: 1.0)
  --backend otsu          segment backend (default: otsu)
  --force, -f             segment: overwrite existing masks
  --columns N             plot grid columns (default: 3)

Parallel stages always use available CPU cores (no --jobs).

Examples:
  lisca-analyze auc ~/data/TF84
  lisca-analyze pipeline ~/data/TF84
  lisca-analyze killing-death-reporter ~/data/killing_pi
  lisca-analyze killing-engagement ~/data/killing_tcell
  lisca-analyze lnp-binding ~/data/lnp_binding
"
    );
}

fn cmd_segment(args: &[String]) -> Result<(), String> {
    reject_removed_jobs_flag(args)?;
    let workspace = require_workspace(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(&workspace, assay.as_deref())?;
    let backend = match flag_value(args, "--backend") {
        Some(value) => SegmentBackend::parse(value)?,
        None => SegmentBackend::Otsu,
    };
    let options = SegmentOptions {
        variation_radius: flag_u32(args, "--variation-radius")?.unwrap_or(2),
        gaussian_sigma: flag_f64(args, "--gaussian-sigma")?.unwrap_or(1.0),
        force: has_flag(args, "--force") || has_flag(args, "-f"),
        jobs: default_jobs(),
        backend,
    };
    if options.gaussian_sigma < 0.0 {
        return Err("--gaussian-sigma must be >= 0".to_string());
    }
    eprintln!(
        "segment workspace={} assay={} backend={:?} jobs={} force={}",
        workspace.display(),
        resolve_assay_path(&workspace, assay.as_deref()).display(),
        options.backend,
        options.jobs,
        options.force
    );
    run_analysis_with_mask_overwrite(&workspace, "segment", None, options.force, || {
        run_segment(&workspace, &mapping, &options)
    })
}

fn cmd_traces(args: &[String]) -> Result<(), String> {
    reject_removed_jobs_flag(args)?;
    let workspace = require_workspace(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(&workspace, assay.as_deref())?;
    let jobs = default_traces_jobs();
    let full_frame = load_assay_json(&workspace)
        .map(|assay| skip_segment(&assay))
        .unwrap_or(false);
    eprintln!(
        "traces workspace={} assay={} jobs={} full_frame={full_frame}",
        workspace.display(),
        resolve_assay_path(&workspace, assay.as_deref()).display(),
        jobs
    );
    run_analysis(&workspace, "traces", None, || {
        run_traces_with_mode(&workspace, &mapping, jobs, full_frame)
    })
}

/// Post-filter before a summary/replot stage: drop excluded-ROI rows from
/// the per-Position CSVs the stage is about to read. No-op without an
/// `analysis/excluded-rois.json`.
fn apply_cli_exclusions(workspace: &Path, args: &[String]) -> Result<(), String> {
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(workspace, assay.as_deref())?;
    let dropped = apply_to_workspace(workspace, &mapping)?;
    if dropped > 0 {
        eprintln!("excluded-rois: dropped {dropped} row(s)");
    }
    Ok(())
}

fn cmd_auc(args: &[String]) -> Result<(), String> {
    let workspace = require_workspace(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let interval = resolve_interval(&workspace, args)?;
    eprintln!("auc workspace={} interval={interval}", workspace.display());
    run_analysis(&workspace, "auc", None, || {
        apply_cli_exclusions(&workspace, args)?;
        run_auc(&workspace, interval)?;
        Ok(())
    })
}

fn cmd_fit(args: &[String]) -> Result<(), String> {
    reject_removed_jobs_flag(args)?;
    reject_removed_onset_flag(args)?;
    let workspace = require_workspace(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let interval = resolve_interval(&workspace, args)?;
    let jobs = default_fit_jobs();
    eprintln!(
        "fit workspace={} interval={interval} jobs={jobs}",
        workspace.display()
    );
    run_analysis(&workspace, "fit", None, || {
        apply_cli_exclusions(&workspace, args)?;
        run_fit(&workspace, interval, jobs)?;
        Ok(())
    })
}

fn cmd_plot_traces(args: &[String]) -> Result<(), String> {
    let workspace = require_workspace_or_analysis_dir(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(&workspace, assay.as_deref())?;
    let interval = resolve_interval(&workspace, args)?;
    let columns = flag_usize(args, "--columns")?;
    if columns == Some(0) {
        return Err("--columns must be >= 1".to_string());
    }
    eprintln!(
        "plot-traces workspace={} interval={interval} columns={}",
        workspace.display(),
        columns
            .map(|value| value.to_string())
            .unwrap_or_else(|| "auto".to_string())
    );
    run_analysis(&workspace, "plot-traces", None, || {
        apply_cli_exclusions(&workspace, args)?;
        publish_sample_traces_xlsx(&workspace, &mapping)?;
        run_plot_traces(&workspace, &mapping, interval, columns)
    })
}

fn cmd_plot_auc(args: &[String]) -> Result<(), String> {
    let workspace = require_workspace_or_results_parent(args, "auc.csv")?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    migrate_workspace(&workspace)?;
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(&workspace, assay.as_deref())?;
    eprintln!("plot-auc workspace={}", workspace.display());
    run_analysis(&workspace, "plot-auc", None, || {
        apply_cli_exclusions(&workspace, args)?;
        publish_sample_tables_xlsx(&workspace, &mapping, "auc")?;
        run_plot_auc(&workspace, &mapping)
    })
}

fn cmd_plot_fit(args: &[String]) -> Result<(), String> {
    let workspace = require_workspace_or_results_parent(args, "fit.csv")?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    migrate_workspace(&workspace)?;
    let assay = flag_path(args, "--assay");
    let mapping = load_mapping_for_workspace(&workspace, assay.as_deref())?;
    let interval = resolve_interval(&workspace, args)?;
    let columns = flag_usize(args, "--columns")?;
    if columns == Some(0) {
        return Err("--columns must be >= 1".to_string());
    }
    eprintln!(
        "plot-fit workspace={} interval={interval} columns={}",
        workspace.display(),
        columns
            .map(|value| value.to_string())
            .unwrap_or_else(|| "auto".to_string())
    );
    run_analysis(&workspace, "plot-fit", None, || {
        apply_cli_exclusions(&workspace, args)?;
        publish_sample_tables_xlsx(&workspace, &mapping, "fit")?;
        run_plot_fit(&workspace, &mapping, interval, columns)
    })
}

fn cmd_pipeline(args: &[String]) -> Result<(), String> {
    reject_removed_jobs_flag(args)?;
    reject_removed_onset_flag(args)?;
    let workspace = require_workspace(args)?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let mut assay = load_assay_json(&workspace)?;
    let interval = interval_minutes(&assay)?;
    let full_frame = skip_segment(&assay);
    eprintln!(
        "pipeline workspace={} assayType={:?} interval={interval} full_frame={full_frame}",
        workspace.display(),
        assay.type_
    );
    // The transfection sidecar reads sample numbers as physical PosN IDs.
    // Use the same resolved IDs for computation and publication, without
    // rewriting the stored source indices in assay.json.
    let mapping = build_sample_mapping(&assay)?;
    // The trace writer skips missing positions, but later stages would still
    // consume their old CSVs. Check every resolved crop before any writes.
    if assay.type_ == AssayType::Transfection {
        for position in mapping.positions() {
            let directory = lisca_workspace::roi_pos_dir(&workspace, position);
            if !directory.is_dir() {
                return Err(format!(
                    "Missing crop directory {}. Crop Pos{position} before running analysis.",
                    directory.display()
                ));
            }
        }
    }
    for (row, sample) in assay.samples.0.iter_mut().zip(&mapping) {
        row.positions = sample
            .positions
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
    }
    assay.position_index_version = None;
    run_analysis_with_mask_overwrite(
        &workspace,
        "pipeline",
        Some((assay.type_, mapping)),
        false,
        || run_sync_with_mode(&workspace, &assay, full_frame),
    )
}

fn cmd_killing_death_reporter(args: &[String]) -> Result<(), String> {
    let workspace = workspace_path_only(args, "killing-death-reporter")?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = load_assay_json(&workspace)?;
    if assay.type_ != AssayType::KillingDeathReporter {
        return Err(format!(
            "lisca-analyze killing-death-reporter requires assay.json type killing-death-reporter, found {}",
            assay.type_
        ));
    }
    run_analysis(&workspace, "killing-death-reporter", Some(&assay), || {
        killing::run_sync(&workspace, &assay)
    })
}

fn cmd_killing_engagement(args: &[String]) -> Result<(), String> {
    let workspace = workspace_path_only(args, "killing-engagement")?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = load_assay_json(&workspace)?;
    if assay.type_ != AssayType::KillingEngagement {
        return Err(format!(
            "lisca-analyze killing-engagement requires assay.json type killing-engagement, found {}",
            assay.type_
        ));
    }
    run_analysis(&workspace, "killing-engagement", Some(&assay), || {
        killing_engagement::run_sync(&workspace, &assay)
    })
}

fn cmd_lnp_binding(args: &[String]) -> Result<(), String> {
    let workspace = workspace_path_only(args, "lnp-binding")?;
    let _workspace_lock = lisca::aligner::lock_analysis_workspace(&workspace)?;
    let assay = load_assay_json(&workspace)?;
    if assay.type_ != AssayType::LnpBinding {
        return Err(format!(
            "lisca-analyze lnp-binding requires assay.json type lnp-binding, found {}",
            assay.type_
        ));
    }
    run_analysis(&workspace, "lnp-binding", Some(&assay), || {
        binding::run_sync(&workspace, &assay)
    })
}

/// One workspace directory and no flags. A dashed argument is an error before
/// the workspace is read, because `first_positional` would skip it.
fn workspace_path_only(args: &[String], command: &str) -> Result<PathBuf, String> {
    if args.iter().any(|arg| arg.starts_with('-')) || args.len() != 1 {
        return Err(format!("{command} takes only a workspace path"));
    }
    let path = PathBuf::from(&args[0]);
    if !path.is_dir() {
        return Err(format!("workspace is not a directory: {}", path.display()));
    }
    migrate_workspace(&path)?;
    Ok(path)
}

// Segmentation can replace mask TIFFs without changing a single result CSV
// or PNG. Include those inputs when deciding whether old traces still apply.
fn mask_snapshot(workspace: &Path) -> std::io::Result<BTreeMap<PathBuf, (SystemTime, u64)>> {
    let mut files = BTreeMap::new();
    let directory = lisca_workspace::mask_dir(workspace);
    if !directory.try_exists()? {
        return Ok(files);
    }
    for pos in fs::read_dir(directory)? {
        let pos = pos?;
        if !pos.file_type()?.is_dir() || !pos.file_name().to_string_lossy().starts_with("Pos") {
            continue;
        }
        for entry in fs::read_dir(pos.path())? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_file() {
                files.insert(entry.path(), (metadata.modified()?, metadata.len()));
            }
        }
    }
    Ok(files)
}

// The command owns the same workspace lock as the app through publication.
// Standalone stages can update only part of an app run, whereas a complete
// assay can publish its own generation when no app-only exclusions apply.
fn run_analysis(
    workspace: &Path,
    label: &str,
    complete_assay: Option<&AssayJsonFile>,
    work: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let resolved = complete_assay
        .map(|assay| build_sample_mapping(assay).map(|mapping| (assay.type_, mapping)))
        .transpose()?;
    run_analysis_with_mask_overwrite(workspace, label, resolved, false, work)
}

fn run_analysis_with_mask_overwrite(
    workspace: &Path,
    label: &str,
    complete_assay: Option<(AssayType, SampleMapping)>,
    force_masks: bool,
    work: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let started = Instant::now();
    let pending = analysis::analysis_incomplete(workspace)?;
    let mapping = complete_assay.as_ref().map(|(_, mapping)| mapping);
    let app_run = analysis::published_generation(workspace)?.is_some();
    let legacy_results = !app_run
        && !pending
        && label == "segment"
        && !analysis::workspace_analysis_manifest(workspace)?.is_empty();
    if mapping.is_none() && !app_run && !pending && !legacy_results {
        // Keep the existing standalone, stage-by-stage workflow.
        work()?;
    } else {
        let exclusions = mapping
            .map(|mapping| analysis::excluded_rois::load_for_mapping(workspace, mapping))
            .transpose()?
            .is_some_and(|doc| !doc.excluded.is_empty());
        let before = OutputSnapshot::capture(workspace)?;
        if let Some((assay_type, mapping)) = &complete_assay {
            before.validate_inputs(workspace, mapping, *assay_type)?;
        }
        let masks = || {
            matches!(label, "segment" | "pipeline")
                .then(|| mask_snapshot(workspace))
                .transpose()
                .map_err(|error| format!("Cannot inspect segmentation masks: {error}"))
        };
        let previous_masks = masks()?;
        let owner = analysis::analysis_update_owner(workspace)?;
        analysis::begin_analysis_update(workspace)?;
        let result = work();
        // A forced rewrite can replace pixels without changing the file size
        // or the timestamp on a coarse filesystem. Keep such runs pending.
        if !force_masks
            && before == OutputSnapshot::capture(workspace)?
            && previous_masks == masks()?
        {
            if let Some(owner) = owner {
                analysis::claim_analysis_update(workspace, Some(&owner), false)?;
            } else if !pending {
                analysis::finish_analysis_update(workspace)?;
            }
        } else if let (Ok(()), Some(mapping), false) = (&result, mapping, exclusions) {
            before.publish(workspace, mapping, &uuid::Uuid::new_v4().to_string())?;
            analysis::finish_analysis_update(workspace)?;
        } else {
            let reason = if exclusions {
                "The standalone pipeline does not apply the app's saved ROI exclusions."
            } else {
                "This command changed only part of the analysis."
            };
            eprintln!("{reason} Files remain on disk. Run the full analysis in the LiSCA app to publish current results.");
        }
        result?;
    }
    eprintln!("{label} done in {:.2}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn reject_removed_jobs_flag(args: &[String]) -> Result<(), String> {
    if has_flag(args, "--jobs") || args.iter().any(|arg| arg.starts_with("--jobs=")) {
        return Err(
            "--jobs was removed; parallel stages always use available CPU cores".to_string(),
        );
    }
    Ok(())
}

fn reject_removed_onset_flag(args: &[String]) -> Result<(), String> {
    if args
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == "--max-onset-minutes" || arg.starts_with("--max-onset-minutes="))
    {
        return Err("--max-onset-minutes was removed".to_string());
    }
    Ok(())
}

fn require_workspace(args: &[String]) -> Result<PathBuf, String> {
    let path = first_positional(args).ok_or_else(|| {
        "missing WORKSPACE path (directory with assay.json / roi/ / analysis/)".to_string()
    })?;
    let path = PathBuf::from(path);
    if !path.is_dir() {
        return Err(format!("workspace is not a directory: {}", path.display()));
    }
    migrate_workspace(&path)?;
    Ok(path)
}

/// Rewrite old on-disk names (e.g. `assay.json` samples by slide channel)
/// before any stage reads the workspace.
fn migrate_workspace(workspace: &Path) -> Result<(), String> {
    lisca::migrations::migrate_workspace(workspace).map(|_| ())
}

/// Accept either `<workspace>` or `<workspace>/analysis` (sidecar plot-traces shape).
fn require_workspace_or_analysis_dir(args: &[String]) -> Result<PathBuf, String> {
    let path = require_workspace(args)?;
    let dir_name = path.file_name().and_then(|n| n.to_str());
    if dir_name == Some("analysis") {
        let workspace = path
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "analysis path has no parent workspace".to_string())?;
        migrate_workspace(&workspace)?;
        return Ok(workspace);
    }
    Ok(path)
}

/// Accept a workspace directory or an analysis/results CSV path.
fn require_workspace_or_results_parent(
    args: &[String],
    file_name: &str,
) -> Result<PathBuf, String> {
    let raw = first_positional(args)
        .ok_or_else(|| format!("missing WORKSPACE or analysis/PosN/{file_name} path"))?;
    let path = PathBuf::from(raw);
    if path.is_file() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name != file_name {
            return Err(format!("expected {file_name}, got {}", path.display()));
        }
        // analysis/PosN/auc.csv → workspace, or legacy results/auc.csv → workspace
        let parent = path
            .parent()
            .ok_or_else(|| format!("{} has no parent", path.display()))?;
        let grandparent = parent
            .parent()
            .ok_or_else(|| format!("{} has no workspace parent", path.display()))?;
        if parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("Pos"))
        {
            return grandparent
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| format!("{} has no workspace parent", path.display()));
        }
        return Ok(grandparent.to_path_buf());
    }
    if !path.is_dir() {
        return Err(format!(
            "path is not a directory or file: {}",
            path.display()
        ));
    }
    Ok(path)
}

fn resolve_interval(workspace: &Path, args: &[String]) -> Result<f64, String> {
    if let Some(value) = flag_f64(args, "--interval")? {
        if value <= 0.0 {
            return Err("--interval must be > 0".to_string());
        }
        return Ok(value);
    }
    let assay = load_assay_json(workspace)?;
    // Transfection assay defaults to 10 min when interval.value is missing.
    interval_minutes(&assay)
}

fn load_assay_json(workspace: &Path) -> Result<AssayJsonFile, String> {
    let path = workspace.join("assay.json");
    let contents = fs::read_to_string(&path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    serde_json::from_str(&contents)
        .map_err(|error| format!("invalid assay.json {}: {error}", path.display()))
}

fn first_positional(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--" {
            return args.get(i + 1).map(String::as_str);
        }
        if arg.starts_with('-') {
            if arg.contains('=') {
                i += 1;
                continue;
            }
            // boolean flags without values
            if matches!(arg, "-f" | "--force" | "-h" | "--help") {
                i += 1;
                continue;
            }
            i += 2;
            continue;
        }
        return Some(arg);
    }
    None
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

fn flag_path(args: &[String], name: &str) -> Option<PathBuf> {
    flag_value(args, name).map(PathBuf::from)
}

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(rest) = arg.strip_prefix(&format!("{name}=")) {
            return Some(rest);
        }
        if arg == name {
            return args.get(i + 1).map(String::as_str);
        }
        i += 1;
    }
    None
}

fn flag_f64(args: &[String], name: &str) -> Result<Option<f64>, String> {
    match flag_value(args, name) {
        None => Ok(None),
        Some(raw) => raw
            .parse::<f64>()
            .map(Some)
            .map_err(|_| format!("invalid {name} value: {raw}")),
    }
}

fn flag_u32(args: &[String], name: &str) -> Result<Option<u32>, String> {
    match flag_value(args, name) {
        None => Ok(None),
        Some(raw) => raw
            .parse::<u32>()
            .map(Some)
            .map_err(|_| format!("invalid {name} value: {raw}")),
    }
}

fn flag_usize(args: &[String], name: &str) -> Result<Option<usize>, String> {
    match flag_value(args, name) {
        None => Ok(None),
        Some(raw) => raw
            .parse::<usize>()
            .map(Some)
            .map_err(|_| format!("invalid {name} value: {raw}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assay_json(assay_type: &str, interval_value: &str) -> String {
        format!(
            r#"{{
                "type": "{assay_type}",
                "name": "cli",
                "workspace": {{ "path": "" }},
                "data": {{ "type": "folder", "path": "", "template": {{ "subfolder": "", "filename": "" }} }},
                "interval": {{ "value": {interval_value}, "unit": "minute" }},
                "samples": [{{ "name": "tcells", "positions": "1" }}],
                "analysis": {{ "channels": {{ "segmentation": 0, "signal": [1] }} }}
            }}"#
        )
    }

    fn write_assay(root: &Path, assay_type: &str, interval_value: &str) {
        fs::write(
            root.join("assay.json"),
            assay_json(assay_type, interval_value),
        )
        .unwrap();
    }

    #[test]
    fn wrong_assay_type_writes_nothing() {
        let killing_on_transfection = tempfile::tempdir().unwrap();
        let root = killing_on_transfection.path();
        write_assay(root, "transfection", "2.75");
        let error = cmd_killing_death_reporter(&[root.display().to_string()]).unwrap_err();
        assert_eq!(
            error,
            "lisca-analyze killing-death-reporter requires assay.json type killing-death-reporter, found transfection"
        );
        assert!(!root.join("analysis").exists());
        assert!(!root.join("results").exists());

        let engagement_on_killing = tempfile::tempdir().unwrap();
        let root = engagement_on_killing.path();
        write_assay(root, "killing-death-reporter", "2.75");
        let error = cmd_killing_engagement(&[root.display().to_string()]).unwrap_err();
        assert_eq!(
            error,
            "lisca-analyze killing-engagement requires assay.json type killing-engagement, found killing-death-reporter"
        );
        assert!(!root.join("analysis").exists());
        assert!(!root.join("results").exists());

        let binding_on_engagement = tempfile::tempdir().unwrap();
        let root = binding_on_engagement.path();
        write_assay(root, "killing-engagement", "2.75");
        let error = cmd_lnp_binding(&[root.display().to_string()]).unwrap_err();
        assert_eq!(
            error,
            "lisca-analyze lnp-binding requires assay.json type lnp-binding, found killing-engagement"
        );
        assert!(!root.join("analysis").exists());
        assert!(!root.join("results").exists());
    }

    #[test]
    fn missing_or_non_positive_interval_writes_nothing() {
        let missing = tempfile::tempdir().unwrap();
        let root = missing.path();
        write_assay(root, "killing-death-reporter", "null");
        let error = cmd_killing_death_reporter(&[root.display().to_string()]).unwrap_err();
        assert_eq!(error, "invalid interval.value/unit in assay.json");
        assert!(!root.join("analysis").exists());

        let non_positive = tempfile::tempdir().unwrap();
        let root = non_positive.path();
        write_assay(root, "killing-engagement", "0");
        let error = cmd_killing_engagement(&[root.display().to_string()]).unwrap_err();
        assert_eq!(error, "invalid interval.value/unit in assay.json");
        assert!(!root.join("analysis").exists());

        let binding_zero = tempfile::tempdir().unwrap();
        let root = binding_zero.path();
        write_assay(root, "lnp-binding", "0");
        let error = cmd_lnp_binding(&[root.display().to_string()]).unwrap_err();
        assert_eq!(error, "invalid interval.value/unit in assay.json");
        assert!(!root.join("analysis").exists());
    }

    #[test]
    fn dashed_arguments_are_rejected_before_the_workspace_is_read() {
        assert_eq!(
            cmd_killing_death_reporter(&["--interval".into(), "10".into()]).unwrap_err(),
            "killing-death-reporter takes only a workspace path"
        );
        assert_eq!(
            cmd_killing_death_reporter(&["--interval=10".into()]).unwrap_err(),
            "killing-death-reporter takes only a workspace path"
        );
        assert_eq!(
            cmd_killing_engagement(&["--assay".into(), "/tmp/other.json".into(), "/tmp/ws".into()])
                .unwrap_err(),
            "killing-engagement takes only a workspace path"
        );
        assert_eq!(
            cmd_killing_engagement(&["-f".into(), "/tmp/ws".into()]).unwrap_err(),
            "killing-engagement takes only a workspace path"
        );
        assert_eq!(
            cmd_lnp_binding(&["--interval".into(), "1".into()]).unwrap_err(),
            "lnp-binding takes only a workspace path"
        );
    }

    fn write_pages(path: &Path, pages: &[Vec<u8>]) {
        let file = fs::File::create(path).expect("create tiff");
        let mut encoder = tiff::encoder::TiffEncoder::new(file).expect("encoder");
        for page in pages {
            let image = encoder
                .new_image::<tiff::encoder::colortype::Gray8>(2, 2)
                .expect("gray image");
            image.write_data(page).expect("write page");
        }
    }

    /// TCZYX: channel 0 then channel 1 at each time. Engagement reads channel 0
    /// as the tumor mask and channel 1 as the engager signal.
    fn write_two_channel_position(workspace: &Path) {
        let pos_dir = workspace.join("roi/Pos1");
        fs::create_dir_all(&pos_dir).unwrap();
        write_pages(
            &pos_dir.join("Roi0.tif"),
            &[
                vec![255; 4],
                vec![1, 2, 3, 40],
                vec![255; 4],
                vec![10, 10, 10, 10],
            ],
        );
        let index = serde_json::json!({
            "position": 1,
            "axisOrder": "TCZYX",
            "channelCount": 2,
            "timeCount": 2,
            "zCount": 1,
            "rois": [{
                "roi": 0,
                "fileName": "Roi0.tif",
                "bbox": { "roi": 0, "x": 0, "y": 0, "w": 2, "h": 2 }
            }]
        });
        fs::write(
            pos_dir.join("index.json"),
            serde_json::to_string(&index).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn standalone_segment_respects_a_crop_publication_lock() {
        let workspace = tempfile::tempdir().unwrap();
        let lock =
            std::fs::File::create_new(workspace.path().join(".lisca-crop-analysis.lock")).unwrap();
        lock.try_lock_shared().unwrap();
        let args = [workspace.path().display().to_string()];
        let error = cmd_segment(&args).unwrap_err();
        assert!(error.contains("crop publication"), "{error}");
        assert!(!workspace.path().join("mask").exists());
    }

    #[test]
    fn standalone_segmentation_invalidates_traces_only_when_it_writes_a_mask() {
        for app_run in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let workspace = root.path();
            write_assay(workspace, "transfection", "2.75");
            write_two_channel_position(workspace);
            fs::create_dir_all(workspace.join("mask/Pos1")).unwrap();
            let mask = workspace.join("mask/Pos1/Roi0.tif");
            write_pages(&mask, &[vec![255; 4], vec![255; 4]]);
            let before = fs::read(&mask).unwrap();
            let snapshot = OutputSnapshot::capture(workspace).unwrap();
            fs::create_dir_all(workspace.join("analysis/Pos1")).unwrap();
            let traces = workspace.join("analysis/Pos1/ch1.csv");
            fs::write(&traces, "previous traces").unwrap();
            if app_run {
                let mapping = load_mapping_for_workspace(workspace, None).unwrap();
                snapshot
                    .publish(workspace, &mapping, &uuid::Uuid::new_v4().to_string())
                    .unwrap();
            }
            let mut args = vec![
                workspace.display().to_string(),
                "--gaussian-sigma=0.25".into(),
            ];
            cmd_segment(&args).unwrap();
            assert_eq!(fs::read(&mask).unwrap(), before);
            assert!(analysis::published_file(workspace, &traces).unwrap());
            args.push("--force".into());
            cmd_segment(&args).unwrap();
            assert_ne!(fs::read(mask).unwrap(), before);
            assert!(!analysis::published_file(workspace, &traces).unwrap());
            assert_eq!(fs::read_to_string(traces).unwrap(), "previous traces");
        }
    }

    #[test]
    fn forced_segmentation_cannot_republish_traces_on_a_coarse_timestamp() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path();
        let _lock = lisca::aligner::lock_analysis_workspace(workspace).unwrap();
        fs::create_dir_all(workspace.join("analysis/Pos1")).unwrap();
        fs::write(workspace.join("analysis/Pos1/ch1.csv"), "previous traces").unwrap();
        fs::create_dir_all(workspace.join("mask/Pos1")).unwrap();
        let mask = workspace.join("mask/Pos1/Roi1.tif");
        fs::write(&mask, [0, 0, 1, 1]).unwrap();
        let original_time = mask.metadata().unwrap().modified().unwrap();
        run_analysis_with_mask_overwrite(workspace, "segment", None, true, || {
            fs::write(&mask, [1, 1, 0, 0]).unwrap();
            fs::File::options()
                .write(true)
                .open(&mask)
                .unwrap()
                .set_modified(original_time)
                .unwrap();
            Ok(())
        })
        .unwrap();
        assert!(analysis::analysis_incomplete(workspace).unwrap());
    }

    #[test]
    fn cli_publication_preserves_no_ops_and_hides_partial_writes() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path();
        let _lock = lisca::aligner::lock_analysis_workspace(workspace).unwrap();
        let assay = serde_json::from_str(&assay_json("transfection", "2.75")).unwrap();
        let csv = workspace.join("analysis/Pos1/ch1.csv");
        fs::create_dir_all(csv.parent().unwrap()).unwrap();
        let complete = |content: &str| {
            run_analysis(workspace, "pipeline", Some(&assay), || {
                fs::write(&csv, content).map_err(|error| error.to_string())
            })
        };
        let exclusions = workspace.join("analysis/excluded-rois.json");
        fs::write(&exclusions, r#"{"version":1,"excluded":[]}"#).unwrap();
        complete("first").unwrap();
        let first = analysis::published_generation(workspace).unwrap().unwrap();
        assert!(analysis::published_file(workspace, &csv).unwrap());
        run_analysis(workspace, "traces", None, || Ok(())).unwrap();
        assert!(run_analysis(workspace, "traces", None, || Err("early".into())).is_err());
        assert_eq!(
            analysis::published_generation(workspace).unwrap(),
            Some(first.clone())
        );
        assert!(analysis::published_file(workspace, &csv).unwrap());
        run_analysis(workspace, "traces", None, || {
            fs::write(&csv, "partial write").unwrap();
            Err("failed after write".into())
        })
        .unwrap_err();
        assert!(!analysis::published_file(workspace, &csv).unwrap());
        assert_eq!(fs::read_to_string(&csv).unwrap(), "partial write");
        let interrupted = uuid::Uuid::new_v4().to_string();
        analysis::claim_analysis_update(workspace, Some(&interrupted), false).unwrap();
        run_analysis(workspace, "segment", None, || Ok(())).unwrap();
        assert!(analysis::analysis_incomplete(workspace).unwrap());
        assert_eq!(
            analysis::analysis_update_owner(workspace).unwrap(),
            Some(interrupted)
        );
        complete("recovered").unwrap();
        assert!(analysis::published_file(workspace, &csv).unwrap());
        assert_ne!(
            analysis::published_generation(workspace).unwrap(),
            Some(first)
        );
        fs::write(
            &exclusions,
            r#"{"version":1,"excluded":[{"sample":"tcells","pos":1,"roi":1}]}"#,
        )
        .unwrap();
        complete("standalone pipeline").unwrap();
        assert!(!analysis::published_file(workspace, &csv).unwrap());
        assert_eq!(fs::read_to_string(csv).unwrap(), "standalone pipeline");
    }

    #[test]
    fn cli_rejects_stale_channels_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path();
        let _lock = lisca::aligner::lock_analysis_workspace(workspace).unwrap();
        let assay = serde_json::from_str(&assay_json("transfection", "2.75")).unwrap();
        let stale = workspace.join("analysis/Pos1/ch5.csv");
        fs::create_dir_all(stale.parent().unwrap()).unwrap();
        fs::write(&stale, "old channel").unwrap();
        let error = run_analysis(workspace, "pipeline", Some(&assay), || {
            panic!("must not run")
        })
        .unwrap_err();
        assert!(error.contains("ch5.csv"));
        assert_eq!(fs::read_to_string(stale).unwrap(), "old channel");
        assert!(!analysis::analysis_incomplete(workspace).unwrap());
    }

    #[test]
    fn killing_engagement_writes_the_trace_png_and_the_summary_csv() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        write_assay(root, "killing-engagement", "2.75");
        write_two_channel_position(root);

        cmd_killing_engagement(&[root.display().to_string()]).unwrap();

        assert!(analysis::published_generation(root).unwrap().is_some());
        assert!(!analysis::analysis_incomplete(root).unwrap());
        assert!(root.join("results/tcells/engagement_traces.png").is_file());
        assert!(root.join("analysis/Pos1/engagement_summary.csv").is_file());
    }

    #[test]
    fn killing_death_reporter_uses_the_pi_cutoff_from_assay_json() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let mut assay: serde_json::Value =
            serde_json::from_str(&assay_json("killing-death-reporter", "2.75")).unwrap();
        assay["analysis"]["piIntensityThreshold"] = serde_json::json!(20);
        fs::write(root.join("assay.json"), assay.to_string()).unwrap();
        write_two_channel_position(root);

        cmd_killing_death_reporter(&[root.display().to_string()]).unwrap();

        let curve = fs::read_to_string(root.join("results/pi_threshold_curve.csv")).unwrap();
        let rows: Vec<_> = curve.lines().skip(1).collect();
        assert_eq!(
            rows,
            ["tcells,0,0,1,0,1,0,100,20", "tcells,1,2.75,1,1,0,100,0,20"]
        );
        assert!(root.join("results/pi_threshold_curve.png").is_file());
        assert!(root.join("results/survival_curve.png").is_file());
    }
}
