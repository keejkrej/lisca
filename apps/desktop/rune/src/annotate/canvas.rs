//! Pointer gestures are previews until release, so cancelling a stroke cannot
//! modify the mask and one drag produces one undo entry.

use rune::{color::hex, el, Color, Drag, El, LineCap, Phase, Shape};

use super::{
    AnnotateState, AnnotationLabelV2, AnnotationMode, FrameV1, Paint, SmartSegmentPointV2, Tool,
};

#[derive(Default)]
pub(super) struct Editor {
    path: Vec<[f32; 2]>,
    magnified: bool,
    pan: [f32; 2],
    origin: [f32; 2],
}

pub(super) fn label_color(label: &AnnotationLabelV2) -> Color {
    let code = label.color.trim();
    code.is_ascii()
        .then(|| hex(code))
        .flatten()
        .unwrap_or_else(|| hex("#22c55e").expect("default label color"))
}

impl AnnotateState {
    pub(crate) fn reset_prompts(&mut self) {
        self.points.clear();
        self.smart_error = None;
        self.smart_token = 0;
    }

    pub(crate) fn select_tool(&mut self, tool: Tool) {
        self.canvas.path.clear();
        match tool {
            Tool::Magnifier => {
                self.canvas.magnified = !self.canvas.magnified;
                self.canvas.pan = [0.0; 2];
            }
            Tool::Erase => {}
            _ => self.family = tool,
        }
        self.tool = tool;
    }

    fn edit_family(&self) -> Tool {
        if self.tool == Tool::Erase {
            self.family
        } else {
            self.tool
        }
    }

    fn edit_class(&self) -> u8 {
        if self.tool == Tool::Erase {
            0
        } else {
            self.active_label_value()
        }
    }

    fn local_point(&self, x: f32, y: f32, w: f32, h: f32) -> Option<[f32; 2]> {
        if self.frame_loading || w <= 0.0 || h <= 0.0 {
            return None;
        }
        let frame = self.frame.as_ref()?;
        Some([
            (x / w).clamp(0.0, 1.0) * frame.width as f32,
            (y / h).clamp(0.0, 1.0) * frame.height as f32,
        ])
    }

    fn prompt(&mut self, [x, y]: [f32; 2]) -> bool {
        if self.smart_token != 0 {
            return false;
        }
        let Some(frame) = &self.frame else {
            return false;
        };
        let x = f64::from(x.min(frame.width.saturating_sub(1) as f32));
        let y = f64::from(y.min(frame.height.saturating_sub(1) as f32));
        if self.tool == Tool::Erase {
            let radius = (f64::from(frame.width.min(frame.height)) / 25.0).clamp(1.5, 10.0);
            let hit = self
                .points
                .iter()
                .enumerate()
                .map(|(index, point)| (index, (point.x - x).hypot(point.y - y)))
                .filter(|(_, distance)| *distance <= radius)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((index, _)) = hit {
                self.points.remove(index);
                if !self.points.iter().any(|point| point.label == 1) {
                    self.reset_prompts();
                    let class = self.active_label_value();
                    if self
                        .mask
                        .as_ref()
                        .is_some_and(|mask| mask.pixels.contains(&class))
                    {
                        self.remember_edit();
                        if let Some(mask) = self.mask.as_mut() {
                            for pixel in &mut mask.pixels {
                                if *pixel == class {
                                    *pixel = 0;
                                }
                            }
                        }
                        self.mark_dirty();
                        self.repaint();
                    }
                }
                return true;
            }
            if self.points.is_empty() {
                return false;
            }
        }
        self.points.push(SmartSegmentPointV2 {
            x,
            y,
            label: u32::from(self.tool != Tool::Erase),
        });
        true
    }

    /// Interactions from a single pointer click or the desktop controller.
    pub fn interact(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some([x, y]) = self.local_point(x, y, w, h) else {
            return false;
        };
        match self.edit_family() {
            Tool::Point => self.prompt([x, y]),
            Tool::Brush => {
                let class = self.edit_class();
                let Some(mask) = &mut self.mask else {
                    return false;
                };
                mask.brush(x, y, self.brush_size, class);
                self.mark_dirty();
                self.repaint();
                true
            }
            _ => false,
        }
    }

    fn commit_stroke(&mut self, points: &[[f32; 2]]) {
        let Some(mut next) = self.mask.clone() else {
            return;
        };
        let class = self.edit_class();
        match self.edit_family() {
            Tool::Lasso => next.polygon(points, class),
            Tool::Brush => {
                let Some(&[mut x, mut y]) = points.first() else {
                    return;
                };
                let radius = self.brush_size;
                next.brush(x, y, radius, class);
                for &[u, v] in &points[1..] {
                    let distance = (u - x).hypot(v - y);
                    let steps = (distance / (radius / 2.0).max(1.0)).ceil() as usize;
                    for step in 1..=steps {
                        let t = step as f32 / steps as f32;
                        next.brush(x + t * (u - x), y + t * (v - y), radius, class);
                    }
                    x = u;
                    y = v;
                }
            }
            _ => return,
        }
        if self.mask.as_ref() != Some(&next) {
            self.remember_edit();
            self.reset_prompts();
            self.mask = Some(next);
            self.mark_dirty();
            self.repaint();
        }
    }

    fn drag(&mut self, drag: &Drag) -> bool {
        if drag.cancelled() {
            self.canvas.path.clear();
            if self.tool == Tool::Magnifier {
                self.canvas.pan = self.canvas.origin;
            }
            return false;
        }
        let Some(point) = self.local_point(drag.x, drag.y, drag.w, drag.h) else {
            return false;
        };
        if self.tool == Tool::Magnifier {
            if drag.phase == Phase::Down {
                self.canvas.origin = self.canvas.pan;
            }
            if self.canvas.magnified {
                self.canvas.pan = [
                    (self.canvas.origin[0] + drag.dx).clamp(-drag.w / 2.0, drag.w / 2.0),
                    (self.canvas.origin[1] + drag.dy).clamp(-drag.h / 2.0, drag.h / 2.0),
                ];
            }
            return false;
        }
        if self.labels.is_empty() && self.tool != Tool::Erase {
            return false;
        }
        if self.edit_family() == Tool::Point {
            return drag.phase == Phase::Down && self.prompt(point) && !self.points.is_empty();
        }
        if drag.phase == Phase::Down {
            self.canvas.path.clear();
        } else if self.canvas.path.is_empty() {
            return false;
        }
        if self.canvas.path.last() != Some(&point) {
            self.canvas.path.push(point);
        }
        if drag.phase == Phase::Up {
            let path = std::mem::take(&mut self.canvas.path);
            self.commit_stroke(&path);
        }
        false
    }
}

pub(super) fn view(s: &AnnotateState, p: Paint, frame: &FrameV1) -> El {
    let (width, height) = (frame.width as f32, frame.height.max(1) as f32);
    let mut canvas = el()
        .key("annotate-canvas")
        .aspect_fit(width / height)
        .fill(p.t.control_track)
        .pixels(&s.image)
        .image_filter(rune::ImageFilter::Nearest)
        .role("img")
        .label("ROI annotation canvas");
    if s.mode == AnnotationMode::Segmentation {
        let zoom = if s.canvas.magnified { 2.0 } else { 1.0 };
        canvas = canvas
            .scale(zoom)
            .offset(s.canvas.pan[0], s.canvas.pan[1])
            .clip_soft(0.0)
            .on_drag(|state: &mut crate::Desktop, drag, tx| {
                if state.annotate.drag(drag) {
                    state.run_smart_segment();
                }
                tx.instant();
            });
        let smart = s.edit_family() == Tool::Point;
        if !s.canvas.path.is_empty() || (smart && !s.points.is_empty()) {
            let mut scene = Shape::new().view_box(width, height);
            if smart {
                let r = (width.min(height) / 25.0).clamp(0.5, 10.0);
                for marker in &s.points {
                    let color = if marker.label == 1 {
                        "#22c55e"
                    } else {
                        "#f43f5e"
                    };
                    let disk = (0..20)
                        .map(|i| {
                            let angle = std::f32::consts::TAU * i as f32 / 20.0;
                            [
                                marker.x as f32 + r * angle.cos(),
                                marker.y as f32 + r * angle.sin(),
                            ]
                        })
                        .collect::<Vec<_>>();
                    scene = scene.fill(disk.clone(), hex(color).unwrap()).stroke_with(
                        disk,
                        true,
                        r * 0.2,
                        LineCap::Round,
                        Color::WHITE,
                    );
                }
            } else {
                let lasso = s.edit_family() == Tool::Lasso;
                let color = if s.tool == Tool::Erase {
                    Color::WHITE
                } else {
                    s.labels
                        .get(usize::from(s.active_label_value() - 1))
                        .map_or(p.accent, label_color)
                };
                let thickness = if lasso {
                    width.min(height) / 200.0
                } else {
                    2.0 * s.brush_size
                };
                let mut path = s.canvas.path.clone();
                if path.len() == 1 {
                    path.push([path[0][0] + 0.001, path[0][1]]);
                }
                scene = scene.stroke_with(path, lasso, thickness, LineCap::Round, color.alpha(0.8));
            }
            canvas = canvas.child(
                rune::canvas(scene)
                    .key("annotate-preview")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .inert(),
            );
        }
    }
    el().w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .clip_soft(0.0)
        .child(canvas)
}
