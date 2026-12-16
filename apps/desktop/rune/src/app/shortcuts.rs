//! Window-local Studio shortcuts. Actions use the same commands and guards as the stage controls.

use rune::{Key, KeyEvent, Mods, PhysicalKeyCode, Tx};

use super::{Desktop, Route, ShellDialog};
use crate::annotate;

fn primary_only(mods: Mods) -> bool {
    let primary = if cfg!(target_os = "macos") {
        (mods.cmd || mods.logo) && !mods.ctrl
    } else {
        (mods.cmd || mods.ctrl) && !mods.logo
    };
    primary && !mods.alt && !mods.shift
}

pub(crate) fn adjacent_tag(tags: &[u32], current: u32, forward: bool) -> Option<u32> {
    let index = tags.iter().position(|&tag| tag == current)?;
    let next = if forward {
        index + 1
    } else {
        index.checked_sub(1)?
    };
    tags.get(next).copied()
}

fn digit(key: &str) -> Option<usize> {
    match key.as_bytes() {
        [n @ b'1'..=b'9'] => Some(usize::from(n - b'1')),
        _ => None,
    }
}

fn shifted_digit(tx: &Tx) -> Option<usize> {
    use PhysicalKeyCode::*;
    let keys = [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    keys.into_iter()
        .position(|key| Some(key) == tx.physical_key())
}

fn focus_is_editing_annotation(tx: &Tx) -> bool {
    matches!(
        tx.focused(),
        Some("annotate-label-name" | "annotate-label-color")
    )
}

fn focus_is_editing_align(tx: &Tx) -> bool {
    matches!(
        tx.focused(),
        Some(
            "align-offset-x"
                | "align-offset-y"
                | "align-rotation"
                | "align-spacing-x"
                | "align-spacing-y"
                | "align-pattern-width"
                | "align-pattern-height"
                | "drift-dx"
                | "drift-dy"
        )
    )
}

impl Desktop {
    /// Also used in capture phase so stage shortcuts are seen before a focused slider.
    pub(super) fn handle_command_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !primary_only(event.mods) {
            return false;
        }
        let route = self.route();
        let key = match &event.key {
            Key::Command(c) => c.to_ascii_lowercase(),
            _ => '\0',
        };
        let tasks = key == 't' && matches!(route, Route::Annotate | Route::Analysis);
        if tasks && matches!(self.shell.dialog, Some(ShellDialog::Tasks)) {
            if !tx.key_repeat() {
                self.shell.dialog = None;
            }
            return true;
        }
        if self.shortcut_blocked() {
            return false;
        }
        let direction = match event.key {
            Key::Left => Some(false),
            Key::Right => Some(true),
            _ => None,
        };
        let target = match key {
            '1'..='5' => Route::WORKFLOW.get(key as usize - '1' as usize).copied(),
            _ if Route::WORKFLOW.contains(&route) => match event.key {
                Key::Up => route.previous(),
                Key::Down => route.next(),
                _ => None,
            },
            _ => None,
        };
        if let Some(target) = target {
            if !tx.key_repeat() {
                self.select_workflow_step(target);
            }
            return true;
        }
        if !Route::WORKFLOW.contains(&route) {
            return false;
        }
        let action: fn(&mut Self, &mut Tx) = match (route, key, direction) {
            (_, 'e', _) => |s, _| s.shell.expert = !s.shell.expert,
            (_, 't', _) if tasks => |s, _| s.open_tasks(),
            (Route::Assay, 'o', _) if !self.workspace.loading => Self::open_workspace_dialog,
            (Route::Assay, 'n', _) if !self.workspace.loading => |s, _| s.new_assay(),
            (Route::Metadata, 's', _) if self.metadata.can_save(self.workspace.path.is_some()) => {
                |s, _| s.save_metadata()
            }
            (Route::Align, 's', _) if self.align.can_save_grid() => |s, _| s.save_alignment(),
            (Route::Align, 'c', _)
                if !focus_is_editing_align(tx) && self.align.can_begin_crop() =>
            {
                |s, _| s.start_crop()
            }
            (Route::Align, _, Some(false))
                if !focus_is_editing_align(tx) && self.align.can_step_position(false) =>
            {
                |s, _| s.align_step_position(false)
            }
            (Route::Align, _, Some(true))
                if !focus_is_editing_align(tx) && self.align.can_step_position(true) =>
            {
                |s, _| s.align_step_position(true)
            }
            (Route::Annotate, 's', _) if self.annotate.can_save(self.workspace.path.is_some()) => {
                |s, _| s.save_annotation()
            }
            (Route::Annotate, 'a', _) if !focus_is_editing_annotation(tx) && self.can_analyze() => {
                |s, _| s.analyze_from_annotate()
            }
            (Route::Annotate, _, Some(false))
                if !focus_is_editing_annotation(tx) && self.annotate.can_step_roi(false) =>
            {
                |s, _| s.step_annotate_roi(false)
            }
            (Route::Annotate, _, Some(true))
                if !focus_is_editing_annotation(tx) && self.annotate.can_step_roi(true) =>
            {
                |s, _| s.step_annotate_roi(true)
            }
            _ => return false,
        };
        if !tx.key_repeat() {
            action(self, tx);
        }
        true
    }

    pub(crate) fn handle_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if matches!(event.key, Key::Modifier { .. }) {
            let held = event.mods.primary();
            if self.shell.shortcut_modifier_held == held {
                return false;
            }
            self.shell.shortcut_modifier_held = held;
            return true;
        }
        if self.handle_command_key(event, tx) {
            return true;
        }
        let mods = event.mods;
        if mods.primary() || mods.ctrl || mods.alt || mods.logo || self.shortcut_blocked() {
            return false;
        }
        let route = self.route();
        if (route == Route::Annotate && focus_is_editing_annotation(tx))
            || (route == Route::Align && focus_is_editing_align(tx))
        {
            return false;
        }
        if mods.shift {
            return match route {
                Route::Annotate if !tx.key_repeat() => shifted_digit(tx)
                    .is_some_and(|index| annotate::select_label_shortcut(self, index)),
                Route::Align => self.align.viewport_zoom_key(&event.key),
                _ => false,
            };
        }
        let frame_step = match &event.key {
            Key::Left => Some(false),
            Key::Right => Some(true),
            Key::Text(text) if matches!(text.as_str(), "[" | ",") => Some(false),
            Key::Text(text) if matches!(text.as_str(), "]" | ".") => Some(true),
            _ => None,
        };
        if let Some(forward) = frame_step {
            match route {
                Route::Align if self.align.can_step_frame(forward) => {
                    self.align_step_time(forward);
                    return true;
                }
                Route::Annotate => return annotate::step_frame_shortcut(self, forward),
                _ => {}
            }
        }
        match route {
            Route::Align => self.align.viewport_zoom_key(&event.key),
            Route::Annotate => match &event.key {
                Key::Text(key) => {
                    digit(key).is_some_and(|index| self.annotate.select_tool_shortcut(index))
                }
                _ => false,
            },
            Route::Analysis => match &event.key {
                Key::Text(key) => digit(key)
                    .is_some_and(|index| crate::analysis::select_view_shortcut(self, index)),
                _ => false,
            },
            _ => false,
        }
    }

    fn shortcut_blocked(&self) -> bool {
        self.shell.dialog.is_some()
            || self.shell.leave.is_some()
            || self.shell.crop_prompt.is_some()
            || self.align.variation.preview.is_some()
            || self.workspace.dialog.is_some()
    }
}
