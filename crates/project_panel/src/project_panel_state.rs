use super::*;
use db::kvp::KeyValueStore;
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(super) struct ToolStatePersistence {
    key: Option<String>,
    saved: Option<SavedTree>,
    pub pending_save: Option<Task<()>>,
    restore_task: Option<Task<()>>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct SavedPath {
    root: PathBuf,
    path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct SavedTree {
    expanded: Vec<SavedPath>,
    unfolded: Vec<SavedPath>,
    selected: Option<SavedPath>,
    scroll: (f32, f32),
}

impl ProjectPanel {
    fn saved_entry(&self, id: ProjectEntryId, cx: &App) -> Option<SavedPath> {
        let tree = self.project.read(cx).worktree_for_entry(id, cx)?.read(cx);
        Some(SavedPath {
            root: tree.abs_path().to_path_buf(),
            path: tree.entry_for_id(id)?.path.as_unix_str().into(),
        })
    }

    fn find_saved_entry(&self, saved: &SavedPath, cx: &App) -> Option<SelectedEntry> {
        let relative_path = RelPath::from_unix_str(&saved.path).ok()?;
        self.project.read(cx).worktrees(cx).find_map(|tree| {
            let tree = tree.read(cx);
            if tree.abs_path().as_ref() != saved.root {
                return None;
            }
            Some(SelectedEntry {
                worktree_id: tree.id(),
                entry_id: tree.entry_for_path(relative_path)?.id,
            })
        })
    }

    pub(super) fn save_tool_state(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.tool_state.key.clone() else {
            return;
        };
        let mut state = SavedTree {
            expanded: self
                .state
                .expanded_dir_ids
                .values()
                .flatten()
                .filter_map(|id| self.saved_entry(*id, cx))
                .collect(),
            unfolded: self
                .state
                .unfolded_dir_ids
                .iter()
                .filter_map(|id| self.saved_entry(*id, cx))
                .collect(),
            selected: self
                .selection
                .and_then(|selection| self.saved_entry(selection.entry_id, cx)),
            scroll: (
                f32::from(self.scroll_handle.offset().x),
                f32::from(self.scroll_handle.offset().y),
            ),
        };
        state.expanded.sort();
        state.unfolded.sort();
        if self.tool_state.saved.as_ref() == Some(&state) {
            return;
        }
        let Some(json) = serde_json::to_string(&state).log_err() else {
            return;
        };
        self.tool_state.saved = Some(state);
        let database = KeyValueStore::global(cx);
        let executor = cx.background_executor().clone();
        self.tool_state.pending_save = Some(cx.background_spawn(async move {
            executor.timer(Duration::from_millis(250)).await;
            database.write_kvp(key, json).await.log_err();
        }));
    }

    pub(super) fn load_tool_state(
        &mut self,
        workspace_id: workspace::WorkspaceId,
        instance_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!(
            "workbench_files:v1:{}:{instance_id}",
            i64::from(workspace_id)
        );
        if self.tool_state.key.as_ref() == Some(&key) {
            return;
        }
        let state = KeyValueStore::global(cx)
            .read_kvp(&key)
            .log_err()
            .flatten()
            .and_then(|json| serde_json::from_str::<SavedTree>(&json).log_err());
        self.tool_state.key = None;
        let Some(mut state) = state else {
            self.tool_state.key = Some(key);
            return;
        };
        state.expanded.sort_by_key(|path| path.path.len());
        let scans = self
            .project
            .read(cx)
            .worktrees(cx)
            .filter_map(|tree| tree.read(cx).as_local().map(|local| local.scan_complete()))
            .collect::<Vec<_>>();
        self.tool_state.restore_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result: Result<()> = async {
                for scan in scans {
                    scan.await;
                }
                this.update(cx, |this, _| this.state.expanded_dir_ids.clear())?;
                for path in &state.expanded {
                    let task = this.update(cx, |this, cx| {
                        let entry = this.find_saved_entry(path, cx)?;
                        let expanded = this
                            .state
                            .expanded_dir_ids
                            .entry(entry.worktree_id)
                            .or_default();
                        if let Err(index) = expanded.binary_search(&entry.entry_id) {
                            expanded.insert(index, entry.entry_id);
                        }
                        this.project.update(cx, |project, cx| {
                            project.expand_entry(entry.worktree_id, entry.entry_id, cx)
                        })
                    })?;
                    if let Some(task) = task {
                        task.await.log_err();
                    }
                }
                let refresh = this.update_in(cx, |this, window, cx| {
                    this.state.unfolded_dir_ids = state
                        .unfolded
                        .iter()
                        .filter_map(|path| {
                            this.find_saved_entry(path, cx).map(|entry| entry.entry_id)
                        })
                        .collect();
                    this.selection = state
                        .selected
                        .as_ref()
                        .and_then(|path| this.find_saved_entry(path, cx));
                    this.update_visible_entries(None, false, false, window, cx);
                    std::mem::replace(
                        &mut this.update_visible_entries_task._visible_entries_task,
                        Task::ready(()),
                    )
                })?;
                refresh.await;
                let restored_panel = this.clone();
                this.update_in(cx, |_, window, _| {
                    window.on_next_frame(move |_, cx| {
                        restored_panel
                            .update(cx, |this, cx| {
                                if state.scroll.0.is_finite() && state.scroll.1.is_finite() {
                                    this.scroll_handle.set_offset(gpui::point(
                                        px(state.scroll.0),
                                        px(state.scroll.1),
                                    ));
                                }
                                this.tool_state.saved = Some(state);
                                this.tool_state.key = Some(key);
                                cx.notify();
                            })
                            .log_err();
                    });
                })?;
                Ok(())
            }
            .await;
            result.log_err();
        }));
    }
}
