//! The LiSCA native shell, built directly on Rune.
//!
//! This is the first vertical slice of the pure-Rust desktop path: one native window titled
//! LiSCA whose state is filled by a real `lisca-native` operation. It is not the full desktop
//! migration; the Tauri app in `apps/desktop/src-tauri` keeps shipping unchanged.

#![forbid(unsafe_code)]

mod native;

use std::path::PathBuf;

use rune::tok::{self, radius, type_};
use rune::{col, row, text, AppSpec, Cx, El};

/// The native window's title: LiSCA's product identity.
pub const TITLE: &str = "LiSCA";
/// The window's initial size, in points.
pub const WINDOW_SIZE: (f32, f32) = (900.0, 600.0);

/// What the window shows about the workspace it opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceReport {
    /// The `assay.json` assay type, or why it could not be read.
    pub assay: String,
    /// Why `assay.json` was only partly readable, when the core says so.
    pub assay_error: Option<String>,
    /// The furthest stage the workspace has data for (`source`, `assay`, `aligned`, ...).
    pub stage: String,
    /// Sample rows in `assay.json`.
    pub samples: usize,
    /// Positions with ROI crops.
    pub positions: usize,
    /// ROI boxes saved by alignment (zero before alignment).
    pub rois: u32,
    /// One line of detail from the core: the image source, or an assay error.
    pub detail: String,
}

/// The window's state: the workspace it was asked to open and what the core said about it.
#[derive(Debug, Default)]
pub struct State {
    pub workspace: Option<PathBuf>,
    pub report: Option<WorkspaceReport>,
    pub error: Option<String>,
    /// Counts refreshes so a test can prove the button ran a fresh core operation.
    pub refreshes: u32,
}

impl State {
    /// Opens `workspace` through the native core, keeping the path for refresh.
    pub fn open(workspace: Option<PathBuf>) -> Self {
        let mut state = State {
            workspace,
            ..State::default()
        };
        state.refresh();
        state
    }

    /// Opens the workspace named by `LISCA_WORKSPACE`, if one is set.
    pub fn from_env() -> Self {
        Self::open(std::env::var_os("LISCA_WORKSPACE").map(PathBuf::from))
    }

    /// Asks the native core for the workspace summary again.
    pub fn refresh(&mut self) {
        self.refreshes += 1;
        let Some(workspace) = self.workspace.as_deref() else {
            self.report = None;
            self.error = Some("Open a LiSCA workspace with LISCA_WORKSPACE=<folder>.".to_string());
            return;
        };
        match native::workspace_report(workspace) {
            Ok(report) => {
                self.report = Some(report);
                self.error = None;
            }
            Err(error) => {
                self.report = None;
                self.error = Some(error);
            }
        }
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let identity = col()
        .key("identity")
        .gap(2.0)
        .child(text(TITLE).key("title").font(type_::TITLE).color(t.text))
        .child(
            text("Live-cell single-cell analysis")
                .key("subtitle")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );

    let body = match (&s.report, &s.error) {
        (_, Some(error)) => text(error.clone())
            .key("status")
            .font(type_::BODY)
            .color(t.text_secondary),
        (Some(report), None) => {
            let workspace = s
                .workspace
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let rows = [
                ("Workspace", workspace),
                ("Assay", report.assay.clone()),
                ("Stage", report.stage.clone()),
                ("Samples", report.samples.to_string()),
                ("ROI positions", report.positions.to_string()),
                ("ROIs", report.rois.to_string()),
                ("Source / detail", report.detail.clone()),
            ];
            let mut details = col().key("details").gap(8.0);
            for (label, value) in rows {
                details = details.child(
                    row()
                        .gap(12.0)
                        .w_full()
                        .child(
                            text(label)
                                .font(type_::LABEL)
                                .color(t.text_secondary)
                                .w(110.0),
                        )
                        .child(text(value).font(type_::BODY).color(t.text).grow(1.0)),
                );
            }
            details
        }
        (None, None) => text("Reading workspace…")
            .key("status")
            .font(type_::BODY)
            .color(t.text_secondary),
    };

    let refresh = text("Refresh")
        .key("refresh")
        .font(type_::LABEL)
        .color(tok::accent(0, true))
        .on_press(|s: &mut State| s.refresh());

    col()
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(20.0)
        .fill(t.bg)
        .child(identity)
        .child(
            col()
                .key("panel")
                .w_full()
                .grow(1.0)
                .gap(12.0)
                .padding(16.0)
                .radius(radius::LG)
                .fill(t.card)
                .child(body),
        )
        .child(row().w_full().justify_end().child(refresh))
}

/// Opens the LiSCA native window.
pub fn run() {
    rune::run(AppSpec::<State> {
        ..AppSpec::new(TITLE, WINDOW_SIZE, State::from_env, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime(state: State) -> Runtime<State> {
        Runtime::new(
            state,
            view,
            WINDOW_SIZE,
            Env {
                system_dark: true,
                scale: 2.0,
            },
        )
    }

    #[test]
    fn the_window_names_lisca_and_shows_what_the_core_returned() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("assay.json"),
            r#"{"type":"transfection","imageSource":"source.nd2"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(temp.path().join("bbox")).unwrap();
        std::fs::write(
            temp.path().join("bbox/Pos0.csv"),
            "roi,x,y,w,h\n0,10,20,30,40\n1,50,60,70,80\n",
        )
        .unwrap();

        let state = State::open(Some(temp.path().to_path_buf()));
        let report = state
            .report
            .as_ref()
            .expect("the core answers for a real workspace");
        assert_eq!(report.assay, "transfection");
        assert_eq!(report.stage, "aligned");
        assert_eq!(report.rois, 2, "the core counts the saved ROI boxes");

        let mut rt = runtime(state);
        rt.frame(0.0);
        // The window draws the LiSCA identity and the core's answer.
        assert!(rt.find("title").is_some(), "the identity is in the tree");
        assert!(
            rt.find("refresh").is_some(),
            "the refresh control is in the tree"
        );
    }

    #[test]
    fn partial_assay_keeps_its_preview_and_shows_the_error() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("assay.json"),
            r#"{"type":"transfection","samples":"not-a-list"}"#,
        )
        .unwrap();

        let state = State::open(Some(temp.path().to_path_buf()));
        let report = state
            .report
            .as_ref()
            .expect("the core still previews a partial assay");
        assert_eq!(report.assay, "transfection");
        assert_eq!(report.samples, 0);
        let error = report
            .assay_error
            .as_deref()
            .expect("the partial read keeps the error");
        assert!(error.contains("partial assay.json"), "{error}");
        assert!(
            report.detail.contains("partial assay.json"),
            "the visible detail keeps the error: {}",
            report.detail
        );

        let mut rt = runtime(state);
        rt.frame(0.0);
        let visible = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(visible.contains("transfection"), "{visible}");
        assert!(visible.contains("partial assay.json"), "{visible}");
    }

    #[test]
    fn refresh_asks_the_core_again() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("assay.json"), r#"{"type":"transfection"}"#).unwrap();

        let mut rt = runtime(State::open(Some(temp.path().to_path_buf())));
        rt.frame(0.0);
        let before = rt.state.refreshes;
        let (x, y) = rt.find("refresh").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.refreshes, before + 1);
    }
}
