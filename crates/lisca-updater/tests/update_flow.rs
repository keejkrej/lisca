//! End-to-end feed, signature, and install planning tests.
//!
//! The signature fixture was produced by a test-only Minisign key whose private
//! half is not in the repository. It is deliberately unrelated to the release
//! key in `config::PUBLIC_KEY`: these tests prove the verifier rejects the
//! wrong key, and never stand in for a release signature.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use lisca_updater::{
    prepare_macos_install, validate_app_bundle, CheckOutcome, Target, Transport, UpdateError,
    Updater, UpdaterConfig,
};
use semver::Version;

const FIXTURE_ARCHIVE: &[u8] = include_bytes!("fixtures/LiSCA.app.tar.gz");
const FIXTURE_SIGNATURE: &str = include_str!("fixtures/LiSCA.app.tar.gz.sig");
const FIXTURE_PUBLIC_KEY: &str = include_str!("fixtures/public_key.b64");

const FEED: &str = "https://github.com/keejkrej/lisca/releases/download/lisca-update/latest.json";
const LEGACY_FEED: &str =
    "https://github.com/keejkrej/lisca/releases/download/studio-update/latest.json";
const ARTIFACT: &str =
    "https://github.com/keejkrej/lisca/releases/download/lisca-v0.6.2/LiSCA_aarch64.app.tar.gz";

fn manifest(version: &str, signature: &str, artifact: &str) -> String {
    format!(
        r#"{{
          "version": "{version}",
          "notes": "LiSCA {version}",
          "pub_date": "2026-12-04T00:00:00Z",
          "platforms": {{
            "darwin-aarch64": {{ "signature": {}, "url": "{}" }},
            "windows-x86_64": {{ "signature": "d2lu", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v{version}/LiSCA_{version}_x64-setup.exe" }},
            "linux-x86_64": {{ "signature": "bGludXg=", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v{version}/LiSCA_{version}_amd64.AppImage" }}
          }}
        }}"#,
        serde_json::to_string(signature).unwrap(),
        artifact,
    )
}

/// A manifest that uses the same signed archive for every shipped platform, so
/// each host branch can exercise the version-binding check.
fn manifest_all_platforms(version: &str, signature: &str) -> String {
    let signature = serde_json::to_string(signature).unwrap();
    format!(
        r#"{{
          "version": "{version}",
          "notes": "LiSCA {version}",
          "pub_date": "2026-12-04T00:00:00Z",
          "platforms": {{
            "darwin-aarch64": {{ "signature": {signature}, "url": "{ARTIFACT}" }},
            "windows-x86_64": {{ "signature": {signature}, "url": "{ARTIFACT}" }},
            "linux-x86_64": {{ "signature": {signature}, "url": "{ARTIFACT}" }}
          }}
        }}"#
    )
}

struct FakeTransport {
    responses: HashMap<String, Vec<u8>>,
}

impl FakeTransport {
    fn new(responses: &[(&str, Vec<u8>)]) -> Self {
        Self {
            responses: responses
                .iter()
                .map(|(url, bytes)| ((*url).to_string(), bytes.clone()))
                .collect(),
        }
    }
}

impl Transport for FakeTransport {
    fn fetch(&self, url: &str, _max_bytes: u64) -> Result<Vec<u8>, UpdateError> {
        self.responses
            .get(url)
            .cloned()
            .ok_or_else(|| UpdateError::HttpStatus {
                status: 404,
                url: url.to_string(),
            })
    }
}

fn config(version: &str) -> UpdaterConfig {
    UpdaterConfig::new(
        vec![FEED.to_string(), LEGACY_FEED.to_string()],
        FIXTURE_PUBLIC_KEY.trim(),
        version,
        Target::DarwinAarch64,
    )
    .unwrap()
}

fn signed_manifest() -> Vec<u8> {
    manifest("0.6.2", FIXTURE_SIGNATURE.trim(), ARTIFACT).into_bytes()
}

fn fixtures() -> FakeTransport {
    FakeTransport::new(&[
        (FEED, signed_manifest()),
        (LEGACY_FEED, signed_manifest()),
        (ARTIFACT, FIXTURE_ARCHIVE.to_vec()),
    ])
}

#[test]
fn an_update_is_available_only_when_the_feed_is_newer() {
    let updater = Updater::new(config("0.6.1"), fixtures());
    match updater.check().unwrap() {
        CheckOutcome::Available(update) => {
            assert_eq!(update.version, Version::new(0, 6, 2));
            assert_eq!(update.target, Target::DarwinAarch64);
            assert_eq!(update.url, ARTIFACT);
        }
        other => panic!("expected an update, got {other:?}"),
    }

    for current in ["0.6.2", "0.7.0"] {
        let updater = Updater::new(config(current), fixtures());
        assert!(matches!(
            updater.check().unwrap(),
            CheckOutcome::UpToDate { .. }
        ));
    }
}

#[test]
fn semver_ordering_not_string_ordering_decides() {
    let updater = Updater::new(config("0.9.0"), fixtures());
    assert!(matches!(
        updater.check().unwrap(),
        CheckOutcome::UpToDate { .. }
    ));
}

#[test]
fn falls_back_to_the_legacy_studio_feed() {
    let transport = FakeTransport::new(&[(LEGACY_FEED, signed_manifest())]);
    let updater = Updater::new(config("0.6.1"), transport);
    assert!(matches!(
        updater.check().unwrap(),
        CheckOutcome::Available(_)
    ));
}

#[test]
fn reports_every_unreachable_feed() {
    let updater = Updater::new(config("0.6.1"), FakeTransport::new(&[]));
    let error = updater.check().unwrap_err();
    match error {
        UpdateError::NoFeed(failures) => {
            assert_eq!(failures.len(), 2);
            assert!(failures[0].contains("lisca-update"));
        }
        other => panic!("expected NoFeed, got {other:?}"),
    }
}

#[test]
fn downloads_and_verifies_the_fixture_before_staging_an_install() {
    let updater = Updater::new(config("0.6.1"), fixtures());
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let download = updater.download(&update).unwrap();
    assert_eq!(
        download.artifact().file_name().unwrap(),
        "LiSCA_aarch64.app.tar.gz"
    );
    assert_eq!(fs::read(download.artifact()).unwrap(), FIXTURE_ARCHIVE);

    let dir = tempfile::tempdir().unwrap();
    let current_app = dir.path().join("Applications/LiSCA.app");
    fs::create_dir_all(current_app.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(current_app.join("Contents/Resources")).unwrap();
    fs::write(
        current_app.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>LiSCA</string>
  <key>CFBundleIdentifier</key><string>com.lisca.app</string>
  <key>CFBundleExecutable</key><string>lisca-rune</string>
  <key>CFBundleShortVersionString</key><string>0.6.2</string>
</dict></plist>"#,
    )
    .unwrap();
    let exe = current_app.join("Contents/MacOS/lisca-rune");
    fs::write(&exe, "old").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let plan = prepare_macos_install(download.artifact(), &current_app, &Version::new(0, 6, 2))
        .expect("install plan");
    let installed = plan.apply().unwrap();
    assert!(matches!(installed, lisca_updater::Installed::RestartApp(_)));
    assert_eq!(
        fs::read_to_string(current_app.join("Contents/MacOS/lisca-rune")).unwrap(),
        "#!/bin/sh\nexit 0\n"
    );
    let info = validate_app_bundle(&current_app, &Version::new(0, 6, 2)).unwrap();
    assert_eq!(info.identifier, "com.lisca.app");
}

#[test]
fn rejects_an_artifact_tampered_after_signing() {
    let mut tampered = FIXTURE_ARCHIVE.to_vec();
    tampered[0] ^= 0xff;
    let transport = FakeTransport::new(&[(FEED, signed_manifest()), (ARTIFACT, tampered)]);
    let updater = Updater::new(config("0.6.1"), transport);
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let error = updater.download(&update).unwrap_err();
    assert!(matches!(error, UpdateError::Signature(_)), "{error}");
}

#[test]
fn rejects_a_signature_for_another_release_version() {
    // The fixture's trusted comment records 0.6.2; announce 0.6.3.
    let transport = FakeTransport::new(&[
        (
            FEED,
            manifest("0.6.3", FIXTURE_SIGNATURE.trim(), ARTIFACT).into_bytes(),
        ),
        (ARTIFACT, FIXTURE_ARCHIVE.to_vec()),
    ]);
    let updater = Updater::new(config("0.6.1"), transport);
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let error = updater.download(&update).unwrap_err();
    assert!(
        matches!(error, UpdateError::SignedVersionMismatch { .. }),
        "{error}"
    );
}

#[test]
fn rejects_the_older_signed_version_on_every_platform_branch() {
    for target in Target::REQUIRED {
        // The feed advertises a newer release, but the artifact's valid
        // signature records the older 0.6.2. This is the replay/downgrade case.
        let feed = manifest_all_platforms("0.6.3", FIXTURE_SIGNATURE.trim()).into_bytes();
        let transport = FakeTransport::new(&[(FEED, feed), (ARTIFACT, FIXTURE_ARCHIVE.to_vec())]);
        let target_config = UpdaterConfig::new(
            vec![FEED.to_string()],
            FIXTURE_PUBLIC_KEY.trim(),
            "0.6.1",
            target,
        )
        .unwrap();
        assert!(target_config.require_signed_version);
        let updater = Updater::new(target_config, transport);
        let CheckOutcome::Available(update) = updater.check().unwrap() else {
            panic!("expected an update for {target}");
        };
        let error = updater.download(&update).unwrap_err();
        assert!(
            matches!(
                error,
                UpdateError::SignedVersionMismatch {
                    ref signed,
                    ref announced,
                } if signed == "0.6.2" && announced == "0.6.3"
            ),
            "{target}: {error}"
        );
    }
}

#[test]
fn accepts_the_matching_signed_version_and_rejects_a_newer_announcement() {
    let generated = lisca_updater::generate_keypair().unwrap();
    let data = b"local version-bound release";
    let version = Version::new(0, 6, 2);
    let signature = generated
        .signing_key
        .sign_bytes(
            data,
            Some(&lisca_updater::signing::version_trusted_comment(&version)),
        )
        .unwrap();

    let matching = manifest_all_platforms("0.6.2", &signature).into_bytes();
    let transport = FakeTransport::new(&[(FEED, matching), (ARTIFACT, data.to_vec())]);
    let updater = Updater::new(
        UpdaterConfig::new(
            vec![FEED.to_string()],
            generated.public_key_box.trim(),
            "0.6.1",
            Target::DarwinAarch64,
        )
        .unwrap(),
        transport,
    );
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    updater
        .download(&update)
        .expect("matching version verifies");

    let newer = manifest_all_platforms("0.6.3", &signature).into_bytes();
    let transport = FakeTransport::new(&[(FEED, newer), (ARTIFACT, data.to_vec())]);
    let updater = Updater::new(
        UpdaterConfig::new(
            vec![FEED.to_string()],
            generated.public_key_box.trim(),
            "0.6.1",
            Target::DarwinAarch64,
        )
        .unwrap(),
        transport,
    );
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let error = updater.download(&update).unwrap_err();
    assert!(
        matches!(
            error,
            UpdateError::SignedVersionMismatch {
                ref signed,
                ref announced,
            } if signed == "0.6.2" && announced == "0.6.3"
        ),
        "{error}"
    );
}

#[test]
fn rejects_a_valid_artifact_whose_signature_omits_the_version() {
    let generated = lisca_updater::generate_keypair().unwrap();
    let signature = generated
        .signing_key
        .sign_bytes(b"unsigned version", None)
        .unwrap();
    let feed = manifest_all_platforms("0.6.3", &signature).into_bytes();
    let transport = FakeTransport::new(&[(FEED, feed), (ARTIFACT, b"unsigned version".to_vec())]);
    let updater = Updater::new(
        UpdaterConfig::new(
            vec![FEED.to_string()],
            generated.public_key_box.trim(),
            "0.6.1",
            Target::DarwinAarch64,
        )
        .unwrap(),
        transport,
    );
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let error = updater.download(&update).unwrap_err();
    assert!(
        matches!(error, UpdateError::MissingSignedVersion),
        "{error}"
    );
}

#[test]
fn rejects_the_release_public_key_for_the_test_fixture() {
    let transport = FakeTransport::new(&[
        (FEED, signed_manifest()),
        (ARTIFACT, FIXTURE_ARCHIVE.to_vec()),
    ]);
    let wrong_key = UpdaterConfig::new(
        vec![FEED.to_string()],
        lisca_updater::PUBLIC_KEY,
        "0.6.1",
        Target::DarwinAarch64,
    )
    .unwrap();
    let updater = Updater::new(wrong_key, transport);
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let error = updater.download(&update).unwrap_err();
    assert!(matches!(error, UpdateError::Signature(_)), "{error}");
}

#[test]
fn rejects_a_manifest_without_a_complete_platform_set() {
    let incomplete = br#"{
      "version": "0.6.2",
      "notes": "LiSCA 0.6.2",
      "platforms": {
        "darwin-aarch64": { "signature": "bWFj", "url": "https://github.com/keejkrej/lisca/releases/download/lisca-v0.6.2/LiSCA_aarch64.app.tar.gz" }
      }
    }"#;
    let updater = Updater::new(
        config("0.6.1"),
        FakeTransport::new(&[
            (FEED, incomplete.to_vec()),
            (LEGACY_FEED, incomplete.to_vec()),
        ]),
    );
    let error = updater.check().unwrap_err();
    assert!(matches!(error, UpdateError::NoFeed(_)), "{error}");
    assert!(error.to_string().contains("windows-x86_64"), "{error}");
}

#[test]
fn refuses_to_extract_a_traversing_archive() {
    use flate2::write::GzEncoder;
    use flate2::Compression;

    let dir = tempfile::tempdir().unwrap();
    let archive_path = dir.path().join("evil.tar.gz");
    let file = fs::File::create(&archive_path).unwrap();
    let encoder = GzEncoder::new(file, Compression::default());
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(4);
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_path("safe").unwrap();
    let bytes = header.as_mut_bytes();
    bytes[..100].fill(0);
    let hostile = b"LiSCA.app/../../escaped";
    bytes[..hostile.len()].copy_from_slice(hostile);
    header.set_cksum();
    builder.append(&header, &b"evil"[..]).unwrap();
    builder.finish().unwrap();
    builder.into_inner().unwrap().finish().unwrap();

    let stage = dir.path().join("stage");
    fs::create_dir(&stage).unwrap();
    let error = lisca_updater::extract_app_archive(&archive_path, &stage, "LiSCA.app").unwrap_err();
    assert!(
        error.to_string().contains("unsafe update archive"),
        "{error}"
    );
    assert!(!dir.path().join("escaped").exists());
}

#[test]
fn staged_download_uses_a_private_directory_and_safe_name() {
    let updater = Updater::new(config("0.6.1"), fixtures());
    let CheckOutcome::Available(update) = updater.check().unwrap() else {
        panic!("expected an update");
    };
    let download = updater.download(&update).unwrap();
    assert!(Path::new(download.artifact()).starts_with(std::env::temp_dir()));
    assert!(download.artifact().is_file());
}
