//! Minisign verification for update artifacts.
//!
//! The release publisher signs with the existing Tauri updater key. Tauri
//! stores both the public key and the per-asset signature as Base64 of the
//! Minisign text files, so both encodings are accepted here. A profile that
//! writes the text files directly also works.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use semver::Version;

use crate::config::parse_version;
use crate::error::UpdateError;

/// Information covered by the Minisign signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSignature {
    /// The trusted comment, which newer releases use for `version:`.
    pub trusted_comment: String,
    /// The version recorded in the trusted comment, when present.
    pub signed_version: Option<Version>,
}

/// Verify `data` against a Base64 (or plain-text) Minisign signature.
///
/// Verification happens before the artifact is extracted or executed; there is
/// no path that installs unsigned bytes.
pub fn verify_artifact(
    public_key: &str,
    signature: &str,
    data: &[u8],
) -> Result<VerifiedSignature, UpdateError> {
    let key_text = decode_text(public_key)
        .ok_or_else(|| UpdateError::Signature("public key is not valid Base64 text".to_string()))?;
    let public_key = PublicKey::decode(&key_text)
        .map_err(|error| UpdateError::Signature(format!("public key: {error}")))?;

    let signature_text = decode_text(signature)
        .ok_or_else(|| UpdateError::Signature("signature is not Base64 text".to_string()))?;
    let signature = Signature::decode(&signature_text)
        .map_err(|error| UpdateError::Signature(format!("signature: {error}")))?;

    // `true` keeps support for legacy (non-prehashed) Minisign signatures, as
    // the Tauri updater does.
    public_key
        .verify(data, &signature, true)
        .map_err(|error| UpdateError::Signature(error.to_string()))?;

    let trusted_comment = signature.trusted_comment().to_string();
    let signed_version = signed_version(&trusted_comment);
    Ok(VerifiedSignature {
        trusted_comment,
        signed_version,
    })
}

/// Enforce the version recorded in the trusted comment, when asked.
pub fn verify_signed_version(
    verified: &VerifiedSignature,
    announced: &Version,
    require_signed_version: bool,
) -> Result<(), UpdateError> {
    match &verified.signed_version {
        Some(signed) if signed == announced => Ok(()),
        Some(signed) => Err(UpdateError::SignedVersionMismatch {
            signed: signed.to_string(),
            announced: announced.to_string(),
        }),
        None if require_signed_version => Err(UpdateError::MissingSignedVersion),
        None => Ok(()),
    }
}

fn decode_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    match BASE64.decode(trimmed) {
        Ok(bytes) => String::from_utf8(bytes).ok(),
        Err(_) => Some(trimmed.to_string()),
    }
}

/// Read `version:...` from a Minisign trusted comment.
fn signed_version(trusted_comment: &str) -> Option<Version> {
    trusted_comment.split_whitespace().find_map(|token| {
        token
            .strip_prefix("version:")
            .and_then(|value| parse_version(value).ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_token_from_a_trusted_comment() {
        let version =
            signed_version("timestamp:1700000000\tfile:LiSCA.app.tar.gz\tversion:0.6.2\tprehashed");
        assert_eq!(version, Some(Version::new(0, 6, 2)));
        assert_eq!(signed_version("timestamp:1700000000\tprehashed"), None);
        assert_eq!(signed_version("version:not-semver"), None);
    }

    #[test]
    fn the_shipped_public_key_decodes() {
        let text = decode_text(crate::config::PUBLIC_KEY).expect("base64 key");
        let key = PublicKey::decode(&text).expect("minisign public key");
        assert!(key
            .untrusted_comment()
            .unwrap_or("")
            .contains("minisign public key"));
    }

    #[test]
    fn enforces_the_signed_version_only_when_asked() {
        let announced = Version::new(0, 6, 2);
        let matching = VerifiedSignature {
            trusted_comment: "version:0.6.2".into(),
            signed_version: Some(announced.clone()),
        };
        verify_signed_version(&matching, &announced, true).unwrap();

        let missing = VerifiedSignature {
            trusted_comment: "timestamp:1".into(),
            signed_version: None,
        };
        verify_signed_version(&missing, &announced, false).unwrap();
        assert!(matches!(
            verify_signed_version(&missing, &announced, true),
            Err(UpdateError::MissingSignedVersion)
        ));

        let older = VerifiedSignature {
            trusted_comment: "version:0.6.1".into(),
            signed_version: Some(Version::new(0, 6, 1)),
        };
        assert!(matches!(
            verify_signed_version(&older, &announced, false),
            Err(UpdateError::SignedVersionMismatch { .. })
        ));
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        assert!(verify_artifact("not base64 !!!", "not base64 !!!", b"x").is_err());
        assert!(verify_artifact("", "", b"x").is_err());
    }
}
