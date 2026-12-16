//! The Align selection preview scores the visible boxes on the displayed
//! source frame, independently of display contrast. See variation-exclude.ts.

use crate::domain::AlignGridPatternBox;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternScore {
    pub i: i32,
    pub j: i32,
    pub score: f64,
}

/// Fraction of foreground pixels in each non-empty, clipped box.
pub fn variation_scores(
    pixels: &[u16],
    width: u32,
    height: u32,
    boxes: &[AlignGridPatternBox],
) -> Vec<PatternScore> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h) != Some(pixels.len()) || boxes.is_empty() {
        return Vec::new();
    }
    let mut values = local_std(pixels, w, h);
    smooth(&mut values, w, h);
    let threshold = otsu(&values);
    let mut mask: Vec<u8> = values
        .into_iter()
        .map(|value| u8::from(value > threshold))
        .collect();
    fill_holes(&mut mask, w, h);
    boxes
        .iter()
        .filter_map(|b| {
            let x = b.x as usize;
            let y = b.y as usize;
            let right = b.x.saturating_add(b.w).min(width) as usize;
            let bottom = b.y.saturating_add(b.h).min(height) as usize;
            if x >= right || y >= bottom {
                return None;
            }
            let count: usize = (y..bottom)
                .map(|row| {
                    mask[row * w + x..row * w + right]
                        .iter()
                        .map(|&bit| usize::from(bit))
                        .sum::<usize>()
                })
                .sum();
            Some(PatternScore {
                i: b.i,
                j: b.j,
                score: count as f64 / ((bottom - y) * (right - x)) as f64,
            })
        })
        .collect()
}

// The web preview repeats the edge pixels. Maintain column sums for a 5x5
// moving window to avoid allocating full-size padded and integral images.
fn local_std(pixels: &[u16], w: usize, h: usize) -> Vec<f64> {
    let mut columns = vec![[0.0; 2]; w];
    let mut output = Vec::with_capacity(pixels.len());
    let row = |y: usize| &pixels[y * w..(y + 1) * w];
    let update = |columns: &mut [[f64; 2]], y: usize, sign: f64| {
        for (sum, &v) in columns.iter_mut().zip(row(y)) {
            let value = f64::from(v);
            sum[0] += sign * value;
            sum[1] += sign * value * value;
        }
    };
    for offset in 0_usize..5 {
        update(&mut columns, offset.saturating_sub(2).min(h - 1), 1.0);
    }
    for y in 0..h {
        if y > 0 {
            update(&mut columns, y.saturating_sub(3), -1.0);
            update(&mut columns, (y + 2).min(h - 1), 1.0);
        }
        let mut sum = [0.0; 2];
        for offset in 0_usize..5 {
            let column = columns[offset.saturating_sub(2).min(w - 1)];
            sum[0] += column[0];
            sum[1] += column[1];
        }
        for x in 0..w {
            let mean = sum[0] / 25.0;
            let variance: f64 = sum[1] / 25.0 - mean * mean;
            output.push(variance.max(0.0).sqrt());
            let left = columns[x.saturating_sub(2)];
            let right = columns[(x + 3).min(w - 1)];
            sum[0] += right[0] - left[0];
            sum[1] += right[1] - left[1];
        }
    }
    output
}

fn smooth(values: &mut [f64], w: usize, h: usize) {
    // Sigma 1 has a three-pixel radius. Pad before filtering so the library's
    // reflection boundary cannot affect the original pixels.
    let mut line = Vec::with_capacity(w.max(h) + 6);
    for (count, len, step, stride) in [(w, h, 1, w), (h, w, w, 1)] {
        for n in 0..count {
            let at = |i: usize| n * step + i * stride;
            line.clear();
            line.extend([values[at(0)]; 3]);
            line.extend((0..len).map(|i| values[at(i)]));
            line.extend([values[at(len - 1)]; 3]);
            let result = marray::sp::ndimage::gaussian_filter1d(&line, 1.0);
            for i in 0..len {
                values[at(i)] = result[i + 3];
            }
        }
    }
}

// Use the centers of the 256 bins for floating-point data. The detector
// has a separate intensity histogram and different bin boundaries.
fn otsu(values: &[f64]) -> f64 {
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if max <= min {
        return min;
    }
    let mut bins = [0.0; 256];
    let scale = 256.0 / (max - min);
    for &value in values {
        bins[(((value - min) * scale) as usize).min(255)] += 1.0;
    }
    let center = |i: usize| min + (max - min) * (i as f64 + 0.5) / 256.0;
    let total: f64 = bins
        .iter()
        .enumerate()
        .map(|(i, count)| center(i) * count)
        .sum();
    let (mut n, mut sum, mut best, mut threshold) = (0.0, 0.0, -1.0, min);
    for (i, count) in bins.into_iter().enumerate() {
        n += count;
        sum += count * center(i);
        let rest = values.len() as f64 - n;
        if n == 0.0 || rest == 0.0 {
            continue;
        }
        let variance = n * rest * (sum / n - (total - sum) / rest).powi(2);
        if variance > best {
            best = variance;
            threshold = center(i);
        }
    }
    threshold
}

fn fill_holes(mask: &mut [u8], w: usize, h: usize) {
    let mut queue = std::collections::VecDeque::new();
    let mut visit = |queue: &mut std::collections::VecDeque<usize>, index: usize| {
        if mask[index] == 0 {
            mask[index] = 2;
            queue.push_back(index);
        }
    };
    for x in 0..w {
        visit(&mut queue, x);
        visit(&mut queue, (h - 1) * w + x);
    }
    for y in 0..h {
        visit(&mut queue, y * w);
        visit(&mut queue, y * w + w - 1);
    }
    while let Some(i) = queue.pop_front() {
        if i >= w {
            visit(&mut queue, i - w);
        }
        if i + w < w * h {
            visit(&mut queue, i + w);
        }
        if i % w != 0 {
            visit(&mut queue, i - 1);
        }
        if i % w + 1 < w {
            visit(&mut queue, i + 1);
        }
    }
    for value in mask {
        *value = u8::from(*value != 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_web_variation_preview_on_clipped_edges_flat_and_textured_frames() {
        let boxes: Vec<_> = (0..4)
            .map(|i| AlignGridPatternBox {
                i: i % 2,
                j: i / 2,
                x: (i % 2) as u32 * 10,
                y: (i / 2) as u32 * 10,
                w: 10,
                h: 10,
            })
            .collect();
        let scores = |f: fn(usize, usize) -> u16| {
            let pixels = (0..400).map(|i| f(i % 20, i / 20)).collect::<Vec<_>>();
            variation_scores(&pixels, 20, 20, &boxes)
                .iter()
                .map(|s| s.score)
                .collect::<Vec<_>>()
        };
        // Golden fractions from computeVariationExcludePreview, in box order.
        assert_eq!(scores(|_, _| 40), [0.0; 4]);
        assert_eq!(
            scores(|x, y| if (12..18).contains(&x) && (2..8).contains(&y) {
                220
            } else {
                100
            }),
            [0.0, 0.99, 0.0, 0.0]
        );
        assert_eq!(
            scores(|x, y| (((x * x + 97 * y) % 313) * x * y % 23019) as u16),
            [0.18, 0.77, 0.77, 1.0]
        );
        assert_eq!(
            scores(|x, y| if x == 0 && y < 5 { u16::MAX } else { 0 }),
            [0.2, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            variation_scores(&[7], 1, 1, &boxes),
            vec![PatternScore {
                i: 0,
                j: 0,
                score: 0.0
            }]
        );
    }
}
