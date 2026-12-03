use super::{
    Delegate, TextFinder,
    delegate::{PopulateProjectSearch, matches_to_multibuffer},
};
use crate::{ProjectSearchView, SearchOptions, search_bar::render_text_input};
use anyhow::Context as _;
use collections::HashMap;
use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use gpui::{
    Action, AnyElement, App, AsyncWindowContext, Context, DismissEvent, Entity, EventEmitter,
    FocusHandle, Focusable, Render, Subscription, Task, WeakEntity, Window,
};
use picker::Picker;
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use text::ToOffset;
use ui::Tooltip;
use ui::prelude::*;
use util::ResultExt;
use util::paths::PathMatcher;
use workspace::{
    Panel, Workspace, WorkspaceId,
    dock::{DockPosition, PanelEvent},
};

pub struct SearchTool {
    finder: Entity<TextFinder>,
    focus_handle: FocusHandle,
    position: DockPosition,
    state_key: Option<String>,
    last_state: Option<SearchToolState>,
    pending_save: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl SearchTool {
    pub fn load(
        workspace: WeakEntity<Workspace>,
        cx: AsyncWindowContext,
    ) -> Task<anyhow::Result<Entity<Self>>> {
        cx.spawn(async move |cx| {
            let delegate = workspace
                .update_in(cx, |workspace, window, cx| {
                    Delegate::new(workspace, window, cx)
                })?
                .await;
            cx.update(|window, cx| {
                let finder = cx.new(|cx| TextFinder::build(delegate, None, None, true, window, cx));
                cx.new(|cx| Self::from_finder(finder, window, cx))
            })
        })
    }

    pub(super) fn from_finder(
        finder: Entity<TextFinder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker = finder.read(cx).picker.clone();
        picker.update(cx, |picker, cx| {
            if picker.delegate.tool_controls.is_none() {
                picker.delegate.tool_controls = Some(SearchToolControls::new(picker, window, cx));
            }
        });
        let workspace = finder.read(cx).weak_workspace(cx);
        let subscription = cx.subscribe_in(
            &finder,
            window,
            move |_, _, _: &DismissEvent, window, cx| {
                let panel_id = cx.entity_id();
                let workspace = workspace.clone();
                window.defer(cx, move |window, cx| {
                    workspace
                        .update(cx, |workspace, cx| {
                            workspace.close_tool_panel(panel_id, window, cx);
                            workspace.focus_center_pane(window, cx);
                        })
                        .log_err();
                });
            },
        );
        Self {
            finder,
            focus_handle: cx.focus_handle(),
            position: DockPosition::Left,
            state_key: None,
            last_state: None,
            pending_save: None,
            _subscriptions: vec![
                subscription,
                cx.observe(&picker, |this, _, cx| this.persist(cx)),
                cx.on_app_quit(|this, _| this.pending_save.take().unwrap_or(Task::ready(()))),
            ],
        }
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.state_key.clone() else {
            return;
        };
        let state = SearchToolState::from_picker(self.finder.read(cx).picker.read(cx), cx);
        if self.last_state == state {
            return;
        }
        let Some(state) = state else {
            return;
        };
        let Some(value) = serde_json::to_string(&state).log_err() else {
            return;
        };
        self.last_state = Some(state);
        let database = KeyValueStore::global(cx);
        let executor = cx.background_executor().clone();
        self.pending_save = Some(cx.background_spawn(async move {
            executor.timer(Duration::from_millis(250)).await;
            database.write_kvp(key, value).await.log_err();
        }));
    }
}

impl Focusable for SearchTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PanelEvent> for SearchTool {}

impl Panel for SearchTool {
    fn persistent_name() -> &'static str {
        "Search"
    }
    fn panel_key() -> &'static str {
        "SearchTool"
    }
    fn restore_tool_state(
        &mut self,
        workspace_id: WorkspaceId,
        instance_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!(
            "workbench_search:v1:{}:{instance_id}",
            i64::from(workspace_id)
        );
        let saved = KeyValueStore::global(cx)
            .read_kvp(&key)
            .log_err()
            .flatten()
            .and_then(|json| serde_json::from_str::<SearchToolState>(&json).log_err());
        self.state_key = Some(key);
        if let Some(state) = saved {
            self.finder
                .read(cx)
                .picker
                .clone()
                .update(cx, |picker, cx| {
                    if let Some(controls) = &mut picker.delegate.tool_controls {
                        controls.restore(&state, window, cx);
                    }
                    picker.delegate.search_options =
                        SearchOptions::from_bits_truncate(state.options);
                    picker.set_query(&state.query, window, cx);
                    picker.refresh(window, cx);
                });
        }
        self.persist(cx);
    }

    fn position(&self, _: &Window, _: &App) -> DockPosition {
        self.position
    }
    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }
    fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
        self.position = position;
        cx.notify();
    }
    fn default_size(&self, _: &Window, _: &App) -> Pixels {
        px(360.)
    }
    fn icon(&self, _: &Window, _: &App) -> Option<IconName> {
        Some(IconName::MagnifyingGlass)
    }
    fn icon_tooltip(&self, _: &Window, _: &App) -> Option<&'static str> {
        Some("Search")
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(lineloft_actions::text_finder::Toggle)
    }
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.finder.focus_handle(cx)
    }
    fn activation_priority(&self) -> u32 {
        1
    }
}

impl Render for SearchTool {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("search-tool")
            .key_context("SearchTool")
            .track_focus(&self.focus_handle)
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(self.finder.clone())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SearchToolState {
    pub query: String,
    pub options: u8,
    pub replacement: String,
    pub include: String,
    pub exclude: String,
    pub show_replace: bool,
    pub show_filters: bool,
}

impl SearchToolState {
    pub(crate) fn from_picker(picker: &Picker<Delegate>, cx: &App) -> Option<Self> {
        let controls = picker.delegate.tool_controls.as_ref()?;
        Some(Self {
            query: picker.query(cx),
            options: picker.delegate.search_options.bits(),
            replacement: controls.replacement.read(cx).text(cx),
            include: controls.include.read(cx).text(cx),
            exclude: controls.exclude.read(cx).text(cx),
            show_replace: controls.show_replace,
            show_filters: controls.show_filters,
        })
    }
}

pub(crate) struct SearchToolControls {
    replacement: Entity<Editor>,
    include: Entity<Editor>,
    exclude: Entity<Editor>,
    show_replace: bool,
    show_filters: bool,
    pub(super) error: Option<String>,
    pending_replace: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl SearchToolControls {
    fn new(
        picker: &Picker<Delegate>,
        window: &mut Window,
        cx: &mut Context<Picker<Delegate>>,
    ) -> Self {
        let state = picker
            .delegate
            .project_search_view
            .read(cx)
            .search_tool_inputs(cx);
        let mut input = |placeholder: &'static str, text: &str| {
            cx.new(|cx| {
                let mut editor = Editor::single_line(window, cx);
                cx.observe_global_in::<gpui::i18n::InterfaceLocale>(
                    window,
                    move |editor: &mut Editor, window, cx| {
                        editor.set_placeholder_text(
                            gpui::i18n::translate(cx, placeholder),
                            window,
                            cx,
                        );
                    },
                )
                .detach();
                editor.set_placeholder_text(gpui::i18n::translate(cx, placeholder), window, cx);
                editor.set_text(text, window, cx);
                editor
            })
        };
        let replacement = input("Replace with…", &state.replacement);
        let include = input("Include: src/**, *.rs", &state.include);
        let exclude = input("Exclude: vendor/**, *.lock", &state.exclude);
        cx.observe_global_in::<gpui::i18n::InterfaceLocale>(
            window,
            |picker: &mut Picker<Delegate>, window, cx| {
                picker.refresh_placeholder(window, cx);
                cx.notify();
            },
        )
        .detach();
        let subscriptions = [(&replacement, false), (&include, true), (&exclude, true)]
            .into_iter()
            .map(|(editor, affects_query)| {
                cx.subscribe_in(editor, window, move |picker, _, event, window, cx| {
                    if matches!(event, EditorEvent::Edited { .. }) {
                        if affects_query {
                            picker.refresh(window, cx);
                        }
                        cx.notify();
                    }
                })
            })
            .collect();
        Self {
            replacement,
            include,
            exclude,
            show_replace: state.show_replace,
            show_filters: state.show_filters,
            error: None,
            pending_replace: None,
            _subscriptions: subscriptions,
        }
    }

    fn restore(
        &mut self,
        state: &SearchToolState,
        window: &mut Window,
        cx: &mut Context<Picker<Delegate>>,
    ) {
        self.show_replace = state.show_replace;
        self.show_filters = state.show_filters;
        for (editor, text) in [
            (&self.replacement, &state.replacement),
            (&self.include, &state.include),
            (&self.exclude, &state.exclude),
        ] {
            editor.update(cx, |editor, cx| editor.set_text(text.as_str(), window, cx));
        }
    }

    pub(crate) fn replacing(&self) -> bool {
        self.pending_replace.is_some()
    }

    pub(super) fn path_filters(
        &self,
        search: &Entity<ProjectSearchView>,
        cx: &App,
    ) -> anyhow::Result<(PathMatcher, PathMatcher)> {
        if !self.show_filters {
            return Ok((PathMatcher::default(), PathMatcher::default()));
        }
        let search = search.read(cx);
        let include = search
            .parse_path_matches(self.include.read(cx).text(cx), cx)
            .context("Invalid include pattern")?;
        let exclude = search
            .parse_path_matches(self.exclude.read(cx).text(cx), cx)
            .context("Invalid exclude pattern")?;
        Ok((include, exclude))
    }

    pub(super) fn render(
        &self,
        delegate: &Delegate,
        window: &mut Window,
        cx: &mut Context<Picker<Delegate>>,
    ) -> AnyElement {
        let disabled = delegate.search_pending
            || self.replacing()
            || self.error.is_some()
            || delegate.matches.is_empty();
        let input = |id: &'static str, editor: &Entity<Editor>| {
            h_flex()
                .id(id)
                .w_full()
                .min_w_0()
                .min_h(px(28.))
                .px_2()
                .py_1()
                .rounded_sm()
                .border_1()
                .border_color(if editor.focus_handle(cx).contains_focused(window, cx) {
                    cx.theme().colors().border_focused
                } else {
                    cx.theme().colors().border
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(render_text_input(editor, None, cx)),
                )
        };
        v_flex()
            .key_context("SearchToolInputs")
            .debug_selector(|| "search-tool-controls".to_string())
            .flex_shrink_0()
            .px_2()
            .pb_2()
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(
                            "search-tool-toggle-replace",
                            gpui::i18n::translate(cx, "Replace"),
                        )
                        .size(ButtonSize::Compact)
                        .toggle_state(self.show_replace)
                        .on_click(cx.listener(|picker, _, _, cx| {
                            if let Some(controls) = &mut picker.delegate.tool_controls {
                                controls.show_replace = !controls.show_replace;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(
                            "search-tool-toggle-filters",
                            gpui::i18n::translate(cx, "Paths"),
                        )
                        .size(ButtonSize::Compact)
                        .toggle_state(self.show_filters)
                        .on_click(cx.listener(|picker, _, window, cx| {
                            if let Some(controls) = &mut picker.delegate.tool_controls {
                                controls.show_filters = !controls.show_filters;
                            }
                            picker.refresh(window, cx);
                        })),
                    )
                    .child(div().flex_1())
                    .child(
                        IconButton::new("search-tool-refresh", IconName::ArrowCircle)
                            .aria_label(gpui::i18n::translate(cx, "Refresh Search"))
                            .tooltip(Tooltip::text(gpui::i18n::translate(cx, "Refresh Search")))
                            .on_click(
                                cx.listener(|picker, _, window, cx| picker.refresh(window, cx)),
                            ),
                    ),
            )
            .when(self.show_replace, |this| {
                this.child(
                    h_flex()
                        .gap_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(input("search-tool-replacement", &self.replacement)),
                        )
                        .child(
                            IconButton::new("search-tool-replace-next", IconName::ReplaceNext)
                                .disabled(disabled)
                                .aria_label(gpui::i18n::translate(cx, "Replace Selected Match"))
                                .tooltip(Tooltip::text(gpui::i18n::translate(
                                    cx,
                                    "Replace Selected Match",
                                )))
                                .on_click(cx.listener(|picker, _, window, cx| {
                                    Self::replace(picker, false, window, cx)
                                })),
                        )
                        .child(
                            IconButton::new("search-tool-replace-all", IconName::ReplaceAll)
                                .disabled(disabled)
                                .aria_label(gpui::i18n::translate(cx, "Replace All Results"))
                                .tooltip(Tooltip::text(
                                    gpui::i18n::translate(cx, "Replace All {count} Results")
                                        .replace("{count}", &delegate.matches.len().to_string()),
                                ))
                                .on_click(cx.listener(|picker, _, window, cx| {
                                    Self::replace(picker, true, window, cx)
                                })),
                        ),
                )
            })
            .when(self.show_filters, |this| {
                this.child(input("search-tool-include", &self.include))
                    .child(input("search-tool-exclude", &self.exclude))
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    Label::new(match error.as_str() {
                        "A matching file is read-only"
                        | "Search results changed; refresh the search before replacing"
                        | "Search changed before replacement"
                        | "Replacement text changed"
                        | "Invalid include pattern"
                        | "Invalid exclude pattern" => gpui::i18n::translate(cx, &error),
                        _ => &error,
                    })
                    .size(LabelSize::Small)
                    .color(Color::Error)
                    .line_clamp(3),
                )
            })
            .into_any_element()
    }

    fn replace(
        picker: &mut Picker<Delegate>,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Delegate>>,
    ) {
        let Some(controls) = picker.delegate.tool_controls.as_ref() else {
            return;
        };
        if picker.delegate.search_pending || controls.replacing() || controls.error.is_some() {
            return;
        }
        let Some(query) = picker.delegate.active_query.clone() else {
            return;
        };
        let replacement = controls.replacement.read(cx).text(cx);
        let query = query.with_replacement(replacement.clone());
        let matches = if all {
            picker.delegate.matches.clone()
        } else {
            picker
                .delegate
                .selected_search_match()
                .cloned()
                .into_iter()
                .collect()
        };
        if matches.is_empty() {
            return;
        }
        let cancel_flag = Arc::clone(&picker.delegate.cancel_flag);
        let search = picker.delegate.project_search_view.clone();
        let mut snapshots = HashMap::default();
        for matched in &matches {
            snapshots
                .entry(matched.buffer.entity_id())
                .or_insert_with(|| (matched.buffer.clone(), matched.buffer.read(cx).snapshot()));
        }
        let task = cx.spawn_in(window, async move |picker, cx| {
            let result: anyhow::Result<()> = async {
                for (buffer, snapshot) in snapshots.values() {
                    anyhow::ensure!(
                        !buffer.read_with(cx, |buffer, _| buffer.read_only()),
                        "A matching file is read-only"
                    );
                    let current = query.search(snapshot, None).await;
                    // Anchors follow edits, but can no longer be matches for the original query.
                    anyhow::ensure!(
                        matches
                            .iter()
                            .filter(|matched| matched.buffer == *buffer)
                            .all(|matched| {
                                let range = matched.anchor_range.start.to_offset(snapshot)
                                    ..matched.anchor_range.end.to_offset(snapshot);
                                current
                                    .binary_search_by_key(&(range.start, range.end), |range| {
                                        (range.start, range.end)
                                    })
                                    .is_ok()
                            }),
                        "Search results changed; refresh the search before replacing"
                    );
                }
                anyhow::ensure!(
                    !cancel_flag.load(Ordering::SeqCst),
                    "Search changed before replacement"
                );
                anyhow::ensure!(
                    matches!(
                        matches_to_multibuffer(&search, &matches, cx).await,
                        PopulateProjectSearch::Completed
                    ),
                    "Search changed before replacement"
                );
                picker.update_in(cx, |picker, window, cx| {
                    anyhow::ensure!(
                        !cancel_flag.load(Ordering::SeqCst),
                        "Search changed before replacement"
                    );
                    anyhow::ensure!(
                        picker
                            .delegate
                            .tool_controls
                            .as_ref()
                            .is_some_and(
                                |controls| controls.replacement.read(cx).text(cx) == replacement
                            ),
                        "Replacement text changed"
                    );
                    anyhow::ensure!(
                        snapshots
                            .values()
                            .all(|(buffer, snapshot)| buffer.read(cx).version()
                                == *snapshot.version()
                                && !buffer.read(cx).read_only()),
                        "Files changed before replacement; refresh the search"
                    );
                    search.update(cx, |search, cx| {
                        search.replace_search_tool_matches(&query, window, cx)
                    });
                    picker.delegate.selected_matches.clear();
                    picker.refresh(window, cx);
                    Ok(())
                })?
            }
            .await;
            picker
                .update(cx, |picker, cx| {
                    if let Some(controls) = &mut picker.delegate.tool_controls {
                        controls.pending_replace = None;
                        if !cancel_flag.load(Ordering::SeqCst) {
                            if let Err(error) = result {
                                controls.error = Some(error.to_string());
                            }
                        }
                    }
                    cx.notify();
                })
                .log_err();
        });
        if let Some(controls) = &mut picker.delegate.tool_controls {
            controls.pending_replace = Some(task);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use editor::Editor;
    use gpui::{TestAppContext, VisualTestContext, WindowHandle};
    use picker::PickerDelegate;
    use project::{FakeFs, Project};
    use serde_json::json;
    use settings::{ActiveWorkbenchUi, SettingsStore, WorkbenchUi};
    use util::path;
    use workspace::MultiWorkspace;

    use super::*;
    use crate::{
        ProjectSearchView, SearchOptions,
        project_search::QuerySeed,
        text_finder::{SearchSeed, ToProjectSearch, ToSearchTool},
    };

    async fn setup(cx: &mut TestAppContext) -> (Entity<Workspace>, WindowHandle<MultiWorkspace>) {
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            cx.set_global(db::AppDatabase::test_new());
            cx.set_global(ActiveWorkbenchUi {
                mode: WorkbenchUi::Fleet,
                launch_override: false,
            });
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/dir"),
            json!({"one.rs": "alpha alpha\n", "two.rs": "beta beta\n"}),
        )
        .await;
        let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
        let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |workspace, cx| {
                    workspace.set_random_database_id();
                    workspace.flush_serialization(window, cx)
                })
            })
            .unwrap()
            .await;
        (workspace, window)
    }

    fn finish_search(cx: &VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn test_search_tools_keep_independent_queries_and_survive_confirmation(
        cx: &mut TestAppContext,
    ) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let first = cx
            .update(|window, cx| SearchTool::load(workspace.downgrade(), window.to_async(cx)))
            .await
            .unwrap();
        let second = cx
            .update(|window, cx| SearchTool::load(workspace.downgrade(), window.to_async(cx)))
            .await
            .unwrap();
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .add_new_tool_panel(first.clone(), DockPosition::Left, window, cx)
                .unwrap();
            workspace
                .add_new_tool_panel(second.clone(), DockPosition::Right, window, cx)
                .unwrap();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("search-tool-controls").is_some());
        let first_picker = first.read_with(cx, |tool, cx| tool.finder.read(cx).picker.clone());
        let second_picker = second.read_with(cx, |tool, cx| tool.finder.read(cx).picker.clone());
        cx.update(|window, cx| {
            assert_ne!(
                first_picker.read(cx).delegate.project_search_view,
                second_picker.read(cx).delegate.project_search_view
            );
            assert_eq!(
                first_picker.read(cx).delegate.project(cx),
                second_picker.read(cx).delegate.project(cx)
            );
            first_picker.update(cx, |picker, cx| {
                picker.delegate.search_options = SearchOptions::CASE_SENSITIVE;
                picker.set_query("ALPHA", window, cx);
            });
            second_picker.update(cx, |picker, cx| picker.set_query("beta", window, cx));
        });
        finish_search(cx);
        first_picker.read_with(cx, |picker, _| assert!(picker.delegate.matches.is_empty()));
        second_picker.read_with(cx, |picker, cx| {
            assert_eq!(picker.query(cx), "beta");
            assert_eq!(picker.delegate.matches.len(), 2);
            assert!(
                !picker
                    .delegate
                    .search_options
                    .contains(SearchOptions::CASE_SENSITIVE)
            );
        });

        first_picker.update_in(cx, |picker, window, cx| {
            picker.set_query("missing", window, cx);
            picker.set_query("alpha", window, cx);
        });
        finish_search(cx);
        first_picker.update_in(cx, |picker, window, cx| {
            assert_eq!(picker.delegate.matches.len(), 2);
            picker.delegate.confirm(false, window, cx);
        });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            assert!(workspace.all_docks().iter().any(|dock| {
                let dock = dock.read(cx);
                dock.is_open() && dock.panel_for_id(first.entity_id()).is_some()
            }));
            let editor = workspace.active_item_as::<Editor>(cx).unwrap();
            assert_eq!(editor.read(cx).text(cx), "alpha alpha\n");
        });
        first_picker.update_in(cx, |picker, window, cx| {
            picker.delegate.dismissed(window, cx)
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(
                workspace
                    .read(cx)
                    .active_pane()
                    .focus_handle(cx)
                    .contains_focused(window, cx)
            );
        });
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.close_tool_panel(first.entity_id(), window, cx);
        });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            assert!(
                workspace
                    .all_docks()
                    .iter()
                    .all(|dock| { dock.read(cx).panel_for_id(first.entity_id()).is_none() })
            );
            assert!(
                workspace
                    .all_docks()
                    .iter()
                    .any(|dock| { dock.read(cx).panel_for_id(second.entity_id()).is_some() })
            );
        });
        second_picker.read_with(cx, |picker, cx| {
            assert_eq!(picker.query(cx), "beta");
            assert_eq!(picker.delegate.matches.len(), 2);
        });
    }

    #[gpui::test]
    async fn test_modal_search_transfers_to_tool_then_results_tab_without_recreating_session(
        cx: &mut TestAppContext,
    ) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        workspace
            .update_in(cx, |workspace, window, cx| {
                TextFinder::open(
                    workspace,
                    Some(SearchSeed {
                        query: QuerySeed::Query("alpha".into()),
                        options: Some(SearchOptions::CASE_SENSITIVE),
                    }),
                    window,
                    cx,
                )
            })
            .await;
        let finder = workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<TextFinder>(cx).unwrap()
        });
        let picker = finder.read_with(cx, |finder, _| finder.picker.clone());
        let search = picker.read_with(cx, |picker, _| picker.delegate.project_search_view.clone());
        // Move while the debounce is pending so the transfer also exercises an ongoing search.
        finder.update_in(cx, |finder, window, cx| {
            finder.to_search_tool(&ToSearchTool, window, cx);
        });
        finish_search(cx);
        let tool = workspace.read_with(cx, |workspace, cx| {
            assert!(workspace.active_modal::<TextFinder>(cx).is_none());
            workspace
                .all_docks()
                .iter()
                .find_map(|dock| {
                    dock.read(cx)
                        .active_panel()?
                        .to_any()
                        .downcast::<SearchTool>()
                        .ok()
                })
                .unwrap()
        });
        tool.read_with(cx, |tool, cx| {
            assert_eq!(tool.finder, finder);
            assert!(tool.finder.read(cx).is_panel);
            let picker = picker.read(cx);
            assert_eq!(picker.query(cx), "alpha");
            assert_eq!(picker.delegate.matches.len(), 2);
            assert_eq!(
                picker.delegate.search_options,
                SearchOptions::CASE_SENSITIVE
            );
            assert_eq!(picker.delegate.project_search_view, search);
        });
        finder.update_in(cx, |finder, window, cx| {
            finder.to_project_search(&ToProjectSearch, window, cx);
        });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            assert!(
                workspace
                    .all_docks()
                    .iter()
                    .all(|dock| { dock.read(cx).panel_for_id(tool.entity_id()).is_none() })
            );
            assert_eq!(
                workspace.active_item_as::<ProjectSearchView>(cx),
                Some(search)
            );
        });
    }

    async fn new_tool(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> (Entity<SearchTool>, Entity<Picker<Delegate>>) {
        let tool = cx
            .update(|window, cx| SearchTool::load(workspace.downgrade(), window.to_async(cx)))
            .await
            .unwrap();
        let picker = tool.read_with(cx, |tool, cx| tool.finder.read(cx).picker.clone());
        (tool, picker)
    }

    #[gpui::test]
    async fn test_search_tool_filters_fail_closed_and_transfer_to_tab(cx: &mut TestAppContext) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let (tool, picker) = new_tool(&workspace, cx).await;
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .add_new_tool_panel(tool.clone(), DockPosition::Left, window, cx)
                .unwrap()
        });
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.tool_controls.as_mut().unwrap().restore(
                &SearchToolState {
                    include: "one.rs".into(),
                    show_filters: true,
                    show_replace: true,
                    replacement: "replacement".into(),
                    ..Default::default()
                },
                window,
                cx,
            );
            picker.set_query("a", window, cx);
        });
        finish_search(cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.matches.len(), 4);
        });
        let include = picker.read_with(cx, |picker, _| {
            picker
                .delegate
                .tool_controls
                .as_ref()
                .unwrap()
                .include
                .clone()
        });
        include.update_in(cx, |editor, window, cx| editor.set_text("[", window, cx));
        finish_search(cx);
        picker.read_with(cx, |picker, _| {
            assert!(picker.delegate.active_query.is_none());
            assert!(picker.delegate.matches.is_empty());
            assert!(
                picker
                    .delegate
                    .tool_controls
                    .as_ref()
                    .unwrap()
                    .error
                    .is_some()
            );
        });
        include.update_in(cx, |editor, window, cx| {
            editor.set_text("two.rs", window, cx)
        });
        finish_search(cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.matches.len(), 2);
        });
        tool.read_with(cx, |tool, _| tool.finder.clone())
            .update_in(cx, |finder, window, cx| {
                finder.to_project_search(&ToProjectSearch, window, cx)
            });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            let search = workspace.active_item_as::<ProjectSearchView>(cx).unwrap();
            let state = search.read(cx).search_tool_inputs(cx);
            assert_eq!(state.include, "two.rs");
            assert_eq!(state.replacement, "replacement");
            assert!(state.show_filters && state.show_replace);
        });
    }

    #[gpui::test]
    async fn changing_language_preserves_search_and_replacement_text(cx: &mut TestAppContext) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let (_tool, picker) = new_tool(&workspace, cx).await;
        picker.update_in(cx, |picker, window, cx| {
            picker.set_query("Search", window, cx);
            let replacement = &picker.delegate.tool_controls.as_ref().unwrap().replacement;
            replacement.update(cx, |editor, cx| editor.set_text("Commit", window, cx));
            cx.set_global(gpui::i18n::InterfaceLocale::SimplifiedChinese);
        });
        cx.run_until_parked();
        picker.update(cx, |picker, cx| {
            assert_eq!(picker.query(cx), "Search");
            let replacement = &picker.delegate.tool_controls.as_ref().unwrap().replacement;
            replacement.update(cx, |editor, cx| {
                assert_eq!(editor.text(cx), "Commit");
                assert_eq!(editor.placeholder_text(cx).as_deref(), Some("替换为…"));
            });
        });
    }

    #[gpui::test]
    async fn test_search_tool_restores_each_instance_state(cx: &mut TestAppContext) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let (first, first_picker) = new_tool(&workspace, cx).await;
        let (second, second_picker) = new_tool(&workspace, cx).await;
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .add_tool_panel(
                    first.clone(),
                    "first".into(),
                    DockPosition::Left,
                    false,
                    window,
                    cx,
                )
                .unwrap();
            workspace
                .add_tool_panel(
                    second.clone(),
                    "second".into(),
                    DockPosition::Right,
                    false,
                    window,
                    cx,
                )
                .unwrap();
        });
        first_picker.update_in(cx, |picker, window, cx| {
            picker.delegate.tool_controls.as_mut().unwrap().restore(
                &SearchToolState {
                    replacement: "$1".into(),
                    include: "one.rs".into(),
                    exclude: "vendor/**".into(),
                    show_replace: true,
                    show_filters: true,
                    ..Default::default()
                },
                window,
                cx,
            );
            picker.delegate.search_options = SearchOptions::REGEX | SearchOptions::CASE_SENSITIVE;
            picker.set_query("(alpha)", window, cx);
        });
        second_picker.update_in(cx, |picker, window, cx| {
            picker.set_query("beta", window, cx)
        });
        finish_search(cx);
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        let first_state = first_picker
            .read_with(cx, SearchToolState::from_picker)
            .unwrap();
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.close_tool_panel(first.entity_id(), window, cx);
            workspace.close_tool_panel(second.entity_id(), window, cx);
        });
        let (restored_first, restored_first_picker) = new_tool(&workspace, cx).await;
        let (restored_second, restored_second_picker) = new_tool(&workspace, cx).await;
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .add_tool_panel(
                    restored_first,
                    "first".into(),
                    DockPosition::Bottom,
                    false,
                    window,
                    cx,
                )
                .unwrap();
            workspace
                .add_tool_panel(
                    restored_second,
                    "second".into(),
                    DockPosition::Right,
                    false,
                    window,
                    cx,
                )
                .unwrap();
        });
        finish_search(cx);
        assert_eq!(
            restored_first_picker.read_with(cx, SearchToolState::from_picker),
            Some(first_state)
        );
        restored_second_picker.read_with(cx, |picker, cx| {
            assert_eq!(picker.query(cx), "beta");
            assert_eq!(picker.delegate.matches.len(), 2);
            assert!(!picker.delegate.tool_controls.as_ref().unwrap().show_replace);
        });
    }

    #[gpui::test]
    async fn test_search_tool_regex_replace_is_undoable_and_cannot_use_pending_results(
        cx: &mut TestAppContext,
    ) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let (_tool, picker) = new_tool(&workspace, cx).await;
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.search_options = SearchOptions::REGEX;
            picker.set_query("(al)(pha)", window, cx);
            let replacement = picker
                .delegate
                .tool_controls
                .as_ref()
                .unwrap()
                .replacement
                .clone();
            replacement.update(cx, |editor, cx| editor.set_text("$2-$1", window, cx));
            SearchToolControls::replace(picker, true, window, cx);
            assert!(!picker.delegate.tool_controls.as_ref().unwrap().replacing());
        });
        finish_search(cx);
        let buffer = picker.read_with(cx, |picker, _| picker.delegate.matches[0].buffer.clone());
        picker.update_in(cx, |picker, window, cx| {
            SearchToolControls::replace(picker, true, window, cx)
        });
        finish_search(cx);
        buffer.read_with(cx, |buffer, _| assert_eq!(buffer.text(), "pha-al pha-al\n"));
        let editor = picker.read_with(cx, |picker, cx| {
            picker
                .delegate
                .project_search_view
                .read(cx)
                .results_editor()
                .clone()
        });
        editor.update_in(cx, |editor, window, cx| {
            editor.undo(&editor::actions::Undo, window, cx)
        });
        buffer.read_with(cx, |buffer, _| assert_eq!(buffer.text(), "alpha alpha\n"));
        picker.update_in(cx, |picker, window, cx| picker.refresh(window, cx));
        finish_search(cx);
        picker.update_in(cx, |picker, window, cx| {
            SearchToolControls::replace(picker, true, window, cx);
            picker.set_query("beta", window, cx);
        });
        finish_search(cx);
        buffer.read_with(cx, |buffer, _| assert_eq!(buffer.text(), "alpha alpha\n"));
    }

    #[gpui::test]
    async fn test_search_tool_rejects_matches_changed_in_buffer(cx: &mut TestAppContext) {
        let (workspace, window) = setup(cx).await;
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let (_tool, picker) = new_tool(&workspace, cx).await;
        picker.update_in(cx, |picker, window, cx| {
            picker.set_query("alpha", window, cx)
        });
        finish_search(cx);
        let buffer = picker.read_with(cx, |picker, _| picker.delegate.matches[0].buffer.clone());
        buffer.update(cx, |buffer, cx| {
            buffer.edit([(0..5, "omega")], None, cx);
        });
        picker.update_in(cx, |picker, window, cx| {
            SearchToolControls::replace(picker, true, window, cx)
        });
        finish_search(cx);
        buffer.read_with(cx, |buffer, _| assert_eq!(buffer.text(), "omega alpha\n"));
        picker.read_with(cx, |picker, _| {
            assert!(
                picker
                    .delegate
                    .tool_controls
                    .as_ref()
                    .unwrap()
                    .error
                    .as_deref()
                    .unwrap()
                    .contains("changed")
            )
        });
    }
}
