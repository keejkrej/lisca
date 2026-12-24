//! Assemble the gallery PNGs on landscape A4 pages like save-result-pdf.ts.
//! Decoding and compression run on the desktop worker.

use std::{io::Write, path::PathBuf};

use flate2::{write::ZlibEncoder, Compression};
use lisca_native::NativeError;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};

use super::{decode_plot, plot_groups, plot_title, sample_folder, AnalysisState, Publication};

const WIDTH: f32 = 841.89;
const HEIGHT: f32 = 595.28;
const MARGIN: f32 = 32.0;
const GAP: f32 = 12.0;
const TITLE: f32 = 16.0;
const LABEL: f32 = 9.0;
const TOP: f32 = MARGIN + TITLE + GAP;
const REGULAR: Name = Name(b"Regular");
const BOLD: Name = Name(b"Bold");

pub(crate) struct Page {
    title: String,
    columns: usize,
    plots: Vec<(String, String)>,
}

pub(crate) fn pages(s: &AnalysisState) -> Vec<Page> {
    let mut pages = Vec::new();
    for section in s.sections() {
        for (name, files) in plot_groups(s, section) {
            let group = name.map_or_else(|| "All samples".into(), plot_title);
            let columns = if name.is_some() && files.len() > 1 {
                2
            } else {
                1
            };
            // Split unusually large groups so the grid never yields negative cell heights.
            for chunk in files.chunks(columns * 12) {
                let plots = chunk
                    .iter()
                    .map(|file| {
                        let label = sample_folder(&file.path)
                            .map_or_else(|| plot_title(&file.file_name), str::to_owned);
                        (label, file.path.clone())
                    })
                    .collect();
                pages.push(Page {
                    title: format!("{} · {group}", section.label()),
                    columns,
                    plots,
                });
            }
        }
    }
    pages
}

fn label(content: &mut Content, font: Name, size: f32, x: f32, y: f32, text: &str) {
    // Match the built-in Helvetica character set used by the web export.
    let mut bytes = Vec::new();
    for ch in text.chars() {
        match ch {
            'τ' => bytes.extend(b"tau"),
            'μ' => bytes.extend(b"mu"),
            'σ' => bytes.extend(b"sigma"),
            'Δ' => bytes.extend(b"Delta"),
            'α' => bytes.extend(b"alpha"),
            ' '..='~' | '\u{a0}'..='ÿ' => bytes.push(ch as u8),
            _ => {}
        }
    }
    content
        .begin_text()
        .set_font(font, size)
        .next_line(x, HEIGHT - y)
        .show(Str(&bytes))
        .end_text();
}

fn build(workspace: &str, pages: &[Page]) -> Result<Vec<u8>, NativeError> {
    if pages.is_empty() {
        return Err(NativeError::invalid_input("No plots to export."));
    }
    let mut pdf = Pdf::new();
    let mut next = Ref::new(1);
    let catalog = next.bump();
    let tree = next.bump();
    let regular = next.bump();
    let bold = next.bump();
    pdf.catalog(catalog).pages(tree);
    for (id, name) in [
        (regular, Name(b"Helvetica")),
        (bold, Name(b"Helvetica-Bold")),
    ] {
        pdf.type1_font(id)
            .base_font(name)
            .encoding_predefined(Name(b"WinAnsiEncoding"));
    }
    let mut ids = Vec::new();
    for group in pages {
        let page_id = next.bump();
        let stream = next.bump();
        ids.push(page_id);
        let rows = group.plots.len().div_ceil(group.columns);
        let cell_w = (WIDTH - 2.0 * MARGIN + GAP) / group.columns as f32 - GAP;
        let cell_h = (HEIGHT - TOP - MARGIN + GAP) / rows as f32 - GAP;
        let mut content = Content::new();
        label(
            &mut content,
            BOLD,
            TITLE,
            MARGIN,
            MARGIN + TITLE,
            &group.title,
        );
        let mut images = Vec::new();
        for (index, (caption, path)) in group.plots.iter().enumerate() {
            let image = decode_plot(workspace, path)?;
            let mut rgb = ZlibEncoder::new(Vec::new(), Compression::fast());
            let mut row = Vec::with_capacity(image.width as usize * 3);
            for line in image.rgba.chunks_exact(image.width as usize * 4) {
                row.clear();
                for pixel in line.as_chunks::<4>().0 {
                    let alpha = u32::from(pixel[3]);
                    for &value in &pixel[..3] {
                        row.push((255 - ((255 - u32::from(value)) * alpha + 127) / 255) as u8);
                    }
                }
                rgb.write_all(&row)
                    .map_err(|e| NativeError::io(e.to_string()))?;
            }
            let name = format!("Plot{index}");
            let id = next.bump();
            let data = rgb.finish().map_err(|e| NativeError::io(e.to_string()))?;
            let mut object = pdf.image_xobject(id, &data);
            object.filter(Filter::FlateDecode);
            object
                .width(image.width as i32)
                .height(image.height as i32)
                .bits_per_component(8);
            object.color_space().device_rgb();
            object.finish();

            let x = MARGIN + (index % group.columns) as f32 * (cell_w + GAP);
            let y = TOP + (index / group.columns) as f32 * (cell_h + GAP);
            label(&mut content, REGULAR, LABEL, x, y + LABEL, caption);
            let scale =
                (cell_w / image.width as f32).min((cell_h - LABEL - 4.0) / image.height as f32);
            let (w, h) = (image.width as f32 * scale, image.height as f32 * scale);
            content
                .save_state()
                .transform([
                    w,
                    0.0,
                    0.0,
                    h,
                    x + (cell_w - w) / 2.0,
                    HEIGHT - y - LABEL - 4.0 - h,
                ])
                .x_object(Name(name.as_bytes()))
                .restore_state();
            images.push((name, id));
        }
        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, WIDTH, HEIGHT))
            .parent(tree)
            .contents(stream);
        let mut resources = page.resources();
        resources.fonts().pair(REGULAR, regular).pair(BOLD, bold);
        let mut objects = resources.x_objects();
        for (name, id) in images {
            objects.pair(Name(name.as_bytes()), id);
        }
        objects.finish();
        resources.finish();
        page.finish();
        pdf.stream(stream, &content.finish());
    }
    pdf.pages(tree).count(ids.len() as i32).kids(ids);
    Ok(pdf.finish())
}

pub(crate) fn save(
    workspace: &str,
    publication: &Publication,
    mut path: PathBuf,
    pages: &[Page],
) -> Result<PathBuf, NativeError> {
    let append_extension = path.extension().is_none();
    if append_extension {
        path.set_extension("pdf");
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err(NativeError::invalid_input(
            "Choose a filename ending in .pdf.",
        ));
    }
    publication.verify(workspace.as_ref())?;
    let bytes = build(workspace, pages)?;
    let parent = path
        .parent()
        .ok_or_else(|| NativeError::invalid_input("Choose a folder for the PDF."))?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| NativeError::io(e.to_string()))?;
    tmp.write_all(&bytes)
        .map_err(|e| NativeError::io(e.to_string()))?;
    publication.verify(workspace.as_ref())?;
    if append_extension {
        tmp.persist_noclobber(&path)
    } else {
        tmp.persist(&path)
    }
    .map_err(|e| NativeError::io(e.to_string()))?;
    Ok(path)
}
