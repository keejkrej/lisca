//! Frame and mask pixels for Rune's `Pixels` handles.
//!
//! These functions only display or transport the core's samples; no scientific
//! measurement happens here.

use std::io::Cursor;

use image::{DynamicImage, GrayImage, ImageFormat};

use lisca_native::{ContrastRangeV1, FrameV1};

/// Map one frame's `u16` samples through a display window to straight-alpha
/// sRGB RGBA. The window comes from the file's contrast domain unless the user
/// narrows it on the Align stage.
pub fn frame_rgba(frame: &FrameV1, window: ContrastRangeV1) -> Vec<u8> {
    let low = f32::from(u16::try_from(window.min).unwrap_or(u16::MAX));
    let high = f32::from(u16::try_from(window.max).unwrap_or(u16::MAX)).max(low + 1.0);
    let mut rgba = Vec::with_capacity(frame.pixels.len() * 4);
    for &sample in &frame.pixels {
        let value = f32::from(sample);
        let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
        let grey = (t * 255.0).round() as u8;
        rgba.extend_from_slice(&[grey, grey, grey, 255]);
    }
    rgba
}

/// A frame with a class mask composited over it: every non-zero mask pixel is
/// tinted green. The mask and frame must share dimensions; a mismatch is a
/// caller error and paints the frame alone.
pub fn frame_rgba_with_mask(
    frame: &FrameV1,
    window: ContrastRangeV1,
    mask: Option<&MaskBuf>,
) -> Vec<u8> {
    let mut rgba = frame_rgba(frame, window);
    let Some(mask) = mask else {
        return rgba;
    };
    if mask.width != frame.width || mask.height != frame.height {
        return rgba;
    }
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for (pixel, &class) in pixels.iter_mut().zip(&mask.pixels) {
        if class != 0 {
            pixel[0] = ((u16::from(pixel[0]) * 45 + u16::from(34u8) * 210) / 255) as u8;
            pixel[1] = ((u16::from(pixel[1]) * 45 + u16::from(197u8) * 210) / 255) as u8;
            pixel[2] = ((u16::from(pixel[2]) * 45 + u16::from(94u8) * 210) / 255) as u8;
        }
    }
    rgba
}

/// One editable annotation mask: a class byte per ROI pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskBuf {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl MaskBuf {
    pub fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize],
        }
    }

    pub fn is_blank(&self) -> bool {
        self.pixels.iter().all(|&value| value == 0)
    }

    /// Paint a filled circle at image coordinates. `radius` is in pixels.
    pub fn brush(&mut self, x: f32, y: f32, radius: f32, class: u8) {
        let width = self.width as i32;
        let height = self.height as i32;
        let radius = radius.max(0.5);
        let cx = x.round() as i32;
        let cy = y.round() as i32;
        let r = radius.ceil() as i32;
        let r2 = radius * radius;
        for dy in -r..=r {
            for dx in -r..=r {
                let dxf = dx as f32;
                let dyf = dy as f32;
                if dxf * dxf + dyf * dyf > r2 {
                    continue;
                }
                let px = cx + dx;
                let py = cy + dy;
                if px < 0 || py < 0 || px >= width || py >= height {
                    continue;
                }
                let index = py as usize * self.width as usize + px as usize;
                self.pixels[index] = class;
            }
        }
    }

    /// Turn one ROI-local point in element points into the mask pixel and paint.
    pub fn paint_local(&mut self, x: f32, y: f32, w: f32, h: f32, radius_pt: f32, class: u8) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let x = x / w * self.width as f32;
        let y = y / h * self.height as f32;
        let scale = (self.width as f32 / w + self.height as f32 / h) * 0.5;
        self.brush(x, y, radius_pt * scale, class);
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        let image = GrayImage::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or_else(|| "mask buffer does not match its dimensions".to_string())?;
        let mut bytes = Vec::new();
        DynamicImage::ImageLuma8(image)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .map_err(|error| format!("failed to encode annotation mask: {error}"))?;
        Ok(bytes)
    }

    pub fn from_png(bytes: &[u8], width: u32, height: u32) -> Result<Self, String> {
        let image = image::load_from_memory(bytes)
            .map_err(|error| format!("failed to decode annotation mask: {error}"))?;
        let luma = image.to_luma8();
        if luma.width() != width || luma.height() != height {
            return Err(format!(
                "annotation mask is {}x{}, expected {width}x{height}",
                luma.width(),
                luma.height()
            ));
        }
        Ok(Self {
            width,
            height,
            pixels: luma.into_raw(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_window_maps_samples_to_grey() {
        let frame = FrameV1::new(2, 1, vec![0, 1000], ContrastRangeV1 { min: 0, max: 1000 });
        let rgba = frame_rgba(&frame, frame.contrast);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 255]);
        assert_eq!(&rgba[4..8], &[255, 255, 255, 255]);

        let narrow = frame_rgba(
            &frame,
            ContrastRangeV1 {
                min: 500,
                max: 1000,
            },
        );
        assert_eq!(&narrow[0..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn brush_paints_inside_and_clips_outside() {
        let mut mask = MaskBuf::empty(5, 5);
        mask.brush(2.0, 2.0, 1.0, 1);
        assert_eq!(mask.pixels[2 * 5 + 2], 1);
        assert_eq!(mask.pixels[0], 0);
        mask.brush(-10.0, -10.0, 2.0, 1);
        assert!(mask.pixels.iter().all(|&value| value <= 1));
    }

    #[test]
    fn a_mask_round_trips_through_png() {
        let mut mask = MaskBuf::empty(4, 3);
        mask.brush(1.5, 1.5, 1.0, 1);
        let bytes = mask.png().expect("png");
        let loaded = MaskBuf::from_png(&bytes, 4, 3).expect("decode");
        assert_eq!(loaded, mask);
        assert!(MaskBuf::from_png(&bytes, 5, 3).is_err());
    }
}
