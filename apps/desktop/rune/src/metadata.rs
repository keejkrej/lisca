//! Metadata: read, edit, validate, and save the workspace's complete
//! `assay.json`.
//!
//! The form edits individual fields of the canonical document. Validation and
//! publication still go through the native core, and fields outside the form
//! survive both structured edits and the advanced JSON editor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rune::tok::{space, type_};
use rune::{col, row, text, text_input, Align, Color, El, ScrollSpec, TextEdit, TextStyle};
use serde_json::{json, Value};

use lisca::analysis::position_index::{
    migrate_stored_positions, parse_positions, PositionCatalog, SourceKind, POSITION_INDEX_VERSION,
};
use lisca_native::{
    AssayDocumentV2, NativeError, SaveAssayResultV2, SourceDescriptorV1, SourceSummaryV1,
};

use crate::ui::{self, Paint};
use crate::workspace::AssayChoice;

const SUBFOLDER_TEMPLATE: &str = "Pos{p}";
const FILENAME_TEMPLATE: &str = "img_channel{c}_position{p}_time{t}_z{z}.png";
const PAGE_TITLE: TextStyle = TextStyle::new(24.0, 600.0).lh(32.0).tracking(-0.48);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Name,
    Source,
    Subfolder,
    Filename,
    Interval,
    Segmentation,
    Signal,
    SpotThreshold,
    DetectionBox,
    PiIntensityThreshold,
    SampleName(usize),
    Positions(usize),
}

impl Field {
    fn key(self) -> String {
        match self {
            Self::Name => "metadata-name".into(),
            Self::Source => "metadata-source".into(),
            Self::Subfolder => "metadata-source-subfolder".into(),
            Self::Filename => "metadata-source-filename".into(),
            Self::Interval => "metadata-interval".into(),
            Self::Segmentation => "metadata-segmentation-channel".into(),
            Self::Signal => "metadata-signal-channels".into(),
            Self::SpotThreshold => "metadata-spot-threshold".into(),
            Self::DetectionBox => "metadata-detection-box".into(),
            Self::PiIntensityThreshold => "metadata-pi-intensity-threshold".into(),
            Self::SampleName(index) => format!("metadata-sample-{index}-name"),
            Self::Positions(index) => format!("metadata-sample-{index}-positions"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Name | Self::SampleName(_) => "Name",
            Self::Source => "Source",
            Self::Subfolder => "Position folder template",
            Self::Filename => "Frame filename template",
            Self::Interval => "Interval",
            Self::Segmentation => "Segmentation channel",
            Self::Signal => "Signal channels",
            Self::SpotThreshold => "Spot threshold",
            Self::DetectionBox => "Detection box",
            Self::PiIntensityThreshold => "PI intensity threshold",
            Self::Positions(_) => "Positions",
        }
    }
}

struct MetadataForm {
    document: Value,
    fields: BTreeMap<Field, TextEdit>,
    errors: BTreeMap<Field, &'static str>,
}

fn field_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Array(values) => values
            .iter()
            .filter_map(Value::as_u64)
            .map(|number| number.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

impl MetadataForm {
    fn parse(text: &str) -> Option<Self> {
        let document: Value = serde_json::from_str(text).ok()?;
        // Keep malformed documents available in JSON mode. The structured
        // editor only modifies fields with a recognizable container shape.
        document["type"].as_str()?;
        document["data"].as_object()?;
        document["workspace"].as_object()?;
        document["interval"].as_object()?;
        let samples = document["samples"].as_array()?;
        if !samples.iter().all(Value::is_object)
            || (!document["analysis"].is_object() && !document["analysis"].is_null())
            || (!document["analysis"]["channels"].is_object()
                && !document["analysis"]["channels"].is_null())
        {
            return None;
        }
        let mut fields = BTreeMap::new();
        for (field, value) in [
            (Field::Name, &document["name"]),
            (Field::Source, &document["data"]["path"]),
            (Field::Subfolder, &document["data"]["template"]["subfolder"]),
            (Field::Filename, &document["data"]["template"]["filename"]),
            (Field::Interval, &document["interval"]["value"]),
            (
                Field::Segmentation,
                &document["analysis"]["channels"]["segmentation"],
            ),
            (Field::Signal, &document["analysis"]["channels"]["signal"]),
            (Field::SpotThreshold, &document["analysis"]["minGradient"]),
            (Field::DetectionBox, &document["analysis"]["boxSize"]),
            (
                Field::PiIntensityThreshold,
                &document["analysis"]["piIntensityThreshold"],
            ),
        ] {
            fields.insert(field, TextEdit::new(field_text(value)));
        }
        for (index, sample) in samples.iter().enumerate() {
            fields.insert(
                Field::SampleName(index),
                TextEdit::new(field_text(&sample["name"])),
            );
            fields.insert(
                Field::Positions(index),
                TextEdit::new(field_text(&sample["positions"])),
            );
        }
        Some(Self {
            document,
            fields,
            errors: BTreeMap::new(),
        })
    }

    fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        self.fields.get_mut(&field).expect("mounted metadata input")
    }

    fn source(&self) -> Option<SourceDescriptorV1> {
        let data = &self.document["data"];
        let path = data["path"].as_str()?.trim();
        if path.is_empty()
            || self.errors.contains_key(&Field::Filename)
            || self.errors.contains_key(&Field::Subfolder)
        {
            return None;
        }
        let path = path.to_string();
        match data["type"].as_str()? {
            "folder" => Some(SourceDescriptorV1::Folder {
                path,
                subfolder_template: data["template"]["subfolder"].as_str()?.into(),
                filename_template: data["template"]["filename"].as_str()?.into(),
            }),
            "nd2" => Some(SourceDescriptorV1::Nd2 { path }),
            "czi" => Some(SourceDescriptorV1::Czi { path }),
            _ => None,
        }
    }

    fn position_version(&self) -> Option<u32> {
        self.document["positionIndexVersion"]
            .as_u64()
            .map(|version| u32::try_from(version).unwrap_or(u32::MAX))
    }

    fn update(&mut self, field: Field) {
        match self.apply(field) {
            Ok(()) => {
                self.errors.remove(&field);
            }
            Err(message) => {
                self.errors.insert(field, message);
            }
        }
    }

    fn apply(&mut self, field: Field) -> Result<(), &'static str> {
        let text = self.fields[&field].text.trim();
        let doc = &mut self.document;
        match field {
            Field::Name => doc["name"] = json!(text),
            Field::Source => doc["data"]["path"] = json!(text),
            Field::Subfolder | Field::Filename => {
                if !doc["data"]["template"].is_object() && !doc["data"]["template"].is_null() {
                    return Err("Choose an image folder to repair this template.");
                }
                let key = if field == Field::Subfolder {
                    "subfolder"
                } else {
                    "filename"
                };
                doc["data"]["template"][key] = json!(text);
            }
            Field::Interval => {
                doc["interval"]["value"] = if text.is_empty() {
                    Value::Null
                } else {
                    json!(parse_number(text, false).ok_or("Enter a positive interval.")?)
                };
            }
            Field::Segmentation | Field::Signal => {
                let segment = self.fields[&Field::Segmentation].text.trim();
                let signal = self.fields[&Field::Signal].text.trim();
                if segment.is_empty() && signal.is_empty() {
                    if let Some(analysis) = doc.get_mut("analysis").and_then(Value::as_object_mut) {
                        analysis.remove("channels");
                    }
                    return Ok(());
                }
                let segment = segment
                    .parse::<u32>()
                    .map_err(|_| "Enter a segmentation channel index.")?;
                let signal = signal
                    .split(',')
                    .map(|part| part.trim().parse::<u32>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "Enter comma-separated signal channel indices.")?;
                doc["analysis"]["channels"]["segmentation"] = json!(segment);
                doc["analysis"]["channels"]["signal"] = json!(signal);
            }
            Field::SpotThreshold => {
                let value = if text.is_empty() {
                    50.0
                } else {
                    parse_number(text, true).ok_or("Enter a nonnegative spot threshold.")?
                };
                doc["analysis"]["minGradient"] = json!(value);
            }
            Field::DetectionBox => {
                let value = if text.is_empty() {
                    7
                } else {
                    text.parse::<u32>()
                        .ok()
                        .filter(|n| *n >= 3 && n % 2 == 1)
                        .ok_or("Enter an odd detection box size of at least 3 px.")?
                };
                doc["analysis"]["boxSize"] = json!(value);
            }
            Field::PiIntensityThreshold => {
                if text.is_empty() {
                    if let Some(analysis) = doc.get_mut("analysis").and_then(Value::as_object_mut) {
                        analysis.remove("piIntensityThreshold");
                    }
                } else {
                    let value = text
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite())
                        .ok_or("Enter a finite PI intensity threshold.")?;
                    doc["analysis"]["piIntensityThreshold"] = json!(value);
                }
            }
            Field::SampleName(index) => {
                let previous = doc["samples"][index]["name"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                if text.is_empty() {
                    return Err("Enter a sample name.");
                }
                if doc["samples"]
                    .as_array()
                    .expect("metadata samples")
                    .iter()
                    .enumerate()
                    .any(|(i, sample)| i != index && sample["name"].as_str() == Some(text))
                {
                    return Err("Sample names must be unique.");
                }
                if let Some(channels) = doc
                    .pointer_mut("/analysis/sampleChannels")
                    .and_then(Value::as_array_mut)
                {
                    for channels in channels {
                        if channels["sample"].as_str() == Some(previous.as_str()) {
                            channels["sample"] = json!(text);
                        }
                    }
                }
                doc["samples"][index]["name"] = json!(text);
            }
            Field::Positions(index) => doc["samples"][index]["positions"] = json!(text),
        }
        Ok(())
    }

    fn set_source(&mut self, source: &SourceDescriptorV1) {
        self.document["data"]["type"] = json!(source.kind());
        self.document["data"]["path"] = json!(source.path());
        self.field_mut(Field::Source)
            .replace_text(source.path().to_string());
        if let SourceDescriptorV1::Folder {
            subfolder_template,
            filename_template,
            ..
        } = source
        {
            if !self.document["data"]["template"].is_object() {
                self.document["data"]["template"] = json!({});
            }
            self.document["data"]["template"]["subfolder"] = json!(subfolder_template);
            self.document["data"]["template"]["filename"] = json!(filename_template);
            self.field_mut(Field::Subfolder)
                .replace_text(subfolder_template.clone());
            self.field_mut(Field::Filename)
                .replace_text(filename_template.clone());
            self.errors.remove(&Field::Subfolder);
            self.errors.remove(&Field::Filename);
        }
    }
}

fn parse_number(text: &str, allow_zero: bool) -> Option<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && (*value > 0.0 || (allow_zero && *value == 0.0)))
}

struct PositionInspection {
    token: u64,
    source: SourceDescriptorV1,
    result: Option<Result<PositionCatalog, String>>,
}

fn position_indices(
    sample: &Value,
    version: Option<u32>,
    catalog: &PositionCatalog,
) -> Result<BTreeSet<u32>, String> {
    let positions = sample["positions"]
        .as_str()
        .ok_or("Enter a position list.")?;
    // Bound range expansion by the available source indices and legacy folder IDs.
    let valid_values = catalog.ids.len() as u64
        * if version.is_none() && catalog.kind == SourceKind::Folder {
            2
        } else {
            1
        };
    for token in positions.split(',') {
        if let Some((start, end)) = token.split_once(':') {
            if let (Ok(start), Ok(end)) = (start.trim().parse::<u32>(), end.trim().parse::<u32>()) {
                if u64::from(end.saturating_sub(start)) >= valid_values {
                    return Err(format!(
                        "Range {} is outside the detected positions.",
                        token.trim()
                    ));
                }
            }
        }
    }
    let migrated = migrate_stored_positions(positions, version, catalog)?;
    Ok(parse_positions(&migrated)?.into_iter().collect())
}

#[derive(Default)]
pub struct MetadataState {
    pub document: Option<AssayDocumentV2>,
    pub draft: TextEdit,
    form: Option<MetadataForm>,
    show_json: bool,
    source_picker_open: bool,
    interval_picker_open: bool,
    inspection: Option<PositionInspection>,
    position_picker: Option<usize>,
    position_error: Option<String>,
    pub(crate) output_folder: Option<PathBuf>,
    pub dirty: bool,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub saved: Option<SaveAssayResultV2>,
    pub load_token: u64,
    pub save_token: u64,
    /// Monotonic edit counter and the revision/text captured when the current
    /// save was submitted. A late reply for the older snapshot must not mark a
    /// newer draft clean or overwrite it as the saved document.
    pub revision: u64,
    pub submitted_revision: u64,
    pub submitted_text: String,
}

impl MetadataState {
    pub fn reset(&mut self) {
        *self = Self::default();
        self.draft = TextEdit::new("");
    }

    pub(crate) fn prepare_draft(&mut self, assay: AssayChoice) {
        if self.document.is_some() || self.dirty || self.loading {
            return;
        }
        self.init_form(assay, Path::new(""));
    }

    fn init_form(&mut self, assay: AssayChoice, workspace: &Path) {
        let initial = json!({
            "type": assay.id(),
            "name": "",
            "data": {
                "type": "folder",
                "path": "",
                "template": { "subfolder": SUBFOLDER_TEMPLATE, "filename": FILENAME_TEMPLATE }
            },
            "workspace": { "path": workspace },
            "interval": { "value": null, "unit": "second" },
            "positionIndexVersion": POSITION_INDEX_VERSION,
            "samples": [],
        });
        let text = serde_json::to_string_pretty(&initial).expect("serialize initial assay");
        self.form = MetadataForm::parse(&text);
        self.show_json = false;
        self.draft = TextEdit::new(text);
    }

    pub(crate) fn choose_output(&mut self, path: PathBuf) {
        if self.saving || self.document.is_some() {
            return;
        }
        if let Some(form) = &mut self.form {
            form.document["workspace"]["path"] = json!(path);
            self.output_folder = Some(path);
            self.error = None;
            self.commit_form();
        }
    }

    pub fn accept_document(&mut self, token: u64, document: AssayDocumentV2) -> bool {
        if token != self.load_token {
            return false;
        }
        self.loading = false;
        self.error = None;
        self.draft = TextEdit::new(document.json.clone());
        self.dirty = false;
        self.revision = 0;
        self.submitted_revision = 0;
        self.submitted_text = document.json.clone();
        self.form = MetadataForm::parse(&document.json);
        self.show_json = self.form.is_none();
        self.source_picker_open = false;
        self.interval_picker_open = false;
        self.inspection = None;
        self.position_picker = None;
        self.position_error = None;
        self.output_folder = None;
        if document.json.is_empty() {
            let workspace = Path::new(&document.path)
                .parent()
                .unwrap_or_else(|| Path::new(""));
            self.init_form(AssayChoice::default(), workspace);
        }
        self.document = Some(document);
        true
    }

    pub fn accept_load_error(&mut self, token: u64, message: String) -> bool {
        if token != self.load_token {
            return false;
        }
        self.loading = false;
        self.error = Some(message);
        true
    }

    pub fn accept_saved(&mut self, token: u64, saved: SaveAssayResultV2) -> bool {
        if token != self.save_token {
            return false;
        }
        self.saving = false;
        self.error = None;
        self.output_folder = None;
        if self.document.is_none() {
            self.document = Some(AssayDocumentV2 {
                version: saved.version,
                path: saved.path.clone(),
                valid: true,
                errors: Vec::new(),
                summary: Some(saved.summary.clone()),
                json: self.submitted_text.clone(),
            });
        }
        if let Some(document) = &mut self.document {
            document.path = saved.path.clone();
            document.valid = true;
            document.errors.clear();
            document.summary = Some(saved.summary.clone());
            // The disk now holds the submitted snapshot, not whatever the user
            // typed while the save was in flight.
            if !self.submitted_text.is_empty() {
                document.json = self.submitted_text.clone();
            }
        }
        // Only clean the editor when nothing changed after the submission.
        if self.revision == self.submitted_revision {
            self.dirty = false;
        }
        self.saved = Some(saved);
        true
    }

    pub fn accept_save_error(&mut self, token: u64, message: String) -> bool {
        if token != self.save_token {
            return false;
        }
        self.saving = false;
        self.error = Some(message);
        true
    }

    pub fn can_save(&self, workspace: bool) -> bool {
        (workspace || self.output_folder.is_some())
            && !self.saving
            && !self.loading
            && !self.draft.text.trim().is_empty()
            && (self.show_json || self.form.as_ref().is_none_or(|form| form.errors.is_empty()))
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.saved = None;
        self.revision = self.revision.wrapping_add(1);
    }

    fn commit_form(&mut self) {
        if let Some(form) = &self.form {
            self.draft.replace_text(
                serde_json::to_string_pretty(&form.document).expect("serialize assay form"),
            );
            self.mark_dirty();
        }
    }

    fn update_field(&mut self, field: Field) {
        if let Some(form) = &mut self.form {
            if matches!(field, Field::Segmentation | Field::Signal) {
                // Both inputs form one option, so a change can fix either error.
                form.update(Field::Signal);
                form.errors.remove(&Field::Segmentation);
            } else {
                form.update(field);
            }
            self.position_error = None;
            self.commit_form();
        }
    }

    pub(crate) fn source_to_inspect(&self) -> Option<SourceDescriptorV1> {
        if self.show_json {
            return None;
        }
        self.form.as_ref()?.source()
    }

    pub(crate) fn begin_inspection(&mut self, token: u64, source: SourceDescriptorV1) {
        self.position_error = None;
        self.position_picker = None;
        self.inspection = Some(PositionInspection {
            token,
            source,
            result: None,
        });
    }

    pub(crate) fn accept_inspection(
        &mut self,
        token: u64,
        result: Result<SourceSummaryV1, NativeError>,
    ) -> bool {
        let Some(inspection) = self
            .inspection
            .as_mut()
            .filter(|inspection| inspection.token == token)
        else {
            return false;
        };
        let kind = match inspection.source {
            SourceDescriptorV1::Folder { .. } => SourceKind::Folder,
            SourceDescriptorV1::Nd2 { .. } => SourceKind::Nd2,
            SourceDescriptorV1::Czi { .. } => SourceKind::Czi,
        };
        inspection.result = Some(
            result
                .map(|summary| PositionCatalog {
                    kind,
                    ids: summary.positions,
                    labels: summary.position_labels,
                })
                .map_err(|error| error.to_string()),
        );
        true
    }

    fn position_inspection(&self) -> Option<&PositionInspection> {
        let source = self.source_to_inspect()?;
        self.inspection
            .as_ref()
            .filter(|inspection| inspection.source == source)
    }

    fn toggle_position(&mut self, sample: usize, position: u32) {
        let result: Result<_, String> = (|| {
            let Some(Ok(catalog)) = self
                .position_inspection()
                .and_then(|scan| scan.result.as_ref())
            else {
                return Ok(None);
            };
            let Some(form) = self.form.as_ref() else {
                return Ok(None);
            };
            let rows = form.document["samples"]
                .as_array()
                .expect("metadata samples");
            let version = form.position_version();
            if rows.get(sample).is_none()
                || catalog.ids.get(position as usize).is_none()
                || !matches!(version, None | Some(POSITION_INDEX_VERSION))
            {
                return Ok(None);
            }
            let mut selected_rows = Vec::new();
            // Legacy rows must be converted together, since the version belongs to the document.
            for (index, row) in rows
                .iter()
                .enumerate()
                .filter(|(index, _)| version.is_none() || *index == sample)
            {
                let mut selected = position_indices(row, version, catalog)
                    .map_err(|error| format!("Sample {}: {error}", index + 1))?;
                if index == sample && !selected.remove(&position) {
                    selected.insert(position);
                }
                let text = selected
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                selected_rows.push((index, text));
            }
            Ok(Some(selected_rows))
        })();
        match result {
            Ok(Some(rows)) => {
                let form = self.form.as_mut().expect("metadata form");
                form.document["positionIndexVersion"] = json!(POSITION_INDEX_VERSION);
                for (index, positions) in rows {
                    form.document["samples"][index]["positions"] = json!(&positions);
                    form.field_mut(Field::Positions(index))
                        .replace_text(positions);
                }
                self.position_error = None;
                self.commit_form();
            }
            Ok(None) => {}
            Err(error) => self.position_error = Some(error),
        }
    }

    fn change_interval_unit(&mut self, unit: &'static str) {
        if let Some(form) = &mut self.form {
            form.document["interval"]["unit"] = json!(unit);
            self.interval_picker_open = false;
            self.commit_form();
        }
    }

    fn toggle_skip_segment(&mut self) {
        if let Some(form) = &mut self.form {
            let skip = form.document["analysis"]["skipSegment"]
                .as_bool()
                .unwrap_or(false);
            form.document["analysis"]["skipSegment"] = json!(!skip);
            self.commit_form();
        }
    }

    fn change_sample_count(&mut self, remove: Option<usize>) {
        let Some(form) = &mut self.form else { return };
        if !form.errors.is_empty() {
            return;
        }
        let samples = form.document["samples"]
            .as_array_mut()
            .expect("metadata samples");
        if let Some(index) = remove {
            if index >= samples.len() {
                return;
            }
            let removed = samples.remove(index);
            if let Some(channels) = form
                .document
                .pointer_mut("/analysis/sampleChannels")
                .and_then(Value::as_array_mut)
            {
                channels.retain(|entry| entry["sample"] != removed["name"]);
            }
        } else {
            samples.push(json!({ "name": "", "positions": "" }));
        }
        self.commit_form();
        self.form = MetadataForm::parse(&self.draft.text);
        self.position_picker = None;
        self.position_error = None;
    }

    fn toggle_json(&mut self) {
        if self.show_json {
            self.form = MetadataForm::parse(&self.draft.text);
            self.show_json = self.form.is_none();
        } else if self.form.as_ref().is_none_or(|form| form.errors.is_empty()) {
            self.show_json = true;
        }
    }

    pub(crate) fn folder_source(&self, path: String) -> SourceDescriptorV1 {
        let template = |field, default: &str| {
            self.form
                .as_ref()
                .filter(|form| form.document["data"]["type"] == "folder")
                .map_or_else(
                    || default.to_owned(),
                    |form| form.fields[&field].text.trim().to_owned(),
                )
        };
        SourceDescriptorV1::Folder {
            path,
            subfolder_template: template(Field::Subfolder, SUBFOLDER_TEMPLATE),
            filename_template: template(Field::Filename, FILENAME_TEMPLATE),
        }
    }

    pub(crate) fn apply_source(&mut self, source: &SourceDescriptorV1) -> bool {
        if self.show_json {
            return false;
        }
        let Some(form) = &mut self.form else {
            return false;
        };
        form.set_source(source);
        self.source_picker_open = false;
        self.commit_form();
        true
    }
}

fn input_control(form: &MetadataForm, field: Field, p: Paint) -> El {
    text_input(&form.fields[&field], ui::BODY)
        .key(field.key())
        .label(field.label())
        .single_line()
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .px(12.0)
        .py(6.0)
        .fill(p.t.card)
        .color(p.t.text)
        .border(1.0, p.t.card_border)
        .on_edit(move |s: &mut crate::Desktop| {
            s.metadata
                .form
                .as_mut()
                .expect("mounted metadata form")
                .field_mut(field)
        })
        .on_input_change(move |s: &mut crate::Desktop, _| s.metadata.update_field(field))
}

fn input(form: &MetadataForm, field: Field, p: Paint) -> El {
    let mut field_view = col()
        .w_full()
        .min_w(0.0)
        .gap(space::S2)
        .child(ui::body(p, field.label()))
        .child(input_control(form, field, p));
    if let Some(error) = form.errors.get(&field) {
        field_view = field_view.child(ui::error(p, "metadata-field-error", *error));
    }
    field_view
}

fn field_group(p: Paint, key: &'static str, fill: Color, input: El, action: El) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .center_y()
        .fill(fill)
        .border(1.0, p.t.card_border)
        .child(input.grow(1.0).min_w(0.0))
        .child(action)
}

fn field_action(p: Paint, key: &'static str, label: impl Into<String>) -> El {
    ui::button(p, key, label, true, false)
        .w(80.0)
        .h(30.0)
        .border(0.0, Color::TRANSPARENT)
        .fill(Color::TRANSPARENT)
        .focusable(true)
}

fn position_picker(
    s: &MetadataState,
    form: &MetadataForm,
    sample: usize,
    catalog: &PositionCatalog,
    p: Paint,
) -> El {
    let selected = match position_indices(
        &form.document["samples"][sample],
        form.position_version(),
        catalog,
    ) {
        Ok(selected) => selected,
        Err(error) => {
            return ui::dim(
                p,
                format!("Edit the position list to use the picker. {error}"),
            )
        }
    };
    let expanded = s.position_picker == Some(sample);
    let mut picker = col().w_full().gap(space::S2).child(
        ui::button(
            p,
            format!("metadata-sample-{sample}-pick"),
            format!("Choose detected positions · {} selected", selected.len()),
            true,
            false,
        )
        .expanded(expanded)
        .on_press(move |s: &mut crate::Desktop| {
            s.metadata.position_picker = (!expanded).then_some(sample);
        }),
    );
    if expanded {
        let mut positions = col().w_full().gap(space::S2);
        for (index, id) in catalog.ids.iter().enumerate() {
            let label = catalog
                .labels
                .get(index)
                .filter(|label| !label.is_empty())
                .cloned()
                .unwrap_or_else(|| id.to_string());
            let label = if catalog.kind == SourceKind::Folder {
                format!("Index {index} · Pos {label}")
            } else {
                format!("Index {index} · {label}")
            };
            let index = index as u32;
            positions = positions.child(
                ui::checkbox(
                    p,
                    format!("metadata-sample-{sample}-position-{index}"),
                    label,
                    selected.contains(&index),
                )
                .w_full()
                .justify_start()
                .on_press(move |s: &mut crate::Desktop| s.metadata.toggle_position(sample, index)),
            );
        }
        picker = picker.child(
            rune::el()
                .key(format!("metadata-sample-{sample}-position-list"))
                .w_full()
                .max_h(220.0)
                .padding(space::S2)
                .border(1.0, p.t.card_border)
                .scroll(ScrollSpec::default())
                .child(positions),
        );
    }
    picker
}

fn structured(s: &MetadataState, form: &MetadataForm, p: Paint) -> El {
    let mut source = col()
        .w_full()
        .gap(space::S2)
        .child(ui::body(p, "Source"))
        .child(field_group(
            p,
            "metadata-source-group",
            p.t.control_track,
            input_control(form, Field::Source, p)
                .h(30.0)
                .border(0.0, Color::TRANSPARENT)
                .fill(Color::TRANSPARENT),
            field_action(p, "metadata-source-browse", "Browse")
                .label("Browse for source")
                .expanded(s.source_picker_open)
                .on_press(|s: &mut crate::Desktop| {
                    s.metadata.source_picker_open = !s.metadata.source_picker_open;
                }),
        ));
    if s.source_picker_open {
        source = source.child(
            row()
                .w_full()
                .gap(space::S2)
                .child(ui::press_if(
                    true,
                    ui::button(
                        p,
                        "metadata-source-file-picker",
                        "Choose ND2 or CZI…",
                        true,
                        false,
                    ),
                    |s, tx| s.open_source_file_dialog(tx),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(
                        p,
                        "metadata-source-folder-picker",
                        "Choose image folder…",
                        true,
                        false,
                    ),
                    |s, tx| s.open_source_folder_dialog(tx),
                )),
        );
        if form.document["data"]["type"].as_str() == Some("folder") {
            source = source
                .child(input(form, Field::Subfolder, p))
                .child(input(form, Field::Filename, p))
                .child(ui::dim(
                    p,
                    "Tokens: {p}/{position}, {t}/{time}, {c}/{channel}, {z}. Leave the position folder blank when images are directly in the source folder. Digit width is not fixed (Pos1 and Pos001 both match Pos{p}). Example filename: img_channel{c}_position{p}_time{t}_z{z}.tif",
                ));
        }
    }
    let output_path = s
        .document
        .as_ref()
        .and_then(|document| Path::new(&document.path).parent())
        .or(s.output_folder.as_deref())
        .map_or_else(String::new, |path| path.display().to_string());
    let display_path = if let Some(unc) = output_path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        output_path
            .strip_prefix(r"\\?\")
            .unwrap_or(&output_path)
            .to_string()
    };
    let units = [("second", "Second"), ("minute", "Minute"), ("hour", "Hour")];
    let selected_unit = units
        .iter()
        .find(|(unit, _)| form.document["interval"]["unit"].as_str() == Some(*unit))
        .map_or("Second", |(_, label)| *label);
    let mut interval = col()
        .w_full()
        .gap(space::S2)
        .child(ui::body(p, "Interval"))
        .child(field_group(
            p,
            "metadata-interval-group",
            p.t.card,
            input_control(form, Field::Interval, p)
                .h(30.0)
                .border(0.0, Color::TRANSPARENT)
                .fill(Color::TRANSPARENT),
            field_action(p, "metadata-interval-unit", format!("{selected_unit} ⌄"))
                .label(format!("Interval unit: {selected_unit}"))
                .expanded(s.interval_picker_open)
                .on_press(|s: &mut crate::Desktop| {
                    s.metadata.interval_picker_open = !s.metadata.interval_picker_open;
                }),
        ));
    if let Some(error) = form.errors.get(&Field::Interval) {
        interval = interval.child(ui::error(p, "metadata-interval-error", *error));
    }
    if s.interval_picker_open {
        let mut options = row().w_full().gap(6.0);
        for (unit, label) in units {
            options = options.child(ui::press_if(
                true,
                ui::chip(
                    p,
                    format!("metadata-interval-{unit}"),
                    label,
                    form.document["interval"]["unit"].as_str() == Some(unit),
                ),
                move |s, _| s.metadata.change_interval_unit(unit),
            ));
        }
        interval = interval.child(options);
    }
    let mut contents = col()
        .w_full()
        .gap(28.0)
        .child(input(form, Field::Name, p))
        .child(source)
        .child(
            col()
                .w_full()
                .gap(space::S2)
                .child(ui::body(p, "Output folder"))
                .child(field_group(
                    p,
                    "metadata-output-group",
                    p.t.control_track,
                    text(display_path)
                        .key("metadata-output-path")
                        .font(ui::BODY)
                        .h(30.0)
                        .align_y(Align::Center)
                        .px(12.0)
                        .color(p.t.text)
                        .truncate_middle(),
                    if s.document.is_some() {
                        field_action(p, "metadata-output-copy", "Copy path")
                            .label("Copy output folder path")
                            .on_press_tx(move |_: &mut crate::Desktop, tx| {
                                tx.copy(output_path.clone())
                            })
                    } else {
                        ui::press_if(
                            !s.saving,
                            field_action(p, "metadata-output-browse", "Browse")
                                .label("Choose output folder"),
                            |s, tx| s.choose_output_folder(tx),
                        )
                    },
                ))
                .child(ui::dim(
                    p,
                    "LiSCA saves alignment, cropped ROIs, and results in this folder.",
                )),
        )
        .child(interval);

    contents = if form.document["type"].as_str() == Some("lnp-binding") {
        contents
            .child(input(form, Field::SpotThreshold, p))
            .child(input(form, Field::DetectionBox, p))
    } else if form.document["type"].as_str() == Some("killing-death-reporter") {
        contents.child(
            col()
                .w_full()
                .gap(space::S2)
                .child(input(form, Field::PiIntensityThreshold, p))
                .child(ui::dim(p, "Optional. Use corrected fluorescence units.")),
        )
    } else if form.document["type"].as_str() == Some("transfection") {
        let skip = form.document["analysis"]["skipSegment"]
            .as_bool()
            .unwrap_or(false);
        let skip_summary = if skip {
            "Sums the whole crop and takes background as the 10th percentile. Use when the cell mask is unreliable."
        } else {
            "Masks cells from phase contrast, sums fluorescence inside the mask, and takes background as the median outside."
        };
        contents.child(
            col()
                .key("metadata-skip-segment-card")
                .w_full()
                .gap(space::S2)
                .padding(12.0)
                .border(1.0, p.t.card_border)
                .fill(p.t.layer)
                .child(ui::press_if(
                    true,
                    row().key("metadata-skip-segment").w_full().gap(10.0).center_y()
                        .role("checkbox")
                        .focusable(true)
                        .checked(skip)
                        .label("Skip segmentation")
                        .child(ui::checkbox_indicator(p, "metadata-skip-segment-box", skip))
                        .child(ui::body(p, "Skip segmentation")),
                    |s, _| s.metadata.toggle_skip_segment(),
                ))
                .child(ui::dim(p, skip_summary))
                .child(ui::dim(
                    p,
                    "Double cells aren't split—exclude them in Align. Contrast on Align and Annotate is display-only.",
                )),
        )
    } else {
        contents
    };

    let mut samples = col()
        .w_full()
        .gap(24.0)
        .child(ui::heading(p, "Samples").font(PAGE_TITLE))
        .child(ui::dim(
            p,
            "Group positions into Samples and select the channels used for analysis.",
        ))
        .child(input(form, Field::Segmentation, p))
        .child(ui::dim(
            p,
            "Brightfield or phase-contrast channel used to locate the cell mask.",
        ))
        .child(input(form, Field::Signal, p))
        .child(ui::dim(
            p,
            "Fluorescence reporter or particle channel quantified inside each ROI.",
        ));
    let inspection = s.position_inspection();
    let catalog = inspection
        .and_then(|scan| scan.result.as_ref())
        .and_then(|result| result.as_ref().ok())
        .filter(|catalog| !catalog.ids.is_empty());
    let inspecting = inspection.is_some_and(|scan| scan.result.is_none());
    let can_inspect = !inspecting && form.source().is_some();
    samples = samples.child(ui::press_if(
        can_inspect,
        ui::button(
            p,
            "metadata-inspect-positions",
            "Inspect source positions",
            can_inspect,
            false,
        ),
        |s, _| s.inspect_metadata_source(),
    ));
    if let Some(scan) = inspection {
        samples = samples.child(match &scan.result {
            None => ui::dim(p, "Inspecting source positions…"),
            Some(Ok(catalog)) => ui::dim(p, format!("{} detected positions", catalog.ids.len())),
            Some(Err(error)) => ui::error(p, "metadata-inspect-error", error.clone()),
        });
    }
    if form.position_version() == Some(POSITION_INDEX_VERSION) {
        samples = samples.child(ui::dim(
            p,
            "Positions use zero-based source scan order. Enter 0:3 for the first four detected positions.",
        ));
    } else if form.position_version().is_none() {
        samples = samples.child(ui::dim(
            p,
            if catalog.is_some() {
                "Choosing a detected position converts all samples to zero-based source scan order."
            } else {
                "This assay uses legacy position numbering. Inspect the source to see detected positions."
            },
        ));
    }
    if let Some(error) = &s.position_error {
        samples = samples.child(ui::error(p, "metadata-position-error", error.clone()));
    }
    for index in 0..form.document["samples"]
        .as_array()
        .expect("metadata samples")
        .len()
    {
        let mut sample = col()
            .w_full()
            .gap(space::S2)
            .padding(space::S3)
            .border(1.0, p.t.card_border)
            .child(ui::section_title(p, format!("Sample {}", index + 1)))
            .child(input(form, Field::SampleName(index), p))
            .child(input(form, Field::Positions(index), p));
        if let Some(catalog) = catalog
            .filter(|_| matches!(form.position_version(), None | Some(POSITION_INDEX_VERSION)))
        {
            sample = sample.child(position_picker(s, form, index, catalog, p));
        }
        samples = samples.child(sample.child(ui::press_if(
            form.errors.is_empty(),
            ui::button(
                p,
                format!("metadata-sample-{index}-remove"),
                "Remove",
                true,
                false,
            ),
            move |s, _| s.metadata.change_sample_count(Some(index)),
        )));
    }
    contents.child(samples.child(ui::press_if(
        form.errors.is_empty(),
        ui::button(p, "metadata-add-sample", "Add sample", true, false),
        |s, _| s.metadata.change_sample_count(None),
    )))
}

fn view(s: &MetadataState, p: Paint, workspace: bool) -> El {
    let mut content = col().w_full().max_w(640.0).min_w(0.0).gap(28.0)
        .child(
            col().w_full().gap(space::S2)
                .child(ui::heading(p, "Info").font(PAGE_TITLE))
                .child(text("Name the assay and choose its image source. The output folder is the workspace where LiSCA saves alignment, ROI crops, and analysis.")
                    .font(ui::BODY).color(p.t.text_secondary).wrap()),
        );
    if s.loading || (workspace && s.document.is_none() && s.error.is_none()) {
        return content.child(ui::dim(p, "Loading metadata…"));
    }
    if s.show_json || s.form.is_none() {
        let editor = text_input(&s.draft, type_::BODY.mono())
            .key("metadata-json")
            .label("assay.json editor")
            .w_full()
            .padding(space::S2)
            .fill(p.t.card)
            .color(p.t.text)
            .border(1.0, p.t.card_border)
            .on_edit(|s: &mut crate::Desktop| &mut s.metadata.draft)
            .on_input_change(|s: &mut crate::Desktop, _| s.metadata.mark_dirty())
            .on_submit(|s: &mut crate::Desktop, _| {
                s.metadata.draft.insert("\n");
                s.metadata.mark_dirty();
            });
        content = content
            .child(ui::section_title(p, "Advanced JSON"))
            .child(rune::auto_grow(editor, 6, 16));
    } else if let Some(form) = &s.form {
        content = content.child(structured(s, form, p));
    }

    if let Some(document) = &s.document {
        if !s.dirty && !document.json.is_empty() && !document.valid && !document.errors.is_empty() {
            content = content.child(ui::error(
                p,
                "metadata-errors",
                format!("Core validation: {}", document.errors.join("; ")),
            ));
        }
    }
    if let Some(saved) = &s.saved {
        content = content.child(ui::status(
            p,
            "metadata-saved",
            format!("Saved {} · {}", saved.path, saved.summary.assay_type),
        ));
    }
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "metadata-error", error.clone()));
    }

    if s.document.is_some() {
        content.child(editor_controls(s, p))
    } else {
        content
    }
}

fn actions(s: &MetadataState, p: Paint, workspace: bool) -> El {
    ui::rail_section(p, "metadata-actions-section", "Action").child(ui::press_if(
        s.can_save(workspace),
        ui::button(p, "metadata-save", "Save", !s.saving, true)
            .w_full()
            .shortcut_hint(ui::command_hint("S"))
            .center(),
        |s, _| s.save_metadata(),
    ))
}

fn editor_controls(s: &MetadataState, p: Paint) -> El {
    row()
        .w_full()
        .gap(space::S2)
        .child(ui::press_if(
            !s.loading && !s.saving,
            ui::button(p, "metadata-reload", "Reload", true, false).center(),
            |s, _| s.load_metadata(),
        ))
        .child(ui::press_if(
            s.form.as_ref().is_none_or(|form| form.errors.is_empty()),
            ui::button(
                p,
                "metadata-toggle-json",
                if s.show_json { "Form" } else { "Advanced JSON" },
                true,
                false,
            )
            .center(),
            |s, _| s.metadata.toggle_json(),
        ))
}

pub fn page(s: &MetadataState, p: Paint, workspace: bool) -> El {
    col()
        .key("metadata-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .center_y()
        .px(24.0)
        .py(40.0)
        .scroll(ScrollSpec::default())
        .child(view(s, p, workspace))
}

pub fn stage(s: &MetadataState, p: Paint, workspace: bool) -> ui::Stage {
    ui::Stage {
        main: page(s, p, workspace),
        right: Some(actions(s, p, workspace)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::{AssayDocumentV2, AssaySummaryV1, SaveAssayResultV2, INTERFACE_VERSION};

    fn document(json: &str) -> AssayDocumentV2 {
        AssayDocumentV2 {
            version: INTERFACE_VERSION,
            path: "/tmp/assay.json".to_string(),
            valid: true,
            summary: None,
            errors: Vec::new(),
            json: json.to_string(),
        }
    }

    fn saved(path: &str) -> SaveAssayResultV2 {
        SaveAssayResultV2 {
            version: INTERFACE_VERSION,
            path: path.to_string(),
            summary: AssaySummaryV1 {
                name: None,
                assay_type: "transfection".to_string(),
                interval_seconds: None,
                samples: Vec::new(),
                default_segmentation_channel: None,
                default_signal_channels: Vec::new(),
                source: None,
            },
        }
    }

    #[test]
    fn a_document_loads_into_the_draft_and_clears_dirty() {
        let mut state = MetadataState::default();
        state.load_token = 7;
        state.dirty = true;
        assert!(state.accept_document(7, document("{\"type\":\"transfection\"}")));
        assert_eq!(state.draft.text, "{\"type\":\"transfection\"}");
        assert!(!state.dirty);
        assert!(state.document.is_some());
    }

    #[test]
    fn a_stale_document_reply_changes_nothing() {
        let mut state = MetadataState::default();
        state.load_token = 8;
        assert!(!state.accept_document(7, document("{\"type\":\"transfection\"}")));
        assert!(state.draft.text.is_empty());
    }

    #[test]
    fn save_requires_a_workspace_and_nonempty_text() {
        let state = MetadataState::default();
        assert!(!state.can_save(false));
        assert!(!state.can_save(true));
        let mut state = MetadataState::default();
        state.draft = TextEdit::new("{}");
        assert!(state.can_save(true));
    }

    fn structured_document() -> Value {
        json!({
            "type": "transfection",
            "name": "Baseline",
            "data": {"type": "nd2", "path": "source.nd2", "extra": 7},
            "workspace": {"path": "/tmp"},
            "interval": {"value": 10, "unit": "minute"},
            "samples": [
                {"name": "One", "positions": "0", "optional": "keep"},
                {"name": "Two", "positions": "1"}
            ],
            "analysis": {"sampleChannels": [
                {"sample": "One", "segmentation": 0, "signal": [1]},
                {"sample": "Two", "segmentation": 1, "signal": [0]}
            ]},
            "extension": {"field": true}
        })
    }

    fn edit(state: &mut MetadataState, field: Field, text: &str) {
        state
            .form
            .as_mut()
            .expect("form")
            .field_mut(field)
            .replace_text(text.to_string());
        state.update_field(field);
    }

    #[test]
    fn structured_edits_preserve_unrendered_fields_and_move_only_the_renamed_override() {
        let mut state = MetadataState::default();
        assert!(state.accept_document(0, document(&structured_document().to_string())));
        assert!(!state.show_json);
        edit(&mut state, Field::SampleName(0), "Two");
        assert!(!state.can_save(true), "duplicate sample name");
        edit(&mut state, Field::SampleName(0), "Renamed");
        edit(&mut state, Field::Name, "Updated");
        assert!(state.can_save(true));
        let json: Value = serde_json::from_str(&state.draft.text).unwrap();
        assert_eq!(json["name"], "Updated");
        assert_eq!(json["samples"][0]["optional"], "keep");
        assert_eq!(json["analysis"]["sampleChannels"][0]["sample"], "Renamed");
        assert_eq!(json["analysis"]["sampleChannels"][1]["sample"], "Two");
        assert_eq!(json["extension"], json!({ "field": true }));
    }

    #[test]
    fn interval_validation_blocks_saving_without_losing_other_edits() {
        let mut state = MetadataState::default();
        assert!(state.accept_document(0, document(&structured_document().to_string())));
        edit(&mut state, Field::Interval, "-1");
        assert!(!state.can_save(true));
        edit(&mut state, Field::Name, "Updated");
        edit(&mut state, Field::Interval, "2.5");
        state.change_interval_unit("second");
        assert!(state.can_save(true));
        let json: Value = serde_json::from_str(&state.draft.text).unwrap();
        assert_eq!(json["interval"], json!({"value": 2.5, "unit": "second"}));
        assert_eq!(json["name"], "Updated");
    }

    #[test]
    fn new_assay_does_not_replace_a_loaded_document_or_a_dirty_draft() {
        let mut state = MetadataState::default();
        state.prepare_draft(AssayChoice::Binding);
        assert!(!state.show_json);
        assert!(!state.dirty);
        assert!(state.draft.text.contains("\"lnp-binding\""));
        state.choose_output(PathBuf::from("output"));
        state.prepare_draft(AssayChoice::Transfection);
        assert!(state.dirty);
        assert!(state.draft.text.contains("\"lnp-binding\""));

        let existing = structured_document().to_string();
        assert!(state.accept_document(0, document(&existing)));
        state.prepare_draft(AssayChoice::Binding);
        assert_eq!(state.draft.text, existing);
        assert!(!state.dirty);
    }

    #[test]
    fn a_late_save_reply_keeps_a_later_edit_dirty_and_adopts_only_the_snapshot() {
        let mut state = MetadataState::default();
        state.load_token = 1;
        assert!(state.accept_document(1, document("{\"a\":1}")));
        state.draft.replace_text("{\"a\":2}".to_string());
        state.mark_dirty();
        state.save_token = 2;
        state.submitted_revision = state.revision;
        state.submitted_text = state.draft.text.clone();
        // The user keeps editing while the save is in flight.
        state.draft.replace_text("{\"a\":3}".to_string());
        state.mark_dirty();

        assert!(state.accept_saved(2, saved("/tmp/assay.json")));

        assert!(state.dirty, "the newer text is still unsaved");
        assert_eq!(state.draft.text, "{\"a\":3}");
        assert_eq!(
            state.document.as_ref().expect("document").json,
            "{\"a\":2}",
            "the document mirrors the snapshot written to disk"
        );
        assert_eq!(state.saved.as_ref().expect("saved").path, "/tmp/assay.json");
    }

    #[test]
    fn an_unchanged_save_reply_clears_dirty_and_adopts_the_snapshot() {
        let mut state = MetadataState::default();
        state.load_token = 1;
        assert!(state.accept_document(1, document("{\"a\":1}")));
        state.draft.replace_text("{\"a\":2}".to_string());
        state.mark_dirty();
        state.save_token = 2;
        state.submitted_revision = state.revision;
        state.submitted_text = state.draft.text.clone();

        assert!(state.accept_saved(2, saved("/tmp/assay.json")));

        assert!(!state.dirty);
        assert_eq!(state.draft.text, "{\"a\":2}");
        assert_eq!(state.document.as_ref().expect("document").json, "{\"a\":2}");
    }
}
