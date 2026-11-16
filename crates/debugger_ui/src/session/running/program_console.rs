use super::{DebugTerminal, console::Console};
use gpui::{Entity, EventEmitter, FocusHandle, Focusable, Subscription};
use project::debugger::session::Session;
use terminal_view::TerminalView;
use ui::{ContextMenu, PopoverMenu, prelude::*};
use workspace::searchable::SearchableItemHandle;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ConsoleSource {
    #[default]
    Program,
    Adapter,
    Build,
}

pub(crate) struct ProgramConsole {
    session: Entity<Session>,
    terminal: Entity<DebugTerminal>,
    output: Entity<Console>,
    source: ConsoleSource,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ProgramConsole {
    pub(crate) fn new(
        session: Entity<Session>,
        terminal: Entity<DebugTerminal>,
        output: Entity<Console>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.observe(&session, |_, _, cx| cx.notify()),
            cx.observe(&output, |_, _, cx| cx.notify()),
            cx.subscribe(&output, |_, _, &(), cx| cx.emit(())),
            cx.observe(&terminal, |_, _, cx| {
                cx.emit(());
                cx.notify();
            }),
            cx.on_focus(&focus, window, |this, window, cx| {
                this.content_focus(cx).focus(window, cx);
            }),
        ];
        Self {
            session,
            terminal,
            output,
            source: ConsoleSource::Program,
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn active_terminal(&self, cx: &App) -> Option<Entity<TerminalView>> {
        let terminal = self.terminal.read(cx);
        match self.source {
            ConsoleSource::Adapter => None,
            ConsoleSource::Build => terminal.build_terminal.clone(),
            ConsoleSource::Program => terminal.terminal.clone().or_else(|| {
                self.session
                    .read(cx)
                    .is_building()
                    .then(|| terminal.build_terminal.clone())
                    .flatten()
            }),
        }
    }

    fn content_focus(&self, cx: &App) -> FocusHandle {
        self.active_terminal(cx)
            .map(|terminal| terminal.focus_handle(cx))
            .unwrap_or_else(|| self.output.focus_handle(cx))
    }

    pub(crate) fn searchable(&self, cx: &App) -> Box<dyn SearchableItemHandle> {
        if let Some(terminal) = self.active_terminal(cx) {
            Box::new(terminal)
        } else {
            Box::new(self.output.read(cx).searchable_editor().clone())
        }
    }
}

impl EventEmitter<()> for ProgramConsole {}

impl Focusable for ProgramConsole {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProgramConsole {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal = self.terminal.read(cx);
        let has_terminal = terminal.terminal.is_some();
        let has_build = terminal.build_terminal.is_some();
        let building = self.session.read(cx).is_building();
        let label = match self.source {
            ConsoleSource::Build => "Build output",
            ConsoleSource::Adapter => "Debugger output",
            ConsoleSource::Program if building && has_build && !has_terminal => "Build output",
            ConsoleSource::Program => "Program output",
        };
        let handle = cx.weak_entity();
        v_flex()
            .size_full()
            .min_h_0()
            .track_focus(&self.focus)
            .when(has_terminal || has_build, |root| {
                root.child(
                    h_flex().px_1().h(px(26.)).child(
                        PopoverMenu::new("debug-console-source")
                            .trigger(
                                Button::new("debug-console-source-trigger", label)
                                    .size(ButtonSize::Compact)
                                    .end_icon(
                                        Icon::new(IconName::ChevronDown).size(IconSize::XSmall),
                                    ),
                            )
                            .menu(move |window, cx| {
                                let handle = handle.clone();
                                Some(ContextMenu::build(window, cx, |mut menu, _, _| {
                                    for (source, label, available) in [
                                        (ConsoleSource::Program, "Program output", true),
                                        (ConsoleSource::Adapter, "Debugger output", has_terminal),
                                        (ConsoleSource::Build, "Build output", has_build),
                                    ] {
                                        if !available {
                                            continue;
                                        }
                                        let handle = handle.clone();
                                        menu = menu.entry(label, None, move |window, cx| {
                                            use util::ResultExt;
                                            handle
                                                .update(cx, |this, cx| {
                                                    this.source = source;
                                                    this.content_focus(cx).focus(window, cx);
                                                    cx.emit(());
                                                    cx.notify();
                                                })
                                                .log_err();
                                        });
                                    }
                                    menu
                                }))
                            }),
                    ),
                )
            })
            .child(div().flex_1().min_h_0().size_full().child(
                if let Some(terminal) = self.active_terminal(cx) {
                    terminal.into_any_element()
                } else {
                    self.output.clone().into_any_element()
                },
            ))
    }
}
