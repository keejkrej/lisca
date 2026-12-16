//! Source-pixel geometry shared by the overlay, selection and bbox export.
//! Match enumerateVisibleAlignGridPatterns in packages/utils/src/align-grid.ts.

use lisca::domain::AlignGridPatternBox;
use lisca_native::{AlignDriftV2, GridShapeV1, GridStateV2};
use rune::{color::hex, Color, LineCap, Shape};

pub(super) struct Layout {
    origin: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    pub patterns: Vec<AlignGridPatternBox>,
}

pub(super) fn layout(
    grid: &GridStateV2,
    drift: Option<&AlignDriftV2>,
    time: u32,
    (width, height): (u32, u32),
) -> Option<Layout> {
    let (width, height) = (f64::from(width), f64::from(height));
    let second_angle = grid.rotation
        + match grid.shape {
            GridShapeV1::Hex => std::f64::consts::FRAC_PI_3,
            GridShapeV1::Rect | GridShapeV1::Square => std::f64::consts::FRAC_PI_2,
        };
    let a = [
        grid.rotation.cos() * grid.spacing_a,
        grid.rotation.sin() * grid.spacing_a,
    ];
    let b = [
        second_angle.cos() * grid.spacing_b,
        second_angle.sin() * grid.spacing_b,
    ];
    let [dx, dy] = drift_at(drift, time);
    let origin = [width / 2.0 + grid.tx + dx, height / 2.0 + grid.ty + dy];
    let determinant = a[0] * b[1] - a[1] * b[0];
    if determinant.abs() < f64::EPSILON || !determinant.is_finite() {
        return None;
    }

    let half_w = grid.pattern_width.max(1.0) / 2.0;
    let half_h = grid.pattern_height.max(1.0) / 2.0;
    let mut lower = [f64::INFINITY; 2];
    let mut upper = [f64::NEG_INFINITY; 2];
    for x in [-half_w, width + half_w] {
        for y in [-half_h, height + half_h] {
            let x = x - origin[0];
            let y = y - origin[1];
            let coordinates = [
                (x * b[1] - y * b[0]) / determinant,
                (y * a[0] - x * a[1]) / determinant,
            ];
            for (axis, coordinate) in coordinates.into_iter().enumerate() {
                lower[axis] = lower[axis].min(coordinate.floor());
                upper[axis] = upper[axis].max(coordinate.ceil());
            }
        }
    }
    let columns = upper[0] - lower[0] + 1.0;
    let rows = upper[1] - lower[1] + 1.0;
    // Extremely dense or invalid grids must not monopolize the UI thread.
    if !(0.0..=16_384.0).contains(&(columns * rows)) {
        return None;
    }

    let mut patterns = Vec::new();
    let raw_width = grid.pattern_width.round().max(1.0);
    let raw_height = grid.pattern_height.round().max(1.0);
    for i in lower[0] as i32..=upper[0] as i32 {
        for j in lower[1] as i32..=upper[1] as i32 {
            let cx = origin[0] + f64::from(i) * a[0] + f64::from(j) * b[0];
            let cy = origin[1] + f64::from(i) * a[1] + f64::from(j) * b[1];
            // Math.round rounds negative ties towards positive infinity.
            let raw_x = (cx - half_w + 0.5).floor();
            let raw_y = (cy - half_h + 0.5).floor();
            let x = raw_x.clamp(0.0, width) as u32;
            let y = raw_y.clamp(0.0, height) as u32;
            let w = ((raw_x + raw_width).clamp(0.0, width) as u32).saturating_sub(x);
            let h = ((raw_y + raw_height).clamp(0.0, height) as u32).saturating_sub(y);
            if w > 0 && h > 0 {
                patterns.push(AlignGridPatternBox { i, j, x, y, w, h });
            }
        }
    }
    Some(Layout {
        origin,
        a,
        b,
        patterns,
    })
}

pub(super) fn scene(
    grid: &GridStateV2,
    drift: Option<&AlignDriftV2>,
    time: u32,
    (width, height): (u32, u32),
    excluded: impl Fn(i32, i32) -> bool,
) -> Option<Shape> {
    let Layout {
        origin,
        a,
        b,
        patterns,
    } = layout(grid, drift, time, (width, height))?;
    let blue = hex("#4497ff").expect("blue grid color");
    let red = hex("#f43f5e").expect("red grid color");
    let opacity = grid.opacity.clamp(0.0, 1.0) as f32;
    let mut shape = Shape::new().view_box(width as f32, height as f32);
    for AlignGridPatternBox { i, j, x, y, w, h } in patterns {
        let (x0, x1) = (x as f32, (x + w) as f32);
        let (y0, y1) = (y as f32, (y + h) as f32);
        let color = if excluded(i, j) { red } else { blue };
        let rectangle = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        shape = shape
            .fill(rectangle.to_vec(), color.alpha(opacity * 0.55))
            .stroke_with(
                rectangle.to_vec(),
                true,
                1.0,
                LineCap::Butt,
                color.alpha((opacity * 0.9).max(0.45)),
            );
    }

    let start = [origin[0] as f32, origin[1] as f32];
    for (basis, color) in [(a, "#f97316"), (b, "#22c55e")] {
        shape = shape.line(
            start,
            [(origin[0] + basis[0]) as f32, (origin[1] + basis[1]) as f32],
            2.0,
            LineCap::Round,
            hex(color).expect("axis color").alpha(0.95),
        );
    }
    let radius = width.min(height) as f32 * 0.006;
    let circle: Vec<_> = (0..24)
        .map(|step| {
            let radians = step as f32 * std::f32::consts::TAU / 24.0;
            [
                start[0] + radius * radians.cos(),
                start[1] + radius * radians.sin(),
            ]
        })
        .collect();
    Some(shape.stroke_with(circle, true, 2.0, LineCap::Round, Color::WHITE.alpha(0.9)))
}

pub(super) fn drift_at(drift: Option<&AlignDriftV2>, time: u32) -> [f64; 2] {
    let Some(drift) = drift else { return [0.0; 2] };
    let mut before = (drift.reference_time <= time).then_some((drift.reference_time, [0.0; 2]));
    let mut after = (drift.reference_time >= time).then_some((drift.reference_time, [0.0; 2]));
    for key in &drift.keyframes {
        if key.time <= time && before.is_none_or(|(last, _)| key.time >= last) {
            before = Some((key.time, [key.dx, key.dy]));
        }
        if key.time >= time && after.is_none_or(|(next, _)| key.time <= next) {
            after = Some((key.time, [key.dx, key.dy]));
        }
    }
    match (before, after) {
        (Some((t0, start)), Some((t1, end))) if t0 < t1 => {
            let u = f64::from(time - t0) / f64::from(t1 - t0);
            [
                start[0] + u * (end[0] - start[0]),
                start[1] + u * (end[1] - start[1]),
            ]
        }
        (Some((_, point)), _) | (_, Some((_, point))) => point,
        _ => [0.0; 2],
    }
}
