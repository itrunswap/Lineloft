use crate::{
    debugger_panel::DebugPanel,
    session::{DebugSession, running::console::Console},
};
use gpui::{App, Context, Entity, FocusHandle, Focusable, Subscription, WeakEntity, Window};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind},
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
                    let backend = workspace
                        .panel::<DebugPanel>(cx)
                        .ok_or_else(|| anyhow::anyhow!("Debugger is not ready"))?;
                    let view = cx.new(|cx| DebugTool::new(backend, console, cx));
                    let panel = cx.new(|cx| ToolView::<K>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

struct DebugTool {
    backend: Entity<DebugPanel>,
    selected: Option<Entity<DebugSession>>,
    console_only: bool,
    console: Option<(Entity<DebugSession>, Entity<Console>)>,
    focus: FocusHandle,
    _backend_subscription: Subscription,
    session_subscription: Option<Subscription>,
}
impl DebugTool {
    fn new(backend: Entity<DebugPanel>, console_only: bool, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&backend, |_, _, cx| cx.notify());
        Self {
            backend,
            selected: None,
            console_only,
            console: None,
            focus: cx.focus_handle(),
            _backend_subscription: subscription,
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
        if self.selected.is_none() {
            self.selected = self.backend.read(cx).active_session();
        }
        let mut root = v_flex().size_full().min_h_0().track_focus(&self.focus);
        let Some(selected) = self.selected.clone() else {
            return root
                .justify_center()
                .items_center()
                .gap_3()
                .child(
                    Icon::new(if self.console_only {
                        IconName::TerminalAlt
                    } else {
                        IconName::Debug
                    })
                    .size(IconSize::XLarge),
                )
                .child(Label::new(if self.console_only {
                    "Debugger Console"
                } else {
                    "Debug"
                }))
                .child(Label::new("Start or attach to a debug session").color(Color::Muted))
                .child(
                    Button::new("configure-debug", "Run & Debug…").on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::Start), cx);
                    }),
                )
                .into_any_element();
        };
        let state = selected.read(cx).running_state().clone();
        if self
            .console
            .as_ref()
            .is_none_or(|(session, _)| session != &selected)
        {
            let running = state.read(cx);
            let session = running.session().clone();
            let stack = running.stack_frame_list().clone();
            let variables = running.variable_list().clone();
            self.session_subscription = Some(cx.observe(&session, |_, _, cx| cx.notify()));
            let console = cx.new(|cx| Console::new(session, stack, variables, window, cx));
            self.console = Some((selected.clone(), console));
        }
        let label = selected
            .update(cx, |session, cx| session.label(cx))
            .unwrap_or_else(|| "Debug session".into());
        let sessions = self
            .backend
            .read(cx)
            .sessions_with_children
            .iter()
            .flat_map(|(parent, children)| {
                std::iter::once(parent.clone())
                    .chain(children.iter().filter_map(WeakEntity::upgrade))
            })
            .collect::<Vec<_>>();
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
                                .unwrap_or_else(|| "Debug session".into());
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
                        .tooltip(Tooltip::text(label))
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
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.console.as_ref().map(|(_, console)| console.clone())),
            );
        } else {
            root = root.child(div().flex_1().min_h_0().child(state));
        }
        root.into_any_element()
    }
}
