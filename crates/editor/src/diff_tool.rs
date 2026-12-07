use crate::{Editor, RowHighlightOptions};
use buffer_diff::BufferDiff;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Subscription, Task, Window,
    i18n::{InterfaceLocale, translate},
};
use language::Buffer;
use multi_buffer::MultiBufferOffset;
use std::sync::Arc;
use ui::{Tooltip, prelude::*};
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
                    let fs = workspace.app_state().fs.clone();
                    let view = cx.new(|cx| DiffTool::new(fs, window, cx));
                    let panel = cx.new(|cx| ToolView::<DiffKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

struct DiffTool {
    fs: Arc<dyn fs::Fs>,
    left: Entity<Editor>,
    right: Entity<Editor>,
    base: Entity<Buffer>,
    modified: Entity<Buffer>,
    diff: Entity<BufferDiff>,
    pending: Task<()>,
    loads: [Task<()>; 2],
    loading: [bool; 2],
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
    focus: FocusHandle,
}
impl DiffTool {
    fn new(fs: Arc<dyn fs::Fs>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let base = cx.new(|cx| Buffer::local("", cx));
        let modified = cx.new(|cx| Buffer::local("", cx));
        let snapshot = modified.read(cx).text_snapshot();
        let diff = cx.new(|cx| BufferDiff::new(&snapshot, None, None, cx));
        let left = cx.new(|cx| Editor::for_buffer(base.clone(), None, window, cx));
        // Both sides must remain ordinary editable buffers. Expanded inline deletion
        // excerpts are read-only and make an empty modified side impossible to edit.
        let right = cx.new(|cx| Editor::for_buffer(modified.clone(), None, window, cx));
        Self::update_placeholders([&left, &right], window, cx);
        let mut subscriptions: Vec<_> = [&base, &modified]
            .into_iter()
            .map(|buffer| {
                cx.subscribe(buffer, |this, _, event, cx| {
                    if matches!(event, language::BufferEvent::Edited { .. }) {
                        this.refresh(cx);
                    }
                })
            })
            .collect();
        subscriptions.push(
            cx.observe_global_in::<InterfaceLocale>(window, |this, window, cx| {
                Self::update_placeholders([&this.left, &this.right], window, cx);
            }),
        );
        Self {
            fs,
            left,
            right,
            base,
            modified,
            diff,
            pending: Task::ready(()),
            loads: [Task::ready(()), Task::ready(())],
            loading: [false; 2],
            error: None,
            _subscriptions: subscriptions,
            focus: cx.focus_handle(),
        }
    }

    fn update_placeholders(editors: [&Entity<Editor>; 2], window: &mut Window, cx: &mut App) {
        let text = translate(cx, "Paste content or type here");
        for editor in editors {
            editor.update(cx, |editor, cx| {
                editor.set_placeholder_text(text, window, cx)
            });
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

    fn open_file(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open text to compare".into()),
        });
        let fs = self.fs.clone();
        self.loading[side] = true;
        self.error = None;
        cx.notify();
        self.loads[side] = cx.spawn_in(window, async move |this, cx| {
            let result: anyhow::Result<Option<String>> = async {
                let Some(path) = prompt.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                fs.load(&path).await.map(Some)
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.loading[side] = false;
                match result {
                    Ok(Some(text)) => {
                        let editor = if side == 0 { &this.left } else { &this.right };
                        editor.update(cx, |editor, cx| editor.set_text(text, window, cx));
                    }
                    Ok(None) => {}
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            })
            .log_err();
        });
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
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div().px_3().py_1().child(
                        Label::new(
                            translate(cx, "Cannot open text: {error}").replace("{error}", &error),
                        )
                        .color(Color::Error),
                    ),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(1.))
                    .bg(cx.theme().colors().border)
                    .children(
                        [("Left", self.left.clone()), ("Right", self.right.clone())]
                            .into_iter()
                            .enumerate()
                            .map(|(side, (title, editor))| {
                                v_flex()
                                    .flex_1()
                                    .w_0()
                                    .min_w_0()
                                    .h_full()
                                    .bg(cx.theme().colors().editor_background)
                                    .child(
                                        h_flex()
                                            .h(px(32.))
                                            .px_3()
                                            .gap_1()
                                            .child(
                                                Label::new(translate(cx, title))
                                                    .size(LabelSize::Small)
                                                    .color(Color::Muted),
                                            )
                                            .child(div().flex_1())
                                            .child(
                                                Button::new(
                                                    ("open-diff-file", side),
                                                    translate(cx, "Open…"),
                                                )
                                                .disabled(self.loading[side])
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.open_file(side, window, cx)
                                                    },
                                                )),
                                            )
                                            .when(side == 1, |this| {
                                                this.child(
                                                    IconButton::new(
                                                        "swap-diff",
                                                        IconName::ArrowRightLeft,
                                                    )
                                                    .icon_size(IconSize::Small)
                                                    .aria_label(translate(cx, "Swap Sides"))
                                                    .tooltip(Tooltip::localized("Swap Sides"))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.swap(window, cx)
                                                    })),
                                                )
                                            }),
                                    )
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
    fn diff_tool_placeholders_follow_interface_language(cx: &mut TestAppContext) {
        crate::editor_tests::init_test(cx, |_| {});
        let fs = fs::FakeFs::new(cx.background_executor.clone());
        let (view, cx) = cx.add_window_view(|window, cx| DiffTool::new(fs, window, cx));
        for (locale, expected) in [
            (InterfaceLocale::SimplifiedChinese, "在此粘贴或输入内容"),
            (InterfaceLocale::English, "Paste content or type here"),
        ] {
            cx.update(|_, cx| cx.set_global(locale));
            cx.run_until_parked();
            view.update(cx, |view, cx| {
                for editor in [&view.left, &view.right] {
                    let text = editor.update(cx, |editor, cx| editor.placeholder_text(cx));
                    assert_eq!(text.as_deref(), Some(expected));
                }
            });
        }
    }

    #[gpui::test]
    fn test_fleet_diff_edit_empty_modified_side_and_swap(cx: &mut TestAppContext) {
        crate::editor_tests::init_test(cx, |_| {});
        let fs = fs::FakeFs::new(cx.background_executor.clone());
        let (view, cx) = cx.add_window_view(|window, cx| DiffTool::new(fs, window, cx));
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
