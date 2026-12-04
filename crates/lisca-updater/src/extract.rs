//! Safe extraction of the macOS updater archive.
//!
//! A `.app.tar.gz` is attacker-controlled until the Minisign signature passes.
//! Even then it is untrusted input: entries must stay inside the staging
//! directory, only files and directories are accepted, and the archive must
//! contain exactly the expected `LiSCA.app` root. Absolute paths, `..`, and
//! links are rejected before anything is written.

use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

use crate::error::UpdateError;

/// Maximum bytes in one extracted file.
pub const MAX_ENTRY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Maximum bytes extracted from one archive.
pub const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// Maximum entries in one archive.
pub const MAX_ENTRIES: usize = 200_000;

/// Extract `archive` into the empty directory `dest`, returning the bundle
/// directory. `bundle_name` must be the exact `LiSCA.app` directory name.
pub fn extract_app_archive(
    archive: &Path,
    dest: &Path,
    bundle_name: &str,
) -> Result<PathBuf, UpdateError> {
    if !dest.is_dir() {
        return Err(UpdateError::UnsafeArchive(format!(
            "staging directory {} does not exist",
            dest.display()
        )));
    }
    let mut existing = fs::read_dir(dest).map_err(|error| UpdateError::io(dest, error))?;
    if existing.next().is_some() {
        return Err(UpdateError::UnsafeArchive(format!(
            "staging directory {} is not empty",
            dest.display()
        )));
    }

    let file = File::open(archive).map_err(|error| UpdateError::io(archive, error))?;
    let decoder = GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);

    let entries = tar
        .entries()
        .map_err(|error| UpdateError::UnsafeArchive(format!("cannot read archive: {error}")))?;
    let mut count = 0usize;
    let mut total = 0u64;

    for entry in entries {
        let mut entry = entry
            .map_err(|error| UpdateError::UnsafeArchive(format!("cannot read entry: {error}")))?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(UpdateError::UnsafeArchive(format!(
                "archive has more than {MAX_ENTRIES} entries"
            )));
        }

        let entry_type = entry.header().entry_type();
        if !entry_type.is_file() && !entry_type.is_dir() {
            return Err(UpdateError::UnsafeArchive(format!(
                "entry {:?} is not a regular file or directory",
                entry.path().unwrap_or_default()
            )));
        }

        let path = entry
            .path()
            .map_err(|error| UpdateError::UnsafeArchive(format!("invalid entry path: {error}")))?
            .into_owned();
        validate_entry_path(&path, bundle_name)?;

        let size = entry.header().size().unwrap_or(0);
        if entry_type.is_file() {
            if size > MAX_ENTRY_BYTES {
                return Err(UpdateError::UnsafeArchive(format!(
                    "entry {} is larger than {MAX_ENTRY_BYTES} bytes",
                    path.display()
                )));
            }
            total = total.saturating_add(size);
            if total > MAX_TOTAL_BYTES {
                return Err(UpdateError::UnsafeArchive(format!(
                    "archive expands past {MAX_TOTAL_BYTES} bytes"
                )));
            }
        }

        // `unpack_in` performs its own containment check and preserves modes.
        let unpacked = entry
            .unpack_in(dest)
            .map_err(|error| UpdateError::UnsafeArchive(format!("cannot extract: {error}")))?;
        if !unpacked {
            return Err(UpdateError::UnsafeArchive(format!(
                "entry {} escapes {}",
                path.display(),
                dest.display()
            )));
        }
    }

    let bundle = dest.join(bundle_name);
    let metadata =
        fs::symlink_metadata(&bundle).map_err(|error| UpdateError::io(&bundle, error))?;
    if !metadata.file_type().is_dir() || metadata.file_type().is_symlink() {
        return Err(UpdateError::UnsafeArchive(format!(
            "{} is not a real directory",
            bundle.display()
        )));
    }
    let canonical_dest = fs::canonicalize(dest).map_err(|error| UpdateError::io(dest, error))?;
    let canonical_bundle =
        fs::canonicalize(&bundle).map_err(|error| UpdateError::io(&bundle, error))?;
    if !canonical_bundle.starts_with(&canonical_dest) {
        return Err(UpdateError::UnsafeArchive(format!(
            "{} escapes {}",
            canonical_bundle.display(),
            canonical_dest.display()
        )));
    }
    Ok(bundle)
}

fn validate_entry_path(path: &Path, bundle_name: &str) -> Result<(), UpdateError> {
    let mut components = path.components();
    match components.next() {
        Some(Component::Normal(first)) if first == bundle_name => {}
        _ => {
            return Err(UpdateError::UnsafeArchive(format!(
                "entry {} is not inside {bundle_name}",
                path.display()
            )))
        }
    }
    for component in components {
        if !matches!(component, Component::Normal(_)) {
            return Err(UpdateError::UnsafeArchive(format!(
                "entry {} contains a non-normal path component",
                path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::{self, Write};

    fn archive(entries: &[(&str, &[u8], tar::EntryType)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("update.tar.gz");
        let file = File::create(&path).expect("create");
        let encoder = GzEncoder::new(file, Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for (name, data, kind) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_entry_type(*kind);
            header.set_cksum();
            builder
                .append_data(&mut header, name, io::Cursor::new(*data))
                .expect("append");
        }
        builder.finish().expect("finish");
        let file = builder.into_inner().expect("into inner");
        file.finish().expect("finish gzip");
        (dir, path)
    }

    #[test]
    fn extracts_the_expected_bundle() {
        let (dir, path) = archive(&[
            ("LiSCA.app", b"", tar::EntryType::Directory),
            (
                "LiSCA.app/Contents/Info.plist",
                b"plist",
                tar::EntryType::Regular,
            ),
        ]);
        let dest = dir.path().join("stage");
        fs::create_dir(&dest).unwrap();
        let bundle = extract_app_archive(&path, &dest, "LiSCA.app").unwrap();
        assert_eq!(bundle, dest.join("LiSCA.app"));
        assert!(bundle.join("Contents/Info.plist").is_file());
    }

    fn append_raw_path(builder: &mut tar::Builder<GzEncoder<File>>, name: &str, data: &[u8]) {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        // `set_path` and `append_data` reject traversal, so write the hostile
        // name directly into the 100-byte ustar name field.
        header.set_path("safe").unwrap();
        let bytes = header.as_mut_bytes();
        bytes[..100].fill(0);
        let raw = name.as_bytes();
        bytes[..raw.len()].copy_from_slice(raw);
        header.set_cksum();
        builder
            .append(&header, io::Cursor::new(data))
            .expect("append raw");
    }

    fn hostile_archive(name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("update.tar.gz");
        let file = File::create(&path).expect("create");
        let encoder = GzEncoder::new(file, Compression::default());
        let mut builder = tar::Builder::new(encoder);
        append_raw_path(&mut builder, name, b"escape");
        builder.finish().expect("finish");
        builder
            .into_inner()
            .expect("into inner")
            .finish()
            .expect("finish gzip");
        (dir, path)
    }

    #[test]
    fn rejects_parent_and_absolute_entries() {
        for name in ["LiSCA.app/../../escape", "/LiSCA.app/Contents/payload"] {
            let (dir, path) = hostile_archive(name);
            let dest = dir.path().join("stage");
            fs::create_dir(&dest).unwrap();
            let error = extract_app_archive(&path, &dest, "LiSCA.app").unwrap_err();
            assert!(
                error.to_string().contains("unsafe update archive"),
                "{error}"
            );
            assert!(!dir.path().join("escape").exists());
        }
    }

    #[test]
    fn rejects_a_link_entry() {
        let (dir, path) = archive(&[
            ("LiSCA.app", b"", tar::EntryType::Directory),
            (
                "LiSCA.app/Contents/link",
                b"../../escape",
                tar::EntryType::Symlink,
            ),
        ]);
        let dest = dir.path().join("stage");
        fs::create_dir(&dest).unwrap();
        let error = extract_app_archive(&path, &dest, "LiSCA.app").unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
    }

    #[test]
    fn rejects_a_bundle_with_another_name() {
        let (dir, path) = archive(&[
            ("Other.app", b"", tar::EntryType::Directory),
            (
                "Other.app/Contents/Info.plist",
                b"plist",
                tar::EntryType::Regular,
            ),
        ]);
        let dest = dir.path().join("stage");
        fs::create_dir(&dest).unwrap();
        assert!(extract_app_archive(&path, &dest, "LiSCA.app").is_err());
    }

    #[test]
    fn refuses_a_non_empty_staging_directory() {
        let (dir, path) = archive(&[("LiSCA.app", b"", tar::EntryType::Directory)]);
        let dest = dir.path().join("stage");
        fs::create_dir(&dest).unwrap();
        let mut file = File::create(dest.join("old")).unwrap();
        file.write_all(b"old").unwrap();
        assert!(extract_app_archive(&path, &dest, "LiSCA.app").is_err());
    }
}
