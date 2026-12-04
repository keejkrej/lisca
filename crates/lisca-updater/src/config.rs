//! The one LiSCA product identity and the updater settings derived from it.
//!
//! `apps/desktop/product.json` is the canonical copy of these values for the
//! JavaScript release tooling. This module is the native mirror used by the
//! shell; `scripts/lisca-product.test.ts` keeps the two equal, including the
//! public key and both feed URLs.

use semver::Version;
use url::Url;

use crate::error::UpdateError;

/// Bundle identifier, unchanged from the old Tauri bundle so installed apps
/// and their user data keep their identity.
pub const PRODUCT_IDENTIFIER: &str = "com.lisca.app";
/// Product name shown in the bundle and the About window.
pub const PRODUCT_NAME: &str = "LiSCA";
/// Executable inside `LiSCA.app/Contents/MacOS` and inside the AppImage.
pub const EXECUTABLE_NAME: &str = "lisca-rune";
/// Canonical update feed. Installers stay on `lisca-v*` releases.
pub const FEED_URL: &str =
    "https://github.com/keejkrej/lisca/releases/download/lisca-update/latest.json";
/// Temporary mirror read by already-installed Studio clients. It carries the
/// same manifest and the same signed installers. Do not rotate it here.
pub const LEGACY_FEED_URL: &str =
    "https://github.com/keejkrej/lisca/releases/download/studio-update/latest.json";
/// Base64 of the Minisign public key in the old Tauri updater config. The
/// private half stays in the `TAURI_SIGNING_PRIVATE_KEY` Actions secret.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEQ2NEMyQjUxMzlDMkQwQTAKUldTZzBNSTVVU3RNMW9QWlNYTDBNZDQ2U2t6b3ZpejZGYkRUMjVOTkU0L2N5ay9vZkRsZG05cTAK";

/// Maximum size of the static `latest.json`. The real file is a few KiB.
pub const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum size of an installer or update archive.
pub const MAX_ARTIFACT_BYTES: u64 = 1024 * 1024 * 1024;

/// A platform key exactly as it appears in `latest.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    DarwinAarch64,
    DarwinX86_64,
    WindowsX86_64,
    LinuxX86_64,
    LinuxAarch64,
}

impl Target {
    /// The keys the release publishes and `latest.json` must contain.
    pub const REQUIRED: [Target; 3] = [
        Target::DarwinAarch64,
        Target::WindowsX86_64,
        Target::LinuxX86_64,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Target::DarwinAarch64 => "darwin-aarch64",
            Target::DarwinX86_64 => "darwin-x86_64",
            Target::WindowsX86_64 => "windows-x86_64",
            Target::LinuxX86_64 => "linux-x86_64",
            Target::LinuxAarch64 => "linux-aarch64",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "darwin-aarch64" | "darwin-arm64" => Some(Target::DarwinAarch64),
            "darwin-x86_64" | "darwin-x64" => Some(Target::DarwinX86_64),
            "windows-x86_64" | "windows-x64" => Some(Target::WindowsX86_64),
            "linux-x86_64" | "linux-x64" => Some(Target::LinuxX86_64),
            "linux-aarch64" | "linux-arm64" => Some(Target::LinuxAarch64),
            _ => None,
        }
    }

    /// The target of the running binary.
    pub fn host() -> Result<Self, UpdateError> {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let arch = std::env::consts::ARCH;
        let key = format!("{os}-{arch}");
        Target::parse(&key).ok_or_else(|| {
            UpdateError::UnsupportedTarget(format!(
                "no updater target for host {os} {arch}; released targets are {}",
                Target::REQUIRED
                    .iter()
                    .map(|target| target.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }

    pub fn is_macos(self) -> bool {
        matches!(self, Target::DarwinAarch64 | Target::DarwinX86_64)
    }

    pub fn is_windows(self) -> bool {
        matches!(self, Target::WindowsX86_64)
    }

    pub fn is_linux(self) -> bool {
        matches!(self, Target::LinuxX86_64 | Target::LinuxAarch64)
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Everything the updater needs. It is built from the product config and never
/// from the feed.
#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    /// Feeds tried in order. Both carry the same manifest.
    pub endpoints: Vec<String>,
    /// Base64 of the Minisign public key.
    pub public_key: String,
    /// The version compiled into the running app.
    pub current_version: Version,
    /// The `latest.json` platform key for this host.
    pub target: Target,
    /// When true a signature trusted comment without `version:` is rejected and
    /// a claim that differs from the announced version is rejected. LiSCA
    /// release updates always carry a signed version, so production config
    /// defaults to requiring one rather than letting an omitted flag weaken the
    /// downgrade defense.
    pub require_signed_version: bool,
}

impl UpdaterConfig {
    /// The shipped LiSCA config: canonical feed first, legacy Studio mirror
    /// second, the existing public key, and this host's target.
    pub fn lisca(current_version: impl AsRef<str>) -> Result<Self, UpdateError> {
        Self::new(
            vec![FEED_URL.to_string(), LEGACY_FEED_URL.to_string()],
            PUBLIC_KEY,
            current_version,
            Target::host()?,
        )
    }

    pub fn new(
        endpoints: Vec<String>,
        public_key: impl Into<String>,
        current_version: impl AsRef<str>,
        target: Target,
    ) -> Result<Self, UpdateError> {
        let config = Self {
            endpoints,
            public_key: public_key.into(),
            current_version: parse_version(current_version.as_ref())?,
            target,
            // Production and test configs both require the signed version.
            // The only way to disable this defense is to build a struct
            // literal, which is not part of the public constructor.
            require_signed_version: true,
        };
        config.validate()?;
        Ok(config)
    }

    /// Reassert that releases must carry the signed version in the Minisign
    /// trusted comment. This is already the default; it exists so call sites
    /// can state the requirement explicitly.
    pub fn require_signed_version(mut self) -> Self {
        self.require_signed_version = true;
        self
    }

    /// Reject a feed that is not an absolute HTTPS URL before any request.
    pub fn validate(&self) -> Result<(), UpdateError> {
        if self.endpoints.is_empty() {
            return Err(UpdateError::InvalidConfig(
                "at least one update endpoint is required".to_string(),
            ));
        }
        for endpoint in &self.endpoints {
            validate_https_url(endpoint, "update endpoint")?;
        }
        if self.public_key.trim().is_empty() {
            return Err(UpdateError::InvalidConfig(
                "the Minisign public key is empty".to_string(),
            ));
        }
        Ok(())
    }
}

pub(crate) fn parse_version(value: &str) -> Result<Version, UpdateError> {
    let trimmed = value.trim();
    let without_prefix = trimmed.strip_prefix('v').unwrap_or(trimmed);
    Version::parse(without_prefix).map_err(|error| UpdateError::InvalidVersion {
        value: value.to_string(),
        detail: error.to_string(),
    })
}

pub(crate) fn validate_https_url(value: &str, what: &str) -> Result<Url, UpdateError> {
    let url = Url::parse(value).map_err(|error| {
        UpdateError::InvalidConfig(format!("{what} {value:?} is not a URL: {error}"))
    })?;
    if url.scheme() != "https" {
        return Err(UpdateError::InvalidConfig(format!(
            "{what} {value:?} must use https"
        )));
    }
    if url.host_str().is_none() {
        return Err(UpdateError::InvalidConfig(format!(
            "{what} {value:?} has no host"
        )));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_identity_does_not_drift() {
        assert_eq!(PRODUCT_IDENTIFIER, "com.lisca.app");
        assert_eq!(PRODUCT_NAME, "LiSCA");
        assert!(FEED_URL.ends_with("/releases/download/lisca-update/latest.json"));
        assert!(LEGACY_FEED_URL.ends_with("/releases/download/studio-update/latest.json"));
        assert_eq!(
            Target::REQUIRED,
            [
                Target::DarwinAarch64,
                Target::WindowsX86_64,
                Target::LinuxX86_64
            ]
        );
    }

    #[test]
    fn targets_parse_from_manifest_and_host_names() {
        assert_eq!(Target::parse("darwin-aarch64"), Some(Target::DarwinAarch64));
        assert_eq!(Target::parse("windows-x86_64"), Some(Target::WindowsX86_64));
        assert_eq!(Target::parse("linux-x86_64"), Some(Target::LinuxX86_64));
        assert_eq!(Target::parse("linux-arm64"), Some(Target::LinuxAarch64));
        assert_eq!(Target::parse("freebsd-x86_64"), None);
    }

    #[test]
    fn config_rejects_plain_http() {
        let error = UpdaterConfig::new(
            vec!["http://example.com/latest.json".to_string()],
            PUBLIC_KEY,
            "0.6.1",
            Target::DarwinAarch64,
        )
        .unwrap_err();
        assert!(error.to_string().contains("must use https"), "{error}");
    }

    #[test]
    fn config_accepts_the_shipped_feeds() {
        let config = UpdaterConfig::lisca("0.6.1").expect("shipped config");
        assert_eq!(config.endpoints.len(), 2);
        assert_eq!(config.current_version, Version::new(0, 6, 1));
        assert!(
            config.require_signed_version,
            "shipped config must require a signed release version"
        );
    }

    #[test]
    fn constructor_requires_the_signed_version_by_default() {
        let config = UpdaterConfig::new(
            vec![FEED_URL.to_string()],
            PUBLIC_KEY,
            "0.6.1",
            Target::DarwinAarch64,
        )
        .unwrap();
        assert!(config.require_signed_version);
    }

    #[test]
    fn canonical_product_config_keeps_the_strict_version_requirement() {
        let product: serde_json::Value =
            serde_json::from_str(include_str!("../../../apps/desktop/product.json"))
                .expect("apps/desktop/product.json is JSON");
        assert_eq!(
            product["updater"]["requireSignedVersion"],
            serde_json::Value::Bool(true),
            "apps/desktop/product.json must require signed release versions"
        );
    }

    #[test]
    fn versions_compare_with_semver_not_string_order() {
        let config = UpdaterConfig::new(
            vec![FEED_URL.to_string()],
            PUBLIC_KEY,
            "0.10.0",
            Target::DarwinAarch64,
        )
        .unwrap();
        assert!(parse_version("0.9.0").unwrap() < config.current_version);
        assert!(parse_version("v0.10.0").unwrap() == config.current_version);
        assert!(parse_version("0.10.1").unwrap() > config.current_version);
    }
}
