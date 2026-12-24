//! Headless interaction tests for the real desktop state and on-disk files.
//! Integration tests that drive Rune's retained `Runtime` live here so they can
//! reach the same private fields and commands the window uses.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{GrayImage, Luma};
use lisca_native::runtime::{CropStatusV1, TaskStatusV1};
use lisca_native::{NativeInterface, NativeRuntime, SaveAssayInputV2};
use rune::{AppSpec, Env, Runtime, TextEdit, Tx};

use crate::{Desktop, Route};

fn runtime(desktop: Desktop) -> Runtime<Desktop> {
    let spec = AppSpec::<Desktop> {
        setup: None,
        poll: Some(crate::poll),
        on_key: Some(Desktop::handle_key),
        ..AppSpec::new(crate::TITLE, crate::WINDOW_SIZE, Desktop::new, crate::view)
    };
    let mut runtime = Runtime::new(
        desktop,
        spec.view,
        crate::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    runtime.poll = spec.poll;
    runtime.on_key = spec.on_key;
    runtime.set_modifier_keys(true);
    runtime
}

fn write_lattice(root: &Path) {
    let dir = root.join("source").join("Pos0");
    std::fs::create_dir_all(&dir).expect("source");
    let width = 512u32;
    let height = 512u32;
    let pitch = 64i32;
    let half = 25i32;
    let mut image = GrayImage::from_pixel(width, height, Luma([200]));
    for j in -6..=6 {
        for i in -6..=6 {
            let center_x = width as i32 / 2 + i * pitch;
            let center_y = height as i32 / 2 + j * pitch;
            if center_x - half < 0
                || center_y - half < 0
                || center_x + half >= width as i32
                || center_y + half >= height as i32
            {
                continue;
            }
            for dy in -half..=half {
                for dx in -half..=half {
                    image.put_pixel((center_x + dx) as u32, (center_y + dy) as u32, Luma([40]));
                }
            }
        }
    }
    image
        .save(dir.join("img_channel0_position0_time0_z0.png"))
        .expect("lattice frame");
}

fn source(root: &Path) -> lisca_native::SourceDescriptorV1 {
    lisca_native::SourceDescriptorV1::Folder {
        path: root.join("source").to_string_lossy().into_owned(),
        subfolder_template: "Pos{p}".to_string(),
        filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
    }
}

fn assay_json(root: &Path, workspace: &Path) -> String {
    serde_json::json!({
        "name": "Rune desktop flow",
        "type": "transfection",
        "positionIndexVersion": 1,
        "interval": { "value": 2, "unit": "minute" },
        "data": {
            "type": "folder",
            "path": source(root).path(),
            "template": {
                "subfolder": "Pos{p}",
                "filename": "img_channel{c}_position{p}_time{t}_z{z}.png"
            }
        },
        "samples": [{ "name": "Sample A", "positions": "0" }],
        "analysis": {
            "channels": { "segmentation": 0, "signal": [0] },
            "skipSegment": true
        },
        "workspace": { "path": workspace.to_string_lossy() },
        "notes": "preserve-me"
    })
    .to_string()
}

fn pump_until<F: FnMut(&Desktop) -> bool>(
    rt: &mut Runtime<Desktop>,
    mut condition: F,
    label: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until<F: FnMut() -> bool>(mut condition: F, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn pump_desktop_until<F: FnMut(&Desktop) -> bool>(
    desktop: &mut Desktop,
    mut condition: F,
    label: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut tx = Tx::default();
        desktop.poll(0.0, &mut tx);
        if condition(desktop) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn core() -> Arc<NativeRuntime> {
    Arc::new(NativeRuntime::try_new().expect("runtime host"))
}

fn tap(rt: &mut Runtime<Desktop>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn bounds(rt: &Runtime<Desktop>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing element {key}"))
        .0
}

#[test]
fn shell_matches_studio_geometry_and_opens_rails_at_narrow_widths() {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.05);
    rt.frame(0.5);
    // Measured in the installed Studio 0.6.1 at the same logical viewport.
    for (key, expected) in [
        ("workflow-rail", [0.0, 16.0, 256.0, 868.0]),
        ("header", [256.0, 16.0, 928.0, 56.0]),
        ("content", [256.0, 84.0, 928.0, 800.0]),
        ("instrument-rail", [1184.0, 16.0, 256.0, 868.0]),
    ] {
        let actual = bounds(&rt, key);
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() <= 1.0),
            "{key}: {actual:?}"
        );
    }

    rt.set_viewport((960.0, 760.0), 1.5);
    rt.frame(0.2);
    rt.frame(1.0);
    assert_eq!(bounds(&rt, "content"), [0.0, 84.0, 960.0, 660.0]);
    assert!(rt.find("workflow-rail").is_none());
    assert!(rt.find("instrument-rail").is_none());
    tap(&mut rt, "open-workflow-rail");
    assert_eq!(bounds(&rt, "workflow-rail")[2], 256.0);
    tap(&mut rt, Route::Metadata.key());
    assert_eq!(rt.state.route(), Route::Metadata);
    assert!(rt.find("rail-overlay").is_none());
}

#[test]
fn loaded_assay_keeps_the_chooser_and_metadata_keeps_the_full_output_path() {
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("an output folder with a readable name");
    std::fs::create_dir(&path).expect("workspace");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: path.display().to_string(),
        json: assay_json(temp.path(), &path),
    })
    .expect("assay");
    let mut rt = runtime(Desktop::with_core(host));
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.5);
    let chooser = "workspace-assay-transfection";
    let empty = bounds(&rt, chooser);

    rt.update(|s, _| s.open_workspace(path.clone()));
    pump_until(&mut rt, |s| s.workspace.summary.is_some(), "workspace open");
    rt.frame(0.5);
    assert_eq!(bounds(&rt, chooser), empty);
    assert!(rt.find("workspace-open").is_some());
    assert!(rt.find("workspace-new").is_some());
    for key in [
        "workspace-facts",
        "workspace-source-path",
        "workspace-refresh",
    ] {
        assert!(rt.find(key).is_none(), "{key} belongs outside Assay");
    }

    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.select_route(Route::Metadata));
    pump_until(&mut rt, |s| s.metadata.document.is_some(), "metadata");
    rt.frame(0.5);
    let source = bounds(&rt, "metadata-source-group");
    let output = bounds(&rt, "metadata-output-group");
    let interval = bounds(&rt, "metadata-interval-group");
    assert_eq!(
        (source[0], source[2], source[3]),
        (output[0], output[2], output[3])
    );
    assert_eq!(
        (source[0], source[2], source[3]),
        (interval[0], interval[2], interval[3])
    );
    tap(&mut rt, "metadata-output-copy");
    let copied = clipboard.content().expect("copied output path");
    assert_eq!(
        Path::new(copied.text()).canonicalize().unwrap(),
        path.canonicalize().unwrap()
    );
    assert!(!rt.state.metadata.dirty);
}

#[test]
fn new_uses_metadata_for_output_and_never_overwrites_an_existing_assay() {
    let source = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let existing = tempfile::tempdir().unwrap();
    std::fs::write(existing.path().join("assay.json"), "keep me").unwrap();
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((2100.0, 1850.0), 1.0);
    rt.frame(0.1);
    tap(&mut rt, "workspace-assay-lnp-binding");
    tap(&mut rt, "workspace-new");
    assert_eq!(rt.state.route(), Route::Metadata);
    assert!(rt.file_dialog().is_none());
    assert!(rt.find("metadata-name").is_some());
    assert!(rt.find("metadata-continue").is_none());
    assert!(rt.state.metadata.draft.text.contains("lnp-binding"));
    assert!(!rt.state.metadata.dirty);

    tap(&mut rt, "metadata-name");
    rt.paste("Test draft");
    rt.frame(0.05);
    tap(&mut rt, "metadata-output-browse");
    rt.resolve_file_dialog(Some(existing.path().into()))
        .unwrap();
    rt.frame(0.05);
    assert!(rt.state.metadata.draft.text.contains("Test draft"));
    tap(&mut rt, "metadata-save");
    pump_until(&mut rt, |s| s.metadata.error.is_some(), "output conflict");
    assert_eq!(
        std::fs::read_to_string(existing.path().join("assay.json")).unwrap(),
        "keep me"
    );
    assert!(rt.state.workspace.path.is_none());
    tap(&mut rt, "metadata-output-browse");
    rt.resolve_file_dialog(Some(output.path().into())).unwrap();
    rt.frame(0.05);
    tap(&mut rt, "metadata-add-sample");
    for (field, text) in [
        ("metadata-source", source.path().to_str().unwrap()),
        ("metadata-interval", "2"),
        ("metadata-sample-0-name", "A"),
        ("metadata-sample-0-positions", "0"),
    ] {
        tap(&mut rt, field);
        rt.paste(text);
        rt.frame(0.05);
    }
    assert_eq!(
        rt.state.metadata.output_folder.as_deref(),
        Some(output.path())
    );
    assert!(rt.state.metadata.can_save(false));
    let before = rt.state.metadata.save_token;
    command_key(&mut rt, rune::Key::Command('s'));
    assert_ne!(before, rt.state.metadata.save_token);
    pump_until(&mut rt, |s| !s.metadata.saving, "first save");
    assert_eq!(rt.state.metadata.error, None);
    pump_until(&mut rt, |s| !s.workspace.loading, "first workspace");
    assert_eq!(rt.state.workspace.error, None);
    assert!(rt
        .state
        .workspace
        .summary
        .as_ref()
        .is_some_and(|summary| summary.assay.is_some()));
    assert!(output.path().join("assay.json").exists());
    assert!(rt.find("metadata-output-copy").is_some());
    assert!(!rt.state.metadata.dirty);
}

#[test]
fn assay_tile_selection_follows_keyboard_activation() {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    let transfection = "workspace-assay-transfection";
    let binding = "workspace-assay-lnp-binding";
    assert_eq!(rt.state.workspace.assay_choice.id(), "transfection");

    rt.update(|_, tx| tx.focus(transfection, true));
    rt.frame(0.1);
    rt.key(rune::Key::Tab.into());
    rt.frame(0.1);
    assert_eq!(rt.presented_focus_key(), Some(binding));
    assert_eq!(rt.state.workspace.assay_choice.id(), "transfection");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.1);
    assert_eq!(rt.state.workspace.assay_choice.id(), "lnp-binding");
}

#[test]
fn expert_toggle_draws_and_operates_a_fourteen_point_checkbox() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Align);
    let mut rt = runtime(desktop);
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.3);
    let mark = bounds(&rt, "header-expert-indicator");
    assert_eq!(&mark[2..], &[14.0, 14.0]);
    assert!(rt.find("header-expert-indicator-check").is_none());
    tap(&mut rt, "header-expert");
    assert!(rt.find("header-expert-indicator-check").is_some());
    assert_eq!(&bounds(&rt, "header-expert-indicator")[2..], &[14.0, 14.0]);
    rt.key(rune::KeyEvent {
        key: rune::Key::Text(" ".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.3);
    assert!(rt.find("header-expert-indicator-check").is_none());
}

#[test]
fn workflow_shortcuts_navigate_and_toggle_expert_in_the_window() {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.frame(0.0);
    let modifier = if cfg!(target_os = "macos") {
        rune::Modifier::SuperLeft
    } else {
        rune::Modifier::ControlLeft
    };
    let indicator = "nav-align-shortcut";
    assert!(rt.find(indicator).is_none());
    rt.key(rune::KeyEvent {
        key: rune::Key::Modifier {
            modifier,
            pressed: true,
        },
        mods: command_mods(),
    });
    rt.frame(0.05);
    assert!(rt.find(indicator).is_some());
    rt.key(
        rune::Key::Modifier {
            modifier,
            pressed: false,
        }
        .into(),
    );
    rt.frame(0.05);
    assert!(rt.find(indicator).is_none());

    command_key(&mut rt, rune::Key::Command('3'));
    assert_eq!(rt.state.route(), Route::Align);
    command_key(&mut rt, rune::Key::Command('e'));
    assert!(rt.find("header-expert-indicator-check").is_some());
    command_key(&mut rt, rune::Key::Down);
    assert_eq!(rt.state.route(), Route::Annotate);
    command_key(&mut rt, rune::Key::Command('t'));
    assert!(rt.find("shell-dialog-scrim").is_some());
    command_key(&mut rt, rune::Key::Command('3'));
    assert_eq!(rt.state.route(), Route::Annotate);
    command_key(&mut rt, rune::Key::Command('t'));
    assert!(rt.find("shell-dialog-scrim").is_none());
    command_key(&mut rt, rune::Key::Up);
    assert_eq!(rt.state.route(), Route::Align);
}

fn command_mods() -> rune::Mods {
    rune::Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..rune::Mods::default()
    }
}

fn command_key(rt: &mut Runtime<Desktop>, key: rune::Key) {
    rt.key(rune::KeyEvent {
        key,
        mods: command_mods(),
    });
    rt.frame(0.1);
}

#[test]
fn align_shortcuts_keep_sparse_frames_and_position_commands_separate() {
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Align);
    desktop.align.axes = Some(lisca_native::SourceSummaryV1 {
        version: lisca_native::INTERFACE_VERSION,
        source: source(Path::new(".")),
        positions: vec![7, 67],
        position_labels: vec!["Control".into(), "Treated".into()],
        times: vec![0, 6, 12],
        time_labels: Vec::new(),
        channels: vec![0, 4],
        z_slices: vec![0, 8],
        z_slice_labels: Vec::new(),
        channel_labels: Vec::new(),
    });
    desktop.align.pos = 7;
    desktop.align.time = 6;
    let mut rt = runtime(desktop);
    rt.frame(0.0);
    rt.key(rune::Key::Text("[".into()).into());
    rt.frame(0.05);
    assert_eq!(rt.state.align.time, 0);
    rt.key(rune::Key::Left.into());
    rt.frame(0.05);
    assert_eq!(rt.state.align.time, 0, "first frame must not wrap");

    rt.update(|_, tx| tx.focus("align-time-track", true));
    rt.frame(0.05);
    command_key(&mut rt, rune::Key::Right);
    assert_eq!(rt.state.align.pos, 67);
    assert_eq!(
        rt.state.align.time, 0,
        "a focused slider must not take Ctrl+Right"
    );
    command_key(&mut rt, rune::Key::Right);
    assert_eq!(rt.state.align.pos, 67, "last position must not wrap");

    rt.set_viewport((1440.0, 1100.0), 1.0);
    rt.frame(0.1);
    tap(&mut rt, "align-channel");
    tap(&mut rt, "align-channel-option-4");
    assert_eq!(rt.state.align.channel, 4);
    assert!(rt.find("align-position-picker").is_none());
    tap(&mut rt, "header-expert");
    tap(&mut rt, "align-z-next");
    assert_eq!(rt.state.align.z, 8);
    tap(&mut rt, "align-position-picker");
    assert!(rt
        .elements()
        .iter()
        .any(|el| el.text.as_deref() == Some("Control")));
    rt.update(|s, _| s.align.mark_grid_dirty());
    tap(&mut rt, "align-position-picker-option-7");
    assert!(rt.find("leave-dialog").is_some());
    assert_eq!(rt.state.align.pos, 67);
    tap(&mut rt, "leave-discard");
    assert_eq!(rt.state.align.pos, 7);
}

#[test]
fn annotate_shortcuts_leave_text_editing_and_unsaved_labels_alone() {
    use lisca_native::{
        AnnotationLabelV2, ContrastRangeV1, FrameV1, RoiBoxV2, RoiPositionV2, RoiWorkspaceScanV2,
    };

    let temp = tempfile::tempdir().expect("workspace");
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Annotate);
    desktop.workspace.path = Some(temp.path().to_path_buf());
    let roi = |id| RoiBoxV2 {
        roi: id,
        file_name: format!("Roi{id}.tif"),
        x: 0,
        y: 0,
        w: 8,
        h: 8,
    };
    desktop.annotate.scan = Some(RoiWorkspaceScanV2 {
        version: lisca_native::INTERFACE_VERSION,
        positions: vec![RoiPositionV2 {
            pos: 0,
            channels: vec![0],
            times: vec![0, 6],
            z_slices: vec![0],
            rois: vec![roi(0), roi(3)],
        }],
    });
    desktop.annotate.frame = Some(FrameV1::new(
        8,
        8,
        vec![100; 64],
        ContrastRangeV1 { min: 0, max: 200 },
    ));
    desktop.annotate.labels.push(AnnotationLabelV2 {
        id: "cell".into(),
        name: "Cell".into(),
        color: "#123456".into(),
    });
    let mut rt = runtime(desktop);
    rt.set_viewport((1440.0, 1120.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.3);
    tap(&mut rt, "annotate-edit-labels");
    tap(&mut rt, "annotate-label-name");
    command_key(&mut rt, rune::Key::Command('a'));
    assert_eq!(
        rt.state.route(),
        Route::Annotate,
        "Ctrl+A belongs to the field"
    );

    fn shift_one(rt: &mut Runtime<Desktop>) {
        rt.key_with(
            rune::KeyEvent {
                key: rune::Key::Text("!".into()),
                mods: rune::Mods {
                    shift: true,
                    ..rune::Mods::default()
                },
            },
            rune::PhysicalKeyCode::Digit1,
            Some('1'),
        );
        rt.frame(0.05);
    }
    shift_one(&mut rt);
    assert_eq!(rt.state.annotate.new_label_name.text, "!");
    assert!(rt.state.annotate.selected_label.is_none());
    rt.update(|_, tx| tx.focus("header-expert", true));
    rt.frame(0.05);
    shift_one(&mut rt);
    assert_eq!(rt.state.annotate.selected_label.as_deref(), Some("cell"));
    assert!(rt.state.annotate.dirty);
    command_key(&mut rt, rune::Key::Right);
    assert_eq!(
        rt.state.annotate.roi, 0,
        "an unsaved label prevents leaving the ROI"
    );
    assert!(rt.find("leave-dialog").is_some());
    tap(&mut rt, "leave-cancel");
    assert!(rt.state.annotate.dirty);
    rt.key(rune::Key::Text("]".into()).into());
    rt.frame(0.1);
    assert_eq!(
        rt.state.annotate.time, 0,
        "an unsaved label prevents changing frame"
    );
    assert!(rt.find("leave-dialog").is_some());
    tap(&mut rt, "leave-discard");
    assert_eq!(rt.state.annotate.time, 6);
    assert!(!rt.state.annotate.dirty);
}

#[test]
fn unsaved_metadata_guards_stage_and_workspace_navigation() {
    let temp = tempfile::tempdir().expect("workspace");
    let workspace = temp.path();
    write_lattice(workspace);
    let core = core();
    core.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().to_string(),
        json: assay_json(workspace, workspace),
    })
    .expect("fixture metadata");
    let mut desktop = Desktop::with_core(core);
    desktop.open_workspace(workspace.into());
    desktop.select_route(Route::Metadata);
    let mut rt = runtime(desktop);
    pump_until(&mut rt, |s| s.metadata.document.is_some(), "metadata");
    let original = std::fs::read_to_string(workspace.join("assay.json")).expect("saved JSON");
    rt.update(|s, _| {
        let draft = s
            .metadata
            .draft
            .text
            .replace("Rune desktop flow", "Unsaved");
        s.metadata.draft.replace_text(draft);
        s.metadata.mark_dirty();
    });
    rt.frame(0.05);
    command_key(&mut rt, rune::Key::Command('1'));
    assert!(rt.find("leave-dialog").is_some());
    tap(&mut rt, "leave-cancel");
    assert_eq!(rt.state.route(), Route::Metadata);
    assert!(rt.state.metadata.draft.text.contains("Unsaved"));

    rt.update(|s, tx| s.open_workspace_dialog(tx));
    rt.frame(0.05);
    assert!(
        rt.file_dialog().is_none(),
        "must decide before opening the picker"
    );
    tap(&mut rt, "leave-discard");
    assert!(rt.file_dialog().is_some(), "discard may open the picker");
    assert!(!rt.state.metadata.dirty);
    assert_eq!(
        std::fs::read_to_string(workspace.join("assay.json")).unwrap(),
        original
    );
}

#[test]
fn save_shortcut_writes_metadata_with_the_editor_focused() {
    let temp = tempfile::tempdir().expect("workspace");
    let workspace = temp.path();
    write_lattice(workspace);
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().to_string(),
        json: assay_json(workspace, workspace),
    })
    .expect("fixture metadata");
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.into());
    desktop.select_route(Route::Metadata);
    let mut rt = runtime(desktop);
    pump_until(&mut rt, |s| s.metadata.document.is_some(), "metadata");
    tap(&mut rt, "metadata-toggle-json");
    rt.update(|s, tx| {
        let json = s
            .metadata
            .draft
            .text
            .replace("Rune desktop flow", "Keyboard save");
        s.metadata.draft.replace_text(json);
        s.metadata.mark_dirty();
        tx.focus("metadata-json", true);
    });
    rt.frame(0.05);
    command_key(&mut rt, rune::Key::Command('s'));
    pump_until(&mut rt, |s| s.metadata.saved.is_some(), "keyboard save");
    let saved = std::fs::read_to_string(workspace.join("assay.json")).expect("saved JSON");
    assert!(saved.contains("Keyboard save"));
    assert!(!rt.state.metadata.dirty);
}

#[test]
fn navigation_switches_stages_and_preserves_state() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Metadata);
    assert_eq!(desktop.route(), Route::Metadata);
    desktop.select_route(Route::Tasks);
    assert_eq!(desktop.route(), Route::Tasks);
    desktop.select_route(Route::Assay);
    assert_eq!(desktop.route(), Route::Assay);
}

#[test]
fn metadata_editor_saves_complete_json_and_preserves_unknown_fields() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let json = assay_json(temp.path(), &workspace);
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json,
    })
    .expect("save initial assay");

    let mut desktop = Desktop::with_core(host.clone());
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Metadata);
    pump_desktop_until(&mut desktop, |d| d.workspace.summary.is_some(), "summary");
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "assay document",
    );
    let edited = desktop
        .metadata
        .draft
        .text
        .replace("Rune desktop flow", "Edited in Rune");
    desktop.metadata.draft.replace_text(edited);
    desktop.metadata.mark_dirty();
    assert!(desktop.metadata.can_save(true));
    desktop.save_metadata();
    pump_desktop_until(&mut desktop, |d| d.metadata.saved.is_some(), "assay save");

    let saved = std::fs::read_to_string(workspace.join("assay.json")).expect("assay");
    assert!(saved.contains("Edited in Rune"));
    assert!(saved.contains("preserve-me"));
    assert!(saved.contains("skipSegment"));
}

#[test]
fn metadata_picker_saves_sparse_folder_positions_as_scan_indices() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path();
    write_lattice(workspace);
    let root = workspace.join("source");
    for (folder, id) in [("Pos002", 2), ("Pos017", 17)] {
        std::fs::create_dir(root.join(folder)).expect("position folder");
        std::fs::copy(
            root.join("Pos0/img_channel0_position0_time0_z0.png"),
            root.join(folder)
                .join(format!("img_channel0_position{id}_time0_z0.png")),
        )
        .expect("position frame");
    }
    std::fs::remove_dir_all(root.join("Pos0")).expect("remove original fixture position");
    let host = core();
    let mut assay: serde_json::Value =
        serde_json::from_str(&assay_json(workspace, workspace)).unwrap();
    assay
        .as_object_mut()
        .unwrap()
        .remove("positionIndexVersion");
    assay["samples"][0]["positions"] = "17".into();
    assay["samples"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "name": "Sample B", "positions": "2", "notes": "keep"
        }));
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay.to_string(),
    })
    .expect("legacy assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.into());
    desktop.select_route(Route::Metadata);
    let mut rt = runtime(desktop);
    rt.set_viewport((1440.0, 1700.0), 1.0);
    rt.frame(0.0);
    pump_until(&mut rt, |s| s.metadata.document.is_some(), "metadata");
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.find("metadata-sample-0-pick").is_none() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for detected positions"
        );
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(10));
    }
    tap(&mut rt, "metadata-sample-0-pick");
    assert!(rt
        .find("metadata-sample-0-position-1-indicator-check")
        .is_some());
    tap(&mut rt, "metadata-sample-0-position-0");
    assert!(rt.state.metadata.dirty);
    rt.update(|s, _| s.save_metadata());
    pump_until(
        &mut rt,
        |s| s.metadata.saved.is_some(),
        "position selection save",
    );
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(workspace.join("assay.json")).unwrap()).unwrap();
    assert_eq!(saved["positionIndexVersion"], 1);
    assert_eq!(saved["samples"][0]["positions"], "0,1");
    assert_eq!(saved["samples"][1]["positions"], "0");
    assert_eq!(saved["samples"][1]["notes"], "keep");
}

#[test]
fn metadata_save_keeps_a_later_edit_unsaved_and_writes_the_submitted_snapshot() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );

    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Rune desktop flow", "Submitted snapshot"),
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    // Edit again before any worker reply is drained: the save still writes the
    // submitted snapshot, and the newer text must stay dirty in the UI.
    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Submitted snapshot", "Pending edit"),
    );
    desktop.metadata.mark_dirty();

    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "metadata save reply",
    );

    let disk = std::fs::read_to_string(workspace.join("assay.json")).expect("assay");
    assert!(disk.contains("Submitted snapshot"), "{disk}");
    assert!(!disk.contains("Pending edit"), "{disk}");
    assert!(desktop.metadata.dirty, "the newer edit is still unsaved");
    assert!(desktop.metadata.draft.text.contains("Pending edit"));
    assert!(
        desktop
            .metadata
            .document
            .as_ref()
            .expect("document")
            .json
            .contains("Submitted snapshot"),
        "the document mirrors the snapshot on disk, not the pending draft"
    );
}

#[test]
fn saving_samples_reload_align_and_limits_crop_to_the_new_scope() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path();
    write_lattice(workspace);
    std::fs::create_dir(workspace.join("source/Pos1")).expect("second Position");
    std::fs::copy(
        workspace.join("source/Pos0/img_channel0_position0_time0_z0.png"),
        workspace.join("source/Pos1/img_channel0_position1_time0_z0.png"),
    )
    .expect("second Position frame");
    std::fs::create_dir(workspace.join("bbox")).expect("bbox");
    std::fs::write(
        workspace.join("bbox/Pos0.csv"),
        "roi,x,y,w,h\n0,1,1,10,10\n",
    )
    .expect("old saved bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(workspace, workspace),
    })
    .expect("assay");
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.to_path_buf());
    desktop.select_route(Route::Align);
    pump_desktop_until(
        &mut desktop,
        |d| d.align.frame.is_some(),
        "original Position",
    );
    assert_eq!(desktop.align.axes.as_ref().unwrap().positions, [0]);

    desktop.select_route(Route::Metadata);
    pump_desktop_until(&mut desktop, |d| d.metadata.document.is_some(), "metadata");
    let mut assay: serde_json::Value =
        serde_json::from_str(&desktop.metadata.draft.text).expect("assay JSON");
    assay["samples"][0]["positions"] = "1".into();
    desktop.metadata.draft.replace_text(assay.to_string());
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(&mut desktop, |d| d.metadata.saved.is_some(), "save reply");
    assert!(desktop.align.axes.is_none());

    desktop.select_route(Route::Align);
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "new Position");
    assert_eq!(desktop.align.axes.as_ref().unwrap().positions, [1]);
    desktop.start_crop();
    assert_eq!(
        desktop.align.crop.error.as_deref(),
        Some("No assay positions have saved alignment.")
    );
    assert!(!desktop.align.crop.starting);
    assert!(!workspace.join("roi/Pos0").exists());

    desktop.select_route(Route::Metadata);
    assay["samples"][0]["positions"] = "2".into();
    desktop.metadata.draft.replace_text(assay.to_string());
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(&mut desktop, |d| !d.metadata.saving, "invalid scope save");
    desktop.select_route(Route::Align);
    pump_desktop_until(
        &mut desktop,
        |d| d.align.crop_scope_error.is_some(),
        "invalid sample selection",
    );
    assert!(desktop.align.axes.as_ref().unwrap().positions.is_empty());
    assert!(desktop.align.frame.is_none());
    assert!(!desktop.align.can_begin_crop());
    desktop.start_crop();
    assert!(!desktop.align.crop.starting);
    assert!(!workspace.join("roi/Pos0").exists());

    // Keep resolvable samples visible, without falling back to every source position.
    desktop.select_route(Route::Metadata);
    assay["samples"] = serde_json::json!([
        { "name": "Missing", "positions": "2" },
        { "name": "In scope", "positions": "1" },
    ]);
    desktop.metadata.draft.replace_text(assay.to_string());
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(&mut desktop, |d| !d.metadata.saving, "mixed scope save");
    desktop.select_route(Route::Align);
    pump_desktop_until(
        &mut desktop,
        |d| d.align.crop_scope_error.is_some(),
        "unresolved sample warning",
    );
    assert_eq!(desktop.align.axes.as_ref().unwrap().positions, [1]);
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "valid preview");
    assert_eq!(desktop.align.pos, 1);
    assert!(!desktop.align.can_begin_crop());
    desktop.start_crop();
    assert!(!desktop.align.crop.starting);
}

fn draw_path(rt: &mut Runtime<Desktop>, key: &str, path: &[(f32, f32)]) {
    let [x, y, w, h] = bounds(rt, key);
    rt.pointer_down(x + w * path[0].0, y + h * path[0].1);
    rt.frame(0.02);
    for &(u, v) in &path[1..] {
        rt.pointer_move(x + w * u, y + h * v);
        rt.frame(0.02);
    }
    let &(u, v) = path.last().unwrap();
    rt.pointer_up(x + w * u, y + h * v);
    rt.frame(0.05);
}

#[test]
fn align_pointer_tools_and_selection_edit_the_saved_rect_grid() {
    let temp = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Align);
    desktop.workspace.path = Some(temp.path().into());
    desktop.align.accept_frame(
        0,
        lisca_native::FrameV1::new(100, 100, vec![0; 10000], Default::default()),
    );
    let mut saved = desktop.align.save_input("w").unwrap().align_state;
    saved.grid.spacing_a = 20.0;
    saved.grid.spacing_b = 30.0;
    saved.grid.pattern_width = 10.0;
    saved.grid.pattern_height = 10.0;
    desktop.align.load_snapshot(Some(saved));
    let mut rt = runtime(desktop);
    rt.set_viewport((1850.0, 1550.0), 1.0);
    rt.frame(0.05);
    tap(&mut rt, "align-detect-hex");
    assert_eq!(
        rt.state.align.detect_shape,
        Some(lisca_native::GridShapeV1::Hex)
    );
    assert!(!rt.state.align.dirty);
    tap(&mut rt, "align-edit");
    draw_path(
        &mut rt,
        "align-canvas",
        &[(0.3, 0.5), (0.7, 0.5), (0.3, 0.5)],
    );
    assert_eq!(
        rt.state.align.excluded.iter().copied().collect::<Vec<_>>(),
        vec![(-1, 0), (0, 0), (1, 0)]
    );
    tap(&mut rt, "align-clear-excluded");
    tap(&mut rt, "align-pan");
    draw_path(&mut rt, "align-canvas", &[(0.5, 0.5), (0.6, 0.45)]);
    let grid = rt.state.align.save_input("w").unwrap().align_state.grid;
    assert!((grid.tx - 10.0).abs() < 0.1 && (grid.ty + 5.0).abs() < 0.1);
    assert_eq!((grid.spacing_a, grid.spacing_b), (20.0, 30.0));
    tap(&mut rt, "align-zoom-spacing");
    draw_path(&mut rt, "align-canvas", &[(0.5, 0.5), (0.7, 0.5)]);
    assert_eq!(
        rt.state.align.save_input("w").unwrap().align_state.grid,
        grid
    );
    tap(&mut rt, "align-lock-spacing");
    draw_path(&mut rt, "align-canvas", &[(0.5, 0.5), (0.7, 0.5)]);
    let grid = rt.state.align.save_input("w").unwrap().align_state.grid;
    assert!((grid.spacing_a - 30.0).abs() < 0.1 && (grid.spacing_b - 45.0).abs() < 0.1);
}

#[test]
fn log_std_preview_waits_for_apply_and_merges_the_current_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Align);
    desktop.workspace.path = Some(dir.path().into());
    let mut pixels = vec![100; 400];
    for y in 2..8 {
        for x in 12..18 {
            pixels[y * 20 + x] = 220;
        }
    }
    desktop.align.accept_frame(
        0,
        lisca_native::FrameV1::new(20, 20, pixels, Default::default()),
    );
    let mut saved = desktop.align.save_input("w").unwrap().align_state;
    saved.grid.tx = -5.0;
    saved.grid.ty = -5.0;
    saved.grid.spacing_a = 10.0;
    saved.grid.spacing_b = 10.0;
    saved.grid.pattern_width = 10.0;
    saved.grid.pattern_height = 10.0;
    desktop.align.load_snapshot(Some(saved));
    let mut rt = runtime(desktop);
    rt.set_viewport((1820.0, 1550.0), 1.0);
    rt.frame(0.1);
    tap(&mut rt, "align-variation-exclude");
    pump_until(
        &mut rt,
        |s| s.align.variation.preview.is_some(),
        "log-std preview",
    );
    rt.frame(0.05);
    assert!(!rt.state.align.dirty);
    tap(&mut rt, "align-variation-cancel");
    assert!(!rt.state.align.dirty && rt.state.align.excluded.is_empty());
    tap(&mut rt, "align-variation-exclude");
    pump_until(
        &mut rt,
        |s| s.align.variation.preview.is_some(),
        "second preview",
    );
    rt.frame(0.05);
    tap(&mut rt, "align-variation-apply");
    assert_eq!(
        rt.state.align.excluded.iter().copied().collect::<Vec<_>>(),
        vec![(0, 0), (0, 1), (1, 1)]
    );
    assert_eq!(
        rt.state.align.save_input("w").unwrap().csv,
        "roi,x,y,w,h\n0,10,0,10,10\n"
    );
    tap(&mut rt, "align-clear-excluded");
    tap(&mut rt, "align-edit");
    draw_path(&mut rt, "align-canvas", &[(0.75, 0.25)]);
    assert!(rt.state.align.excluded.contains(&(1, 0)));
    tap(&mut rt, "align-variation-exclude");
    pump_until(
        &mut rt,
        |s| s.align.variation.preview.is_some(),
        "preview with selection",
    );
    rt.frame(0.05);
    tap(&mut rt, "align-variation-apply");
    assert_eq!(rt.state.align.excluded.len(), 4);
    assert!(rt.state.align.save_input("w").is_none());
}

#[test]
fn annotate_changes_sections_by_mode_and_makes_one_edit_per_drag() {
    let temp = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Annotate);
    desktop.workspace.path = Some(temp.path().into());
    desktop.annotate.accept_scan(
        0,
        lisca_native::RoiWorkspaceScanV2 {
            version: lisca_native::INTERFACE_VERSION,
            positions: vec![lisca_native::RoiPositionV2 {
                pos: 0,
                channels: vec![0],
                times: vec![0],
                z_slices: vec![0],
                rois: vec![lisca_native::RoiBoxV2 {
                    roi: 0,
                    file_name: "Roi0.tif".into(),
                    x: 0,
                    y: 0,
                    w: 32,
                    h: 32,
                }],
            }],
        },
    );
    desktop.annotate.accept_frame(
        0,
        lisca_native::FrameV1::new(32, 32, vec![42; 1024], Default::default()),
    );
    desktop.annotate.accept_labels(
        0,
        vec![lisca_native::AnnotationLabelV2 {
            id: "test".into(),
            name: "Test".into(),
            color: "#fe0000".into(),
        }],
    );
    let mut rt = runtime(desktop);
    rt.set_viewport((1700.0, 1450.0), 1.0);
    rt.frame(0.05);
    assert!(rt.find("annotate-tools").is_none());
    assert!(rt.find("annotate-brush").is_none());
    tap(&mut rt, "annotate-label-test");
    assert_eq!(rt.state.annotate.selected_label.as_deref(), Some("test"));
    tap(&mut rt, "annotate-label-test");
    assert!(rt.state.annotate.selected_label.is_none());
    tap(&mut rt, "annotate-segmentation");
    for name in [
        "annotate-tool-brush",
        "annotate-tool-lasso",
        "annotate-tool-point",
        "annotate-tool-erase",
        "annotate-tool-magnifier",
        "annotate-opacity",
        "annotate-brush-size",
    ] {
        assert!(rt.find(name).is_some(), "{name}");
    }
    assert!(rt.find("annotate-remove-mask").is_none());
    assert!(bounds(&rt, "annotate-tools")[1] < bounds(&rt, "annotate-labels")[1]);
    assert!(bounds(&rt, "annotate-edit")[1] < bounds(&rt, "annotate-brush")[1]);
    tap(&mut rt, "annotate-tool-lasso");
    let path = [(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)];
    draw_path(&mut rt, "annotate-canvas", &path);
    let painted = rt.state.annotate.mask.clone().unwrap();
    assert_eq!(painted.pixels.iter().filter(|&&c| c == 1).count(), 256);
    tap(&mut rt, "annotate-undo");
    assert!(rt.state.annotate.mask.as_ref().unwrap().is_blank());
    tap(&mut rt, "annotate-redo");
    assert_eq!(rt.state.annotate.mask.as_ref(), Some(&painted));
    tap(&mut rt, "annotate-tool-erase");
    draw_path(&mut rt, "annotate-canvas", &path);
    assert!(rt.state.annotate.mask.as_ref().unwrap().is_blank());
    tap(&mut rt, "annotate-tool-brush");
    draw_path(&mut rt, "annotate-canvas", &[(0.1, 0.5), (0.9, 0.5)]);
    assert!(
        rt.state.annotate.mask.as_ref().unwrap().pixels[16 * 32..17 * 32]
            .iter()
            .all(|&c| c == 1)
    );
    tap(&mut rt, "annotate-undo");
    assert!(rt.state.annotate.mask.as_ref().unwrap().is_blank());
}

#[test]
fn save_pdf_uses_the_gallery_groups_and_the_native_save_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Analysis);
    desktop.workspace.path = Some(dir.path().into());
    for path in [
        "results/B/traces.png",
        "results/A/traces.png",
        "results/auc.png",
    ] {
        let abs = dir.path().join(path);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 45, 128]))
            .save(&abs)
            .unwrap();
    }
    desktop.load_analysis_latest();
    pump_desktop_until(
        &mut desktop,
        |d| d.analysis.displayed_publication.is_some(),
        "gallery",
    );
    let mut rt = runtime(desktop);
    rt.set_viewport((1450.0, 1000.0), 1.0);
    rt.frame(0.1);
    assert!(rt.find("analysis-start").is_none());
    assert!(rt.find("analysis-view-0").is_some());
    assert!(rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("analysis-result-status")
            && e.text.as_deref() == Some("Using existing workspace results")
    }));
    let previous_load = rt.state.analysis.latest_token;
    tap(&mut rt, "analysis-reload");
    pump_until(
        &mut rt,
        |s| s.analysis.latest_token != previous_load && s.analysis.displayed_publication.is_some(),
        "manual refresh of existing results",
    );
    tap(&mut rt, "analysis-save-pdf");
    assert!(rt.file_dialog().is_some());
    assert!(rt.find("analysis-reload").is_none());
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.05);
    assert!(rt.state.analysis.export_token.is_none());
    tap(&mut rt, "analysis-save-pdf");
    let file = dir.path().join("report.pdf");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.05);
    pump_until(&mut rt, |s| s.analysis.export_token.is_none(), "PDF export");
    assert_eq!(rt.state.analysis.export_error, None);
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"%PDF-"));
    let pdf = String::from_utf8_lossy(&data);
    assert!(pdf.contains("/Count 2"));
    assert_eq!(pdf.matches("/Subtype /Image").count(), 3);
    assert!(pdf.find("(A) Tj").unwrap() < pdf.find("(B) Tj").unwrap());

    // Another window starts a rerun while this window still has a valid
    // gallery and an open save dialog. Even a decodable replacement PNG
    // must not be mixed into the existing report.
    let workspace = dir.path().to_str().unwrap();
    tap(&mut rt, "analysis-save-pdf");
    assert!(rt.file_dialog().is_some());
    lisca::analysis::invalidate_analysis(dir.path()).unwrap();
    assert!(lisca::analysis::analysis_incomplete(dir.path()).unwrap());
    image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 255, 255]))
        .save(dir.path().join("results/auc.png"))
        .unwrap();
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.05);
    pump_until(
        &mut rt,
        |s| s.analysis.export_token.is_none(),
        "blocked PDF",
    );
    assert_eq!(std::fs::read(&file).unwrap(), data);
    assert!(crate::analysis::pdf::pages(&rt.state.analysis).is_empty());
    assert!(rt.find("analysis-view-0").is_none());
    assert!(rt.find("analysis-save-pdf").is_none());
    assert!(matches!(
        crate::analysis::decode_plot(workspace, "results/auc.png"),
        Err(error) if error.code() == lisca_native::NativeErrorCode::Conflict
    ));

    lisca::analysis::finish_analysis_update(dir.path()).unwrap();
    tap(&mut rt, "analysis-reload");
    pump_until(
        &mut rt,
        |s| s.analysis.displayed_publication.is_some(),
        "published gallery",
    );
    assert_eq!(crate::analysis::pdf::pages(&rt.state.analysis).len(), 2);
    assert!(crate::analysis::decode_plot(workspace, "results/auc.png").is_ok());

    std::fs::remove_file(dir.path().join("results/auc.png")).unwrap();
    tap(&mut rt, "analysis-save-pdf");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.05);
    pump_until(
        &mut rt,
        |s| s.analysis.export_token.is_none(),
        "PDF failure",
    );
    assert!(rt.state.analysis.export_error.is_some());
    assert_eq!(
        std::fs::read(file).unwrap(),
        data,
        "failed export must preserve an existing PDF"
    );
}

#[test]
fn cached_gallery_cannot_mix_successive_publications_of_the_same_paths() {
    use lisca::analysis::{sample::SampleMapping, OutputSnapshot};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let results = root.join("results");
    std::fs::create_dir(&results).unwrap();
    let png = |value| image::RgbaImage::from_pixel(8, 4, image::Rgba([value, 2, 3, 255]));
    png(0).save(results.join("retired.png")).unwrap();
    let initial = OutputSnapshot::capture(root).unwrap();
    let publish = |value, id: &str| {
        for name in ["traces.png", "auc.png"] {
            png(value).save(results.join(name)).unwrap();
        }
        initial
            .publish(root, &SampleMapping::default(), id)
            .unwrap();
    };
    let first = "00000000-0000-4000-8000-000000000001";
    let second = "00000000-0000-4000-8000-000000000002";
    let third = "00000000-0000-4000-8000-000000000003";
    let fourth = "00000000-0000-4000-8000-000000000004";
    publish(1, first);
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Analysis);
    desktop.workspace.path = Some(root.into());
    desktop.load_analysis_latest();
    pump_desktop_until(
        &mut desktop,
        |d| d.analysis.displayed_publication.is_some(),
        "first gallery",
    );
    assert_eq!(desktop.analysis.request_id.as_deref(), Some(first));
    assert_eq!(desktop.analysis.manifest().len(), 2);
    let mut rt = runtime(desktop);
    rt.set_viewport((1450.0, 1000.0), 1.0);
    rt.frame(0.1);
    tap(&mut rt, "analysis-save-pdf");
    assert!(rt.file_dialog().is_some());

    // Both PNGs are valid members of the newer publication, but they no
    // longer match the visible preview that the user chose to export.
    publish(2, second);
    let file = root.join("changed.pdf");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.05);
    pump_until(
        &mut rt,
        |s| s.analysis.export_token.is_none(),
        "blocked PDF",
    );
    assert!(!file.exists());
    assert!(rt.find("analysis-view-0").is_none());

    // The other window begins another run before the user clicks Reload.
    // A terminal error from the runtime must still allow a later refresh.
    lisca::analysis::invalidate_analysis(root).unwrap();
    tap(&mut rt, "analysis-reload");
    pump_until(&mut rt, |s| s.analysis.latest_loaded, "incomplete gallery");
    assert_eq!(
        rt.state.analysis.progress.as_ref().unwrap().status,
        lisca_native::runtime::AnalysisStatusV1::Error
    );
    assert!(!rt.state.analysis.active());
    assert!(rt.find("analysis-reload").is_some());
    assert!(rt.find("analysis-save-pdf").is_none());
    assert!(crate::analysis::pdf::pages(&rt.state.analysis).is_empty());

    publish(3, third);
    lisca::analysis::finish_analysis_update(root).unwrap();
    tap(&mut rt, "analysis-reload");
    pump_until(
        &mut rt,
        |s| s.analysis.displayed_publication.is_some(),
        "newly published gallery",
    );
    assert_eq!(rt.state.analysis.request_id.as_deref(), Some(third));
    tap(&mut rt, "analysis-save-pdf");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.05);
    pump_until(&mut rt, |s| s.analysis.export_token.is_none(), "fresh PDF");
    assert_eq!(rt.state.analysis.export_error, None);
    assert!(std::fs::read(file).unwrap().starts_with(b"%PDF-"));

    publish(4, fourth);
    tap(&mut rt, "analysis-view-1");
    pump_until(&mut rt, |s| s.analysis.error.is_some(), "changed preview");
    assert!(rt.find("analysis-save-pdf").is_none());
    assert!(rt.find("analysis-reload").is_some());
    assert!(matches!(
        crate::analysis::decode_plot(root.to_str().unwrap(), "results/retired.png"),
        Err(error) if error.code() == lisca_native::NativeErrorCode::Conflict
    ));
}

#[test]
fn idle_stages_keep_their_rails_without_standalone_loaders() {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((1920.0, 1550.0), 1.0);
    for route in [Route::Align, Route::Annotate, Route::Analysis] {
        rt.update(|s, _| s.select_route(route));
        rt.frame(0.1);
        for expert in [false, true] {
            if expert {
                command_key(&mut rt, rune::Key::Command('e'));
            }
            for key in [
                "align-source",
                "align-source-file",
                "align-source-folder",
                "align-scan",
                "align-load-saved",
                "workspace-source-path",
                "workspace-open",
                "workspace-refresh",
                "annotate-load-scan",
                "analysis-label-free",
                "analysis-refresh-results",
            ] {
                assert!(rt.find(key).is_none(), "{key} on {route:?}");
            }
            assert!(rt.find("stage-go-metadata").is_some(), "{route:?}");
            let sections = match route {
                Route::Align => vec![
                    "align-navigation",
                    "align-contrast",
                    "align-grid",
                    "align-tools",
                    "align-selection",
                    "align-action",
                ],
                Route::Annotate => vec![
                    "annotate-navigation",
                    "annotate-contrast",
                    "annotate-mode",
                    "annotate-labels",
                    "annotate-edit",
                    "annotate-actions",
                ],
                _ => vec!["analysis-actions"],
            };
            for section in sections {
                assert!(rt.find(section).is_some(), "{section} on {route:?}");
            }
            match route {
                Route::Align => assert_eq!(rt.find("align-drift").is_some(), expert),
                Route::Annotate => {
                    assert_eq!(rt.find("annotate-position-picker").is_some(), expert)
                }
                Route::Analysis => assert_eq!(rt.find("analysis-summary").is_some(), expert),
                _ => unreachable!(),
            }
        }
        command_key(&mut rt, rune::Key::Command('e'));
    }
    tap(&mut rt, "stage-go-metadata");
    assert_eq!(rt.state.route(), Route::Metadata);
}

#[test]
fn uncropped_assay_points_back_to_align_and_does_not_read_a_nonexistent_frame() {
    let temp = tempfile::tempdir().unwrap();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: temp.path().display().to_string(),
        json: assay_json(temp.path(), temp.path()),
    })
    .unwrap();
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(temp.path().into());
    desktop.select_route(Route::Annotate);
    let mut rt = runtime(desktop);
    pump_until(
        &mut rt,
        |s| s.annotate.scan.is_some() || s.annotate.scan_error.is_some(),
        "ROI scan",
    );
    rt.frame(0.1);
    assert!(rt.find("annotate-load-scan").is_none());
    assert!(rt.find("annotate-mode").is_some());
    assert_eq!(rt.state.annotate.frame_token, 0);
    assert!(!rt.state.annotate.frame_loading);
    tap(&mut rt, "stage-go-align");
    pump_until(
        &mut rt,
        |s| s.align.source_error.is_some(),
        "missing source",
    );
    assert!(rt.find("stage-go-metadata").is_some());
    assert!(rt.find("align-source").is_none());
}

#[test]
fn align_separates_grid_from_detection_and_keeps_geometry_in_expert() {
    let temp = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::with_core(core());
    desktop.nav.select(Route::Align);
    desktop.workspace.path = Some(temp.path().into());
    desktop.align.accept_frame(
        0,
        lisca_native::FrameV1::new(64, 64, vec![0; 4096], Default::default()),
    );
    let mut rt = runtime(desktop);
    rt.set_viewport((1920.0, 1700.0), 1.0);
    rt.frame(0.0);
    assert!(rt.find("align-shape-square").is_some());
    assert!(rt.find("align-shape-hex").is_some());
    assert!(rt.find("align-shape-rect").is_none());
    for key in [
        "align-detect-auto",
        "align-detect-square",
        "align-detect-hex",
        "align-pan",
        "align-rotate",
        "align-zoom-spacing",
        "align-zoom-pattern",
        "align-magnifier",
        "align-edit",
        "align-exclude-all",
        "align-edge-exclude",
    ] {
        assert!(rt.find(key).is_some(), "missing {key}");
    }
    assert!(rt.find("align-drift-reference").is_none());
    assert!(rt.find("align-spacing-x").is_none());
    tap(&mut rt, "align-shape-hex");
    let input = rt.state.align.save_input("workspace").expect("manual grid");
    assert_eq!(input.align_state.grid.shape, lisca_native::GridShapeV1::Hex);
    command_key(&mut rt, rune::Key::Command('e'));
    for key in [
        "align-offset-x",
        "align-offset-y",
        "align-rotation",
        "align-spacing-x",
        "align-spacing-y",
        "align-pattern-width",
        "align-pattern-height",
        "align-drift-reference",
    ] {
        assert!(rt.find(key).is_some(), "missing {key}");
    }
}

#[test]
fn align_detects_saves_bbox_and_starts_a_real_crop() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Align);
    pump_desktop_until(&mut desktop, |d| d.align.axes.is_some(), "source scan");
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "frame");
    desktop.detect_align_grid();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.detection.is_some(),
        "grid detection",
    );
    desktop.save_alignment();
    pump_desktop_until(&mut desktop, |d| d.align.save_status.is_some(), "bbox save");
    assert!(workspace.join("bbox/Pos0.csv").is_file());
    assert!(workspace.join("align/Pos0.json").is_file());

    desktop.start_crop();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.align
                .crop
                .progress
                .as_ref()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "crop completion",
    );
    assert!(workspace.join("roi/Pos0/index.json").is_file());
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.workspace
                .summary
                .as_ref()
                .is_some_and(|summary| summary.roi_positions == [0])
        },
        "crop summary",
    );
    let mut rt = runtime(desktop);
    rt.frame(0.05);
    let fit = bounds(&rt, "align-canvas");
    let (frame_x, frame_y) = (fit[0] + fit[2] / 2.0, fit[1] + fit[3] / 2.0);
    rt.magnify_event(rune::MagnifyEvent::new(1.0).at(frame_x, frame_y));
    rt.frame(0.1);
    assert!(bounds(&rt, "align-canvas")[2] >= fit[2] * 1.9);
    rt.magnify_event(rune::MagnifyEvent::new(-0.5).at(frame_x, frame_y));
    rt.frame(0.1);
    assert!((bounds(&rt, "align-canvas")[2] - fit[2]).abs() <= 1.0);
    let [x, y, w, h] = bounds(&rt, "instrument-rail");
    let initial_crop = bounds(&rt, "align-crop-start");
    if initial_crop[1] + initial_crop[3] > y + h {
        rt.wheel_xy(x + w * 0.5, y + h * 0.5, 0.0, -1600.0);
        rt.frame(0.1);
        rt.frame(1.0);
    }
    let crop = bounds(&rt, "align-crop-start");
    assert!(
        crop[1] + crop[3] <= y + h,
        "crop action remains clipped: {crop:?}"
    );
    let index = workspace.join("roi/Pos0/index.json");
    let prior = std::fs::read(&index).expect("existing crop");
    rt.update(|s, _| s.align.mark_grid_dirty());
    rt.frame(0.05);
    tap(&mut rt, Route::Metadata.key());
    assert!(rt.find("leave-dialog").is_some());
    tap(&mut rt, "leave-cancel");
    assert_eq!(rt.state.route(), Route::Align);
    assert!(rt.state.align.dirty);

    command_key(&mut rt, rune::Key::Command('c'));
    assert!(
        rt.find("leave-dialog").is_some(),
        "an unsaved grid cannot start crop"
    );
    assert!(rt.find("crop-confirmation").is_none());
    tap(&mut rt, "leave-discard");
    assert!(!rt.state.align.dirty);
    assert!(rt.find("crop-confirmation").is_some());
    tap(&mut rt, "crop-confirm-cancel");

    tap(&mut rt, "align-crop-start");
    assert!(rt.find("crop-confirmation").is_some());
    tap(&mut rt, "crop-confirm-cancel");
    assert_eq!(std::fs::read(index).unwrap(), prior);
}

#[test]
fn align_edits_saved_drift_and_preserves_it_after_detection() {
    use lisca_native::{
        AlignDriftV2, DriftKeyframeV2, SaveBboxInputV2, SavedAlignStateV2, INTERFACE_VERSION,
    };

    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path();
    let path = workspace.to_string_lossy().into_owned();
    write_lattice(workspace);
    let folder = workspace.join("source/Pos0");
    std::fs::copy(
        folder.join("img_channel0_position0_time0_z0.png"),
        folder.join("img_channel0_position0_time4_z0.png"),
    )
    .expect("second frame");

    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: path.clone(),
        json: assay_json(workspace, workspace),
    })
    .expect("assay");
    let detection = host
        .detect_grid(lisca_native::DetectGridInputV1 {
            source: source(workspace),
            options: Default::default(),
        })
        .expect("detect fixture grid");
    host.save_bbox(SaveBboxInputV2 {
        workspace_path: path.clone(),
        pos: 0,
        csv: "roi,x,y,w,h\n42,30,30,20,20\n".into(),
        align_state: SavedAlignStateV2 {
            version: INTERFACE_VERSION,
            workspace_path: path.clone(),
            pos: 0,
            grid: crate::align::AlignState::grid_state(&detection),
            excluded_patterns: Vec::new(),
            drift: Some(AlignDriftV2 {
                reference_time: 0,
                interpolation: "linear".into(),
                keyframes: vec![DriftKeyframeV2 {
                    time: 4,
                    dx: 1.25,
                    dy: -0.5,
                }],
            }),
        },
        overwrite: true,
    })
    .expect("seed saved drift");

    let mut desktop = Desktop::with_core(host.clone());
    desktop.open_workspace(workspace.into());
    desktop.select_route(Route::Align);
    let mut rt = runtime(desktop);
    rt.set_viewport((1600.0, 1300.0), 1.0);
    rt.frame(0.0);
    pump_until(
        &mut rt,
        |s| s.align.saved_state.is_some(),
        "saved alignment",
    );
    assert_eq!(rt.state.align.time, 4);
    command_key(&mut rt, rune::Key::Command('e'));
    tap(&mut rt, "align-drift-reference");
    rt.update(|s, _| s.save_alignment());
    pump_until(
        &mut rt,
        |s| s.align.save_status.is_some(),
        "drift-only save",
    );

    let saved = host.load_align_state(&path, 0).unwrap().unwrap();
    let drift = saved.drift.unwrap();
    assert_eq!(drift.reference_time, 4);
    assert_eq!(
        drift.keyframes,
        [DriftKeyframeV2 {
            time: 0,
            dx: -1.25,
            dy: 0.5
        }]
    );
    assert_eq!(
        std::fs::read_to_string(workspace.join("bbox/Pos0.csv")).unwrap(),
        "roi,x,y,w,h\n42,31,30,20,20\n",
    );

    rt.update(|s, _| s.align_step_time(false));
    pump_until(
        &mut rt,
        |s| !s.align.frame_loading,
        "reference trajectory frame",
    );
    rt.update(|_, tx| tx.focus("drift-dx", true));
    rt.frame(0.05);
    command_key(&mut rt, rune::Key::Command('a'));
    rt.paste("-2.5");
    rt.frame(0.05);
    assert!(rt.state.align.dirty);
    rt.update(|s, _| s.detect_align_grid());
    pump_until(&mut rt, |s| s.align.detection.is_some(), "new detection");
    rt.update(|s, _| s.save_alignment());
    pump_until(
        &mut rt,
        |s| s.align.save_status.is_some(),
        "save after detection",
    );
    let updated = host
        .load_align_state(&path, 0)
        .unwrap()
        .unwrap()
        .drift
        .unwrap();
    assert_eq!(updated.reference_time, 4);
    assert_eq!(
        updated.keyframes,
        [DriftKeyframeV2 {
            time: 0,
            dx: -2.5,
            dy: 0.5
        }]
    );
}

#[test]
fn annotate_paints_a_mask_and_saves_it_through_the_core() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay_json(temp.path(), &workspace),
    })
    .expect("assay");
    // Crop once through the runtime so the ROI index and TIFF are real.
    let detection = host
        .detect_grid(lisca_native::DetectGridInputV1 {
            source: source(temp.path()),
            options: lisca_native::DetectGridOptionsV1::default(),
        })
        .expect("detect");
    host.save_bbox(lisca_native::SaveBboxInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        pos: 0,
        csv: detection.csv.clone(),
        align_state: lisca_native::SavedAlignStateV2 {
            version: lisca_native::INTERFACE_VERSION,
            workspace_path: workspace.to_string_lossy().into_owned(),
            pos: 0,
            grid: crate::align::AlignState::grid_state(&detection),
            excluded_patterns: Vec::new(),
            drift: None,
        },
        overwrite: true,
    })
    .expect("save bbox");
    let started = host
        .start_crop(lisca_native::runtime::CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![0],
            request_id: "fixture-crop".to_string(),
            source: lisca_native::runtime::CropSourceV1::Folder {
                path: temp.path().join("source").to_string_lossy().into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
            },
            workspace_path: workspace.to_string_lossy().into_owned(),
        })
        .expect("crop");
    assert_eq!(started.request_id, "fixture-crop");
    wait_until(
        || {
            host.crop_progress("fixture-crop")
                .ok()
                .flatten()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "fixture crop",
    );

    // Let the shared host's crop-permit watcher observe the terminal state,
    // then keep using the same host for annotation.
    std::thread::sleep(Duration::from_millis(400));
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Annotate);
    pump_desktop_until(&mut desktop, |d| d.annotate.scan.is_some(), "roi scan");
    pump_desktop_until(&mut desktop, |d| d.annotate.frame.is_some(), "roi frame");
    pump_desktop_until(&mut desktop, |d| d.annotate.mask.is_some(), "empty mask");
    desktop.annotate.new_label_name = TextEdit::new("Cell");
    desktop.add_annotation_label();
    pump_desktop_until(
        &mut desktop,
        |d| !d.annotate.labels.is_empty(),
        "label save",
    );
    assert_eq!(desktop.annotate.labels[0].id, "cell");
    desktop.select_annotate_label("cell".to_string());
    let (w, h) = desktop.annotate.roi_size().expect("roi size");
    let mask_w = desktop.annotate.mask.as_ref().expect("mask").width;
    assert!(w > 0 && h > 0 && mask_w == w);
    desktop.annotate_interact(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
    assert!(desktop.annotate.dirty);
    desktop.save_annotation();
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "annotation save error: {:?}",
        desktop.annotate.error
    );
    assert!(workspace
        .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png")
        .is_file());
    assert!(workspace
        .join("annotations/roi/Pos0/Roi0/C0_T0_Z0.json")
        .is_file());

    // Save again, then paint before the reply is drained. The reply may record
    // the snapshot that reached disk but must leave the newer paint unsaved.
    let width = desktop.annotate.frame.as_ref().expect("frame").width as f32;
    let height = desktop.annotate.frame.as_ref().expect("frame").height as f32;
    desktop.annotate_interact(width * 0.3, height * 0.3, width, height);
    desktop.annotate.save_status = None;
    desktop.save_annotation();
    let submitted = desktop.annotate.mask.clone().expect("submitted mask");
    desktop.annotate_interact(width * 0.7, height * 0.7, width, height);
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "second annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "annotation save error: {:?}",
        desktop.annotate.error
    );
    assert!(
        desktop.annotate.dirty,
        "painting during the save remains unsaved"
    );
    let bytes = std::fs::read(workspace.join("annotations/roi/Pos0/Roi0/C0_T0_Z0.png"))
        .expect("saved mask");
    let on_disk = crate::imaging::MaskBuf::from_png(&bytes, submitted.width, submitted.height)
        .expect("decode saved mask");
    assert_eq!(on_disk, submitted, "disk holds the submitted mask snapshot");
}

#[test]
fn analysis_rerun_retires_historical_plots_even_when_it_fails() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.display().to_string(),
        json: assay_json(workspace, workspace),
    })
    .unwrap();
    let plot = workspace.join("results/traces.png");
    std::fs::create_dir_all(plot.parent().unwrap()).unwrap();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 255]))
        .save(&plot)
        .unwrap();
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.into());
    desktop.select_route(Route::Analysis);
    pump_desktop_until(
        &mut desktop,
        |d| d.analysis.displayed_publication.is_some(),
        "historical gallery",
    );
    let mut rt = runtime(desktop);
    rt.set_viewport((1450.0, 1000.0), 1.0);
    rt.frame(0.1);
    assert!(rt.find("analysis-view-0").is_some());
    tap(&mut rt, "analysis-save-pdf");
    assert!(rt.file_dialog().is_some());

    // The old PNG stays on disk throughout. The new run has no ROI data.
    rt.state.start_analysis();
    assert!(crate::analysis::pdf::pages(&rt.state.analysis).is_empty());
    let report = workspace.join("stale.pdf");
    rt.resolve_file_dialog(Some(report.clone())).unwrap();
    assert!(rt.state.analysis.export_token.is_none());
    pump_until(
        &mut rt,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .is_some_and(|p| p.status == lisca_native::runtime::AnalysisStatusV1::Error)
        },
        "failed rerun",
    );
    // Reopen against the same scheduler, which still knows about that failure.
    for reopen in [false, true] {
        if reopen {
            rt.state.open_workspace(workspace.into());
            pump_until(&mut rt, |d| d.analysis.latest_loaded, "reopened analysis");
        }
        rt.frame(0.1);
        assert!(rt.find("analysis-view-0").is_none());
        assert!(rt.find("analysis-result-status").is_none());
        assert!(rt
            .elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Analysis failed")));
        assert!(crate::analysis::pdf::pages(&rt.state.analysis).is_empty());
        assert!(rt.find("analysis-reload").is_some());
        assert!(rt.find("analysis-save-pdf").is_none());
        assert!(rt.file_dialog().is_none());
    }
    assert!(plot.is_file());
    assert!(!report.exists());

    // A new runtime has no scheduler history, but the failed rerun
    // must not turn its surviving PNG into a current, exportable report.
    let mut restarted = Desktop::with_core(core());
    restarted.open_workspace(workspace.into());
    restarted.select_route(Route::Analysis);
    pump_desktop_until(&mut restarted, |d| d.analysis.latest_loaded, "cold reopen");
    assert!(!restarted.analysis.active());
    assert_eq!(
        restarted.analysis.progress.as_ref().unwrap().status,
        lisca_native::runtime::AnalysisStatusV1::Error
    );
    assert!(crate::analysis::pdf::pages(&restarted.analysis).is_empty());
}

#[test]
fn completed_analysis_with_unreadable_results_does_not_poll_forever() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let workspace_path = root.display().to_string();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace_path.clone(),
        json: assay_json(root, root),
    })
    .unwrap();
    let position = root.join("source/Pos0");
    std::fs::create_dir_all(&position).unwrap();
    for (time, intensity) in [10, 10, 70, 100, 115, 123, 127, 129, 130]
        .into_iter()
        .enumerate()
    {
        GrayImage::from_fn(8, 8, |x, _| Luma([if x < 4 { 2 } else { intensity }]))
            .save(position.join(format!("img_channel0_position0_time{time}_z0.png")))
            .unwrap();
    }
    std::fs::create_dir_all(root.join("bbox")).unwrap();
    std::fs::write(root.join("bbox/Pos0.csv"), "roi,x,y,w,h\n0,0,0,8,8\n").unwrap();
    lisca::aligner::crop_roi(
        lisca::domain::CropRoiRequest {
            request_id: "crop".into(),
            workspace_path: workspace_path.clone(),
            positions: vec![0],
            source: lisca::domain::AlignerSource::Folder {
                path: root.join("source").display().to_string(),
                subfolder_template: "Pos{p}".into(),
                filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".into(),
            },
            output_format: None,
            overwrite: false,
        },
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let started = host
        .start_analysis(lisca_native::runtime::AnalysisStartRequestV1 {
            request_id: "unreadable".into(),
            workspace_path,
        })
        .unwrap();
    let mut desktop = Desktop::with_core(host.clone());
    desktop.workspace.path = Some(root.canonicalize().unwrap());
    desktop.nav.select(Route::Analysis);
    assert!(desktop.analysis.accept_start(0, started));
    assert!(desktop.analysis.active());
    let task_id = host.list_tasks().unwrap().remove(0).task_id;
    wait_until(
        || host.task(&task_id).unwrap().task.status.is_terminal(),
        "completed analysis",
    );
    let task = host.task(&task_id).unwrap();
    assert_eq!(task.task.status, TaskStatusV1::Completed, "{task:?}");

    // Break the final directory listing after computation but before the
    // desktop receives its terminal progress. A plain file works even as root.
    let traces = root.join("traces");
    if traces.exists() {
        std::fs::rename(&traces, root.join("saved-traces")).unwrap();
    }
    std::fs::write(&traces, b"not a directory").unwrap();
    assert_eq!(
        host.analysis_progress("unreadable").unwrap_err().code(),
        lisca_native::NativeErrorCode::Io
    );
    desktop.poll(1.0, &mut Tx::default());
    assert!(!desktop.analysis.active());
    assert!(desktop.analysis.can_start(true));
    assert!(desktop
        .analysis
        .error
        .as_deref()
        .unwrap()
        .contains("traces"));
    assert!(crate::analysis::pdf::pages(&desktop.analysis).is_empty());
    std::fs::remove_file(&traces).unwrap();
    if root.join("saved-traces").exists() {
        std::fs::rename(root.join("saved-traces"), traces).unwrap();
    }
    desktop.poll(2.0, &mut Tx::default());
    assert!(
        desktop.analysis.error.is_some(),
        "terminal error was polled again"
    );
    let mut rt = runtime(desktop);
    rt.set_viewport((1450.0, 1000.0), 1.0);
    rt.frame(0.1);
    assert!(rt
        .elements()
        .iter()
        .any(|e| e.text.as_deref() == Some("Could not load results")));
    assert!(rt.find("analysis-save-pdf").is_none());
    tap(&mut rt, "analysis-reload");
    pump_until(&mut rt, |d| d.analysis.latest_loaded, "manual reload");
    assert!(rt.state.analysis.error.is_none());
    assert!(!crate::analysis::pdf::pages(&rt.state.analysis).is_empty());

    host.dismiss_task(&task_id).unwrap();
    rt.state.open_workspace(root.into());
    pump_until(
        &mut rt,
        |d| d.analysis.displayed_publication.is_some(),
        "dismissed successful analysis",
    );
    assert!(rt.state.analysis.error.is_none());
    let generation = lisca::analysis::published_generation(root)
        .unwrap()
        .expect("completed analysis must have a published generation");
    assert_eq!(
        rt.state.analysis.request_id.as_deref(),
        Some(generation.as_str())
    );
    assert!(!crate::analysis::pdf::pages(&rt.state.analysis).is_empty());
}

#[test]
fn analysis_reports_real_missing_data_and_cancelable_task_state() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "No crops",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "analysis": { "channels": { "segmentation": 0, "signal": [0] } },
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host.clone());
    desktop.open_workspace(workspace.clone());
    desktop.select_route(Route::Analysis);
    pump_desktop_until(&mut desktop, |d| d.workspace.summary.is_some(), "summary");
    desktop.start_analysis();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .map(|progress| {
                    !matches!(
                        progress.status,
                        lisca_native::runtime::AnalysisStatusV1::Queued
                            | lisca_native::runtime::AnalysisStatusV1::Running
                    )
                })
                .unwrap_or(false)
        },
        "analysis terminal",
    );
    let progress = desktop.analysis.progress.as_ref().expect("progress");
    assert_eq!(
        progress.status,
        lisca_native::runtime::AnalysisStatusV1::Error
    );
    assert!(progress.error.is_some());
    let first_request = progress.request_id.clone();
    assert!(desktop.analysis.manifest().is_empty());
    assert_eq!(
        desktop.inference_settings.health_token, 0,
        "reviewing analysis should not probe the inference provider"
    );

    desktop.refresh_tasks();
    let tasks = host.list_tasks().expect("tasks");
    assert!(tasks.iter().any(|task| task.kind.starts_with("analysis")));
    let first_task = tasks
        .iter()
        .find(|task| task.kind.starts_with("analysis"))
        .expect("analysis task");
    assert!(matches!(
        first_task.status,
        TaskStatusV1::Failed | TaskStatusV1::PartiallyComplete
    ));

    let failed_step = |task_id: &str| {
        host.task(task_id)
            .unwrap()
            .steps
            .into_iter()
            .find(|step| {
                !step.dependencies.is_empty()
                    && step.status == lisca_native::runtime::StepStatusV1::Failed
            })
            .expect("missing crops must fail a downstream step")
            .step_id
    };
    let old_step = failed_step(&first_task.task_id);
    // A downstream step from A cannot reuse intermediates after B takes
    // over the workspace. A rejected retry must leave B selected.
    desktop.start_analysis();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .is_some_and(|p| p.status.is_terminal())
        },
        "second analysis",
    );
    let request_id = desktop.analysis.request_id.clone().unwrap();
    assert_ne!(request_id, first_request);
    desktop.retry_task_step(old_step.clone());
    assert!(desktop
        .tasks
        .error
        .as_deref()
        .is_some_and(|e| e.starts_with("conflict:")));
    assert_eq!(host.step(&old_step).unwrap().attempts.len(), 1);
    assert_eq!(desktop.analysis.request_id.as_ref(), Some(&request_id));
    assert!(!desktop.analysis.active());

    // Both retry paths must reattach to B, even if it finishes immediately.
    let task = host
        .list_tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.kind.starts_with("analysis") && t.task_id != first_task.task_id)
        .expect("second analysis task");
    let step_id = failed_step(&task.task_id);
    for (index, retry) in [Desktop::retry_task_step, Desktop::retry_analysis_step]
        .into_iter()
        .enumerate()
    {
        retry(&mut desktop, step_id.clone());
        assert!(
            desktop.analysis.error.is_none(),
            "{:?}",
            desktop.analysis.error
        );
        assert!(desktop.tasks.error.is_none(), "{:?}", desktop.tasks.error);
        assert!(
            desktop.analysis.progress.is_none(),
            "old failure must be retired on retry"
        );
        pump_desktop_until(
            &mut desktop,
            |d| {
                d.analysis
                    .progress
                    .as_ref()
                    .is_some_and(|p| p.status.is_terminal())
            },
            "retried analysis",
        );
        let progress = desktop.analysis.progress.as_ref().unwrap();
        assert_eq!(progress.request_id, request_id);
        assert_eq!(
            progress.status,
            lisca_native::runtime::AnalysisStatusV1::Error
        );
        assert_eq!(host.step(&step_id).unwrap().attempts.len(), index + 2);
        desktop.open_workspace(workspace.clone());
        pump_desktop_until(&mut desktop, |d| d.analysis.latest_loaded, "reopened retry");
        assert_eq!(
            desktop.analysis.request_id.as_deref(),
            Some(request_id.as_str())
        );
        assert!(desktop.analysis.displayed_publication.is_none());
        assert!(lisca::analysis::analysis_incomplete(&workspace).unwrap());
    }

    // A redundant terminal poll after dismissal would turn the real failure
    // into a task-not-found error.
    host.dismiss_task(&task.task_id).unwrap();
    assert!(host.analysis_progress(&request_id).is_err());
    desktop.poll(1.0, &mut Tx::default());
    assert!(desktop.analysis.error.is_none());
}

#[test]
fn headless_window_renders_every_route_and_opens_the_task_center() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "Render",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");
    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace);
    let mut rt = runtime(desktop);
    rt.frame(0.0);
    assert!(rt.find("header").is_some());
    for route in Route::ALL {
        rt.update(|s, _| s.select_route(route));
        rt.frame(0.0);
        assert!(rt.find("content").is_some(), "content survives {:?}", route);
        if route != Route::Tasks {
            assert!(rt.find(route.key()).is_some(), "{:?} nav", route);
        }
    }
    rt.update(|s, _| s.select_route(Route::Assay));
    rt.frame(0.05);
    assert!(rt.find(Route::Tasks.key()).is_none());
    rt.update(|s, _| s.select_route(Route::Analysis));
    rt.frame(0.05);
    tap(&mut rt, Route::Tasks.key());
    assert_eq!(rt.state.route(), Route::Analysis);
    assert!(rt.find("shell-dialog-scrim").is_some());
    tap(&mut rt, "close-shell-dialog");
    assert!(rt.find("shell-dialog-scrim").is_none());
    rt.update(|s, _| s.select_route(Route::Metadata));
    pump_until(&mut rt, |s| s.metadata.document.is_some(), "metadata");
    rt.update(|s, tx| s.open_source_file_dialog(tx));
    rt.frame(0.0);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(PathBuf::from("/fixtures/plate.nd2")))
        .expect("resolve source");
    rt.frame(0.0);
    assert!(rt.state.metadata.dirty);
    assert!(rt.state.metadata.draft.text.contains("plate.nd2"));
    assert!(matches!(rt.state.workspace.source(),
        Some(lisca_native::SourceDescriptorV1::Nd2 { path }) if path.ends_with("missing.nd2")));
    rt.update(|s, _| s.metadata.reset());
    // The file dialog opens headlessly and can be answered without a display.
    rt.update(|s, tx| s.open_workspace_dialog(tx));
    rt.frame(0.0);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(PathBuf::from("/does/not/exist")))
        .expect("resolve");
    pump_until(
        &mut rt,
        |s| s.workspace.error.is_some(),
        "workspace open error",
    );
}

#[test]
fn one_window_carries_a_fixture_through_metadata_align_crop_annotation_and_analysis() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    write_lattice(temp.path());
    // Keep the alignment channel stable. A single time point has zero AUC,
    // so give the signal channel a rising trace with a dark background.
    let position = workspace.join("source/Pos0");
    for (time, intensity) in [10, 10, 70, 100, 115, 123, 127, 129, 130]
        .into_iter()
        .enumerate()
    {
        if time > 0 {
            std::fs::copy(
                position.join("img_channel0_position0_time0_z0.png"),
                position.join(format!("img_channel0_position0_time{time}_z0.png")),
            )
            .unwrap();
        }
        GrayImage::from_fn(512, 512, |x, _| {
            Luma([if x % 4 == 0 { 2 } else { intensity }])
        })
        .save(position.join(format!("img_channel1_position0_time{time}_z0.png")))
        .unwrap();
    }
    let mut assay: serde_json::Value =
        serde_json::from_str(&assay_json(temp.path(), &workspace)).unwrap();
    assay["analysis"]["channels"]["signal"] = serde_json::json!([1]);
    std::fs::create_dir_all(workspace.join("bbox")).expect("bbox");
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: assay.to_string(),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    pump_desktop_until(
        &mut desktop,
        |d| d.workspace.summary.is_some(),
        "workspace summary",
    );

    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );
    let edited = desktop
        .metadata
        .draft
        .text
        .replace("Rune desktop flow", "One-window flow");
    desktop.metadata.draft.replace_text(edited);
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "metadata save",
    );
    assert!(std::fs::read_to_string(workspace.join("assay.json"))
        .expect("assay")
        .contains("One-window flow"));

    desktop.select_route(Route::Align);
    pump_desktop_until(&mut desktop, |d| d.align.frame.is_some(), "align frame");
    desktop.detect_align_grid();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.detection.is_some(),
        "align detection",
    );
    desktop.save_alignment();
    pump_desktop_until(
        &mut desktop,
        |d| d.align.save_status.is_some(),
        "align save",
    );
    assert!(workspace.join("bbox/Pos0.csv").is_file());

    desktop.start_crop();
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.align
                .crop
                .progress
                .as_ref()
                .map(|progress| progress.status == CropStatusV1::Completed)
                .unwrap_or(false)
        },
        "crop",
    );
    std::thread::sleep(Duration::from_millis(400));

    desktop.select_route(Route::Annotate);
    pump_desktop_until(&mut desktop, |d| d.annotate.scan.is_some(), "roi scan");
    pump_desktop_until(&mut desktop, |d| d.annotate.frame.is_some(), "roi frame");
    pump_desktop_until(&mut desktop, |d| d.annotate.mask.is_some(), "roi mask");
    desktop.annotate.new_label_name = TextEdit::new("Nucleus");
    desktop.add_annotation_label();
    pump_desktop_until(
        &mut desktop,
        |d| !d.annotate.labels.is_empty(),
        "annotation label",
    );
    let (w, h) = desktop.annotate.roi_size().expect("roi size");
    desktop.annotate_interact(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
    desktop.save_annotation();
    pump_desktop_until(
        &mut desktop,
        |d| d.annotate.save_status.is_some() || d.annotate.error.is_some(),
        "annotation save",
    );
    assert!(
        desktop.annotate.save_status.is_some(),
        "{:?}",
        desktop.annotate.error
    );

    desktop.analyze_from_annotate();
    assert_eq!(desktop.route(), Route::Analysis);
    assert!(desktop.analysis.starting);
    pump_desktop_until(
        &mut desktop,
        |d| {
            d.analysis
                .progress
                .as_ref()
                .map(|progress| {
                    !matches!(
                        progress.status,
                        lisca_native::runtime::AnalysisStatusV1::Queued
                            | lisca_native::runtime::AnalysisStatusV1::Running
                    )
                })
                .unwrap_or(false)
        },
        "analysis terminal after the carried fixture",
    );
    let progress = desktop.analysis.progress.as_ref().expect("analysis");
    assert_eq!(
        progress.status,
        lisca_native::runtime::AnalysisStatusV1::Completed,
        "{progress:?}"
    );
    assert!(progress.error.is_none());
    lisca::analysis::published_generation(&workspace)
        .unwrap()
        .expect("completed analysis must have a published generation");
    pump_desktop_until(
        &mut desktop,
        |d| d.analysis.displayed_publication.is_some(),
        "published analysis plot",
    );
    assert!(!crate::analysis::pdf::pages(&desktop.analysis).is_empty());
    let traces = std::fs::read_to_string(workspace.join("analysis/Pos0/ch1.csv"))
        .expect("published signal measurements");
    assert!(traces.lines().count() > 1, "empty trace table");
}

#[test]
fn agent_control_blocks_a_rune_human_write_until_takeover() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_path_buf();
    let host = core();
    host.save_assay(SaveAssayInputV2 {
        workspace_path: workspace.to_string_lossy().into_owned(),
        json: serde_json::json!({
            "name": "Control fixture",
            "type": "transfection",
            "interval": { "value": 2, "unit": "minute" },
            "data": { "type": "nd2", "path": temp.path().join("missing.nd2").to_string_lossy() },
            "samples": [{ "name": "S", "positions": "0" }],
            "analysis": { "channels": { "segmentation": 0, "signal": [0] } },
            "workspace": { "path": workspace.to_string_lossy() }
        })
        .to_string(),
    })
    .expect("assay");

    let mut desktop = Desktop::with_core(host);
    desktop.open_workspace(workspace.clone());
    pump_desktop_until(
        &mut desktop,
        |d| d.workspace.summary.is_some(),
        "workspace summary",
    );
    desktop.select_route(Route::Metadata);
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.document.is_some(),
        "metadata document",
    );

    let path = workspace.to_string_lossy().into_owned();
    let control = desktop
        .control
        .runtime()
        .control()
        .expect("control register")
        .clone();
    let permit = control
        .begin(
            &path,
            lisca_control::Actor::Agent,
            Some("Claude".to_string()),
            "Agent metadata edit",
            lisca_control::OperationKind::Mutation,
            None,
        )
        .expect("agent session");
    desktop.control.refresh(Some(&path));
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentRunning
    );

    desktop.metadata.draft.replace_text(
        desktop
            .metadata
            .draft
            .text
            .replace("Control fixture", "Agent should not write this"),
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.error.is_some(),
        "agent conflict",
    );
    let conflict = desktop.metadata.error.as_deref().unwrap();
    assert!(
        conflict.contains("agent_has_control") || conflict.contains("conflict"),
        "{conflict}"
    );

    desktop.control_takeover(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::UserTakeover
    );
    desktop.metadata.mark_dirty();
    desktop.save_metadata();
    pump_desktop_until(
        &mut desktop,
        |d| d.metadata.saved.is_some(),
        "human save after takeover",
    );
    assert!(std::fs::read_to_string(workspace.join("assay.json"))
        .expect("assay")
        .contains("Agent should not write this"));

    desktop.control_pause(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentPaused
    );
    desktop.control_handback(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::AgentRunning
    );
    desktop.control_stop(&path);
    assert_eq!(
        desktop.control.current.as_ref().expect("current").mode,
        lisca_control::ControlMode::HumanControl
    );
    control.finish(&permit);
}

#[test]
fn stdio_agent_and_rune_window_share_the_workspace_control_register() {
    let workspace = tempfile::tempdir().expect("workspace");
    let path = workspace.path().to_string_lossy().into_owned();
    let mut desktop = Desktop::with_core(core());
    desktop.control_takeover(&path);

    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "labels_save",
            "arguments": { "workspace": path, "labels": [] }
        }
    });
    let text = format!("{call}\n");
    let mut output = Vec::new();
    lisca_control::serve_stdio(&desktop.control.host, text.as_bytes(), &mut output)
        .expect("serve stdio");

    let response: serde_json::Value = serde_json::from_slice(&output).expect("JSON-RPC response");
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(response["result"]["structuredContent"]["status"], 409);
    assert_eq!(
        response["result"]["structuredContent"]["code"],
        "control_with_user"
    );
}

#[test]
fn an_agent_call_is_rejected_when_the_user_owns_control() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let path = workspace.to_string_lossy().into_owned();
    let desktop = Desktop::with_core(core());
    let control = desktop
        .control
        .runtime()
        .control()
        .expect("control")
        .clone();
    control.takeover(&path);
    let failure = desktop
        .control
        .host
        .call_tool(
            lisca_control::Actor::Agent,
            Some("MCP probe"),
            "labels_save",
            serde_json::json!({ "workspace": path, "labels": [] }),
        )
        .expect_err("agent rejected");
    assert_eq!(failure.status, 409);
    assert_eq!(failure.code, "control_with_user");
}

#[test]
fn shell_presents_pages_drawers_and_dialogs_on_the_first_frame() {
    let mut rt = runtime(Desktop::with_core(core()));
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.016);

    let element = |rt: &Runtime<Desktop>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(key))
    };
    let assay_y = element(&rt, "nav-assay").unwrap().rect[1];
    let align_y = element(&rt, "nav-align").unwrap().rect[1];
    let selection = element(&rt, "workflow-selection-window").unwrap();
    assert_eq!(selection.rect[1], assay_y);
    assert!(align_y > assay_y);
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('3'),
        mods: command_mods(),
    });
    rt.frame(0.016);
    let align = element(&rt, "align-page").expect("Align appeared on the first frame");
    assert_eq!(align.opacity, 1.0);
    assert_eq!(align.rect, align.target);
    assert!(element(&rt, "assay-page").is_none());

    // The fixed workflow list stays put; only the selection window follows the active step.
    for _ in 0..8 {
        rt.frame(0.016);
    }
    assert_eq!(element(&rt, "nav-assay").unwrap().rect[1], assay_y);
    assert_eq!(element(&rt, "nav-align").unwrap().rect[1], align_y);
    let moving_selection = element(&rt, "workflow-selection-window").unwrap();
    assert_eq!(moving_selection.rect[1], align_y);
    assert_eq!(moving_selection.fill, selection.fill);

    tap(&mut rt, "header-help");
    assert_eq!(element(&rt, "quick-guide").unwrap().opacity, 1.0);
    rt.key(rune::Key::Escape.into());
    rt.frame(0.016);
    assert!(element(&rt, "shell-dialog-scrim").is_none());
    assert_eq!(rt.presented_focus_key(), Some("header-help"));

    rt.set_viewport((960.0, 760.0), 1.5);
    rt.frame(0.016);
    rt.frame(0.016);
    tap(&mut rt, "open-workflow-rail");
    let drawer = element(&rt, "workflow-rail").expect("open drawer");
    assert_eq!(drawer.opacity, 1.0);
    assert_eq!(drawer.rect, drawer.target);
    rt.key(rune::Key::Escape.into());
    rt.frame(0.016);
    assert!(element(&rt, "rail-overlay").is_none());

    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.set_system_reduced_motion(true);
    rt.frame(0.016);
    rt.frame(0.016);
    command_key(&mut rt, rune::Key::Command('1'));
    assert_eq!(element(&rt, "nav-assay").unwrap().rect[1], assay_y);
    assert_eq!(
        element(&rt, "workflow-selection-window").unwrap().rect[1],
        assay_y
    );
}

#[test]
fn quick_guide_matches_studio_layout_and_restores_keyboard_focus() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Analysis);
    let mut rt = runtime(desktop);
    rt.set_viewport((1440.0, 900.0), 1.5);
    rt.frame(0.0);
    rt.frame(0.3);
    tap(&mut rt, "header-help");

    let [x, y, width, height] = bounds(&rt, "quick-guide");
    assert_eq!((x, width), (460.0, 520.0));
    assert!(
        (500.0..=760.0).contains(&height) && (y - (900.0 - height) / 2.0).abs() <= 2.0,
        "unexpected quick-guide bounds: y={y}, height={height}"
    );
    let first = bounds(&rt, "guide-shortcut-0");
    let second = bounds(&rt, "guide-shortcut-1");
    assert_eq!(first[1], second[1]);
    assert!(first[0] + first[2] < second[0]);
    let text: Vec<_> = rt.elements().into_iter().filter_map(|el| el.text).collect();
    assert!(text.contains(&crate::ui::command_hint("T")));
    assert!(text.contains(&"Select result view".to_owned()));

    let focused = |rt: &Runtime<Desktop>| {
        rt.elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key)
    };
    assert_eq!(focused(&rt).as_deref(), Some("close-shell-dialog"));
    let close_focus_visible = |rt: &Runtime<Desktop>| {
        rt.elements()
            .into_iter()
            .any(|el| el.key.as_deref() == Some("close-shell-dialog") && el.focus_visible)
    };
    assert!(!close_focus_visible(&rt));
    command_key(&mut rt, rune::Key::Command('3'));
    assert_eq!(rt.state.route(), Route::Analysis);
    for key in [
        "guide-body",
        "guide-manual",
        "guide-done",
        "close-shell-dialog",
    ] {
        rt.key(rune::Key::Tab.into());
        rt.frame(0.4);
        assert_eq!(focused(&rt).as_deref(), Some(key));
    }
    rt.key(rune::Key::Escape.into());
    rt.frame(0.5);
    assert!(rt.find("quick-guide").is_none());
    assert_eq!(focused(&rt).as_deref(), Some("header-help"));

    rt.key(rune::Key::Enter.into());
    rt.frame(0.6);
    assert!(rt.find("quick-guide").is_some());
    assert!(close_focus_visible(&rt));
    for _ in 0..3 {
        rt.key(rune::Key::Tab.into());
        rt.frame(0.7);
    }
    assert_eq!(focused(&rt).as_deref(), Some("guide-done"));
    rt.key(rune::Key::Enter.into());
    rt.frame(0.8);
    assert!(rt.find("quick-guide").is_none());
    assert_eq!(focused(&rt).as_deref(), Some("header-help"));
}

#[test]
fn quick_guide_scrolls_at_narrow_sizes_with_the_footer_pinned() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Align);
    let mut rt = runtime(desktop);
    let height = 540.0;
    rt.set_viewport((520.0, height), 1.5);
    rt.frame(0.0);
    rt.frame(0.3);
    tap(&mut rt, "header-help");

    let header = bounds(&rt, "guide-header");
    let footer = bounds(&rt, "guide-footer");
    assert!(footer[1] + footer[3] < height);
    let first = bounds(&rt, "guide-shortcut-0");
    let second = bounds(&rt, "guide-shortcut-1");
    assert_eq!(first[0], second[0]);
    assert!(first[1] + first[3] < second[1]);
    let last = bounds(&rt, "guide-shortcut-7");
    assert!(last[1] >= footer[1]);

    let [x, y, width, height] = bounds(&rt, "guide-body");
    rt.wheel_xy(x + width / 2.0, y + height / 2.0, 0.0, -960.0);
    rt.frame(0.4);
    rt.frame(1.0);
    let last = bounds(&rt, "guide-shortcut-7");
    assert!(
        last[1] + last[3] <= footer[1],
        "last shortcut {last:?}, body {:?}, footer {footer:?}",
        bounds(&rt, "guide-body")
    );
    assert_eq!(bounds(&rt, "guide-header"), header);
    assert_eq!(bounds(&rt, "guide-footer"), footer);
    tap(&mut rt, "guide-done");
    assert!(rt.find("quick-guide").is_none());
}

#[test]
fn inference_provider_config_reports_health_and_never_keeps_the_key() {
    let mut desktop = Desktop::with_core(core());
    desktop.set_inference_provider(lisca_native::runtime::InferenceProviderV1::OpenRouter);
    desktop.inference_settings.api_key = TextEdit::new("sk-or-v1-this-must-not-escape");
    desktop.save_inference();
    pump_desktop_until(
        &mut desktop,
        |d| d.inference_settings.health.is_some() && !d.inference_settings.saving,
        "inference configure",
    );
    let health = desktop.inference_settings.health.as_ref().expect("health");
    assert_eq!(
        health.provider,
        lisca_native::runtime::InferenceProviderV1::OpenRouter
    );
    assert!(health.configured);
    assert!(desktop.inference_settings.api_key.text.is_empty());
    bind_settings_screen_has_no_secret(desktop, "sk-or-v1-this-must-not-escape");

    let mut desktop = Desktop::with_core(core());
    desktop.set_inference_provider(lisca_native::runtime::InferenceProviderV1::Ollama);
    desktop.save_inference();
    pump_desktop_until(
        &mut desktop,
        |d| d.inference_settings.health.is_some() && !d.inference_settings.saving,
        "ollama configure",
    );
    assert_eq!(
        desktop
            .inference_settings
            .health
            .as_ref()
            .expect("health")
            .provider,
        lisca_native::runtime::InferenceProviderV1::Ollama
    );
    assert!(desktop.inference_settings.api_key.text.is_empty());
}

fn bind_settings_screen_has_no_secret(desktop: Desktop, secret: &str) {
    let mut runtime = runtime(desktop);
    runtime.update(|s, _| s.select_route(Route::Settings));
    pump_until(
        &mut runtime,
        |s| s.inference_settings.health.is_some(),
        "settings health",
    );
    runtime.frame(0.0);
    assert!(runtime.find("settings-page").is_some());
    assert!(runtime.find("control-card").is_some());
    assert!(runtime.find("inference-card").is_none());
    assert!(runtime.find("update-card").is_some());
    assert!(runtime.find("mcp-card").is_some());
    let visible = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!visible.contains(secret), "secret leaked into UI text");
    assert!(
        !visible.contains(lisca_updater::PUBLIC_KEY),
        "updater trust anchor leaked into UI text"
    );
}

#[test]
fn settings_screen_renders_with_control_and_inference_sections() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Settings);
    let mut runtime = runtime(desktop);
    runtime.frame(0.0);
    assert!(runtime.find("settings-page").is_some());
    assert!(runtime.find("control-card").is_some());
    assert!(runtime.find("inference-card").is_none());
    assert!(runtime.find("update-card").is_some());
    assert!(runtime.find("mcp-card").is_some());
}

#[test]
fn settings_scroll_brings_the_mcp_copy_button_into_view() {
    let mut desktop = Desktop::with_core(core());
    desktop.select_route(Route::Settings);
    let mut runtime = runtime(desktop);
    let height = 420.0;
    runtime.set_viewport((crate::WINDOW_SIZE.0, height), 2.0);
    runtime.frame(0.0);
    runtime.frame(0.05);
    let (_, copy_y) = runtime.find("mcp-copy").expect("MCP copy button");
    assert!(
        copy_y >= height,
        "fixture should require scrolling: {copy_y}"
    );

    let [x, y, w, h] = bounds(&runtime, "settings-page");
    let page_before = bounds(&runtime, "settings-page");
    let sheet_before = bounds(&runtime, "content");
    let (x, y) = (x + w / 2.0, y + h.min(height - y) / 2.0);
    runtime.wheel_xy(x, y, 0.0, -960.0);
    runtime.frame(0.1);
    runtime.frame(1.0);

    let (_, copy_y) = runtime.find("mcp-copy").expect("scrolled MCP copy button");
    assert!(
        copy_y < height,
        "scroll should expose MCP copy: {copy_y}; page {page_before:?}; paper {sheet_before:?}"
    );
}

#[test]
fn settings_shows_an_available_update_with_an_explicit_install_control() {
    let mut desktop = Desktop::with_core(core());
    let candidate = lisca_updater::UpdateCandidate {
        target: lisca_updater::Target::DarwinAarch64,
        version: semver::Version::new(0, 6, 2),
        notes: "Verified fixture notes".to_string(),
        pub_date: Some("2026-12-04T00:00:00Z".to_string()),
        signature: "fixture-signature-not-rendered".to_string(),
        url: "https://fixtures.invalid/LiSCA.app.tar.gz".to_string(),
    };
    let mut updates = crate::updater::UpdateState::disabled();
    updates.current_version = "0.6.1".to_string();
    updates.error = None;
    updates.install_supported = true;
    updates.outcome = Some(lisca_updater::CheckOutcome::Available(candidate.clone()));
    updates.candidate = Some(candidate);
    desktop.updates = updates;
    desktop.select_route(Route::Settings);
    let mut runtime = runtime(desktop);
    runtime.frame(0.0);
    assert!(runtime.find("update-install").is_some());
    let visible = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(visible.contains("Verified fixture notes"), "{visible}");
    assert!(
        !visible.contains("fixture-signature-not-rendered"),
        "{visible}"
    );
    assert!(!visible.contains("fixtures.invalid"), "{visible}");
}

mod acquisition;
