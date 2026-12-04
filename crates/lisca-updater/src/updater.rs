//! Feed check and verified download orchestration.

use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;
use url::Url;

use crate::config::{validate_https_url, UpdaterConfig, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES};
use crate::error::UpdateError;
use crate::install::{prepare_install, InstallPlan};
use crate::manifest::{UpdateCandidate, UpdateManifest};
use crate::signature::{verify_artifact, verify_signed_version};
use crate::transport::Transport;

/// The result of asking every configured feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    /// The newest reachable feed is not newer than the running version.
    UpToDate {
        current: Version,
        latest: Version,
    },
    Available(UpdateCandidate),
}

/// A downloaded artifact whose signature matched the announced version.
#[derive(Debug)]
pub struct StagedDownload {
    candidate: UpdateCandidate,
    artifact: PathBuf,
    _staging: tempfile::TempDir,
}

impl StagedDownload {
    pub fn candidate(&self) -> &UpdateCandidate {
        &self.candidate
    }

    pub fn artifact(&self) -> &Path {
        &self.artifact
    }
}

/// The updater bound to one config and transport.
pub struct Updater<T: Transport> {
    config: UpdaterConfig,
    transport: T,
}

impl<T: Transport> Updater<T> {
    pub fn new(config: UpdaterConfig, transport: T) -> Self {
        Self { config, transport }
    }

    pub fn config(&self) -> &UpdaterConfig {
        &self.config
    }

    /// Read the static feed. Feeds are tried in order; the first valid manifest
    /// decides. Both the LiSCA and legacy Studio feeds carry the same document.
    pub fn check(&self) -> Result<CheckOutcome, UpdateError> {
        let mut failures = Vec::new();
        for endpoint in &self.config.endpoints {
            let bytes = match self.transport.fetch(endpoint, MAX_MANIFEST_BYTES) {
                Ok(bytes) => bytes,
                Err(error) => {
                    failures.push(format!("{endpoint}: {error}"));
                    continue;
                }
            };
            let manifest = match UpdateManifest::parse_validated(&bytes) {
                Ok(manifest) => manifest,
                Err(error) => {
                    failures.push(format!("{endpoint}: {error}"));
                    continue;
                }
            };
            let latest = manifest.version()?;
            if latest > self.config.current_version {
                return Ok(CheckOutcome::Available(
                    manifest.candidate(self.config.target)?,
                ));
            }
            return Ok(CheckOutcome::UpToDate {
                current: self.config.current_version.clone(),
                latest,
            });
        }
        Err(UpdateError::NoFeed(failures))
    }

    /// Download the candidate into a private directory and verify its Minisign
    /// signature before returning it.
    pub fn download(&self, candidate: &UpdateCandidate) -> Result<StagedDownload, UpdateError> {
        let url = validate_https_url(&candidate.url, "update artifact URL")?;
        let bytes = self
            .transport
            .fetch(candidate.url.as_str(), MAX_ARTIFACT_BYTES)?;
        if bytes.is_empty() {
            return Err(UpdateError::InvalidManifest(format!(
                "{} is empty",
                candidate.url
            )));
        }

        let verified = verify_artifact(&self.config.public_key, &candidate.signature, &bytes)?;
        verify_signed_version(
            &verified,
            &candidate.version,
            self.config.require_signed_version,
        )?;

        let staging = tempfile::Builder::new()
            .prefix(".lisca-update-")
            .tempdir()
            .map_err(|error| UpdateError::io(std::env::temp_dir(), error))?;
        let name = artifact_file_name(&url, candidate.target);
        let artifact = staging.path().join(name);
        fs::write(&artifact, &bytes).map_err(|error| UpdateError::io(&artifact, error))?;
        Ok(StagedDownload {
            candidate: candidate.clone(),
            artifact,
            _staging: staging,
        })
    }

    /// Verify, stage, and build the platform install plan.
    pub fn stage_install(&self, download: &StagedDownload) -> Result<InstallPlan, UpdateError> {
        prepare_install(
            download.candidate.target,
            download.artifact(),
            &download.candidate.version,
        )
    }
}

/// A safe file name for the downloaded bytes. The URL's final path segment is
/// only a hint; any path separators or relative components are discarded.
fn artifact_file_name(url: &Url, target: crate::config::Target) -> String {
    let hint = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .map(|segment| segment.trim())
        .filter(|segment| {
            !segment.is_empty()
                && *segment != "."
                && *segment != ".."
                && !segment.contains('/')
                && !segment.contains('\\')
        });
    match hint {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => match target {
            crate::config::Target::DarwinAarch64 | crate::config::Target::DarwinX86_64 => {
                "LiSCA.app.tar.gz".to_string()
            }
            crate::config::Target::WindowsX86_64 => "LiSCA-setup.exe".to_string(),
            _ => "LiSCA.AppImage".to_string(),
        },
    }
}
