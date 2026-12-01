use crate::{
    debugger_panel::DebugPanel,
    session::{
        DebugSession,
        running::{
            console::Console, memory_view::MemoryView, stack_frame_list::StackFrameList,
            variable_list::VariableList,
        },
    },
};
use gpui::i18n::translate;
use gpui::{App, Context, Entity, FocusHandle, Focusable, Subscription, WeakEntity, Window};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind, tool_empty_state},
};

struct DebugKind;
impl ToolViewKind for DebugKind {
    const NAME: &'static str = "DebugPanel";
    const ICON: IconName = IconName::Debug;
}
struct ConsoleKind;
impl ToolViewKind for ConsoleKind {
    const NAME: &'static str = "Debugger Console";
    const ICON: IconName = IconName::TerminalAlt;
}

pub(super) fn register(workspace: &mut Workspace) {
    register_kind::<DebugKind>(workspace, "Debug", false);
    register_kind::<ConsoleKind>(workspace, "Debugger Console", true);
}
fn register_kind<K: ToolViewKind>(workspace: &mut Workspace, label: &'static str, console: bool) {
    workspace.register_tool_factory(
        K::NAME,
        label,
        K::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        move |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let handle = workspace.weak_handle();
                    let view = cx.new(|cx| DebugTool::new(handle.clone(), console, cx));
                    let weak_view = view.downgrade();
                    window.defer(cx, move |_, cx| {
                        if let (Some(view), Some(workspace)) =
                            (weak_view.upgrade(), handle.upgrade())
                        {
                            view.update(cx, |view, cx| {
                                view.workspace_subscription =
                                    Some(cx.observe(&workspace, |_, _, cx| cx.notify()));
                            });
                        }
                    });
                    let panel = cx.new(|cx| ToolView::<K>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

struct DebugTool {
    workspace: WeakEntity<Workspace>,
    backend: Option<Entity<DebugPanel>>,
    selected: Option<Entity<DebugSession>>,
    console_only: bool,
    console: Option<(Entity<DebugSession>, Entity<Console>)>,
    frames: Option<Entity<StackFrameList>>,
    variables: Option<Entity<VariableList>>,
    focus: FocusHandle,
    backend_subscription: Option<Subscription>,
    workspace_subscription: Option<Subscription>,
    session_subscription: Option<Subscription>,
}
impl DebugTool {
    fn new(workspace: WeakEntity<Workspace>, console_only: bool, cx: &mut Context<Self>) -> Self {
        Self {
            workspace,
            backend: None,
            selected: None,
            console_only,
            console: None,
            frames: None,
            variables: None,
            focus: cx.focus_handle(),
            backend_subscription: None,
            workspace_subscription: None,
            session_subscription: None,
        }
    }
}
impl Focusable for DebugTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DebugTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.backend.is_none() {
            self.backend = self
                .workspace
                .upgrade()
                .and_then(|workspace| workspace.read(cx).panel::<DebugPanel>(cx));
            if let Some(backend) = &self.backend {
                self.backend_subscription = Some(cx.observe(backend, |_, _, cx| cx.notify()));
            }
        }
        let sessions = self
            .backend
            .as_ref()
            .map(|backend| {
                backend
                    .read(cx)
                    .sessions_with_children
                    .iter()
                    .flat_map(|(parent, children)| {
                        std::iter::once(parent.clone())
                            .chain(children.iter().filter_map(WeakEntity::upgrade))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if self
            .selected
            .as_ref()
            .is_none_or(|selected| !sessions.contains(selected))
        {
            self.selected = self
                .backend
                .as_ref()
                .and_then(|backend| backend.read(cx).active_session())
                .filter(|session| sessions.contains(session));
            self.console = None;
            self.frames = None;
            self.variables = None;
            self.session_subscription = None;
        }
        let mut root = v_flex().size_full().min_h_0().track_focus(&self.focus);
        let Some(selected) = self.selected.clone() else {
            return root
                .child(tool_empty_state(
                    if self.console_only {
                        IconName::TerminalAlt
                    } else {
                        IconName::Debug
                    },
                    if self.console_only {
                        translate(cx, "Debugger Console")
                    } else {
                        translate(cx, "Debug")
                    },
                    translate(
                        cx,
                        "Create new or run existing configuration to debug your code",
                    ),
                    Some(
                        h_flex()
                            .child(
                                Button::new("configure-debug", translate(cx, "Run & Debug…"))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(crate::Start), cx);
                                    }),
                            )
                            .into_any_element(),
                    ),
                ))
                .into_any_element();
        };
        let state = selected.read(cx).running_state().clone();
        if self
            .console
            .as_ref()
            .is_none_or(|(session, _)| session != &selected)
        {
            let session = state.read(cx).session().clone();
            let stack = if self.console_only {
                state.read(cx).stack_frame_list().clone()
            } else {
                cx.new(|cx| {
                    StackFrameList::new(
                        self.workspace.clone(),
                        session.clone(),
                        state.downgrade(),
                        window,
                        cx,
                    )
                })
            };
            let variables = if self.console_only {
                state.read(cx).variable_list().clone()
            } else {
                let memory = cx.new(|cx| {
                    MemoryView::new(
                        session.clone(),
                        self.workspace.clone(),
                        stack.downgrade(),
                        window,
                        cx,
                    )
                });
                cx.new(|cx| {
                    VariableList::new(
                        session.clone(),
                        stack.clone(),
                        memory,
                        state.downgrade(),
                        window,
                        cx,
                    )
                })
            };
            self.session_subscription = Some(cx.observe(&session, |_, _, cx| cx.notify()));
            let console =
                cx.new(|cx| Console::new(session, stack.clone(), variables.clone(), window, cx));
            self.frames = Some(stack);
            self.variables = Some(variables);
            self.console = Some((selected.clone(), console));
        }
        let label = selected
            .update(cx, |session, cx| session.label(cx))
            .unwrap_or_else(|| translate(cx, "Debug session").into());
        let tool: WeakEntity<Self> = cx.weak_entity();
        let mut controls = h_flex().h(px(32.)).px_2().gap_1().child(
            PopoverMenu::new("debug-tool-sessions")
                .trigger(
                    Button::new("debug-tool-session", label)
                        .end_icon(Icon::new(IconName::ChevronDown)),
                )
                .menu(move |window, cx| {
                    let sessions = sessions.clone();
                    let tool = tool.clone();
                    Some(ContextMenu::build(window, cx, |mut menu, _, cx| {
                        for session in sessions {
                            let label = session
                                .update(cx, |session, cx| session.label(cx))
                                .unwrap_or_else(|| translate(cx, "Debug session").into());
                            let tool = tool.clone();
                            menu = menu.entry(label, None, move |_, cx| {
                                tool.update(cx, |tool, cx| {
                                    tool.selected = Some(session.clone());
                                    cx.notify();
                                })
                                .log_err();
                            });
                        }
                        menu
                    }))
                }),
        );
        if !self.console_only {
            use project::debugger::session::ThreadStatus;
            let thread_status = state.read(cx).thread_status(cx);
            let terminated = state.read(cx).session().read(cx).is_terminated();
            for (id, icon, label, operation) in [
                ("continue", IconName::DebugContinue, "Continue", 0),
                ("pause", IconName::DebugPause, "Pause", 1),
                ("over", IconName::DebugStepOver, "Step Over", 2),
                ("into", IconName::DebugStepInto, "Step Into", 3),
                ("out", IconName::DebugStepOut, "Step Out", 4),
                ("stop", IconName::Stop, "Stop", 5),
            ] {
                let state = state.clone();
                controls = controls.child(
                    IconButton::new(id, icon)
                        .icon_size(IconSize::Small)
                        .disabled(
                            terminated
                                || match operation {
                                    0 | 2 | 3 | 4 => thread_status != Some(ThreadStatus::Stopped),
                                    1 => thread_status != Some(ThreadStatus::Running),
                                    _ => false,
                                },
                        )
                        .tooltip(Tooltip::localized(label))
                        .on_click(move |_, _, cx| {
                            state.update(cx, |state, cx| match operation {
                                0 => state.continue_program(cx),
                                1 => state.pause_thread(cx),
                                2 => state.step_over(cx),
                                3 => state.step_in(cx),
                                4 => state.step_out(cx),
                                _ => state.stop_thread(cx),
                            });
                        }),
                );
            }
        }
        root = root.child(controls);
        if self.console_only {
            root = root.child(
                div().px_2().py_1().child(
                    Label::new(translate(
                        cx,
                        "Evaluate expressions · Program logs are in Debug → Console",
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                ),
            );
            root = root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.console.as_ref().map(|(_, console)| console.clone())),
            );
        } else {
            let stopped = state.read(cx).thread_status(cx)
                == Some(project::debugger::session::ThreadStatus::Stopped);
            if let Some(variables) = &self.variables {
                variables.update(cx, |variables, cx| variables.disabled(!stopped, cx));
            }
            root =
                root.child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(
                            v_flex()
                                .flex_1()
                                .w_0()
                                .min_w_0()
                                .min_h_0()
                                .child(
                                    div().px_3().py_1().child(
                                        Label::new(translate(cx, "Frames")).color(Color::Muted),
                                    ),
                                )
                                .child(div().flex_1().min_h_0().children(self.frames.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .w_0()
                                .min_w_0()
                                .min_h_0()
                                .border_l_1()
                                .border_color(cx.theme().colors().border)
                                .child(div().px_3().py_1().child(
                                    Label::new(translate(cx, "Variables")).color(Color::Muted),
                                ))
                                .child(div().flex_1().min_h_0().children(self.variables.clone())),
                        ),
                );
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{init_test, init_test_workspace, start_debug_session};
    use gpui::{TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};

    #[gpui::test]
    async fn test_fleet_debug_tools_share_session_but_not_views(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/project"),
            serde_json::json!({"main.rs": "fn main() {}"}),
        )
        .await;
        let project = Project::test(fs, [util::path!("/project").as_ref()], cx).await;
        let window = init_test_workspace(&project, cx).await;
        let cx = &mut VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let views = cx.update(|_, cx| {
            [false, false, true]
                .map(|console| cx.new(|cx| DebugTool::new(workspace.downgrade(), console, cx)))
        });
        for view in &views {
            view.update_in(cx, |tool, window, cx| {
                tool.render(window, cx).into_any_element();
                assert!(tool.selected.is_none());
            });
        }
        let _session = start_debug_session(&window, cx, |_| {}).unwrap();
        for view in &views {
            view.update_in(cx, |tool, window, cx| {
                tool.render(window, cx).into_any_element();
            });
        }
        cx.run_until_parked();
        cx.update(|_, cx| {
            let first = views[0].read(cx);
            for view in &views[1..] {
                let other = view.read(cx);
                assert_eq!(first.selected, other.selected);
                assert_ne!(first.frames, other.frames);
                assert_ne!(first.variables, other.variables);
                assert_ne!(
                    first.console.as_ref().unwrap().1,
                    other.console.as_ref().unwrap().1
                );
            }
            let backend = first.backend.clone().unwrap();
            assert_eq!(backend.read(cx).sessions_with_children.len(), 1);
            backend.update(cx, |backend, cx| {
                backend.sessions_with_children.clear();
                cx.notify();
            });
        });
        for view in &views {
            view.update_in(cx, |tool, window, cx| {
                tool.render(window, cx).into_any_element();
                assert!(tool.selected.is_none());
                assert!(tool.console.is_none());
                assert!(tool.frames.is_none());
            });
        }
    }
}
