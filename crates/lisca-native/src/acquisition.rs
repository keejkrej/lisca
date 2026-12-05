//! The acquisition handle: scan an image source, load one frame, preview the grid.
//!
//! Every scientific step delegates to the existing `lisca` kernels
//! (`image_source` and `aligner`); this module only translates descriptors and
//! maps results into the module's DTOs.

use std::collections::BTreeSet;

use lisca::aligner::{detect_grid as detect_grid_on_frame, pattern_csv, DetectOptions};
use lisca::domain::{AlignGridPatternBox, FrameRequest, ImageSource};
use lisca::image_source::{load_frame as load_source_frame, scan_source};

use crate::dto::{
    ContrastRangeV1, DetectGridOptionsV1, DetectGridResultV2, FrameIndexV1, FrameV1, PatternBoxV2,
    SourceDescriptorV1, SourceSummaryV1, INTERFACE_VERSION,
};
use crate::error::NativeError;

impl DetectGridResultV2 {
    /// Serialize only the included pattern boxes with the aligner's canonical
    /// ROI numbering. The exclusions also belong in the saved grid state.
    pub fn csv_excluding(&self, excluded: &BTreeSet<(i32, i32)>) -> String {
        if excluded.is_empty() {
            return self.csv.clone();
        }
        let included: Vec<_> = self
            .patterns
            .iter()
            .filter(|pattern| !excluded.contains(&(pattern.i, pattern.j)))
            .map(|pattern| AlignGridPatternBox {
                i: pattern.i,
                j: pattern.j,
                x: pattern.x,
                y: pattern.y,
                w: pattern.w,
                h: pattern.h,
            })
            .collect();
        pattern_csv(&included)
    }
}

/// An open acquisition. The reader itself is opened by each operation so the
/// handle stays cheap to clone and safe to use across a NAPI thread pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acquisition {
    source: SourceDescriptorV1,
}

impl Acquisition {
    pub fn open(source: SourceDescriptorV1) -> Self {
        Self { source }
    }

    pub fn source(&self) -> &SourceDescriptorV1 {
        &self.source
    }

    /// Scan positions, channels, times, and z slices without loading pixels.
    pub fn scan(&self) -> Result<SourceSummaryV1, NativeError> {
        let scan = scan_source(self.source.clone().into()).map_err(NativeError::source)?;
        Ok(SourceSummaryV1 {
            version: INTERFACE_VERSION,
            source: self.source.clone(),
            position_labels: scan.position_labels,
            positions: scan.positions,
            channel_labels: scan.channel_labels,
            channels: scan.channels,
            time_labels: scan.time_labels,
            times: scan.times,
            z_slice_labels: scan.z_slice_labels,
            z_slices: scan.z_slices,
        })
    }

    /// Load one frame's pixels as `u16` plus the source contrast domain.
    pub fn load_frame(&self, frame: FrameIndexV1) -> Result<FrameV1, NativeError> {
        let raw = load_source_frame(self.source.clone().into(), frame.into())
            .map_err(NativeError::source)?;
        Ok(FrameV1::new(
            raw.width,
            raw.height,
            raw.data,
            ContrastRangeV1 {
                min: raw.contrast_domain.min,
                max: raw.contrast_domain.max,
            },
        ))
    }

    /// Detect the micropattern lattice on one frame. Writes nothing to disk.
    ///
    /// The result carries the `roi,x,y,w,h` CSV and every pattern's lattice
    /// identity `(i, j)`, which is exactly what [`crate::NativeInterface::save_bbox`]
    /// persists. Source opening and frame decoding are reported as
    /// [`NativeError::source`]; [`NativeError::detection`] is reserved for a
    /// frame that loaded but whose lattice could not be recovered.
    pub fn detect_grid(
        &self,
        options: DetectGridOptionsV1,
    ) -> Result<DetectGridResultV2, NativeError> {
        let frame = load_source_frame(self.source.clone().into(), options.frame.into())
            .map_err(NativeError::source)?;
        let detection = detect_grid_on_frame(
            &frame,
            &DetectOptions {
                shape: options.shape.map(Into::into),
                pattern_width: options.pattern_width,
                pattern_height: options.pattern_height,
                min_spacing: options.min_spacing,
                max_spacing: options.max_spacing,
            },
        )
        .map_err(NativeError::detection)?;

        let grid = detection.grid;
        Ok(DetectGridResultV2 {
            version: INTERFACE_VERSION,
            enabled: grid.enabled,
            shape: grid.shape.into(),
            tx: grid.tx,
            ty: grid.ty,
            rotation: grid.rotation,
            spacing_a: grid.spacing_a,
            spacing_b: grid.spacing_b,
            pattern_width: grid.pattern_width,
            pattern_height: grid.pattern_height,
            opacity: grid.opacity,
            count: u32::try_from(detection.patterns.len()).unwrap_or(u32::MAX),
            islands: detection.islands,
            confidence: detection.confidence,
            residual_px: detection.residual_px,
            csv: detection.csv,
            patterns: detection
                .patterns
                .into_iter()
                .enumerate()
                .map(|(roi, pattern)| PatternBoxV2 {
                    roi: u32::try_from(roi).unwrap_or(u32::MAX),
                    i: pattern.i,
                    j: pattern.j,
                    x: pattern.x,
                    y: pattern.y,
                    w: pattern.w,
                    h: pattern.h,
                })
                .collect(),
        })
    }
}

impl From<SourceDescriptorV1> for ImageSource {
    fn from(source: SourceDescriptorV1) -> Self {
        match source {
            SourceDescriptorV1::Folder {
                path,
                subfolder_template,
                filename_template,
            } => ImageSource::Folder {
                path,
                subfolder_template,
                filename_template,
            },
            SourceDescriptorV1::Nd2 { path } => ImageSource::Nd2 { path },
            SourceDescriptorV1::Czi { path } => ImageSource::Czi { path },
        }
    }
}

impl From<FrameIndexV1> for FrameRequest {
    fn from(frame: FrameIndexV1) -> Self {
        Self {
            pos: frame.pos,
            channel: frame.channel,
            time: frame.time,
            z: frame.z,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{GrayImage, Luma};

    use super::*;
    use crate::error::NativeErrorCode;

    fn write_lattice(root: &std::path::Path) {
        let dir = root.join("source").join("Pos0");
        fs::create_dir_all(&dir).expect("position folder");
        let width = 512_u32;
        let height = 512_u32;
        let pitch = 64_i32;
        let half = 25_i32;
        let mut image = GrayImage::from_pixel(width, height, Luma([200]));
        for j in -6..=6 {
            for i in -6..=6 {
                let center_x = i32::try_from(width / 2).expect("width") + i * pitch;
                let center_y = i32::try_from(height / 2).expect("height") + j * pitch;
                // Only fully inside islands, so clipped border islands do not
                // skew the nearest-neighbour pitch used by the detector.
                if center_x - half < 0
                    || center_y - half < 0
                    || center_x + half >= i32::try_from(width).expect("width")
                    || center_y + half >= i32::try_from(height).expect("height")
                {
                    continue;
                }
                for dy in -half..=half {
                    for dx in -half..=half {
                        let x = center_x + dx;
                        let y = center_y + dy;
                        if x >= 0
                            && y >= 0
                            && u32::try_from(x).ok().is_some_and(|value| value < width)
                            && u32::try_from(y).ok().is_some_and(|value| value < height)
                        {
                            image.put_pixel(x as u32, y as u32, Luma([40]));
                        }
                    }
                }
            }
        }
        image
            .save(dir.join("img_channel0_position0_time0_z0.png"))
            .expect("lattice frame");
    }

    fn folder_source(root: &std::path::Path) -> SourceDescriptorV1 {
        SourceDescriptorV1::Folder {
            path: root.join("source").to_string_lossy().into_owned(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_channel{c}_position{p}_time{t}_z{z}.png".to_string(),
        }
    }

    #[test]
    fn scans_a_folder_source() {
        let temp = tempfile::tempdir().expect("temp");
        write_lattice(temp.path());
        let summary = Acquisition::open(folder_source(temp.path()))
            .scan()
            .expect("scan");
        assert_eq!(summary.positions, vec![0]);
        assert_eq!(summary.channels, vec![0]);
        assert_eq!(summary.times, vec![0]);
        assert_eq!(summary.z_slices, vec![0]);
        assert_eq!(summary.version, INTERFACE_VERSION);
    }

    #[test]
    fn scan_preserves_the_readers_actual_axis_labels() {
        let temp = tempfile::tempdir().expect("temp");
        let source_root = temp.path().join("source");
        for (folder, file) in [("PosA", "img_GFP.png"), ("Pos007", "img_000.png")] {
            let dir = source_root.join(folder);
            fs::create_dir_all(&dir).expect("position folder");
            fs::write(dir.join(file), b"not decoded by scan").expect("frame placeholder");
        }
        let summary = Acquisition::open(SourceDescriptorV1::Folder {
            path: source_root.to_string_lossy().into_owned(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_{c}.png".to_string(),
        })
        .scan()
        .expect("scan");
        // The numeric indices stay the request indices; the labels are the
        // folder/file segments, not synthesized numbers.
        assert_eq!(summary.positions, vec![0, 1]);
        assert_eq!(summary.position_labels, vec!["007", "A"]);
        assert_eq!(summary.channels, vec![0, 1]);
        assert_eq!(summary.channel_labels, vec!["000", "GFP"]);
        assert_eq!(summary.time_labels, vec!["0"]);
        assert_eq!(summary.z_slice_labels, vec!["0"]);
    }

    #[test]
    fn loads_a_real_frame() {
        let temp = tempfile::tempdir().expect("temp");
        write_lattice(temp.path());
        let frame = Acquisition::open(folder_source(temp.path()))
            .load_frame(FrameIndexV1::default())
            .expect("frame");
        assert_eq!(frame.width, 512);
        assert_eq!(frame.height, 512);
        assert_eq!(frame.pixels.len(), 512 * 512);
        assert!(frame.contrast.max > frame.contrast.min);
        assert_eq!(frame.version, INTERFACE_VERSION);
    }

    #[test]
    fn detects_the_lattice_on_a_real_frame() {
        let temp = tempfile::tempdir().expect("temp");
        write_lattice(temp.path());
        let preview = Acquisition::open(folder_source(temp.path()))
            .detect_grid(DetectGridOptionsV1::default())
            .expect("detect");
        assert!(preview.enabled);
        assert!(preview.count > 40, "count {}", preview.count);
        assert!(
            (preview.spacing_a - 64.0).abs() < 2.0,
            "spacing_a {} spacing_b {} shape {}",
            preview.spacing_a,
            preview.spacing_b,
            preview.shape.as_str()
        );
        assert!(preview.confidence > 0.8, "{}", preview.confidence);
        assert_eq!(preview.version, INTERFACE_VERSION);
        assert!(preview.csv.starts_with("roi,x,y,w,h"), "{}", preview.csv);
        assert_eq!(preview.patterns.len(), preview.count as usize);
        let roi_sum = preview
            .patterns
            .iter()
            .map(|pattern| pattern.roi)
            .max()
            .map(|max| max + 1)
            .unwrap_or(0);
        assert_eq!(roi_sum, preview.count);
        let first = preview.patterns.first().expect("a pattern");
        assert!(first.w > 0 && first.h > 0);
    }

    #[test]
    fn a_missing_source_is_reported_as_a_source_error() {
        let temp = tempfile::tempdir().expect("temp");
        let error = Acquisition::open(SourceDescriptorV1::Nd2 {
            path: temp
                .path()
                .join("missing.nd2")
                .to_string_lossy()
                .into_owned(),
        })
        .scan()
        .expect_err("missing source");
        assert_eq!(error.code(), NativeErrorCode::Source);
    }

    #[test]
    fn detect_grid_reports_a_missing_source_as_a_source_error() {
        let temp = tempfile::tempdir().expect("temp");
        let error = Acquisition::open(SourceDescriptorV1::Nd2 {
            path: temp
                .path()
                .join("missing.nd2")
                .to_string_lossy()
                .into_owned(),
        })
        .detect_grid(DetectGridOptionsV1::default())
        .expect_err("missing source");
        assert_eq!(error.code(), NativeErrorCode::Source);
    }

    #[test]
    fn detect_grid_keeps_detection_failures_after_a_frame_loads() {
        let temp = tempfile::tempdir().expect("temp");
        let dir = temp.path().join("source").join("Pos0");
        fs::create_dir_all(&dir).expect("position folder");
        GrayImage::from_pixel(64, 64, Luma([200]))
            .save(dir.join("img_channel0_position0_time0_z0.png"))
            .expect("flat frame");
        let error = Acquisition::open(folder_source(temp.path()))
            .detect_grid(DetectGridOptionsV1::default())
            .expect_err("no islands");
        assert_eq!(error.code(), NativeErrorCode::Detection);
    }
}
