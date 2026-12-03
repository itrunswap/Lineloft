use super::*;
use gpui::{EntityId, Global};
use task::TaskTabKind;
use ui::{IconWithIndicator, Indicator};
use workspace::item::DockTab;

#[derive(Default)]
struct SessionNumbers(Vec<NumberedSession>);

impl Global for SessionNumbers {}

struct NumberedSession {
    workspace: EntityId,
    view: WeakEntity<TerminalView>,
    task: Option<(String, Option<PathBuf>)>,
    number: usize,
}

fn task_title(task: &task::SpawnInTerminal) -> &str {
    task.tab
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if task.full_label.is_empty() {
                &task.label
            } else {
                &task.full_label
            }
        })
}

impl TerminalView {
    pub(super) fn register_dock_tab(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.entity_id();
        let view = self.self_handle.clone();
        let task = self.terminal.read(cx).task().map(|state| {
            let task = &state.spawned_task;
            (
                task_title(task).to_owned(),
                task.tab.module.as_ref().or(task.cwd.as_ref()).cloned(),
            )
        });
        let sessions = &mut cx.default_global::<SessionNumbers>().0;
        sessions.retain(|session| session.view.is_upgradable());
        if sessions.iter().any(|session| {
            session.view == view && session.workspace == workspace && session.task == task
        }) {
            return;
        }
        sessions.retain(|session| session.view != view);
        let number = sessions
            .iter()
            .filter(|session| session.workspace == workspace && session.task == task)
            .map(|session| session.number)
            .max()
            .unwrap_or(0)
            + 1;
        sessions.push(NumberedSession {
            workspace,
            view,
            task,
            number,
        });
        self.dock_number = Some(number);
        cx.emit(ItemEvent::UpdateTab);
        cx.notify();
    }

    fn shell_tab_title(&self, cx: &App) -> String {
        if let Some(title) = self.terminal.read(cx).profile_title() {
            return title.to_owned();
        }
        let label = gpui::i18n::translate(cx, "Terminal");
        match self.dock_number {
            Some(n) if n > 1 => format!("{label} {n}"),
            _ => label.into(),
        }
    }

    pub(super) fn default_rename_title(&self, cx: &App) -> String {
        if self.dock_number.is_some() && settings::ActiveWorkbenchUi::is_fleet(cx) {
            self.shell_tab_title(cx)
        } else {
            self.terminal.read(cx).title(true)
        }
    }

    pub(super) fn dock_tab_presentation(&self, cx: &App) -> DockTab {
        let terminal = self.terminal.read(cx);
        if let Some(state) = terminal.task() {
            let task = &state.spawned_task;
            let icon = match task.tab.kind {
                TaskTabKind::Maven => {
                    Icon::from_path("icons/file_icons/lineloft_maven.svg").color(Color::Accent)
                }
                TaskTabKind::Gradle => Icon::new(IconName::ToolHammer),
                TaskTabKind::Node => Icon::from_path("icons/file_icons/package.svg"),
                TaskTabKind::Java => Icon::from_path("icons/file_icons/lineloft_java.svg"),
                TaskTabKind::Go => Icon::from_path("icons/file_icons/go.svg"),
                TaskTabKind::Python => Icon::from_path("icons/file_icons/python.svg"),
                TaskTabKind::Command => Icon::new(IconName::PlayFilled),
            };
            let indicator = match state.status {
                _ if state.is_cancelled() => {
                    Some(Indicator::icon(Icon::new(IconName::Stop)).color(Color::Muted))
                }
                TaskStatus::Running => Some(Indicator::dot().color(Color::Accent)),
                TaskStatus::Completed { success: true } => {
                    Some(Indicator::icon(Icon::new(IconName::Check)).color(Color::Success))
                }
                TaskStatus::Completed { success: false } => {
                    Some(Indicator::icon(Icon::new(IconName::Close)).color(Color::Error))
                }
                TaskStatus::Unknown => None,
            };
            return DockTab {
                title: task_title(task).to_owned().into(),
                directory: task
                    .tab
                    .module
                    .as_ref()
                    .or(task.cwd.as_ref())
                    .map(|path| path.to_string_lossy().replace('\\', "/").into()),
                instance: self.dock_number.unwrap_or(1),
                icon: IconWithIndicator::new(icon.size(IconSize::XSmall), indicator)
                    .into_any_element(),
                rename: None,
                editor: None,
            };
        }
        let view = self.self_handle.clone();
        DockTab {
            title: self
                .custom_title
                .clone()
                .unwrap_or_else(|| self.shell_tab_title(cx))
                .into(),
            directory: None,
            instance: 1,
            icon: Icon::new(IconName::TerminalAlt)
                .size(IconSize::XSmall)
                .into_any_element(),
            rename: Some(Box::new(move |window, cx| {
                let view = view.clone();
                window.defer(cx, move |window, cx| {
                    if let Some(view) = view.upgrade() {
                        view.update(cx, |view, cx| {
                            view.rename_terminal(&RenameTerminal, window, cx)
                        });
                    }
                });
            })),
            editor: self.rename_input(),
        }
    }

    pub(super) fn rename_input(&self) -> Option<AnyElement> {
        let editor = self.rename_editor.clone()?;
        let confirm = self.self_handle.clone();
        let cancel = self.self_handle.clone();
        Some(
            div()
                .size_full()
                .child(editor)
                .on_action(move |_: &menu::Confirm, window, cx| {
                    if let Some(view) = confirm.upgrade() {
                        view.update(cx, |view, cx| view.finish_renaming(true, window, cx));
                    }
                })
                .on_action(move |_: &menu::Cancel, window, cx| {
                    if let Some(view) = cancel.upgrade() {
                        view.update(cx, |view, cx| view.finish_renaming(false, window, cx));
                    }
                })
                .into_any_element(),
        )
    }

    pub(super) fn session_tooltip(&self, cx: &App) -> TabTooltipContent {
        let model = self.terminal.downgrade();
        let instance = self.dock_number.unwrap_or(1);
        let shell_title = self
            .custom_title
            .clone()
            .unwrap_or_else(|| self.shell_tab_title(cx));
        TabTooltipContent::Custom(Box::new(Tooltip::element(move |_, cx| {
            let Some(model) = model.upgrade() else {
                return div().into_any_element();
            };
            let terminal = model.read(cx);
            let task = terminal.task();
            let title = task
                .map(|state| {
                    if state.spawned_task.full_label.is_empty() {
                        &state.spawned_task.label
                    } else {
                        &state.spawned_task.full_label
                    }
                })
                .cloned()
                .unwrap_or_else(|| shell_title.clone());
            let directory = task
                .and_then(|state| state.spawned_task.cwd.clone())
                .or_else(|| terminal.working_directory());
            let module = task
                .and_then(|state| state.spawned_task.tab.module.as_deref())
                .filter(|module| Some(*module) != directory.as_deref());
            let shell = task
                .and_then(|state| state.spawned_task.command.clone())
                .unwrap_or_else(|| terminal.shell_program_for_display());
            let detail = |text: String| Label::new(text).color(Color::Muted).size(LabelSize::Small);
            v_flex()
                .max_w(px(560.))
                .gap_1()
                .child(Label::new(title))
                .child(Divider::horizontal())
                .when_some(module, |column, path| {
                    column.child(detail(format!(
                        "{}: {}",
                        gpui::i18n::translate(cx, "Module"),
                        path.display()
                    )))
                })
                .when_some(directory, |column, path| {
                    column.child(detail(format!(
                        "{}: {}",
                        gpui::i18n::translate(cx, "Directory"),
                        path.display()
                    )))
                })
                .child(detail(format!(
                    "{}: {shell}",
                    gpui::i18n::translate(cx, "Shell")
                )))
                .when_some(task, |column, task| {
                    let status = match task.status {
                        TaskStatus::Running if task.is_cancelled() => "Stopping",
                        _ if task.is_cancelled() => "Stopped",
                        TaskStatus::Running => "Running",
                        TaskStatus::Completed { success: true } => "Succeeded",
                        TaskStatus::Completed { success: false } => "Failed",
                        TaskStatus::Unknown => "Finished without an exit code",
                    };
                    let status = gpui::i18n::translate(cx, status);
                    let status = terminal.exit_code().map_or_else(
                        || status.to_owned(),
                        |code| {
                            format!(
                                "{status} · {} {code}",
                                gpui::i18n::translate(cx, "Exit code")
                            )
                        },
                    );
                    column
                        .child(detail(status))
                        .when(instance > 1, |column| {
                            column.child(detail(format!(
                                "{} #{instance}",
                                gpui::i18n::translate(cx, "Instance")
                            )))
                        })
                        .when(!task.spawned_task.command_label.is_empty(), |column| {
                            column.child(detail(task.spawned_task.command_label.clone()))
                        })
                })
                .when_some(
                    terminal.pid_getter().map(|pid| pid.fallback_pid()),
                    |column, pid| column.child(detail(format!("PID: {pid}"))),
                )
                .into_any_element()
        })))
    }
}
