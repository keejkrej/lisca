//! Platform-specific install and relaunch plans.
//!
//! The plan is computed after the signature and the bundle identity are
//! verified. Applying it is deliberately small and boring:
//!
//! - macOS: swap the staged `LiSCA.app` with the running bundle on the same
//!   volume, then return the new executable to relaunch.
//! - Linux: copy the AppImage into the current file's directory, keep it
//!   executable, and rename it over the running file atomically.
//! - Windows: leave the signed NSIS installer in a private temp directory and
//!   return the command the shell runs before exiting. The installer itself
//!   replaces the per-user install.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;

use crate::config::{Target, EXECUTABLE_NAME, PRODUCT_IDENTIFIER, PRODUCT_NAME};
use crate::error::UpdateError;
use crate::extract::extract_app_archive;

/// The macOS bundle name inside the updater archive and under `/Applications`.
pub const MACOS_BUNDLE_NAME: &str = "LiSCA.app";

/// An install that has already been checked and staged.
#[derive(Debug)]
pub enum InstallPlan {
    /// The staged bundle and the bundle path to replace.
    MacAppSwap {
        staged_app: PathBuf,
        current_app: PathBuf,
        /// Keeps the staging tree alive until the swap; dropping it after the
        /// swap removes the old bundle.
        _staging: tempfile::TempDir,
    },
    /// The downloaded AppImage and the file the user runs.
    AppImageReplace { staged: PathBuf, current: PathBuf },
    /// The signed NSIS installer and the arguments to pass it.
    WindowsInstaller {
        installer: PathBuf,
        args: Vec<String>,
    },
}

/// What the caller must do after a successful apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// Relaunch this executable, then exit the old process.
    RestartApp(PathBuf),
    /// The AppImage at this path is the new version; relaunch it and exit.
    RestartAppImage(PathBuf),
    /// Launch this installer with these arguments, then exit. The installer
    /// owns the remaining files.
    RunInstaller { program: PathBuf, args: Vec<String> },
}

/// Values read from a bundle's `Info.plist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppBundleInfo {
    pub identifier: String,
    pub name: String,
    pub executable: String,
    pub version: String,
}

/// Check that `app` is the LiSCA bundle at the version the feed announced.
///
/// This is the "exact target identity" check: a correctly signed archive for
/// another app, or for another version, is not installed over LiSCA.
pub fn validate_app_bundle(
    app: &Path,
    expected_version: &Version,
) -> Result<AppBundleInfo, UpdateError> {
    let plist = app.join("Contents").join("Info.plist");
    let value = plist::Value::from_file(&plist).map_err(|error| {
        UpdateError::UnsafeArchive(format!("cannot read {}: {error}", plist.display()))
    })?;
    let dictionary = value.as_dictionary().ok_or_else(|| {
        UpdateError::UnsafeArchive(format!("{} is not a dictionary", plist.display()))
    })?;
    let get = |key: &str| -> String {
        dictionary
            .get(key)
            .and_then(plist::Value::as_string)
            .unwrap_or("<missing>")
            .to_string()
    };

    let info = AppBundleInfo {
        identifier: get("CFBundleIdentifier"),
        name: get("CFBundleName"),
        executable: get("CFBundleExecutable"),
        version: get("CFBundleShortVersionString"),
    };
    let expect = |field, expected: &str, found: &str| -> Result<(), UpdateError> {
        if expected == found {
            Ok(())
        } else {
            Err(UpdateError::BundleIdentity {
                field,
                expected: expected.to_string(),
                found: found.to_string(),
            })
        }
    };
    expect("CFBundleIdentifier", PRODUCT_IDENTIFIER, &info.identifier)?;
    expect("CFBundleName", PRODUCT_NAME, &info.name)?;
    expect("CFBundleExecutable", EXECUTABLE_NAME, &info.executable)?;
    expect(
        "CFBundleShortVersionString",
        &expected_version.to_string(),
        &info.version,
    )?;

    let executable = app.join("Contents").join("MacOS").join(EXECUTABLE_NAME);
    let metadata =
        fs::metadata(&executable).map_err(|error| UpdateError::io(&executable, error))?;
    if !metadata.is_file() {
        return Err(UpdateError::UnsafeArchive(format!(
            "{} is not a file",
            executable.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(UpdateError::UnsafeArchive(format!(
                "{} is not executable",
                executable.display()
            )));
        }
    }
    Ok(info)
}

/// The bundle containing the running executable, if it is running from one.
pub fn current_macos_app_bundle() -> Result<PathBuf, UpdateError> {
    let exe = std::env::current_exe()
        .map_err(|error| UpdateError::NotRunningFromBundle(error.to_string()))?;
    let app = exe
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .ok_or_else(|| {
            UpdateError::NotRunningFromBundle(format!("{} has no bundle parent", exe.display()))
        })?;
    if app.extension().and_then(|value| value.to_str()) != Some("app")
        || !app.join("Contents").join("Info.plist").is_file()
    {
        return Err(UpdateError::NotRunningFromBundle(format!(
            "{} is not inside a .app bundle",
            exe.display()
        )));
    }
    Ok(app.to_path_buf())
}

/// The AppImage file the user launched.
pub fn current_linux_appimage() -> Result<PathBuf, UpdateError> {
    if let Some(value) = std::env::var_os("APPIMAGE") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(UpdateError::NotRunningFromBundle(format!(
            "APPIMAGE={} is not a file",
            path.display()
        )));
    }
    let exe = std::env::current_exe()
        .map_err(|error| UpdateError::NotRunningFromBundle(error.to_string()))?;
    if exe.extension().and_then(|value| value.to_str()) == Some("AppImage") {
        return Ok(exe);
    }
    Err(UpdateError::NotRunningFromBundle(
        "run LiSCA from its AppImage or set APPIMAGE".to_string(),
    ))
}

/// Extract and validate the macOS updater archive beside the running bundle.
pub fn prepare_macos_install(
    archive: &Path,
    current_app: &Path,
    expected_version: &Version,
) -> Result<InstallPlan, UpdateError> {
    let parent = current_app.parent().ok_or_else(|| {
        UpdateError::UnsupportedTarget(format!("{} has no parent", current_app.display()))
    })?;
    fs::create_dir_all(parent).map_err(|error| UpdateError::io(parent, error))?;
    let staging = tempfile::Builder::new()
        .prefix(".LiSCA.app.update-")
        .tempdir_in(parent)
        .map_err(|error| UpdateError::io(parent, error))?;
    let staged_app = extract_app_archive(archive, staging.path(), MACOS_BUNDLE_NAME)?;
    // The staging directory is private (0700); the bundle that replaces the
    // installed app keeps the normal 0755 application permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged_app, fs::Permissions::from_mode(0o755))
            .map_err(|error| UpdateError::io(&staged_app, error))?;
    }
    validate_app_bundle(&staged_app, expected_version)?;
    Ok(InstallPlan::MacAppSwap {
        staged_app,
        current_app: current_app.to_path_buf(),
        _staging: staging,
    })
}

pub fn prepare_appimage_install(
    artifact: &Path,
    current: &Path,
) -> Result<InstallPlan, UpdateError> {
    let metadata = fs::metadata(artifact).map_err(|error| UpdateError::io(artifact, error))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(UpdateError::UnsupportedTarget(format!(
            "{} is not a non-empty AppImage",
            artifact.display()
        )));
    }
    if current.parent().is_none() {
        return Err(UpdateError::UnsupportedTarget(format!(
            "{} has no parent directory",
            current.display()
        )));
    }
    Ok(InstallPlan::AppImageReplace {
        staged: artifact.to_path_buf(),
        current: current.to_path_buf(),
    })
}

pub fn prepare_windows_install(artifact: &Path) -> Result<InstallPlan, UpdateError> {
    let metadata = fs::metadata(artifact).map_err(|error| UpdateError::io(artifact, error))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(UpdateError::UnsupportedTarget(format!(
            "{} is not a non-empty installer",
            artifact.display()
        )));
    }
    Ok(InstallPlan::WindowsInstaller {
        installer: artifact.to_path_buf(),
        // `/S` is NSIS silent mode. The per-user installer replaces LiSCA in
        // place; the caller exits immediately after launching it.
        args: vec!["/S".to_string()],
    })
}

/// Build the plan for a host, using the running app's own paths by default.
pub fn prepare_install(
    target: Target,
    artifact: &Path,
    expected_version: &Version,
) -> Result<InstallPlan, UpdateError> {
    match target {
        Target::DarwinAarch64 | Target::DarwinX86_64 => {
            let current = current_macos_app_bundle()?;
            prepare_macos_install(artifact, &current, expected_version)
        }
        Target::LinuxX86_64 | Target::LinuxAarch64 => {
            let current = current_linux_appimage()?;
            prepare_appimage_install(artifact, &current)
        }
        Target::WindowsX86_64 => prepare_windows_install(artifact),
    }
}

impl InstallPlan {
    /// Apply the filesystem transaction. The returned action is the caller's
    /// relaunch step; nothing is spawned here.
    pub fn apply(self) -> Result<Installed, UpdateError> {
        match self {
            InstallPlan::MacAppSwap {
                staged_app,
                current_app,
                _staging,
            } => {
                swap_app_bundle(&staged_app, &current_app)?;
                Ok(Installed::RestartApp(
                    current_app
                        .join("Contents")
                        .join("MacOS")
                        .join(EXECUTABLE_NAME),
                ))
            }
            InstallPlan::AppImageReplace { staged, current } => {
                replace_appimage_atomically(&staged, &current)?;
                Ok(Installed::RestartAppImage(current))
            }
            InstallPlan::WindowsInstaller { installer, args } => {
                let program = stage_windows_installer(&installer)?;
                Ok(Installed::RunInstaller { program, args })
            }
        }
    }
}

fn swap_app_bundle(staged: &Path, current: &Path) -> Result<(), UpdateError> {
    if !current.exists() {
        fs::rename(staged, current).map_err(|error| UpdateError::io(current, error))?;
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        match exchange_paths(staged, current) {
            Ok(()) => return Ok(()),
            // Some filesystems do not implement RENAME_SWAP. Fall back to the
            // two-step swap below.
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
            Err(error) => return Err(UpdateError::io(current, error)),
        }
    }

    let backup = current.with_file_name(format!(".LiSCA.app.old-{}", std::process::id()));
    let _ = fs::remove_dir_all(&backup);
    fs::rename(current, &backup).map_err(|error| UpdateError::io(current, error))?;
    if let Err(error) = fs::rename(staged, current) {
        let _ = fs::rename(&backup, current);
        return Err(UpdateError::io(current, error));
    }
    let _ = fs::remove_dir_all(backup);
    Ok(())
}

#[cfg(target_os = "macos")]
fn exchange_paths(a: &Path, b: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let a = CString::new(a.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let b = CString::new(b.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: both pointers are valid NUL-terminated strings for the call, and
    // `renamex_np` does not retain them.
    let result = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    if result == 0 {
        Ok(())
    } else {
        let error = io::Error::last_os_error();
        // EINVAL/ENOTSUP mean this filesystem cannot swap.
        match error.raw_os_error() {
            Some(libc::EINVAL) | Some(libc::ENOTSUP) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "filesystem does not support RENAME_SWAP",
            )),
            _ => Err(error),
        }
    }
}

fn replace_appimage_atomically(staged: &Path, current: &Path) -> Result<(), UpdateError> {
    let parent = current.parent().ok_or_else(|| {
        UpdateError::UnsupportedTarget(format!("{} has no parent", current.display()))
    })?;
    fs::create_dir_all(parent).map_err(|error| UpdateError::io(parent, error))?;

    let previous_mode = fs::metadata(current).ok().map(|metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.permissions().mode() & 0o777
        }
        #[cfg(not(unix))]
        {
            let _ = metadata;
            0o755
        }
    });

    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| UpdateError::io(parent, error))?;
    let mut source = File::open(staged).map_err(|error| UpdateError::io(staged, error))?;
    io::copy(&mut source, temporary.as_file_mut())
        .map_err(|error| UpdateError::io(parent, error))?;
    temporary
        .as_file_mut()
        .sync_all()
        .map_err(|error| UpdateError::io(parent, error))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Keep the user's executable bits but never install a non-executable
        // AppImage. A fresh appimage is 0755.
        let mode = previous_mode
            .filter(|mode| mode & 0o111 != 0)
            .unwrap_or(0o755);
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|error| UpdateError::io(parent, error))?;
    }

    temporary
        .persist(current)
        .map_err(|error| UpdateError::io(current, error.error))?;

    #[cfg(unix)]
    fsync_directory(parent);
    Ok(())
}

#[cfg(unix)]
fn fsync_directory(path: &Path) {
    if let Ok(directory) = File::open(path) {
        let _ = directory.sync_all();
    }
}

fn stage_windows_installer(installer: &Path) -> Result<PathBuf, UpdateError> {
    let directory = tempfile::Builder::new()
        .prefix("lisca-updater-")
        .tempdir()
        .map_err(|error| UpdateError::io(std::env::temp_dir(), error))?
        .keep();
    let name = installer
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.to_ascii_lowercase().ends_with(".exe"))
        .unwrap_or("LiSCA-setup.exe");
    let target = directory.join(name);
    let mut source = File::open(installer).map_err(|error| UpdateError::io(installer, error))?;
    let mut output = File::create(&target).map_err(|error| UpdateError::io(&target, error))?;
    io::copy(&mut source, &mut output).map_err(|error| UpdateError::io(&target, error))?;
    output
        .sync_all()
        .map_err(|error| UpdateError::io(&target, error))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn app(root: &Path, version: &str, marker: &str) -> PathBuf {
        let app = root.join(MACOS_BUNDLE_NAME);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>LiSCA</string>
  <key>CFBundleIdentifier</key><string>com.lisca.app</string>
  <key>CFBundleExecutable</key><string>lisca-rune</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>
"#
            ),
        )
        .unwrap();
        let executable = app.join("Contents/MacOS/lisca-rune");
        fs::write(&executable, marker).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        app
    }

    #[test]
    fn validates_the_exact_bundle_identity() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path(), "0.6.2", "new");
        let info = validate_app_bundle(&app, &Version::new(0, 6, 2)).unwrap();
        assert_eq!(info.identifier, PRODUCT_IDENTIFIER);
        assert!(validate_app_bundle(&app, &Version::new(0, 6, 3)).is_err());
    }

    #[test]
    fn rejects_a_bundle_with_another_identifier() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path(), "0.6.2", "new");
        let plist = app.join("Contents/Info.plist");
        let contents = fs::read_to_string(&plist).unwrap().replace(
            "<string>com.lisca.app</string>",
            "<string>com.example.other</string>",
        );
        fs::write(&plist, contents).unwrap();
        let error = validate_app_bundle(&app, &Version::new(0, 6, 2)).unwrap_err();
        assert!(error.to_string().contains("CFBundleIdentifier"), "{error}");
    }

    #[test]
    fn swaps_a_staged_app_over_the_running_one() {
        let dir = tempfile::tempdir().unwrap();
        let current = app(dir.path(), "0.6.1", "old");
        let staging_dir = dir.path().join("stage");
        fs::create_dir(&staging_dir).unwrap();
        let staged = app(&staging_dir, "0.6.2", "new");
        let plan = InstallPlan::MacAppSwap {
            staged_app: staged,
            current_app: current.clone(),
            _staging: tempfile::tempdir_in(dir.path()).unwrap(),
        };
        let installed = plan.apply().unwrap();
        assert_eq!(
            installed,
            Installed::RestartApp(current.join("Contents/MacOS/lisca-rune"))
        );
        assert_eq!(
            fs::read_to_string(current.join("Contents/MacOS/lisca-rune")).unwrap(),
            "new"
        );
    }

    #[cfg(unix)]
    #[test]
    fn replaces_an_appimage_atomically_and_keeps_it_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("LiSCA_0.6.1_amd64.AppImage");
        let staged = dir.path().join("download");
        fs::write(&current, "old").unwrap();
        fs::set_permissions(&current, fs::Permissions::from_mode(0o750)).unwrap();
        fs::write(&staged, "new").unwrap();
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o644)).unwrap();

        let installed = prepare_appimage_install(&staged, &current)
            .unwrap()
            .apply()
            .unwrap();
        assert_eq!(installed, Installed::RestartAppImage(current.clone()));
        assert_eq!(fs::read_to_string(&current).unwrap(), "new");
        assert_eq!(
            fs::metadata(&current).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert!(
            !dir.path().join("download").exists() || fs::read_to_string(&staged).unwrap() == "new"
        );
    }

    #[test]
    fn returns_the_nsis_launch_plan_after_staging() {
        let dir = tempfile::tempdir().unwrap();
        let installer = dir.path().join("LiSCA_0.6.2_x64-setup.exe");
        fs::write(&installer, b"MZ-installer").unwrap();
        let installed = prepare_windows_install(&installer)
            .unwrap()
            .apply()
            .unwrap();
        match installed {
            Installed::RunInstaller { program, args } => {
                assert_eq!(args, vec!["/S".to_string()]);
                assert!(program.is_file());
                assert_eq!(fs::read(program).unwrap(), b"MZ-installer");
            }
            other => panic!("expected RunInstaller, got {other:?}"),
        }
    }

    #[test]
    fn refuses_an_empty_artifact() {
        let dir = tempfile::tempdir().unwrap();
        let artifact = dir.path().join("empty");
        File::create(&artifact).unwrap().flush().unwrap();
        assert!(prepare_appimage_install(&artifact, &dir.path().join("current")).is_err());
        assert!(prepare_windows_install(&artifact).is_err());
    }
}
