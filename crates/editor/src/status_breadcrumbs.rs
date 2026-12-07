use std::sync::Arc;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Render, Task, WeakEntity,
    uniform_list,
};
use project::{Entry, ProjectPath, Worktree};
use ui::{ButtonLike, ListItem, ListItemSpacing, PopoverMenu, prelude::*};
use util::{ResultExt, rel_path::RelPath};
use workspace::{
    ItemHandle, Workspace, notifications::NotifyTaskExt, workbench_layout::WorkbenchTokens,
};

use crate::Editor;

pub(super) fn render(
    editor: &Entity<Editor>,
    segments: &[language::HighlightedText],
    cx: &App,
) -> Option<AnyElement> {
    let workspace = editor.read(cx).workspace()?;
    let path = editor.project_path(cx)?;
    let worktree = workspace
        .read(cx)
        .project()
        .read(cx)
        .worktree_for_id(path.worktree_id, cx)?;
    let mut paths: Vec<Arc<RelPath>> = path
        .path
        .ancestors()
        .filter(|path| !path.is_empty())
        .map(Arc::from)
        .collect();
    paths.reverse();
    if paths.is_empty() {
        return None;
    }
    let workspace = workspace.downgrade();
    let mut children = Vec::new();
    for (index, path) in paths.into_iter().enumerate() {
        if index > 0 {
            children.push(separator(cx));
        }
        let label = path
            .file_name()
            .map(str::to_owned)
            .unwrap_or_else(|| worktree.read(cx).root_name().to_string());
        let workspace = workspace.clone();
        let worktree = worktree.clone();
        children.push(
            div()
                .id(("status-path-segment", index))
                .debug_selector(move || format!("status-path-segment-{index}").into())
                .flex_none()
                .child(
                    PopoverMenu::new(("status-path-menu", index))
                        .menu(move |window, cx| {
                            Some(cx.new(|cx| {
                                DirectoryMenu::new(
                                    workspace.clone(),
                                    worktree.clone(),
                                    path.clone(),
                                    window,
                                    cx,
                                )
                            }))
                        })
                        .trigger(
                            ButtonLike::new(("status-path-button", index))
                                .height(px(20.).into())
                                .tab_index(0_isize)
                                .child(
                                    Label::new(label)
                                        .single_line()
                                        .size(LabelSize::Custom(WorkbenchTokens::label_size(cx)))
                                        .color(Color::Muted),
                                ),
                        ),
                )
                .into_any_element(),
        );
    }
    for (index, segment) in segments.iter().skip(1).enumerate() {
        children.push(separator(cx));
        let editor = editor.downgrade();
        children.push(
            ButtonLike::new(("status-symbol", index))
                .height(px(20.).into())
                .tab_index(0_isize)
                .child(
                    Label::new(segment.text.clone())
                        .single_line()
                        .size(LabelSize::Custom(WorkbenchTokens::label_size(cx)))
                        .color(Color::Muted),
                )
                .on_click(move |_, window, cx| {
                    if let Some((editor, callback)) = editor
                        .upgrade()
                        .zip(lineloft_actions::outline::TOGGLE_OUTLINE.get())
                    {
                        callback(editor.to_any_view(), window, cx);
                    }
                })
                .into_any_element(),
        );
    }
    Some(
        h_flex()
            .id(("status-path-breadcrumbs", editor.entity_id()))
            .min_w_0()
            .gap(px(4.))
            .overflow_x_scroll()
            .children(children)
            .into_any_element(),
    )
}

fn separator(cx: &App) -> AnyElement {
    Label::new("/")
        .size(LabelSize::Custom(WorkbenchTokens::label_size(cx)))
        .color(Color::Placeholder)
        .into_any_element()
}

struct DirectoryMenu {
    workspace: WeakEntity<Workspace>,
    worktree: Entity<Worktree>,
    directory: Arc<RelPath>,
    entries: Vec<Entry>,
    selected: usize,
    loading: bool,
    error: Option<String>,
    focus_handle: FocusHandle,
    scroll_handle: gpui::UniformListScrollHandle,
    load_task: Option<Task<()>>,
}

impl DirectoryMenu {
    fn new(
        workspace: WeakEntity<Workspace>,
        worktree: Entity<Worktree>,
        selected: Arc<RelPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let directory = Arc::from(selected.parent().unwrap_or(RelPath::empty()));
        let mut this = Self {
            workspace,
            worktree,
            directory,
            entries: Vec::new(),
            selected: 0,
            loading: false,
            error: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: gpui::UniformListScrollHandle::new(),
            load_task: None,
        };
        this.load(this.directory.clone(), Some(selected), window, cx);
        this
    }

    fn load(
        &mut self,
        directory: Arc<RelPath>,
        selected: Option<Arc<RelPath>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_task = None;
        self.directory = directory.clone();
        self.loading = true;
        self.error = None;
        self.entries.clear();
        self.selected = 0;
        let worktree = self.worktree.clone();
        let entry_id = worktree
            .read(cx)
            .entry_for_path(&directory)
            .map(|entry| entry.id);
        let load = entry_id
            .and_then(|id| worktree.update(cx, |worktree, cx| worktree.expand_entry(id, cx)));
        self.load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match load {
                Some(load) => load.await,
                None => Ok(()),
            };
            this.update_in(cx, |this, _, cx| {
                this.loading = false;
                if let Err(error) = result {
                    this.error = Some(format!("Unable to read folder: {error}"));
                } else {
                    this.entries = worktree
                        .read(cx)
                        .snapshot()
                        .child_entries(&directory)
                        .cloned()
                        .collect();
                    this.entries.sort_by_cached_key(|entry| {
                        (
                            !entry.kind.is_dir(),
                            entry.path.as_unix_str().to_lowercase(),
                        )
                    });
                    this.selected = selected
                        .and_then(|selected| {
                            this.entries.iter().position(|entry| entry.path == selected)
                        })
                        .unwrap_or(0);
                    this.scroll_handle
                        .scroll_to_item(this.selected, gpui::ScrollStrategy::Center);
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    fn move_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        self.selected = if forward {
            (self.selected + 1) % self.entries.len()
        } else {
            (self.selected + self.entries.len() - 1) % self.entries.len()
        };
        self.scroll_handle
            .scroll_to_item(self.selected, gpui::ScrollStrategy::Center);
        cx.notify();
    }

    fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.directory.parent() {
            self.load(Arc::from(parent), Some(self.directory.clone()), window, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(self.selected).cloned() else {
            return;
        };
        if entry.kind.is_dir() {
            self.load(entry.path, None, window, cx);
        } else {
            let path = ProjectPath {
                worktree_id: self.worktree.read(cx).id(),
                path: entry.path,
            };
            let workspace = self.workspace.clone();
            cx.emit(DismissEvent);
            window.defer(cx, move |window, cx| {
                workspace
                    .update(cx, |workspace, cx| {
                        workspace
                            .open_path(path, None, true, window, cx)
                            .detach_and_notify_err(workspace.weak_handle(), window, cx);
                    })
                    .log_err();
            });
        }
    }
}

impl Focusable for DirectoryMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl EventEmitter<DismissEvent> for DirectoryMenu {}

impl Render for DirectoryMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("breadcrumb-directory-menu")
            .debug_selector(|| "breadcrumb-directory-menu".into())
            .track_focus(&self.focus_handle)
            .key_context("menu")
            .w(px(280.))
            .max_w(window.viewport_size().width - px(16.))
            .p(px(6.))
            .gap(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(cx.theme().colors().border)
            .bg(cx.theme().colors().elevated_surface_background)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(
                cx.listener(|this, _: &menu::SelectNext, _, cx| this.move_selection(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.move_selection(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| this.confirm(window, cx)))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "left" {
                    this.go_up(window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "right"
                    && this
                        .entries
                        .get(this.selected)
                        .is_some_and(|entry| entry.kind.is_dir())
                {
                    this.confirm(window, cx);
                    cx.stop_propagation();
                }
            }))
            .when(!self.directory.is_empty(), |this| {
                this.child(
                    Button::new("breadcrumb-parent", "..")
                        .start_icon(Icon::new(IconName::ChevronLeft).size(IconSize::Small))
                        .on_click(cx.listener(|this, _, window, cx| this.go_up(window, cx))),
                )
            })
            .when(self.loading, |this| {
                this.child(Label::new(gpui::i18n::translate(cx, "Loading…")).color(Color::Muted))
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(Label::new(error).color(Color::Error))
            })
            .when(
                !self.loading && self.error.is_none() && self.entries.is_empty(),
                |this| {
                    this.child(
                        Label::new(gpui::i18n::translate(cx, "Empty folder")).color(Color::Muted),
                    )
                },
            )
            .child(
                uniform_list(
                    "breadcrumb-entries",
                    self.entries.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|index| {
                                let entry = this.entries.get(index)?;
                                Some(
                                    ListItem::new(index)
                                        .height(px(26.))
                                        .spacing(ListItemSpacing::Dense)
                                        .toggle_state(index == this.selected)
                                        .start_slot(
                                            Icon::new(if entry.kind.is_dir() {
                                                IconName::ChevronRight
                                            } else {
                                                IconName::File
                                            })
                                            .size(IconSize::Small),
                                        )
                                        .child(
                                            Label::new(
                                                entry
                                                    .path
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string(),
                                            )
                                            .size(LabelSize::Custom(WorkbenchTokens::label_size(
                                                cx,
                                            )))
                                            .single_line(),
                                        )
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.selected = index;
                                            this.confirm(window, cx);
                                        })),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .h(px((self.entries.len().min(12) * 26) as f32))
                .track_scroll(&self.scroll_handle),
            )
    }
}
