//! The Fleet Run button opens a workspace-scoped launcher, never starts or stops a task itself.
use std::{sync::Arc, time::Duration};

use collections::HashSet;
use gpui::i18n::translate;
use gpui::{DismissEvent, Entity, EventEmitter, Focusable, Subscription, Task, WeakEntity};
use picker::{Picker, PickerDelegate};
use project::{DebugScenarioContext, TaskContexts, TaskSourceKind};
use task::{DebugScenario, ResolvedTask, RevealTarget};
use terminal::TaskStatus;
use terminal_view::{TerminalView, terminal_panel::TerminalPanel};
use ui::{
    ContextMenu, ListItem, ListItemSpacing, PopoverMenu, PopoverMenuHandle, Toggleable, Tooltip,
    prelude::*,
};
use util::ResultExt;
use workspace::{ModalView, Workspace, notifications::DetachAndPromptErr};

use crate::{
    debugger_panel::DebugPanel,
    new_process_modal::{NewProcessModal, NewProcessMode},
    run_configuration::{Configuration, RunConfiguration},
    session::DebugSession,
};

#[derive(Clone)]
enum Target {
    Task(TaskSourceKind, ResolvedTask),
    Debug(Option<TaskSourceKind>, DebugScenario, DebugScenarioContext),
    Terminal(Entity<TerminalView>),
    Session(Entity<DebugSession>),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Running,
    Recent,
    Saved,
    CurrentFile,
    Discovered,
    Maintenance,
}

impl Group {
    fn for_task(self, source: &TaskSourceKind, template: &task::TaskTemplate) -> Self {
        if matches!(source, TaskSourceKind::Language { name } if name.eq_ignore_ascii_case("Java"))
            && template.tags.iter().any(|tag| tag == "java-clear-cache")
        {
            return Self::Maintenance;
        }
        if self == Self::Discovered
            && matches!(source, TaskSourceKind::Lsp { language_name, .. } if language_name.eq_ignore_ascii_case("Java"))
        {
            // The language server was queried at the active editor position.
            return Self::CurrentFile;
        }
        if self != Self::Saved || is_saved(source) {
            return self;
        }
        if project::java_launch::is_file_runnable(source, template) {
            Self::CurrentFile
        } else {
            Self::Discovered
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Recent => "Recent",
            Self::Saved => "Saved",
            Self::CurrentFile => "Current File",
            Self::Discovered => "Discovered",
            Self::Maintenance => "Maintenance",
        }
    }
}

#[derive(Clone)]
struct Entry {
    label: SharedString,
    group: Group,
    target: Target,
}

pub(super) struct RunMenu {
    picker: Entity<Picker<RunDelegate>>,
    _subscriptions: Vec<Subscription>,
}

impl RunMenu {
    pub(super) fn show(
        workspace: &mut Workspace,
        reveal_target: Option<RevealTarget>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let contexts = tasks_ui::task_contexts(workspace, window, cx);
        let workspace_handle = workspace.weak_handle();
        let store = workspace.project().read(cx).task_store().clone();
        let project = workspace.project().clone();
        let terminal_panel = workspace.panel::<TerminalPanel>(cx);
        let debug_panel = workspace.panel::<DebugPanel>(cx);
        let prefer_lsp = workspace
            .active_item(cx)
            .and_then(|item| item.downcast::<editor::Editor>())
            .is_some_and(|editor| {
                editor
                    .read(cx)
                    .buffer()
                    .read(cx)
                    .language_settings(cx)
                    .tasks
                    .prefer_lsp
            });
        workspace.toggle_modal(window, cx, |window, cx| {
            let picker = cx.new(|cx| {
                Picker::list(
                    RunDelegate {
                        workspace: workspace_handle.clone(),
                        contexts: Arc::default(),
                        entries: Vec::new(),
                        matches: Vec::new(),
                        selected: 0,
                        reveal_target,
                        loading: true,
                        query: String::new(),
                        observations: Vec::new(),
                        stopping: HashSet::default(),
                        menu_handles: Vec::new(),
                    },
                    window,
                    cx,
                )
                .initial_width(rems(
                    workspace::workbench_layout::WorkbenchTokens::navigation_width(window)
                        / window.rem_size(),
                ))
                .embedded()
                .list_measure_all()
            });
            picker.update(cx, |_, cx| {
                cx.defer_in(window, |picker, window, cx| {
                    picker.delegate.refresh_running(window, cx);
                    picker.refresh(window, cx);
                })
            });
            let subscription =
                cx.subscribe(&picker, |_, _, _: &DismissEvent, cx| cx.emit(DismissEvent));
            let observed_picker = picker.downgrade();
            let panel_subscription = terminal_panel.map(|panel| {
                cx.observe_in(&panel, window, move |_, _, window, cx| {
                    observed_picker
                        .update(cx, |picker, cx| {
                            picker.delegate.refresh_running(window, cx);
                            picker.refresh(window, cx);
                        })
                        .ok();
                })
            });
            let observed_picker = picker.downgrade();
            let debug_subscription = debug_panel.map(|panel| {
                cx.observe_in(&panel, window, move |_, _, window, cx| {
                    observed_picker
                        .update(cx, |picker, cx| {
                            picker.delegate.refresh_running(window, cx);
                            picker.refresh(window, cx);
                        })
                        .ok();
                })
            });
            cx.spawn_in(window, {
                let picker = picker.downgrade();
                async move |_, cx| {
                    let contexts = Arc::new(contexts.await);
                    let lsp = cx
                        .update(|_, cx| {
                            editor::lsp_tasks(
                                project,
                                &contexts.lsp_task_sources,
                                contexts.latest_selection,
                                cx,
                            )
                        })?
                        .await;
                    let lsp = lsp
                        .into_iter()
                        .flat_map(|(kind, tasks)| {
                            tasks.into_iter().map(move |(_, task)| (kind.clone(), task))
                        })
                        .collect::<Vec<_>>();
                    let include_language = !prefer_lsp || lsp.is_empty();
                    let inventory = store.read_with(cx, |store, _| store.task_inventory().cloned());
                    let Some(inventory) = inventory else {
                        picker.update_in(cx, |picker, window, cx| {
                            picker.delegate.contexts = contexts;
                            picker.delegate.loading = false;
                            picker.refresh(window, cx);
                        })?;
                        return Ok(());
                    };
                    let (recent, current) = inventory
                        .update(cx, |inventory, cx| {
                            inventory.used_and_current_resolved_tasks(contexts.clone(), cx)
                        })
                        .await;
                    let (recent_debug, debug) = inventory
                        .update(cx, |inventory, cx| {
                            inventory.list_debug_scenarios(
                                &contexts,
                                lsp.clone(),
                                current.clone(),
                                include_language,
                                cx,
                            )
                        })
                        .await;
                    picker.update_in(cx, |picker, window, cx| {
                        let delegate = &mut picker.delegate;
                        delegate.contexts = contexts.clone();
                        let mut entries = Vec::new();
                        let mut seen = HashSet::default();
                        for (group, tasks) in [
                            (Group::Recent, recent),
                            (Group::Saved, current),
                            (Group::Discovered, lsp),
                        ] {
                            for (kind, task) in tasks {
                                if (!include_language
                                    && matches!(kind, TaskSourceKind::Language { .. }))
                                    || !seen.insert(task.id.clone())
                                {
                                    continue;
                                }
                                let group = group.for_task(&kind, task.original_task());
                                entries.push(Entry {
                                    label: task.display_label().into(),
                                    group,
                                    target: Target::Task(kind, task),
                                });
                            }
                        }
                        let default_context = DebugScenarioContext {
                            task_context: contexts
                                .active_context()
                                .cloned()
                                .unwrap_or_default()
                                .into(),
                            active_buffer: contexts
                                .location()
                                .map(|location| location.buffer.downgrade()),
                            worktree_id: contexts.worktree(),
                        };
                        let mut seen_debug = HashSet::default();
                        for (scenario, context) in recent_debug {
                            seen_debug.insert(serde_json::to_string(&scenario).unwrap_or_default());
                            let source = debug
                                .iter()
                                .find(|(_, saved)| *saved == scenario)
                                .map(|(kind, _)| kind.clone());
                            entries.push(Entry {
                                label: scenario.label.clone(),
                                group: Group::Recent,
                                target: Target::Debug(source, scenario, context),
                            });
                        }
                        for (kind, scenario) in debug {
                            if !seen_debug
                                .insert(serde_json::to_string(&scenario).unwrap_or_default())
                            {
                                continue;
                            }
                            entries.push(Entry {
                                label: scenario.label.clone(),
                                group: if is_saved(&kind) {
                                    Group::Saved
                                } else {
                                    Group::Discovered
                                },
                                target: Target::Debug(
                                    Some(kind),
                                    scenario,
                                    default_context.clone(),
                                ),
                            });
                        }
                        entries.sort_by_key(|entry| entry.group);
                        delegate
                            .entries
                            .retain(|entry| entry.group == Group::Running);
                        delegate.entries.extend(entries);
                        delegate.loading = false;
                        picker.refresh(window, cx);
                    })?;
                    anyhow::Ok(())
                }
            })
            .detach_and_prompt_err(
                translate(cx, "Could not discover run configurations"),
                window,
                cx,
                |_, _, _| None,
            );
            Self {
                picker,
                _subscriptions: std::iter::once(subscription)
                    .chain(panel_subscription)
                    .chain(debug_subscription)
                    .collect(),
            }
        });
    }
}

pub(super) fn is_saved(kind: &TaskSourceKind) -> bool {
    match kind {
        TaskSourceKind::AbsPath { id_base, .. } => id_base.as_ref() != "code-lens",
        TaskSourceKind::Worktree { id_base, .. } => !id_base.starts_with("manifest:"),
        _ => false,
    }
}

impl EventEmitter<DismissEvent> for RunMenu {}
impl Focusable for RunMenu {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.picker.focus_handle(cx)
    }
}
impl ModalView for RunMenu {}
impl Render for RunMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(workspace::workbench_layout::WorkbenchTokens::navigation_width(window))
            .elevation_3(cx)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .child(Label::new(translate(cx, "Run & Debug"))),
            )
            .child(self.picker.clone())
    }
}

struct RunDelegate {
    workspace: WeakEntity<Workspace>,
    contexts: Arc<TaskContexts>,
    entries: Vec<Entry>,
    matches: Vec<usize>,
    selected: usize,
    reveal_target: Option<RevealTarget>,
    loading: bool,
    query: String,
    observations: Vec<Subscription>,
    stopping: HashSet<gpui::EntityId>,
    menu_handles: Vec<PopoverMenuHandle<ContextMenu>>,
}

impl RunDelegate {
    fn refresh_running(&mut self, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let terminals = workspace
            .read(cx)
            .panel::<TerminalPanel>(cx)
            .map(|panel| panel.read(cx).task_terminals(cx))
            .unwrap_or_default();
        let sessions = workspace
            .read(cx)
            .panel::<DebugPanel>(cx)
            .map(|panel| {
                panel
                    .read(cx)
                    .sessions_with_children
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.entries.retain(|entry| entry.group != Group::Running);
        self.observations.clear();
        let mut running = Vec::new();
        for view in terminals {
            let terminal = view.read(cx).terminal().clone();
            self.observations
                .push(cx.observe_in(&terminal, window, |picker, _, window, cx| {
                    picker.refresh(window, cx);
                    cx.notify();
                }));
            if let Some(task) = terminal
                .read(cx)
                .task()
                .filter(|task| task.status == TaskStatus::Running)
            {
                running.push(Entry {
                    label: task.spawned_task.full_label.clone().into(),
                    group: Group::Running,
                    target: Target::Terminal(view),
                });
            }
        }
        for session in sessions {
            let model = session.read(cx).session(cx);
            self.observations
                .push(cx.observe_in(&model, window, |picker, _, window, cx| {
                    picker.refresh(window, cx);
                    cx.notify();
                }));
            if !model.read(cx).is_terminated() {
                let label = model
                    .read(cx)
                    .label()
                    .unwrap_or_else(|| translate(cx, "Debug session").into());
                running.push(Entry {
                    label,
                    group: Group::Running,
                    target: Target::Session(session),
                });
            }
        }
        running.append(&mut self.entries);
        self.entries = running;
        self.filter_running(cx);
    }

    fn filter_running(&mut self, cx: &App) {
        let query = self.query.trim().to_lowercase();
        self.matches = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let live = match &entry.target {
                    Target::Terminal(view) => view
                        .read(cx)
                        .terminal()
                        .read(cx)
                        .task()
                        .is_some_and(|task| task.status == TaskStatus::Running),
                    Target::Session(session) => {
                        !session.read(cx).session(cx).read(cx).is_terminated()
                    }
                    _ => true,
                };
                live && (entry.group != Group::Maintenance || !query.is_empty())
                    && (entry.label.to_lowercase().contains(&query)
                        || (entry.group == Group::Maintenance
                            && ("maintenance".contains(&query)
                                || translate(cx, "Maintenance").contains(&query))))
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = self.selected.min(self.matches.len().saturating_sub(1));
    }

    fn current_target(
        &self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Target> {
        let Target::Task(source, task) = target else {
            return Some(target);
        };
        if !is_saved(&source) && !matches!(&source, TaskSourceKind::Worktree { .. }) {
            return Some(Target::Task(source, task));
        }
        let workspace = self.workspace.upgrade()?;
        let project = workspace.read(cx).project().read(cx);
        let inventory = project.task_store().read(cx).task_inventory()?;
        if let Some((source, task)) = inventory.read(cx).current_configuration(source, task) {
            return Some(Target::Task(source, task));
        }
        Task::<anyhow::Result<()>>::ready(Err(anyhow::anyhow!("{}", translate(cx, "The configuration changed or was removed. Reopen Run to select an available configuration."))))
            .detach_and_prompt_err(translate(cx, "Configuration unavailable"), window, cx, |_, _, _| None);
        None
    }

    fn activate(&mut self, target: Target, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(target) = self.current_target(target, window, cx) else {
            return;
        };
        if let Target::Debug(_, scenario, _) = &target
            && cx
                .global::<dap::DapRegistry>()
                .adapter(&scenario.adapter)
                .is_none()
        {
            Task::<anyhow::Result<()>>::ready(Err(anyhow::anyhow!(
                "{}", translate(cx, "The '{adapter}' debug adapter is unavailable. Enable its language extension or select an installed adapter in the configuration JSON.").replace("{adapter}", scenario.adapter.as_ref())
            )))
            .detach_and_prompt_err(translate(cx, "Could not start debugger"), window, cx, |_, _, _| None);
            return;
        }
        let target =
            if let Target::Task(_, task) = &target
                && !task.resolved.allow_concurrent_runs
            {
                self.entries
                    .iter()
                    .find_map(|entry| match &entry.target {
                        Target::Terminal(view)
                            if view.read(cx).terminal().read(cx).task().is_some_and(
                                |running| {
                                    running.status == TaskStatus::Running
                                        && running.spawned_task.id == task.id
                                },
                            ) =>
                        {
                            Some(entry.target.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or(target)
            } else {
                target
            };
        if let Target::Terminal(view) = target {
            let panel = self
                .workspace
                .upgrade()
                .and_then(|workspace| workspace.read(cx).panel::<TerminalPanel>(cx));
            if let Some(panel) = panel {
                panel.update(cx, |panel, cx| {
                    panel.reveal_task_terminal(&view, window, cx)
                });
            }
            cx.emit(DismissEvent);
            return;
        }
        self.workspace
            .update(cx, |workspace, cx| match target {
                Target::Task(kind, mut task) => {
                    if let Some(reveal) = self.reveal_target {
                        task.resolved.reveal_target = reveal;
                    }
                    workspace.schedule_resolved_task(kind, task, false, window, cx);
                }
                Target::Debug(_, scenario, context) => workspace.start_debug_session(
                    scenario,
                    context.task_context,
                    context.active_buffer.and_then(|buffer| buffer.upgrade()),
                    context.worktree_id,
                    window,
                    cx,
                ),
                Target::Terminal(_) => {}
                Target::Session(session) => {
                    workspace.reveal_panel::<DebugPanel>(window, cx);
                    if let Some(panel) = workspace.panel::<DebugPanel>(cx) {
                        panel.update(cx, |panel, cx| panel.activate_session(session, window, cx));
                    }
                }
            })
            .log_err();
        cx.emit(DismissEvent);
    }

    fn stop(&mut self, target: &Target, cx: &mut Context<Picker<Self>>) {
        match target {
            Target::Terminal(view) => {
                if self.stopping.insert(view.entity_id()) {
                    view.read(cx)
                        .terminal()
                        .clone()
                        .update(cx, |terminal, _| terminal.kill_active_task());
                }
            }
            Target::Session(session) => {
                if self.stopping.insert(session.entity_id()) {
                    session.update(cx, |session, cx| session.shutdown(cx));
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn edit(&self, target: Option<Target>, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let target = if let Some(target) = target {
            let Some(current) = self.current_target(target, window, cx) else {
                return;
            };
            Some(current)
        } else {
            None
        };
        let context = match &target {
            Some(Target::Debug(_, _, context)) => (*context.task_context).clone(),
            Some(Target::Task(TaskSourceKind::Worktree { id, .. }, _))
                if self.contexts.worktree() != Some(*id) =>
            {
                self.contexts
                    .task_context_for_worktree_id(*id)
                    .cloned()
                    .unwrap_or_default()
            }
            _ => self.contexts.active_context().cloned().unwrap_or_default(),
        };
        let (configuration, source) = match target {
            Some(Target::Task(kind, task)) => (
                Configuration::Task(task.original_task().clone()),
                Some(kind),
            ),
            Some(Target::Debug(kind, scenario, _)) => (Configuration::Debug(scenario), kind),
            _ => (Configuration::Task(task::TaskTemplate::default()), None),
        };
        let workspace = self.workspace.clone();
        let worktree = self.contexts.worktree();
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| {
            RunConfiguration::open(
                workspace,
                configuration,
                source,
                worktree,
                context,
                window,
                cx,
            );
        });
    }

    fn restart(&mut self, target: Target, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        match target {
            Target::Terminal(view) => {
                let terminal = view.read(cx).terminal().clone();
                let Some(task) = terminal
                    .read(cx)
                    .task()
                    .map(|task| task.spawned_task.clone())
                else {
                    return;
                };
                let configuration = self.workspace.upgrade().and_then(|workspace| {
                    workspace
                        .read(cx)
                        .project()
                        .read(cx)
                        .task_store()
                        .read(cx)
                        .task_inventory()?
                        .read(cx)
                        .last_scheduled_task(Some(&task.id))
                });
                self.stop(&Target::Terminal(view), cx);
                let workspace = self.workspace.clone();
                // Observe status instead of consuming the completion channel owned by the scheduler.
                let (sender, receiver) = futures::channel::oneshot::channel();
                let mut sender = Some(sender);
                let subscription = App::observe(cx, &terminal, move |terminal, cx| {
                    if terminal
                        .read(cx)
                        .task()
                        .is_none_or(|task| task.status != TaskStatus::Running)
                        && let Some(sender) = sender.take()
                    {
                        sender.send(()).ok();
                    }
                });
                cx.spawn_in(window, async move |_, cx| {
                    let _subscription = subscription;
                    let timeout = cx.background_executor().timer(Duration::from_secs(30));
                    match futures::future::select(receiver, timeout).await {
                        futures::future::Either::Left((Ok(()), _)) => {
                            let completion = workspace.update_in(cx, |workspace, window, cx| {
                                if let Some((kind, task)) = configuration {
                                    workspace.schedule_resolved_task(kind, task, false, window, cx);
                                    None
                                } else { Some(workspace.spawn_in_terminal(task, window, cx)) }
                            })?;
                            if let Some(completion) = completion { completion.await.transpose()?; }
                        }
                        _ => anyhow::bail!("The process has not stopped. Restart was cancelled to avoid a duplicate service."),
                    }
                    anyhow::Ok(())
                }).detach_and_prompt_err(translate(cx, "Could not restart task"), window, cx, |_, _, _| None);
                cx.emit(DismissEvent);
            }
            Target::Session(session) => {
                session
                    .read(cx)
                    .running_state()
                    .clone()
                    .update(cx, |state, cx| state.restart_session(cx));
                cx.emit(DismissEvent);
            }
            _ => self.activate(target, window, cx),
        }
    }
}

impl PickerDelegate for RunDelegate {
    type ListItem = AnyElement;
    fn name() -> &'static str {
        "compact run menu"
    }
    fn match_count(&self) -> usize {
        self.matches.len()
    }
    fn selected_index(&self) -> usize {
        self.selected
    }
    fn set_selected_index(&mut self, ix: usize, _: &mut Window, _: &mut Context<Picker<Self>>) {
        self.selected = ix;
    }
    fn placeholder_text(&self, _: &mut Window, cx: &mut App) -> Arc<str> {
        translate(cx, "Find a configuration…").into()
    }
    fn no_matches_text(&self, _: &mut Window, cx: &mut App) -> Option<SharedString> {
        Some(
            translate(
                cx,
                if self.loading {
                    "Discovering run configurations…"
                } else {
                    "No matching configurations. Create one below."
                },
            )
            .into(),
        )
    }
    fn update_matches(
        &mut self,
        query: String,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        self.query = query;
        self.menu_handles
            .resize_with(self.entries.len(), PopoverMenuHandle::default);
        self.filter_running(cx);
        Task::ready(())
    }
    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(entry) = self
            .matches
            .get(self.selected)
            .and_then(|index| self.entries.get(*index))
            .cloned()
        {
            self.activate(entry.target, window, cx);
        }
    }
    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }
    fn has_another_open_menu(&self, _: &Window, _: &App) -> bool {
        self.menu_handles.iter().any(PopoverMenuHandle::is_deployed)
    }
    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let entry = self.entries.get(*self.matches.get(ix)?)?.clone();
        let running_id = match &entry.target {
            Target::Terminal(view) => Some(view.entity_id()),
            Target::Session(session) => Some(session.entity_id()),
            _ => None,
        };
        let target = entry.target.clone();
        let editable_target = match &target {
            Target::Terminal(view) => {
                view.read(cx)
                    .terminal()
                    .read(cx)
                    .task()
                    .and_then(|running| {
                        self.entries.iter().find_map(|entry| match &entry.target {
                            Target::Task(_, task) if task.id == running.spawned_task.id => {
                                Some(entry.target.clone())
                            }
                            _ => None,
                        })
                    })
            }
            Target::Session(session) => {
                session
                    .read(cx)
                    .session(cx)
                    .read(cx)
                    .label()
                    .and_then(|label| {
                        self.entries.iter().find_map(|entry| match &entry.target {
                            Target::Debug(_, scenario, _) if scenario.label == label => {
                                Some(entry.target.clone())
                            }
                            _ => None,
                        })
                    })
            }
            _ => Some(target.clone()),
        };
        let debug_target = match &target {
            Target::Task(_, task) => self.entries.iter().find_map(|entry| match &entry.target {
                Target::Debug(_, scenario, _)
                    if scenario.label.as_ref() == task.original_task().label
                        || scenario.label.as_ref() == task.display_label() =>
                {
                    Some(entry.target.clone())
                }
                _ => None,
            }),
            _ => None,
        };
        let picker = cx.weak_entity();
        let menu = PopoverMenu::new(("run-more", ix))
            .with_handle(self.menu_handles.get(*self.matches.get(ix)?)?.clone())
            .menu(move |window, cx| {
                let picker = picker.clone();
                Some(ContextMenu::build(window, cx, |mut menu, _, cx| {
                    if let Some(target) = debug_target.clone() {
                        let picker = picker.clone();
                        menu = menu.entry(translate(cx, "Debug"), None, move |window, cx| {
                            picker
                                .update(cx, |picker, cx| {
                                    picker.delegate.activate(target.clone(), window, cx)
                                })
                                .log_err();
                        });
                    }
                    if let Some(target) = editable_target.clone() {
                        let picker = picker.clone();
                        let label = match &target {
                            Target::Task(kind, _) if !is_saved(kind) => "Save as Configuration…",
                            Target::Debug(Some(kind), _, _) if !is_saved(kind) => {
                                "Save as Configuration…"
                            }
                            _ => "Edit Configuration…",
                        };
                        menu = menu.entry(translate(cx, label), None, move |window, cx| {
                            picker
                                .update(cx, |picker, cx| {
                                    picker.delegate.edit(Some(target.clone()), window, cx)
                                })
                                .log_err();
                        });
                    }
                    menu
                }))
            })
            .trigger(
                IconButton::new(("run-more-button", ix), IconName::Ellipsis)
                    .tooltip(Tooltip::localized("More Actions")),
            );
        let stop_target = entry.target.clone();
        let restart_target = entry.target.clone();
        let actions = h_flex()
            .id(("run-row-actions", ix))
            .debug_selector(move || format!("run-row-actions-{ix}").into())
            .gap_1()
            // Popover triggers consume mouse down, but the picker confirms on click.
            .on_click(|_, _, cx| cx.stop_propagation())
            .when_some(running_id, |this, id| {
                this.child(
                    IconButton::new(("run-restart", ix), IconName::RotateCw)
                        .disabled(self.stopping.contains(&id))
                        .tooltip(Tooltip::localized("Restart This Instance"))
                        .on_click(cx.listener(move |picker, _, window, cx| {
                            cx.stop_propagation();
                            picker.delegate.restart(restart_target.clone(), window, cx);
                        })),
                )
                .child(
                    IconButton::new(("run-stop", ix), IconName::Stop)
                        .icon_color(Color::Error)
                        .disabled(self.stopping.contains(&id))
                        .tooltip(Tooltip::localized("Stop This Instance"))
                        .on_click(cx.listener(move |picker, _, _, cx| {
                            cx.stop_propagation();
                            picker.delegate.stop(&stop_target, cx);
                        })),
                )
            })
            .child(menu);
        let group_header = ix == 0
            || self
                .matches
                .get(ix - 1)
                .is_some_and(|previous| self.entries[*previous].group != entry.group);
        Some(
            v_flex()
                .debug_selector(move || format!("run-configuration-{ix}").into())
                .when(group_header, |this| {
                    this.child(
                        div().px_3().pt_2().pb_1().child(
                            Label::new(translate(cx, entry.group.label()))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                })
                .child(
                    ListItem::new(("run-entry", ix))
                        .with_picker_style(cx)
                        .inset(true)
                        .spacing(ListItemSpacing::Sparse)
                        .toggle_state(selected)
                        .start_slot(
                            Icon::new(
                                if matches!(entry.target, Target::Debug(..) | Target::Session(_)) {
                                    IconName::Debug
                                } else {
                                    IconName::WorkbenchRun
                                },
                            )
                            .size(IconSize::Small),
                        )
                        .child(Label::new(entry.label).truncate())
                        .when(
                            matches!(entry.target, Target::Debug(..) | Target::Session(_)),
                            |this| {
                                this.child(
                                    Label::new(translate(cx, "Debug"))
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                            },
                        )
                        .end_slot(actions),
                )
                .into_any_element(),
        )
    }
    fn render_footer(&self, _: &mut Window, cx: &mut Context<Picker<Self>>) -> Option<AnyElement> {
        let running = self
            .entries
            .iter()
            .filter(|entry| entry.group == Group::Running)
            .filter(|entry| match &entry.target {
                Target::Terminal(view) => view
                    .read(cx)
                    .terminal()
                    .read(cx)
                    .task()
                    .is_some_and(|task| task.status == TaskStatus::Running),
                Target::Session(session) => !session.read(cx).session(cx).read(cx).is_terminated(),
                _ => false,
            })
            .map(|entry| entry.target.clone())
            .collect::<Vec<_>>();
        let workspace = self.workspace.clone();
        Some(
            h_flex()
                .px_2()
                .py_1()
                .justify_between()
                .child(
                    Button::new("create-run", translate(cx, "Create Configuration…")).on_click(
                        cx.listener(|picker, _, window, cx| picker.delegate.edit(None, window, cx)),
                    ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("advanced-debug", translate(cx, "Debug / Attach…"))
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    let workspace = workspace.clone();
                                    cx.emit(DismissEvent);
                                    window.defer(cx, move |window, cx| {
                                        workspace
                                            .update(cx, |workspace, cx| {
                                                NewProcessModal::show(
                                                    workspace,
                                                    window,
                                                    NewProcessMode::Debug,
                                                    None,
                                                    cx,
                                                )
                                            })
                                            .log_err();
                                    });
                                })),
                        )
                        .when(running.len() > 1, |this| {
                            this.child(
                                Button::new(
                                    "stop-all",
                                    format!("{} {}", translate(cx, "Stop All"), running.len()),
                                )
                                .color(Color::Error)
                                .on_click(cx.listener(
                                    move |picker, _, _, cx| {
                                        for target in &running {
                                            picker.delegate.stop(target, cx);
                                        }
                                    },
                                )),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::{FakeFs, Project};
    use serde_json::json;
    use std::{cell::RefCell, rc::Rc};
    use util::path;

    struct RecordingTerminalProvider(Rc<RefCell<Vec<String>>>);

    impl workspace::TerminalProvider for RecordingTerminalProvider {
        fn spawn(
            &self,
            task: task::SpawnInTerminal,
            _: &mut Window,
            _: &mut App,
        ) -> Task<Option<anyhow::Result<std::process::ExitStatus>>> {
            self.0.borrow_mut().push(task.full_label);
            Task::ready(None)
        }
    }

    #[gpui::test]
    async fn run_menu_mouse_and_keyboard_preserve_user_label_after_language_change(
        cx: &mut gpui::TestAppContext,
    ) {
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({".lineloft": {"tasks.json": "[{\"label\":\"Debug\",\"command\":\"echo\"}]"}}),
        )
        .await;
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let window = crate::tests::init_test_workspace(&project, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        cx.update(|_, cx| cx.bind_keys([gpui::KeyBinding::new("enter", menu::Confirm, None)]));
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let launches = Rc::new(RefCell::new(Vec::new()));
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.set_terminal_provider(RecordingTerminalProvider(launches.clone()));
            RunMenu::show(workspace, None, window, cx);
        });
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds("run-configuration-0")
            .expect("visible run configuration");
        cx.simulate_click(
            gpui::point(
                bounds.left() + gpui::px(40.),
                bounds.bottom() - gpui::px(12.),
            ),
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
        assert_eq!(&*launches.borrow(), &["Debug"]);
        assert!(workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).is_none()
        }));

        cx.update(|_, cx| cx.set_global(gpui::i18n::InterfaceLocale::SimplifiedChinese));
        workspace.update_in(cx, |workspace, window, cx| {
            RunMenu::show(workspace, None, window, cx)
        });
        cx.run_until_parked();
        let modal = workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).unwrap()
        });
        let picker = modal.read_with(cx, |modal, _| modal.picker.clone());
        picker.update_in(cx, |picker, window, cx| {
            assert_eq!(
                picker.delegate.placeholder_text(window, cx).as_ref(),
                "查找运行配置…"
            );
            assert!(
                picker
                    .delegate
                    .entries
                    .iter()
                    .any(|entry| entry.label.as_ref() == "Debug")
            );
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(&*launches.borrow(), &["Debug", "Debug"]);
    }

    #[gpui::test]
    async fn run_menu_more_actions_opens_configuration_without_running(
        cx: &mut gpui::TestAppContext,
    ) {
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({".lineloft": {"tasks.json": "[{\"label\":\"Edit service\",\"command\":\"echo\"}]"}}),
        )
        .await;
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let window = crate::tests::init_test_workspace(&project, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let launches = Rc::new(RefCell::new(Vec::new()));
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.set_terminal_provider(RecordingTerminalProvider(launches.clone()));
            RunMenu::show(workspace, None, window, cx);
        });
        cx.run_until_parked();
        let actions = cx.debug_bounds("run-row-actions-0").unwrap();
        cx.simulate_click(actions.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(launches.borrow().is_empty());
        assert!(workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).is_some()
        }));
        let edit = cx
            .debug_bounds("MENU_ITEM-Edit Configuration…")
            .expect("More Actions should open the configuration menu");
        cx.simulate_click(edit.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(launches.borrow().is_empty());
        workspace.read_with(cx, |workspace, cx| {
            assert!(workspace.active_modal::<RunMenu>(cx).is_none());
            assert_eq!(workspace.items_of_type::<RunConfiguration>(cx).count(), 1);
        });
    }

    #[gpui::test]
    async fn run_menu_loads_only_current_project_and_dismisses(cx: &mut gpui::TestAppContext) {
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/first"), json!({".lineloft": {"tasks.json": "[{\"label\":\"First service\",\"command\":\"first\"}]"}})).await;
        fs.insert_tree(path!("/second"), json!({".lineloft": {"tasks.json": "[{\"label\":\"Second service\",\"command\":\"second\"}]"}})).await;
        let first = Project::test(fs.clone(), [path!("/first").as_ref()], cx).await;
        let second = Project::test(fs, [path!("/second").as_ref()], cx).await;
        let _first_window = crate::tests::init_test_workspace(&first, cx).await;
        let window = crate::tests::init_test_workspace(&second, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        workspace.update_in(cx, |workspace, window, cx| {
            RunMenu::show(workspace, None, window, cx)
        });
        cx.run_until_parked();
        let modal = workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).unwrap()
        });
        let picker = modal.read_with(cx, |modal, _| modal.picker.clone());
        let labels = picker.read_with(cx, |picker, _| {
            picker
                .delegate
                .entries
                .iter()
                .map(|entry| entry.label.to_string())
                .collect::<Vec<_>>()
        });
        assert!(
            labels.iter().any(|label| label == "Second service"),
            "{labels:?}"
        );
        assert!(!labels.iter().any(|label| label == "First service"));
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.dismissed(window, cx)
        });
        cx.run_until_parked();
        assert!(workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).is_none()
        }));
    }

    #[gpui::test]
    async fn run_menu_stops_only_the_selected_owned_terminal(cx: &mut gpui::TestAppContext) {
        crate::tests::init_test(cx);
        cx.executor().allow_parking();
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({"main.txt": "run menu regression"}),
        )
        .await;
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let window = crate::tests::init_test_workspace(&project, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let panel = workspace.read_with(cx, |workspace, cx| {
            workspace.panel::<TerminalPanel>(cx).unwrap()
        });
        let mut terminals = Vec::new();
        for index in 0..2 {
            let task = task::SpawnInTerminal {
                id: task::TaskId(format!("run-menu-test-{index}")),
                full_label: format!("Owned test {index}"),
                command: Some(if cfg!(windows) { "ping.exe" } else { "sleep" }.into()),
                args: if cfg!(windows) {
                    vec!["-n".into(), "60".into(), "127.0.0.1".into()]
                } else {
                    vec!["60".into()]
                },
                cwd: Some(std::env::temp_dir()),
                use_new_terminal: true,
                allow_concurrent_runs: true,
                reveal: task::RevealStrategy::Never,
                ..Default::default()
            };
            let terminal = panel
                .update_in(cx, |panel, window, cx| {
                    panel.add_terminal_task(task, task::RevealStrategy::Never, window, cx)
                })
                .await
                .unwrap()
                .upgrade()
                .unwrap();
            terminals.push(terminal);
        }
        workspace.update_in(cx, |workspace, window, cx| {
            RunMenu::show(workspace, None, window, cx)
        });
        cx.run_until_parked();
        let modal = workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<RunMenu>(cx).unwrap()
        });
        let picker = modal.read_with(cx, |modal, _| modal.picker.clone());
        let running = picker.read_with(cx, |picker, _| {
            picker
                .delegate
                .entries
                .iter()
                .filter(|entry| entry.group == Group::Running)
                .map(|entry| entry.target.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(running.len(), 2);
        let stopped_at = std::time::Instant::now();
        picker.update(cx, |picker, cx| picker.delegate.stop(&running[0], cx));
        // Dismissing the launcher must not terminate its other instance.
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.dismissed(window, cx)
        });
        let completed =
            terminals[0].read_with(cx, |terminal, cx| terminal.wait_for_completed_task(cx));
        completed.await;
        assert!(
            stopped_at.elapsed() < Duration::from_secs(10),
            "Stop should terminate the owned process, not wait for its natural exit"
        );
        assert_eq!(
            terminals[0].read_with(cx, |terminal, _| terminal.task().unwrap().status),
            TaskStatus::Completed { success: false }
        );
        assert_eq!(
            terminals[1].read_with(cx, |terminal, _| terminal.task().unwrap().status),
            TaskStatus::Running
        );
        terminals[1].update(cx, |terminal, _| terminal.kill_active_task());
        terminals[1]
            .read_with(cx, |terminal, cx| terminal.wait_for_completed_task(cx))
            .await;
    }
}
