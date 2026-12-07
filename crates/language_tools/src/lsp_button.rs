use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use language::language_settings::{EditPredictionProvider, all_language_settings};

use client::proto;
use collections::HashSet;
use editor::{Editor, EditorEvent};
use gpui::i18n::{InterfaceLocale, translate};
use gpui::{Action as _, Anchor, App, Entity, Subscription, Task, TaskExt, WeakEntity, actions};
use language::{BinaryStatus, BufferId, ServerHealth};
use lsp::{LanguageServerId, LanguageServerName, LanguageServerSelector};
use path::PathStyle;
use project::{
    LspStore, LspStoreEvent, ProjectPath, Worktree,
    lsp_store::log_store::GlobalLogStore,
    lsp_store::maven_sync::{MavenProjectsChanged, MavenSyncStatus},
    lsp_store::project_services::{ProjectServiceStatus, ProjectServicesChanged},
    project_settings::ProjectSettings,
    trusted_worktrees::TrustedWorktrees,
};
use settings::{Settings as _, SettingsStore};
use ui::{
    ContextMenu, ContextMenuEntry, Indicator, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*,
};

use util::{ResultExt, paths::PathExt, rel_path::RelPath};
use workspace::{StatusItemView, ToggleWorktreeSecurity, Workspace};

use crate::lsp_log_view;

actions!(
    lsp_tool,
    [
        /// Toggles the language server tool menu.
        ToggleMenu
    ]
);

pub struct LspButton {
    server_state: Entity<LanguageServerState>,
    popover_menu_handle: PopoverMenuHandle<ContextMenu>,
    lsp_menu: Option<Entity<ContextMenu>>,
    lsp_menu_refresh: Task<()>,
    _subscriptions: Vec<Subscription>,
}

struct LanguageServerState {
    items: Vec<LspMenuItem>,
    workspace: WeakEntity<Workspace>,
    lsp_store: WeakEntity<LspStore>,
    active_editor: Option<ActiveEditor>,
    language_servers: LanguageServers,
    show_resources: bool,
}

impl std::fmt::Debug for LanguageServerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanguageServerState")
            .field("items", &self.items)
            .field("workspace", &self.workspace)
            .field("lsp_store", &self.lsp_store)
            .field("active_editor", &self.active_editor)
            .field("language_servers", &self.language_servers)
            .finish_non_exhaustive()
    }
}

struct ActiveEditor {
    editor: WeakEntity<Editor>,
    _editor_subscription: Subscription,
    editor_buffers: HashSet<BufferId>,
}

impl std::fmt::Debug for ActiveEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveEditor")
            .field("editor", &self.editor)
            .field("editor_buffers", &self.editor_buffers)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default, Clone)]
struct LanguageServers {
    health_statuses: HashMap<LanguageServerId, LanguageServerHealthStatus>,
    binary_statuses: HashMap<LanguageServerName, LanguageServerBinaryStatus>,
    servers_per_buffer_abs_path: HashMap<PathBuf, ServersForPath>,
}

#[derive(Debug, Clone)]
struct ServersForPath {
    servers: HashMap<LanguageServerId, Option<LanguageServerName>>,
    worktree: Option<WeakEntity<Worktree>>,
}

#[derive(Debug, Clone)]
struct LanguageServerHealthStatus {
    name: LanguageServerName,
    health: Option<(Option<SharedString>, ServerHealth)>,
}

#[derive(Debug, Clone)]
struct LanguageServerBinaryStatus {
    status: BinaryStatus,
    message: Option<SharedString>,
}

#[derive(Debug, Clone)]
struct ServerInfo {
    name: LanguageServerName,
    id: LanguageServerId,
    health: Option<ServerHealth>,
    binary_status: Option<LanguageServerBinaryStatus>,
    message: Option<SharedString>,
}

#[derive(Default, Clone)]
struct ServerMetadata {
    supports_definition: bool,
    server_version: Option<SharedString>,
    binary_display_path: Option<SharedString>,
    process_id: Option<u32>,
    progress: Option<SharedString>,
}

impl ServerInfo {
    fn server_selector(&self) -> LanguageServerSelector {
        LanguageServerSelector::Id(self.id)
    }

    fn can_stop(&self) -> bool {
        self.binary_status.as_ref().is_none_or(|status| {
            matches!(status.status, BinaryStatus::None | BinaryStatus::Starting)
        })
    }
}

pub(crate) fn service_name(name: &LanguageServerName) -> &str {
    match name.0.as_ref() {
        "jdtls" => "Java",
        "gopls" => "Go",
        "vtsls" | "typescript-language-server" => "TypeScript / JavaScript",
        "vue-language-server" | "vue" => "Vue",
        "pyright" | "basedpyright" => "Python",
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ServiceStatus {
    Checking,
    Downloading,
    Starting,
    Stopping,
    Stopped,
    Error,
    Warning,
    Working,
    Running,
}

impl ServiceStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking for Update…",
            Self::Downloading => "Downloading…",
            Self::Starting => "Starting…",
            Self::Stopping => "Stopping…",
            Self::Stopped => "Stopped",
            Self::Error => "Error",
            Self::Warning => "Warning",
            Self::Working => "Working…",
            Self::Running => "Running",
        }
    }
    fn detail<'a>(
        self,
        locale: InterfaceLocale,
        supports_definition: bool,
        progress: Option<&'a str>,
        message: Option<&'a str>,
    ) -> &'a str {
        let localized = locale.text(self.label());
        match self {
            Self::Running if supports_definition => locale.text("Go to Definition available"),
            Self::Working => progress.unwrap_or(localized),
            Self::Warning | Self::Error => message.unwrap_or(localized),
            _ => localized,
        }
    }
}

fn maven_status_label(
    status: &MavenSyncStatus,
    has_error: bool,
    paused: bool,
    locale: InterfaceLocale,
) -> &'static str {
    let english = if has_error {
        "Needs attention"
    } else if paused {
        "Java service paused"
    } else {
        match status {
            MavenSyncStatus::Detected => "Detected",
            MavenSyncStatus::NeedsSync => "Changes pending",
            MavenSyncStatus::Syncing => "Synchronizing…",
            MavenSyncStatus::Requested => "Sync requested",
            MavenSyncStatus::ModelReported => "Model available",
            MavenSyncStatus::Failed(_) => "Needs attention",
        }
    };
    locale.text(english)
}

fn status_summary(detail: &str) -> String {
    let mut chars = detail
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(detail)
        .trim()
        .chars();
    let mut text: String = chars.by_ref().take(64).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn bulk_service_action(restart: bool, store: WeakEntity<LspStore>, cx: &App) -> ContextMenuEntry {
    ContextMenuEntry::new(translate(
        cx,
        if restart {
            "Restart All Services"
        } else {
            "Pause All Services"
        },
    ))
    .handler(move |_, cx| {
        store
            .update(cx, |store, cx| {
                if restart {
                    store.restart_all_language_servers(cx);
                } else {
                    store.stop_all_language_servers(cx);
                }
            })
            .ok();
    })
}

impl LanguageServerHealthStatus {
    fn health(&self) -> Option<ServerHealth> {
        self.health.as_ref().map(|(_, health)| *health)
    }

    fn message(&self) -> Option<SharedString> {
        self.health
            .as_ref()
            .and_then(|(message, _)| message.clone())
    }
}

impl LanguageServerState {
    fn maven_menu(
        &self,
        menu: ContextMenu,
        tree: &Entity<Worktree>,
        available: bool,
        cx: &mut Context<Self>,
    ) -> ContextMenu {
        let id = tree.read(cx).id();
        let Some(store) = self.lsp_store.upgrade() else {
            return menu;
        };
        let builds: Vec<_> = store
            .read(cx)
            .maven_projects(id)
            .map(|(root, status)| {
                let name = if root.is_empty() {
                    tree.read(cx).root_name_str()
                } else {
                    root.as_unix_str()
                };
                (
                    ProjectPath {
                        worktree_id: id,
                        path: root.clone(),
                    },
                    name.to_owned(),
                    status.clone(),
                )
            })
            .collect();
        let several_builds = builds.len() > 1;
        let entries = move |mut menu: ContextMenu, cx: &App| {
            let paused = store.read(cx).java_service_paused();
            for (root, name, status) in &builds {
                let error = match status {
                    MavenSyncStatus::Failed(error) => Some(error.clone()),
                    _ => store.read(cx).maven_model_problem(root),
                };
                let detail = maven_status_label(
                    status,
                    error.is_some(),
                    paused && available,
                    InterfaceLocale::current(cx),
                );
                let label = format!("Maven · {name} · {detail}");
                let can_sync = available && !paused && *status != MavenSyncStatus::Syncing;
                let sync_store = store.downgrade();
                let root = root.clone();
                let sync = move |_: &mut Window, cx: &mut App| {
                    sync_store
                        .update(cx, |store, cx| store.sync_maven_project(root.clone(), cx))
                        .log_err();
                };
                if let Some(error) = error {
                    menu = menu.submenu_with_colored_icon(
                        label,
                        IconName::Warning,
                        Color::Warning,
                        move |menu, _, cx| {
                            menu.label(error.clone())
                                .item(
                                    ContextMenuEntry::new(translate(cx, "Retry Maven Sync"))
                                        .icon(IconName::RotateCw)
                                        .disabled(!can_sync)
                                        .handler(sync.clone()),
                                )
                                .entry(
                                    translate(cx, "Maven Settings…"),
                                    None,
                                    move |window, cx| {
                                        window.dispatch_action(
                                            lineloft_actions::OpenSettingsAt {
                                                path: "project_environment.maven_settings"
                                                    .to_owned(),
                                                target: Some(
                                                    lineloft_actions::OpenSettingsAtTarget::Project {
                                                        worktree_id: id.to_usize(),
                                                    },
                                                ),
                                            }
                                            .boxed_clone(),
                                            cx,
                                        )
                                    },
                                )
                        },
                    );
                } else if can_sync {
                    menu = menu.entry_with_end_slot(
                        label,
                        None,
                        sync.clone(),
                        IconName::RotateCw,
                        translate(cx, "Sync Maven Project").into(),
                        sync,
                    );
                } else {
                    menu = menu.label(label);
                }
            }
            menu
        };
        if several_builds {
            menu.submenu(translate(cx, "Maven Projects…"), move |menu, _, cx| {
                entries(menu, cx)
            })
        } else {
            entries(menu, cx)
        }
    }

    fn fill_menu(&self, mut menu: ContextMenu, cx: &mut Context<Self>) -> ContextMenu {
        if self.show_resources {
            let state = cx.weak_entity();
            return crate::resource_view::resource_summary(
                menu.item(
                    ContextMenuEntry::new(translate(cx, "Back to Smart Mode"))
                        .icon(IconName::ArrowLeft)
                        .rebuild_on_confirm()
                        .handler(move |_, cx| {
                            state
                                .update(cx, |state, _| state.show_resources = false)
                                .log_err();
                        }),
                ),
                self.lsp_store.clone(),
                cx,
            );
        }
        let lsp_logs = cx
            .try_global::<GlobalLogStore>()
            .map(|lsp_logs| lsp_logs.0.clone());
        let Some(lsp_logs) = lsp_logs else {
            return menu;
        };

        let is_restricted = self
            .workspace
            .upgrade()
            .map(|workspace| {
                let worktree_store = workspace.read(cx).project().read(cx).worktree_store();
                TrustedWorktrees::has_restricted_worktrees(&worktree_store, cx)
            })
            .unwrap_or(false);

        if is_restricted {
            menu = menu.custom_entry(
                move |_window, cx| {
                    v_flex()
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    Icon::new(IconName::Warning)
                                        .color(Color::Warning)
                                        .size(IconSize::XSmall),
                                )
                                .child(
                                    Label::new(translate(cx, "Project is in Restricted Mode"))
                                        .size(LabelSize::Small),
                                ),
                        )
                        .child(
                            Label::new(translate(
                                cx,
                                "Language Servers can't run until you trust this project.",
                            ))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .into_any_element()
                },
                move |window, cx| {
                    window.dispatch_action(ToggleWorktreeSecurity.boxed_clone(), cx);
                },
            );
        }

        let fleet = settings::ActiveWorkbenchUi::is_fleet(cx);
        let mut settings_target = None;
        let mut override_root = None;
        if fleet {
            let root_id = self.workspace.upgrade().and_then(|workspace| {
                let project = workspace.read(cx).project().read(cx);
                project
                    .active_entry()
                    .and_then(|id| project.path_for_entry(id, cx))
                    .map(|path| path.worktree_id)
                    .or_else(|| {
                        project
                            .visible_worktrees(cx)
                            .next()
                            .map(|tree| tree.read(cx).id())
                    })
            });
            let settings = ProjectSettings::get(
                root_id.map(|worktree_id| settings::SettingsLocation {
                    worktree_id,
                    path: RelPath::empty(),
                }),
                cx,
            );
            let enabled = settings
                .project_environment
                .smart_mode
                .unwrap_or(settings.global_lsp_settings.auto_start);
            let registered: HashSet<_> = self
                .items
                .iter()
                .filter_map(|item| item.server_info().map(|info| info.name))
                .collect();
            if let Some((project, tree)) = self.workspace.upgrade().and_then(|workspace| {
                let project = workspace.read(cx).project().clone();
                let tree = project.read(cx).worktree_for_id(root_id?, cx)?;
                tree.read(cx)
                    .root_entry()?
                    .is_dir()
                    .then_some((project, tree))
            }) {
                let id = tree.read(cx).id();
                let read_only = project.read(cx).is_read_only(cx);
                let restricted = TrustedWorktrees::try_get_global(cx).is_some_and(|trusted| {
                    trusted
                        .read(cx)
                        .restricted_worktrees(&project.read(cx).worktree_store(), cx)
                        .iter()
                        .any(|(root, _)| *root == id)
                });
                let local_override =
                    cx.global::<SettingsStore>()
                        .local_settings(id)
                        .any(|(path, settings)| {
                            path.is_empty()
                                && settings
                                    .project_environment
                                    .as_ref()
                                    .and_then(|env| env.smart_mode)
                                    .is_some()
                        });
                override_root = (!read_only && local_override).then_some(id);
                menu = menu.toggleable_entry_disabled_when(
                    translate(cx, "Smart Mode for This Project"),
                    enabled,
                    read_only || restricted && !enabled,
                    IconPosition::End,
                    None,
                    move |window, cx| {
                        window.dispatch_action(
                            lineloft_actions::SetProjectSmartMode {
                                worktree_id: id.to_usize(),
                                enabled: Some(!enabled),
                            }
                            .boxed_clone(),
                            cx,
                        )
                    },
                );
                menu = self.maven_menu(menu, &tree, enabled && !restricted, cx);
            } else {
                menu = menu.header(translate(cx, "Smart Mode"));
            }
            // Binary downloads and failures may arrive before a server has an ID.
            let mut pending: Vec<_> = self
                .language_servers
                .binary_statuses
                .iter()
                .filter(|(name, status)| {
                    !registered.contains(*name)
                        && !matches!(
                            status.status,
                            BinaryStatus::None | BinaryStatus::Stopped | BinaryStatus::Stopping
                        )
                })
                .collect();
            pending.sort_by(|a, b| a.0.0.cmp(&b.0.0));
            let detected = root_id
                .and_then(|id| {
                    self.lsp_store
                        .read_with(cx, |store, _| store.project_service_statuses(id))
                        .ok()
                })
                .unwrap_or_default();
            if registered.is_empty() && pending.is_empty() && detected.is_empty() {
                let discovering = root_id.is_some_and(|id| {
                    self.lsp_store
                        .read_with(cx, |store, _| store.is_discovering_project_services(id))
                        .unwrap_or(false)
                });
                menu = menu.label(translate(
                    cx,
                    if is_restricted {
                        "Waiting for project trust"
                    } else if enabled && discovering {
                        "Identifying projects…"
                    } else if enabled {
                        "No project detected. Open a supported file to start its language service."
                    } else {
                        "Smart Mode is off for this project"
                    },
                ));
            }
            if !detected.is_empty() && (!enabled || is_restricted) {
                menu = menu.label(translate(
                    cx,
                    if is_restricted {
                        "Projects detected. Waiting for project trust"
                    } else {
                        "Smart Mode is off for this project"
                    },
                ));
            }
            if enabled && !is_restricted {
                let mut heading = false;
                for (target, status) in detected {
                    if self
                        .lsp_store
                        .read_with(cx, |store, _| store.gradle_import_disabled(&target))
                        .unwrap_or(false)
                    {
                        menu = menu.label(translate(cx, "Gradle project import is disabled"));
                    }
                    if registered
                        .iter()
                        .any(|name| target.kind.matches_server(name))
                        || pending
                            .iter()
                            .any(|(name, _)| target.kind.matches_server(name))
                    {
                        continue;
                    }
                    if !heading {
                        menu = menu.header(translate(cx, "Detected Language Services"));
                        heading = true;
                    }
                    let phase = match &status {
                        ProjectServiceStatus::Detected => "Queued",
                        ProjectServiceStatus::Preparing => "Preparing…",
                        ProjectServiceStatus::Sleeping => "Sleeping",
                        ProjectServiceStatus::Disabled => "Disabled",
                        ProjectServiceStatus::MissingSupport => "Language support unavailable",
                        ProjectServiceStatus::Failed(_) => "Setup failed",
                        ProjectServiceStatus::Available => "Language service available",
                    };
                    let name = target.kind.label();
                    let detail = translate(cx, phase);
                    let label = if target.root.path.is_empty() {
                        format!("{name} · {detail}")
                    } else {
                        format!("{name} · {} · {detail}", target.root.path.as_unix_str())
                    };
                    let store = self.lsp_store.clone();
                    match status {
                        ProjectServiceStatus::Failed(error) => {
                            menu = menu.submenu_with_colored_icon(
                                label,
                                IconName::Warning,
                                Color::Warning,
                                move |menu, _, cx| {
                                    let store = store.clone();
                                    let target = target.clone();
                                    menu.label(status_summary(&error)).entry(
                                        translate(cx, "Retry Service Setup"),
                                        None,
                                        move |_, cx| {
                                            store
                                                .update(cx, |store, cx| {
                                                    store.retry_project_service(target.clone(), cx)
                                                })
                                                .log_err();
                                        },
                                    )
                                },
                            );
                        }
                        ProjectServiceStatus::Sleeping => {
                            menu = menu.entry(label, None, move |_, cx| {
                                store
                                    .update(cx, |store, cx| {
                                        store.retry_project_service(target.clone(), cx)
                                    })
                                    .log_err();
                            });
                        }
                        ProjectServiceStatus::MissingSupport
                            if target.kind.extension_id().is_some() =>
                        {
                            menu = menu.entry(label, None, move |window, cx| {
                                window.dispatch_action(
                                    lineloft_actions::Extensions {
                                        id: target.kind.extension_id().map(str::to_owned),
                                        ..Default::default()
                                    }
                                    .boxed_clone(),
                                    cx,
                                );
                            });
                        }
                        _ => menu = menu.label(label),
                    }
                }
            }
            for (name, binary) in pending {
                let detail = match &binary.status {
                    BinaryStatus::CheckingForUpdate => "Checking for Update…",
                    BinaryStatus::Downloading => "Downloading…",
                    BinaryStatus::Starting => "Starting…",
                    BinaryStatus::Failed { error } => {
                        let server = name.clone();
                        let failure = status_summary(error);
                        let workspace = self.workspace.clone();
                        menu = menu.submenu_with_colored_icon(
                            format!("{} · {}", service_name(name), translate(cx, "Setup failed")),
                            IconName::Circle,
                            Color::Error,
                            move |menu, _, cx| {
                                let menu = menu.label(failure.clone());
                                let Some(workspace) = workspace.upgrade() else {
                                    return menu;
                                };
                                let project = workspace.read(cx).project().read(cx);
                                let buffers: Vec<_> = project
                                    .buffer_store()
                                    .read(cx)
                                    .buffers()
                                    .filter(|buffer| {
                                        let buffer = buffer.read(cx);
                                        root_id.is_none_or(|id| {
                                            buffer
                                                .file()
                                                .is_some_and(|file| file.worktree_id(cx) == id)
                                        }) && buffer.language().is_some_and(|lang| {
                                            project
                                                .languages()
                                                .lsp_adapters(&lang.name())
                                                .iter()
                                                .any(|adapter| adapter.name == server)
                                        })
                                    })
                                    .collect();
                                if buffers.is_empty() {
                                    let store = project.lsp_store();
                                    if let Some(id) = root_id
                                        && store.read(cx).project_service_statuses(id).iter().any(
                                            |(target, status)| {
                                                target.kind.matches_server(&server)
                                                    && matches!(
                                                        status,
                                                        ProjectServiceStatus::Failed(_)
                                                            | ProjectServiceStatus::Sleeping
                                                    )
                                            },
                                        )
                                    {
                                        let server = server.clone();
                                        return menu.when(!is_restricted && enabled, |menu| {
                                            menu.entry(
                                                translate(cx, "Retry Service Setup"),
                                                None,
                                                move |_, cx| {
                                                    store.update(cx, |store, cx| {
                                                        store.retry_project_services_for_server(
                                                            id, &server, cx,
                                                        );
                                                    });
                                                },
                                            )
                                        });
                                    }
                                    if server.0.as_ref() == "jdtls"
                                        && root_id.is_some_and(|id| {
                                            project
                                                .lsp_store()
                                                .read(cx)
                                                .maven_projects(id)
                                                .next()
                                                .is_some()
                                        })
                                    {
                                        return menu.label(translate(
                                            cx,
                                            "Use the Maven project’s sync button to retry",
                                        ));
                                    }
                                    return menu
                                        .label(translate(cx, "Open a supported file to retry"));
                                }
                                let store = project.lsp_store();
                                let server = server.clone();
                                menu.when(!is_restricted && enabled, |menu| {
                                    menu.entry(
                                        translate(cx, "Retry Service Setup"),
                                        None,
                                        move |_, cx| {
                                            store.update(cx, |store, cx| {
                                                store.restart_language_servers_for_buffers(
                                                    buffers.clone(),
                                                    HashSet::from_iter([
                                                        LanguageServerSelector::Name(
                                                            server.clone(),
                                                        ),
                                                    ]),
                                                    cx,
                                                )
                                            });
                                        },
                                    )
                                })
                            },
                        );
                        continue;
                    }
                    _ => continue,
                };
                menu = menu.label(format!(
                    "{} · {}",
                    service_name(name),
                    translate(cx, detail)
                ));
            }
            settings_target =
                root_id.map(
                    |worktree_id| lineloft_actions::OpenSettingsAtTarget::Project {
                        worktree_id: worktree_id.to_usize(),
                    },
                );
        } else {
            menu = menu.entry(translate(cx, "Service Resources…"), None, |window, cx| {
                window
                    .dispatch_action(crate::resource_view::ShowServiceResources.boxed_clone(), cx);
            });
        }

        let path_style = self
            .workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).path_style(cx))
            .unwrap_or(PathStyle::local());

        let server_metadata = self
            .lsp_store
            .update(cx, |lsp_store, cx| {
                lsp_store
                    .language_server_statuses()
                    .map(|(server_id, status)| {
                        (
                            server_id,
                            ServerMetadata {
                                supports_definition: fleet
                                    && lsp_store.language_server_for_id(server_id).is_some_and(
                                        |server| {
                                            matches!(
                                                server.capabilities().definition_provider,
                                                Some(lsp::OneOf::Left(true) | lsp::OneOf::Right(_))
                                            )
                                        },
                                    ),
                                server_version: status.server_readable_version.clone(),
                                binary_display_path: status
                                    .binary
                                    .as_ref()
                                    .map(|binary| tooltip_for_server_binary(binary, path_style)),
                                process_id: status.process_id,
                                progress: status
                                    .pending_work
                                    .values()
                                    .max_by_key(|work| work.last_update_at)
                                    .map(|work| {
                                        let mut description = work
                                            .title
                                            .clone()
                                            .unwrap_or_else(|| translate(cx, "Working").into());
                                        if let Some(message) = &work.message {
                                            description.push_str(&format!(" · {message}"));
                                        }
                                        if let Some(percentage) = work.percentage {
                                            description.push_str(&format!(" · {percentage}%"));
                                        }
                                        description.into()
                                    }),
                            },
                        )
                    })
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();

        let mut first_button_encountered = false;
        let mut bulk_actions = Vec::new();
        for item in &self.items {
            if let LspMenuItem::ToggleServersButton { restart } = item {
                if fleet {
                    bulk_actions.push(*restart);
                    continue;
                }

                if !first_button_encountered {
                    menu = menu.separator();
                    first_button_encountered = true;
                }

                menu = menu.item(bulk_service_action(*restart, self.lsp_store.clone(), cx));
                continue;
            } else if let LspMenuItem::Header { header, separator } = item {
                menu = menu
                    .when(*separator, |menu| menu.separator())
                    .when_some(header.as_ref(), |menu, header| menu.header(header));
                continue;
            }

            let Some(server_info) = item.server_info() else {
                continue;
            };
            let server_selector = server_info.server_selector();
            let is_remote = self
                .lsp_store
                .update(cx, |lsp_store, _| lsp_store.as_remote().is_some())
                .unwrap_or(false);
            let has_logs = is_remote
                || self.workspace.upgrade().is_some_and(|workspace| {
                    let project = workspace.read(cx).project();
                    lsp_logs.read(cx).has_server_logs(
                        &server_selector,
                        &project.downgrade(),
                        &self.lsp_store,
                    )
                });

            let (status_color, status) = server_info
                .binary_status
                .as_ref()
                .and_then(|binary_status| match binary_status.status {
                    BinaryStatus::None => None,
                    BinaryStatus::CheckingForUpdate => {
                        Some((Color::Modified, ServiceStatus::Checking))
                    }
                    BinaryStatus::Downloading => {
                        Some((Color::Modified, ServiceStatus::Downloading))
                    }
                    BinaryStatus::Starting => Some((Color::Modified, ServiceStatus::Starting)),
                    BinaryStatus::Stopping => Some((Color::Disabled, ServiceStatus::Stopping)),
                    BinaryStatus::Stopped => Some((Color::Disabled, ServiceStatus::Stopped)),
                    BinaryStatus::Failed { .. } => Some((Color::Error, ServiceStatus::Error)),
                })
                .or_else(|| match server_info.health {
                    Some(ServerHealth::Warning) => Some((Color::Warning, ServiceStatus::Warning)),
                    Some(ServerHealth::Error) => Some((Color::Error, ServiceStatus::Error)),
                    _ => None,
                })
                .or_else(|| {
                    server_metadata
                        .get(&server_info.id)?
                        .progress
                        .as_ref()
                        .map(|_| (Color::Modified, ServiceStatus::Working))
                })
                .or_else(|| {
                    Some(match server_info.health? {
                        ServerHealth::Ok => (Color::Success, ServiceStatus::Running),
                        ServerHealth::Warning => (Color::Warning, ServiceStatus::Warning),
                        ServerHealth::Error => (Color::Error, ServiceStatus::Error),
                    })
                })
                .unwrap_or((Color::Success, ServiceStatus::Running));
            let status_label = status.label();

            let message = server_info
                .message
                .as_ref()
                .or_else(|| server_info.binary_status.as_ref()?.message.as_ref())
                .or_else(|| server_metadata.get(&server_info.id)?.progress.as_ref())
                .cloned();

            let ServerMetadata {
                supports_definition,
                server_version,
                binary_display_path,
                process_id,
                progress,
            } = server_metadata
                .get(&server_info.id)
                .cloned()
                .unwrap_or_default();

            let server_message = message.clone();

            let submenu_server_name = server_info.name.clone();
            let submenu_server_info = server_info.clone();

            menu = menu.submenu_with_colored_icon(
                if fleet {
                    let name = service_name(&server_info.name);
                    let detail = status.detail(
                        InterfaceLocale::current(cx),
                        supports_definition,
                        progress.as_deref(),
                        message.as_deref(),
                    );
                    let detail = status_summary(detail);
                    format!("{name} · {detail}").into()
                } else {
                    server_info.name.0.clone()
                },
                IconName::Circle,
                status_color,
                {
                    let lsp_logs = lsp_logs.clone();
                    let message = message.clone();
                    let server_selector = server_selector.clone();
                    let workspace = self.workspace.clone();
                    let lsp_store = self.lsp_store.clone();
                    let state = cx.entity().downgrade();
                    let can_stop = submenu_server_info.can_stop();

                    move |menu, _window, cx| {
                        let mut submenu =
                            menu.when(fleet, |menu| menu.header(submenu_server_name.0.clone()));

                        if !is_remote {
                            let name = submenu_server_name.clone();
                            let pinned = lsp_store
                                .read_with(cx, |store, _| store.language_service_is_pinned(&name))
                                .unwrap_or(false);
                            let store = lsp_store.clone();
                            submenu = submenu.entry(
                                if pinned {
                                    translate(cx, "Allow Idle Sleep")
                                } else {
                                    translate(cx, "Keep Service Running")
                                },
                                None,
                                move |_, cx| {
                                    store
                                        .update(cx, |store, cx| {
                                            store.pin_language_service(name.clone(), !pinned, cx)
                                        })
                                        .log_err();
                                },
                            );
                            let count = lsp_store
                                .read_with(cx, |store, _| {
                                    store.language_service_document_count(submenu_server_info.id)
                                })
                                .unwrap_or(0);
                            submenu = submenu.label(format!(
                                "{count} {} · {}",
                                translate(cx, "open documents"),
                                if pinned {
                                    translate(cx, "kept running")
                                } else {
                                    translate(cx, "automatic idle sleep")
                                }
                            ));
                            if let Some(process_id) = process_id {
                                submenu = submenu
                                    .label(format!("{} {process_id}", translate(cx, "Process")));
                            }
                            if lsp_store
                                .read_with(cx, |store, _| store.language_service_activity_count())
                                .unwrap_or(0)
                                > 0
                            {
                                submenu = submenu
                                    .label(translate(cx, "Idle sleep paused by active debugging"));
                            }
                        }

                        if let Some(ref message) = message {
                            let workspace_for_message = workspace.clone();
                            let message_for_handler = message.clone();
                            let server_name_for_message = submenu_server_name.clone();
                            submenu = submenu.entry(
                                translate(cx, "View Message"),
                                None,
                                move |window, cx| {
                                    let Some(create_buffer) = workspace_for_message
                                        .update(cx, |workspace, cx| {
                                            workspace.project().update(cx, |project, cx| {
                                                project.create_buffer(None, false, cx)
                                            })
                                        })
                                        .ok()
                                    else {
                                        return;
                                    };

                                    let window_handle = window.window_handle();
                                    let workspace = workspace_for_message.clone();
                                    let message = message_for_handler.clone();
                                    let server_name = server_name_for_message.clone();
                                    cx.spawn(async move |cx| {
                                        let buffer = create_buffer.await?;
                                        buffer.update(cx, |buffer, cx| {
                                            buffer.edit(
                                                [(
                                                    0..0,
                                                    format!(
                                                        "{} {server_name}:\n\n{message}",
                                                        translate(cx, "Language server")
                                                    ),
                                                )],
                                                None,
                                                cx,
                                            );
                                            buffer
                                                .set_capability(language::Capability::ReadOnly, cx);
                                        });

                                        workspace.update(cx, |workspace, cx| {
                                            window_handle.update(cx, |_, window, cx| {
                                                workspace.add_item_to_active_pane(
                                                    Box::new(cx.new(|cx| {
                                                        let mut editor = Editor::for_buffer(
                                                            buffer, None, window, cx,
                                                        );
                                                        editor.set_read_only(true);
                                                        editor
                                                    })),
                                                    None,
                                                    true,
                                                    window,
                                                    cx,
                                                );
                                            })
                                        })??;

                                        anyhow::Ok(())
                                    })
                                    .detach();
                                },
                            );
                        }

                        if has_logs {
                            let lsp_logs_for_debug = lsp_logs.clone();
                            let workspace_for_debug = workspace.clone();
                            let server_selector_for_debug = server_selector.clone();
                            submenu = submenu.entry(
                                translate(cx, "View Logs"),
                                None,
                                move |window, cx| {
                                    lsp_log_view::open(
                                        &lsp_logs_for_debug,
                                        workspace_for_debug.clone(),
                                        server_selector_for_debug.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            );
                        }

                        let state_for_restart = state.clone();
                        let workspace_for_restart = workspace.clone();
                        let lsp_store_for_restart = lsp_store.clone();
                        let server_name_for_restart = submenu_server_name.clone();
                        submenu = submenu.entry(
                            translate(cx, "Restart Server"),
                            None,
                            move |_window, cx| {
                                let Some(workspace) = workspace_for_restart.upgrade() else {
                                    return;
                                };

                                let project = workspace.read(cx).project().clone();
                                let path_style = project.read(cx).path_style(cx);
                                let buffer_store = project.read(cx).buffer_store().clone();

                                let buffers = state_for_restart
                                    .update(cx, |state, cx| {
                                        let server_buffers = state
                                            .language_servers
                                            .servers_per_buffer_abs_path
                                            .iter()
                                            .filter_map(|(abs_path, servers)| {
                                                // Check if this server is associated with this path
                                                let has_server =
                                                    servers.servers.values().any(|name| {
                                                        name.as_ref()
                                                            == Some(&server_name_for_restart)
                                                    });

                                                if !has_server {
                                                    return None;
                                                }

                                                let worktree =
                                                    servers.worktree.as_ref()?.upgrade()?;
                                                let worktree_ref = worktree.read(cx);
                                                let relative_path = abs_path
                                                    .strip_prefix(&worktree_ref.abs_path())
                                                    .ok()?;
                                                let relative_path =
                                                    RelPath::new(relative_path, path_style)
                                                        .log_err()?;
                                                let entry =
                                                    worktree_ref.entry_for_path(&relative_path)?;
                                                let project_path = project
                                                    .read(cx)
                                                    .path_for_entry(entry.id, cx)?;

                                                buffer_store.read(cx).get_by_path(&project_path)
                                            })
                                            .collect::<Vec<_>>();

                                        if server_buffers.is_empty() {
                                            state
                                                .language_servers
                                                .servers_per_buffer_abs_path
                                                .iter()
                                                .filter_map(|(abs_path, servers)| {
                                                    let worktree = servers
                                                        .worktree
                                                        .as_ref()?
                                                        .upgrade()?
                                                        .read(cx);
                                                    let relative_path = abs_path
                                                        .strip_prefix(&worktree.abs_path())
                                                        .ok()?;
                                                    let relative_path =
                                                        RelPath::new(relative_path, path_style)
                                                            .log_err()?;
                                                    let entry =
                                                        worktree.entry_for_path(&relative_path)?;
                                                    let project_path = project
                                                        .read(cx)
                                                        .path_for_entry(entry.id, cx)?;
                                                    buffer_store.read(cx).get_by_path(&project_path)
                                                })
                                                .collect()
                                        } else {
                                            server_buffers
                                        }
                                    })
                                    .unwrap_or_default();

                                if !buffers.is_empty() {
                                    lsp_store_for_restart
                                        .update(cx, |lsp_store, cx| {
                                            lsp_store.restart_language_servers_for_buffers(
                                                buffers,
                                                HashSet::from_iter([LanguageServerSelector::Name(
                                                    server_name_for_restart.clone(),
                                                )]),
                                                cx,
                                            );
                                        })
                                        .ok();
                                }
                            },
                        );

                        if can_stop {
                            let lsp_store_for_stop = lsp_store.clone();
                            let server_selector_for_stop = server_selector.clone();

                            submenu = submenu.entry(
                                translate(cx, "Stop Server"),
                                None,
                                move |_window, cx| {
                                    lsp_store_for_stop
                                        .update(cx, |lsp_store, cx| {
                                            lsp_store
                                                .stop_language_servers_for_buffers(
                                                    Vec::new(),
                                                    HashSet::from_iter([
                                                        server_selector_for_stop.clone()
                                                    ]),
                                                    cx,
                                                )
                                                .detach_and_log_err(cx);
                                        })
                                        .ok();
                                },
                            );
                        }

                        submenu = submenu.separator().custom_row({
                            let binary_display_path = binary_display_path.clone();
                            let server_version = server_version.clone();
                            let server_message = server_message.clone();
                            let lsp_store_for_memory = lsp_store.clone();
                            let server_id = submenu_server_info.id;
                            move |_, cx| {
                                let memory_usage = lsp_store_for_memory
                                    .read_with(cx, |store, _| {
                                        store
                                            .language_service_resources(server_id)
                                            .map(|sample| sample.resident_bytes)
                                    })
                                    .ok()
                                    .flatten();

                                let memory_label = memory_usage
                                    .map(|bytes| {
                                        if bytes >= 1024 * 1024 * 1024 {
                                            format!(
                                                "{:.1} GiB",
                                                bytes as f64 / (1024.0 * 1024.0 * 1024.0)
                                            )
                                        } else {
                                            format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
                                        }
                                    })
                                    .or_else(|| {
                                        Some(translate(cx, "Memory unavailable").to_owned())
                                    });

                                let version_label =
                                    server_version.as_ref().map(|v| format!("v{}", v.as_ref()));

                                let separator_color =
                                    cx.theme().colors().icon_disabled.opacity(0.8);

                                v_flex()
                                    .id("metadata-container")
                                    .gap_1()
                                    .when_some(server_message.as_ref(), |this, _| {
                                        this.w(rems_from_px(240_f32))
                                    })
                                    .child(
                                        h_flex()
                                            .ml_neg_1()
                                            .gap_1()
                                            .child(
                                                Icon::new(IconName::Circle)
                                                    .color(status_color)
                                                    .size(IconSize::Small),
                                            )
                                            .child(
                                                Label::new(translate(cx, status_label))
                                                    .size(LabelSize::Small)
                                                    .color(Color::Muted),
                                            )
                                            .when_some(version_label.as_ref(), |row, version| {
                                                row.child(
                                                    Icon::new(IconName::Dash)
                                                        .color(Color::Custom(separator_color))
                                                        .size(IconSize::XSmall),
                                                )
                                                .child(
                                                    Label::new(version)
                                                        .size(LabelSize::Small)
                                                        .color(Color::Muted),
                                                )
                                            })
                                            .when_some(memory_label.as_ref(), |row, memory| {
                                                row.child(
                                                    Icon::new(IconName::Dash)
                                                        .color(Color::Custom(separator_color))
                                                        .size(IconSize::XSmall),
                                                )
                                                .child(
                                                    Label::new(memory)
                                                        .size(LabelSize::Small)
                                                        .color(Color::Muted),
                                                )
                                            }),
                                    )
                                    .when_some(server_message.clone(), |container, message| {
                                        container.child(
                                            Label::new(message)
                                                .color(Color::Muted)
                                                .size(LabelSize::Small),
                                        )
                                    })
                                    .when_some(binary_display_path.clone(), |el, path| {
                                        el.tooltip(Tooltip::text(path))
                                    })
                                    .into_any_element()
                            }
                        });

                        submenu
                    }
                },
            );
        }
        if fleet {
            let resources_state = cx.weak_entity();
            menu = menu
                .separator()
                .entry(
                    translate(cx, "Project Toolchains & Smart Mode…"),
                    None,
                    move |window, cx| {
                        window.dispatch_action(
                            lineloft_actions::OpenSettingsPage {
                                page: "Toolchains".into(),
                                target: settings_target.clone(),
                            }
                            .boxed_clone(),
                            cx,
                        );
                    },
                )
                .item(
                    ContextMenuEntry::new(translate(cx, "Service Resources"))
                        .icon(IconName::ChevronRight)
                        .icon_position(IconPosition::End)
                        .rebuild_on_confirm()
                        .handler(move |_, cx| {
                            resources_state
                                .update(cx, |state, _| state.show_resources = true)
                                .log_err();
                        }),
                );
            let store = self.lsp_store.clone();
            if override_root.is_some() || !bulk_actions.is_empty() {
                menu = menu.submenu(translate(cx, "Manage Services…"), move |menu, _, cx| {
                    let mut menu = menu;
                    if let Some(id) = override_root {
                        menu = menu.entry(
                            translate(cx, "Use Global Smart Mode Default"),
                            None,
                            move |window, cx| {
                                window.dispatch_action(
                                    lineloft_actions::SetProjectSmartMode {
                                        worktree_id: id.to_usize(),
                                        enabled: None,
                                    }
                                    .boxed_clone(),
                                    cx,
                                );
                            },
                        );
                    }
                    if !bulk_actions.is_empty() {
                        menu = menu.separator();
                    }
                    for &restart in &bulk_actions {
                        menu = menu.item(bulk_service_action(restart, store.clone(), cx));
                    }
                    menu
                });
            }
        }
        menu
    }
}

fn tooltip_for_server_binary(
    server_binary: &lsp::LanguageServerBinary,
    path_style: PathStyle,
) -> SharedString {
    let runtime = path_style.file_name(&server_binary.path).and_then(|name| {
        ["node", "python"]
            .into_iter()
            .find(|runtime| name.to_string_lossy().starts_with(runtime))
    });

    let target_path = runtime
        .and_then(|_runtime| {
            server_binary
                .arguments
                .iter()
                .find(|arg| !arg.to_string_lossy().starts_with('-'))
        })
        .map(Path::new)
        .unwrap_or(&server_binary.path);

    let display_path = path_style
        .normalize_lexically(&target_path.compact())
        .to_string_lossy()
        .into_owned();

    match runtime {
        Some(runtime) => format!("{display_path} ({runtime})").into(),
        None => display_path.into(),
    }
}

impl LanguageServers {
    fn update_binary_status(
        &mut self,
        binary_status: BinaryStatus,
        message: Option<&str>,
        name: LanguageServerName,
    ) {
        let binary_status_message = message.map(SharedString::new);
        if matches!(
            binary_status,
            BinaryStatus::Stopped | BinaryStatus::Failed { .. }
        ) {
            self.health_statuses.retain(|_, server| server.name != name);
        }
        self.binary_statuses.insert(
            name,
            LanguageServerBinaryStatus {
                status: binary_status,
                message: binary_status_message,
            },
        );
    }

    fn update_server_health(
        &mut self,
        id: LanguageServerId,
        health: ServerHealth,
        message: Option<&str>,
        name: Option<LanguageServerName>,
    ) {
        if let Some(state) = self.health_statuses.get_mut(&id) {
            state.health = Some((message.map(SharedString::new), health));
            if let Some(name) = name {
                state.name = name;
            }
        } else if let Some(name) = name {
            self.health_statuses.insert(
                id,
                LanguageServerHealthStatus {
                    health: Some((message.map(SharedString::new), health)),
                    name,
                },
            );
        }
    }

    fn is_empty(&self) -> bool {
        self.binary_statuses.is_empty() && self.health_statuses.is_empty()
    }

    /// Drop all id-keyed state for a server that has been removed (stopped or
    /// reaching end-of-life via restart). `binary_statuses` is intentionally
    /// preserved — it is keyed by name and shared across restart cycles to
    /// drive the "Downloading… → Starting…" status UX.
    fn remove_server(&mut self, server_id: LanguageServerId) {
        self.health_statuses.remove(&server_id);
        self.servers_per_buffer_abs_path
            .retain(|_, servers_for_path| {
                servers_for_path.servers.remove(&server_id);
                !servers_for_path.servers.is_empty()
            });
    }
}

#[derive(Debug)]
enum ServerData<'a> {
    WithHealthCheck {
        server_id: LanguageServerId,
        health: &'a LanguageServerHealthStatus,
        binary_status: Option<&'a LanguageServerBinaryStatus>,
    },
    WithBinaryStatus {
        server_id: LanguageServerId,
        server_name: &'a LanguageServerName,
        binary_status: &'a LanguageServerBinaryStatus,
    },
}

#[derive(Debug)]
enum LspMenuItem {
    WithHealthCheck {
        server_id: LanguageServerId,
        health: LanguageServerHealthStatus,
        binary_status: Option<LanguageServerBinaryStatus>,
    },
    WithBinaryStatus {
        server_id: LanguageServerId,
        server_name: LanguageServerName,
        binary_status: LanguageServerBinaryStatus,
    },
    ToggleServersButton {
        restart: bool,
    },
    Header {
        header: Option<SharedString>,
        separator: bool,
    },
}

impl LspMenuItem {
    fn server_info(&self) -> Option<ServerInfo> {
        match self {
            Self::Header { .. } => None,
            Self::ToggleServersButton { .. } => None,
            Self::WithHealthCheck {
                server_id,
                health,
                binary_status,
                ..
            } => Some(ServerInfo {
                name: health.name.clone(),
                id: *server_id,
                health: health.health(),
                binary_status: binary_status.clone(),
                message: health.message(),
            }),
            Self::WithBinaryStatus {
                server_id,
                server_name,
                binary_status,
                ..
            } => Some(ServerInfo {
                name: server_name.clone(),
                id: *server_id,
                health: None,
                binary_status: Some(binary_status.clone()),
                message: binary_status.message.clone(),
            }),
        }
    }
}

impl ServerData<'_> {
    fn into_lsp_item(self) -> LspMenuItem {
        match self {
            Self::WithHealthCheck {
                server_id,
                health,
                binary_status,
                ..
            } => LspMenuItem::WithHealthCheck {
                server_id,
                health: health.clone(),
                binary_status: binary_status.cloned(),
            },
            Self::WithBinaryStatus {
                server_id,
                server_name,
                binary_status,
                ..
            } => LspMenuItem::WithBinaryStatus {
                server_id,
                server_name: server_name.clone(),
                binary_status: binary_status.clone(),
            },
        }
    }
}

impl LspButton {
    pub fn new(
        workspace: &Workspace,
        popover_menu_handle: PopoverMenuHandle<ContextMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings_subscription =
            cx.observe_global_in::<SettingsStore>(window, move |lsp_button, window, cx| {
                if settings::ActiveWorkbenchUi::is_fleet(cx)
                    || ProjectSettings::get_global(cx).global_lsp_settings.button
                {
                    lsp_button.refresh_lsp_menu(true, window, cx);
                } else if lsp_button.lsp_menu.take().is_some() {
                    cx.notify();
                }
            });

        let locale_subscription =
            cx.observe_global_in::<InterfaceLocale>(window, |button: &mut Self, window, cx| {
                button.refresh_lsp_menu(false, window, cx);
            });
        let lsp_store = workspace.project().read(cx).lsp_store();
        let mut language_servers = LanguageServers::default();
        for (_, status) in lsp_store.read(cx).language_server_statuses() {
            language_servers.binary_statuses.insert(
                status.name.clone(),
                LanguageServerBinaryStatus {
                    status: BinaryStatus::None,
                    message: None,
                },
            );
        }

        let lsp_store_subscription =
            cx.subscribe_in(&lsp_store, window, |lsp_button, _, e, window, cx| {
                lsp_button.on_lsp_store_event(e, window, cx)
            });

        let maven_subscription = cx.subscribe_in(
            &lsp_store,
            window,
            |button, _, _: &MavenProjectsChanged, window, cx| {
                if settings::ActiveWorkbenchUi::is_fleet(cx) {
                    button.refresh_lsp_menu(true, window, cx);
                }
            },
        );
        let project_services_subscription = cx.subscribe_in(
            &lsp_store,
            window,
            |button, _, _: &ProjectServicesChanged, window, cx| {
                if settings::ActiveWorkbenchUi::is_fleet(cx) {
                    button.refresh_lsp_menu(true, window, cx);
                }
            },
        );
        let resource_subscription = cx.observe_in(&lsp_store, window, |button, _, window, cx| {
            if button.popover_menu_handle.is_deployed()
                && button.server_state.read(cx).show_resources
                && let Some(menu) = &button.lsp_menu
            {
                menu.update(cx, |menu, cx| menu.rebuild(window, cx));
            }
        });

        let server_state = cx.new(|_| LanguageServerState {
            workspace: workspace.weak_handle(),
            items: Vec::new(),
            lsp_store: lsp_store.downgrade(),
            active_editor: None,
            language_servers,
            show_resources: false,
        });

        let mut lsp_button = Self {
            server_state,
            popover_menu_handle,
            lsp_menu: None,
            lsp_menu_refresh: Task::ready(()),
            _subscriptions: vec![
                settings_subscription,
                locale_subscription,
                lsp_store_subscription,
                maven_subscription,
                project_services_subscription,
                resource_subscription,
            ],
        };
        let is_restricted = TrustedWorktrees::has_restricted_worktrees(
            &workspace.project().read(cx).worktree_store(),
            cx,
        );

        if settings::ActiveWorkbenchUi::is_fleet(cx)
            || is_restricted
            || !lsp_button
                .server_state
                .read(cx)
                .language_servers
                .binary_statuses
                .is_empty()
        {
            lsp_button.refresh_lsp_menu(true, window, cx);
        }

        lsp_button
    }

    fn on_lsp_store_event(
        &mut self,
        e: &LspStoreEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.lsp_menu.is_none() {
            return;
        };
        let mut updated = false;

        // TODO `LspStore` is global and reports status from all language servers, even from the other windows.
        match e {
            LspStoreEvent::LanguageServerUpdate {
                language_server_id,
                name,
                message: proto::update_language_server::Variant::StatusUpdate(status_update),
            } => match &status_update.status {
                Some(proto::status_update::Status::Binary(binary_status)) => {
                    let Some(name) = name.as_ref() else {
                        return;
                    };
                    if let Some(binary_status) =
                        proto::ServerBinaryStatus::try_from(*binary_status).ok()
                    {
                        let binary_status = match binary_status {
                            proto::ServerBinaryStatus::None => BinaryStatus::None,
                            proto::ServerBinaryStatus::CheckingForUpdate => {
                                BinaryStatus::CheckingForUpdate
                            }
                            proto::ServerBinaryStatus::Downloading => BinaryStatus::Downloading,
                            proto::ServerBinaryStatus::Starting => BinaryStatus::Starting,
                            proto::ServerBinaryStatus::Stopping => BinaryStatus::Stopping,
                            proto::ServerBinaryStatus::Stopped => BinaryStatus::Stopped,
                            proto::ServerBinaryStatus::Failed => {
                                let Some(error) = status_update.message.clone() else {
                                    return;
                                };
                                BinaryStatus::Failed { error }
                            }
                        };
                        self.server_state.update(cx, |state, _| {
                            state.language_servers.update_binary_status(
                                binary_status,
                                status_update.message.as_deref(),
                                name.clone(),
                            );
                        });
                        updated = true;
                    };
                }
                Some(proto::status_update::Status::Health(health_status)) => {
                    if let Some(health) = proto::ServerHealth::try_from(*health_status).ok() {
                        let health = match health {
                            proto::ServerHealth::Ok => ServerHealth::Ok,
                            proto::ServerHealth::Warning => ServerHealth::Warning,
                            proto::ServerHealth::Error => ServerHealth::Error,
                        };
                        self.server_state.update(cx, |state, _| {
                            state.language_servers.update_server_health(
                                *language_server_id,
                                health,
                                status_update.message.as_deref(),
                                name.clone(),
                            );
                        });
                        updated = true;
                    }
                }
                None => {}
            },
            LspStoreEvent::LanguageServerUpdate {
                language_server_id,
                name,
                message: proto::update_language_server::Variant::RegisteredForBuffer(update),
                ..
            } => {
                self.server_state.update(cx, |state, cx| {
                    let Ok(worktree) = state.workspace.update(cx, |workspace, cx| {
                        workspace
                            .project()
                            .read(cx)
                            .find_worktree(Path::new(&update.buffer_abs_path), cx)
                            .map(|(worktree, _)| worktree.downgrade())
                    }) else {
                        return;
                    };
                    let entry = state
                        .language_servers
                        .servers_per_buffer_abs_path
                        .entry(PathBuf::from(&update.buffer_abs_path))
                        .or_insert_with(|| ServersForPath {
                            servers: HashMap::default(),
                            worktree: worktree.clone(),
                        });
                    entry.servers.insert(*language_server_id, name.clone());
                    if worktree.is_some() {
                        entry.worktree = worktree;
                    }
                });
                updated = true;
            }
            LspStoreEvent::LanguageServerUpdate { message, .. }
                if settings::ActiveWorkbenchUi::is_fleet(cx) =>
            {
                use proto::update_language_server::Variant;
                let progress_changed =
                    matches!(message, Variant::WorkStart(_) | Variant::WorkEnd(_))
                        || (matches!(message, Variant::WorkProgress(_))
                            && self.popover_menu_handle.is_deployed());
                if progress_changed && let Some(menu) = &self.lsp_menu {
                    // Keep the keyboard selection and any open submenu while a server reports work.
                    menu.update(cx, |menu, cx| menu.rebuild(window, cx));
                }
            }
            LspStoreEvent::LanguageServerRemoved(server_id) => {
                self.server_state.update(cx, |state, _| {
                    state.language_servers.remove_server(*server_id);
                });
                updated = true;
            }
            LspStoreEvent::DiagnosticsUpdated { paths, .. }
                if settings::ActiveWorkbenchUi::is_fleet(cx)
                    && paths
                        .iter()
                        .any(|path| path.path.file_name() == Some("pom.xml")) =>
            {
                updated = true;
            }
            _ => {}
        };

        if updated {
            self.refresh_lsp_menu(false, window, cx);
        }
    }

    fn regenerate_items(&mut self, cx: &mut App) {
        self.server_state.update(cx, |state, cx| {
            let active_worktrees = state
                .active_editor
                .as_ref()
                .into_iter()
                .flat_map(|active_editor| {
                    active_editor
                        .editor
                        .upgrade()
                        .into_iter()
                        .flat_map(|active_editor| {
                            active_editor
                                .read(cx)
                                .buffer()
                                .read(cx)
                                .all_buffers()
                                .into_iter()
                                .filter_map(|buffer| {
                                    project::File::from_dyn(buffer.read(cx).file())
                                })
                                .map(|buffer_file| buffer_file.worktree.clone())
                        })
                })
                .collect::<HashSet<_>>();

            let mut server_ids_to_worktrees =
                HashMap::<LanguageServerId, Entity<Worktree>>::default();
            let mut server_names_to_worktrees = HashMap::<
                LanguageServerName,
                HashSet<(Entity<Worktree>, LanguageServerId)>,
            >::default();
            for servers_for_path in state.language_servers.servers_per_buffer_abs_path.values() {
                if let Some(worktree) = servers_for_path
                    .worktree
                    .as_ref()
                    .and_then(|worktree| worktree.upgrade())
                {
                    for (server_id, server_name) in &servers_for_path.servers {
                        server_ids_to_worktrees.insert(*server_id, worktree.clone());
                        if let Some(server_name) = server_name {
                            server_names_to_worktrees
                                .entry(server_name.clone())
                                .or_default()
                                .insert((worktree.clone(), *server_id));
                        }
                    }
                }
            }
            state
                .lsp_store
                .update(cx, |lsp_store, cx| {
                    for (server_id, status) in lsp_store.language_server_statuses() {
                        if let Some(worktree) = status.worktree.and_then(|worktree_id| {
                            lsp_store
                                .worktree_store()
                                .read(cx)
                                .worktree_for_id(worktree_id, cx)
                        }) {
                            server_ids_to_worktrees.insert(server_id, worktree.clone());
                            server_names_to_worktrees
                                .entry(status.name.clone())
                                .or_default()
                                .insert((worktree, server_id));
                        }
                    }
                })
                .ok();

            let mut servers_per_worktree = BTreeMap::<SharedString, Vec<ServerData>>::new();
            let mut servers_with_health_checks = HashSet::default();

            for (server_id, health) in &state.language_servers.health_statuses {
                let worktree = server_ids_to_worktrees.get(server_id).or_else(|| {
                    let worktrees = server_names_to_worktrees.get(&health.name)?;
                    worktrees
                        .iter()
                        .find(|(worktree, _)| active_worktrees.contains(worktree))
                        .or_else(|| worktrees.iter().next())
                        .map(|(worktree, _)| worktree)
                });
                servers_with_health_checks.insert(&health.name);
                let worktree_name =
                    worktree.map(|worktree| SharedString::new(worktree.read(cx).root_name_str()));

                let binary_status = state.language_servers.binary_statuses.get(&health.name);
                let server_data = ServerData::WithHealthCheck {
                    server_id: *server_id,
                    health,
                    binary_status,
                };
                if let Some(worktree_name) = worktree_name {
                    servers_per_worktree
                        .entry(worktree_name.clone())
                        .or_default()
                        .push(server_data);
                }
            }

            let mut can_stop_all = !state.language_servers.health_statuses.is_empty();
            let mut can_restart_all = state.language_servers.health_statuses.is_empty();
            for (server_name, binary_status) in state
                .language_servers
                .binary_statuses
                .iter()
                .filter(|(name, _)| !servers_with_health_checks.contains(name))
            {
                match binary_status.status {
                    BinaryStatus::None => {
                        can_restart_all = false;
                        can_stop_all |= true;
                    }
                    BinaryStatus::CheckingForUpdate => {
                        can_restart_all = false;
                        can_stop_all = false;
                    }
                    BinaryStatus::Downloading => {
                        can_restart_all = false;
                        can_stop_all = false;
                    }
                    BinaryStatus::Starting => {
                        can_restart_all = false;
                        can_stop_all = false;
                    }
                    BinaryStatus::Stopping => {
                        can_restart_all = false;
                        can_stop_all = false;
                    }
                    BinaryStatus::Stopped => {}
                    BinaryStatus::Failed { .. } => {}
                }

                if let Some(worktrees_for_name) = server_names_to_worktrees.get(server_name)
                    && let Some((worktree, server_id)) = worktrees_for_name
                        .iter()
                        .find(|(worktree, _)| active_worktrees.contains(worktree))
                        .or_else(|| worktrees_for_name.iter().next())
                {
                    let worktree_name = SharedString::new(worktree.read(cx).root_name_str());
                    servers_per_worktree
                        .entry(worktree_name.clone())
                        .or_default()
                        .push(ServerData::WithBinaryStatus {
                            server_name,
                            binary_status,
                            server_id: *server_id,
                        });
                }
            }

            let mut new_lsp_items = Vec::with_capacity(servers_per_worktree.len() + 1);
            for (worktree_name, worktree_servers) in servers_per_worktree {
                if worktree_servers.is_empty() {
                    continue;
                }
                new_lsp_items.push(LspMenuItem::Header {
                    header: Some(worktree_name),
                    separator: false,
                });
                new_lsp_items.extend(worktree_servers.into_iter().map(ServerData::into_lsp_item));
            }
            if !new_lsp_items.is_empty() {
                if can_stop_all {
                    new_lsp_items.push(LspMenuItem::ToggleServersButton { restart: true });
                    new_lsp_items.push(LspMenuItem::ToggleServersButton { restart: false });
                } else if can_restart_all {
                    new_lsp_items.push(LspMenuItem::ToggleServersButton { restart: true });
                }
            }

            state.items = new_lsp_items;
        });
    }

    fn refresh_lsp_menu(
        &mut self,
        create_if_empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if create_if_empty || self.lsp_menu.is_some() {
            let state = self.server_state.clone();
            self.lsp_menu_refresh = cx.spawn_in(window, async move |lsp_button, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                lsp_button
                    .update_in(cx, |lsp_button, window, cx| {
                        lsp_button.regenerate_items(cx);
                        if let Some(menu) = &lsp_button.lsp_menu {
                            // Keep the open popover's focus and current page during server updates.
                            menu.update(cx, |menu, cx| menu.rebuild(window, cx));
                        } else {
                            let menu =
                                ContextMenu::build_persistent(window, cx, move |menu, _, cx| {
                                    state.update(cx, |state, cx| {
                                        state.fill_menu(menu.keep_open_on_confirm(false), cx)
                                    })
                                });
                            lsp_button.lsp_menu = Some(menu.clone());
                            lsp_button.popover_menu_handle.refresh_menu(
                                window,
                                cx,
                                Rc::new(move |_, _| Some(menu.clone())),
                            );
                        }
                        cx.notify();
                    })
                    .ok();
            });
        }
    }
}

impl StatusItemView for LspButton {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn workspace::ItemHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if settings::ActiveWorkbenchUi::is_fleet(cx)
            || ProjectSettings::get_global(cx).global_lsp_settings.button
        {
            if let Some(editor) = active_pane_item.and_then(|item| item.downcast::<Editor>()) {
                if Some(&editor)
                    != self
                        .server_state
                        .read(cx)
                        .active_editor
                        .as_ref()
                        .and_then(|active_editor| active_editor.editor.upgrade())
                        .as_ref()
                {
                    let editor_buffers = HashSet::from_iter(
                        editor
                            .read(cx)
                            .buffer()
                            .read(cx)
                            .snapshot(cx)
                            .excerpts()
                            .map(|excerpt| excerpt.context.start.buffer_id),
                    );
                    let _editor_subscription = cx.subscribe_in(
                        &editor,
                        window,
                        |lsp_button, _, e: &EditorEvent, window, cx| match e {
                            EditorEvent::BufferRangesUpdated { buffer, .. } => {
                                let updated = lsp_button.server_state.update(cx, |state, cx| {
                                    if let Some(active_editor) = state.active_editor.as_mut() {
                                        let buffer_id = buffer.read(cx).remote_id();
                                        active_editor.editor_buffers.insert(buffer_id)
                                    } else {
                                        false
                                    }
                                });
                                if updated {
                                    lsp_button.refresh_lsp_menu(false, window, cx);
                                }
                            }
                            EditorEvent::BuffersRemoved { removed_buffer_ids } => {
                                let removed = lsp_button.server_state.update(cx, |state, _| {
                                    let mut removed = false;
                                    if let Some(active_editor) = state.active_editor.as_mut() {
                                        for id in removed_buffer_ids {
                                            active_editor.editor_buffers.retain(|buffer_id| {
                                                let retain = buffer_id != id;
                                                removed |= !retain;
                                                retain
                                            });
                                        }
                                    }
                                    removed
                                });
                                if removed {
                                    lsp_button.refresh_lsp_menu(false, window, cx);
                                }
                            }
                            _ => {}
                        },
                    );
                    self.server_state.update(cx, |state, _| {
                        state.active_editor = Some(ActiveEditor {
                            editor: editor.downgrade(),
                            _editor_subscription,
                            editor_buffers,
                        });
                    });
                    self.refresh_lsp_menu(true, window, cx);
                }
            } else if self.server_state.read(cx).active_editor.is_some() {
                self.server_state.update(cx, |state, _| {
                    state.active_editor = None;
                });
                self.refresh_lsp_menu(false, window, cx);
            }
        } else if self.server_state.read(cx).active_editor.is_some() {
            self.server_state.update(cx, |state, _| {
                state.active_editor = None;
            });
            self.refresh_lsp_menu(false, window, cx);
        }
    }

    fn hide_setting(&self, _: &App) -> Option<workspace::HideStatusItem> {
        Some(workspace::HideStatusItem::new(|settings| {
            settings.global_lsp_settings.get_or_insert_default().button = Some(false);
        }))
    }
}

impl Render for LspButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl ui::IntoElement {
        let is_restricted = self
            .server_state
            .read(cx)
            .workspace
            .upgrade()
            .map(|workspace| {
                let worktree_store = workspace.read(cx).project().read(cx).worktree_store();
                TrustedWorktrees::has_restricted_worktrees(&worktree_store, cx)
            })
            .unwrap_or(false);

        let fleet = settings::ActiveWorkbenchUi::is_fleet(cx);
        if !fleet
            && !is_restricted
            && (self.server_state.read(cx).language_servers.is_empty() || self.lsp_menu.is_none())
        {
            return div().hidden();
        }

        let state = self.server_state.read(cx);
        let is_via_ssh = state
            .workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).project().read(cx).is_via_remote_server())
            .unwrap_or(false);

        let mut has_errors = false;
        let mut has_warnings = false;
        let mut has_other_notifications = false;
        let mut preparing = false;
        for binary_status in state.language_servers.binary_statuses.values() {
            has_errors |= matches!(binary_status.status, BinaryStatus::Failed { .. });
            has_other_notifications |= binary_status.message.is_some();
            preparing |= matches!(
                binary_status.status,
                BinaryStatus::CheckingForUpdate
                    | BinaryStatus::Downloading
                    | BinaryStatus::Starting
            );
        }

        for server in state.language_servers.health_statuses.values() {
            if let Some((message, health)) = &server.health {
                has_other_notifications |= message.is_some();
                match health {
                    ServerHealth::Ok => {}
                    ServerHealth::Warning => has_warnings = true,
                    ServerHealth::Error => has_errors = true,
                }
            }
        }

        let (indicator, description) = if is_restricted {
            (
                Some(Indicator::dot().color(Color::Warning)),
                "Restricted Mode",
            )
        } else if has_errors {
            (
                Some(Indicator::dot().color(Color::Error)),
                "Server with errors",
            )
        } else if has_warnings {
            (
                Some(Indicator::dot().color(Color::Warning)),
                "Server with warnings",
            )
        } else if preparing {
            (
                Some(Indicator::dot().color(Color::Modified)),
                "Preparing language services",
            )
        } else if has_other_notifications {
            (
                Some(Indicator::dot().color(Color::Modified)),
                "Server with notifications",
            )
        } else {
            (None, "All Servers Operational")
        };

        let menu = self.lsp_menu.clone();
        let opened_menu = menu.clone();
        let server_state = self.server_state.clone();

        div().child(
            PopoverMenu::new("lsp-tool")
                .on_open(Rc::new(move |window, cx| {
                    if server_state.read(cx).show_resources {
                        server_state.update(cx, |state, _| state.show_resources = false);
                        if let Some(menu) = &opened_menu {
                            menu.update(cx, |menu, cx| menu.rebuild(window, cx));
                        }
                    }
                    let copilot_enabled = all_language_settings(None, cx).edit_predictions.provider
                        == EditPredictionProvider::Copilot;
                    telemetry::event!(
                        "Toolbar Menu Opened",
                        name = "Language Servers",
                        copilot_enabled,
                        is_via_ssh,
                    );
                }))
                .menu(move |_, _| menu.clone())
                .anchor(if fleet {
                    Anchor::TopRight
                } else {
                    Anchor::BottomLeft
                })
                .with_handle(self.popover_menu_handle.clone())
                .trigger_with_tooltip(
                    IconButton::new(
                        "lineloft-lsp-tool-button",
                        if fleet {
                            IconName::WorkbenchLightning
                        } else {
                            IconName::BoltOutlined
                        },
                    )
                    .when_some(indicator, IconButton::indicator)
                    .icon_size(IconSize::Small)
                    .when(fleet, |button| {
                        button
                            .size(ui::ButtonSize::None)
                            .width(gpui::px(28.))
                            .height(gpui::px(28.))
                            .icon_size(IconSize::Custom(
                                gpui::AbsoluteLength::from(gpui::px(16.))
                                    .to_rems(window.rem_size()),
                            ))
                    })
                    .tab_index(0isize)
                    .aria_label(translate(cx, "Language Servers"))
                    .when(is_restricted, |s| s.icon_color(Color::Warning))
                    .indicator_border_color(Some(cx.theme().colors().status_bar_background)),
                    move |_window, cx| {
                        Tooltip::with_meta(
                            translate(cx, "Language Servers"),
                            Some(&ToggleMenu),
                            translate(cx, description),
                            cx,
                        )
                    },
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_sync_status_displays_in_chinese() {
        let chinese = InterfaceLocale::SimplifiedChinese;
        assert_eq!(
            maven_status_label(&MavenSyncStatus::Syncing, false, false, chinese),
            "正在同步…"
        );
        assert_eq!(
            maven_status_label(&MavenSyncStatus::Requested, false, false, chinese),
            "已请求同步"
        );
        assert_eq!(
            maven_status_label(&MavenSyncStatus::ModelReported, true, false, chinese),
            "需要处理"
        );
    }

    #[test]
    fn chinese_service_status_preserves_server_progress_and_error_details() {
        let chinese = InterfaceLocale::SimplifiedChinese;
        assert_eq!(
            ServiceStatus::Downloading.detail(chinese, false, None, None),
            "正在下载…"
        );
        assert_eq!(
            ServiceStatus::Running.detail(chinese, true, None, None),
            "可以跳转到定义"
        );
        // A server may send a string which also exists in the interface catalog.
        assert_eq!(
            ServiceStatus::Working.detail(chinese, false, Some("Running"), None),
            "Running"
        );
        assert_eq!(
            ServiceStatus::Error.detail(chinese, false, None, Some("Stopped")),
            "Stopped"
        );
    }

    fn server_id(n: usize) -> LanguageServerId {
        LanguageServerId(n)
    }

    fn server_name(s: &str) -> LanguageServerName {
        LanguageServerName(s.into())
    }

    fn health_status(name: &str) -> LanguageServerHealthStatus {
        LanguageServerHealthStatus {
            name: server_name(name),
            health: Some((None, ServerHealth::Ok)),
        }
    }

    fn servers_for_path(servers: &[(LanguageServerId, &str)]) -> ServersForPath {
        ServersForPath {
            servers: servers
                .iter()
                .map(|(id, name)| (*id, Some(server_name(name))))
                .collect(),
            worktree: None,
        }
    }

    /// `remove_server` evicts the id from `health_statuses` so a restarted
    /// server's new id renders without inheriting the old one's stale entry.
    /// This is the regression test for #53627.
    #[test]
    fn remove_server_drops_health_entry_for_id() {
        let mut state = LanguageServers::default();
        state
            .health_statuses
            .insert(server_id(1), health_status("rust-analyzer"));
        state
            .health_statuses
            .insert(server_id(2), health_status("typescript-language-server"));

        state.remove_server(server_id(1));

        assert!(!state.health_statuses.contains_key(&server_id(1)));
        assert!(state.health_statuses.contains_key(&server_id(2)));
    }

    /// `remove_server` evicts the id from each per-buffer entry; entries that
    /// become empty are dropped so the map does not grow unbounded across
    /// many buffer opens/closes.
    #[test]
    fn remove_server_evicts_id_from_per_buffer_entries_and_drops_empty_entries() {
        let mut state = LanguageServers::default();
        let buffer_a = PathBuf::from("/project/a.rs");
        let buffer_b = PathBuf::from("/project/b.rs");

        state.servers_per_buffer_abs_path.insert(
            buffer_a.clone(),
            servers_for_path(&[(server_id(1), "rust-analyzer")]),
        );
        state.servers_per_buffer_abs_path.insert(
            buffer_b.clone(),
            servers_for_path(&[(server_id(1), "rust-analyzer"), (server_id(2), "typos-lsp")]),
        );

        state.remove_server(server_id(1));

        assert!(
            !state.servers_per_buffer_abs_path.contains_key(&buffer_a),
            "buffer_a's entry held only the removed server, so the entry itself should be dropped",
        );
        let buffer_b_entry = state
            .servers_per_buffer_abs_path
            .get(&buffer_b)
            .expect("buffer_b's entry has another server, so it must be retained");
        assert!(!buffer_b_entry.servers.contains_key(&server_id(1)));
        assert!(buffer_b_entry.servers.contains_key(&server_id(2)));
    }

    /// `binary_statuses` is keyed by name and intentionally shared across
    /// restart cycles to drive the "Downloading… → Starting…" UX. Removing a
    /// single server's id must not touch it.
    #[test]
    fn remove_server_does_not_touch_binary_statuses() {
        let mut state = LanguageServers::default();
        state.binary_statuses.insert(
            server_name("rust-analyzer"),
            LanguageServerBinaryStatus {
                status: BinaryStatus::Starting,
                message: None,
            },
        );

        state.remove_server(server_id(1));

        assert!(
            state
                .binary_statuses
                .contains_key(&server_name("rust-analyzer")),
            "binary_statuses is name-keyed and shared across restart cycles",
        );
    }

    /// Simulates the full restart event sequence: remove old id, register
    /// new id with same name, write health for the new id. After restart
    /// only the new id should be visible — no leftover entry from the old
    /// incarnation.
    #[test]
    fn restart_sequence_leaves_only_new_server_id() {
        let mut state = LanguageServers::default();
        let buffer = PathBuf::from("/project/main.rs");
        let name = "rust-analyzer";

        // Pre-restart: server v1 is registered for the buffer with health.
        state
            .servers_per_buffer_abs_path
            .insert(buffer.clone(), servers_for_path(&[(server_id(1), name)]));
        state
            .health_statuses
            .insert(server_id(1), health_status(name));

        // Restart: old id is removed.
        state.remove_server(server_id(1));

        // New id registers for the same buffer.
        let entry = state
            .servers_per_buffer_abs_path
            .entry(buffer.clone())
            .or_insert_with(|| ServersForPath {
                servers: HashMap::default(),
                worktree: None,
            });
        entry.servers.insert(server_id(2), Some(server_name(name)));

        // Health update for the new id arrives.
        state
            .health_statuses
            .insert(server_id(2), health_status(name));

        let entry = state
            .servers_per_buffer_abs_path
            .get(&buffer)
            .expect("buffer must still be tracked");
        assert_eq!(
            entry.servers.keys().copied().collect::<Vec<_>>(),
            vec![server_id(2)],
            "exactly one server for this buffer — the new incarnation",
        );
        assert!(
            !state.health_statuses.contains_key(&server_id(1)),
            "the dead server's health entry must not linger",
        );
        assert!(
            state.health_statuses.contains_key(&server_id(2)),
            "the new server's health entry is present",
        );
    }

    #[test]
    fn tooltip_for_server_binary_handles_runtime_and_standalone_servers() {
        let node_server = lsp::LanguageServerBinary {
            path: "/usr/bin/node".into(),
            arguments: vec![
                "/lineloft/languages/basedpyright/langserver.index.js".into(),
                "--stdio".into(),
            ],
            env: None,
        };
        assert_eq!(
            tooltip_for_server_binary(&node_server, PathStyle::Unix),
            "/lineloft/languages/basedpyright/langserver.index.js (node)"
        );

        let node_server_windows = lsp::LanguageServerBinary {
                path: "C:\\Program Files\\nodejs\\node.exe".into(),
                arguments: vec![
                    "C:\\Users\\Lineloft\\languages\\basedpyright\\node_modules/basedpyright/langserver.index.js".into(),
                    "--stdio".into(),
                ],
                env: None
        };
        assert_eq!(
            tooltip_for_server_binary(&node_server_windows, PathStyle::Windows),
            "C:\\Users\\Lineloft\\languages\\basedpyright\\node_modules\\basedpyright\\langserver.index.js (node)"
        );

        let python_server = lsp::LanguageServerBinary {
            path: "/usr/bin/python3".into(),
            arguments: vec!["/lineloft/languages/pylsp/pylsp".into(), "--stdio".into()],
            env: None,
        };
        assert_eq!(
            tooltip_for_server_binary(&python_server, PathStyle::Unix),
            "/lineloft/languages/pylsp/pylsp (python)"
        );

        let standalone_server = lsp::LanguageServerBinary {
            path: "/usr/bin/ty".into(),
            arguments: vec!["server".into()],
            env: None,
        };
        assert_eq!(
            tooltip_for_server_binary(&standalone_server, PathStyle::Unix),
            "/usr/bin/ty"
        );

        let flagged_node_server = lsp::LanguageServerBinary {
            path: "/usr/bin/node".into(),
            arguments: vec![
                "--max-old-space-size=8192".into(),
                "/lineloft/languages/eslint/server.js".into(),
                "--stdio".into(),
            ],
            env: None,
        };
        assert_eq!(
            tooltip_for_server_binary(&flagged_node_server, PathStyle::Unix),
            "/lineloft/languages/eslint/server.js (node)"
        );
    }
}
