use crate::{Editor, RowHighlightOptions};
use buffer_diff::BufferDiff;
use gpui::{App, Context, Entity, FocusHandle, Focusable, Subscription, Task, Window};
use language::Buffer;
use multi_buffer::MultiBufferOffset;
use std::sync::Arc;
use ui::prelude::*;
use util::ResultExt;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind},
};

struct DiffKind;
impl ToolViewKind for DiffKind {
    const NAME: &'static str = "Diff";
    const ICON: IconName = IconName::Diff;
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        DiffKind::NAME,
        "Empty Diff",
        DiffKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let view = cx.new(|cx| DiffTool::new(window, cx));
                    let panel = cx.new(|cx| ToolView::<DiffKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

struct DiffTool {
    left: Entity<Editor>,
    right: Entity<Editor>,
    base: Entity<Buffer>,
    modified: Entity<Buffer>,
    diff: Entity<BufferDiff>,
    pending: Task<()>,
    _subscriptions: Vec<Subscription>,
    focus: FocusHandle,
}
impl DiffTool {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let base = cx.new(|cx| Buffer::local("", cx));
        let modified = cx.new(|cx| Buffer::local("", cx));
        let snapshot = modified.read(cx).text_snapshot();
        let diff = cx.new(|cx| BufferDiff::new(&snapshot, None, None, cx));
        let left = cx.new(|cx| Editor::for_buffer(base.clone(), None, window, cx));
        // Both sides must remain ordinary editable buffers. Expanded inline deletion
        // excerpts are read-only and make an empty modified side impossible to edit.
        let right = cx.new(|cx| Editor::for_buffer(modified.clone(), None, window, cx));
        let subscriptions = [&base, &modified]
            .into_iter()
            .map(|buffer| {
                cx.subscribe(buffer, |this, _, event, cx| {
                    if matches!(event, language::BufferEvent::Edited { .. }) {
                        this.refresh(cx);
                    }
                })
            })
            .collect();
        Self {
            left,
            right,
            base,
            modified,
            diff,
            pending: Task::ready(()),
            _subscriptions: subscriptions,
            focus: cx.focus_handle(),
        }
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.pending = Task::ready(());
        let base: Arc<str> = self.base.read(cx).text().into();
        let snapshot = self.modified.read(cx).text_snapshot();
        let update = self
            .diff
            .update(cx, |diff, cx| diff.set_base_text(Some(base), snapshot, cx));
        self.pending = cx.spawn(async move |this, cx| {
            update.await;
            this.update(cx, |this, cx| this.highlight_changes(cx))
                .log_err();
        });
        cx.notify();
    }

    fn highlight_changes(&self, cx: &mut Context<Self>) {
        let modified = self.modified.read(cx).text_snapshot();
        let diff = self.diff.read(cx).snapshot(cx);
        let hunks = diff.hunks(&modified).collect::<Vec<_>>();
        self.left.update(cx, |editor, cx| {
            editor.clear_row_highlights::<DiffKind>();
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            for hunk in &hunks {
                let range = &hunk.diff_base_byte_range;
                if !range.is_empty() {
                    editor.highlight_rows::<DiffKind>(
                        snapshot.anchor_before(MultiBufferOffset(range.start))
                            ..snapshot.anchor_before(MultiBufferOffset(range.end)),
                        |cx| cx.theme().status().deleted_background,
                        RowHighlightOptions::default(),
                        cx,
                    );
                }
            }
            cx.notify();
        });
        self.right.update(cx, |editor, cx| {
            editor.clear_row_highlights::<DiffKind>();
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            for hunk in &hunks {
                if !hunk.range.is_empty() {
                    editor.highlight_rows::<DiffKind>(
                        snapshot.anchor_before(hunk.range.start)
                            ..snapshot.anchor_before(hunk.range.end),
                        |cx| cx.theme().status().created_background,
                        RowHighlightOptions::default(),
                        cx,
                    );
                }
            }
            cx.notify();
        });
    }

    fn swap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.base.read(cx).text();
        let right = self.modified.read(cx).text();
        self.left
            .update(cx, |editor, cx| editor.set_text(right, window, cx));
        self.right
            .update(cx, |editor, cx| editor.set_text(left, window, cx));
    }
}
impl Focusable for DiffTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DiffTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .min_h_0()
            .child(
                h_flex()
                    .h(px(32.))
                    .px_3()
                    .justify_between()
                    .child(Label::new("Compare text").color(Color::Muted))
                    .child(Button::new("swap-diff", "Swap Sides").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.swap(window, cx);
                        },
                    ))),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(1.))
                    .bg(cx.theme().colors().border)
                    .children(
                        [
                            ("Original — type or paste text", self.left.clone()),
                            ("Modified — changes highlighted", self.right.clone()),
                        ]
                        .map(|(title, editor)| {
                            v_flex()
                                .flex_1()
                                .w_0()
                                .min_w_0()
                                .h_full()
                                .bg(cx.theme().colors().editor_background)
                                .child(div().px_3().py_1().child(
                                    Label::new(title).size(LabelSize::Small).color(Color::Muted),
                                ))
                                .child(div().flex_1().min_h_0().child(editor))
                        }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn test_fleet_diff_edit_empty_modified_side_and_swap(cx: &mut TestAppContext) {
        crate::editor_tests::init_test(cx, |_| {});
        let (view, cx) = cx.add_window_view(DiffTool::new);
        view.update_in(cx, |view, window, cx| {
            view.left
                .update(cx, |editor, cx| editor.insert("alpha", window, cx));
        });
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            assert_eq!(view.right.read(cx).text(cx), "");
            assert_eq!(
                view.left.read(cx).highlighted_rows::<DiffKind>(cx).count(),
                1
            );
        });
        view.update_in(cx, |view, window, cx| {
            view.right
                .update(cx, |editor, cx| editor.insert("beta", window, cx));
        });
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            assert_eq!(view.modified.read(cx).text(), "beta");
            assert_eq!(
                view.right.read(cx).highlighted_rows::<DiffKind>(cx).count(),
                1
            );
        });
        view.update_in(cx, |view, window, cx| view.swap(window, cx));
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            assert_eq!(view.base.read(cx).text(), "beta");
            assert_eq!(view.modified.read(cx).text(), "alpha");
        });
    }
}
