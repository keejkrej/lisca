//! Native updater for LiSCA's Rune desktop shell.
//!
//! The feed is the existing static `latest.json` shared by `lisca-update` and
//! the temporary legacy `studio-update` mirror. The only trust anchor is the
//! Minisign public key already used by the Tauri updater. An artifact is never
//! extracted, replaced, or launched before its signature and the announced
//! version have been checked.
//!
//! ```no_run
//! use lisca_updater::{CheckOutcome, Updater, UpdaterConfig, UreqTransport};
//!
//! let config = UpdaterConfig::lisca(env!("CARGO_PKG_VERSION"))?;
//! let updater = Updater::new(config, UreqTransport::default());
//! match updater.check()? {
//!     CheckOutcome::UpToDate { .. } => {}
//!     CheckOutcome::Available(update) => {
//!         let download = updater.download(&update)?;
//!         // `stage_install` verifies the bundle/installer and returns a plan;
//!         // the shell applies it and handles the returned relaunch action.
//!         let _plan = updater.stage_install(&download)?;
//!     }
//! }
//! # Ok::<(), lisca_updater::UpdateError>(())
//! ```

#![deny(unsafe_op_in_unsafe_fn)]

mod error;
mod extract;
mod install;
mod manifest;
mod signature;
pub mod signing;
mod transport;
mod updater;

pub mod config;

pub use config::{
    Target, UpdaterConfig, EXECUTABLE_NAME, FEED_URL, LEGACY_FEED_URL, MAX_ARTIFACT_BYTES,
    MAX_MANIFEST_BYTES, PRODUCT_IDENTIFIER, PRODUCT_NAME, PUBLIC_KEY,
};
pub use error::UpdateError;
pub use extract::extract_app_archive;
pub use install::{
    current_linux_appimage, current_macos_app_bundle, prepare_appimage_install, prepare_install,
    prepare_macos_install, prepare_windows_install, validate_app_bundle, AppBundleInfo,
    InstallPlan, Installed, MACOS_BUNDLE_NAME,
};
pub use manifest::{PlatformEntry, UpdateCandidate, UpdateManifest};
pub use signature::{verify_artifact, verify_signed_version, VerifiedSignature};
pub use signing::{generate_keypair, GeneratedKey, SigningKey};
pub use transport::{Transport, UreqTransport};
pub use updater::{CheckOutcome, StagedDownload, Updater};
