//! Stage help shown from the shared LiSCA chrome.

use rune::{col, el, row, text, El, Icon, ScrollSpec, TextStyle};

use super::{Desktop, Route, WINDOW_SIZE};
use crate::ui::{self, Paint};

const MANUAL: &str = "https://keejkrej.github.io/lisca/";
const TOPIC_LABEL: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0).tracking(1.65);
const TITLE: TextStyle = TextStyle::new(18.0, 600.0).lh(28.0);
const LEAD: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
const STEP_TITLE: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
const STEP_BODY: TextStyle = TextStyle::new(12.0, 400.0).lh(19.5);
const STEP_NUMBER: TextStyle = TextStyle::new(12.0, 600.0).lh(18.0);
const KEYCAP: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0);

// Matches the Phosphor arrow-square-out path used by the web guide.
static EXTERNAL_LINK: Icon = Icon {
    name: "arrow-square-out",
    view: 256.0,
    body: r#"<path d="M224,104a8,8,0,0,1-16,0V59.32l-66.33,66.34a8,8,0,0,1-11.32-11.32L196.68,48H152a8,8,0,0,1,0-16h64a8,8,0,0,1,8,8Zm-40,24a8,8,0,0,0-8,8v72H48V80h72a8,8,0,0,0,0-16H48A16,16,0,0,0,32,80V208a16,16,0,0,0,16,16H176a16,16,0,0,0,16-16V136A8,8,0,0,0,184,128Z"/>"#,
};

struct Topic {
    eyebrow: &'static str,
    title: &'static str,
    lead: &'static str,
    steps: &'static [(&'static str, &'static str)],
    shortcuts: &'static [(&'static str, Keys)],
}

#[derive(Clone, Copy)]
enum Keys {
    Command(&'static str),
    Plain(&'static str),
}

use Keys::{Command, Plain};

const SWITCH: (&str, Keys) = ("Switch LiSCA step", Command("1–5"));
const EXPERT: (&str, Keys) = ("Toggle Basic / Expert", Command("E"));
const TASKS: (&str, Keys) = ("Open task center", Command("T"));
const FRAME: (&str, Keys) = ("Previous / next frame", Plain("←/→  [/]  ,/."));

fn topic(route: Route) -> Topic {
    match route {
        Route::Assay => Topic {
            eyebrow: "Step 01 · Assay",
            title: "Choose an assay",
            lead: "Select the single-cell workflow that matches your acquisition and open or create a workspace.",
            steps: &[
                ("Pick the assay module", "Choose Transfection, Killing (death reporter or engagement), or LNP binding. Each module preconfigures required channels and downstream plots."),
                ("Create or resume a workspace", "Choose New to start a Metadata draft, or Open to resume a workspace containing assay.json."),
                ("Continue to Metadata", "Link the source, choose an output folder and map channels and samples. Save writes assay.json in the workspace root."),
            ],
            shortcuts: &[
                ("Open workspace", Command("O")),
                ("New workspace", Command("N")),
                SWITCH,
                EXPERT,
            ],
        },
        Route::Metadata => Topic {
            eyebrow: "Step 02 · Metadata",
            title: "Link source & map conditions",
            lead: "Read microscope metadata from ND2, CZI, or a templated image folder without duplicating raw movie bytes.",
            steps: &[
                ("Attach the raw acquisition", "Select an ND2, CZI, or image folder. For folders, {p}/{t}/{c}/{z} tokens accept any digit length (Pos1 and Pos001 both match Pos{p})."),
                ("Assign channels & output folder", "Set the Segmentation channel (phase contrast/brightfield for cell masks) and Signal channel (fluorescence/particles), plus interval and Output folder."),
                ("Group positions & save", "Pick detected positions per sample using their NIS/ZEN or folder labels. Click Save, then select Align in the left sidebar."),
            ],
            shortcuts: &[
                ("Save metadata", Command("S")),
                SWITCH,
                ("Previous / next step", Command("↑/↓")),
                EXPERT,
            ],
        },
        Route::Align => Topic {
            eyebrow: "Step 03 · Align & Crop",
            title: "Register the micropattern grid",
            lead: "Fit the lattice to each position, exclude empty or multi-cell islands, and crop single-cell ROI stacks.",
            steps: &[
                ("Auto-detect or refine the grid", "Use Square for an orthogonal grid, including unequal spacing, or Hex for a staggered grid. Run Auto-detect on the pattern channel. Expert mode (Ctrl/⌘ E) adds Position, Z, Geometry and Drift."),
                ("Exclude empty & multi-cell spots", "Use Edge exclude, Log-std exclude, or Edit clicks to drop empty, debris, or multi-cell islands. Segmentation does not split two cells on one spot."),
                ("Contrast & crop ROIs", "Images load raw. Adjusting Contrast locks it across frames and never affects fluorescence calculations. Save each position, then run Crop. Finished positions are kept if one fails."),
            ],
            shortcuts: &[
                FRAME,
                ("Previous / next position", Command("←/→")),
                ("Save current position", Command("S")),
                ("Crop positions", Command("C")),
                ("Pan / Rotate / Spacing / Pattern / Magnifier", Plain("1–5")),
                ("Zoom in / out, fit", Plain("+/−  0")),
                SWITCH,
                EXPERT,
            ],
        },
        Route::Annotate => Topic {
            eyebrow: "Step 04 · Annotate",
            title: "Inspect crops & optional labels",
            lead: "Annotate is optional for fluorescence assays—you do not need to label cells before Analysis, and it is separate from Metadata's automatic Otsu cell segmentation.",
            steps: &[
                ("Classification (whole ROI)", "Click a label button to tag the entire ROI frame—no painting on the image is required."),
                ("Segmentation (cell pixels)", "Switch to Segmentation mode to paint only the cell pixels with Brush or Smart points for manual ground-truth masks."),
                ("Save and analyze", "Save stores the current labels and masks. Press Analyze to start the assay. You can run it without adding labels."),
            ],
            shortcuts: &[
                FRAME,
                ("Previous / next ROI", Command("←/→")),
                ("Brush / Lasso / Smart / Erase / Magnifier", Plain("1–5")),
                ("Select or toggle label", Plain("Shift+1–9")),
                ("Save current ROI", Command("S")),
                ("Analyze", Command("A")),
                TASKS,
            ],
        },
        Route::Analysis => Topic {
            eyebrow: "Step 05 · Analysis",
            title: "Quantify traces & inspect figures",
            lead: "Start the run with Analyze in Annotate. Check progress in Tasks, review the finished figures here and use Save PDF to export the plots.",
            steps: &[
                ("Raw-data quantification", "Analysis always uses raw pixel intensities (viewer contrast never affects numbers). Background is the median outside the Otsu cell mask, or 10th-percentile crop for Skip segmentation and PI death reporter."),
                ("Read summaries & inspect outliers", "Summary plots show the 25th–75th percentile IQR as a shaded band, solid median, and dashed mean. Compare conditions across result tabs."),
                ("Inspect workspace outputs", "All figures, CSV/XLSX workbooks, and raw per-ROI TIFF stacks are written under roi/, analysis/, and results/ in your output folder."),
            ],
            shortcuts: &[TASKS, SWITCH, ("Select result view", Plain("1–9"))],
        },
        Route::Tasks => Topic {
            eyebrow: "Task Center",
            title: "Track background work",
            lead: "Click a task to expand its per-position steps, retry failed positions, or dismiss finished and partially completed tasks.",
            steps: &[],
            shortcuts: &[SWITCH],
        },
        Route::Settings => Topic {
            eyebrow: "Settings",
            title: "Configure LiSCA",
            lead: "Configure startup updates and local agent access.",
            steps: &[],
            shortcuts: &[SWITCH],
        },
    }
}

fn close(s: &mut Desktop) {
    s.shell.dialog = None;
}

pub(super) fn panel(s: &Desktop, p: Paint) -> El {
    let topic = topic(s.route());
    let viewport_height = if s.shell.viewport_height > 0.0 {
        s.shell.viewport_height
    } else {
        WINDOW_SIZE.1
    };
    col()
        .key("quick-guide")
        .w_frac(0.94)
        .max_w(520.0)
        .max_h(viewport_height * 0.92)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .padding(1.0)
        .role("dialog")
        .label("Quick guide")
        .modal(true, close)
        .focus_return("header-help")
        .child(header(p, &topic))
        .child(body(p, &topic))
        .child(footer(p))
}

fn header(p: Paint, topic: &Topic) -> El {
    row()
        .key("guide-header")
        .w_full()
        .items_start()
        .px(20.0)
        .py(16.0)
        .gap(16.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.t.separator)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(eyebrow(p, topic.eyebrow))
                .child(
                    text(topic.title)
                        .key("guide-title")
                        .font(TITLE)
                        .color(p.t.text)
                        .wrap()
                        .role("heading"),
                )
                .child(text(topic.lead).font(LEAD).color(p.t.text_secondary).wrap()),
        )
        .child(
            ui::top_icon(p, "close-shell-dialog", "×", "Close quick guide")
                .focusable(true)
                .press_on_return()
                .autofocus()
                .on_press(close),
        )
}

fn eyebrow(p: Paint, value: &str) -> El {
    text(value.to_uppercase())
        .font(TOPIC_LABEL)
        .color(p.t.text_secondary)
}

fn body(p: Paint, topic: &Topic) -> El {
    let mut content = col().w_full().padding(20.0).gap(20.0);
    if !topic.steps.is_empty() {
        let mut steps = col().w_full().gap(12.0);
        for (index, (title, description)) in topic.steps.iter().enumerate() {
            steps = steps.child(step(p, index + 1, title, description));
        }
        content = content.child(steps);
    }
    let mut grid = el().w_full().auto_fill_columns(228.0).gap(8.0);
    for (index, (label, keys)) in topic.shortcuts.iter().enumerate() {
        grid = grid.child(shortcut(p, index, label, *keys));
    }
    content = content.child(
        col()
            .w_full()
            .gap(8.0)
            .child(eyebrow(p, "Keyboard shortcuts"))
            .child(grid),
    );
    col()
        .key("guide-body")
        .w_full()
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec::default())
        .focusable(true)
        .role("region")
        .label("Quick guide content")
        .child(content)
}

fn step(p: Paint, index: usize, title: &str, description: &str) -> El {
    row()
        .key(format!("guide-step-{index}"))
        .w_full()
        .min_h(88.0)
        .items_start()
        .px(13.0)
        .py(12.0)
        .gap(12.0)
        .fill(p.t.control_track.alpha(0.2))
        .border(1.0, p.t.card_border)
        .child(
            text(format!("{index:02}"))
                .w(32.0)
                .font(STEP_NUMBER)
                .color(p.t.text_secondary),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title).font(STEP_TITLE).color(p.t.text).wrap())
                .child(
                    text(description)
                        .font(STEP_BODY)
                        .color(p.t.text_secondary)
                        .wrap(),
                ),
        )
}

fn shortcut(p: Paint, index: usize, label: &str, keys: Keys) -> El {
    let keys = match keys {
        Command(keys) => ui::command_hint(keys),
        Plain(keys) => keys.to_owned(),
    };
    row()
        .key(format!("guide-shortcut-{index}"))
        .min_h(32.0)
        .items_center()
        .justify_between()
        .px(10.0)
        .py(5.0)
        .gap(8.0)
        .border(1.0, p.t.card_border)
        .child(
            text(label)
                .font(ui::CONTROL)
                .color(p.t.text_secondary)
                .shrink()
                .wrap(),
        )
        .child(
            text(keys)
                .font(KEYCAP)
                .color(p.t.text)
                .fill(p.t.control_track)
                .px(6.0)
                .py(2.0),
        )
}

fn footer(p: Paint) -> El {
    row()
        .key("guide-footer")
        .w_full()
        .items_center()
        .justify_between()
        .px(20.0)
        .py(13.0)
        .gap(12.0)
        .fill(p.t.control_track.alpha(0.2))
        .border_sides([1.0, 0.0, 0.0, 0.0], p.t.separator)
        .child(
            row()
                .key("guide-manual")
                .h(28.0)
                .items_center()
                .gap(6.0)
                .hover_fill(p.t.control_track)
                .role("link")
                .label("Open full manual")
                .focusable(true)
                .press_on_return()
                .on_press_tx(|_: &mut Desktop, tx| {
                    let _ = tx.open_url(MANUAL);
                })
                .child(
                    text("Open full manual")
                        .font(ui::CONTROL)
                        .color(p.t.text)
                        .inert(),
                )
                .child(rune::icon(&EXTERNAL_LINK, 14.0).color(p.t.text).inert()),
        )
        .child(
            ui::button(p, "guide-done", "Done", true, false)
                .label("Done")
                .focusable(true)
                .press_on_return()
                .on_press(close),
        )
}
