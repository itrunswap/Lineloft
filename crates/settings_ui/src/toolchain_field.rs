use std::{collections::BTreeMap, path::PathBuf, rc::Rc};

use collections::HashMap;
use db::kvp::KeyValueStore;
use gpui::i18n::{chinese, translate};
use gpui::{Entity, Global, ReadGlobal, Role, Subscription, Task, WeakEntity};
use project::{
    Project, ProjectPath,
    development_environment::ProjectKind,
    development_toolchains::{
        ConfiguredToolError, DevelopmentTool, DevelopmentToolKind, discover, same_path,
    },
    project_settings::ProjectSettings,
    trusted_worktrees::TrustedWorktrees,
};
use settings::{Settings as _, SettingsLocation, SettingsStore};
use ui::{
    ButtonLike, ContextMenu, DropdownMenu, DropdownStyle, PopoverMenu, PopoverMenuHandle, Tooltip,
    prelude::*,
};
use util::{ResultExt as _, paths::PathStyle};
use workspace::MultiWorkspace;

use crate::{SettingField, SettingsUiFile, all_projects, update_settings_file};

const LIBRARY_KEY: &str = "lineloft.toolchain-installations.v1";
type Change = Rc<dyn Fn(Option<String>, &mut Window, &mut App) -> anyhow::Result<()>>;
type Value = Rc<dyn Fn(&App) -> (Option<String>, Option<String>)>;
type Overrides = Rc<dyn Fn(&App) -> Vec<(SettingsUiFile, String)>>;

pub(crate) fn label(kind: DevelopmentToolKind) -> &'static str {
    match kind {
        DevelopmentToolKind::Java => "JDK",
        DevelopmentToolKind::Maven => "Maven home",
        DevelopmentToolKind::MavenSettings => "User settings",
        DevelopmentToolKind::Gradle => "Gradle home",
        DevelopmentToolKind::Node => "Node.js",
        DevelopmentToolKind::TypeScript => "Compiler",
        DevelopmentToolKind::PackageManager => "Package manager",
        DevelopmentToolKind::Python => "Interpreter",
        DevelopmentToolKind::Go => "Go SDK",
    }
}

struct ToolchainError {
    message: &'static str,
    details: Option<String>,
}

impl ToolchainError {
    fn with_details(message: &'static str, details: impl std::fmt::Display) -> Self {
        Self {
            message,
            details: Some(details.to_string()),
        }
    }

    fn display(&self, cx: &App) -> String {
        let message = translate(cx, self.message);
        if let Some(details) = &self.details {
            format!("{message}\n{details}")
        } else {
            message.to_owned()
        }
    }
}

impl From<ConfiguredToolError> for ToolchainError {
    fn from(error: ConfiguredToolError) -> Self {
        match error {
            ConfiguredToolError::Unavailable(error) => {
                Self::with_details("Configured tool is unavailable", format_args!("{error:#}"))
            }
            ConfiguredToolError::Invalid(error) => {
                Self::with_details("Configured tool is invalid", format_args!("{error:#}"))
            }
        }
    }
}

#[derive(Default)]
struct ToolLibrary {
    paths: BTreeMap<DevelopmentToolKind, Vec<PathBuf>>,
    save: Option<Task<()>>,
    error: Option<ToolchainError>,
}
struct GlobalToolLibrary(Entity<ToolLibrary>);
impl Global for GlobalToolLibrary {}

impl ToolLibrary {
    fn global(cx: &mut App) -> Entity<Self> {
        if let Some(library) = cx.try_global::<GlobalToolLibrary>() {
            return library.0.clone();
        }
        let saved = KeyValueStore::global(cx)
            .read_kvp(LIBRARY_KEY)
            .and_then(|value| {
                value
                    .map(|value| serde_json::from_str(&value).map_err(Into::into))
                    .transpose()
            });
        let library = cx.new(|_| match saved {
            Ok(paths) => Self {
                paths: paths.unwrap_or_default(),
                ..Default::default()
            },
            Err(error) => Self {
                error: Some(ToolchainError::with_details(
                    "Cannot load saved installations",
                    error,
                )),
                ..Default::default()
            },
        });
        cx.set_global(GlobalToolLibrary(library.clone()));
        library
    }

    fn add(&mut self, kind: DevelopmentToolKind, path: PathBuf, cx: &mut Context<Self>) {
        let paths = self.paths.entry(kind).or_default();
        if paths.iter().any(|existing| same_path(existing, &path)) {
            return;
        }
        paths.push(path);
        self.persist(cx);
    }

    fn remove(&mut self, kind: DevelopmentToolKind, path: &PathBuf, cx: &mut Context<Self>) {
        if let Some(paths) = self.paths.get_mut(&kind) {
            paths.retain(|existing| !same_path(existing, path));
        }
        self.persist(cx);
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        let value = match serde_json::to_string(&self.paths) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(ToolchainError::with_details(
                    "Cannot save installations",
                    error,
                ));
                cx.notify();
                return;
            }
        };
        let database = KeyValueStore::global(cx);
        let previous = self.save.take();
        self.save = Some(cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let result = database.write_kvp(LIBRARY_KEY.to_owned(), value).await;
            this.update(cx, |this, cx| {
                this.error = result
                    .err()
                    .map(|error| ToolchainError::with_details("Cannot save installations", error));
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }
}

pub(crate) fn render<T: From<String> + AsRef<str> + Clone + 'static>(
    kind: DevelopmentToolKind,
    field: SettingField<T>,
    file: SettingsUiFile,
    title: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state_key = SharedString::from(format!("toolchain-{:?}-{:?}", kind, file));
    let state = window.use_keyed_state(state_key, cx, move |_, cx| {
        let project = if let SettingsUiFile::Project((id, _)) = &file {
            all_projects(None, cx)
                .find(|project| project.read(cx).worktree_for_id(*id, cx).is_some())
        } else {
            None
        };
        let directory = match (&file, &project) {
            (SettingsUiFile::Project((id, path)), Some(project)) => project
                .read(cx)
                .worktree_for_id(*id, cx)
                .map(|worktree| worktree.read(cx).abs_path().join(path.as_std_path())),
            _ => None,
        };
        let root = match (&file, &project) {
            (SettingsUiFile::Project((id, _)), Some(project)) => project
                .read(cx)
                .worktree_for_id(*id, cx)
                .map(|worktree| worktree.read(cx).abs_path().to_path_buf()),
            _ => None,
        };
        let library = ToolLibrary::global(cx);
        let get_value: Value = Rc::new({
            let field = field.clone();
            let file = file.clone();
            move |cx| {
                let current = SettingsStore::global(cx)
                    .get_content_for_file(file.to_settings())
                    .and_then(field.pick)
                    .map(|value| value.as_ref().to_owned());
                let location = match &file {
                    SettingsUiFile::Project((id, path)) => Some(SettingsLocation {
                        worktree_id: *id,
                        path,
                    }),
                    _ => None,
                };
                let settings = &ProjectSettings::get(location, cx).project_environment;
                let effective = match kind {
                    DevelopmentToolKind::Java => &settings.java_home,
                    DevelopmentToolKind::Maven => &settings.maven_path,
                    DevelopmentToolKind::MavenSettings => &settings.maven_settings,
                    DevelopmentToolKind::Gradle => &settings.gradle_path,
                    DevelopmentToolKind::Node => &settings.node_path,
                    DevelopmentToolKind::TypeScript => &settings.typescript_sdk,
                    DevelopmentToolKind::PackageManager => &settings.package_manager,
                    DevelopmentToolKind::Python => &settings.python_path,
                    DevelopmentToolKind::Go => &settings.go_path,
                }
                .clone();
                (current, effective)
            }
        });
        let change: Change = Rc::new({
            let file = file.clone();
            let field = field.clone();
            move |value, window, cx| {
                update_settings_file(
                    file.clone(),
                    field.json_path,
                    window,
                    cx,
                    move |settings, cx| (field.write)(settings, value.map(T::from), cx),
                )
            }
        });
        let overrides: Overrides = Rc::new({
            let file = file.clone();
            move |cx| {
                let SettingsUiFile::Project((worktree_id, path)) = &file else {
                    return Vec::new();
                };
                let store = SettingsStore::global(cx);
                store
                    .get_all_files()
                    .into_iter()
                    .filter_map(|candidate| {
                        let settings::SettingsFile::Project((id, candidate_path)) = &candidate
                        else {
                            return None;
                        };
                        if id != worktree_id
                            || candidate_path == path
                            || !candidate_path.starts_with(path)
                        {
                            return None;
                        }
                        let value = store
                            .get_content_for_file(candidate.clone())
                            .and_then(field.pick)?;
                        Some((
                            SettingsUiFile::from_settings(candidate)?,
                            value.as_ref().to_owned(),
                        ))
                    })
                    .collect()
            }
        });
        let subscriptions = vec![
            cx.observe_global::<SettingsStore>(|this: &mut ToolchainField, cx| {
                this.refresh_if_changed(cx);
            }),
            cx.observe(&library, |this: &mut ToolchainField, _, cx| {
                this.refresh_if_changed(cx);
            }),
        ];
        let mut state = ToolchainField {
            kind,
            title,
            file,
            project: project.map(|project| project.downgrade()),
            directory,
            root,
            library,
            get_value,
            change,
            overrides,
            menu_handle: PopoverMenuHandle::default(),
            tools: Vec::new(),
            error: None,
            task: None,
            pending_add: None,
            environment: HashMap::default(),
            last_discovery: None,
            _subscriptions: subscriptions,
        };
        state.refresh(cx);
        state
    });
    state.into_any_element()
}

struct ToolchainField {
    kind: DevelopmentToolKind,
    title: &'static str,
    file: SettingsUiFile,
    project: Option<WeakEntity<Project>>,
    directory: Option<PathBuf>,
    root: Option<PathBuf>,
    library: Entity<ToolLibrary>,
    get_value: Value,
    change: Change,
    overrides: Overrides,
    menu_handle: PopoverMenuHandle<ContextMenu>,
    tools: Vec<DevelopmentTool>,
    environment: HashMap<String, String>,
    error: Option<ToolchainError>,
    task: Option<Task<()>>,
    pending_add: Option<Task<()>>,
    last_discovery: Option<(Option<String>, Vec<PathBuf>)>,
    _subscriptions: Vec<Subscription>,
}

impl ToolchainField {
    fn refresh_if_changed(&mut self, cx: &mut Context<Self>) {
        let key = (
            (self.get_value)(cx).1,
            self.library
                .read(cx)
                .paths
                .get(&self.kind)
                .cloned()
                .unwrap_or_default(),
        );
        if self.last_discovery.as_ref() != Some(&key) {
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    fn configured_path(&self, cx: &App) -> Option<PathBuf> {
        let value = (self.get_value)(cx)
            .1
            .filter(|value| !value.trim().is_empty())?;
        if self.kind == DevelopmentToolKind::PackageManager
            && matches!(value.as_str(), "npm" | "pnpm" | "yarn" | "bun")
        {
            return None;
        }
        Some(
            self.root
                .as_ref()
                .map(|root| root.join(&value))
                .unwrap_or_else(|| PathBuf::from(value)),
        )
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        let registered = self
            .library
            .read(cx)
            .paths
            .get(&kind)
            .cloned()
            .unwrap_or_default();
        self.last_discovery = Some(((self.get_value)(cx).1, registered.clone()));
        let project = self.project.as_ref().and_then(WeakEntity::upgrade);
        let local = project
            .as_ref()
            .is_none_or(|project| project.read(cx).is_local());
        if !local {
            self.error = Some(ToolchainError {
                message: "Configure remote tool paths in settings.json on the remote host.",
                details: None,
            });
            cx.notify();
            return;
        }
        let trusted = project.as_ref().is_none_or(|project| {
            !TrustedWorktrees::has_restricted_worktrees(&project.read(cx).worktree_store(), cx)
        });
        let environment = project.as_ref().filter(|_| trusted).and_then(|project| {
            let (id, _) = match &self.file {
                SettingsUiFile::Project(location) => location,
                _ => return None,
            };
            let worktree = project.read(cx).worktree_for_id(*id, cx)?;
            Some(
                project
                    .read(cx)
                    .environment()
                    .clone()
                    .update(cx, |environment, cx| {
                        environment.worktree_environment(worktree, cx)
                    }),
            )
        });
        let native = project.as_ref().filter(|_| trusted).and_then(|project| {
            let (id, path) = match &self.file {
                SettingsUiFile::Project(location) => location,
                _ => return None,
            };
            let language = kind.language()?;
            Some(project.read(cx).available_toolchains(
                ProjectPath {
                    worktree_id: *id,
                    path: path.clone(),
                },
                language,
                cx,
            ))
        });
        let directory = self.directory.clone().filter(|_| trusted);
        let project_candidates = project
            .as_ref()
            .filter(|_| trusted)
            .map(|project| {
                let Some(root) = &self.root else {
                    return Vec::new();
                };
                project
                    .read(cx)
                    .detected_projects(cx)
                    .into_iter()
                    .filter(|detected| {
                        Some(detected.worktree_id) == self.file.worktree_id()
                            && !detected.path.is_empty()
                            && match kind {
                                DevelopmentToolKind::TypeScript => {
                                    detected.kinds.contains(&ProjectKind::Node)
                                }
                                DevelopmentToolKind::Python => {
                                    detected.kinds.contains(&ProjectKind::Python)
                                }
                                _ => false,
                            }
                    })
                    .flat_map(|detected| {
                        let folder = root.join(detected.path.as_std_path());
                        let source =
                            format!("Project: {}", detected.path.display(PathStyle::local()));
                        let suffixes = if kind == DevelopmentToolKind::TypeScript {
                            ["node_modules/typescript/lib", ".yarn/sdks/typescript/lib"]
                        } else {
                            [".venv", "venv"]
                        };
                        suffixes
                            .into_iter()
                            .map(move |suffix| (folder.join(suffix), source.clone()))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let configured = self.configured_path(cx).filter(|_| trusted);
        let active = project.as_ref().filter(|_| trusted).and_then(|project| {
            let (id, path) = match &self.file {
                SettingsUiFile::Project(location) => location,
                _ => return None,
            };
            Some(project.read(cx).active_toolchain(
                ProjectPath {
                    worktree_id: *id,
                    path: path.clone(),
                },
                kind.language()?,
                cx,
            ))
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let environment = match environment {
                Some(task) => task.await,
                None => None,
            }
            .unwrap_or_else(|| std::env::vars().collect());
            let mut existing = if let Some(native) = native
                && let Some(native) = native.await
            {
                native
                    .toolchains
                    .toolchains
                    .into_iter()
                    .map(|toolchain| kind.from_toolchain(toolchain, "Auto-detected"))
                    .chain(
                        native
                            .user_toolchains
                            .into_values()
                            .flatten()
                            .map(|toolchain| kind.from_toolchain(toolchain, "Added manually")),
                    )
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(active) = active
                && let Some(active) = active.await
            {
                existing.insert(
                    0,
                    kind.from_toolchain(active, "Current workspace selection"),
                );
            }
            let discovery_environment = environment.clone();
            let (tools, error) = cx
                .background_spawn(async move {
                    for (path, source) in project_candidates {
                        if let Ok(mut tool) = kind.inspect(path, &discovery_environment).await {
                            tool.source = source;
                            if !existing
                                .iter()
                                .any(|candidate| same_path(&candidate.path, &tool.path))
                            {
                                existing.push(tool);
                            }
                        }
                    }
                    discover(
                        kind,
                        discovery_environment,
                        directory,
                        registered,
                        existing,
                        configured,
                    )
                    .await
                })
                .await;
            this.update(cx, |this, cx| {
                this.environment = environment;
                this.tools = tools;
                this.error = error.map(ToolchainError::from);
                this.task = None;
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    fn select(&mut self, value: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = (self.change)(value, window, cx)
            .err()
            .map(|error| ToolchainError::with_details("Cannot save tool selection", error));
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_add.is_some() {
            return;
        }
        let kind = self.kind;
        let environment = self.environment.clone();
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: kind.accepts_directories()
                && !matches!(
                    kind,
                    DevelopmentToolKind::Node | DevelopmentToolKind::Python
                ),
            multiple: false,
            prompt: Some(translate(cx, kind.add_label()).into()),
        });
        self.pending_add = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let Some(path) = prompt.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                cx.background_spawn(async move { kind.inspect(path, &environment).await.map(Some) })
                    .await
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.pending_add = None;
                match result {
                    Ok(Some(tool)) => {
                        this.library
                            .update(cx, |library, cx| library.add(kind, tool.path.clone(), cx));
                        this.select(Some(tool.path.to_string_lossy().into_owned()), window, cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        this.error = Some(ToolchainError::with_details(
                            "Cannot add tool",
                            format_args!("{error:#}"),
                        ));
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
    }
}

impl Render for ToolchainField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (current, effective) = (self.get_value)(cx);
        let configured = self.configured_path(cx);
        let selected = configured
            .as_ref()
            .and_then(|path| self.tools.iter().find(|tool| same_path(&tool.path, path)));
        let automatic = effective.as_deref().is_none_or(str::is_empty);
        let per_project = automatic
            && self
                .tools
                .iter()
                .any(|tool| tool.source.starts_with("Project: "));
        let automatic_tool = automatic
            .then(|| {
                self.tools
                    .iter()
                    .find(|tool| !matches!(tool.source.as_str(), "Added manually" | "Configured"))
            })
            .flatten()
            .filter(|_| self.kind != DevelopmentToolKind::PackageManager && !per_project);
        let resolved = selected.or(automatic_tool);
        let label = if per_project {
            translate(cx, "Automatic (project environments)").to_owned()
        } else if automatic && self.kind == DevelopmentToolKind::MavenSettings {
            translate(cx, "Default").to_owned()
        } else if let Some(selected) = resolved {
            selected.name.clone()
        } else if let Some(value) = effective.as_deref().filter(|value| !value.is_empty()) {
            value.to_owned()
        } else if self.task.is_some() {
            translate(cx, "Detecting installed tools…").to_owned()
        } else if self.kind == DevelopmentToolKind::PackageManager {
            translate(cx, "Automatic (project lockfile / PATH)").to_owned()
        } else {
            translate(cx, "Automatic").to_owned()
        };
        let inherited = current.is_none() && matches!(self.file, SettingsUiFile::Project(_));
        let path_label = resolved
            .map(|tool| tool.path.to_string_lossy().into_owned())
            .or_else(|| {
                configured
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
            });
        let this = cx.weak_entity();
        let selected_position = resolved
            .and_then(|selected| {
                self.tools
                    .iter()
                    .position(|tool| same_path(&tool.path, &selected.path))
            })
            .map(|index| index + 1)
            .unwrap_or(0);
        let menu = ContextMenu::build(window, cx, |mut menu, _, cx| {
            menu = menu
                .fixed_width(px(318.).into())
                .entry(translate(cx, self.kind.add_label()), None, {
                    let this = this.clone();
                    move |window, cx| {
                        this.update(cx, |this, cx| this.add(window, cx)).log_err();
                    }
                })
                .separator();
            for (index, tool) in self.tools.iter().enumerate() {
                let name = tool.name.clone();
                let source = if let Some(path) = tool.source.strip_prefix("Project: ") {
                    translate(cx, "Project: {path}").replace("{path}", path)
                } else {
                    let source = match tool.source.as_str() {
                        "Auto-detected" => "Auto-Detected",
                        source => source,
                    };
                    translate(cx, source).to_owned()
                };
                let path = tool.path.to_string_lossy().into_owned();
                let value = path.clone();
                let this = this.clone();
                menu = menu.custom_entry(
                    move |_, _| {
                        v_flex()
                            .id(("toolchain-candidate", index))
                            .w_full()
                            .min_w_0()
                            .min_h(px(40.))
                            .justify_center()
                            .gap(px(2.))
                            .tooltip(Tooltip::text(path.clone()))
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_1()
                                    .child(Label::new(name.clone()).truncate())
                                    .child(
                                        Label::new(source.clone()).color(Color::Muted).truncate(),
                                    ),
                            )
                            .child(
                                Label::new(path.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            )
                            .into_any_element()
                    },
                    move |window, cx| {
                        this.update(cx, |this, cx| this.select(Some(value.clone()), window, cx))
                            .log_err();
                    },
                );
            }
            if self.tools.is_empty() {
                menu = menu.label(translate(
                    cx,
                    if self.task.is_some() {
                        "Detecting…"
                    } else {
                        "No installed tool detected"
                    },
                ));
            }
            let saved_path = configured
                .as_ref()
                .filter(|path| {
                    self.library
                        .read(cx)
                        .paths
                        .get(&self.kind)
                        .is_some_and(|paths| {
                            paths.iter().any(|candidate| same_path(candidate, path))
                        })
                })
                .cloned();
            let library = self.library.clone();
            let kind = self.kind;
            menu.separator().submenu(translate(cx, "Options"), {
                let this = this.clone();
                move |mut menu, _, cx| {
                    menu = menu
                        .toggleable_entry(
                            translate(cx, "Automatic detection"),
                            automatic,
                            IconPosition::End,
                            None,
                            {
                                let this = this.clone();
                                move |window, cx| {
                                    this.update(cx, |this, cx| {
                                        this.select(Some(String::new()), window, cx)
                                    })
                                    .log_err();
                                }
                            },
                        )
                        .entry(translate(cx, "Restore inherited setting"), None, {
                            let this = this.clone();
                            move |window, cx| {
                                this.update(cx, |this, cx| this.select(None, window, cx))
                                    .log_err();
                            }
                        })
                        .separator()
                        .entry(translate(cx, "Refresh installed tools"), None, {
                            let this = this.clone();
                            move |_, cx| {
                                this.update(cx, |this, cx| this.refresh(cx)).log_err();
                            }
                        });
                    if let Some(path) = saved_path.clone() {
                        let library = library.clone();
                        menu = menu.entry(
                            translate(cx, "Forget this saved installation"),
                            None,
                            move |_, cx| {
                                library.update(cx, |library, cx| library.remove(kind, &path, cx));
                            },
                        );
                    }
                    menu
                }
            })
        });
        let error = self
            .error
            .as_ref()
            .or(self.library.read(cx).error.as_ref())
            .map(|error| error.display(cx));
        let hint = format!(
            "{}{}{}",
            if inherited {
                translate(cx, "Inherited setting. ")
            } else {
                ""
            },
            if automatic {
                translate(cx, "Selected automatically from the environment.")
            } else {
                translate(cx, "Explicit tool selection.")
            },
            path_label
                .map(|path| format!("\n{path}"))
                .unwrap_or_default()
        );
        let menu_for_open = menu.clone();
        let show_handle = self.menu_handle.clone();
        let hide_handle = self.menu_handle.clone();
        let expanded = self.menu_handle.is_deployed();
        let overrides = (self.overrides)(cx);
        let override_count = overrides.len();
        let override_menu = (!overrides.is_empty()).then(|| {
            ContextMenu::build(window, cx, |mut menu, _, cx| {
                menu = menu
                    .fixed_width(px(420.).into())
                    .header(translate(cx, "Existing subfolder settings"));
                for (file, value) in overrides {
                    let SettingsUiFile::Project((_, path)) = &file else {
                        continue;
                    };
                    let path = path.display(PathStyle::local()).to_string();
                    let value = if value.is_empty() {
                        translate(cx, "Automatic").to_owned()
                    } else {
                        value
                    };
                    let this = this.clone();
                    menu = menu.custom_entry(
                        move |_, _| {
                            v_flex()
                                .min_w_0()
                                .gap_1()
                                .child(Label::new(path.clone()).truncate())
                                .child(
                                    Label::new(value.clone())
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                                .into_any_element()
                        },
                        move |window, cx| {
                            this.update(cx, |this, cx| {
                                this.error =
                                    open_existing_settings(&file, window, cx)
                                        .err()
                                        .map(|error| {
                                            ToolchainError::with_details(
                                                "Cannot open subfolder settings",
                                                error,
                                            )
                                        });
                                cx.notify();
                            })
                            .log_err();
                        },
                    );
                }
                menu
            })
        });
        v_flex()
            .w(px(320.))
            .flex_shrink_0()
            .gap_1()
            .child(
                div()
                    .rounded_sm()
                    .bg(cx.theme().colors().element_selected)
                    .hover(|style| style.bg(cx.theme().colors().element_hover))
                    .child(
                        PopoverMenu::new("toolchain-selector-menu")
                            .with_handle(self.menu_handle.clone())
                            .anchor(gpui::Anchor::TopLeft)
                            .attach(gpui::Anchor::BottomLeft)
                            .offset(gpui::point(px(0.), px(1.)))
                            .full_width(true)
                            .menu(move |_, _| Some(menu.clone()))
                            .on_open(Rc::new(move |window, cx| {
                                menu_for_open.update(cx, |menu, cx| {
                                    menu.select_first(&menu::SelectFirst, window, cx);
                                    for _ in 0..selected_position {
                                        menu.select_next(&menu::SelectNext, window, cx);
                                    }
                                });
                            }))
                            .trigger_with_tooltip(ButtonLike::new("toolchain-selector")
                                .style(ButtonStyle::Transparent)
                                .selected_style(ButtonStyle::Transparent)
                                .full_width()
                                .height(px(24.).into())
                                .aria_role(Role::ComboBox)
                                .aria_label(translate(cx, self.title))
                                .aria_value(label.clone())
                                .aria_expanded(expanded)
                                .on_a11y_action(gpui::accesskit::Action::Expand, move |_, window, cx| show_handle.show(window, cx))
                                .on_a11y_action(gpui::accesskit::Action::Collapse, move |_, _, cx| hide_handle.hide(cx))
                                .disabled(self.project.as_ref().and_then(WeakEntity::upgrade).is_some_and(|project| !project.read(cx).is_local()))
                                .child(h_flex()
                                .w_full()
                                .min_w_0()
                                .justify_between()
                                .gap_2()
                                .child(Label::new(label).truncate())
                                .child(Icon::new(if expanded { IconName::ChevronUp } else { IconName::ChevronDown }).size(IconSize::XSmall))),
                                Tooltip::text(hint)),
                    ),
            )
            .when_some(override_menu, |element, menu| {
                element.child(DropdownMenu::new("toolchain-overrides", if chinese(cx) { format!("{override_count} 个子文件夹覆盖项") } else { format!("{override_count} subfolder override(s)") }, menu)
                    .style(DropdownStyle::Ghost).trigger_size(ButtonSize::Compact)
                    .attach(gpui::Anchor::BottomLeft)
                    .trigger_tooltip(Tooltip::text(translate(cx, "These subfolders use their own setting. Select one to review its settings.json."))))
            })
            .when_some(error, |element, error| {
                element.child(Label::new(error).size(LabelSize::Small).color(Color::Error))
            })
    }
}

fn open_existing_settings(
    file: &SettingsUiFile,
    window: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let SettingsUiFile::Project((worktree_id, path)) = file else {
        return Ok(());
    };
    let multi_workspace = window.root::<MultiWorkspace>().flatten().ok_or_else(|| {
        anyhow::anyhow!("Open this project's settings in its workspace to review the override.")
    })?;
    let workspace = multi_workspace.read(cx).workspace().clone();
    let worktree = workspace
        .read(cx)
        .project()
        .read(cx)
        .worktree_for_id(*worktree_id, cx)
        .ok_or_else(|| anyhow::anyhow!("The project is no longer open."))?;
    let path = path.join(paths::local_settings_file_relative_path());
    anyhow::ensure!(
        worktree.read(cx).entry_for_path(&path).is_some(),
        "This settings file no longer exists."
    );
    workspace
        .update(cx, |workspace, cx| {
            workspace.open_path((*worktree_id, path), None, true, window, cx)
        })
        .detach_and_log_err(cx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn toolchain_error_tracks_the_interface_language(cx: &mut gpui::TestAppContext) {
        use gpui::i18n::InterfaceLocale;

        let error = ToolchainError::from(ConfiguredToolError::Unavailable(anyhow::anyhow!(
            "D:/tools/jdk/bin/java.exe"
        )));
        cx.update(|cx| {
            cx.set_global(InterfaceLocale::SimplifiedChinese);
            assert_eq!(
                error.display(cx),
                "配置的工具不可用\nD:/tools/jdk/bin/java.exe"
            );
            cx.set_global(InterfaceLocale::English);
            assert_eq!(
                error.display(cx),
                "Configured tool is unavailable\nD:/tools/jdk/bin/java.exe"
            );
        });
    }

    #[gpui::test]
    async fn toolchain_library_serializes_rapid_additions_and_deduplicates_paths(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.executor().allow_parking();
        cx.update(|cx| cx.set_global(db::AppDatabase::test_new()));
        let library = cx.update(ToolLibrary::global);
        let first = PathBuf::from(util::path!("/tools/jdk-17"));
        let second = PathBuf::from(util::path!("/tools/jdk-21"));
        library.update(cx, |library, cx| {
            library.add(DevelopmentToolKind::Java, first.clone(), cx);
            library.add(DevelopmentToolKind::Java, second.clone(), cx);
            library.add(DevelopmentToolKind::Java, first.clone(), cx);
            library.add(
                DevelopmentToolKind::Node,
                PathBuf::from(util::path!("/tools/node")),
                cx,
            );
        });
        library
            .update(cx, |library, _| library.save.take())
            .unwrap()
            .await;
        cx.update(|cx| {
            let json = KeyValueStore::global(cx)
                .read_kvp(LIBRARY_KEY)
                .unwrap()
                .unwrap();
            let paths: BTreeMap<DevelopmentToolKind, Vec<PathBuf>> =
                serde_json::from_str(&json).unwrap();
            assert_eq!(
                paths[&DevelopmentToolKind::Java],
                vec![first.clone(), second.clone()]
            );
            assert_eq!(paths[&DevelopmentToolKind::Node].len(), 1);
        });
        library.update(cx, |library, cx| {
            library.remove(DevelopmentToolKind::Java, &first, cx)
        });
        library
            .update(cx, |library, _| library.save.take())
            .unwrap()
            .await;
        assert_eq!(
            library.read_with(cx, |library, _| library.paths[&DevelopmentToolKind::Java]
                .clone()),
            vec![second]
        );
        assert!(library.read_with(cx, |library, _| library.error.is_none()));
    }
}
