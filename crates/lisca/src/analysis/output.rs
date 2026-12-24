use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::sample::{sample_pack_dirnames, SampleMapping};
use crate::domain::{AnalysisCsvFile, AssayType};

const PUBLICATION: &str = ".lisca-analysis-results.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct Publication {
    generation: String,
    files: BTreeSet<PathBuf>,
    samples: BTreeMap<String, Vec<u32>>,
    // Distinguish a stable inspector folder from a different sample whose
    // name happens to normalize to that folder on a later run.
    #[serde(default)]
    sample_names: BTreeMap<String, String>,
}

fn publication(workspace: &Path) -> Result<Option<Publication>, String> {
    let path = workspace.join(PUBLICATION);
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(format!("Expected a regular {PUBLICATION} file")),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not verify {PUBLICATION}: {error}")),
    }
    let json = fs::read(&path).map_err(|error| format!("Could not read {PUBLICATION}: {error}"))?;
    let record: Publication =
        serde_json::from_slice(&json).map_err(|error| format!("Invalid {PUBLICATION}: {error}"))?;
    uuid::Uuid::parse_str(&record.generation)
        .map_err(|error| format!("Invalid {PUBLICATION}: {error}"))?;
    Ok(Some(record))
}

/// Unique even where two process-local request counters coincide.
pub fn published_generation(workspace: &Path) -> Result<Option<String>, String> {
    Ok(publication(workspace)?.map(|record| record.generation))
}

pub(super) fn published_names(workspace: &Path) -> Result<BTreeMap<String, String>, String> {
    Ok(publication(workspace)?
        .map(|record| record.sample_names)
        .unwrap_or_default())
}

pub fn published_file(workspace: &Path, path: &Path) -> Result<bool, String> {
    if super::analysis_incomplete(workspace)? {
        return Ok(false);
    }
    let relative = path.strip_prefix(workspace).unwrap_or(path);
    Ok(publication(workspace)?.is_none_or(|record| record.files.contains(relative)))
}

pub fn workspace_analysis_manifest(workspace: &Path) -> Result<Vec<AnalysisCsvFile>, String> {
    if super::analysis_incomplete(workspace)? {
        return Ok(Vec::new());
    }
    let mut files = collect_outputs(workspace, false)?;
    if let Some(record) = publication(workspace)? {
        files.retain(|file| {
            Path::new(&file.path)
                .strip_prefix(workspace)
                .is_ok_and(|relative| record.files.contains(relative))
        });
    }
    if super::analysis_incomplete(workspace)? {
        files.clear();
    }
    Ok(files)
}

/// Assay writers reuse paths. Only publish files created or rewritten during
/// this attempt, and leave all older and user-supplied files on disk.
#[derive(PartialEq, Eq)]
pub struct OutputSnapshot(BTreeMap<PathBuf, (SystemTime, u64)>);

impl OutputSnapshot {
    /// Assay writers scan all Positions. Never pool an obsolete channel
    /// into a new fit, even if it survived a previous run.
    pub fn validate_inputs(
        &self,
        workspace: &Path,
        mapping: &SampleMapping,
        assay: AssayType,
    ) -> Result<(), String> {
        let analysis = workspace.join("analysis");
        for path in self.0.keys().filter(|path| path.starts_with(&analysis)) {
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            let channel = name
                .strip_prefix("ch")
                .and_then(|value| value.strip_suffix(".csv"))
                .and_then(|number| number.parse::<u32>().ok());
            let consumed = match assay {
                AssayType::Transfection => {
                    channel.is_some() || matches!(name, "auc.csv" | "fit.csv")
                }
                AssayType::KillingDeathReporter => channel.is_some(),
                AssayType::LnpBinding => matches!(name, "binding.csv" | "spots.csv"),
                AssayType::KillingEngagement => name == "engagement.csv",
            };
            if !consumed {
                continue;
            }
            let folder = path
                .parent()
                .and_then(Path::file_name)
                .and_then(|s| s.to_str());
            let pos = folder
                .and_then(|name| name.strip_prefix("Pos"))
                .and_then(|n| n.parse::<u32>().ok());
            // The assay reader parses numbers, so a stale ch01.csv or
            // Pos03/ch1.csv would silently count as a second current table.
            let canonical = pos.is_some_and(|p| folder == Some(format!("Pos{p}").as_str()))
                && channel.is_none_or(|ch| name == format!("ch{ch}.csv"));
            let expected = mapping.iter().any(|sample| {
                channel.is_none_or(|value| sample.signal.contains(&value))
                    && pos.is_some_and(|position| sample.positions.contains(&position))
            });
            if !canonical || !expected {
                return Err(format!(
                    "{} does not match the selected position and channel filenames. Use a fresh workspace for this selection.",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    pub fn capture(workspace: &Path) -> Result<Self, String> {
        publication(workspace)?;
        let mut files = BTreeMap::new();
        for file in collect_outputs(workspace, false)? {
            let path = PathBuf::from(file.path);
            let metadata = path
                .symlink_metadata()
                .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?;
            if !metadata.is_file() {
                return Err(format!(
                    "Expected a regular analysis output at {}",
                    path.display()
                ));
            }
            let modified = metadata
                .modified()
                .map_err(|error| format!("Cannot date {}: {error}", path.display()))?;
            files.insert(path, (modified, metadata.len()));
        }
        Ok(Self(files))
    }

    pub fn publish(
        &self,
        workspace: &Path,
        mapping: &SampleMapping,
        generation: &str,
    ) -> Result<(), String> {
        let folders = sample_pack_dirnames(mapping);
        let sample_names: BTreeMap<_, _> = folders
            .iter()
            .map(|(&index, folder)| (folder.clone(), mapping.0[index].name.clone()))
            .collect();
        let positions: BTreeSet<_> = mapping
            .positions()
            .into_iter()
            .map(|pos| format!("Pos{pos}"))
            .collect();
        let mut files = BTreeSet::new();
        for (path, stamp) in Self::capture(workspace)?.0 {
            if self.0.get(&path) == Some(&stamp) {
                continue;
            }
            let relative = path
                .strip_prefix(workspace)
                .map_err(|error| error.to_string())?;
            let Some(parent) = relative.parent() else {
                continue;
            };
            let directory = parent
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if parent == Path::new("results")
                || (parent.starts_with("results") && sample_names.contains_key(directory))
                || (parent.starts_with("analysis") && positions.contains(directory))
            {
                files.insert(relative.to_path_buf());
            }
        }
        let samples = folders
            .into_iter()
            .map(|(index, folder)| (folder, mapping.0[index].positions.clone()))
            .collect();
        let record = Publication {
            generation: generation.to_string(),
            files,
            samples,
            sample_names,
        };
        let bytes = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
        super::replace_file(&workspace.join(PUBLICATION), &bytes)
    }
}

fn collect_outputs(
    workspace: &Path,
    include_csv_contents: bool,
) -> Result<Vec<AnalysisCsvFile>, String> {
    let mut files = Vec::new();
    collect_position_csvs(
        &workspace.join("traces"),
        "traces",
        &mut files,
        include_csv_contents,
        CsvFilter::TracesOnly,
    )?;
    collect_position_csvs(
        &workspace.join("analysis"),
        "analysis",
        &mut files,
        include_csv_contents,
        CsvFilter::AllCsvs,
    )?;
    collect_csv_dir(
        &workspace.join("results"),
        "results",
        &mut files,
        include_csv_contents,
    )?;
    collect_plot_dir(&workspace.join("results"), &mut files)?;
    files.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then(left.file_name.cmp(&right.file_name))
    });
    Ok(files)
}

fn read_optional_dir(directory: &Path) -> Result<Option<fs::ReadDir>, String> {
    if directory.is_symlink() {
        return Err(format!(
            "Expected an unlinked output directory at {}",
            directory.display()
        ));
    }
    match fs::read_dir(directory) {
        Ok(entries) => Ok(Some(entries)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("failed to list {}: {error}", directory.display())),
    }
}

enum CsvFilter {
    TracesOnly,
    AllCsvs,
}

fn collect_position_csvs(
    directory: &Path,
    default_kind: &str,
    out: &mut Vec<AnalysisCsvFile>,
    include_csv_contents: bool,
    filter: CsvFilter,
) -> Result<(), String> {
    let Some(entries) = read_optional_dir(directory)? else {
        return Ok(());
    };

    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "failed to read an entry in {}: {error}",
                directory.display()
            )
        })?;
        let pos_dir = entry.path();
        if pos_dir.is_symlink() {
            return Err(format!(
                "Expected an unlinked position at {}",
                pos_dir.display()
            ));
        }
        if !pos_dir.is_dir() {
            continue;
        }
        let Some(pos_name) = pos_dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !pos_name.starts_with("Pos") {
            continue;
        }
        let children = fs::read_dir(&pos_dir)
            .map_err(|error| format!("failed to list {}: {error}", pos_dir.display()))?;
        for child in children {
            let child = child.map_err(|error| {
                format!("failed to read an entry in {}: {error}", pos_dir.display())
            })?;
            let path = child.path();
            if path.extension().is_none_or(|ext| ext != "csv") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let is_channel =
                stem.starts_with("ch") && stem[2..].chars().all(|c| c.is_ascii_digit());
            if matches!(filter, CsvFilter::TracesOnly) && !is_channel {
                continue;
            }
            let kind = if is_channel { "traces" } else { default_kind };
            let file_name = format!("{pos_name}/{stem}.csv");
            let csv = if include_csv_contents {
                fs::read_to_string(&path)
                    .map_err(|error| format!("failed to read {path:?}: {error}"))?
            } else {
                String::new()
            };
            out.push(AnalysisCsvFile {
                kind: kind.to_string(),
                file_name,
                path: path.to_string_lossy().to_string(),
                csv,
            });
        }
    }
    Ok(())
}

fn collect_csv_dir(
    directory: &Path,
    kind: &str,
    out: &mut Vec<AnalysisCsvFile>,
    include_csv_contents: bool,
) -> Result<(), String> {
    let Some(entries) = read_optional_dir(directory)? else {
        return Ok(());
    };

    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "failed to read an entry in {}: {error}",
                directory.display()
            )
        })?;
        let path = entry.path();
        let is_csv = path.extension().is_some_and(|ext| ext == "csv");
        if !is_csv {
            continue;
        }

        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        if file_name.is_empty() {
            continue;
        }

        let csv = if include_csv_contents {
            fs::read_to_string(&path)
                .map_err(|error| format!("failed to read {path:?}: {error}"))?
        } else {
            String::new()
        };
        out.push(AnalysisCsvFile {
            kind: kind.to_string(),
            file_name,
            path: path.to_string_lossy().to_string(),
            csv,
        });
    }
    Ok(())
}

fn collect_plot_dir(directory: &Path, out: &mut Vec<AnalysisCsvFile>) -> Result<(), String> {
    collect_plot_dir_at(directory, out, 0)
}

fn collect_plot_dir_at(
    directory: &Path,
    out: &mut Vec<AnalysisCsvFile>,
    depth: usize,
) -> Result<(), String> {
    const MAX_SAMPLE_DEPTH: usize = 1;
    let Some(entries) = read_optional_dir(directory)? else {
        return Ok(());
    };

    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "failed to read an entry in {}: {error}",
                directory.display()
            )
        })?;
        let path = entry.path();
        if path.is_symlink() {
            return Err(format!("Expected an unlinked result at {}", path.display()));
        }
        if path.is_dir() {
            if depth < MAX_SAMPLE_DEPTH {
                collect_plot_dir_at(&path, out, depth + 1)?;
            }
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "png") {
            continue;
        }

        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        if file_name.is_empty() {
            continue;
        }

        out.push(AnalysisCsvFile {
            kind: "plot".to_string(),
            file_name,
            path: path.to_string_lossy().to_string(),
            csv: String::new(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_signal_cannot_be_pooled_into_a_new_summary() {
        let workspace = tempfile::tempdir().unwrap();
        let dir = workspace.path().join("analysis/Pos3");
        fs::create_dir_all(&dir).unwrap();
        let stale = dir.join("ch2.csv");
        fs::write(&stale, "roi,t,corrected\n7,0,9\n").unwrap();
        let mapping = SampleMapping(vec![crate::analysis::sample::SampleAnalysis {
            name: "A".to_string(),
            positions: vec![3],
            signal: vec![1],
            segmentation: 0,
        }]);
        let before = OutputSnapshot::capture(workspace.path()).unwrap();
        let error = before
            .validate_inputs(workspace.path(), &mapping, AssayType::Transfection)
            .unwrap_err();
        assert!(error.contains("ch2.csv"), "{error}");
        before
            .validate_inputs(workspace.path(), &mapping, AssayType::LnpBinding)
            .unwrap();
        assert_eq!(
            fs::read_to_string(stale).unwrap(),
            "roi,t,corrected\n7,0,9\n"
        );
        fs::remove_file(dir.join("ch2.csv")).unwrap();
        let current = dir.join("ch1.csv");
        fs::write(&current, "roi,t,corrected\n8,0,1\n").unwrap();
        for alias in ["Pos3/ch01.csv", "Pos03/ch1.csv"] {
            let stale = workspace.path().join("analysis").join(alias);
            fs::create_dir_all(stale.parent().unwrap()).unwrap();
            fs::write(&stale, "roi,t,corrected\n7,0,9\n").unwrap();
            let error = OutputSnapshot::capture(workspace.path())
                .unwrap()
                .validate_inputs(workspace.path(), &mapping, AssayType::Transfection)
                .unwrap_err();
            assert!(error.contains(&stale.display().to_string()), "{error}");
            assert_eq!(
                fs::read_to_string(&current).unwrap(),
                "roi,t,corrected\n8,0,1\n"
            );
            assert_eq!(
                fs::read_to_string(&stale).unwrap(),
                "roi,t,corrected\n7,0,9\n"
            );
            fs::remove_file(stale).unwrap();
        }
        OutputSnapshot::capture(workspace.path())
            .unwrap()
            .validate_inputs(workspace.path(), &mapping, AssayType::Transfection)
            .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn linked_output_directories_are_rejected_before_measurement() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        let original = root.path().join("original");
        fs::create_dir(&original).unwrap();
        fs::write(original.join("ch1.csv"), "user data").unwrap();
        for folder in ["analysis/Pos3", "results/A"] {
            let link = workspace.join(folder);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&original, &link).unwrap();
            assert!(OutputSnapshot::capture(&workspace).is_err());
            fs::remove_file(link).unwrap();
        }
        assert_eq!(
            fs::read_to_string(original.join("ch1.csv")).unwrap(),
            "user data"
        );
    }

    #[test]
    fn manifest_does_not_read_csv_contents() {
        let workspace = tempfile::tempdir().unwrap();
        let results = workspace.path().join("results");
        fs::create_dir(&results).unwrap();
        fs::write(results.join("invalid.csv"), [0xff]).unwrap();

        let manifest = workspace_analysis_manifest(workspace.path()).unwrap();

        assert_eq!(manifest.len(), 1);
        assert!(manifest[0].csv.is_empty());
    }

    #[test]
    fn lists_nested_sample_pngs_and_analysis_csvs() {
        let workspace = tempfile::tempdir().unwrap();
        let analysis = workspace.path().join("analysis").join("Pos1");
        let sample = workspace.path().join("results").join("A431_aiLNP");
        fs::create_dir_all(&analysis).unwrap();
        fs::create_dir_all(&sample).unwrap();
        fs::write(analysis.join("ch1.csv"), "roi,t\n1,0\n").unwrap();
        fs::write(analysis.join("auc.csv"), "roi,auc\n1,1.0\n").unwrap();
        fs::write(workspace.path().join("results").join("auc.png"), b"png").unwrap();
        fs::write(sample.join("traces.png"), b"png").unwrap();
        fs::write(sample.join("traces.png.bak"), b"skip").unwrap();

        let manifest = workspace_analysis_manifest(workspace.path()).unwrap();
        let names: Vec<_> = manifest
            .iter()
            .map(|file| (file.kind.as_str(), file.file_name.as_str()))
            .collect();
        assert!(names.contains(&("traces", "Pos1/ch1.csv")));
        assert!(names.contains(&("analysis", "Pos1/auc.csv")));
        assert!(names.contains(&("plot", "auc.png")));
        assert!(names.contains(&("plot", "traces.png")));
        let traces = manifest
            .iter()
            .find(|file| file.file_name == "traces.png")
            .unwrap();
        assert!(std::path::Path::new(&traces.path).ends_with("results/A431_aiLNP/traces.png"));
        assert!(manifest
            .iter()
            .all(|file| file.file_name != "traces.png.bak"));
    }
}
