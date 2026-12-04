//! Errors returned by LiSCA's updater.
//!
//! Every failure is a hard stop: the feed is unauthenticated data, and the
//! installer must never fall back to an unsigned artifact or a guessed path.

use std::io;

/// A failed feed read, verification, download, or install plan.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("invalid updater config: {0}")]
    InvalidConfig(String),
    #[error("invalid update manifest: {0}")]
    InvalidManifest(String),
    #[error("update manifest is missing the {0} platform")]
    MissingPlatform(String),
    #[error("update manifest has an incomplete {platform} entry: {detail}")]
    IncompletePlatform { platform: String, detail: String },
    #[error("invalid version {value:?}: {detail}")]
    InvalidVersion { value: String, detail: String },
    #[error("no update feed answered: {}", .0.join("; "))]
    NoFeed(Vec<String>),
    #[error("{url} answered HTTP {status}")]
    HttpStatus { status: u16, url: String },
    #[error("{url} exceeds the {limit} byte limit")]
    TooLarge { url: String, limit: u64 },
    #[error("network request to {url} failed: {source}")]
    Network {
        url: String,
        #[source]
        source: ureq::Error,
    },
    #[error("signature verification failed: {0}")]
    Signature(String),
    #[error("the signed version {signed} does not match the announced version {announced}")]
    SignedVersionMismatch { signed: String, announced: String },
    #[error("the update signature does not record a version and one is required")]
    MissingSignedVersion,
    #[error("unsafe update archive: {0}")]
    UnsafeArchive(String),
    #[error("not running from a packaged app bundle: {0}")]
    NotRunningFromBundle(String),
    #[error("app bundle identity mismatch: expected {field} {expected:?}, found {found:?}")]
    BundleIdentity {
        field: &'static str,
        expected: String,
        found: String,
    },
    #[error("cannot install this update on this host: {0}")]
    UnsupportedTarget(String),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
}

impl UpdateError {
    pub(crate) fn io(path: impl AsRef<std::path::Path>, source: io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }
}

impl From<io::Error> for UpdateError {
    fn from(source: io::Error) -> Self {
        Self::Io {
            path: "<unknown>".to_string(),
            source,
        }
    }
}

impl From<serde_json::Error> for UpdateError {
    fn from(source: serde_json::Error) -> Self {
        Self::InvalidManifest(source.to_string())
    }
}
