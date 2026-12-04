//! Reader for the static `latest.json` feed.
//!
//! This is the same document the Tauri updater consumes, and the same document
//! that is mirrored to the legacy Studio feed. Only the reader is new; the
//! publisher (`scripts/updater-manifest.ts`) and its asset names stay.

use std::collections::BTreeMap;

use semver::Version;
use serde::Deserialize;

use crate::config::{parse_version, validate_https_url, Target};
use crate::error::UpdateError;

/// One platform's signed update payload.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PlatformEntry {
    /// Base64 of the Minisign signature file produced by `tauri signer sign`.
    pub signature: String,
    /// Absolute HTTPS URL of the installer or update archive.
    pub url: String,
}

/// The complete static feed document.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: BTreeMap<String, PlatformEntry>,
}

/// A validated update for this host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCandidate {
    pub target: Target,
    pub version: Version,
    pub notes: String,
    pub pub_date: Option<String>,
    pub signature: String,
    pub url: String,
}

impl UpdateManifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        serde_json::from_slice(bytes).map_err(UpdateError::from)
    }

    /// Parse and validate every platform the release must publish.
    pub fn parse_validated(bytes: &[u8]) -> Result<Self, UpdateError> {
        let manifest = Self::parse(bytes)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// The parsed release version.
    pub fn version(&self) -> Result<Version, UpdateError> {
        parse_version(&self.version)
    }

    /// Ensure the manifest is complete for a shipped release: all required
    /// platform keys exist, and every entry carries an HTTPS URL and a
    /// signature. Extra platforms are allowed.
    pub fn validate(&self) -> Result<(), UpdateError> {
        self.version()?;
        for (platform, entry) in &self.platforms {
            if entry.signature.trim().is_empty() {
                return Err(UpdateError::IncompletePlatform {
                    platform: platform.clone(),
                    detail: "signature is empty".to_string(),
                });
            }
            validate_https_url(&entry.url, "update artifact URL").map_err(|error| {
                UpdateError::IncompletePlatform {
                    platform: platform.clone(),
                    detail: error.to_string(),
                }
            })?;
        }
        for target in Target::REQUIRED {
            if !self.platforms.contains_key(target.as_str()) {
                return Err(UpdateError::MissingPlatform(target.as_str().to_string()));
            }
        }
        Ok(())
    }

    /// Pick and validate this host's entry.
    pub fn candidate(&self, target: Target) -> Result<UpdateCandidate, UpdateError> {
        let version = self.version()?;
        let entry = self
            .platforms
            .get(target.as_str())
            .ok_or_else(|| UpdateError::MissingPlatform(target.as_str().to_string()))?;
        if entry.signature.trim().is_empty() {
            return Err(UpdateError::IncompletePlatform {
                platform: target.as_str().to_string(),
                detail: "signature is empty".to_string(),
            });
        }
        validate_https_url(&entry.url, "update artifact URL")?;
        Ok(UpdateCandidate {
            target,
            version,
            notes: self.notes.clone(),
            pub_date: self.pub_date.clone(),
            signature: entry.signature.clone(),
            url: entry.url.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str) -> UpdateManifest {
        let json = format!(
            r#"{{
              "version": "{version}",
              "notes": "LiSCA {version}",
              "pub_date": "2026-12-04T00:00:00Z",
              "platforms": {{
                "darwin-aarch64": {{ "signature": "bWFj", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v{version}/LiSCA_aarch64.app.tar.gz" }},
                "windows-x86_64": {{ "signature": "d2lu", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v{version}/LiSCA_{version}_x64-setup.exe" }},
                "linux-x86_64": {{ "signature": "bGludXg=", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v{version}/LiSCA_{version}_amd64.AppImage" }}
              }}
            }}"#
        );
        UpdateManifest::parse_validated(json.as_bytes()).expect("valid manifest")
    }

    #[test]
    fn reads_the_current_and_legacy_feed_shape() {
        let manifest = manifest("0.6.2");
        assert_eq!(manifest.version().unwrap(), Version::new(0, 6, 2));
        assert_eq!(manifest.platforms.len(), 3);
        for target in Target::REQUIRED {
            let candidate = manifest.candidate(target).unwrap();
            assert_eq!(candidate.target, target);
            assert_eq!(candidate.version, Version::new(0, 6, 2));
        }
    }

    #[test]
    fn rejects_a_missing_required_platform() {
        let mut manifest = manifest("0.6.2");
        manifest.platforms.remove("windows-x86_64");
        let error = manifest.validate().unwrap_err();
        assert!(matches!(error, UpdateError::MissingPlatform(ref p) if p == "windows-x86_64"));
    }

    #[test]
    fn rejects_an_empty_signature_or_insecure_url() {
        let mut feed = manifest("0.6.2");
        feed.platforms.get_mut("linux-x86_64").unwrap().signature = " \n".into();
        assert!(matches!(
            feed.validate(),
            Err(UpdateError::IncompletePlatform { .. })
        ));

        let mut feed = manifest("0.6.2");
        feed.platforms.get_mut("darwin-aarch64").unwrap().url =
            "http://example.com/LiSCA.app.tar.gz".into();
        assert!(matches!(
            feed.validate(),
            Err(UpdateError::IncompletePlatform { .. })
        ));
    }

    #[test]
    fn rejects_a_manifest_that_drops_the_platform_this_host_needs() {
        let mut manifest = manifest("0.6.2");
        manifest.platforms.remove("darwin-aarch64");
        assert!(matches!(
            manifest.candidate(Target::DarwinAarch64),
            Err(UpdateError::MissingPlatform(_))
        ));
    }

    #[test]
    fn keeps_unknown_extra_platforms() {
        let mut manifest = manifest("0.6.2");
        manifest.platforms.insert(
            "darwin-x86_64".into(),
            PlatformEntry {
                signature: "eDg2".into(),
                url: "https://github.com/keejkrej/lisca/releases/download/lisca-v0.6.2/LiSCA_x86_64.app.tar.gz".into(),
            },
        );
        manifest.validate().unwrap();
        assert_eq!(manifest.platforms.len(), 4);
    }
}
