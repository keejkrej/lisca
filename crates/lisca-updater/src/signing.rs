//! Minisign signing for release artifacts.
//!
//! This is the release-side counterpart to [`crate::verify_artifact`]. It reads
//! the same Minisign secret key the Tauri signer used, including the Base64
//! encoding Tauri stores in `TAURI_SIGNING_PRIVATE_KEY`, and writes the same
//! Base64 `.sig` files the static feed has always published.
//!
//! The module is deliberately small: LiSCA packages installers with a native
//! Rust signer so release packaging does not depend on a removed desktop CLI.
//! It never prints key material, and no code path signs without a key.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use minisign::{KeyPair, PublicKey, SecretKey, SecretKeyBox, SignatureBox};
use semver::Version;

use crate::error::UpdateError;

/// Default untrusted comment written by the Tauri/Minisign signer.
const DEFAULT_UNTRUSTED_COMMENT: &str = "signature from minisign secret key";
/// Default trusted comment prefix. Release signing appends `version:<semver>`,
/// which the updater requires and matches against the announced feed version.
pub const DEFAULT_TRUSTED_COMMENT_PREFIX: &str = "timestamp:";

/// The signed trusted comment for a release artifact.
///
/// Minisign signs the trusted comment separately from the artifact, and the
/// verifier exposes it as `VerifiedSignature::trusted_comment`. The version
/// therefore cannot be changed without invalidating the signature.
pub fn version_trusted_comment(version: &Version) -> String {
    format!(
        "{DEFAULT_TRUSTED_COMMENT_PREFIX}{}\tversion:{version}",
        unix_timestamp()
    )
}

/// A signing key loaded from the release environment or a test fixture.
pub struct SigningKey {
    secret: SecretKey,
}

impl SigningKey {
    /// Load a key from a Minisign secret-key box, optionally decrypted with a
    /// password. An unencrypted box ignores the password.
    pub fn from_box(secret_box: &str, password: Option<&str>) -> Result<Self, UpdateError> {
        let boxed = SecretKeyBox::from_string(secret_box)
            .map_err(|error| UpdateError::Signature(format!("secret key: {error}")))?;
        let secret = if boxed_is_encrypted(&boxed) {
            let password = password.filter(|value| !value.is_empty()).ok_or_else(|| {
                UpdateError::Signature(
                    "the Minisign secret key is encrypted; set TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
                        .to_string(),
                )
            })?;
            SecretKey::from_box(boxed, Some(password.to_string()))
        } else {
            SecretKey::from_unencrypted_box(boxed)
        }
        .map_err(|error| UpdateError::Signature(format!("secret key: {error}")))?;
        Ok(Self { secret })
    }

    /// Load a key from the release key value. The value can be:
    ///
    /// - the path to a secret-key file,
    /// - a secret-key file's contents, or
    /// - Base64 of the secret-key file, which is what Tauri stores.
    pub fn from_release_value(value: &str, password: Option<&str>) -> Result<Self, UpdateError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(UpdateError::Signature(
                "TAURI_SIGNING_PRIVATE_KEY is empty".to_string(),
            ));
        }
        let text = if Path::new(trimmed).is_file() {
            fs::read_to_string(trimmed).map_err(|error| UpdateError::io(trimmed, error))?
        } else {
            decode_key_text(trimmed)?
        };
        Self::from_box(&text, password)
    }

    /// Sign `data` and return the Base64 signature file contents.
    ///
    /// The default trusted comment is `timestamp:<unix seconds>`, matching the
    /// old signer. Release artifacts use [`Self::sign_file_versioned`], which
    /// records the target semver in that trusted comment.
    pub fn sign_bytes(
        &self,
        data: &[u8],
        trusted_comment: Option<&str>,
    ) -> Result<String, UpdateError> {
        let signature = sign_with_secret(&self.secret, data, trusted_comment)?;
        encode_signature_box(&signature)
    }

    /// Sign a file and write `<file>.sig` beside it.
    pub fn sign_file(
        &self,
        file: &Path,
        trusted_comment: Option<&str>,
    ) -> Result<Vec<u8>, UpdateError> {
        let data = fs::read(file).map_err(|error| UpdateError::io(file, error))?;
        let signature = self.sign_bytes(&data, trusted_comment)?;
        let sig_path = signature_path(file);
        fs::write(&sig_path, signature.as_bytes())
            .map_err(|error| UpdateError::io(&sig_path, error))?;
        Ok(signature.into_bytes())
    }

    /// Sign a file with a trusted comment that binds it to `version`.
    ///
    /// Release packaging always uses this path. The version lives in the
    /// Minisign trusted comment, so it is covered by the signature and cannot
    /// be swapped for another release's claim.
    pub fn sign_file_versioned(
        &self,
        file: &Path,
        version: &Version,
    ) -> Result<Vec<u8>, UpdateError> {
        self.sign_file(file, Some(&version_trusted_comment(version)))
    }

    /// The public key box for this key, for tests and local key generation.
    pub fn public_key_box(&self) -> Result<String, UpdateError> {
        let public = PublicKey::from_secret_key(&self.secret)
            .map_err(|error| UpdateError::Signature(format!("public key: {error}")))?;
        public
            .to_box()
            .map(|boxed| boxed.into_string())
            .map_err(|error| UpdateError::Signature(format!("public key: {error}")))
    }
}

/// Generated test/local key material. The private key is only returned as a
/// box; callers decide whether to persist it.
pub struct GeneratedKey {
    pub public_key_box: String,
    pub secret_key_box: String,
    pub signing_key: SigningKey,
}

/// Generate an unencrypted Minisign key pair for local tests or provisioning.
pub fn generate_keypair() -> Result<GeneratedKey, UpdateError> {
    let pair = KeyPair::generate_unencrypted_keypair()
        .map_err(|error| UpdateError::Signature(error.to_string()))?;
    let public_key_box = pair
        .pk
        .to_box()
        .map_err(|error| UpdateError::Signature(error.to_string()))?
        .into_string();
    let secret_key_box = pair
        .sk
        .to_box(None)
        .map_err(|error| UpdateError::Signature(error.to_string()))?
        .into_string();
    let signing_key = SigningKey::from_box(&secret_key_box, None)?;
    Ok(GeneratedKey {
        public_key_box,
        secret_key_box,
        signing_key,
    })
}

fn sign_with_secret(
    secret: &SecretKey,
    data: &[u8],
    trusted_comment: Option<&str>,
) -> Result<SignatureBox, UpdateError> {
    let trusted = trusted_comment
        .map(str::to_string)
        .unwrap_or_else(|| format!("{DEFAULT_TRUSTED_COMMENT_PREFIX}{}", unix_timestamp()));
    minisign::sign(
        None,
        secret,
        Cursor::new(data),
        Some(&trusted),
        Some(DEFAULT_UNTRUSTED_COMMENT),
    )
    .map_err(|error| UpdateError::Signature(format!("sign: {error}")))
}

fn encode_signature_box(signature: &SignatureBox) -> Result<String, UpdateError> {
    Ok(BASE64.encode(signature.to_string().as_bytes()))
}

fn signature_path(file: &Path) -> std::path::PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".sig");
    std::path::PathBuf::from(name)
}

fn decode_key_text(value: &str) -> Result<String, UpdateError> {
    if value.starts_with("untrusted comment:") {
        return Ok(value.to_string());
    }
    let bytes = BASE64
        .decode(value)
        .map_err(|error| UpdateError::Signature(format!("secret key Base64: {error}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|error| UpdateError::Signature(format!("secret key text: {error}")))?;
    if !text.starts_with("untrusted comment:") {
        return Err(UpdateError::Signature(
            "the private key value is neither a Minisign secret-key box nor Base64 of one"
                .to_string(),
        ));
    }
    Ok(text)
}

/// `SecretKeyBox` deliberately exposes only string conversion, so detect the
/// encrypted KDF marker from the decoded payload. `minisign` itself rejects a
/// wrong password and an encrypted key passed to the unencrypted path.
fn boxed_is_encrypted(boxed: &SecretKeyBox) -> bool {
    let text = boxed.to_string();
    let Some(encoded) = text.lines().nth(1) else {
        return false;
    };
    let Ok(bytes) = BASE64.decode(encoded.trim()) else {
        return false;
    };
    // Layout: sig algorithm [0..2], KDF algorithm [2..4]. `Sc` is encrypted;
    // zero bytes are the unencrypted KDF marker.
    bytes.get(2..4).is_some_and(|kdf| kdf != [0, 0])
}

fn unix_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify_artifact;

    #[test]
    fn a_generated_key_signs_and_verifies() {
        let generated = generate_keypair().unwrap();
        let data = b"LiSCA release payload";
        let signature = generated
            .signing_key
            .sign_bytes(data, Some("timestamp:1700000000\tversion:0.6.2"))
            .unwrap();

        let verified = verify_artifact(&generated.public_key_box, &signature, data).unwrap();
        assert_eq!(
            verified.trusted_comment,
            "timestamp:1700000000\tversion:0.6.2"
        );
        assert_eq!(verified.signed_version, Some(semver::Version::new(0, 6, 2)));
    }

    #[test]
    fn a_versioned_signature_binds_the_release_version() {
        let generated = generate_keypair().unwrap();
        let data = b"version-bound release payload";
        let version = semver::Version::new(0, 6, 2);
        let mut artifact = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut artifact, data).unwrap();
        let signature = String::from_utf8(
            generated
                .signing_key
                .sign_file_versioned(artifact.path(), &version)
                .unwrap(),
        )
        .unwrap();

        let verified = verify_artifact(&generated.public_key_box, &signature, data).unwrap();
        assert_eq!(verified.signed_version, Some(version.clone()));
        assert!(verified.trusted_comment.starts_with("timestamp:"));
        assert!(verified.trusted_comment.contains("\tversion:0.6.2"));
        crate::verify_signed_version(&verified, &version, true).unwrap();
        assert!(matches!(
            crate::verify_signed_version(&verified, &semver::Version::new(0, 6, 3), true),
            Err(UpdateError::SignedVersionMismatch { .. })
        ));
    }

    #[test]
    fn signing_rejects_tampered_bytes_on_verification() {
        let generated = generate_keypair().unwrap();
        let signature = generated.signing_key.sign_bytes(b"real", None).unwrap();
        assert!(verify_artifact(&generated.public_key_box, &signature, b"tampered").is_err());
    }

    #[test]
    fn a_different_generated_key_is_rejected() {
        let first = generate_keypair().unwrap();
        let second = generate_keypair().unwrap();
        let signature = first.signing_key.sign_bytes(b"payload", None).unwrap();
        assert!(verify_artifact(&second.public_key_box, &signature, b"payload").is_err());
    }

    #[test]
    fn a_tauri_style_base64_private_key_loads() {
        let generated = generate_keypair().unwrap();
        let encoded = BASE64.encode(generated.secret_key_box.as_bytes());
        let key = SigningKey::from_release_value(&encoded, None).unwrap();
        let signature = key.sign_bytes(b"payload", None).unwrap();
        assert!(verify_artifact(&generated.public_key_box, &signature, b"payload").is_ok());
    }

    #[test]
    fn an_encrypted_key_needs_its_password() {
        let pair = KeyPair::generate_encrypted_keypair(Some("test-password".into())).unwrap();
        let secret_box = pair.sk.to_box(None).unwrap().into_string();
        let public_box = pair.pk.to_box().unwrap().into_string();

        let error = match SigningKey::from_box(&secret_box, None) {
            Ok(_) => panic!("encrypted key loaded without a password"),
            Err(error) => error,
        };
        assert!(error
            .to_string()
            .contains("TAURI_SIGNING_PRIVATE_KEY_PASSWORD"));

        let key = SigningKey::from_box(&secret_box, Some("test-password")).unwrap();
        let signature = key.sign_bytes(b"payload", None).unwrap();
        assert!(verify_artifact(&public_box, &signature, b"payload").is_ok());
    }

    #[test]
    fn reads_a_secret_key_file_path_without_echoing_it() {
        let generated = generate_keypair().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lisca.key");
        fs::write(&path, &generated.secret_key_box).unwrap();
        let key = SigningKey::from_release_value(path.to_str().unwrap(), None).unwrap();
        let signature = key.sign_bytes(b"payload", None).unwrap();
        assert!(verify_artifact(&generated.public_key_box, &signature, b"payload").is_ok());
    }

    #[test]
    fn a_plain_public_key_or_garbage_is_not_a_private_key() {
        assert!(SigningKey::from_release_value("not-base64!!!", None).is_err());
        assert!(SigningKey::from_release_value("", None).is_err());
    }

    #[test]
    fn the_default_trusted_comment_is_stable() {
        let generated = generate_keypair().unwrap();
        let signature = generated.signing_key.sign_bytes(b"payload", None).unwrap();
        let verified = verify_artifact(&generated.public_key_box, &signature, b"payload").unwrap();
        assert!(verified
            .trusted_comment
            .starts_with(DEFAULT_TRUSTED_COMMENT_PREFIX));
        assert!(verified.signed_version.is_none());
    }
}
