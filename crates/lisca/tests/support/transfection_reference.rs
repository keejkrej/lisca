//! Independent numeric references and tolerances for transfection parity tests.

/// Relative tolerance for trapezoidal AUC and masked-intensity metrics.
pub const AUC_REL_TOL: f64 = 1e-6;
/// Relative tolerance for fit parameters against noiseless analytic data.
pub const FIT_REL_TOL: f64 = 1e-5;
/// Relative tolerance for comparisons against the transfection Python CLI.
pub const FIT_CLI_REL_TOL: f64 = 2e-2;
const NUMERIC_ABS_FLOOR: f64 = 1e-12;

pub fn approx_eq(actual: f64, expected: f64, rel_tol: f64) -> bool {
    if !actual.is_finite() || !expected.is_finite() {
        return actual.is_finite() == expected.is_finite();
    }
    let scale = expected.abs().max(actual.abs()).max(NUMERIC_ABS_FLOOR);
    (actual - expected).abs() <= scale * rel_tol
}

/// transfection `compute_masked_roi_metrics` foreground/background reduction.
pub fn masked_roi_metrics(frame: &[f64], mask: &[bool]) -> (u32, f64, f64, f64) {
    assert_eq!(frame.len(), mask.len());
    let area = mask.iter().filter(|&&m| m).count() as u32;
    let intensity: f64 = frame
        .iter()
        .zip(mask.iter())
        .filter_map(|(value, &m)| m.then_some(*value))
        .sum();
    let background_pixels: Vec<f64> = frame
        .iter()
        .zip(mask.iter())
        .filter_map(|(value, &m)| (!m).then_some(*value))
        .collect();
    let background = if background_pixels.is_empty() {
        0.0
    } else {
        // Match transfection / lisca: median of non-mask pixels.
        let mut sorted = background_pixels;
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mid = sorted.len() / 2;
        if sorted.len().is_multiple_of(2) {
            (sorted[mid - 1] + sorted[mid]) * 0.5
        } else {
            sorted[mid]
        }
    };
    let corrected = intensity - f64::from(area) * background;
    (area, intensity, background, corrected)
}

/// transfection `integrate_trace` / `numpy.trapz` on `(t * interval, corrected)` pairs.
pub fn integrate_trace(times: &[f64], corrected: &[f64], interval: f64) -> f64 {
    if times.len() < 2 || times.len() != corrected.len() {
        return 0.0;
    }
    let mut pairs: Vec<(f64, f64)> = times
        .iter()
        .zip(corrected.iter())
        .map(|(&t, &y)| (t * interval, y))
        .collect();
    pairs.sort_by(|left, right| left.0.partial_cmp(&right.0).unwrap());
    let mut sum = 0.0;
    for window in pairs.windows(2) {
        let (t0, y0) = window[0];
        let (t1, y1) = window[1];
        sum += (t1 - t0) * (y0 + y1) * 0.5;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_trapz_matches_manual_integral() {
        let auc = integrate_trace(&[0.0, 1.0, 2.0], &[0.0, 2.0, 4.0], 1.0);
        assert!((auc - 4.0).abs() < 1e-9);
    }
}
