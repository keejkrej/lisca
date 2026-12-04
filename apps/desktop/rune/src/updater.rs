//! Native update lifecycle for the Rune shell.
//!
//! The shell consumes `lisca-updater` directly: canonical `apps/desktop/product.json`
//! identity/feed/public key, the signed static manifest, verified artifact
//! staging, and a platform `InstallPlan`. Checks and installs run on one worker
//! thread; the UI only renders reported state and never blocks a frame.

use std::{
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::Instant,
};

use rune::tok::space;
use rune::{row, El};

use lisca_updater::{
    current_linux_appimage, current_macos_app_bundle, validate_app_bundle, CheckOutcome, Installed,
    StagedDownload, Target, UpdateCandidate, UpdateError, Updater, UpdaterConfig, UreqTransport,
};

use crate::ui::{self, Paint};

/// One update worker operation.
pub enum UpdateCommand {
    Check,
    Install(UpdateCandidate),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePhase {
    Checking,
    Downloading,
    Verifying,
    Installing,
}

impl UpdatePhase {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking the signed feed…",
            Self::Downloading => "Downloading the signed artifact…",
            Self::Verifying => "Verifying signature and platform identity…",
            Self::Installing => "Applying the platform installer…",
        }
    }
}

enum UpdateReply {
    Checked(Result<CheckOutcome, String>),
    Phase(UpdatePhase),
    Installed(Result<Installed, String>),
}

/// The seam the dashboard tests use instead of a real host install. Production
/// implements it with `Updater<UreqTransport>` and the platform `InstallPlan`.
pub trait UpdateEngine: Send + 'static {
    fn check(&self) -> Result<CheckOutcome, UpdateError>;
    fn download(&self, candidate: &UpdateCandidate) -> Result<StagedDownload, UpdateError>;
    fn install(&self, download: &StagedDownload) -> Result<Installed, UpdateError>;
    fn install_supported(&self) -> bool;
    fn install_hint(&self) -> Option<String>;
}

struct NativeEngine {
    updater: Updater<UreqTransport>,
    install_supported: bool,
    install_hint: Option<String>,
}

impl UpdateEngine for NativeEngine {
    fn check(&self) -> Result<CheckOutcome, UpdateError> {
        self.updater.check()
    }

    fn download(&self, candidate: &UpdateCandidate) -> Result<StagedDownload, UpdateError> {
        self.updater.download(candidate)
    }

    fn install(&self, download: &StagedDownload) -> Result<Installed, UpdateError> {
        let plan = self.updater.stage_install(download)?;
        plan.apply()
    }

    fn install_supported(&self) -> bool {
        self.install_supported
    }

    fn install_hint(&self) -> Option<String> {
        self.install_hint.clone()
    }
}

/// The one worker that owns update network/download work.
struct UpdateWorker {
    tx: Sender<UpdateCommand>,
    rx: Receiver<UpdateReply>,
}

impl UpdateWorker {
    fn spawn(engine: Box<dyn UpdateEngine>) -> Self {
        let (tx, rx) = mpsc::channel();
        let (reply_tx, replies) = mpsc::channel();
        thread::Builder::new()
            .name("lisca-updater".to_string())
            .spawn(move || {
                while let Ok(command) = rx.recv() {
                    match command {
                        UpdateCommand::Check => {
                            let _ = reply_tx.send(UpdateReply::Checked(
                                engine.check().map_err(|error| error.to_string()),
                            ));
                        }
                        UpdateCommand::Install(candidate) => {
                            let _ = reply_tx.send(UpdateReply::Phase(UpdatePhase::Downloading));
                            let result = engine
                                .download(&candidate)
                                .and_then(|download| {
                                    let _ =
                                        reply_tx.send(UpdateReply::Phase(UpdatePhase::Verifying));
                                    let _ =
                                        reply_tx.send(UpdateReply::Phase(UpdatePhase::Installing));
                                    engine.install(&download)
                                })
                                .map_err(|error| error.to_string());
                            let _ = reply_tx.send(UpdateReply::Installed(result));
                        }
                    }
                }
            })
            .expect("spawn the LiSCA updater worker");
        Self { tx, rx: replies }
    }

    fn send(&self, command: UpdateCommand) -> Result<(), String> {
        self.tx
            .send(command)
            .map_err(|_| "the update worker has stopped".to_string())
    }

    fn drain(&self) -> Vec<UpdateReply> {
        let mut replies = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(reply) => replies.push(reply),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return replies,
            }
        }
    }
}

pub struct UpdateState {
    worker: Option<UpdateWorker>,
    pub current_version: String,
    pub channel: &'static str,
    pub checking: bool,
    pub installing: bool,
    pub phase: Option<UpdatePhase>,
    pub outcome: Option<CheckOutcome>,
    pub candidate: Option<UpdateCandidate>,
    pub installed: Option<Installed>,
    pub error: Option<String>,
    pub install_supported: bool,
    pub install_hint: Option<String>,
    pub last_checked: Option<Instant>,
    auto_checked: bool,
    allow_relaunch: bool,
    relaunch_taken: bool,
}

impl UpdateState {
    /// A production state over the canonical product identity and feed.
    pub fn native() -> Self {
        match product_identity() {
            Ok(product) => {
                let target = match Target::host() {
                    Ok(target) => target,
                    Err(error) => return Self::configuration_error(error.to_string()),
                };
                let config = match UpdaterConfig::new(
                    product.endpoints,
                    product.public_key,
                    product.version.clone(),
                    target,
                ) {
                    Ok(config) => config,
                    Err(error) => return Self::configuration_error(error.to_string()),
                };
                let (install_supported, install_hint) = install_status(target, &product.version);
                Self::with_engine(
                    Box::new(NativeEngine {
                        updater: Updater::new(config, UreqTransport::default()),
                        install_supported,
                        install_hint,
                    }),
                    product.version,
                    true,
                )
            }
            Err(error) => Self::configuration_error(error),
        }
    }

    /// No worker in this window (headless fixture or an isolated test).
    pub fn disabled() -> Self {
        Self {
            worker: None,
            current_version: "unavailable".to_string(),
            channel: "stable",
            checking: false,
            installing: false,
            phase: None,
            outcome: None,
            candidate: None,
            installed: None,
            error: Some("The update service is not enabled in this window.".to_string()),
            install_supported: false,
            install_hint: None,
            last_checked: None,
            auto_checked: true,
            allow_relaunch: false,
            relaunch_taken: false,
        }
    }

    fn configuration_error(error: String) -> Self {
        Self {
            worker: None,
            current_version: "unknown".to_string(),
            channel: "stable",
            checking: false,
            installing: false,
            phase: None,
            outcome: None,
            candidate: None,
            installed: None,
            error: Some(format!("Update configuration is invalid: {error}")),
            install_supported: false,
            install_hint: None,
            last_checked: None,
            auto_checked: true,
            allow_relaunch: false,
            relaunch_taken: false,
        }
    }

    /// Test/host seam. `allow_relaunch` is false unless a packaged shell asks.
    pub fn with_engine(
        engine: Box<dyn UpdateEngine>,
        current_version: impl Into<String>,
        allow_relaunch: bool,
    ) -> Self {
        let install_supported = engine.install_supported();
        let install_hint = engine.install_hint();
        Self {
            worker: Some(UpdateWorker::spawn(engine)),
            current_version: current_version.into(),
            channel: "stable",
            checking: false,
            installing: false,
            phase: None,
            outcome: None,
            candidate: None,
            installed: None,
            error: None,
            install_supported,
            install_hint,
            last_checked: None,
            auto_checked: false,
            allow_relaunch,
            relaunch_taken: false,
        }
    }

    pub fn auto_check(&mut self) {
        if !self.auto_checked {
            self.auto_checked = true;
            self.check();
        }
    }

    pub fn busy(&self) -> bool {
        self.checking || self.installing
    }

    pub fn check(&mut self) {
        if self.busy() {
            return;
        }
        let Some(worker) = &self.worker else {
            return;
        };
        self.checking = true;
        self.phase = Some(UpdatePhase::Checking);
        self.outcome = None;
        self.candidate = None;
        self.error = None;
        if let Err(error) = worker.send(UpdateCommand::Check) {
            self.checking = false;
            self.phase = None;
            self.error = Some(error);
        }
    }

    pub fn install(&mut self) {
        if self.busy() || !self.install_supported {
            return;
        }
        let Some(candidate) = self.candidate.clone() else {
            return;
        };
        let Some(worker) = &self.worker else {
            return;
        };
        self.installing = true;
        self.phase = Some(UpdatePhase::Downloading);
        self.error = None;
        self.installed = None;
        if let Err(error) = worker.send(UpdateCommand::Install(candidate)) {
            self.installing = false;
            self.phase = None;
            self.error = Some(error);
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let mut changed = false;
        for reply in worker.drain() {
            changed = true;
            match reply {
                UpdateReply::Checked(result) => {
                    self.checking = false;
                    self.phase = None;
                    self.last_checked = Some(Instant::now());
                    match result {
                        Ok(outcome @ CheckOutcome::UpToDate { .. }) => {
                            self.outcome = Some(outcome);
                            self.candidate = None;
                            self.error = None;
                        }
                        Ok(CheckOutcome::Available(candidate)) => {
                            self.candidate = Some(candidate.clone());
                            self.outcome = Some(CheckOutcome::Available(candidate));
                            self.error = None;
                        }
                        Err(error) => {
                            self.outcome = None;
                            self.candidate = None;
                            self.error = Some(error);
                        }
                    }
                }
                UpdateReply::Phase(phase) => {
                    self.phase = Some(phase);
                }
                UpdateReply::Installed(result) => {
                    self.installing = false;
                    self.phase = None;
                    match result {
                        Ok(installed) => {
                            self.installed = Some(installed);
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
        changed
    }

    pub fn take_relaunch(&mut self) -> Option<Installed> {
        if !self.allow_relaunch || self.relaunch_taken {
            return None;
        }
        let installed = self.installed.clone()?;
        self.relaunch_taken = true;
        Some(installed)
    }

    pub fn status_label(&self) -> String {
        if self.installing {
            return self
                .phase
                .unwrap_or(UpdatePhase::Downloading)
                .label()
                .to_string();
        }
        if self.checking {
            return UpdatePhase::Checking.label().to_string();
        }
        if self.error.is_some() {
            return "Update error".to_string();
        }
        match &self.outcome {
            Some(CheckOutcome::UpToDate { current, latest }) => {
                format!("Up to date · {current} (latest {latest})")
            }
            Some(CheckOutcome::Available(candidate)) => {
                format!(
                    "Update available · {} (current {})",
                    candidate.version, self.current_version
                )
            }
            None => "Not checked yet".to_string(),
        }
    }

    pub fn can_check(&self) -> bool {
        self.worker.is_some() && !self.busy()
    }

    pub fn can_install(&self) -> bool {
        self.candidate.is_some() && self.install_supported && !self.busy()
    }
}

struct ProductIdentity {
    version: String,
    endpoints: Vec<String>,
    public_key: String,
}

fn product_identity() -> Result<ProductIdentity, String> {
    let root: serde_json::Value = serde_json::from_str(include_str!("../../product.json"))
        .map_err(|error| format!("cannot parse apps/desktop/product.json: {error}"))?;
    let identifier = root["identifier"].as_str().unwrap_or_default();
    let name = root["productName"].as_str().unwrap_or_default();
    let binary = root["rune"]["binary"].as_str().unwrap_or_default();
    if identifier != lisca_updater::PRODUCT_IDENTIFIER {
        return Err(format!(
            "product identifier {identifier:?} does not match {}",
            lisca_updater::PRODUCT_IDENTIFIER
        ));
    }
    if name != lisca_updater::PRODUCT_NAME {
        return Err(format!(
            "product name {name:?} does not match {}",
            lisca_updater::PRODUCT_NAME
        ));
    }
    if binary != lisca_updater::EXECUTABLE_NAME {
        return Err(format!(
            "Rune binary {binary:?} does not match {}",
            lisca_updater::EXECUTABLE_NAME
        ));
    }
    let version = root["version"]
        .as_str()
        .ok_or_else(|| "product version is missing".to_string())?
        .to_string();
    let updater = &root["updater"];
    let endpoint = updater["endpoint"]
        .as_str()
        .ok_or_else(|| "updater endpoint is missing".to_string())?;
    let legacy = updater["legacyEndpoint"].as_str().unwrap_or_default();
    let public_key = updater["publicKey"]
        .as_str()
        .ok_or_else(|| "updater public key is missing".to_string())?
        .to_string();
    if public_key != lisca_updater::PUBLIC_KEY {
        return Err(
            "apps/desktop/product.json updater publicKey does not match the native trust anchor"
                .to_string(),
        );
    }
    let mut endpoints = vec![endpoint.to_string()];
    if !legacy.is_empty() {
        endpoints.push(legacy.to_string());
    }
    Ok(ProductIdentity {
        version,
        endpoints,
        public_key,
    })
}

fn install_status(target: Target, current_version: &str) -> (bool, Option<String>) {
    match target {
        Target::DarwinAarch64 | Target::DarwinX86_64 => match current_macos_app_bundle() {
            Ok(app) => match semver::Version::parse(current_version) {
                Ok(version) => match validate_app_bundle(&app, &version) {
                    Ok(_) => (true, None),
                    Err(error) => (
                        false,
                        Some(format!(
                            "Development run: the running LiSCA.app identity/version is invalid: {error}. Self-install is disabled."
                        )),
                    ),
                },
                Err(error) => (
                    false,
                    Some(format!(
                        "The product version {current_version:?} is invalid: {error}. Self-install is disabled."
                    )),
                ),
            },
            Err(_) => (
                false,
                Some(
                    "Development run: no packaged LiSCA.app is present. Updates can be checked and downloaded, but self-install is disabled. Run from the release app to install."
                        .to_string(),
                ),
            ),
        },
        Target::LinuxX86_64 | Target::LinuxAarch64 => match current_linux_appimage() {
            Ok(_) => (true, None),
            Err(_) => (
                false,
                Some(
                    "Development run: not running from an AppImage. Updates can be checked and downloaded, but self-install is disabled. Run the release AppImage to install."
                        .to_string(),
                ),
            ),
        },
        Target::WindowsX86_64 => (true, None),
    }
}

/// Start the installed program/installer and let the caller quit the old app.
pub fn launch_installed(installed: &Installed) -> Result<(), String> {
    match installed {
        Installed::RestartApp(path) | Installed::RestartAppImage(path) => {
            std::process::Command::new(path)
                .spawn()
                .map(|_| ())
                .map_err(|error| format!("cannot relaunch {}: {error}", path.display()))
        }
        Installed::RunInstaller { program, args } => std::process::Command::new(program)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("cannot launch installer {}: {error}", program.display())),
    }
}

pub fn card(s: &UpdateState, p: Paint) -> El {
    let mut card = ui::card(p, "update-card")
        .child(ui::heading(p, "Updates"))
        .child(ui::dim(
            p,
            "The native updater reads the canonical signed static feed from apps/desktop/product.json. The first check runs once at launch; this page never starts a network loop.",
        ))
        .child(ui::field_row(p, "Current version", s.current_version.clone()))
        .child(ui::field_row(p, "Channel", s.channel))
        .child(ui::field_row(p, "Status", s.status_label()));
    if let Some(phase) = s.phase {
        card = card.child(ui::status(p, "update-phase", phase.label()));
    }
    if !s.install_supported {
        if let Some(hint) = &s.install_hint {
            card = card.child(ui::status(p, "update-development", hint.clone()));
        }
    }
    let mut controls = row().w_full().gap(space::S2);
    controls = controls.child(ui::press_if(
        s.can_check(),
        ui::button(p, "update-check", "Check for updates", true, false),
        |s, _| s.check_for_updates(),
    ));
    if s.candidate.is_some() {
        controls = controls.child(ui::press_if(
            s.can_install(),
            ui::button(p, "update-install", "Download and install", true, true),
            |s, _| s.install_update(),
        ));
    }
    card = card.child(controls);
    if let Some(CheckOutcome::Available(candidate)) = &s.outcome {
        card = card.child(ui::field_row(
            p,
            "Available",
            format!(
                "{} · {}{}",
                candidate.version,
                candidate
                    .pub_date
                    .clone()
                    .unwrap_or_else(|| "no publication date".to_string()),
                if candidate.notes.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", candidate.notes)
                }
            ),
        ));
    }
    if s.installing || s.checking {
        card = card.child(ui::dim(
            p,
            "The native updater has no mid-flight cancellation hook; a running check or download must finish before another begins.",
        ));
    }
    if let Some(installed) = &s.installed {
        card = card.child(ui::status(
            p,
            "update-installed",
            match installed {
                Installed::RestartApp(path) | Installed::RestartAppImage(path) => {
                    format!("Installed; relaunch requested: {}", path.display())
                }
                Installed::RunInstaller { program, .. } => {
                    format!("Installer launched: {}", program.display())
                }
            },
        ));
    }
    if let Some(error) = &s.error {
        card = card.child(ui::error(p, "update-error", error.clone()));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{
        collections::HashMap,
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        },
        time::Duration,
    };

    use lisca_updater::{
        prepare_macos_install, validate_app_bundle, Target, Transport, UpdateCandidate,
        UpdaterConfig,
    };
    use semver::Version;

    const FIXTURE_ARCHIVE: &[u8] =
        include_bytes!("../../../../crates/lisca-updater/tests/fixtures/LiSCA.app.tar.gz");
    const FIXTURE_SIGNATURE: &str =
        include_str!("../../../../crates/lisca-updater/tests/fixtures/LiSCA.app.tar.gz.sig");
    const FIXTURE_PUBLIC_KEY: &str =
        include_str!("../../../../crates/lisca-updater/tests/fixtures/public_key.b64");

    const FEED: &str = "https://fixtures.invalid/latest.json";
    const LEGACY_FEED: &str = "https://fixtures.invalid/legacy/latest.json";
    const ARTIFACT: &str = "https://fixtures.invalid/LiSCA.app.tar.gz";

    struct FakeTransport {
        responses: HashMap<String, Vec<u8>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<(&str, Vec<u8>)>) -> Self {
            Self {
                responses: responses
                    .into_iter()
                    .map(|(url, bytes)| (url.to_string(), bytes))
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

    fn manifest(version: &str, artifact: &str, signature: &str) -> Vec<u8> {
        format!(
            r#"{{
              "version": "{version}",
              "notes": "Fixture {version}",
              "pub_date": "2026-12-04T00:00:00Z",
              "platforms": {{
                "darwin-aarch64": {{ "signature": {}, "url": "{}" }},
                "windows-x86_64": {{ "signature": "d2lu", "url": "https://fixtures.invalid/LiSCA_x64.exe" }},
                "linux-x86_64": {{ "signature": "bGludXg=", "url": "https://fixtures.invalid/LiSCA.AppImage" }}
              }}
            }}"#,
            serde_json::to_string(signature).unwrap(),
            artifact
        )
        .into_bytes()
    }

    fn config(version: &str) -> UpdaterConfig {
        UpdaterConfig::new(
            vec![FEED.to_string(), LEGACY_FEED.to_string()],
            FIXTURE_PUBLIC_KEY.trim(),
            version,
            Target::DarwinAarch64,
        )
        .expect("fixture config")
    }

    fn fixture_transport(version: &str) -> FakeTransport {
        let feed = manifest(version, ARTIFACT, FIXTURE_SIGNATURE.trim());
        FakeTransport::new(vec![
            (FEED, feed.clone()),
            (LEGACY_FEED, feed),
            (ARTIFACT, FIXTURE_ARCHIVE.to_vec()),
        ])
    }

    struct FixtureEngine {
        updater: Updater<FakeTransport>,
        root: std::path::PathBuf,
        install_called: Arc<AtomicBool>,
        installs: Arc<AtomicUsize>,
        checks: Arc<AtomicUsize>,
    }

    impl UpdateEngine for FixtureEngine {
        fn check(&self) -> Result<CheckOutcome, UpdateError> {
            self.checks.fetch_add(1, Ordering::SeqCst);
            self.updater.check()
        }

        fn download(&self, candidate: &UpdateCandidate) -> Result<StagedDownload, UpdateError> {
            self.updater.download(candidate)
        }

        fn install(&self, download: &StagedDownload) -> Result<Installed, UpdateError> {
            self.install_called.store(true, Ordering::SeqCst);
            self.installs.fetch_add(1, Ordering::SeqCst);
            let current = self.root.join("LiSCA.app");
            let plan = prepare_macos_install(
                download.artifact(),
                &current,
                &download.candidate().version,
            )?;
            plan.apply()
        }

        fn install_supported(&self) -> bool {
            true
        }

        fn install_hint(&self) -> Option<String> {
            None
        }
    }

    fn fixture_engine(
        version: &str,
        transport: FakeTransport,
    ) -> (UpdateState, Arc<AtomicBool>, Arc<AtomicUsize>) {
        let root = tempfile::tempdir().expect("temp").keep();
        let install_called = Arc::new(AtomicBool::new(false));
        let installs = Arc::new(AtomicUsize::new(0));
        let checks = Arc::new(AtomicUsize::new(0));
        let engine = FixtureEngine {
            updater: Updater::new(config("0.6.1"), transport),
            root,
            install_called: install_called.clone(),
            installs: installs.clone(),
            checks,
        };
        let state = UpdateState::with_engine(Box::new(engine), "0.6.1", false);
        let _ = version;
        (state, install_called, installs)
    }

    fn pump_until(state: &mut UpdateState, mut done: impl FnMut(&UpdateState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            state.poll();
            if done(state) {
                return;
            }
            assert!(Instant::now() < deadline, "update worker timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn equal_and_older_versions_are_up_to_date_and_install_nothing() {
        for version in ["0.6.1", "0.6.0"] {
            let (mut state, install_called, _) =
                fixture_engine(version, fixture_transport(version));
            state.check();
            pump_until(&mut state, |state| !state.checking);
            assert!(
                matches!(state.outcome, Some(CheckOutcome::UpToDate { .. })),
                "{:?}",
                state.outcome
            );
            assert!(state.candidate.is_none());
            assert!(!install_called.load(Ordering::SeqCst));
        }
    }

    #[test]
    fn a_malformed_feed_is_visible_as_an_error() {
        let transport = FakeTransport::new(vec![
            (FEED, b"not json".to_vec()),
            (LEGACY_FEED, b"still not json".to_vec()),
        ]);
        let (mut state, install_called, _) = fixture_engine("0.6.1", transport);
        state.check();
        pump_until(&mut state, |state| !state.checking);
        assert!(
            state
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("no update feed answered"),
            "{:?}",
            state.error
        );
        assert!(!install_called.load(Ordering::SeqCst));
    }

    #[test]
    fn a_bad_signature_is_visible_and_never_reaches_the_installer() {
        let mut tampered = FIXTURE_ARCHIVE.to_vec();
        tampered[0] ^= 0xff;
        let feed = manifest("0.6.2", ARTIFACT, FIXTURE_SIGNATURE.trim());
        let transport = FakeTransport::new(vec![
            (FEED, feed.clone()),
            (LEGACY_FEED, feed),
            (ARTIFACT, tampered),
        ]);
        let (mut state, install_called, installs) = fixture_engine("0.6.1", transport);
        state.check();
        pump_until(&mut state, |state| state.candidate.is_some());
        assert!(matches!(state.outcome, Some(CheckOutcome::Available(_))));
        state.install();
        pump_until(&mut state, |state| {
            state.error.is_some() && !state.installing
        });
        assert!(
            state
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("signature verification failed"),
            "{:?}",
            state.error
        );
        assert!(!install_called.load(Ordering::SeqCst));
        assert_eq!(installs.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn explicit_install_runs_the_real_temp_install_plan() {
        let (mut state, install_called, installs) =
            fixture_engine("0.6.1", fixture_transport("0.6.2"));
        state.check();
        pump_until(&mut state, |state| state.candidate.is_some());
        assert!(state.can_install());
        state.install();
        pump_until(&mut state, |state| {
            state.installed.is_some() || state.error.is_some()
        });
        assert!(state.error.is_none(), "{:?}", state.error);
        assert!(install_called.load(Ordering::SeqCst));
        assert_eq!(installs.load(Ordering::SeqCst), 1);
        let installed = state.installed.as_ref().expect("installed");
        match installed {
            Installed::RestartApp(path) => {
                assert!(path.is_file(), "{}", path.display());
            }
            other => panic!("expected a mac restart path, got {other:?}"),
        }
    }

    #[test]
    fn auto_check_runs_once_and_a_manual_check_stays_one_worker() {
        let root = tempfile::tempdir().expect("temp").keep();
        let feed = manifest("0.6.2", ARTIFACT, FIXTURE_SIGNATURE.trim());
        let transport = FakeTransport::new(vec![
            (FEED, feed.clone()),
            (LEGACY_FEED, feed),
            (ARTIFACT, FIXTURE_ARCHIVE.to_vec()),
        ]);
        let checks = Arc::new(AtomicUsize::new(0));
        let engine = FixtureEngine {
            updater: Updater::new(config("0.6.1"), transport),
            root,
            install_called: Arc::new(AtomicBool::new(false)),
            installs: Arc::new(AtomicUsize::new(0)),
            checks: checks.clone(),
        };
        let mut state = UpdateState::with_engine(Box::new(engine), "0.6.1", false);
        state.auto_check();
        state.auto_check();
        pump_until(&mut state, |state| !state.checking);
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        state.check();
        pump_until(&mut state, |state| !state.checking);
        assert_eq!(checks.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_cargo_run_without_a_bundle_is_development_only() {
        let (supported, hint) = install_status(Target::DarwinAarch64, "0.6.1");
        // The test binary is never inside a packaged LiSCA.app.
        assert!(!supported);
        assert!(
            hint.unwrap_or_default().contains("Development run"),
            "development hint"
        );
    }

    #[test]
    fn a_wrong_bundle_identity_fails_before_install() {
        let dir = tempfile::tempdir().expect("temp");
        let app = dir.path().join("LiSCA.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).expect("contents");
        std::fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.example.wrong</string>
<key>CFBundleName</key><string>LiSCA</string>
<key>CFBundleExecutable</key><string>lisca-rune</string>
<key>CFBundleShortVersionString</key><string>0.6.2</string>
</dict></plist>"#,
        )
        .expect("plist");
        std::fs::write(app.join("Contents/MacOS/lisca-rune"), "test").expect("binary");
        let error = validate_app_bundle(&app, &Version::new(0, 6, 2)).expect_err("identity");
        assert!(error.to_string().contains("CFBundleIdentifier"), "{error}");
    }

    #[test]
    fn disabled_state_renders_a_truthful_message_without_a_worker() {
        let state = UpdateState::disabled();
        assert!(!state.can_check());
        assert!(state
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("not enabled"));
    }

    #[test]
    fn native_product_identity_matches_the_canonical_file() {
        let product = product_identity().expect("product identity");
        assert_eq!(product.version, "0.6.1");
        assert_eq!(product.endpoints.len(), 2);
        assert_eq!(product.public_key, lisca_updater::PUBLIC_KEY);
    }
}
