//! `lisca-sign`: sign a release artifact with the Minisign key the updater
//! verifies.
//!
//! Release packaging sets the same environment variables the old Tauri signer
//! accepted:
//!
//! - `TAURI_SIGNING_PRIVATE_KEY`: the secret-key file path, its contents, or
//!   Base64 of its contents.
//! - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the password for an encrypted key.
//!
//! Usage:
//!
//! ```sh
//! cargo run -p lisca-updater --bin lisca-sign -- sign path/to/installer --version 0.6.2
//! cargo run -p lisca-updater --bin lisca-sign -- verify path/to/installer
//! ```
//!
//! `sign` writes `path/to/installer.sig` as Base64 of the Minisign signature
//! file, exactly as the feed publisher and the installed updater expect. The
//! required `--version` is recorded in the signed Minisign trusted comment so
//! the updater can reject a valid artifact signed for another release.

use std::path::PathBuf;
use std::process::ExitCode;

use lisca_updater::{verify_artifact, SigningKey, UpdateError};
use semver::Version;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lisca-sign: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), UpdateError> {
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next().unwrap_or_default();
    match command.as_str() {
        "sign" => sign(arguments.collect()),
        "verify" => verify(arguments.next()),
        _ => {
            eprintln!(
                "usage: lisca-sign sign <file> --version <semver> | lisca-sign verify <file> [--public-key <base64>]"
            );
            Err(UpdateError::Signature(
                "missing sign or verify command".to_string(),
            ))
        }
    }
}

fn sign(arguments: Vec<String>) -> Result<(), UpdateError> {
    let mut file: Option<String> = None;
    let mut version: Option<String> = None;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--version" => {
                version = arguments.next();
            }
            other if other.starts_with("--") => {
                return Err(UpdateError::Signature(format!(
                    "unknown sign option {other}"
                )));
            }
            other => {
                if file.replace(other.to_string()).is_some() {
                    return Err(UpdateError::Signature(
                        "sign takes exactly one artifact path".to_string(),
                    ));
                }
            }
        }
    }
    let file = file
        .map(PathBuf::from)
        .ok_or_else(|| UpdateError::Signature("sign needs an artifact path".to_string()))?;
    let version = version.ok_or_else(|| {
        UpdateError::Signature(
            "sign needs --version <semver> so the update is bound to one release".to_string(),
        )
    })?;
    let version = parse_sign_version(&version)?;
    let key_value = std::env::var("TAURI_SIGNING_PRIVATE_KEY")
        .map_err(|_| UpdateError::Signature("TAURI_SIGNING_PRIVATE_KEY is not set".to_string()))?;
    let password = std::env::var("TAURI_SIGNING_PRIVATE_KEY_PASSWORD").ok();
    let key = SigningKey::from_release_value(&key_value, password.as_deref())?;
    key.sign_file_versioned(&file, &version)?;
    // Print the artifact path and the public version only. The key value and
    // password never reach a log, and the signature is evidence in the file
    // beside the artifact.
    println!("Signed {} (version {})", file.display(), version);
    Ok(())
}

fn parse_sign_version(value: &str) -> Result<Version, UpdateError> {
    let trimmed = value.trim();
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);
    Version::parse(trimmed).map_err(|error| {
        UpdateError::Signature(format!(
            "--version {value:?} is not a semver release version: {error}"
        ))
    })
}

fn verify(file: Option<String>) -> Result<(), UpdateError> {
    let mut arguments = std::env::args().skip(3);
    let file = file
        .map(PathBuf::from)
        .ok_or_else(|| UpdateError::Signature("verify needs an artifact path".to_string()))?;
    let mut public_key = std::env::var("LISCA_UPDATER_PUBLIC_KEY").ok();
    while let Some(argument) = arguments.next() {
        if argument == "--public-key" {
            public_key = arguments.next();
        }
    }
    let public_key = public_key.ok_or_else(|| {
        UpdateError::Signature("verify needs --public-key or LISCA_UPDATER_PUBLIC_KEY".to_string())
    })?;
    let data = std::fs::read(&file).map_err(|source| UpdateError::Io {
        path: file.display().to_string(),
        source,
    })?;
    let signature_path = format!("{}.sig", file.display());
    let signature = std::fs::read_to_string(&signature_path).map_err(|source| UpdateError::Io {
        path: signature_path.clone(),
        source,
    })?;
    verify_artifact(&public_key, &signature, &data)?;
    println!("Verified {}", file.display());
    Ok(())
}
