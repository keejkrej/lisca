//! The Task Center: one view of the shared runtime's scheduler.
//!
//! Rows and step details come straight from `NativeRuntime::list_tasks` and
//! `task`; commands (cancel, dismiss, retry/cancel a step) are the scheduler's
//! typed transitions, including their conflict errors.

use rune::tok::{space, type_};
use rune::{col, row, text, El, ScrollSpec};

use lisca_native::runtime::{
    StepDetailV1, StepStatusV1, TaskDetailV1, TaskStatusV1, TaskSummaryV1,
};
use lisca_native::{NativeError, NativeInterface, NativeRuntime};

use crate::ui::{self, Paint};

#[derive(Default)]
pub struct TaskCenterState {
    pub tasks: Vec<TaskSummaryV1>,
    pub selected: Option<TaskDetailV1>,
    pub selected_id: Option<String>,
    pub error: Option<String>,
    pub last_refresh: f64,
    pub auto_refresh: bool,
}

impl TaskCenterState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Refresh the list and keep the selected detail aligned with it.
    pub fn refresh(&mut self, core: &NativeRuntime, now: f64) -> bool {
        self.last_refresh = now;
        match core.list_tasks() {
            Ok(tasks) => {
                self.error = None;
                let changed = self.tasks != tasks;
                self.tasks = tasks;
                if let Some(id) = self.selected_id.clone() {
                    self.reload_selected(core, &id);
                }
                changed
            }
            Err(error) => {
                self.error = Some(format!("{error}"));
                false
            }
        }
    }

    pub fn select(&mut self, core: &NativeRuntime, task_id: String) -> bool {
        let changed = self.selected_id.as_deref() != Some(task_id.as_str());
        self.selected_id = Some(task_id.clone());
        self.reload_selected(core, &task_id);
        changed
    }

    fn reload_selected(&mut self, core: &NativeRuntime, task_id: &str) {
        match core.task(task_id) {
            Ok(detail) => {
                self.error = None;
                self.selected = Some(detail);
            }
            Err(error) => {
                self.selected = None;
                self.error = Some(format!("{error}"));
            }
        }
    }

    pub fn accept_task(&mut self, detail: TaskDetailV1) -> bool {
        let changed = self.selected.as_ref() != Some(&detail);
        self.selected_id = Some(detail.task.task_id.clone());
        self.selected = Some(detail);
        changed
    }

    pub fn command_error(&mut self, error: NativeError) {
        self.error = Some(format!("{error}"));
    }

    pub fn has_active(&self) -> bool {
        self.tasks.iter().any(|task| !task.status.is_terminal())
    }
}

fn status_color(p: Paint, status: TaskStatusV1) -> rune::Color {
    match status {
        TaskStatusV1::Completed => p.t.success,
        TaskStatusV1::Failed | TaskStatusV1::Cancelled => rune::oklch(0.62, 0.19, 24.0),
        _ => p.t.text_secondary,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TaskScope {
    All,
    Crop,
    Analysis,
}

impl TaskScope {
    pub(crate) fn includes(self, kind: &str) -> bool {
        match self {
            Self::All => true,
            Self::Crop => kind == "crop-roi",
            Self::Analysis => kind.starts_with("analysis/"),
        }
    }

    fn empty(self) -> (&'static str, &'static str) {
        match self {
            Self::All => ("No tasks yet", "Background computations will appear here."),
            Self::Crop => ("No crop tasks yet", "ROI cropping tasks will appear here."),
            Self::Analysis => (
                "No analysis tasks yet",
                "Long-running analysis computations will appear here.",
            ),
        }
    }
}

fn view(s: &TaskCenterState, p: Paint, scope: TaskScope) -> El {
    let mut content = col().w_full().gap(space::S3);
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "tasks-error", error.clone()));
    }

    if !s.tasks.iter().any(|task| scope.includes(&task.kind)) {
        let (heading, description) = scope.empty();
        return content.child(
            col()
                .key("tasks-list")
                .w_full()
                .min_h(180.0)
                .center()
                .gap(12.0)
                .child(ui::body(p, heading))
                .child(ui::dim(p, description)),
        );
    }

    content = content.child(
        row()
            .key("tasks-header")
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                true,
                ui::button(p, "tasks-refresh", "Refresh", true, false),
                |s, _| s.refresh_tasks(),
            ))
            .child(ui::press_if(
                true,
                ui::chip(
                    p,
                    "tasks-auto",
                    if s.auto_refresh {
                        "Auto refresh: on"
                    } else {
                        "Auto refresh: off"
                    },
                    s.auto_refresh,
                ),
                |s, _| s.toggle_task_auto_refresh(),
            )),
    );

    let mut list = col().w_full().gap(2.0);
    for task in s.tasks.iter().filter(|task| scope.includes(&task.kind)) {
        let selected = s.selected_id.as_deref() == Some(task.task_id.as_str());
        let id = task.task_id.clone();
        list = list.child(
            row()
                .key(format!("task-{}", task.task_id))
                .w_full()
                .gap(space::S2)
                .padding(space::S2)
                .radius(6.0)
                .fill(if selected {
                    p.t.selected_surface
                } else {
                    p.t.layer
                })
                .hover_fill(p.t.selected_surface)
                .press_fill(p.t.selected_surface)
                .on_press(move |s: &mut crate::Desktop| s.select_task(id.clone()))
                .role("toggle")
                .focusable(true)
                .press_on_return()
                .checked(selected)
                .label(task.task_id.clone())
                .child(
                    text(if selected { "▾" } else { "▸" })
                        .font(type_::LABEL)
                        .color(p.t.text_secondary)
                        .w(12.0),
                )
                .child(
                    text(task.kind.clone())
                        .font(rune::TextStyle {
                            weight: if selected { 600.0 } else { type_::BODY.weight },
                            ..type_::BODY
                        })
                        .color(p.t.text)
                        .w(214.0)
                        .truncate(),
                )
                .child(
                    text(task.status.as_str())
                        .font(type_::LABEL)
                        .color(status_color(p, task.status))
                        .w(110.0),
                )
                .child(
                    text(format!(
                        "{}/{}",
                        task.progress.completed, task.progress.total
                    ))
                    .font(type_::LABEL)
                    .color(p.t.text_secondary)
                    .w(70.0),
                )
                .child(
                    text(task.workspace_path.clone())
                        .font(type_::LABEL)
                        .color(p.t.text_secondary)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }
    content = content.child(ui::card(p, "tasks-list").child(list));

    if let Some(detail) = s
        .selected
        .as_ref()
        .filter(|detail| scope.includes(&detail.task.kind))
    {
        content = content.child(detail_view(detail, p));
    }
    content
}

fn detail_view(detail: &TaskDetailV1, p: Paint) -> El {
    let mut section = ui::card(p, "tasks-detail")
        .child(ui::heading(p, format!("Task · {}", detail.task.kind)))
        .child(ui::field_row(p, "Id", detail.task.task_id.clone()))
        .child(ui::field_row(p, "Status", detail.task.status.as_str()))
        .child(ui::field_row(
            p,
            "Workspace",
            detail.task.workspace_path.clone(),
        ))
        .child(
            row()
                .w_full()
                .gap(space::S2)
                .child(ui::press_if(
                    !detail.task.status.is_terminal(),
                    ui::button(p, "tasks-cancel", "Cancel task", true, false),
                    |s, _| s.cancel_selected_task(),
                ))
                .child(ui::press_if(
                    detail.task.status.is_terminal(),
                    ui::button(p, "tasks-dismiss", "Dismiss", true, false),
                    |s, _| s.dismiss_selected_task(),
                )),
        );
    if detail.task.status == TaskStatusV1::PartiallyComplete && detail.task.progress.completed > 0 {
        section = section.child(ui::dim(
            p,
            format!(
                "{} of {} steps already finished and are saved. Retry failed steps below, or click Dismiss to continue with the completed results.",
                detail.task.progress.completed, detail.task.progress.total
            ),
        ));
    }
    let mut steps = col().w_full().gap(3.0);
    for step in &detail.steps {
        steps = steps.child(step_view(step, p));
    }
    section.child(steps)
}

fn step_view(step: &StepDetailV1, p: Paint) -> El {
    let mut line = row()
        .key(format!("step-{}", step.step_id))
        .w_full()
        .gap(space::S2)
        .child(
            text(step.step_kind.clone())
                .font(type_::LABEL)
                .color(p.t.text)
                .w(360.0)
                .truncate(),
        )
        .child(text(step.status.as_str()).font(type_::LABEL).color(
            if matches!(step.status, StepStatusV1::Failed | StepStatusV1::Cancelled) {
                rune::oklch(0.62, 0.19, 24.0)
            } else {
                p.t.text_secondary
            },
        ));
    if let Some(error) = step
        .attempts
        .last()
        .and_then(|attempt| attempt.error.as_ref())
    {
        line = line.child(
            text(format!("{}: {}", error.code, error.message))
                .font(type_::LABEL)
                .color(rune::oklch(0.62, 0.19, 24.0))
                .grow(1.0)
                .truncate(),
        );
    }
    match step.status {
        StepStatusV1::Failed | StepStatusV1::Cancelled => {
            let step_id = step.step_id.clone();
            line = line.child(ui::press_if(
                true,
                ui::button(
                    p,
                    format!("step-retry-{}", step.step_id),
                    "Retry",
                    true,
                    false,
                ),
                move |s, _| s.retry_task_step(step_id.clone()),
            ));
        }
        StepStatusV1::Queued | StepStatusV1::Blocked | StepStatusV1::Running => {
            let step_id = step.step_id.clone();
            line = line.child(ui::press_if(
                true,
                ui::button(
                    p,
                    format!("step-cancel-{}", step.step_id),
                    "Cancel step",
                    true,
                    false,
                ),
                move |s, _| s.cancel_task_step(step_id.clone()),
            ));
        }
        _ => {}
    }
    line
}

pub fn page(s: &TaskCenterState, p: Paint) -> El {
    scoped_page(s, p, TaskScope::All)
}

pub(crate) fn scoped_page(s: &TaskCenterState, p: Paint, scope: TaskScope) -> El {
    col()
        .key("tasks-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, scope))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::runtime::{TaskAttentionV1, TaskProgressV1};

    fn summary(id: &str, status: TaskStatusV1) -> TaskSummaryV1 {
        TaskSummaryV1 {
            active_step_kind: None,
            attention: TaskAttentionV1::None,
            created_at_ms: 0,
            kind: "crop-roi".to_string(),
            mutating: true,
            progress: TaskProgressV1::default(),
            status,
            task_id: id.to_string(),
            updated_at_ms: 1,
            work_progress: None,
            workspace_id: "w".to_string(),
            workspace_path: "/w".to_string(),
        }
    }

    #[test]
    fn a_terminal_task_is_not_active_and_a_running_one_is() {
        let mut state = TaskCenterState::default();
        state.tasks = vec![summary("a", TaskStatusV1::Completed)];
        assert!(!state.has_active());
        state.tasks.push(summary("b", TaskStatusV1::Running));
        assert!(state.has_active());
    }
}
