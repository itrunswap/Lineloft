use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Render, Subscription, WeakEntity, Window,
};
use project::git_store::{GitStore, RepositoryId};
use ui::prelude::*;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind},
};

use crate::git_graph::GitGraph;

struct HistoryKind;
impl ToolViewKind for HistoryKind {
    const NAME: &'static str = "History";
    const ICON: IconName = IconName::Clock;
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        HistoryKind::NAME,
        HistoryKind::NAME,
        HistoryKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let weak = workspace.weak_handle();
                    let store = workspace.project().read(cx).git_store().clone();
                    let view = cx.new(|cx| HistoryTool::new(weak, store, window, cx));
                    let panel = cx.new(|cx| ToolView::<HistoryKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

struct HistoryTool {
    workspace: WeakEntity<Workspace>,
    store: Entity<GitStore>,
    repository: Option<RepositoryId>,
    graph: Option<Entity<GitGraph>>,
    focus: FocusHandle,
    _subscription: Subscription,
}

impl HistoryTool {
    fn new(
        workspace: WeakEntity<Workspace>,
        store: Entity<GitStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe_in(&store, window, |this, _, window, cx| {
            this.refresh(window, cx)
        });
        let mut this = Self {
            workspace,
            store,
            repository: None,
            graph: None,
            focus: cx.focus_handle(),
            _subscription: subscription,
        };
        cx.on_focus(&this.focus, window, |this, window, cx| {
            if let Some(graph) = &this.graph {
                graph.focus_handle(cx).focus(window, cx);
            }
        })
        .detach();
        this.refresh(window, cx);
        this
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repository = self
            .store
            .read(cx)
            .active_repository()
            .map(|repository| repository.read(cx).id);
        if repository != self.repository {
            self.repository = repository;
            self.graph = repository.map(|id| {
                cx.new(|cx| {
                    GitGraph::new(
                        id,
                        self.store.clone(),
                        self.workspace.clone(),
                        None,
                        window,
                        cx,
                    )
                })
            });
            cx.notify();
        }
    }
}

impl Focusable for HistoryTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for HistoryTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("history-tool")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .min_w_0()
            .children(self.graph.clone())
            .when(self.graph.is_none(), |this| {
                this.justify_center().items_center().p_4().child(
                    Label::new(gpui::i18n::translate(
                        cx,
                        "Open a Git repository to browse its history",
                    ))
                    .color(Color::Muted),
                )
            })
    }
}
