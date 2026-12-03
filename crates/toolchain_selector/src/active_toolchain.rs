use std::sync::Arc;

use editor::Editor;
use gpui::{
    Action as _, App, AsyncWindowContext, Context, Entity, IntoElement, ParentElement, ReadGlobal,
    Render, Styled, Subscription, Task, WeakEntity, Window, div,
};
use language::{Buffer, BufferEvent, LanguageName, Toolchain, ToolchainScope};
use project::{Project, ProjectPath, Toolchains, WorktreeId, toolchain_store::ToolchainStoreEvent};
use ui::{Button, ButtonCommon, Clickable, SharedString, Tooltip};
use util::{ResultExt, maybe, rel_path::RelPath};
use workspace::{HideStatusItem, StatusItemView, Workspace, item::ItemHandle};

use crate::ToolchainSelector;

pub struct ActiveToolchain {
    active_toolchain: Option<Toolchain>,
    term: SharedString,
    has_toolchain_support: bool,
    workspace: WeakEntity<Workspace>,
    active_buffer: Option<(WorktreeId, WeakEntity<Buffer>, Subscription)>,
    _update_toolchain_task: Task<Option<()>>,
}

impl ActiveToolchain {
    pub fn new(workspace: &Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<settings::SettingsStore>(|_, cx| cx.notify())
            .detach();
        if let Some(store) = workspace.project().read(cx).toolchain_store() {
            cx.subscribe_in(
                &store,
                window,
                |this, _, _: &ToolchainStoreEvent, window, cx| {
                    let editor = this
                        .workspace
                        .update(cx, |workspace, cx| {
                            workspace
                                .active_item(cx)
                                .and_then(|item| item.downcast::<Editor>())
                        })
                        .ok()
                        .flatten();
                    if let Some(editor) = editor {
                        this.update_lister(editor, window, cx);
                    }
                },
            )
            .detach();
        }
        Self {
            active_toolchain: None,
            active_buffer: None,
            term: SharedString::new_static("Toolchain"),
            has_toolchain_support: false,
            workspace: workspace.weak_handle(),

            _update_toolchain_task: Self::spawn_tracker_task(window, cx),
        }
    }
    fn spawn_tracker_task(window: &mut Window, cx: &mut Context<Self>) -> Task<Option<()>> {
        cx.spawn_in(window, async move |this, cx| {
            let did_set_toolchain = maybe!(async {
                let active_file = this
                    .read_with(cx, |this, _| {
                        this.active_buffer
                            .as_ref()
                            .map(|(_, buffer, _)| buffer.clone())
                    })
                    .ok()
                    .flatten()?;
                let workspace = this.read_with(cx, |this, _| this.workspace.clone()).ok()?;
                let language_name = active_file
                    .read_with(cx, |this, _| Some(this.language()?.name()))
                    .ok()
                    .flatten()?;
                let meta = workspace
                    .update(cx, |workspace, cx| {
                        let languages = workspace.project().read(cx).languages();
                        Project::toolchain_metadata(languages.clone(), language_name.clone())
                    })
                    .ok()?
                    .await?;
                this.update(cx, |this, cx| {
                    this.term = meta.term;
                    this.has_toolchain_support = true;
                    cx.notify();
                })
                .log_err();
                let (worktree_id, path) = active_file
                    .update(cx, |this, cx| {
                        this.file().and_then(|file| {
                            Some((file.worktree_id(cx), file.path().parent()?.into()))
                        })
                    })
                    .ok()
                    .flatten()?;
                let toolchain =
                    Self::active_toolchain(workspace, worktree_id, path, language_name, cx).await?;
                this.update(cx, |this, cx| {
                    this.active_toolchain = Some(toolchain);

                    cx.notify();
                })
                .ok()
            })
            .await
            .is_some();
            if !did_set_toolchain {
                this.update(cx, |this, cx| {
                    this.active_toolchain = None;
                    cx.notify();
                })
                .ok();
            }
            did_set_toolchain.then_some(())
        })
    }

    fn update_lister(
        &mut self,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = editor.read(cx);
        self.active_buffer = None;
        self.active_toolchain = None;
        self.has_toolchain_support = false;
        self._update_toolchain_task = Task::ready(None);
        if let Some(buffer) = editor.active_buffer(cx)
            && let Some(worktree_id) = buffer.read(cx).file().map(|file| file.worktree_id(cx))
        {
            let subscription = cx.subscribe_in(
                &buffer,
                window,
                |this, _, event: &BufferEvent, window, cx| {
                    if matches!(event, BufferEvent::LanguageChanged(_)) {
                        this.active_toolchain = None;
                        this.has_toolchain_support = false;
                        this._update_toolchain_task = Self::spawn_tracker_task(window, cx);
                        cx.notify();
                    }
                },
            );
            self.active_buffer = Some((worktree_id, buffer.downgrade(), subscription));
            self._update_toolchain_task = Self::spawn_tracker_task(window, cx);
        }

        cx.notify();
    }

    fn active_toolchain(
        workspace: WeakEntity<Workspace>,
        worktree_id: WorktreeId,
        relative_path: Arc<RelPath>,
        language_name: LanguageName,
        cx: &mut AsyncWindowContext,
    ) -> Task<Option<Toolchain>> {
        cx.spawn(async move |cx| {
            if cx
                .update(|_, cx| {
                    project::development_environment::runtime_override(
                        worktree_id,
                        &relative_path,
                        language_name.as_ref(),
                        cx,
                    )
                })
                .ok()
                .flatten()
                .is_some()
            {
                return None;
            }
            let workspace_id = workspace
                .read_with(cx, |this, _| this.database_id())
                .ok()
                .flatten()?;
            let selected_toolchain = workspace
                .update(cx, |this, cx| {
                    this.project().read(cx).active_toolchain(
                        ProjectPath {
                            worktree_id,
                            path: relative_path.clone(),
                        },
                        language_name.clone(),
                        cx,
                    )
                })
                .ok()?
                .await;
            if let Some(toolchain) = selected_toolchain {
                Some(toolchain)
            } else {
                let project = workspace
                    .read_with(cx, |this, _| this.project().clone())
                    .ok()?;
                let Toolchains {
                    toolchains,
                    root_path: relative_path,
                    user_toolchains,
                } = cx
                    .update(|_, cx| {
                        project.read(cx).available_toolchains(
                            ProjectPath {
                                worktree_id,
                                path: relative_path.clone(),
                            },
                            language_name,
                            cx,
                        )
                    })
                    .ok()?
                    .await?;
                // Since we don't have a selected toolchain, pick one for user here.
                let default_choice = user_toolchains
                    .iter()
                    .find_map(|(scope, toolchains)| {
                        if scope == &ToolchainScope::Global {
                            // Ignore global toolchains when making a default choice. They're unlikely to be the right choice.
                            None
                        } else {
                            toolchains.first()
                        }
                    })
                    .or_else(|| toolchains.toolchains.first())
                    .cloned();
                if let Some(toolchain) = &default_choice {
                    let worktree_root_path = project.read_with(cx, |this, cx| {
                        this.worktree_for_id(worktree_id, cx)
                            .map(|worktree| worktree.read(cx).abs_path())
                    })?;
                    let db = cx.update(|_, cx| workspace::WorkspaceDb::global(cx)).ok()?;
                    db.set_toolchain(
                        workspace_id,
                        worktree_root_path,
                        relative_path.clone(),
                        toolchain.clone(),
                    )
                    .await
                    .ok()?;
                    project
                        .update(cx, |this, cx| {
                            this.activate_toolchain(
                                ProjectPath {
                                    worktree_id,
                                    path: relative_path,
                                },
                                toolchain.clone(),
                                cx,
                            )
                        })
                        .await;
                }

                default_choice
            }
        })
    }
}

impl Render for ActiveToolchain {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.has_toolchain_support
            || self.active_buffer.is_none()
            || (!settings::ActiveWorkbenchUi::is_fleet(cx) && self.active_toolchain.is_none())
        {
            return div().hidden();
        }
        let configured = self
            .active_buffer
            .as_ref()
            .and_then(|(worktree_id, buffer, _)| {
                buffer
                    .read_with(cx, |buffer, cx| {
                        use settings::Settings as _;
                        let file = buffer.file()?;
                        let language = buffer.language()?.name();
                        let settings = project::project_settings::ProjectSettings::get(
                            Some(settings::SettingsLocation {
                                worktree_id: *worktree_id,
                                path: file.path(),
                            }),
                            cx,
                        );
                        let environment = &settings.project_environment;
                        let (value, field) = match language.as_ref() {
                            "Java" => (&environment.java_home, "java_home"),
                            "JavaScript" | "TypeScript" | "TSX" | "Vue.js" | "Vue" => {
                                (&environment.node_path, "node_path")
                            }
                            "Python" => (&environment.python_path, "python_path"),
                            "Go" => (&environment.go_path, "go_path"),
                            _ => return None,
                        };
                        let value = value.as_deref()?;
                        if value.trim().is_empty()
                            && project::development_environment::runtime_override(
                                *worktree_id,
                                file.path(),
                                language.as_ref(),
                                cx,
                            )
                            .is_none()
                        {
                            return None;
                        }
                        let path = std::path::Path::new(value);
                        let name = path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy();
                        Some((
                            if value.is_empty() {
                                format!("{}: Automatic", self.term)
                            } else {
                                format!("{}: {name}", self.term)
                            },
                            value.to_owned(),
                            field,
                            worktree_id.to_usize(),
                            file.path().clone(),
                        ))
                    })
                    .ok()
                    .flatten()
            });
        let label = configured
            .as_ref()
            .map(|(label, _, _, _, _)| SharedString::from(label.clone()))
            .unwrap_or_else(|| {
                self.active_toolchain
                    .as_ref()
                    .map(|toolchain| toolchain.name.clone())
                    .unwrap_or_else(|| format!("Select {}", self.term).into())
            });
        let tooltip = configured
            .as_ref()
            .map(|(_, path, _, _, _)| {
                if path.is_empty() {
                    "Automatic project environment; change in Toolchains settings".to_owned()
                } else {
                    format!("Configured toolchain: {path}\nChange or reset in Toolchains settings")
                }
            })
            .unwrap_or_else(|| format!("Select {}", self.term));

        div().child(
            Button::new("change-toolchain", label)
                .label_size(workspace::workbench_layout::status_label_size(cx))
                .tab_index(0isize)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some((_, _, field, worktree_id, file_path)) = &configured {
                        let project_id = WorktreeId::from_usize(*worktree_id);
                        let mut scopes = settings::SettingsStore::global(cx)
                            .get_all_files()
                            .into_iter()
                            .filter_map(|file| match file {
                                settings::SettingsFile::Project((id, path))
                                    if id == project_id && file_path.starts_with(&path) =>
                                {
                                    Some(path)
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        if let Some(workspace) = this.workspace.upgrade() {
                            scopes.extend(
                                workspace
                                    .read(cx)
                                    .project()
                                    .read(cx)
                                    .detected_projects(cx)
                                    .into_iter()
                                    .filter(|project| {
                                        project.worktree_id == project_id
                                            && file_path.starts_with(&project.path)
                                    })
                                    .map(|project| project.path),
                            );
                        }
                        let scope = scopes
                            .into_iter()
                            .max_by_key(|path| path.as_unix_str().len())
                            .unwrap_or_else(RelPath::empty_arc);
                        window.dispatch_action(
                            lineloft_actions::OpenSettingsAt {
                                path: format!("project_environment.{field}"),
                                target: Some(
                                    lineloft_actions::OpenSettingsAtTarget::ProjectDirectory {
                                        worktree_id: *worktree_id,
                                        path: scope.as_unix_str().into(),
                                    },
                                ),
                            }
                            .boxed_clone(),
                            cx,
                        );
                        return;
                    }
                    if let Some(workspace) = this.workspace.upgrade() {
                        workspace.update(cx, |workspace, cx| {
                            ToolchainSelector::toggle(workspace, window, cx)
                        });
                    }
                }))
                .tooltip(Tooltip::text(tooltip)),
        )
    }
}

impl StatusItemView for ActiveToolchain {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = active_pane_item.and_then(|item| item.downcast::<Editor>()) {
            self.update_lister(editor, window, cx);
        } else {
            self.active_buffer = None;
            self.active_toolchain = None;
            self.has_toolchain_support = false;
            self._update_toolchain_task = Task::ready(None);
        }
        cx.notify();
    }

    fn hide_setting(&self, _: &App) -> Option<HideStatusItem> {
        // The toolchain selector only appears when the active buffer has a
        // language with toolchain support.
        None
    }
}
