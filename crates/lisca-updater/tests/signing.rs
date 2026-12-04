//! End-to-end CLI signing test with a generated, local Minisign key.
//!
//! No release secret or network is involved. The test proves the native signer
//! writes a `.sig` that the shipped verifier accepts, and that a wrong key or a
//! tampered artifact is rejected.

use std::fs;
use std::process::Command;

use lisca_updater::{generate_keypair, verify_artifact};

fn signer() -> Command {
    Command::new(env!("CARGO_BIN_EXE_lisca-sign"))
}

#[test]
fn generated_key_signs_and_the_updater_verifies() {
    let generated = generate_keypair().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("lisca.key");
    let artifact = dir.path().join("LiSCA_aarch64.app.tar.gz");
    fs::write(&key_path, &generated.secret_key_box).unwrap();
    fs::write(&artifact, b"local release payload").unwrap();

    let output = signer()
        .arg("sign")
        .arg(&artifact)
        .arg("--version")
        .arg("0.6.2")
        .env("TAURI_SIGNING_PRIVATE_KEY", &key_path)
        .env_remove("TAURI_SIGNING_PRIVATE_KEY_PASSWORD")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "signer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Signed"));
    assert!(stdout.contains("0.6.2"));
    assert!(!stdout.contains(&generated.secret_key_box));
    assert!(!stdout.contains(&key_path.display().to_string()));

    let signature_path = format!("{}.sig", artifact.display());
    let signature = fs::read_to_string(&signature_path).unwrap();
    let verified = verify_artifact(
        &generated.public_key_box,
        &signature,
        b"local release payload",
    )
    .expect("the generated key verifies its own signature");
    assert!(verified.trusted_comment.starts_with("timestamp:"));
    assert_eq!(verified.signed_version, Some(semver::Version::new(0, 6, 2)));
    lisca_updater::verify_signed_version(&verified, &semver::Version::new(0, 6, 2), true).unwrap();
    assert!(matches!(
        lisca_updater::verify_signed_version(&verified, &semver::Version::new(0, 6, 3), true,),
        Err(lisca_updater::UpdateError::SignedVersionMismatch { .. })
    ));

    let verify = signer()
        .arg("verify")
        .arg(&artifact)
        .arg("--public-key")
        .arg(generated.public_key_box.trim())
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verify.stderr)
    );

    let other = generate_keypair().unwrap();
    assert!(verify_artifact(&other.public_key_box, &signature, b"local release payload").is_err());
    assert!(verify_artifact(&generated.public_key_box, &signature, b"tampered").is_err());
}

#[test]
fn base64_private_key_and_explicit_password_work_for_an_encrypted_key() {
    use base64::engine::general_purpose::STANDARD as BASE64;
    use base64::Engine as _;

    let pair =
        minisign::KeyPair::generate_encrypted_keypair(Some("local-test-password".into())).unwrap();
    let secret_box = pair.sk.to_box(None).unwrap().into_string();
    let public_box = pair.pk.to_box().unwrap().into_string();
    let artifact = tempfile::NamedTempFile::new().unwrap();
    fs::write(artifact.path(), b"encrypted-key payload").unwrap();

    let output = signer()
        .arg("sign")
        .arg(artifact.path())
        .arg("--version")
        .arg("0.6.2")
        .env("TAURI_SIGNING_PRIVATE_KEY", BASE64.encode(&secret_box))
        .env("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "local-test-password")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "signer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let signature_path = format!("{}.sig", artifact.path().display());
    let signature = fs::read_to_string(signature_path).unwrap();
    let verified = verify_artifact(&public_box, &signature, b"encrypted-key payload").unwrap();
    assert_eq!(verified.signed_version, Some(semver::Version::new(0, 6, 2)));
}

#[test]
fn sign_requires_an_explicit_release_version() {
    let generated = generate_keypair().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("lisca.key");
    let artifact = dir.path().join("payload.bin");
    fs::write(&key_path, &generated.secret_key_box).unwrap();
    fs::write(&artifact, b"payload").unwrap();

    let output = signer()
        .arg("sign")
        .arg(&artifact)
        .env("TAURI_SIGNING_PRIVATE_KEY", &key_path)
        .env_remove("TAURI_SIGNING_PRIVATE_KEY_PASSWORD")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--version"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!std::path::Path::new(&format!("{}.sig", artifact.display())).exists());
}
