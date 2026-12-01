use crate::markdown_preview_view::{MarkdownPreviewMode, MarkdownPreviewView};
use gpui::{App, Context, Entity, FocusHandle, Focusable, Subscription, WeakEntity, Window};
use ui::prelude::*;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind, tool_empty_state},
};

struct PreviewKind;
impl ToolViewKind for PreviewKind {
    const NAME: &'static str = "Markdown Preview";
    const ICON: IconName = IconName::Eye;
}
pub fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        PreviewKind::NAME,
        PreviewKind::NAME,
        PreviewKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let weak = workspace.weak_handle();
                    let view = cx.new(|cx| PreviewTool {
                        workspace: weak,
                        preview: None,
                        focus: cx.focus_handle(),
                        _subscription: cx.subscribe(
                            &workspace.project().clone(),
                            |_, _, _: &project::Event, cx| cx.notify(),
                        ),
                    });
                    let weak_view = view.downgrade();
                    let workspace_handle = workspace.weak_handle();
                    window.defer(cx, move |_, cx| {
                        if let (Some(view), Some(workspace)) =
                            (weak_view.upgrade(), workspace_handle.upgrade())
                        {
                            view.update(cx, |_, cx| {
                                cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
                            });
                        }
                    });
                    let panel = cx.new(|cx| ToolView::<PreviewKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}
struct PreviewTool {
    workspace: WeakEntity<Workspace>,
    preview: Option<(Entity<editor::Editor>, Entity<MarkdownPreviewView>)>,
    focus: FocusHandle,
    _subscription: Subscription,
}
impl Focusable for PreviewTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for PreviewTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self
            .workspace
            .upgrade()
            .and_then(|workspace| {
                workspace
                    .read(cx)
                    .active_item(cx)?
                    .act_as::<editor::Editor>(cx)
            })
            .filter(|editor| MarkdownPreviewView::is_markdown_file(editor, cx));
        if let Some(editor) = active {
            if self
                .preview
                .as_ref()
                .is_none_or(|(previous, _)| previous != &editor)
            {
                if let Some(workspace) = self.workspace.upgrade() {
                    let languages = workspace.read(cx).app_state().languages.clone();
                    let preview = MarkdownPreviewView::new(
                        MarkdownPreviewMode::Default,
                        editor.clone(),
                        self.workspace.clone(),
                        languages,
                        window,
                        cx,
                    );
                    self.preview = Some((editor, preview));
                }
            }
        } else {
            self.preview = None;
        }
        let root = v_flex().size_full().min_h_0().track_focus(&self.focus);
        if let Some((_, preview)) = &self.preview {
            root.child(preview.clone()).into_any_element()
        } else {
            root.child(tool_empty_state(
                IconName::Eye,
                gpui::i18n::translate(cx, "Markdown Preview"),
                gpui::i18n::translate(cx, "Open a Markdown file to preview it here"),
                None,
            ))
            .into_any_element()
        }
    }
}
